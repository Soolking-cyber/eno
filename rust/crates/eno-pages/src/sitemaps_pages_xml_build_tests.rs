//! `oracle/pure.ts` ran the TypeScript builder over mocked reads; `oracle/db.ts` asked its queries of real rows.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_precision_loss
)]

use std::io::Read;
use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_base::lang_pinned::alternate_set;
use eno_base::phone_guides::PhoneGuide;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_core::edition_scope::SellerFilter;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::date::parse;
use serde_json::Value;

use super::*;

fn unzip(bytes: &[u8]) -> String {
    let mut out = String::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_string(&mut out)
        .unwrap();
    out
}

fn statics() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/shared-pages-xml-static.json"
    ))
    .unwrap()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn texts(v: &Value) -> Vec<String> {
    list(v).iter().map(text).collect()
}

fn time(v: &Value) -> Option<DbTime> {
    let s = v.as_str()?;
    #[allow(clippy::cast_possible_truncation)]
    let ms = parse(s).unwrap() as i64;
    Some(DbTime::from_millis(ms).unwrap())
}

fn phone_rows(fixed: &Value) -> Vec<PhoneGuide> {
    serde_json::from_value(fixed["phoneRows"].clone()).unwrap()
}

/// The other units as the TypeScript behaves: `lib/sitemap.ts` in a few lines, the rest from the recording.
struct Recorded<'a> {
    origin: &'a str,
    fixed: &'a Value,
}

impl Others for Recorded<'_> {
    fn lang(&self, path: &str, lastmod: &str) -> Vec<String> {
        let origin = self.origin;
        let at = |p: &str| {
            if p == "/" {
                origin.to_owned()
            } else {
                format!("{origin}{p}")
            }
        };
        let Some(set) = alternate_set(path, at, &VI_PILOT) else {
            return vec![entry(&at(path), lastmod)];
        };
        let links: String = set
            .iter()
            .map(|(hl, href)| {
                format!(r#"<xhtml:link rel="alternate" hreflang="{hl}" href="{href}"/>"#)
            })
            .collect();
        let unique: IndexSet<&String> = set.iter().map(|(_, href)| href).collect();
        unique
            .into_iter()
            .map(|loc| format!("  <url><loc>{loc}</loc>{lastmod}{links}</url>\n"))
            .collect()
    }

    fn folders(&self, path: &str, lastmod: &str) -> Vec<String> {
        indexed_folder_twins(path, &VI_PILOT)
            .into_iter()
            .map(|l| entry(&format!("{}{}", self.origin, folder_path(l, path)), lastmod))
            .collect()
    }

    fn link_slug(&self, district: &str) -> String {
        text(&self.fixed["links"][district])
    }

    fn hub_kind(&self, slug: &str) -> Option<VehicleHubKind> {
        serde_json::from_value(self.fixed["hubs"][slug].clone()).ok()
    }

    fn phone_guides(&self) -> Vec<(String, String)> {
        list(&self.fixed["phone"])
            .iter()
            .map(|p| (text(&p[0]), text(&p[1])))
            .collect()
    }

    /// The list of the day of the recording: `[lang, path, day, live from]`. A new guide changes the site, not this comparison.
    fn library(&self, now_ms: i64) -> Vec<(Lang, String, String)> {
        list(&self.fixed["library"])
            .iter()
            .filter(|g| g[3].as_i64().unwrap() <= now_ms)
            .map(|g| {
                let lang = if g[0] == "en" { Lang::En } else { Lang::Vi };
                (lang, text(&g[1]), text(&g[2]))
            })
            .collect()
    }

    /// The tools of the day of the recording: `[slug, reviewed]`. A newer review changes the site, not this comparison.
    fn tools(&self) -> Vec<(String, String)> {
        list(&self.fixed["tools"])
            .iter()
            .map(|t| (text(&t[0]), text(&t[1])))
            .collect()
    }

    fn urlset(&self, entries: &[String]) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n{}</urlset>",
            entries[..entries.len().min(50_000)].concat()
        )
    }
}

fn data(v: &Value) -> Data {
    let pairs = |key: &str| {
        list(&v[key])
            .iter()
            .map(|r| (text(&r[0]), time(&r[1])))
            .collect::<Vec<_>>()
    };
    let computed = v["computedAt"].as_str().map(str::to_owned);
    Data {
        now_ms: v["nowMs"].as_i64().unwrap(),
        categories: list(&v["categories"])
            .iter()
            .map(|r| (text(&r[0]), text(&r[1])))
            .collect(),
        by_category: pairs("byCategory"),
        by_combo: list(&v["byCombo"])
            .iter()
            .map(|r| Combo {
                category_id: text(&r[0]),
                district: r[1].as_str().map(str::to_owned),
                max: time(&r[2]),
                count: r[3].as_i64().unwrap(),
            })
            .collect(),
        by_seller: pairs("bySeller"),
        help: list(&v["help"])
            .iter()
            .map(|r| (text(&r[0]), time(&r[1]), time(&r[2]).unwrap()))
            .collect(),
        // the TypeScript reads sellers only when one has a date
        sellers: list(&v["sellers"])
            .iter()
            .map(|r| (text(&r[0]), r[1].as_str().map(str::to_owned)))
            .collect(),
        canonicals: list(&v["canonicals"])
            .iter()
            .map(|r| (text(&r[0]), text(&r[1])))
            .collect(),
        landing: list(&v["landing"])
            .iter()
            .map(|r| {
                r.as_array().map(|r| LandingRead {
                    posted: time(&r[0]),
                    updated: time(&r[1]),
                    count: r[2].as_i64().unwrap(),
                })
            })
            .collect(),
        frozen: computed.is_none() && v["mode"] == "optional",
        rent_computed_at: computed,
        coffee: match v["coffee"].as_str() {
            None => None,
            Some("none") => Some(None),
            Some(_) => Some(time(&v["coffee"])),
        },
        car_live: v["car"].as_i64().unwrap(),
        motorbike_live: v["moto"].as_i64().unwrap(),
        schools: v["schools"]
            .as_array()
            .map(|all| all.iter().map(|r| (text(&r[0]), time(&r[1]))).collect()),
        awards: list(&v["awards"])
            .iter()
            .map(|r| {
                let year = i32::try_from(r[0].as_i64().unwrap()).unwrap();
                (year, time(&r[1]).unwrap())
            })
            .collect(),
        linked_models: v["linked"].as_bool().unwrap(),
        models: pairs("models"),
        rental_districts: texts(&v["districts"]),
        rental_cities: texts(&v["cities"]),
        rental_buildings: texts(&v["buildings"]),
        // The recording is older than these pages.
        rental_sizes: Vec::new(),
    }
}

fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:x}")
}

/// `PAGES_XML_CASES` names another recording of the same shape: the whole one, `oracle/full/cases.jsonl.gz`.
#[test]
fn documents_as_typescript() {
    let fixed = statics();
    let recording = match std::env::var("PAGES_XML_CASES") {
        Ok(path) => unzip(&std::fs::read(path).unwrap()),
        Err(_) => unzip(include_bytes!(
            "../tests/fixtures/shared-pages-xml-cases.jsonl.gz"
        )),
    };
    let first = unzip(include_bytes!(
        "../tests/fixtures/shared-pages-xml-first.xml.gz"
    ));
    let mut compared = 0;
    let mut refused = 0;
    for (n, line) in recording.lines().enumerate() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (input, out) = (&case["in"], &case["out"]);
        if out.is_null() {
            // the loader's refusal: only without a snapshot, in `require`
            assert!(input["computedAt"].is_null() && input["mode"] == "require");
            refused += 1;
            continue;
        }
        let rows: Vec<DistrictRow> = list(&input["rows"])
            .iter()
            .map(|r| {
                let mut r = r.clone();
                for group in ["cells", "bands"] {
                    for (_, stats) in r[group].as_object_mut().unwrap() {
                        stats["nArea"] = 0.into();
                    }
                }
                serde_json::from_value(r).unwrap()
            })
            .collect();
        if !input["rentals"].is_null() && !input["computedAt"].is_null() {
            let curated = texts(&fixed["curated"]);
            let got = district_candidates(&rows, |slug| curated.iter().any(|c| c == slug));
            assert_eq!(got, texts(&input["asked"]), "case {n}");
        }
        let origin = input["host"].as_str().unwrap();
        let recorded = Recorded {
            origin,
            fixed: &fixed,
        };
        let got = assemble(origin, &data(input), &recorded).unwrap();
        if n == 0 {
            for (at, (a, b)) in got.xml.lines().zip(first.lines()).enumerate() {
                assert_eq!(a, b, "line {at}");
            }
            assert_eq!(got.xml, first);
        }
        if let Ok(path) = std::env::var("PAGES_XML_DUMP")
            && fnv(&got.xml) != text(&out["hash"])
        {
            std::fs::write(path, format!("{n}\n{}", got.xml)).unwrap();
        }
        assert_eq!(
            got.entries.len(),
            usize::try_from(out["entries"].as_u64().unwrap()).unwrap(),
            "case {n}"
        );
        assert_eq!(fnv(&got.xml), text(&out["hash"]), "case {n}");
        assert_eq!(got.frozen, texts(&out["frozen"]), "case {n}");
        compared += 1;
    }
    println!("compared {compared}, refused {refused}");
    assert!(compared > 50 && refused > 3, "{compared} {refused}");
}

/// The recording has a list of its own, so what the site itself hands over is held against the registry here.
#[test]
fn the_site_lists_its_live_guides_in_order_with_their_last_day() {
    let now = parse("2026-12-26T03:00:00Z").unwrap();
    #[allow(clippy::cast_possible_truncation)]
    let now = now as i64;
    let (listed, live) = (Site { origin: "" }.library(now), live_guides(now));
    assert_eq!(listed.len(), live.len());
    let (mut edited, mut as_published) = (0, 0);
    for ((lang, path, day), guide) in listed.iter().zip(live) {
        let folder = if guide.lang == Lang::En {
            "guides"
        } else {
            "huong-dan"
        };
        assert_eq!(
            (*lang, path),
            (guide.lang, &format!("/{folder}/{}", guide.slug))
        );
        let published = guide_dates(guide).published;
        match guide.updated.filter(|updated| *updated > published) {
            Some(updated) => {
                assert_eq!(day, updated);
                edited += 1;
            }
            None => {
                assert_eq!(day, published);
                as_published += 1;
            }
        }
    }
    assert!(edited > 0 && as_published > 0, "{edited} {as_published}");
}

/// As with the guides: what the site itself hands over is held against the registry.
#[test]
fn the_site_lists_its_live_tools_with_their_review_day() {
    let listed = Site { origin: "" }.tools();
    let live = live_tools();
    assert!(!listed.is_empty());
    assert_eq!(listed.len(), live.len());
    for ((slug, day), (tool, _)) in listed.iter().zip(live) {
        assert_eq!((slug.as_str(), day.as_str()), (tool.slug, tool.reviewed));
    }
}

#[test]
fn an_empty_origin_is_the_default() {
    assert_eq!(origin_of(None), "https://eno.vn");
    assert_eq!(origin_of(Some("")), "https://eno.vn");
    assert_eq!(
        origin_of(Some("http://localhost:3000/")),
        "http://localhost:3000/"
    );
}

#[test]
fn frozen_paths_as_typescript() {
    assert_eq!(rent_frozen_paths(), texts(&statics()["frozen"]));
}

#[test]
fn phone_guides_keep_the_registry_order() {
    let fixed = statics();
    let rows = phone_rows(&fixed);
    let lang = |code: &str| rows.iter().filter(|g| g.lang == code).collect::<Vec<_>>();
    let want: Vec<(String, String)> = Recorded {
        origin: "",
        fixed: &fixed,
    }
    .phone_guides();
    assert_eq!(registry_order(&lang("en"), &lang("vi")), want);
    assert!(want.len() > 30);
}

#[test]
fn landing_targets_set_only_what_is_read() {
    let mut paths = Vec::new();
    for landing in landings() {
        if let LandingRows::Rail(t) = landing.rows {
            assert!(t.subcategory_in.is_empty() && t.under_vnd.is_none());
            assert!(!t.access_trade_phones && t.brand_slug.is_none() && t.models.is_empty());
            assert!(t.model_prefix.is_none() && t.title_has.is_none() && t.attributes.is_empty());
            assert!(matches!(t.condition, None | Some("used")));
        }
        paths.push(landing.path);
    }
    assert_eq!(
        paths,
        [
            "housing-vietnam-expats",
            "iphone-18-vietnam",
            "iphone-18-pro-vietnam",
            "iphone-18-pro-max-vietnam",
            "iphone-duo-vietnam",
            "jobs-vietnam-expats",
            "moving-sales-vietnam",
            "wholesale-green-coffee-vietnam",
        ]
    );
}

/// A Prisma `where` over the two place columns, as the Rust scope of the same shape.
fn prisma(v: &Value) -> ListingWhere {
    let object = v.as_object().unwrap();
    let parts = |v: &Value| list(v).iter().map(prisma).collect::<Vec<_>>();
    let mut all: Vec<ListingWhere> = object
        .iter()
        .map(|(key, value)| match key.as_str() {
            "AND" => ListingWhere::And(parts(value)),
            "OR" => ListingWhere::Or(parts(value)),
            "NOT" => ListingWhere::Not(Box::new(prisma(value))),
            "district" | "location" => {
                let column = if key == "district" {
                    Column::District
                } else {
                    Column::Location
                };
                let test = match value {
                    Value::Null => Test::Null,
                    Value::String(s) => Test::Equals(Scalar::Text(s.clone())),
                    other if other.get("in").is_some() => {
                        Test::In(texts(&other["in"]).into_iter().map(Scalar::Text).collect())
                    }
                    other if other.get("startsWith").is_some() => Test::StartsWith {
                        text: text(&other["startsWith"]),
                        any_case: false,
                    },
                    other if other.get("endsWith").is_some() => Test::EndsWith {
                        text: text(&other["endsWith"]),
                        any_case: false,
                    },
                    other => Test::Contains {
                        text: text(&other["contains"]),
                        any_case: other["mode"] == "insensitive",
                    },
                };
                ListingWhere::Is(column, test)
            }
            other => panic!("{other}"),
        })
        .collect();
    if all.len() == 1 {
        all.remove(0)
    } else {
        ListingWhere::And(all)
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reads_as_typescript() {
    let url = std::env::var("PAGES_XML_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded: Value = serde_json::from_str(&unzip(include_bytes!(
        "../tests/fixtures/shared-pages-xml-db.json.gz"
    )))
    .unwrap();
    let tables = [
        "Category",
        "Profile",
        "Seller",
        "Handle",
        "ForumCommunity",
        "ForumPost",
        "Listing",
    ];
    let all = tables.map(|t| format!("\"{t}\"")).join(", ");
    sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {all} CASCADE")))
        .execute(&mut admin)
        .await
        .unwrap();
    for t in tables {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO "{t}" SELECT * FROM json_populate_recordset(NULL::"{t}", $1::text::json)"#
        )))
        .bind(recorded["tables"][t].to_string())
        .execute(&mut admin)
        .await
        .unwrap();
    }

    // `scope` and `scopeTeachers` as recorded: one desk, and the teachers' category.
    assert!(recorded["scope"].to_string().contains("desk"));
    let scope = ListingScope {
        seller: Some(SellerFilter {
            r#in: None,
            not_in: Some(vec!["desk".to_owned()]),
        }),
        category_not: Some("ct".to_owned()),
    };
    let with_teachers = ListingScope {
        category_not: None,
        ..scope.clone()
    };
    let now = DbTime::from_millis(recorded["now"].as_i64().unwrap()).unwrap();

    let want: Vec<(String, String)> = list(&recorded["categories"])
        .iter()
        .map(|r| (text(&r[0]), text(&r[1])))
        .collect();
    assert_eq!(read_categories(&db).await.unwrap(), want);

    let want: Vec<(String, Option<DbTime>)> = list(&recorded["categoryMax"])
        .iter()
        .map(|r| (text(&r[0]), time(&r[1])))
        .collect();
    assert_eq!(read_category_max(&db, &with_teachers).await.unwrap(), want);

    let topics = texts(&statics()["helpTopics"]);
    let topics: Vec<&str> = topics.iter().map(String::as_str).collect();
    // The two groupings under a plain predicate in the submitted filter's place, which is another unit's.
    let plain = r#"l."verified" AND l."status" = 'active' AND l."affiliateUrl" IS NULL"#;
    let want: Vec<(String, Option<String>, Option<DbTime>, i64)> = list(&recorded["combos"])
        .iter()
        .map(|r| {
            let district = r[1].as_str().map(str::to_owned);
            (text(&r[0]), district, time(&r[2]), r[3].as_i64().unwrap())
        })
        .collect();
    let mut got: Vec<_> = read_combos(&db, |q| {
        q.push(plain);
    })
    .await
    .unwrap()
    .into_iter()
    .map(|c| (c.category_id, c.district, c.max, c.count))
    .collect();
    // The TypeScript gives the groups in no order.
    let mut want = want;
    want.sort();
    got.sort();
    assert!(want.len() > 20);
    assert_eq!(got, want);
    let mut want: Vec<(String, Option<DbTime>)> = list(&recorded["sellerMax"])
        .iter()
        .map(|r| (text(&r[0]), time(&r[1])))
        .collect();
    let mut got = read_seller_max(&db, |q| {
        q.push(plain);
    })
    .await
    .unwrap();
    want.sort();
    got.sort();
    assert!(!want.is_empty());
    assert_eq!(got, want);

    let want: Vec<(String, Option<DbTime>, DbTime)> = list(&recorded["help"])
        .iter()
        .map(|r| (text(&r[0]), time(&r[1]), time(&r[2]).unwrap()))
        .collect();
    assert!(!want.is_empty());
    assert_eq!(read_help(&db, &topics).await.unwrap(), want);

    let ids = ["s4", "s1", "s3", "gone"].map(str::to_owned).to_vec();
    let want: Vec<(String, Option<String>)> = list(&recorded["sellers"])
        .iter()
        .map(|r| (text(&r[0]), r[1].as_str().map(str::to_owned)))
        .collect();
    assert_eq!(read_sellers(&db, ids).await.unwrap(), want);

    for (landing, want) in landings().iter().zip(list(&recorded["landing"])) {
        let got = read_landing(&db, &scope, &landing.rows, now).await.unwrap();
        assert_eq!(got.posted, time(&want[0]), "{}", landing.path);
        assert_eq!(got.updated, time(&want[1]), "{}", landing.path);
        assert_eq!(got.count, want[2].as_i64().unwrap(), "{}", landing.path);
    }

    for city in list(&recorded["cityCounts"]) {
        let province = text(&city[0]);
        let aliases = texts(&city[1]);
        let aliases: Vec<&str> = aliases.iter().map(String::as_str).collect();
        let got = count_province(&db, "cr", &scope, trim(&province), &aliases)
            .await
            .unwrap();
        assert_eq!(got, city[2].as_i64().unwrap(), "{province}");
    }

    let buildings = read_buildings(&db, "cr", &scope).await.unwrap();
    assert!(!buildings.is_empty());
    assert_eq!(buildings, texts(&recorded["buildings"]));

    for district in list(&recorded["districts"]) {
        let got = count_district(&db, "cr", &scope, &prisma(&district[1]))
            .await
            .unwrap();
        assert_eq!(got, district[2].as_i64().unwrap(), "{}", district[0]);
    }
}

fn sorted(xml: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = xml.lines().collect();
    lines.sort_unstable();
    lines
}

/// Without the help answers and the district pages: the TypeScript takes those rows as the database gives them, here they come by id.
fn ordered(xml: &str) -> Vec<&str> {
    let by_row = |line: &&str| {
        let path = line.split("https://eno.vn/").nth(1).unwrap_or_default();
        let path = path.split('<').next().unwrap_or_default();
        path.contains("help/") || path.contains("c/")
    };
    xml.lines().filter(|line| !by_row(line)).collect()
}

/// `oracle/e2e.ts` ran the whole TypeScript builder over these rows. Here is the same through [`build_pages_sitemap`]: every unit it calls is
/// the real one. `PAGES_XML_DB` is an EMPTY database of `fleetdb`; for a moment it lacks a column, so nothing else may use it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_whole_document_as_typescript() {
    let url = std::env::var("PAGES_XML_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded: Value = serde_json::from_str(&unzip(include_bytes!(
        "../tests/fixtures/shared-pages-xml-whole.json.gz"
    )))
    .unwrap();
    let mut run = async |sql: String, rows: Option<String>| {
        let query = sqlx::query(sqlx::AssertSqlSafe(sql));
        let query = match rows {
            Some(rows) => query.bind(rows),
            None => query,
        };
        query.execute(&mut admin).await.unwrap();
    };
    // Parents first.
    let tables = [
        "Category",
        "Profile",
        "Brand",
        "Seller",
        "Handle",
        "ForumCommunity",
        "ForumPost",
        "Listing",
        "PriceChange",
        "School",
        "SchoolAwardYear",
        "SchoolAward",
    ];
    let all = tables.map(|t| format!("\"{t}\"")).join(", ");
    run(format!("TRUNCATE {all} CASCADE"), None).await;
    for t in tables {
        let sql = format!(
            r#"INSERT INTO "{t}" SELECT * FROM json_populate_recordset(NULL::"{t}", $1::text::json)"#
        );
        run(sql, Some(recorded["tables"][t].to_string())).await;
    }

    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "support@eno.forum"),
    ];
    let config = Config::new(settings.map(|(k, v)| (k.to_owned(), v.to_owned())));
    let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    let scope = EditionScope::new(db.clone(), &edition);
    let now = DbTime::from_millis(recorded["now"].as_i64().unwrap()).unwrap();
    let model_pages = ModelPages::new(db.clone(), scope.clone());
    let districts = DistrictDirectory::new(db.clone(), scope.clone());
    let build = async |mode| {
        // Each time without a remembered snapshot.
        let rent_index = RentIndexLoader::new(db.clone(), Arc::new(scope.clone()));
        let deps = PagesSitemapDeps {
            cx: &cx,
            scope: &scope,
            rent_index: &rent_index,
            model_pages: &model_pages,
            districts: &districts,
            now,
        };
        let built = build_pages_sitemap(&deps, mode).await;
        // The snapshot takes the time from the clock: its stamp gives way to the one of the recording.
        let RentIndexLookup::Known(index) = rent_index.load(StaleMode::ServeStale).await else {
            return built;
        };
        let recorded = to_iso_string(now.millis() as f64).unwrap();
        built.map(|b| PagesSitemap {
            xml: b.xml.replace(&index.computed_at, &recorded),
            ..b
        })
    };

    let want = text(&recorded["xml"]);
    let mut known = 0;
    for mode in [RentIndexMode::Require, RentIndexMode::Optional] {
        let got = build(mode).await.unwrap();
        let (ours, theirs) = (sorted(&got.xml), sorted(&want));
        let only = |a: &[&str], b: &[&str]| {
            let lines = a.iter().filter(|line| !b.contains(line));
            lines
                .map(|line| line.chars().take(160).collect::<String>())
                .collect::<Vec<_>>()
        };
        let (more, missing) = (only(&ours, &theirs), only(&theirs, &ours));
        assert!(
            more.is_empty() && missing.is_empty(),
            "only here: {more:#?}\nonly in TypeScript: {missing:#?}"
        );
        assert_eq!(ours.len(), theirs.len());
        // Where the TypeScript asks for an order, the order is the same.
        assert_eq!(ordered(&got.xml), ordered(&want));
        assert!(got.frozen.is_empty());
        known = got.entries.len();
    }
    assert!(known > 2000);

    // Only the rent index reads this column.
    let rename =
        |from: &str, to: &str| format!(r#"ALTER TABLE "Listing" RENAME COLUMN "{from}" TO "{to}""#);
    run(rename("areaM2", "areaGone"), None).await;
    let frozen = build(RentIndexMode::Optional).await;
    let refused = build(RentIndexMode::Require).await;
    run(rename("areaGone", "areaM2"), None).await;
    let frozen = frozen.unwrap();
    let mut theirs: Vec<&str> = want
        .split_inclusive('\n')
        .filter(|line| line.starts_with("  <url>"))
        .collect();
    theirs = list(&recorded["left"])
        .iter()
        .map(|at| theirs[usize::try_from(at.as_u64().unwrap()).unwrap()])
        .collect();
    assert!(theirs.len() < known);
    assert_eq!(sorted(&frozen.entries.concat()), sorted(&theirs.concat()));
    assert_eq!(frozen.frozen, texts(&recorded["frozen"]));
    assert_eq!(recorded["refused"], "RentIndexUnavailable");
    assert!(matches!(
        refused,
        Err(PagesSitemapError::RentIndexUnavailable)
    ));
}

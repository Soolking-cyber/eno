//! The fixtures are recordings of the TypeScript (`oracle/pure.ts` with the reads replaced, `oracle/db.ts` on rows).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use eno_ads::bank_periods::BankPeriod;
use eno_base::edition::EditionConfig;
use eno_browse::listings_feed_payload::{FeedError, Feeds, Neighbours};
use eno_core::cx::Config;
use eno_db::{BoxFuture, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{Connection, PgConnection};

use super::*;
use crate::ucp_ad_item::{ad_title, period_title};
use crate::ucp_agent::{agent_profile_url, platform_profile_url};

const PURE: [&str; 5] = [
    include_str!("../tests/fixtures/ucp-pure-1.jsonl"),
    include_str!("../tests/fixtures/ucp-pure-2.jsonl"),
    include_str!("../tests/fixtures/ucp-pure-3.jsonl"),
    include_str!("../tests/fixtures/ucp-pure-4.jsonl"),
    include_str!("../tests/fixtures/ucp-pure-5.jsonl"),
];

fn cases() -> Vec<Value> {
    PURE.iter()
        .flat_map(|text| text.lines())
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect()
}

fn printed(v: &Value) -> String {
    js_compat::json::stringify(v).unwrap()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn row(v: &Value) -> ListingRow {
    ListingRow {
        id: text(v, "id").unwrap(),
        title: text(v, "title").unwrap(),
        price: v["price"].as_f64().unwrap(),
        price_unit: text(v, "price_unit").unwrap(),
        negotiable: v["negotiable"].as_bool().unwrap(),
        listing_type: text(v, "listing_type").unwrap(),
        condition: text(v, "condition"),
        location: text(v, "location"),
        district: text(v, "district"),
        city: text(v, "city"),
        category: text(v, "category").unwrap(),
        subcategory: text(v, "subcategory"),
        image: text(v, "image"),
        posted_at: text(v, "posted_at").unwrap(),
        sponsored: v["sponsored"].as_bool(),
        url: text(v, "url").unwrap(),
    }
}

fn detail(v: &Value) -> ListingDetail {
    let card = row(&{
        let mut v = v.clone();
        v["image"] = Value::Null;
        v
    });
    ListingDetail {
        id: card.id,
        title: card.title,
        description: text(v, "description").unwrap(),
        price: card.price,
        price_unit: card.price_unit,
        negotiable: card.negotiable,
        listing_type: card.listing_type,
        condition: card.condition,
        brand: None,
        model: None,
        location: card.location,
        district: card.district,
        city: card.city,
        category: card.category,
        subcategory: card.subcategory,
        images: v["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i.as_str().unwrap().to_owned())
            .collect(),
        posted_at: card.posted_at,
        status: text(v, "status").unwrap(),
        sponsored: card.sponsored,
        url: card.url,
    }
}

/// What the TypeScript's two extra reads answered in a world of the recording.
fn extra_of(world: &Value) -> Extra {
    let list = |key: &str| world[key].as_array().cloned().unwrap_or_default();
    let partners = list("partners")
        .iter()
        .filter_map(|p| {
            let policy = partner_return_policy(Some(p["sellerId"].as_str()?))?;
            Some((text(p, "id")?, policy))
        })
        .collect();
    let brands = list("brands")
        .iter()
        .map(|b| (text(b, "slug").unwrap(), text(b, "name").unwrap()))
        .collect();
    let rows = list("facts")
        .iter()
        .map(|f| {
            (
                text(f, "id").unwrap(),
                text(f, "brandSlug"),
                text(f, "model"),
                text(f, "attributes"),
            )
        })
        .collect();
    Extra {
        partners,
        facts: facts_of(rows, &brands),
    }
}

fn outcome(result: Result<Value, UcpRequestError>) -> Value {
    match result {
        Ok(out) => json!({ "ok": out }),
        Err(e) => json!({ "err": [e.code, e.message] }),
    }
}

fn period(v: &Value) -> BankPeriod {
    BankPeriod::parse(v.as_str().unwrap()).unwrap()
}

fn lang(v: &Value) -> Lang {
    if v == "vi" { Lang::Vi } else { Lang::En }
}

/// The reads of a lookup answered from a world, as the recording's replaced tools did.
fn answered(world: &Value, plan: LookupPlan, body: &Value) -> Value {
    let found: Vec<(String, Option<Row>)> = plan
        .goods
        .into_iter()
        .map(|id| {
            let row = world["detail"].get(&id).and_then(|l| sold_row(detail(l)));
            (id, row)
        })
        .collect();
    let ads: Vec<(Inputs, Option<AdTarget>)> = plan
        .ads
        .into_iter()
        .map(|(listing, inputs)| (inputs, ad_of(world, &listing)))
        .collect();
    let has_hits = found.iter().any(|(_, r)| r.is_some());
    let extra = if has_hits {
        extra_of(world)
    } else {
        Extra::default()
    };
    lookup_body(lang_of(body), &found, &ads, &extra)
}

fn ad_of(world: &Value, listing: &str) -> Option<AdTarget> {
    let l = detail(world["detail"].get(listing)?);
    let listed = |key: &str| {
        let ids = world[key].as_array().unwrap();
        ids.iter().any(|i| i == listing)
    };
    (l.status == "active" && !listed("noRow") && !listed("refused")).then(|| AdTarget {
        listing_id: l.id,
        title: l.title,
        image: l.images.into_iter().next(),
        url: l.url,
    })
}

#[test]
fn the_same_as_typescript() {
    let cases = cases();
    let worlds = cases[0][1].as_array().unwrap().clone();
    let look = worlds.last().unwrap();
    let mut wrong = Vec::new();
    let mut compared = 0;
    for case in &cases[1..] {
        let (kind, input, want) = (case[0].as_str().unwrap(), &case[1], &case[2]);
        let got = match kind {
            "url" => platform_profile_url(input.as_str().unwrap()).into(),
            "header" => agent_profile_url(input.as_str()).into(),
            "adid" => parse_ad_id(input.as_str().unwrap()).map_or(
                Value::Null,
                |(listing, p)| json!({ "listingId": listing, "period": p.map(BankPeriod::as_str) }),
            ),
            "period" => period_title(period(&input[0]), lang(&input[1])).into(),
            "ad" => {
                let t = &input[0];
                let target = AdTarget {
                    listing_id: text(t, "listingId").unwrap(),
                    title: text(t, "title").unwrap(),
                    image: text(t, "image"),
                    url: text(t, "url").unwrap(),
                };
                assert!(ad_title(&target.title, Lang::En).starts_with("Ad on eno.vn: "));
                let inputs: Option<Inputs> = input[2].as_array().map(|all| {
                    all.iter()
                        .map(|entry| {
                            let named = entry[1].as_array().unwrap().iter();
                            let named = named.map(|n| {
                                let how = if n["match"] == "exact" {
                                    "exact"
                                } else {
                                    "featured"
                                };
                                (text(n, "id").unwrap(), how)
                            });
                            (period(&entry[0]), named.collect())
                        })
                        .collect()
                });
                ad_product(&target, lang(&input[1]), inputs.as_ref())
            }
            "search" => {
                let world = &worlds[usize::try_from(input[1].as_u64().unwrap()).unwrap()];
                let mut asked = Value::Null;
                let answer = read_search(&input[0]).map(|request| {
                    asked = Value::Object(request.args.clone());
                    let search = &world["search"];
                    let out = SearchOut {
                        total: search["total"].as_i64().unwrap(),
                        listings: search["listings"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(row)
                            .collect(),
                        next_offset: search["next_offset"].as_i64(),
                        capped: false,
                    };
                    let rows = priced_rows(&out);
                    let extra = if rows.is_empty() {
                        Extra::default()
                    } else {
                        extra_of(world)
                    };
                    search_body(request, out.total, out.next_offset, &rows, &extra)
                });
                let mut got = outcome(answer);
                got["asked"] = asked;
                // The recording writes `asked` first; compare it apart.
                let ordered = |v: &Value| {
                    let rest = v.get("ok").or_else(|| v.get("err")).unwrap();
                    format!("{}|{}", printed(&v["asked"]), printed(rest))
                };
                compared += 1;
                if ordered(&got) != ordered(want) {
                    wrong.push(format!(
                        "{kind} {input}\n got {}\n want {}",
                        ordered(&got),
                        ordered(want)
                    ));
                }
                continue;
            }
            "lookup" => outcome(read_ids(input).map(|plan| answered(look, plan, input))),
            "product" => outcome(
                product_id(input)
                    .map(|id| {
                        let lang = lang_of(input);
                        if let Some((listing, _)) = parse_ad_id(id) {
                            return ad_answer(id, lang, ad_of(look, &listing).as_ref());
                        }
                        let row = look["detail"].get(id).and_then(|l| sold_row(detail(l)));
                        let extra = if row.is_some() {
                            extra_of(look)
                        } else {
                            Extra::default()
                        };
                        product_body(id, lang, row.as_ref(), &extra)
                    })
                    .map(|body| {
                        let status = 200;
                        json!({ "status": status, "body": body })
                    }),
            ),
            // Compared alone, below.
            "profile" => continue,
            "error" => ucp_error("c", "x", "y"),
            // Replayed beside the agent, or on a database.
            "profiledoc" | "nourl" => continue,
            _ => panic!("{kind}"),
        };
        compared += 1;
        if printed(&got) != printed(want) {
            wrong.push(format!("{kind} {input}\n got {got}\n want {want}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(6)].join("\n")
    );
    assert!(compared > 250, "{compared}");
}

#[test]
fn the_profile_as_typescript() {
    let cases = cases();
    let case = cases.iter().find(|c| c[0] == "profile").unwrap();
    let mut settings = vec![("NEXT_PUBLIC_APP_URL", "https://eno.vn")];
    for _ in 0..2 {
        let config = Config::new(
            settings
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        );
        let got = ucp_profile(&Site::from_config(&config));
        assert_eq!(printed(&got), printed(&case[2]));
        // Without the setting the site's own address is taken.
        settings.clear();
    }
}

/// The detail read asks the feed nothing, and the recording's searches show no ad.
struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, eno_ads::serve::AdPick> {
        unreachable!("no ads are asked")
    }
}

/// The service's side of the database. With `UCP_TEST_DATABASE_LOGIN` (`name:password`, from `oracle/role.sh`) it has the rights
/// that `grants.toml` gives and no more; else it is the owner.
fn service(url: &str) -> DbConfig {
    let Ok(login) = std::env::var("UCP_TEST_DATABASE_LOGIN") else {
        return DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    };
    let (name, _) = login.split_once(':').unwrap();
    eprintln!("as {name}");
    DbConfig::new(&url.replacen("//postgres@", &format!("//{login}@"), 1)).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_as_typescript_on_rows() {
    let url = std::env::var("UCP_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let lines: Vec<Value> = [
        include_str!("../tests/fixtures/ucp-db-1.jsonl"),
        include_str!("../tests/fixtures/ucp-db-2.jsonl"),
    ]
    .iter()
    .flat_map(|t| t.lines())
    .map(|line| js_compat::json::parse(line).unwrap())
    .collect();

    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query(r#"TRUNCATE "Listing", "Seller", "Profile", "Category", "Brand" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    for sql in lines[0][1].as_array().unwrap() {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    let db = eno_db::Db::open(&service(&url)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            [
                ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
                ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
                ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.com"),
            ]
            .map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let edition = EditionConfig::from_env(|key| cx.config.get(key).map(str::to_owned)).unwrap();
    let scope = EditionScope::new(db, &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let catalog = Catalog::new(&cx, scope, feeds);

    let mut wrong = Vec::new();
    for case in &lines[1..] {
        let (name, body) = (case[0].as_str().unwrap(), &case[1]);
        let result = match name {
            "ucpSearch" => ucp_search(&catalog, body).await,
            "ucpLookup" => ucp_lookup(&catalog, body).await,
            _ => ucp_product(&catalog, body)
                .await
                .map(|body| json!({ "status": 200, "body": body })),
        };
        let got = match result {
            Ok(out) => json!({ "ok": out }),
            Err(CatalogError::Request(e)) => json!({ "err": [e.code, e.message] }),
            Err(CatalogError::Internal(e)) => json!({ "err": ["internal", e.to_string()] }),
        };
        if printed(&got) != printed(&case[2]) {
            wrong.push(format!("{name} {body}\n got {got}\n want {}", case[2]));
        }
        // The checkout's own door answers the same.
        if let Some(id) = body.get("id").and_then(Value::as_str)
            && let Some((listing, _)) = parse_ad_id(id)
        {
            let alone = crate::ucp_ad_item::ad_target(&cx, &listing).await.unwrap();
            assert_eq!(
                alone.is_some(),
                case[2]["ok"]["body"].get("product").is_some(),
                "{id}"
            );
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
    assert_eq!(lines.len(), 42);
}

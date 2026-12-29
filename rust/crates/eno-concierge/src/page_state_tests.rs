#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Mutex;

use eno_base::types::{CardSeller, ListingCategory};
use serde_json::json;
use tokio::sync::Notify;

use super::*;

/// Recorded from the TypeScript by `w/area-concierge-5/oracle/page.ts`: the input, the stand-ins' data, the answer, the params of
/// every feed read and the words the spelling was asked for, one case a line.
const PARTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

/// A card from the JSON the TypeScript was handed.
pub(super) fn card(v: &Value) -> SerializedListingCard {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let given = |k: &str| v[k].as_str().map(str::to_owned);
    let flag = |k: &str| v[k].as_bool().unwrap_or_default();
    let category = |k: &str| v["category"][k].as_str().unwrap_or_default().to_owned();
    SerializedListingCard {
        id: text("id"),
        seller_id: text("sellerId"),
        title: text("title"),
        title_vi: given("titleVi"),
        price: v["price"].as_f64().unwrap_or_default(),
        price_unit: text("priceUnit"),
        is_partner_booking: flag("isPartnerBooking"),
        is_sponsored: false,
        listing_type: text("listingType"),
        job_type: None,
        job_employer: None,
        job_pay: None,
        identity_mark: v["identityMark"].as_bool(),
        teacher_proof: None,
        teacher_subjects: None,
        photo_focus_y: None,
        home_facts: None,
        currency: text("currency"),
        negotiable: false,
        prev_price: None,
        urgent: false,
        urgent_until: None,
        location: text("location"),
        district: given("district"),
        city: text("city"),
        lat: None,
        lng: None,
        building_key: None,
        subcategory_slug: given("subcategorySlug"),
        images: Vec::new(),
        video: None,
        brand_slug: given("brandSlug"),
        model: given("model"),
        condition: given("condition"),
        good_price: flag("goodPrice"),
        verified: true,
        posted_at: String::new(),
        is_new: false,
        saved_count: 0,
        contact_count: 0,
        category: ListingCategory {
            id: category("id"),
            name: category("name"),
            name_vi: category("nameVi"),
            slug: category("slug"),
            icon: category("icon"),
            color: category("color"),
        },
        seller: CardSeller {
            trust_score: 0,
            is_business: false,
            official_partner: false,
            unrated: false,
        },
        match_class: None,
        title_i18n: None,
        ad_id: None,
    }
}

fn extra(v: &Value) -> RowExtra {
    let t = &v["teacherProfile"];
    RowExtra {
        attributes: v["attributes"].as_str().map(str::to_owned),
        facet_tokens: v["facetTokens"].as_str().map(str::to_owned),
        teacher: t.is_object().then(|| TeacherExtra {
            hide_from_search: t["hideFromSearch"].as_bool().unwrap(),
            cover_open: t["coverOpen"].as_bool().unwrap_or_default(),
            cover_rate_vnd: t["coverRateVnd"]
                .as_i64()
                .map(|n| i32::try_from(n).unwrap()),
            expected_salary_m: t["expectedSalaryM"].as_f64(),
            job_types: serde_json::from_value(t["jobTypes"].clone()).unwrap_or_default(),
        }),
    }
}

/// The stand-in of the oracle: what the feed, the rows and the spelling answer, and what they were asked.
#[derive(Default)]
struct World {
    data: Value,
    sent: Mutex<Vec<Vec<(String, String)>>>,
    asked: Mutex<Vec<String>>,
    /// The feed waits for this when there is one.
    gate: Option<Arc<Notify>>,
}

impl PageSource for World {
    fn feed(&self, params: Query) -> BoxFuture<'_, Result<FeedView, String>> {
        let pairs = params.iter().map(|(k, v)| (k.to_owned(), v.to_owned()));
        self.sent.lock().unwrap().push(pairs.collect());
        Box::pin(async move {
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            let retry = &self.data["retry"];
            let data = if retry.is_object() && params.get("q") == retry["q"].as_str() {
                retry
            } else {
                &self.data
            };
            let offset = params.get("offset").unwrap();
            if self.data["failAt"].as_str() == Some(offset) {
                return Err("feed down".to_owned());
            }
            let pool = &self.data["pool"];
            let cards = data["pages"][offset].as_array().into_iter().flatten();
            Ok(FeedView {
                total: data["total"].as_i64().unwrap(),
                inferred_district: self.data["inferred"].as_str().map(str::to_owned),
                listings: cards
                    .map(|i| card(&pool[usize::try_from(i.as_u64().unwrap()).unwrap()]))
                    .collect(),
            })
        })
    }

    fn correct(&self, q: String) -> BoxFuture<'_, Option<String>> {
        self.asked.lock().unwrap().push(q);
        let found = self.data["correct"].as_str().map(str::to_owned);
        Box::pin(async move { found })
    }

    fn listing(
        &self,
        _: String,
    ) -> BoxFuture<'_, Result<Option<(SerializedListingCard, RowExtra)>, String>> {
        let row = &self.data["row"];
        let found = row.is_object().then(|| {
            let at = usize::try_from(row["card"].as_u64().unwrap()).unwrap();
            (card(&self.data["pool"][at]), extra(&row["extra"]))
        });
        Box::pin(async move { Ok(found) })
    }

    fn rows(&self, ids: Vec<String>) -> BoxFuture<'_, Result<HashMap<String, RowExtra>, String>> {
        Box::pin(async move {
            if self.data["rowsFail"] == json!(true) {
                return Err("rows down".to_owned());
            }
            let rows = self.data["extras"].as_array().into_iter().flatten();
            // As `new Map`: a later row of one id wins.
            Ok(rows
                .filter_map(|r| {
                    let id = r["id"].as_str()?.to_owned();
                    ids.contains(&id).then(|| (id, extra(r)))
                })
                .collect())
        })
    }
}

fn opts<'a>(lang: &'a str, hidden: &'a [String]) -> PageOpts<'a> {
    PageOpts {
        lang,
        timeout_ms: None,
        cards: None,
        rate_max: None,
        hidden,
    }
}

fn world(data: Value) -> (Arc<World>, PageReader) {
    let world = Arc::new(World {
        data,
        ..World::default()
    });
    (world.clone(), PageReader::with_source(world))
}

#[tokio::test]
async fn as_the_typescript() {
    let mut files: Vec<_> = std::fs::read_dir(PARTS)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with("area-concierge-5-page-")
        })
        .collect();
    files.sort();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for file in files {
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let (world, reader) = world(case["world"].clone());
            let hidden: Vec<String> =
                serde_json::from_value(case["hidden"].clone()).unwrap_or_default();
            let o = PageOpts {
                cards: case["cards"].as_u64().map(|n| usize::try_from(n).unwrap()),
                rate_max: case["rateMax"].as_f64(),
                // The stand-ins never wait, but a loaded machine can.
                timeout_ms: Some(60_000),
                ..opts(case["lang"].as_str().unwrap(), &hidden)
            };
            let href = case["href"].as_str().unwrap();
            let got = reader.page_state_for(href, o).await;
            let got = js_compat::json::stringify(&got).unwrap();
            let got: Value = serde_json::from_str(&got).unwrap();
            let sent = json!(*world.sent.lock().unwrap());
            let asked = json!(*world.asked.lock().unwrap());
            // Text, so that the order of the keys counts.
            let want = (&case["out"], &case["sent"], &case["asked"]);
            let got = (&got, &sent, &asked);
            let (got, want) = (json!(got).to_string(), json!(want).to_string());
            if got != want {
                wrong.push(format!("{href}\n got {got}\nwant {want}"));
            }
            checked += 1;
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {checked} differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
    );
    assert!(checked > 150, "{checked}");
}

fn teachers() -> Value {
    json!({"total": 4, "pages": {}, "pool": []})
}

const TEACHERS: &str = "/?category=teachers&attr_workIn=d1";

fn feed_reads(world: &World) -> usize {
    world.sent.lock().unwrap().len()
}

#[tokio::test(start_paused = true)]
async fn a_late_read_goes_on_into_the_cache() {
    let gate = Arc::new(Notify::new());
    let world = Arc::new(World {
        data: teachers(),
        gate: Some(gate.clone()),
        ..World::default()
    });
    let reader = PageReader::with_source(world.clone());
    let o = PageOpts {
        timeout_ms: Some(5),
        ..opts("en", &[])
    };
    let first = reader.page_state_for(TEACHERS, o.clone()).await;
    assert_eq!(first.total, None);
    assert_eq!(first.keep, Some(IndexMap::new()));
    assert_eq!(
        first.summary,
        "Explorer · category teachers · filters workIn=d1 · results not counted"
    );
    gate.notify_one();
    let second = reader.page_state_for(TEACHERS, o).await;
    assert_eq!(second.total, Some(4));
    assert_eq!(feed_reads(&world), 1);
}

#[tokio::test(start_paused = true)]
async fn one_view_one_read_for_a_minute() {
    let (world, reader) = world(teachers());
    reader.page_state_for(TEACHERS, opts("en", &[])).await;
    let other = "/?attr_workIn=d1&category=teachers&utm_source=zalo#listings";
    let state = reader.page_state_for(other, opts("en", &[])).await;
    assert_eq!((feed_reads(&world), state.href.as_str()), (1, other));
    // A budget of nothing still takes a read that has landed.
    let none = PageOpts {
        timeout_ms: Some(0),
        ..opts("en", &[])
    };
    assert_eq!(reader.page_state_for(TEACHERS, none).await.total, Some(4));
    tokio::time::advance(Duration::from_millis(61_000)).await;
    reader.page_state_for(TEACHERS, opts("en", &[])).await;
    assert_eq!(feed_reads(&world), 2);
}

#[tokio::test]
async fn a_failed_read_is_asked_again() {
    let (world, reader) = world(json!({"total": 4, "pool": [], "failAt": "0"}));
    for reads in 1..=2 {
        let state = reader.page_state_for(TEACHERS, opts("en", &[])).await;
        assert_eq!(state.total, None);
        assert_eq!(feed_reads(&world), reads);
    }
}

#[tokio::test]
async fn blocked_sets_never_share_a_read() {
    let (world, reader) = world(teachers());
    let hundred: Vec<String> = (0..100).map(|i| format!("s{i:03}")).collect();
    let mut more = hundred.clone();
    more.push("zzz".to_owned());
    for hidden in [&hundred, &more, &hundred] {
        reader.page_state_for(TEACHERS, opts("en", hidden)).await;
    }
    assert_eq!(feed_reads(&world), 2);
}

#[tokio::test]
async fn a_remembered_state() {
    let (world, reader) = world(teachers());
    let explorer = |href: &str, total| PageState {
        kind: "explorer".to_owned(),
        total,
        ..other(href, "kept".to_owned())
    };
    // Without a language the pinned path gives one; an explorer view without its count is not kept.
    reader.remember_page_state(&explorer("/?category=jobs", None), None, &[]);
    reader.remember_page_state(&explorer(TEACHERS, Some(9)), None, &[]);
    reader.remember_page_state(&explorer("/listings/abc", Some(1)), None, &[]);
    let kept = reader.page_state_for(TEACHERS, opts("vi", &[])).await;
    assert_eq!((kept.summary.as_str(), feed_reads(&world)), ("kept", 0));
    assert_eq!(reader.0.cache().len(), 1);
    // The oldest goes first past two hundred.
    for i in 0..201 {
        let listing = other(&format!("/listings/l{i}"), "kept".to_owned());
        reader.remember_page_state(&listing, Some("en"), &[]);
    }
    let cache = reader.0.cache();
    assert_eq!(cache.len(), CACHE_MAX);
    assert!(!cache.contains_key("listing en l0"));
    assert!(cache.contains_key("listing en l1") && cache.contains_key("listing en l200"));
}

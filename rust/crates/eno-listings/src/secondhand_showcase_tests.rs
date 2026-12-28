//! The recorded TypeScript answers (`oracle/pure.ts`). `ENO_SHOWCASE_CASES` names the whole recording (only with the real `clean`).
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

/// The fixture lines of one function: its arguments and what TypeScript answered.
pub(crate) fn cases(names: &[&str]) -> Vec<(String, Value, Value)> {
    let whole = std::env::var("ENO_SHOWCASE_CASES")
        .ok()
        .map(|p| std::fs::read_to_string(p).unwrap());
    let text = whole.unwrap_or_else(|| {
        [
            include_str!("../tests/fixtures/shared-lib-50-pages.jsonl"),
            include_str!("../tests/fixtures/shared-lib-50-rows.jsonl"),
            include_str!("../tests/fixtures/shared-lib-50-pure.jsonl"),
        ]
        .concat()
    });
    let found: Vec<_> = text
        .lines()
        .map(|line| serde_json::from_str::<(String, Value, Value)>(line).unwrap())
        .filter(|(name, _, _)| names.contains(&name.as_str()))
        .collect();
    assert!(!found.is_empty(), "no cases of {names:?}");
    found
}

/// As `JSON.stringify` would write it, read back.
pub(crate) fn js<T: Serialize>(value: &T) -> Value {
    serde_json::from_str(&js_compat::json::stringify(value).unwrap()).unwrap()
}

fn verdict_json(v: &Verdict) -> Value {
    let mut out = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            out.insert(key.to_owned(), value);
        }
    };
    match v {
        Verdict::Available {
            reason,
            price,
            name,
            moved_to,
        } => {
            put("state", Some(json!("available")));
            put("reason", Some(json!(reason)));
            put("price", price.map(|p| js(&p)));
            put("name", name.as_ref().map(|n| json!(n)));
            put("movedTo", moved_to.as_ref().map(|n| json!(n)));
        }
        Verdict::Unavailable { reason, name } => {
            put("state", Some(json!("unavailable")));
            put("reason", Some(json!(reason)));
            put("name", name.as_ref().map(|n| json!(n)));
        }
        Verdict::Unknown {
            reason,
            blocked,
            follow_up,
        } => {
            put("state", Some(json!("unknown")));
            put("reason", Some(json!(reason)));
            put("blocked", blocked.then(|| json!(true)));
            put("followUp", follow_up.as_ref().map(|n| json!(n)));
        }
    }
    Value::Object(out)
}

fn answered(result: Result<Verdict, RuleError>) -> Value {
    match result {
        Ok(v) => json!({ "ok": verdict_json(&v) }),
        Err(_) => json!({ "throws": true }),
    }
}

fn page(v: &Value) -> PageRead {
    let text = |key: &str| v[key].as_str().unwrap().to_owned();
    PageRead {
        url: text("url"),
        status: u16::try_from(v["status"].as_u64().unwrap()).unwrap(),
        final_url: text("finalUrl"),
        html: text("html"),
        error: v["error"].as_str().map(str::to_owned),
    }
}

#[test]
fn the_constants_are_the_type_scripts() {
    let (_, _, want) = cases(&["constants"]).remove(0);
    let caps: Vec<Value> = SHELF_CAPS
        .iter()
        .map(|c| json!({ "shelf": c.shelf, "subcategory": c.subcategory, "sellers": c.sellers, "perSeller": c.per_seller, "total": c.total }))
        .collect();
    let got = json!({
        "perCategory": SHOWCASE_PER_CATEGORY, "targets": CATEGORY_TARGETS, "shelves": SHOWCASE_SHELVES, "caps": caps,
        "pool": CAP_POOL_TABLE, "swing": MAX_PRICE_SWING, "budget": CANDIDATE_BUDGET, "retiring": RETIRING_REASONS,
        "dependent": RULE_DEPENDENT,
    });
    assert_eq!(got, want["ok"]);
}

#[test]
fn shelves_are_keyed_and_sized_alike() {
    for (name, args, want) in cases(&["shelfKey", "shelfTarget"]) {
        let got = if name == "shelfKey" {
            json!(shelf_key(args[0].as_str(), args[1].as_str()))
        } else {
            json!(shelf_target(args[0].as_str().unwrap()))
        };
        assert_eq!(got, want["ok"], "{args}");
    }
}

#[test]
fn a_page_is_classified_alike() {
    for (name, args, want) in cases(&["productPage", "followUp"]) {
        let got = if name == "productPage" {
            answered(try_classify_product_page(
                &page(&args[0]),
                args[1].as_str().unwrap(),
            ))
        } else {
            answered(try_classify_follow_up(
                args[0].as_str().unwrap(),
                &page(&args[1]),
                &page(&args[2]),
            ))
        };
        assert_eq!(got, want, "{args}");
    }
}

#[test]
fn a_feed_row_is_classified_alike() {
    for (_, args, want) in cases(&["feedRow"]) {
        let f = &args[0];
        let set = |v: &Value| -> Option<HashSet<String>> {
            v.as_array()
                .map(|a| a.iter().map(|x| x.as_str().unwrap().to_owned()).collect())
        };
        let feed = FeedFacts {
            complete: f["complete"].as_bool().unwrap(),
            by_id: f["byId"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| (e[0].as_str().unwrap().to_owned(), e[1].clone()))
                .collect(),
            seen: set(&f["seen"]).unwrap(),
            sold_ids: set(&f["soldIds"]),
            sold_unknown: set(&f["soldUnknown"]),
        };
        let got = classify_feed_row(&feed, args[1].as_str().unwrap())
            .map_or_else(|| json!("absent"), |v| verdict_json(&v));
        assert_eq!(got, want["ok"], "{args}");
    }
}

#[test]
fn an_api_row_is_classified_alike() {
    for (_, args, want) in cases(&["apiRow"]) {
        let r = &args[0];
        let read = ApiRead {
            status: r["status"].as_f64().unwrap(),
            json: r["json"]
                .as_object()
                .map(|m| m.clone().into_iter().collect()),
            error: r["error"].as_str().map(str::to_owned),
        };
        let signals: Option<ShowcaseSignals> = serde_json::from_value(args[1].clone()).unwrap();
        let got = answered(try_classify_api_row(&read, signals.as_ref()));
        assert_eq!(got, want, "{args}");
    }
}

#[test]
fn titles_score_alike() {
    for (name, args, want) in cases(&["score", "same"]) {
        let (a, b) = (args[0].as_str(), args[1].as_str());
        if name == "same" {
            assert_eq!(json!(same_item(a, b)), want["ok"], "{args}");
            continue;
        }
        let got = match try_same_item_score(a, b) {
            Ok(score) => json!({ "ok": js(&score) }),
            Err(_) => json!({ "throws": true }),
        };
        assert_eq!(got, want, "{args}");
    }
}

#[test]
fn a_price_moves_alike() {
    let number = |v: &Value| match v.as_str() {
        Some(text) => Some(js_compat::number::from_text(text)),
        None => v.as_f64(),
    };
    for (_, args, want) in cases(&["price"]) {
        let d = price_decision(number(&args[0]).unwrap(), number(&args[1]));
        let got = json!({ "next": d.next.map(to_string), "refused": d.refused });
        assert_eq!(got, want["ok"], "{args}");
    }
}

#[test]
fn what_type_script_throws_on_is_never_a_reason_to_retire() {
    let read = ApiRead {
        status: 200.0,
        json: Some(IndexMap::from([("variants".to_owned(), json!([null]))])),
        error: None,
    };
    assert!(try_classify_api_row(&read, None).is_err());
    assert_eq!(
        classify_api_row(&read, None),
        unknown("rule-error: a key read from null")
    );
    assert_eq!(same_item_score(Some("&#x110000; a"), Some("b")), 0.5);
    assert!(!same_item(Some("&#x110000; a"), Some("b")));
}

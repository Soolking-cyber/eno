#![allow(clippy::unwrap_used, clippy::panic)]
//! Recorded from the TypeScript by `w/area-concierge-1/oracle/actions.ts`: `[action, page, lang, answer]` a line, without what is default.

use eno_base::taxonomy::subcategories_for;
use serde_json::json;

use super::*;

const CASES: [&str; 6] = [
    include_str!("../tests/fixtures/area-concierge-1-actions-hand-1.jsonl"),
    include_str!("../tests/fixtures/area-concierge-1-actions-hand-2.jsonl"),
    include_str!("../tests/fixtures/area-concierge-1-actions-hand-3.jsonl"),
    include_str!("../tests/fixtures/area-concierge-1-actions-sweep-1.jsonl"),
    include_str!("../tests/fixtures/area-concierge-1-actions-random-1.jsonl"),
    include_str!("../tests/fixtures/area-concierge-1-actions-random-2.jsonl"),
];

/// `IDS` of the script.
fn offered() -> HashSet<String> {
    let long = format!("c{}", "a".repeat(31));
    let ids = [
        "cmabcdefghijklmnopqrstuv",
        "c12345678901234567890",
        "../admin",
        "cshort",
        "cABCDEFGHIJKLMNOPQRSTUV",
        &long,
    ];
    ids.map(str::to_owned).into()
}

fn text(of: &Value, name: &str, default: &str) -> String {
    of[name].as_str().unwrap_or(default).to_owned()
}

fn map(of: &Value) -> Option<Filters> {
    let pairs = of.as_object()?.iter();
    Some(
        pairs
            .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
            .collect(),
    )
}

pub(crate) fn action(a: &Value) -> ConciergeAction {
    let filters = a["filters"].as_array().into_iter().flatten();
    ConciergeAction {
        kind: text(a, "kind", "browse"),
        mode: text(a, "mode", "replace"),
        category: text(a, "category", ""),
        subcategory: text(a, "subcategory", ""),
        filters: filters
            .map(|f| json!({ "key": f[0], "value": f[1] }))
            .collect(),
        search: text(a, "search", ""),
        target: text(a, "target", ""),
    }
}

fn page(p: &Value) -> PageState {
    let nullable = |name: &str| p[name].as_str().map(str::to_owned);
    PageState {
        href: text(p, "href", "/"),
        kind: serde_json::from_value(text(p, "kind", "other").into()).unwrap(),
        category: nullable("category"),
        subcategory: nullable("subcategory"),
        filters: map(&p["filters"]).unwrap_or_default(),
        search: text(p, "search", ""),
        keep: map(&p["keep"]),
        ..PageState::default()
    }
}

/// As the TypeScript answers it: what is absent there is absent here.
fn shown(a: Option<ResolvedAction>) -> Value {
    match a {
        None => Value::Null,
        Some(ResolvedAction::Listing { href, label }) => {
            json!({ "kind": "listing", "href": href, "label": label })
        }
        Some(ResolvedAction::Page {
            href,
            label,
            closes,
        }) => json!({ "kind": "page", "href": href, "label": label, "closes": closes }),
        Some(ResolvedAction::Browse {
            href,
            label,
            category,
            partial,
            rate_max,
        }) => {
            let mut all =
                json!({ "kind": "browse", "href": href, "label": label, "category": category });
            if partial {
                all["partial"] = true.into();
            }
            if let Some(cap) = rate_max {
                all["rateMax"] = cap.into();
            }
            all
        }
    }
}

fn check<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    let ids = offered();
    let (mut checked, mut wrong) = (0, Vec::new());
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let lang = case[2].as_str().unwrap();
        let got = resolve_action(&action(&case[0]), &page(&case[1]), lang, &ids);
        let got = shown(got);
        if got != case[3] {
            wrong.push(format!("{line}\n  got {got}"));
        }
        checked += 1;
    }
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {checked}:\n{}",
        wrong.len(),
        first.join("\n")
    );
    checked
}

#[test]
fn an_action_lands_where_the_typescript_sends_it() {
    assert!(check(CASES.iter().flat_map(|file| file.lines())) > 1_000);
}

/// `ACTIONS_FULL=<oracle/full/actions.jsonl, unpacked>`: every case the script made.
#[test]
#[ignore = "needs the full recording"]
fn every_recorded_action() {
    let file = std::env::var("ACTIONS_FULL").unwrap();
    let all = std::fs::read_to_string(file).unwrap();
    assert!(check(all.lines()) > 40_000);
}

/// ⛔ Each option the catalog offers narrows the feed by itself, on every shelf it is offered on.
#[test]
fn every_option_of_every_open_shelf_reaches_the_address() {
    let mut checked = 0;
    for category in crate::categories::concierge_categories() {
        let aisles = subcategories_for(category).iter().map(|s| s.slug.as_str());
        for aisle in aisles.filter(|s| !is_hidden_subcategory(s)).chain([""]) {
            let view = View::new(category, aisle.to_owned());
            let options = view
                .facets
                .iter()
                .flat_map(|f| f.options.iter().map(move |o| (f, o)));
            for (f, o) in options {
                let from = From::Action;
                let kept = view.catalog_value(&f.key, &o.value, from);
                assert_eq!(
                    kept.as_ref(),
                    Some(&o.value),
                    "{category} {aisle} {}",
                    f.key
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 500);
}

#[test]
fn the_tables_read() {
    assert!(DISTRICTS.len() > 20);
    assert_eq!(district_slug_label("d2"), "District 2 (Thu Duc)");
    assert_eq!(district_slug_label("cau-giay_x 2b"), "Cau Giay_x 2b");
    assert!(LETTER.is_some() && NOT_A_SEARCH.is_some());
}

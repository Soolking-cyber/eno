#![allow(clippy::unwrap_used)]

use std::cell::RefCell;

use eno_base::guides_registry::guides;
use js_compat::intl::{Locale, format_number};
use serde_json::json;

use super::*;
use crate::agent_search_intent::tests::cases;

const NOW: i64 = 1_798_000_000_000;

/// `formatMoneyFull(n, '₫', 'en')`, until `eno_base::vnd` has its body.
fn money(n: f64) -> String {
    format!("{} đ", format_number(number::round(n), Locale::En, 0, 0))
}

fn listings(value: &Value) -> Vec<AgentListing> {
    serde_json::from_value(value.clone()).unwrap()
}

fn plain(value: &impl Serialize) -> Value {
    let text = js_compat::json::stringify(value).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The search over a list of the recording's own, so that a new guide changes the site and not this comparison. All of them were live at
/// `NOW`, none at the other moment.
fn hits(q: &str, now: i64) -> Vec<GuideHit> {
    const LIST: &str = include_str!("../tests/fixtures/shared-lib-4-guides.json");
    let list: Vec<(String, String, String, String)> = serde_json::from_str(LIST).unwrap();
    let list = list.into_iter().map(|(title, url, blurb, lang)| GuideHit {
        title,
        url,
        blurb,
        lang: if lang == "en" { Lang::En } else { Lang::Vi },
    });
    best_guides(q, list.filter(|_| now == NOW), AGENT_GUIDES_MAX)
}

/// What the site itself searches: its live guides, each under its own title.
#[test]
fn a_guide_of_the_registry_is_found_by_its_title_once_it_is_live() {
    let find = |q: &str, now| {
        let now = DbTime::from_millis(now).unwrap();
        match_guides(q, guides(), now, usize::MAX)
    };
    let shown = eno_base::guides_registry::live_guides(NOW);
    for guide in shown.iter().step_by(40) {
        let title = guide_label(guide.slug);
        let hits = find(title, NOW);
        let url = format!("https://eno.vn{}", guide_path(guide.slug, guide.lang));
        let hit = hits.iter().find(|hit| hit.url == url).unwrap();
        assert_eq!((hit.title.as_str(), hit.lang), (title, guide.lang));
        assert_eq!(hit.blurb, guide_blurb(guide.slug));
        assert!(find(title, 1_780_000_000_000).is_empty(), "{title}");
    }
}

#[test]
fn as_typescript() {
    let mut seen = std::collections::BTreeMap::new();
    let kept = include_str!("../tests/fixtures/shared-lib-4-search.jsonl");
    for case in cases("search", kept) {
        let kind = case["f"].as_str().unwrap();
        let q = case["q"].as_str();
        let sp = || js_compat::url::parse_query(case["sp"].as_str().unwrap());
        let got = match kind {
            "query" => {
                let body = &case["body"];
                let body = body[0].as_str().zip(body[1].as_str());
                json!(read_query(q, body))
            }
            "parts" => plain(&query_parts(q.unwrap())),
            "relaxed" => json!(relaxed_queries(q.unwrap(), RELAXED_MAX)),
            "passage" => json!(passage(&listings(&json!([case["l"]]))[0], &money)),
            "url" => {
                let paging = read_paging(&sp());
                let state: Option<Vec<(String, String)>> =
                    serde_json::from_value(case["state"].clone()).unwrap();
                let state: Option<Vec<(&str, String)>> = state
                    .as_ref()
                    .map(|s| s.iter().map(|(k, v)| (k.as_str(), v.clone())).collect());
                let offset = case["offset"].as_f64().unwrap();
                let url = agent_search_url(
                    "https://eno.vn",
                    q.unwrap(),
                    offset,
                    &paging,
                    state.as_deref(),
                );
                plain(&json!([paging.offset, paging.limit, paging.by_page, url]))
            }
            "guides" => {
                let hits = hits(q.unwrap(), case["now"].as_i64().unwrap());
                let hit = |h: &GuideHit| {
                    let lang = if h.lang == Lang::En { "en" } else { "vi" };
                    json!([h.title, h.url, h.blurb, lang])
                };
                json!(hits.iter().map(hit).collect::<Vec<_>>())
            }
            "render" => {
                let o = &case["opts"];
                let text = |key: &str| o[key].as_str().map(str::to_owned);
                let opts = RenderOpts {
                    offset: o["offset"].as_f64().unwrap_or(0.0),
                    more: text("more"),
                    capped: o["capped"] == true,
                    close: serde_json::from_value(o["close"].clone()).unwrap(),
                    notice: text("notice"),
                    read: serde_json::from_value::<Option<_>>(o["read"].clone())
                        .unwrap()
                        .unwrap_or_default(),
                    words: text("words").unwrap_or_default(),
                    raw: text("raw").unwrap_or_default(),
                };
                let guides = case["guides"].as_str().map_or(Vec::new(), |q| hits(q, NOW));
                let total = case["total"].as_f64().unwrap();
                json!(render(
                    q.unwrap(),
                    &listings(&case["listings"]),
                    total,
                    &guides,
                    &opts,
                    &money
                ))
            }
            other => unreachable!("{other}"),
        };
        assert_eq!(got, case["out"], "{case}");
        *seen.entry(kind.to_owned()).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 7, "{seen:?}");
}

/// The searches TypeScript made, in their order, and what each found.
#[tokio::test]
async fn fallback_as_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib-4-fallback.jsonl");
    let mut closes = 0;
    for case in cases("fallback", kept) {
        let calls = RefCell::new(case["calls"].as_array().unwrap().iter());
        let search = async |q: &str, offset: f64| {
            let call = calls.borrow_mut().next().cloned().unwrap();
            assert_eq!(
                (q, offset),
                (call[0].as_str().unwrap(), call[1].as_f64().unwrap())
            );
            serde_json::from_value::<AgentPage>(call[2].clone()).map_err(|_| "it failed")
        };
        let paging = AgentPaging {
            offset: case["offset"].as_f64().unwrap(),
            limit: 10,
            by_page: true,
        };
        let more = |q: &str, offset: f64| format!("{q}@{offset}");
        let q = case["q"].as_str().unwrap();
        let got = search_with_fallback(q, &paging, search, more).await;
        match got {
            Ok((page, close)) => {
                assert_eq!(plain(&page), case["out"][0], "{q}");
                assert_eq!(plain(&close), case["out"][1], "{q}");
                closes += usize::from(close.is_some());
            }
            Err(_) => assert!(case["out"].is_null(), "{q}"),
        }
        assert!(calls.into_inner().next().is_none(), "{q}");
    }
    assert!(closes > 10, "{closes}");
}

#[tokio::test]
async fn a_body_is_read_up_to_its_cap() {
    let read = |bytes: &'static [u8], max| read_capped(Body::from(bytes), max);
    assert_eq!(read(b"", 0).await.unwrap().unwrap(), "");
    assert_eq!(read(b"abc", 3).await.unwrap().unwrap(), "abc");
    assert_eq!(read(b"abcd", 3).await.unwrap(), None);
    assert_eq!(
        read(b"\xef\xbb\xbfa\xff", 9).await.unwrap().unwrap(),
        "a\u{fffd}"
    );
}

#[test]
fn money_as_in_typescript() {
    for n in [0.4, 1.0, 1234.5, 6_500_000.0, 1e11] {
        assert_eq!(format_money_full(n, "₫", MoneyLocale::En), money(n));
    }
}

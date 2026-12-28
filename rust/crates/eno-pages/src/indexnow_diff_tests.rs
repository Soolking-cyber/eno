//! Held to `src/lib/indexnow-diff.ts`: the fixtures are that module's own answers.

use serde_json::json;

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../tests/fixtures/shared-lib-23-", $name, ".json"))
    };
}

fn read<T: serde::de::DeserializeOwned>(text: &str) -> T {
    serde_json::from_str(text).unwrap()
}

/// As TypeScript holds it: `JSON.stringify` prints 3 for 3.0.
fn js<T: Serialize>(v: &T) -> Value {
    serde_json::from_str(&js_compat::json::stringify(v).unwrap()).unwrap()
}

#[test]
fn addresses() {
    let sets: Vec<Vec<String>> = read(fixture!("frozen-sets"));
    let cases: Vec<(String, bool, Vec<bool>, Option<String>)> = read(fixture!("urls"));
    let mut wrong = Vec::new();
    for (loc, eligible, frozen, path) in cases {
        let ours: Vec<bool> = sets.iter().map(|set| is_frozen(&loc, set)).collect();
        let our_path = Url::parse(&loc).ok().map(|u| u.path().to_owned());
        if is_eligible_url(&loc) != eligible || ours != frozen || our_path != path {
            wrong.push(format!(
                "{loc:?}: {} {ours:?} {our_path:?}, TypeScript {eligible} {frozen:?} {path:?}",
                is_eligible_url(&loc)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn sitemaps() {
    type Case = (String, Vec<(String, String)>, usize, Vec<String>);
    for (xml, urls, raw, index) in read::<Vec<Case>>(fixture!("xml")) {
        let (ours, count) = parse_urlset(&xml);
        assert_eq!(ours.into_iter().collect::<Vec<_>>(), urls, "{xml:?}");
        assert_eq!(count, raw, "{xml:?}");
        assert_eq!(parse_sitemap_index(&xml), index, "{xml:?}");
    }
}

#[test]
fn stored_values() {
    type Case = (Value, bool, Option<Vec<String>>, Option<Value>);
    for (value, snapshot, keys, hold) in read::<Vec<Case>>(fixture!("stored")) {
        let ours = as_snapshot(&value);
        assert_eq!(ours.is_some(), snapshot, "{value}");
        let ours = ours.map(|s| sorted(s.urls.into_keys().collect()));
        assert_eq!(ours, keys, "{value}");
        // TypeScript returns the value itself; ours adds the three unchecked fields where they are absent. A continued hold
        // writes all three again.
        let strip = |mut h: Value| {
            if let Some(map) = h.as_object_mut() {
                for key in ["reason", "lastAt", "overlap"] {
                    map.remove(key);
                }
            }
            h
        };
        assert_eq!(
            as_hold(&value).map(|h| strip(js(&h))),
            hold.map(strip),
            "{value}"
        );
    }
}

fn diff_json(d: &Diff) -> Value {
    json!({
        "added": d.added, "changed": d.changed, "removed": d.removed, "next": d.next,
        "prevCount": d.prev_count, "currCount": d.curr_count, "frozenKept": d.frozen_kept,
    })
}

fn plan_json(plan: &RunPlan) -> Value {
    match plan {
        RunPlan::Baseline { next, count } => {
            json!({ "kind": "baseline", "next": next, "count": count })
        }
        RunPlan::ManualRebaseline { next, diff } => {
            json!({ "kind": "manual-rebaseline", "next": next, "diff": diff_json(diff) })
        }
        RunPlan::Send {
            url_list,
            next,
            diff,
        } => {
            json!({ "kind": "send", "urlList": url_list, "next": next, "diff": diff_json(diff) })
        }
        RunPlan::Trip { hold, diff } => {
            json!({ "kind": "trip", "hold": js(hold), "diff": diff_json(diff) })
        }
        RunPlan::AutoRebaseline {
            url_list,
            hold,
            next,
            diff,
        } => json!({
            "kind": "auto-rebaseline", "urlList": url_list, "hold": js(hold), "next": next, "diff": diff_json(diff),
        }),
    }
}

/// Every run of the oracle: baseline, the guard, the hold over churn, frozen paths, random ones. `null` = TypeScript threw.
#[test]
fn runs() {
    type Case = (
        Value,
        Vec<(String, String)>,
        Vec<String>,
        Value,
        i64,
        bool,
        Value,
    );
    let files = [
        fixture!("runs-0"),
        fixture!("runs-1"),
        fixture!("runs-2"),
        fixture!("runs-3"),
        fixture!("runs-4"),
        fixture!("runs-5"),
        fixture!("runs-6"),
        fixture!("runs-7"),
    ];
    let mut seen = HashSet::new();
    let mut count = 0;
    for file in files {
        for (prev, curr, frozen, hold, now, rebaseline, expected) in read::<Vec<Case>>(file) {
            let prev = as_snapshot(&prev);
            let curr: IndexMap<String, String> = curr.into_iter().collect();
            let hold = as_hold(&hold);
            let now = DbTime::from_millis(now).unwrap();
            let plan = plan_run(
                prev.as_ref(),
                &curr,
                &frozen,
                hold.as_ref(),
                now,
                rebaseline,
            );
            let ours = plan.map_or(Value::Null, |p| plan_json(&p));
            seen.insert(ours["kind"].as_str().unwrap_or("throws").to_owned());
            assert_eq!(ours, expected, "run {count}");
            count += 1;
        }
    }
    assert_eq!(seen.len(), 6, "{seen:?}");
}

#[test]
fn batches_of_ten_thousand() {
    let list = vec![String::new(); 20_001];
    let sizes: Vec<usize> = batches(&list).map(<[String]>::len).collect();
    assert_eq!(sizes, [10_000, 10_000, 1]);
    assert_eq!(batches(&[]).count(), 0);
}

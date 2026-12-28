//! `src/lib/rum/ops.ts`; unit `area:page-speed#1`, note `area-page-speed-1.md`.
//!
//! A beacon → the +1s (and, for a CLS or INP that grew later, the −1/+1 moves) it is allowed to make. Pure: no I/O, no clock.
//! ⛔ Nothing the client sent is stored as sent: every label is checked against a closed set and every number becomes a bucket id.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::signup_prompt::{ContextClass, vn_day};
use eno_core::{
    rum_shared::{
        RUM_APP_CACHE, RUM_COLOS, RUM_EDGE_STATES, RUM_LCP_KINDS, RUM_MAX, RUM_MAX_NAVS,
        RUM_VERSION, RumScale, bucket_of, cls_part_of, memory_tier, one_of, rum_route,
    },
    rum_store::RumOp,
};
use js_compat::number::round;
use serde_json::{Map, Value};

/// Most ops one beacon keeps.
pub const RUM_MAX_OPS: usize = 24 + RUM_MAX_NAVS;

/// The longest a later beacon may come after the first, in ms.
const MAX_AGE: f64 = 86_400_000.0;

const VIETNAM_MS: f64 = 7.0 * 3_600_000.0;

/// A JSON number from 0 to `max`; a string never.
fn num(v: Option<&Value>, max: f64) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0 && *n <= max)
}

/// In the units of the buckets: CLS is stored × 1000.
fn bucket(scale: RumScale, v: f64) -> i32 {
    let scaled = if scale == RumScale::Cls {
        round(v * 1000.0)
    } else {
        v
    };
    bucket_of(scale, scaled)
}

fn row(family: &str, dims: &str, bucket: i32, delta: i64, day: Option<&str>) -> RumOp {
    RumOp {
        family: family.to_owned(),
        dims: dims.to_owned(),
        bucket,
        delta,
        day: day.map(str::to_owned),
    }
}

/// +1 on the bucket of `v`, on the day the beacon arrives.
fn add(ops: &mut Vec<RumOp>, family: &str, dims: &str, scale: RumScale, v: f64) {
    ops.push(row(family, dims, bucket(scale, v), 1, None));
}

/// Two values of a `[before, after]` pair; `None` for anything but an array of two.
fn pair(v: Option<&Value>) -> Option<(&Value, &Value)> {
    match v?.as_array()?.as_slice() {
        [before, after] => Some((before, after)),
        _ => None,
    }
}

/// The page view's numbers that were accepted.
#[derive(Default)]
struct Got {
    ttfb: Option<f64>,
    lcp: Option<f64>,
    cls: Option<f64>,
    hyd: Option<f64>,
}

/// What the first beacon says about the page view.
fn view(ops: &mut Vec<RumOp>, b: &Map<String, Value>, route: &str, rc: &str) {
    let mut got = Got::default();
    if let Some(m) = b.get("m").and_then(Value::as_object) {
        let mut take = |name: &str, max: f64, scale: RumScale| {
            let v = num(m.get(name), max)?;
            add(ops, name, rc, scale, v);
            Some(v)
        };
        got.ttfb = take("ttfb", RUM_MAX.ttfb, RumScale::Ttfb);
        take("fcp", RUM_MAX.fcp, RumScale::Ms);
        got.lcp = take("lcp", RUM_MAX.lcp, RumScale::Ms);
        got.cls = take("cls", RUM_MAX.cls, RumScale::Cls);
        take("inp", RUM_MAX.inp, RumScale::Inp);
        got.hyd = take("hyd", RUM_MAX.hyd, RumScale::Ms);
    }
    if got.hyd.is_none()
        && let Some(hx) = num(b.get("hx"), RUM_MAX.hydx)
    {
        add(ops, "hydx", rc, RumScale::Ms, hx);
    }
    if let Some(ttfb) = got.ttfb {
        edge(ops, b, route, ttfb);
    }
    if let Some(lcp) = got.lcp
        && let Some(kind) = one_of(&RUM_LCP_KINDS, b.get("lk"))
    {
        add(ops, "lcpk", &format!("{route}|{kind}"), RumScale::Ms, lcp);
    }
    if let Some(cls) = got.cls
        && let Some(part) = cls_part_of(b.get("ck"))
    {
        add(ops, "clsk", &format!("{rc}|{part}"), RumScale::Cls, cls);
    }
    if let Some(tier) = memory_tier(b.get("dm")) {
        if let Some(lcp) = got.lcp {
            add(ops, "dev", &format!("lcp|{tier}"), RumScale::Ms, lcp);
        }
        if let Some(hyd) = got.hyd {
            add(ops, "dev", &format!("hyd|{tier}"), RumScale::Ms, hyd);
        }
    }
}

/// What answered the document, and how long the box took where the view waited for it.
fn edge(ops: &mut Vec<RumOp>, b: &Map<String, Value>, route: &str, ttfb: f64) {
    let state = one_of(&RUM_EDGE_STATES, b.get("e")).unwrap_or("NONE");
    // A data centre means something only for a live answer.
    let colo = if matches!(state, "BROWSER" | "NONE") {
        "none"
    } else {
        one_of(&RUM_COLOS, b.get("o")).unwrap_or("other")
    };
    add(
        ops,
        "edge",
        &format!("{colo}|{state}"),
        RumScale::Ttfb,
        ttfb,
    );
    if !matches!(state, "MISS" | "DYN" | "PASS" | "ORIGIN") {
        return;
    }
    if let Some(d) = num(b.get("d"), RUM_MAX.origin)
        && state != "ORIGIN"
    {
        add(ops, "origin", state, RumScale::Origin, d);
    }
    if let Some(a) = num(b.get("a"), RUM_MAX.app) {
        let cache = one_of(&RUM_APP_CACHE, b.get("nc")).unwrap_or("none");
        add(ops, "app", &format!("{route}|{cache}"), RumScale::Origin, a);
    }
}

/// A later beacon: CLS or INP grew after the first was sent, so the view moves from its old bucket to the new one.
fn moves(ops: &mut Vec<RumOp>, u: &Map<String, Value>, rc: &str, day: Option<&str>) {
    let metrics = [
        ("cls", RUM_MAX.cls, RumScale::Cls),
        ("inp", RUM_MAX.inp, RumScale::Inp),
    ];
    for (metric, max, scale) in metrics {
        let Some((first, second)) = pair(u.get(metric)) else {
            continue;
        };
        let Some(after) = num(Some(second), max) else {
            continue;
        };
        let before = num(Some(first), max);
        if !first.is_null() && before.is_none() {
            continue;
        }
        if before.is_some_and(|before| after <= before) {
            continue;
        }
        let to = bucket(scale, after);
        let from = before.map(|before| bucket(scale, before));
        match from {
            None => ops.push(row(metric, rc, to, 1, day)),
            Some(from) if from != to => {
                ops.push(row(metric, rc, from, -1, day));
                ops.push(row(metric, rc, to, 1, day));
            }
            Some(_) => {}
        }
        if scale == RumScale::Cls {
            part_move(ops, u.get("ck"), rc, from, to, day);
        }
    }
}

/// The part that moved goes with the CLS value: out of the part and bucket it was counted under, into those of now.
fn part_move(
    ops: &mut Vec<RumOp>,
    ck: Option<&Value>,
    rc: &str,
    from: Option<i32>,
    to: i32,
    day: Option<&str>,
) {
    let Some((old, new)) = pair(ck) else {
        return;
    };
    let Some(now) = cls_part_of(Some(new)) else {
        return;
    };
    // The part and the bucket the view was counted under, where it was counted under one.
    let counted = match from {
        Some(from) if !old.is_null() => {
            // An old part that does not validate names no row to take the view out of, so nothing moves.
            let Some(part) = cls_part_of(Some(old)) else {
                return;
            };
            Some((part, from))
        }
        _ => None,
    };
    if counted.is_some_and(|(part, from)| part == now && from == to) {
        return;
    }
    if let Some((part, from)) = counted {
        ops.push(row("clsk", &format!("{rc}|{part}"), from, -1, day));
    }
    ops.push(row("clsk", &format!("{rc}|{now}"), to, 1, day));
}

/// The visit: its seconds on screen and the further pages opened in it. First seen (+1), then moved as they grow.
fn visit(
    ops: &mut Vec<RumOp>,
    b: &Map<String, Value>,
    rc: &str,
    first_beacon: bool,
    day: Option<&str>,
) {
    let fields = [
        ("stay", "st", RUM_MAX.stay, RumScale::Stay),
        ("steps", "sp", RUM_MAX.steps, RumScale::Steps),
    ];
    for (family, key, max, scale) in fields {
        let Some((first, second)) = pair(b.get(key)) else {
            continue;
        };
        let Some(after) = num(Some(second), max) else {
            continue;
        };
        // A first value rides on the first beacon only, a move on a later one only.
        if first.is_null() != first_beacon {
            continue;
        }
        if first.is_null() {
            add(ops, family, rc, scale, after);
            continue;
        }
        let Some(before) = num(Some(first), max) else {
            continue;
        };
        let (from, to) = (bucket(scale, before), bucket(scale, after));
        if to > from {
            ops.push(row(family, rc, from, -1, day));
            ops.push(row(family, rc, to, 1, day));
        }
    }
}

/// `rumOps`: the ops a beacon makes, or `None` when it is not a beacon at all (not an object, another version, an unknown page kind).
/// A bad field is dropped on its own; the rest still counts.
#[must_use]
pub fn rum_ops(body: &Value, now_ms: i64) -> Option<Vec<RumOp>> {
    let b = body.as_object()?;
    if b.get("v").and_then(Value::as_f64) != Some(f64::from(RUM_VERSION)) {
        return None;
    }
    let route = rum_route(b.get("r"))?;
    let class = ContextClass::parse(b.get("c"));
    let rc = format!("{route}|{}", class.as_str());
    let mut ops = Vec::new();
    view(&mut ops, b, route, &rc);

    let first_beacon = b.get("m").is_some_and(Value::is_object);
    // The day of the first beacon, so that a move across Vietnamese midnight lowers the bucket that was raised. `new Date` cuts
    // the fraction off the sum, which is positive.
    let day = num(b.get("ua"), MAX_AGE).map(|age| {
        let local = (now_ms as f64 - age + VIETNAM_MS).trunc();
        vn_day((local - VIETNAM_MS) as i64)
    });
    let day = day.as_deref();
    if let Some(u) = b.get("u").and_then(Value::as_object)
        && !first_beacon
    {
        moves(&mut ops, u, &rc, day);
    }
    visit(&mut ops, b, &rc, first_beacon, day);

    // Soft navigations, each to its own page kind; the first eight entries, good or not.
    if let Some(navs) = b.get("n").and_then(Value::as_array) {
        for nav in navs.iter().take(RUM_MAX_NAVS) {
            let Some((target, ms)) = pair(Some(nav)) else {
                continue;
            };
            let (Some(target), Some(ms)) = (rum_route(Some(target)), num(Some(ms), RUM_MAX.nav))
            else {
                continue;
            };
            let dims = format!("{target}|{}", class.as_str());
            add(&mut ops, "nav", &dims, RumScale::Ms, ms);
        }
    }
    ops.truncate(RUM_MAX_OPS);
    Some(ops)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `{"b": body text, "n": now, "o": ops or null}` a line, as `oracle/ops.ts` recorded them: the crafted ones, then random ones.
    const CRAFTED: &str = include_str!("../tests/fixtures/area-page-speed-1-ops.jsonl");
    const RANDOM: &str = include_str!("../tests/fixtures/area-page-speed-1-ops-random.jsonl");

    fn compact(ops: Option<Vec<RumOp>>) -> Value {
        let row = |o: RumOp| json!([o.family, o.dims, o.bucket, o.delta, o.day]);
        ops.map_or(Value::Null, |ops| ops.into_iter().map(row).collect())
    }

    /// The number of cases and the lines answered differently.
    fn replay(recorded: &str) -> (usize, Vec<String>) {
        let mut cases = 0;
        let mut wrong = Vec::new();
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let body = js_compat::json::parse(case["b"].as_str().unwrap()).unwrap();
            let got = compact(rum_ops(&body, case["n"].as_i64().unwrap()));
            cases += 1;
            if got != case["o"] {
                wrong.push(format!("{line} => {got}"));
            }
        }
        (cases, wrong)
    }

    #[test]
    fn every_recorded_beacon_makes_the_ops_of_typescript() {
        // `PAGE_SPEED_FULL` names the unpacked full recording of `oracle/full`.
        let full = std::env::var("PAGE_SPEED_FULL")
            .ok()
            .map(|path| std::fs::read_to_string(path).unwrap());
        let sets = [
            (Some(CRAFTED), 140),
            (Some(RANDOM), 100),
            (full.as_deref(), 30_000),
        ];
        for (recorded, least) in sets {
            let Some(recorded) = recorded else { continue };
            let (cases, wrong) = replay(recorded);
            assert!(cases >= least, "{cases}");
            assert!(
                wrong.is_empty(),
                "{} of {cases} wrong: {:#?}",
                wrong.len(),
                &wrong[..wrong.len().min(10)]
            );
        }
    }
}

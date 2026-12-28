//! `src/lib/price-histogram.ts`; unit `shared:lib#41`, note `shared-lib-41.md`.
//!
//! The server half only. The functions the price panel runs in the browser (`countInRange`, `parseHistogram`,
//! `histogramBars` and the rest) stay TypeScript.
//!
//! The numbers are `f64`: write the answer with `js_compat::json::stringify`, which prints `120000` and not `120000.0`.
#![warn(clippy::all, clippy::todo)]

use js_compat::number;
use serde::Serialize;

/// The mantissas of one decade.
const MANTISSAS: [f64; 10] = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0];

#[derive(Clone, Debug)]
pub struct PriceGroup {
    pub price: f64,
    pub count: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceHistogram {
    pub total: i64,
    pub min: f64,
    pub max: f64,
    pub edges: Vec<f64>,
    pub counts: Vec<i64>,
    pub at_edge: Vec<i64>,
    pub at_min: i64,
    pub at_max: i64,
}

/// mantissa × 10^k without the binary noise.
fn nice(k: f64, mantissa: f64) -> f64 {
    number::from_text(&number::to_precision(mantissa * 10f64.powf(k), 12))
}

/// `Number.isInteger`.
fn usable(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

/// The nice log-spaced edges covering `[min, max]`; empty when either is not finite.
#[must_use]
pub fn nice_edges(min: f64, max: f64) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    let lo = min.min(max).max(0.0);
    let hi = min.max(max).max(0.0);
    if lo == hi {
        return vec![lo, hi];
    }

    let start = lo.max(1.0);
    let mut k = start.log10().floor();
    if 10f64.powf(k + 1.0) <= start {
        k += 1.0;
    }
    if 10f64.powf(k) > start {
        k -= 1.0;
    }
    // The last usable nice value at or below `start`.
    let mut i = 0;
    for (j, mantissa) in MANTISSAS.iter().enumerate() {
        let v = nice(k, *mantissa);
        if v <= start && usable(v) {
            i = j;
        }
    }

    let mut edges = if lo < 1.0 { vec![0.0] } else { Vec::new() };
    // The first decade begins at `i`, every later one at its first mantissa.
    let mut first = i;
    loop {
        for mantissa in MANTISSAS.iter().skip(first) {
            let v = nice(k, *mantissa);
            // Past the largest double the edges end below `hi`.
            if v.is_infinite() {
                return edges;
            }
            if usable(v) {
                edges.push(v);
                if v >= hi {
                    return edges;
                }
            }
        }
        first = 0;
        k += 1.0;
    }
}

/// The bin a price falls in: `[edges[i], edges[i+1])`, the last one closed; out of range clamps. `edges` has two or more.
fn bin_of(edges: &[f64], price: f64) -> usize {
    let last = edges.len().saturating_sub(2);
    if edges.get(last).is_some_and(|e| price >= *e) {
        return last;
    }
    if edges.get(1).is_some_and(|e| price < *e) {
        return 0;
    }
    // The largest i with edges[i] <= price.
    let (mut a, mut b) = (0, last);
    while a < b {
        let m = (a + b).div_ceil(2);
        if edges.get(m).is_some_and(|e| *e <= price) {
            a = m;
        } else {
            b = m - 1;
        }
    }
    a
}

/// Listings per bin for grouped prices.
#[must_use]
pub fn bin_counts(groups: &[PriceGroup], edges: &[f64]) -> Vec<i64> {
    if edges.len() < 2 {
        return Vec::new();
    }
    let mut counts = vec![0; edges.len() - 1];
    for g in groups {
        if let Some(n) = counts.get_mut(bin_of(edges, g.price)) {
            *n += g.count;
        }
    }
    counts
}

/// Listings priced exactly at each edge.
#[must_use]
pub fn edge_counts(groups: &[PriceGroup], edges: &[f64]) -> Vec<i64> {
    edges
        .iter()
        .map(|e| {
            groups
                .iter()
                .filter(|g| g.price == *e)
                .map(|g| g.count)
                .sum()
        })
        .collect()
}

/// `groupBy price` rows in, the response body out.
#[must_use]
pub fn build_histogram(groups: &[PriceGroup]) -> PriceHistogram {
    let rows: Vec<PriceGroup> = groups
        .iter()
        .filter(|g| g.price.is_finite() && g.count > 0)
        .cloned()
        .collect();
    if rows.is_empty() {
        return PriceHistogram {
            total: 0,
            min: 0.0,
            max: 0.0,
            edges: Vec::new(),
            counts: Vec::new(),
            at_edge: Vec::new(),
            at_min: 0,
            at_max: 0,
        };
    }
    let total = rows.iter().map(|g| g.count).sum();
    let min = rows.iter().fold(f64::INFINITY, |m, g| m.min(g.price));
    let max = rows.iter().fold(f64::NEG_INFINITY, |m, g| m.max(g.price));
    let at = |price: f64| {
        rows.iter()
            .filter(|g| g.price == price)
            .map(|g| g.count)
            .sum()
    };
    let edges = nice_edges(min, max);
    PriceHistogram {
        total,
        min,
        max,
        counts: bin_counts(&rows, &edges),
        at_edge: edge_counts(&rows, &edges),
        at_min: at(min),
        at_max: at(max),
        edges,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use js_compat::json;
    use serde_json::Value;

    /// A number of a fixture; the ones JSON cannot carry are words.
    fn num(v: &Value) -> f64 {
        v.as_str()
            .map_or_else(|| v.as_f64().unwrap(), number::from_text)
    }

    #[test]
    fn edges_as_the_typescript_makes_them() {
        let mut lines = 0;
        for line in include_str!("../tests/fixtures/price_nice_edges.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let got = nice_edges(num(&case["min"]), num(&case["max"]));
            assert_eq!(
                json::stringify(&got).unwrap(),
                case["out"].as_str().unwrap(),
                "{line}"
            );
            lines += 1;
        }
        assert!(lines > 150);
    }

    #[test]
    fn histogram_bytes_as_the_typescript_writes_them() {
        let mut lines = 0;
        for line in include_str!("../tests/fixtures/price_histogram.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let groups: Vec<PriceGroup> = case["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| PriceGroup {
                    price: num(&g[0]),
                    count: g[1].as_i64().unwrap(),
                })
                .collect();
            assert_eq!(
                json::stringify(&build_histogram(&groups)).unwrap(),
                case["out"].as_str().unwrap(),
                "{line}"
            );
            lines += 1;
        }
        assert!(lines > 50);
    }

    #[test]
    fn the_largest_doubles_end() {
        assert!(!nice_edges(1.0, f64::MAX).is_empty());
    }
}

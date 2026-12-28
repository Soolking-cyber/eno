//! Which answer of OpenStreetMap is the area that was asked for, and how much of its outline is kept (`geo-boundary.ts`, where the
//! reasons are written down).

use std::f64::consts::PI;

use js_compat::{number::round, value::to_number};
use serde_json::{Map, Value, json};

use crate::names::{Kind, Patterns, bare, one_spaced};
use js_compat::text::trim;

/// In degrees, about 20 m.
const TOLERANCE: f64 = 0.0002;

/// Where the TypeScript code throws a `TypeError`: the answer has another shape than the service promises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WrongShape;

/// `value[key]`, or `value?.[key]`.
pub(crate) fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object()?.get(key)
}

/// `value ?? fallback`: null and undefined alike.
pub(crate) fn given(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

fn is(value: Option<&Value>, text: &str) -> bool {
    value.and_then(Value::as_str) == Some(text)
}

fn fold(s: &str) -> String {
    trim(&one_spaced(&bare(s))).to_owned()
}

/// The outline of the one result that is this area, or none. A guess is never drawn.
pub(crate) fn pick<'a>(
    patterns: &Patterns,
    results: &'a Value,
    kind: Kind,
    expected: &str,
    province: &str,
) -> Result<Option<&'a Value>, WrongShape> {
    let (expected, province) = (fold(expected), fold(province));
    let mut named: Vec<(&Value, String)> = Vec::new();
    let mut wrong = false;
    for result in results.as_array().ok_or(WrongShape)? {
        if result.is_null() {
            return Err(WrongShape);
        }
        let shape = field(result, "geojson").and_then(|outline| field(outline, "type"));
        if !is(field(result, "category"), "boundary")
            || !(is(shape, "Polygon") || is(shape, "MultiPolygon"))
        {
            continue;
        }
        let display = match given(field(result, "display_name")) {
            None => "",
            Some(Value::String(text)) => text,
            // Only a result that got this far is looked at, and a later null still counts.
            Some(_) => {
                wrong = true;
                continue;
            }
        };
        let first = display.split(',').next().unwrap_or_default();
        if kind == Kind::District && patterns.ward_level.find(trim(first)).is_some() {
            continue;
        }
        let got = fold(first);
        let ends = |long: &str, short: &str| {
            long.strip_suffix(short)
                .is_some_and(|rest| rest.ends_with(' '))
        };
        if got == expected || ends(&got, &expected) || ends(&expected, &got) {
            named.push((result, fold(display)));
        }
    }
    if wrong {
        return Err(WrongShape);
    }
    let of_type = |kind: &str, near: bool| {
        named
            .iter()
            .filter(|(_, display)| !near || display.contains(&province))
            .find(|(result, _)| is(field(result, "type"), kind))
    };
    let choose = |near: bool| {
        of_type("administrative", near).or_else(|| {
            (kind == Kind::District)
                .then(|| of_type("historic", near))
                .flatten()
        })
    };
    let chosen = choose(true).or_else(|| choose(false));
    Ok(chosen.and_then(|(result, _)| field(result, "geojson")))
}

/// The outline with fewer points: `{type, coordinates}`.
pub(crate) fn simplify(outline: &Value) -> Result<Option<Value>, WrongShape> {
    let coordinates = field(outline, "coordinates")
        .and_then(Value::as_array)
        .ok_or(WrongShape);
    let kind = field(outline, "type");
    let coordinates: Vec<Value> = if is(kind, "Polygon") {
        simplify_rings(coordinates?)?
    } else if is(kind, "MultiPolygon") {
        coordinates?
            .iter()
            .map(|polygon| {
                let rings = polygon.as_array().ok_or(WrongShape)?;
                simplify_rings(rings).map(Value::Array)
            })
            .collect::<Result<_, _>>()?
    } else {
        return Ok(None);
    };
    let mut out = Map::new();
    out.insert("type".to_owned(), json!(kind));
    out.insert("coordinates".to_owned(), Value::Array(coordinates));
    Ok(Some(Value::Object(out)))
}

fn simplify_rings(rings: &[Value]) -> Result<Vec<Value>, WrongShape> {
    rings
        .iter()
        .map(|ring| match ring.as_array() {
            Some(points) if points.len() >= 4 => simplify_ring(points).map(Value::Array),
            _ => Ok(ring.clone()),
        })
        .collect()
}

/// Ramer-Douglas-Peucker. One that would end with fewer than four points is kept whole.
fn simplify_ring(ring: &[Value]) -> Result<Vec<Value>, WrongShape> {
    let at = |i: usize| -> Result<(f64, f64), WrongShape> {
        let point = ring[i].as_array().ok_or(WrongShape)?;
        Ok((to_number(point.first()), to_number(point.get(1))))
    };
    let last = ring.len() - 1;
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[last] = true;
    let mut open = vec![(0, last)];
    while let Some((from, to)) = open.pop() {
        if to - from < 2 {
            continue;
        }
        let ((ax, ay), (bx, by)) = (at(from)?, at(to)?);
        let (dx, dy) = (bx - ax, by - ay);
        let square = dx * dx + dy * dy;
        let (mut furthest, mut index) = (-1.0, 0);
        for i in from + 1..to {
            let (px, py) = at(i)?;
            let distance = if square == 0.0 {
                (px - ax).hypot(py - ay)
            } else {
                (dy * px - dx * py + bx * ay - by * ax).abs() / square.sqrt()
            };
            if distance > furthest {
                (furthest, index) = (distance, i);
            }
        }
        if furthest > TOLERANCE {
            keep[index] = true;
            open.push((from, index));
            open.push((index, to));
        }
    }
    let mut out: Vec<Value> = ring
        .iter()
        .zip(&keep)
        .filter(|(_, keep)| **keep)
        .map(|(point, _)| point.clone())
        .collect();
    if out.len() < 4 {
        return Ok(ring.to_vec());
    }
    let ends = |point: &Value| (point.get(0).cloned(), point.get(1).cloned());
    let (first, end) = (ends(&ring[0]), ends(&ring[last]));
    if first != end {
        out.push(json!([first.0, first.1]));
    }
    Ok(out)
}

/// How many corners an outline has, for the log: every `[` that a number follows in the coordinates as JSON (`countPoints`).
pub(crate) fn count_points(outline: &Value) -> usize {
    let text = field(outline, "coordinates").map(js_compat::json::stringify);
    let Some(Ok(text)) = text else { return 0 };
    let starts = |rest: &str| {
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        rest.starts_with(|c: char| c.is_ascii_digit())
    };
    text.split('[').skip(1).filter(|rest| starts(rest)).count()
}

/// `{lat, lng, radiusM}`
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Area {
    pub(crate) lat: f64,
    pub(crate) lng: f64,
    #[serde(rename = "radiusM")]
    radius: f64,
}

/// The circle that takes up as much room as the outline, on its centre (`outlineArea`).
pub(crate) fn area_of(outline: &Value) -> Option<Area> {
    let coordinates = field(outline, "coordinates")?.as_array()?;
    let kind = field(outline, "type");
    let outer: Vec<Option<&Value>> = if is(kind, "Polygon") {
        vec![coordinates.first()]
    } else if is(kind, "MultiPolygon") {
        let polygons = coordinates.iter().filter_map(Value::as_array);
        polygons.map(|polygon| polygon.first()).collect()
    } else {
        return None;
    };
    circle(outer.into_iter().flatten().filter_map(corners).collect())
}

/// Of the outer rings, each of at least four corners.
pub(crate) fn circle(rings: Vec<Vec<(f64, f64)>>) -> Option<Area> {
    let (lng0, lat0) = *rings.first()?.first()?;
    let kx = 111_320.0 * ((lat0 * PI) / 180.0).cos();
    let ky = 110_540.0;
    let (mut area, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for ring in &rings {
        let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
        for pair in ring.windows(2) {
            let [from, to] = pair else { continue };
            let (x0, y0) = ((from.0 - lng0) * kx, (from.1 - lat0) * ky);
            let (x1, y1) = ((to.0 - lng0) * kx, (to.1 - lat0) * ky);
            let f = x0 * y1 - x1 * y0;
            a += f;
            x += (x0 + x1) * f;
            y += (y0 + y1) * f;
        }
        if a == 0.0 {
            continue;
        }
        let sign = f64::signum(a);
        area += a.abs() / 2.0;
        cx += (x / 6.0) * sign;
        cy += (y / 6.0) * sign;
    }
    if area.is_nan() || area <= 0.0 {
        return None;
    }
    let lng = lng0 + cx / area / kx;
    let lat = lat0 + cy / area / ky;
    if !((8.0..=24.0).contains(&lat) && (102.0..=118.0).contains(&lng)) {
        return None;
    }
    let radius = (area / PI).sqrt().clamp(600.0, 15_000.0);
    Some(Area {
        lat,
        lng,
        radius: round(radius),
    })
}

/// A ring of at least four points, all of them two finite numbers.
fn corners(ring: &Value) -> Option<Vec<(f64, f64)>> {
    let points = ring.as_array().filter(|points| points.len() >= 4)?;
    points
        .iter()
        .map(|point| Some((point.get(0)?.as_f64()?, point.get(1)?.as_f64()?)))
        .collect()
}

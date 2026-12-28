//! `oracle/pure.ts` recorded the TypeScript: `["place", w, h, [markWidth, left, top, region…], card region]`, `["mean", mean, ink]`,
//! `["svg", w, mean, svg with @ for the path, width, height]`, `["grey", [[value, count]…], ink]`.

use serde_json::{Value, json};

use super::*;

fn numbers(value: &Value) -> Vec<f64> {
    let list = value.as_array().unwrap();
    list.iter().map(|n| n.as_f64().unwrap()).collect()
}

fn flat(r: Region) -> [f64; 4] {
    [r.left, r.top, r.width, r.height]
}

#[test]
fn the_same_marks_as_typescript() {
    let mut seen = std::collections::BTreeMap::new();
    for line in include_str!("../tests/fixtures/shared-lib_core-6-watermark.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = case[0].as_str().unwrap();
        *seen.entry(kind.to_owned()).or_insert(0) += 1;
        match kind {
            "place" => {
                let (w, h) = (case[1].as_f64().unwrap(), case[2].as_f64().unwrap());
                let p = placement(w, h);
                let got = [&[p.mark_width, p.left, p.top][..], &flat(p.region)[..]].concat();
                assert_eq!(got, numbers(&case[3]), "{w}x{h}");
                assert_eq!(flat(card_region(w, h))[..], numbers(&case[4]), "{w}x{h}");
            }
            "mean" => {
                let ink = ink_for_luminance(case[1].as_f64());
                assert_eq!(json!(ink), case[2], "{line}");
            }
            "svg" => {
                let ink = ink_for_luminance(case[2].as_f64());
                let drawn = watermark_svg(case[1].as_f64().unwrap(), ink);
                assert_eq!(drawn.svg.replace(wordmark(), "@"), case[3]);
                assert_eq!(
                    [drawn.width, drawn.height],
                    [&case[4], &case[5]].map(|n| n.as_f64().unwrap())
                );
            }
            _ => {
                let runs = case[1].as_array().map(|runs| {
                    let run = |run: &Value| {
                        let count = usize::try_from(run[1].as_u64().unwrap()).unwrap();
                        vec![u8::try_from(run[0].as_u64().unwrap()).unwrap(); count]
                    };
                    runs.iter().flat_map(run).collect::<Vec<u8>>()
                });
                assert_eq!(ink_for_grey(&runs.unwrap_or_default()), case[2], "{line}");
            }
        }
    }
    assert!(seen.len() == 4 && seen["place"] > 300, "{seen:?}");
}

#[test]
fn the_contract_file_says_what_the_constants_say() {
    let o = &*OUTLINE;
    assert_eq!(
        [o.width, o.height, o.x, o.y],
        [MARK_W, MARK_H, MARK_X, MARK_Y]
    );
    assert!(o.path.starts_with('M') && o.path.ends_with('Z') && o.path.len() > 2000);
    assert!(
        ink_for_luminance(Some(f64::NAN)) == WHITE
            && ink_for_luminance(Some(f64::INFINITY)) == WHITE
    );
}

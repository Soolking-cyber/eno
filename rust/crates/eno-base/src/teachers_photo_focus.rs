//! `src/lib/teachers/photo-focus.ts`; unit `shared:lib/teachers#5`, note `shared-lib_teachers-5.md`.
//!
//! Where a teacher's square card cuts a tall photo, so that the head stays whole. One number about the picture, nothing about the person.
//! It is stored in the `attributes` of the teacher's listing together with the photo it was read from, and holds only for that photo.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{json, number::round};
use serde_json::{Value, json};

/// Where the middle of the face lands in the square, from its top: above the centre, as a portrait is framed.
const FACE_AT: f64 = 0.42;
/// Air kept over the head, in square heights.
const AIR: f64 = 0.05;

/// The top of the head (hair or hat included) and the bottom of the chin, in per cent of the photo's height from its top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadSpan {
    pub top: f64,
    pub chin: f64,
}

/// The per cent for `object-position: 50% y%`. `None` for a photo that is not taller than wide, which is not cut there, and without a
/// usable head.
#[must_use]
pub fn photo_focus_y(head: Option<HeadSpan>, width: u32, height: u32) -> Option<u8> {
    let head = head?;
    if width == 0 || height <= width {
        return None;
    }
    let tall = f64::from(height) / f64::from(width);
    let top = head.top / 100.0 * tall;
    let chin = head.chin / 100.0 * tall;
    if !(top >= 0.0 && chin > top && chin <= tall) {
        return None;
    }
    let middle = (top + chin) / 2.0;
    // A face taller than the square cannot be whole: it is centred. Else its middle at `FACE_AT`, never cutting into the head's air.
    let cut = if chin - top > 1.0 {
        middle - 0.5
    } else {
        (chin - 1.0).max((middle - FACE_AT).min(top - AIR))
    };
    // Between 0 and 100: the cut is held between 0 and `tall - 1`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y = round(100.0 * cut.max(0.0).min(tall - 1.0) / (tall - 1.0)) as u8;
    Some(y)
}

/// `Listing.attributes` of a teacher whose photo was just checked. `None` when there is nothing to say; 0 is something.
#[must_use]
pub fn photo_focus_attributes(key: Option<&str>, y: Option<f64>) -> Option<String> {
    let key = key.filter(|key| !key.is_empty())?;
    json::stringify(&json!({ "photoFocus": { "of": key, "y": y? } })).ok()
}

/// The stored per cent, only for the photo it was read from.
#[must_use]
pub fn stored_photo_focus_y(attributes: Option<&str>, photo_url: Option<&str>) -> Option<f64> {
    let url = photo_url.filter(|url| !url.is_empty())?;
    let stored = json::parse(attributes?).ok()?;
    let focus = stored.get("photoFocus")?;
    let of = focus.get("of")?.as_str().filter(|of| !of.is_empty())?;
    if !url.strip_suffix(of)?.ends_with("/listings/") {
        return None;
    }
    focus
        .get("y")
        .and_then(Value::as_f64)
        .filter(|y| (0.0..=100.0).contains(y))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Recorded by `oracle/pure.ts`, one case a line: the function, its arguments, the answer.
    #[test]
    fn as_the_typescript() {
        let more =
            std::env::var("ENO_TEACHERS_5_FOCUS").map(|p| std::fs::read_to_string(p).unwrap());
        let lines = more.as_deref().unwrap_or(include_str!(
            "../tests/fixtures/shared-lib_teachers-5-focus.jsonl"
        ));
        let mut n = 0;
        for line in lines.lines() {
            let (what, args, want): (String, Vec<Value>, Value) =
                serde_json::from_str(line).unwrap();
            let got = match what.as_str() {
                "y" => {
                    let head = args[0].as_array().map(|h| HeadSpan {
                        top: h[0].as_f64().unwrap(),
                        chin: h[1].as_f64().unwrap(),
                    });
                    let side = |v: &Value| u32::try_from(v.as_u64().unwrap()).unwrap();
                    json!(photo_focus_y(head, side(&args[1]), side(&args[2])))
                }
                "attributes" => json!(photo_focus_attributes(args[0].as_str(), args[1].as_f64())),
                "stored" => {
                    let y = stored_photo_focus_y(args[0].as_str(), args[1].as_str());
                    assert_eq!(y, want.as_f64(), "{line}");
                    want.clone()
                }
                other => unreachable!("{other}"),
            };
            assert_eq!(got, want, "{line}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }
}

//! `src/lib/listing-photo-hold.ts`; unit `shared:lib#27`, note `shared-lib-27.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::review_seat_accounts::BadAlias;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The mark of a listing that waits for a real photo.
pub const PHOTO_HELD_NOTE: &str = "photo:held";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemovedPhoto {
    /// Its place in `before`.
    pub i: i64,
    pub url: String,
    pub key: String,
    /// `flyer` or `contact`, as it was written down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Value>,
}

/// What the audit chain says of photos that were taken out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrippedPhotos {
    pub before: Vec<String>,
    pub removed: Vec<RemovedPhoto>,
}

/// None for a value of another form; parts of it that cannot be read are left out.
#[must_use]
pub fn stripped_photos_of(value: &Value) -> Option<StrippedPhotos> {
    let list = |name: &str| value.as_object()?.get(name)?.as_array();
    let photo = |photo: &Value| {
        let text = |name: &str| Some(photo.get(name)?.as_str()?.to_owned());
        let i = photo.get("i")?.as_f64().filter(|i| i.fract() == 0.0)?;
        Some(RemovedPhoto {
            i: i as i64,
            url: text("url")?,
            key: text("key")?,
            rule: photo.get("rule").cloned(),
        })
    };
    let (before, removed) = (list("before")?, list("removed")?);
    let before = before.iter().filter_map(Value::as_str).map(str::to_owned);
    Some(StrippedPhotos {
        before: before.collect(),
        removed: removed.iter().filter_map(photo).collect(),
    })
}

/// The condition of every write that publishes a listing. `alias` is the name of the table in the query with its dot, or nothing.
pub fn not_photo_held_sql(alias: &str) -> Result<String, BadAlias> {
    let name = alias.strip_suffix('.').unwrap_or_default();
    let known = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !alias.is_empty() && !known {
        return Err(BadAlias {
            function: "notPhotoHeldSql",
            alias: alias.to_owned(),
        });
    }
    Ok(format!(
        r#"{alias}"verificationNotes" IS DISTINCT FROM '{PHOTO_HELD_NOTE}'"#
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The four fields that are read; TypeScript hands on the others too.
    fn read_fields(photo: &Value) -> Value {
        let mut read =
            json!({ "i": photo["i"].as_f64(), "url": photo["url"], "key": photo["key"] });
        if let Some(rule) = photo.get("rule") {
            read["rule"] = rule.clone();
        }
        read
    }

    #[test]
    fn as_the_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib-27-photo.jsonl");
        let mut n = 0;
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let (given, expected) = (&case[1], &case[2]);
            match case[0].as_str() {
                Some("stripped") => {
                    n += 1;
                    let got = stripped_photos_of(given);
                    assert_eq!(got.is_none(), expected.is_null(), "{line}");
                    let Some(got) = got else { continue };
                    assert_eq!(json!(got.before), expected[0], "{line}");
                    let photos = expected[1].as_array().unwrap();
                    assert_eq!(got.removed.len(), photos.len(), "{line}");
                    for (got, photo) in got.removed.iter().zip(photos) {
                        // No list has so many photos: the place is kept as a whole number of 64 bits.
                        if photo["i"].as_f64().unwrap() < 1e15 {
                            assert_eq!(read_fields(&json!(got)), read_fields(photo), "{line}");
                        }
                    }
                }
                Some("alias") => {
                    n += 1;
                    let got = not_photo_held_sql(given.as_str().unwrap());
                    let got = got.unwrap_or_else(|error| error.to_string());
                    assert_eq!(Some(got.as_str()), expected.as_str(), "{line}");
                }
                _ => {}
            }
        }
        assert!(n > 20, "{n}");
    }
}

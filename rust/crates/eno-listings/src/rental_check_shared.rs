//! `src/lib/rental-check/shared.ts`; unit `shared:lib/rental-check#1`, note `shared-lib_rental-check-1.md`.
//!
//! The card of a removed feature, read only. The contact functions of the TypeScript file have no server caller (only the
//! browser card uses them), so they stay there (decision 9).
//!
//! The card is written as JSON with `js_compat::json::stringify`, which prints a whole price without ".0".

use eno_base::guides_registry::Lang;
use serde::{Serialize, Serializer};

pub const RENTAL_CHECK_MAX_ITEMS: usize = 5;

/// UTF-16 units where it is enforced.
pub const RENTAL_CHECK_MAX_REQUIREMENTS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RentalCheckChannel {
    Zalo,
    Whatsapp,
    Email,
}

pub const RENTAL_CHECK_CHANNELS: [RentalCheckChannel; 3] = [
    RentalCheckChannel::Zalo,
    RentalCheckChannel::Whatsapp,
    RentalCheckChannel::Email,
];

/// `RENTAL_CHECK_ID_RE`: a listing id.
#[must_use]
pub fn is_rental_check_id(s: &str) -> bool {
    (1..=64).contains(&s.len()) && is_id_text(s)
}

/// `RENTAL_CHECK_REQUEST_ID_RE`.
#[must_use]
pub fn is_rental_check_request_id(s: &str) -> bool {
    (8..=64).contains(&s.len()) && is_id_text(s)
}

fn is_id_text(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The edition a request was sent from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Vn,
    Forum,
}

/// One rental as the card shows it. The keys are written in this order, and an absent text is `null`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailabilityRequestItem {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub image: Option<String>,
    pub price: f64,
    pub currency: String,
    pub price_unit: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RentalContact {
    pub channel: RentalCheckChannel,
    pub value: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailabilityRequestMeta {
    /// Always 1.
    pub v: u8,
    /// The client's own id, for a repeat.
    pub request_id: String,
    pub items: Vec<AvailabilityRequestItem>,
    pub requirements: String,
    pub contact: RentalContact,
    pub origin: Origin,
    #[serde(serialize_with = "lang_code")]
    pub lang: Lang,
}

// `serialize_with` hands the field over by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn lang_code<S: Serializer>(lang: &Lang, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(match lang {
        Lang::En => "en",
        Lang::Vi => "vi",
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_base::guides_registry::Lang;
    use eno_base::rental_check_desk_ids as desk;
    use serde_json::{Value, json};

    use super::*;

    fn text(v: &Value) -> String {
        v.as_str().unwrap().to_owned()
    }

    fn meta(v: &Value) -> AvailabilityRequestMeta {
        let item = |i: &Value| AvailabilityRequestItem {
            id: text(&i["id"]),
            title: text(&i["title"]),
            title_vi: i["titleVi"].as_str().map(str::to_owned),
            image: i["image"].as_str().map(str::to_owned),
            price: js_compat::number::from_text(i["price"].as_str().unwrap()),
            currency: text(&i["currency"]),
            price_unit: text(&i["priceUnit"]),
        };
        let channel = RENTAL_CHECK_CHANNELS
            .into_iter()
            .find(|c| json!(c) == v["contact"]["channel"])
            .unwrap();
        AvailabilityRequestMeta {
            v: 1,
            request_id: text(&v["requestId"]),
            items: v["items"].as_array().unwrap().iter().map(item).collect(),
            requirements: text(&v["requirements"]),
            contact: RentalContact {
                channel,
                value: text(&v["contact"]["value"]),
            },
            origin: if v["origin"] == "vn" {
                Origin::Vn
            } else {
                Origin::Forum
            },
            lang: if v["lang"] == "en" {
                Lang::En
            } else {
                Lang::Vi
            },
        }
    }

    #[test]
    fn same_as_typescript() {
        let (mut ids, mut metas, mut constants) = (0, 0, 0);
        for line in include_str!("../tests/fixtures/rental_check.jsonl").lines() {
            let case = js_compat::json::parse(line).unwrap();
            let (input, out) = (&case["in"], &case["out"]);
            match case["f"].as_str().unwrap() {
                "id" => {
                    let s = input.as_str().unwrap();
                    let got = [is_rental_check_id(s), is_rental_check_request_id(s)];
                    assert_eq!(json!(got), *out, "{line}");
                    ids += 1;
                }
                "meta" => {
                    let got = js_compat::json::stringify(&meta(input)).unwrap();
                    assert_eq!(got, out.as_str().unwrap());
                    metas += 1;
                }
                "const" => {
                    let got = json!({
                        "ids": desk::RENTAL_DESK_SELLER_IDS,
                        "own": desk::RENTAL_DESK_SELLER_ID,
                        "foreign": desk::FOREIGN_RENTAL_DESK_SELLER_ID,
                        "items": RENTAL_CHECK_MAX_ITEMS,
                        "requirements": RENTAL_CHECK_MAX_REQUIREMENTS,
                        "channels": RENTAL_CHECK_CHANNELS,
                    });
                    assert_eq!(got, *out);
                    constants += 1;
                }
                _ => {}
            }
        }
        assert!(
            ids > 500 && metas > 10 && constants == 1,
            "{ids} {metas} {constants}"
        );
    }
}

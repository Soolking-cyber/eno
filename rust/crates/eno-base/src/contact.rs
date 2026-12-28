//! `src/lib/contact.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.

use js_compat::text::trim;

use crate::phone::normalize_phone;

/// The number a buyer may see: trimmed, never an official partner's.
#[must_use]
pub fn phone_for_seller(phone: Option<&str>, official_partner: bool) -> Option<String> {
    if official_partner {
        return None;
    }
    phone.map(trim).filter(|p| !p.is_empty()).map(str::to_owned)
}

#[must_use]
pub fn tel_href(phone: &str) -> String {
    format!("tel:{}", normalize_phone(phone))
}

/// Zalo knows a Vietnamese number only in its local form, with a leading 0.
#[must_use]
pub fn zalo_href(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    match digits.strip_prefix("84") {
        Some(rest) => format!("https://zalo.me/0{rest}"),
        None => format!("https://zalo.me/{digits}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::city_short::tests::cases;

    #[test]
    fn answers_as_typescript() {
        cases("phoneForSeller", |a| {
            phone_for_seller(a[0].as_str(), a[1] == true).into()
        });
        cases("zaloHref", |a| zalo_href(a[0].as_str().unwrap()).into());
    }

    #[test]
    fn dials_as_typescript() {
        cases("telHref", |a| Value::from(tel_href(a[0].as_str().unwrap())));
    }
}

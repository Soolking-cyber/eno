//! `src/lib/teachers/zalo-rules.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! `formatVnMobile` is the browser's; `ZALO_REVEAL_LIMITS` stands in `eno_teachers::zalo`, its one reader.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{is_space, utf16_len};

pub const COVER_ZALO_NOTICE_VERSION: &str = "2026-10-28";

pub const ZALO_REVEAL_PER_TEACHER_UNVERIFIED: i64 = 3;

pub const ZALO_REVEAL_POOL: i64 = 2;

/// A Vietnamese mobile number as `0` and nine digits. `None` for anything else, words beside a good number included.
#[must_use]
pub fn normalize_vn_mobile(raw: &str) -> Option<String> {
    let allowed =
        |c: char| c.is_ascii_digit() || is_space(c) || matches!(c, '.' | '-' | '+' | '(' | ')');
    if utf16_len(raw) > 32 || !raw.chars().all(allowed) {
        return None;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let number = match digits.strip_prefix("84") {
        Some(rest) if digits.len() == 11 => format!("0{rest}"),
        _ => digits,
    };
    let mobile = number.len() == 10
        && number.starts_with('0')
        && matches!(
            number.as_bytes().get(1),
            Some(b'3' | b'5' | b'7' | b'8' | b'9')
        );
    mobile.then_some(number)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `oracle/pure.ts` recorded them. The numbers belong to nobody: they repeat one digit, or count.
    #[test]
    fn numbers_as_the_typescript() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-zalo.json"
        ))
        .unwrap();
        assert_eq!(
            cases["constants"],
            json!([
                COVER_ZALO_NOTICE_VERSION,
                ZALO_REVEAL_POOL,
                ZALO_REVEAL_PER_TEACHER_UNVERIFIED
            ])
        );
        let numbers = cases["numbers"].as_array().unwrap();
        assert!(numbers.len() > 100);
        for case in numbers {
            let got = normalize_vn_mobile(case[0].as_str().unwrap());
            assert_eq!(json!(got), case[1], "{case}");
        }
    }
}

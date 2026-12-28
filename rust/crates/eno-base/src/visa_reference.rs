//! `src/lib/visa/reference.ts`; unit `shared:lib/visa#5`, note `shared-lib_visa-5.md`.
//!
//! The case number a human reads (`EV-1042`). A parsed reference is printed again into file names and headers, so only the
//! canonical form ever leaves this module.

use js_compat::text::{is_space, to_upper_case};

pub const VISA_REFERENCE_PREFIX: &str = "EV";
/// Added to the sequence value before it is printed. Never lower it.
pub const VISA_REFERENCE_BASE: u64 = 1000;

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// The `RangeError` of `formatVisaReference`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceOutOfRange;

impl std::fmt::Display for ReferenceOutOfRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("visa_reference_seq_out_of_range")
    }
}

impl std::error::Error for ReferenceOutOfRange {}

/// # Errors
/// When the printed number would not be a whole number a JavaScript number holds exactly.
pub fn format_visa_reference(seq: u64) -> Result<String, ReferenceOutOfRange> {
    if seq > MAX_SAFE_INTEGER - VISA_REFERENCE_BASE {
        return Err(ReferenceOutOfRange);
    }
    Ok(format!(
        "{VISA_REFERENCE_PREFIX}-{}",
        VISA_REFERENCE_BASE + seq
    ))
}

/// The sequence value behind a reference somebody typed, or `None`.
#[must_use]
pub fn parse_visa_reference(text: &str) -> Option<u64> {
    let edge_blank = |c: char| is_space(c) || matches!(c, '\u{200B}'..='\u{200D}' | '\u{FEFF}');
    let upper = to_upper_case(text.trim_matches(edge_blank));
    let rest = upper.strip_prefix(VISA_REFERENCE_PREFIX)?;
    let separator = |c: char| {
        matches!(
            c,
            '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | ' ' | '\u{00A0}'
        )
    };
    let digits = rest.strip_prefix(separator).unwrap_or(rest);
    if digits.len() > 18 || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // An empty text fails here.
    let value = digits.parse::<u64>().ok()?;
    if value > MAX_SAFE_INTEGER {
        return None;
    }
    value.checked_sub(VISA_REFERENCE_BASE)
}

/// A stored or pasted reference in its canonical form, or `None`.
#[must_use]
pub fn normalize_visa_reference(text: Option<&str>) -> Option<String> {
    format_visa_reference(parse_visa_reference(text?)?).ok()
}

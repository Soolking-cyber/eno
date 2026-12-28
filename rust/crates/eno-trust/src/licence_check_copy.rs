//! `src/lib/licence-check-copy.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! The refusals of the licence check, in words. The pages have the same sentences as literals.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::provider_licence::PROVIDER_LICENCE_KEYS;
use serde::Serialize;

/// A sentence in both languages, as `message` of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Copy2 {
    pub en: &'static str,
    pub vi: &'static str,
}

/// `licence_check_required`: a listing eno has not checked may not go back on sale.
pub const LICENCE_CHECK_REQUIRED_COPY: Copy2 = Copy2 {
    en: "This listing is waiting for eno’s licence check, so it can’t be put back on sale yet. It goes live once eno’s team has checked the provider’s licence.",
    vi: "Tin này đang chờ eno kiểm tra giấy phép nên chưa thể mở bán lại. Tin sẽ được hiển thị sau khi đội ngũ eno kiểm tra giấy phép của nhà cung cấp.",
};

/// `listing_changed`: the facts of the licence changed while the seller was writing.
pub const LISTING_CHANGED_COPY: Copy2 = Copy2 {
    en: "This listing changed while you were editing it — reload it and try again.",
    vi: "Tin này đã thay đổi trong lúc bạn chỉnh sửa — hãy tải lại rồi thử lại.",
};

const REQUIRED: &str = "Listings in services/visa-legal (e-Visa) and services/legal-permits need attributes.providerLegalName (the provider’s registered business name, ≤160 characters) and attributes.providerLicenceNo (its licence or registration number, ≤60) — including a listing its own title or description files there when no subcategorySlug is sent, a move into either one, and any edit that sends attributes to such a listing. Send both; the listing is then stored unpublished until eno has checked them against the licence.";
const AS_WRITTEN: &str =
    "attributes.providerLegalName or attributes.providerLicenceNo cannot be accepted as written.";

fn reason_text(reason: &str) -> Option<&'static str> {
    Some(match reason {
        "missing" => "it is empty",
        "too_long" => {
            "it is too long — the registered name takes at most 160 characters and the licence number 60, and neither is ever cut"
        }
        "no_letter" => "a registered business name needs letters",
        "no_digit" => "a licence number needs digits",
        "format" => {
            "it is not written as a licence number — letters, digits, spaces, dots, slashes and hyphens only; an e-Visa licence number always carries letters, and a bare number is accepted only as the 10-digit enterprise code (10-3 for a branch) in Legal & permits"
        }
        "personal_id" => "it reads as a personal ID number (CCCD / CMND), which is never accepted",
        "contact" => "it contains a phone number or other contact details",
        "banned" => "it contains a disallowed word",
        _ => return None,
    })
}

/// The partner API's English for `provider_licence_required`, else for `provider_licence_invalid` with its `field:reason`.
#[must_use]
pub fn provider_licence_api_message(required: bool, detail: Option<&str>) -> String {
    if required {
        return REQUIRED.to_owned();
    }
    let mut parts = detail.unwrap_or_default().split(':');
    let field = parts.next().filter(|f| PROVIDER_LICENCE_KEYS.contains(f));
    let reason = parts.next().and_then(|r| Some((r, reason_text(r)?)));
    match (field, reason) {
        (Some(field), Some((reason, text))) => {
            format!("attributes.{field} cannot be accepted ({reason}): {text}.")
        }
        _ => AS_WRITTEN.to_owned(),
    }
}

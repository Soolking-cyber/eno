//! `src/lib/core/seller.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.

use eno_core::cx::Cx;

use eno_core::cx::Error;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SellerUpdateErrorCode {
    #[serde(rename = "name_too_short")]
    NameTooShort,
    #[serde(rename = "bad_avatar")]
    BadAvatar,
    #[serde(rename = "bad_banner")]
    BadBanner,
    #[serde(rename = "bad_phone")]
    BadPhone,
    #[serde(rename = "phone_taken")]
    PhoneTaken,
    #[serde(rename = "bad_id_number")]
    BadIdNumber,
    #[serde(rename = "bad_tax_code")]
    BadTaxCode,
    #[serde(rename = "no_phone_in_profile")]
    NoPhoneInProfile,
    #[serde(rename = "no_contact_in_name")]
    NoContactInName,
}

/// Signed from the TypeScript: the note does not name it.
pub async fn update_seller_core(
    cx: &Cx,
    seller_id: &str,
    profile_id: &str,
    body: &Value,
) -> Result<Value, Error> {
    todo!()
}

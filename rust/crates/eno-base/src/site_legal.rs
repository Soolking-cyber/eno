//! `src/lib/site-legal.ts`; unit `shared:lib#54`, note `shared-lib-54.md`. Who runs the site, and which terms are in force.
//!
//! This server is the marketplace (decision 1), so what TypeScript derives from the edition is a constant here.
//! `submittedListingWhere` is `eno_listings::sitemap::submitted_listing_filter`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use js_compat::date::time_clip;
use serde::Serialize;

use crate::edition::Edition;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AddressParts {
    pub street: &'static str,
    pub city: &'static str,
    pub country: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalOperator {
    pub name: &'static str,
    pub name_en: &'static str,
    pub address: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address_parts: Option<AddressParts>,
    /// Enterprise Registration Certificate, which is also the tax code.
    pub erc: &'static str,
    pub erc_issued: &'static str,
    pub phone: &'static str,
    pub email: &'static str,
    pub privacy_email: &'static str,
    pub legal_rep: &'static str,
    pub erc_authority: &'static str,
    pub content_manager: &'static str,
    pub registered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Affiliation {
    pub en: &'static str,
    pub vi: &'static str,
    pub short_en: &'static str,
    pub short_vi: &'static str,
}

const ENO_VN: LegalOperator = LegalOperator {
    name: "Công ty TNHH ENO",
    name_en: "ENO Company Limited",
    address: "Số 03-05 đường số 7, Phường An Khánh, Thành phố Hồ Chí Minh, Việt Nam",
    address_parts: Some(AddressParts {
        street: "Số 03-05 đường số 7, Phường An Khánh",
        city: "Thành phố Hồ Chí Minh",
        country: "Việt Nam",
    }),
    erc: "0319679107",
    erc_issued: "14/08/2026",
    phone: "0772007921",
    email: "support@eno.vn",
    privacy_email: "support@eno.vn",
    legal_rep: "Nguyễn Quốc Lập",
    erc_authority: "Phòng Đăng ký Kinh doanh – Sở Tài chính TP. Hồ Chí Minh",
    content_manager: "Nguyễn Quốc Lập",
    registered: true,
};

const SERVICES_ENTITY: LegalOperator = LegalOperator {
    name: "Đơn vị vận hành đang đăng ký thành lập",
    name_en: "Operating entity — registration in progress",
    address: "đang cập nhật",
    address_parts: None,
    erc: "đang cập nhật",
    erc_issued: "đang cập nhật",
    phone: "đang cập nhật",
    email: "support@eno.forum",
    privacy_email: "support@eno.forum",
    legal_rep: "đang cập nhật",
    erc_authority: "đang cập nhật",
    content_manager: "đang cập nhật",
    registered: false,
};

pub const AFFILIATION: Affiliation = Affiliation {
    en: "eno.vn and eno.forum are related websites in the same ENO brand family. They are not the same service: each site publishes its own operator details, terms and legal notices, and each is responsible only for the services offered on its own domain. Where a service on either site is provided by a licensed third-party partner, that partner is identified on the page offering it and is the provider of record for that service, with the site acting as an intermediary platform.",
    vi: "eno.vn và eno.forum là hai website liên kết, cùng thuộc nhóm thương hiệu ENO. Đây không phải là cùng một dịch vụ: mỗi website công bố thông tin đơn vị vận hành, điều khoản và thông báo pháp lý riêng, và chỉ chịu trách nhiệm đối với các dịch vụ được cung cấp trên tên miền của mình. Trường hợp một dịch vụ trên website do đối tác thứ ba có giấy phép cung cấp, đối tác đó được nêu rõ tại trang cung cấp dịch vụ và là bên chịu trách nhiệm cung cấp dịch vụ; website chỉ đóng vai trò nền tảng trung gian.",
    short_en: "eno.vn and eno.forum are related sites in the same brand family; each is responsible only for the services on its own domain.",
    short_vi: "eno.vn và eno.forum là hai website liên kết cùng nhóm thương hiệu; mỗi website chỉ chịu trách nhiệm đối với dịch vụ trên tên miền của mình.",
};

/// `OPERATORS[edition]`.
#[must_use]
pub fn operator(e: Edition) -> &'static LegalOperator {
    match e {
        Edition::Marketplace => &ENO_VN,
        Edition::Services => &SERVICES_ENTITY,
    }
}

/// `COMPANY`.
pub const COMPANY: &LegalOperator = &ENO_VN;
pub const OPERATOR_REGISTERED: bool = COMPANY.registered;

pub const TOS_VERSION: &str = "5";
pub const TOS_PREVIOUS_VERSION: &str = "4";
pub const REGULATIONS_VERSION: &str = "14";
pub const REGULATIONS_PREVIOUS_VERSION: &str = "13";

/// Midnight in Vietnam of `LEGAL_AMENDMENT.inForce` (2026-11-29).
pub const TOS_EFFECTIVE_AT_MS: f64 = 1_795_885_200_000.0;
/// The same of `LEGAL_AMENDMENT.published`: an immediate change, so the notice window is empty.
const TOS_PUBLISHED_AT_MS: f64 = 1_795_885_200_000.0;

pub const PRELAUNCH: bool = true;
pub const PRELAUNCH_BANNER: bool = false;
pub const PDP_DOSSIERS_FILED: bool = false;
pub const LEGAL_VI_APPROVED: bool = false;

/// The version a person accepting at `now_ms` accepts. A time that is no date gets the previous one.
#[must_use]
pub fn tos_version_in_force(now_ms: f64) -> &'static str {
    if time_clip(now_ms) >= TOS_EFFECTIVE_AT_MS {
        TOS_VERSION
    } else {
        TOS_PREVIOUS_VERSION
    }
}

/// Published and not yet in force.
#[must_use]
pub fn tos_in_notice_window(now_ms: f64) -> bool {
    in_window(now_ms, TOS_PUBLISHED_AT_MS, TOS_EFFECTIVE_AT_MS)
}

fn in_window(now_ms: f64, published: f64, effective: f64) -> bool {
    let t = time_clip(now_ms);
    t >= published && t < effective
}

/// What an accepting write stamps on the profile: the time and the version, or nothing where it is already held.
#[must_use]
pub fn tos_acceptance_stamp(current: Option<&str>, now: DbTime) -> Option<(DbTime, &'static str)> {
    // Milliseconds of any date the database holds are exact in a double.
    #[allow(clippy::cast_precision_loss)]
    let accepting = tos_version_in_force(now.millis() as f64);
    (current != Some(accepting)).then_some((now, accepting))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use std::collections::BTreeMap;

    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::*;

    /// Keys in order at every depth: the two literals of TypeScript write theirs differently.
    fn sorted(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                let map: BTreeMap<String, Value> =
                    map.into_iter().map(|(k, v)| (k, sorted(v))).collect();
                Value::Object(map.into_iter().collect())
            }
            other => other,
        }
    }

    fn digest(value: &impl Serialize) -> String {
        let value = sorted(serde_json::to_value(value).unwrap());
        Sha256::digest(serde_json::to_string(&value).unwrap().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn texts_versions_and_times_are_the_typescripts() {
        let mut times = 0;
        for line in include_str!("../tests/fixtures/shared-lib-54-legal.jsonl").lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            match c[0].as_str().unwrap() {
                "operator" => {
                    let e = Edition::parse(c[1].as_str()).unwrap();
                    assert_eq!(c[2], digest(operator(e)), "{e:?}");
                }
                "affiliation" => {
                    let a = AFFILIATION;
                    assert_eq!(c[1], json!([a.en, a.vi, a.short_en, a.short_vi]));
                }
                "consts" => {
                    #[allow(clippy::cast_possible_truncation)]
                    let effective = TOS_EFFECTIVE_AT_MS as i64;
                    let got = json!([
                        TOS_VERSION,
                        TOS_PREVIOUS_VERSION,
                        REGULATIONS_VERSION,
                        REGULATIONS_PREVIOUS_VERSION,
                        effective,
                        OPERATOR_REGISTERED,
                        PRELAUNCH,
                        PRELAUNCH_BANNER,
                        PDP_DOSSIERS_FILED,
                        LEGAL_VI_APPROVED
                    ]);
                    assert_eq!(c[1], got);
                }
                "at" => {
                    // null is an invalid date.
                    let ms = c[1].as_f64().unwrap_or(f64::NAN);
                    assert_eq!(c[2], tos_version_in_force(ms), "{ms}");
                    assert_eq!(c[3], tos_in_notice_window(ms), "{ms}");
                    times += 1;
                }
                "stamp" => {
                    #[allow(clippy::cast_possible_truncation)]
                    let now = DbTime::from_millis(c[2].as_f64().unwrap() as i64).unwrap();
                    let got = tos_acceptance_stamp(c[1].as_str(), now)
                        .map(|(at, version)| json!([at.millis(), version]));
                    assert_eq!(c[3], json!(got), "{c}");
                }
                other => panic!("{other}"),
            }
        }
        assert!(times > 300, "{times}");
    }

    /// The notice window of an amendment that gives notice, as the record has had before.
    #[test]
    fn a_window_runs_from_publication_to_the_instant_before_force() {
        assert!(!in_window(9.0, 10.0, 20.0));
        assert!(in_window(10.0, 10.0, 20.0));
        assert!(in_window(19.0, 10.0, 20.0));
        assert!(!in_window(20.0, 10.0, 20.0));
        assert!(!in_window(f64::NAN, 10.0, 20.0));
    }
}

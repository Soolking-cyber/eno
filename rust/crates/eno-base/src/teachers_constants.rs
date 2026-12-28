//! `src/lib/teachers/constants.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! `TEACHER_DOOR_CATEGORIES` and `TEACHER_DRAFT_HASH_KEY` are read by the browser only and stay in TypeScript.

use serde::Deserialize;
use serde::Serialize;

/// How far an account has proved who it is, which sets how many new teachers it may write to on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeacherDmTier {
    Revoked,
    Unverified,
    Identity,
    Business,
}

impl TeacherDmTier {
    /// `TEACHER_DM_LIMITS`: new teachers a day.
    pub const fn limit(self) -> i64 {
        match self {
            Self::Revoked => 0,
            Self::Unverified => 3,
            Self::Identity => 10,
            Self::Business => 30,
        }
    }
}

/// The step that raises the limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TeacherDmNext {
    #[serde(rename = "verify_identity")]
    VerifyIdentity,
    #[serde(rename = "identity_pending")]
    IdentityPending,
    #[serde(rename = "renew_identity")]
    RenewIdentity,
    #[serde(rename = "add_phone")]
    AddPhone,
    #[serde(rename = "switch_to_business")]
    SwitchToBusiness,
    #[serde(rename = "verify_business")]
    VerifyBusiness,
    #[serde(rename = "business_pending")]
    BusinessPending,
    #[serde(rename = "renew_business")]
    RenewBusiness,
    #[serde(rename = "tomorrow")]
    Tomorrow,
    #[serde(rename = "none")]
    None,
}

/// A pending CV upload's token: exactly the lower-case UUID v4 the server mints. Only this crosses the wire, never a path.
pub fn is_cv_upload_token(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            14 => b == b'4',
            19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// The owner's demo profile: no shelf shows it and no job writes to it.
pub const HOME_HIDDEN_TEACHER_LISTING_IDS: [&str; 1] = ["cmuzccru60000wvq4mojalida"];

pub const HOME_TEACHER_SHELF_TAKE: i64 = 6;

pub const IDENTITY_MARK_NOTICE_VERSION: &str = "2026-10-16-auto";

pub const TEACHERS_CATEGORY_NAME: &str = "Teachers";

pub const TEACHERS_CATEGORY_SLUG: &str = "teachers";

/// Also the private bucket's own limit.
pub const TEACHER_CV_MAX_BYTES: usize = 10 * 1024 * 1024;

pub const TEACHER_DM_IP_POOL: i64 = 6;

pub const TEACHER_LISTING_TYPE: &str = "teacher";

pub const TEACHER_SUBDOMAIN: &str = "teacher";

pub const TEACHER_UNANSWERED_MAX: i64 = 2;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::teachers_cover::recorded;

    #[test]
    fn the_values_of_the_typescript() {
        let tiers = [
            TeacherDmTier::Revoked,
            TeacherDmTier::Unverified,
            TeacherDmTier::Identity,
            TeacherDmTier::Business,
        ];
        let limits: serde_json::Map<_, _> = tiers
            .iter()
            .map(|t| {
                let name = serde_json::to_value(t).unwrap();
                (name.as_str().unwrap().to_owned(), json!(t.limit()))
            })
            .collect();
        let ours = json!([
            TEACHERS_CATEGORY_SLUG,
            TEACHERS_CATEGORY_NAME,
            TEACHER_LISTING_TYPE,
            TEACHER_SUBDOMAIN,
            HOME_TEACHER_SHELF_TAKE,
            HOME_HIDDEN_TEACHER_LISTING_IDS,
            TEACHER_CV_MAX_BYTES,
            IDENTITY_MARK_NOTICE_VERSION,
            limits,
            TEACHER_DM_IP_POOL,
            TEACHER_UNANSWERED_MAX,
        ]);
        assert_eq!(ours, recorded("constants")[0]["out"]);
    }

    #[test]
    fn a_token_is_a_uuid_of_version_4() {
        let cases = recorded("token");
        assert!(cases.len() > 50);
        for case in cases {
            let token = case["in"].as_str().unwrap();
            assert_eq!(is_cv_upload_token(token), case["out"], "{token:?}");
        }
    }
}

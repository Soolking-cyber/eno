//! `src/lib/compliance/publish-block-response.ts`; unit `shared:lib/compliance#2`, note `shared-lib_compliance-2.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use eno_base::compliance_account_state::VerificationStatus;
use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::publish_guard::PublishBlockCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use eno_base::publish_guard::IdentityBlockCode as IdentityCode;

pub const PUBLISH_BLOCKED_STATUS: u16 = 403;
const VERIFY_URL: &str = "/dashboard/account/verify";
const GUEST_VERIFY_URL: &str = "/signin?next=/dashboard/account/verify";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub en: String,
    pub vi: String,
}

/// The field order is the one of the answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishBlockedBody {
    /// `publish_blocked`, the code itself, or for `/api/v1` an object with code and message.
    pub error: Value,
    pub code: &'static str,
    pub account_state: Option<&'static str>,
    pub actionable: bool,
    pub verify_url: Option<&'static str>,
    pub message: Pair,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_basis: Option<Pair>,
    pub draft_preserved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texts {
    publish_blocked: HashMap<String, Pair>,
}

static COPY: LazyLock<HashMap<String, Pair>> = LazyLock::new(|| {
    serde_json::from_str::<Texts>(include_str!("../../../contract/compliance-texts.json"))
        .map(|texts| texts.publish_blocked)
        .map_err(|error| tracing::error!(%error, "compliance-texts.json"))
        .unwrap_or_default()
});

fn message(code: &str) -> Pair {
    COPY.get(code).cloned().unwrap_or_else(|| Pair {
        en: "This listing cannot be published yet.".to_owned(),
        vi: "Tin đăng này chưa thể được đăng.".to_owned(),
    })
}

/// Why a listing was not published, what the seller can do about it, and which law asks for it.
#[must_use]
pub fn publish_blocked_body(
    code: PublishBlockCode,
    status: Option<VerificationStatus>,
    draft_preserved: bool,
) -> PublishBlockedBody {
    let identity = code.identity();
    let suspended = identity == Some(IdentityCode::Suspended);
    PublishBlockedBody {
        error: json!("publish_blocked"),
        code: code.as_str(),
        account_state: status.map(VerificationStatus::account_state),
        actionable: match identity {
            Some(_) => !suspended,
            None => code != PublishBlockCode::AccountRestricted,
        },
        verify_url: match identity {
            None | Some(IdentityCode::Suspended) => None,
            Some(IdentityCode::SignInRequired) => Some(GUEST_VERIFY_URL),
            Some(_) => Some(VERIFY_URL),
        },
        message: message(code.as_str()),
        legal_basis: identity.map(|_| {
            let law = LegalBasisKey::IdentityDecree.instrument();
            Pair {
                en: law.en.to_owned(),
                vi: law.vi.to_owned(),
            }
        }),
        draft_preserved,
    }
}

fn state_for(code: IdentityCode) -> Option<VerificationStatus> {
    match code {
        IdentityCode::Unverified => Some(VerificationStatus::Unverified),
        IdentityCode::Pending => Some(VerificationStatus::Pending),
        IdentityCode::Expired => Some(VerificationStatus::Expired),
        IdentityCode::Suspended => Some(VerificationStatus::Revoked),
        IdentityCode::SignInRequired => None,
    }
}

/// For the routes of the site: `error` is the code.
#[must_use]
pub fn publish_blocked_json(code: IdentityCode) -> PublishBlockedBody {
    let body = publish_blocked_body(PublishBlockCode::of_identity(code), state_for(code), false);
    PublishBlockedBody {
        error: json!(code.as_str()),
        ..body
    }
}

/// For `/api/v1`: `error` is an object, as in all its answers.
#[must_use]
pub fn publish_blocked_v1(code: IdentityCode) -> PublishBlockedBody {
    let body = publish_blocked_json(code);
    PublishBlockedBody {
        error: json!({ "code": code.as_str(), "message": body.message.en }),
        ..body
    }
}

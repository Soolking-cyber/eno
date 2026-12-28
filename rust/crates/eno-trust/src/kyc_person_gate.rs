//! `src/lib/kyc/person-gate.ts`: a person is verified first, then may verify their business.
//!
//! The switch is its own: the one of the publish gate (`IDENTITY_GATE_ENFORCED`) would stop every listing with it.

use eno_base::edition::Edition;
use eno_core::cx::Config;
use eno_db::{Db, DbError};
use uuid::Uuid;

use crate::kyc_identity::has_verified_identity;

#[derive(Clone, Debug)]
pub struct KycConfig {
    pub edition: Edition,
    /// `PAYMENTS_ADDRESS_SOURCES`
    pub address_sources: Option<String>,
    /// `PERSON_BEFORE_BUSINESS`
    pub person_before_business: Option<String>,
}

impl KycConfig {
    #[must_use]
    pub fn new(edition: Edition, config: &Config) -> Self {
        let get = |name| config.get(name).map(str::to_owned);
        Self {
            edition,
            address_sources: get("PAYMENTS_ADDRESS_SOURCES"),
            person_before_business: get("PERSON_BEFORE_BUSINESS"),
        }
    }
}

/// Off unless the setting is exactly `1`; the rule binds the licensed marketplace only.
#[must_use]
pub fn person_before_business_enforced(cfg: &KycConfig) -> bool {
    cfg.edition == Edition::Marketplace && cfg.person_before_business.as_deref() == Some("1")
}

/// Whether the person behind a shop is verified, from the identity rows and never from `Profile.verificationStatus`, which is late by up to
/// a day. A shop without an owner has nobody behind it: `false`.
pub async fn owner_person_verified(
    db: &Db,
    cfg: &KycConfig,
    owner: Option<Uuid>,
) -> Result<bool, DbError> {
    match owner {
        Some(owner) => has_verified_identity(db, cfg, owner).await,
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_switch_on_the_marketplace() {
        for (edition, setting, expected) in [
            (Edition::Marketplace, None, false),
            (Edition::Marketplace, Some(""), false),
            (Edition::Marketplace, Some("0"), false),
            (Edition::Marketplace, Some("1"), true),
            (Edition::Marketplace, Some(" 1"), false),
            (Edition::Marketplace, Some("1 "), false),
            (Edition::Marketplace, Some("true"), false),
            (Edition::Marketplace, Some("01"), false),
            (Edition::Services, Some("1"), false),
        ] {
            let set = setting.map(|v| ("PERSON_BEFORE_BUSINESS".to_owned(), v.to_owned()));
            let cfg = KycConfig::new(edition, &Config::new(set));
            assert_eq!(
                person_before_business_enforced(&cfg),
                expected,
                "{setting:?}"
            );
        }
    }
}

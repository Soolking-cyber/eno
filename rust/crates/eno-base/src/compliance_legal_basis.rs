//! `src/lib/compliance/legal-basis.ts`; unit `shared:lib/compliance#2`, note `shared-lib_compliance-2.md`.
//!
//! Not ported, nothing on the server reads them: `IDENTITY_DEADLINE`, `INVESTIGATIVE_RETENTION_DAYS`.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

pub use eno_rules::identity::link_deadline as vneid_link_deadline_for;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LegalInstrument {
    pub vi: &'static str,
    pub en: &'static str,
    pub effective: &'static str,
}

/// A key of `LEGAL_BASIS`, the law a step in the audit log rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LegalBasisKey {
    EcommerceLaw,
    IdentityDecree,
    EidDecree,
    CurrencyDecree,
}

impl LegalBasisKey {
    pub const ALL: [Self; 4] = [
        Self::EcommerceLaw,
        Self::IdentityDecree,
        Self::EidDecree,
        Self::CurrencyDecree,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EcommerceLaw => "ecommerceLaw",
            Self::IdentityDecree => "identityDecree",
            Self::EidDecree => "eidDecree",
            Self::CurrencyDecree => "currencyDecree",
        }
    }

    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == key)
    }

    #[must_use]
    pub const fn instrument(self) -> LegalInstrument {
        match self {
            Self::EcommerceLaw => LegalInstrument {
                vi: "Luật Thương mại điện tử số 122/2025/QH15",
                en: "Law on E-commerce No. 122/2025/QH15",
                effective: "2026-07-01",
            },
            Self::IdentityDecree => LegalInstrument {
                vi: "Nghị định 248/2026/NĐ-CP",
                en: "Decree No. 248/2026/ND-CP",
                effective: "2026-07-01",
            },
            Self::EidDecree => LegalInstrument {
                vi: "Nghị định 320/2026/NĐ-CP",
                en: "Decree No. 320/2026/ND-CP",
                effective: "2026-09-28",
            },
            Self::CurrencyDecree => LegalInstrument {
                vi: "Nghị định 340/2025/NĐ-CP",
                en: "Decree No. 340/2025/ND-CP",
                effective: "2025-01-01",
            },
        }
    }
}

pub const ADVERTISING_LAW: LegalInstrument = LegalInstrument {
    vi: "Luật Quảng cáo (được sửa đổi, bổ sung bởi Luật số 75/2025/QH15)",
    en: "Law on Advertising (as amended by Law No. 75/2025/QH15)",
    effective: "2026-01-01",
};

#[must_use]
pub fn is_legal_basis_key(s: &str) -> bool {
    LegalBasisKey::parse(s).is_some()
}

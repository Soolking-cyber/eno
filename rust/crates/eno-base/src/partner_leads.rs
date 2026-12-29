//! `src/lib/partner-leads.ts`; unit `area:admin-partners#1`, note `area-admin-partners-1.md`.
//!
//! A lead is a Feedback row of the kind `business`, written by `/api/business-intake`. Its progress is the row's `status` text. Only what
//! the route of Admin › Partners needs is here: the labels, the order, `parseLead` and `zaloHref` serve pages, which stay in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::DbError;
use serde::Serialize;
use uuid::Uuid;

pub const PARTNER_LEAD_KIND: &str = "business";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LeadStatus {
    Open,
    Contacted,
    Imported,
    Declined,
}

impl LeadStatus {
    /// `isLeadStatus`: exact and case-sensitive. Feedback's own `resolved` is none of them.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "contacted" => Some(Self::Contacted),
            "imported" => Some(Self::Imported),
            "declined" => Some(Self::Declined),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Contacted => "contacted",
            Self::Imported => "imported",
            Self::Declined => "declined",
        }
    }
}

/// The leads nobody has contacted yet: the number on the badge. The rows hold what people wrote, so the database counts them, for this session
/// of an admin.
///
/// # Errors
/// When the database does not answer, or knows no such session of an admin.
pub async fn count_new_leads(db: &Db, admin: Uuid, session: Option<Uuid>) -> Result<i64, DbError> {
    Ok(sqlx::query_scalar("SELECT public.admin_new_leads($1, $2)")
        .bind(admin)
        .bind(session)
        .fetch_one(db)
        .await?)
}

/// Moves one lead. A Feedback row of another kind is never changed. `false`: no lead has that id. Run it inside [`Db::run_to_end`].
///
/// # Errors
/// When the database does not answer, or refuses the id (a U+0000).
pub async fn move_lead(db: &Db, id: &str, status: LeadStatus) -> Result<bool, DbError> {
    let done =
        sqlx::query(r#"UPDATE "Feedback" SET "status" = $1 WHERE "id" = $2 AND "kind" = $3"#)
            .bind(status.as_str())
            .bind(id)
            .bind(PARTNER_LEAD_KIND)
            .execute(db.one_write())
            .await?;
    Ok(done.rows_affected() > 0)
}

#[derive(Clone, Debug, Serialize)]
pub struct Count {
    #[serde(rename = "newLeads")]
    pub new_leads: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Moved {
    pub ok: bool,
    pub status: LeadStatus,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `oracle/status.ts`: `isLeadStatus` of TypeScript.
    #[test]
    fn a_status_is_one_of_the_four_exactly() {
        let lines = include_str!("../tests/fixtures/area-admin-partners-1-status.jsonl");
        let mut count = 0;
        for line in lines.lines() {
            let (text, is): (String, bool) = serde_json::from_str(line).unwrap();
            let got = LeadStatus::parse(&text);
            assert_eq!(got.is_some(), is, "{line}");
            if let Some(status) = got {
                assert_eq!(status.as_str(), text);
                assert_eq!(serde_json::to_value(status).unwrap(), text.as_str());
            }
            count += 1;
        }
        assert!(count > 20);
    }
}

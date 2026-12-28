//! `src/lib/catalogue-seller.ts`: whether a seller is a business eno knows, and not an anonymous account. The limit on new sellers'
//! listings and the search for duplicates are not meant for such a business.
//!
//! ⛔ Only two things count: `officialPartner`, which eno sets by hand, and the badge that needs the tax register. What sellers say about
//! themselves (`accountType`) must never count here.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use eno_base::business_verification::{VerificationFacts, is_business_verified};
use eno_db::{Db, DbError, DbTime};
use tokio::sync::OnceCell;

use crate::edition_scope::EditionScope;

/// The desks of the other site, and the answers of one request: an import of 200 rows asks for the same seller 200 times. Make one for each
/// request and drop it with it, so that a partner who is one no longer loses the exemption at once.
#[derive(Clone, Debug)]
pub struct DeskScope {
    edition: EditionScope,
    answers: Arc<Mutex<HashMap<String, Arc<OnceCell<bool>>>>>,
}

impl DeskScope {
    #[must_use]
    pub fn new(edition: EditionScope) -> Self {
        Self {
            edition,
            answers: Arc::default(),
        }
    }

    fn answer(&self, seller_id: &str) -> Arc<OnceCell<bool>> {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(answers.entry(seller_id.to_owned()).or_default())
    }
}

/// Asked once a request for each seller. A desk of the other site is never one.
///
/// # Errors
/// When the seller cannot be read. It is asked again then. A failed look-up of the desks is no error: the answer is
/// no for this request, and the log says why.
pub async fn is_verified_catalogue_seller(
    db: &Db,
    desks: &DeskScope,
    seller_id: &str,
) -> Result<bool, DbError> {
    let answer = desks.answer(seller_id);
    answer
        .get_or_try_init(|| ask(db, &desks.edition, seller_id))
        .await
        .copied()
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Seller {
    official_partner: bool,
    #[sqlx(flatten)]
    facts: VerificationFacts,
}

async fn ask(db: &Db, edition: &EditionScope, seller_id: &str) -> Result<bool, DbError> {
    match edition.desk_seller_ids().await {
        Err(error) => {
            tracing::error!(%error, "[catalogue-seller] desk resolution failed — withholding the exemption");
            return Ok(false);
        }
        // No desk to leave out. To refuse here would take the exemption from every partner the day an address is wrong.
        Ok(ids) if ids.is_empty() => tracing::warn!(
            "[catalogue-seller] no desk seller resolved — nothing to exclude; check VISA_SHOP_OWNER_EMAIL / TRIP_DESK_OWNER_EMAILS"
        ),
        Ok(ids) if ids.iter().any(|id| id == seller_id) => return Ok(false),
        Ok(_) => {}
    }
    let seller = sqlx::query_as::<_, Seller>(
        r#"SELECT "officialPartner", name, "legalName", "legalAddress", "idNumber", "taxCode", "taxCheckedAt", "taxRegisteredName",
                  "taxActive", "verifiedIdentityHash", "verifiedUntil"
           FROM "Seller" WHERE id = $1"#,
    )
    .bind(seller_id)
    .fetch_optional(db)
    .await?;
    Ok(seller.is_some_and(|seller| {
        seller.official_partner || is_business_verified(&seller.facts, DbTime::now())
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_base::edition::{Edition, EditionConfig};
    use serde_json::Value;

    use super::*;
    use crate::brand::tests::{Run, lines};

    fn desks(run: &Run, emails: &Value) -> DeskScope {
        let config = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: serde_json::from_value(emails.clone()).unwrap(),
            allowed_emails: Vec::new(),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        };
        DeskScope::new(EditionScope::new(run.db.clone(), &config))
    }

    /// `oracle/db.ts`: the rows, then for each list of desks and each seller the answer.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_sellers_as_in_typescript() {
        let run = Run::start().await;
        let mut cases = lines(include_str!("../tests/fixtures/shared-lib-7-sellers.jsonl"));
        run.sql(cases.remove(0).as_str().unwrap()).await;
        let mut yes = 0;
        for case in &cases {
            let desks = desks(&run, &case[0]);
            let seller = case[1].as_str().unwrap();
            let got = is_verified_catalogue_seller(&run.db, &desks, seller).await;
            assert_eq!(got.unwrap(), case[2].as_bool().unwrap(), "{case}");
            yes += u32::from(case[2] == true);
        }
        assert!(yes > 3 && cases.len() > 30);

        // Kept for the request, and no longer.
        let nobody = Value::Array(Vec::new());
        let request = desks(&run, &nobody);
        let ask = async |desks: &DeskScope, seller: &str| {
            is_verified_catalogue_seller(&run.db, desks, seller).await
        };
        assert!(ask(&request, "partner").await.unwrap());
        run.sql(r#"UPDATE "Seller" SET "officialPartner" = false WHERE id = 'partner'"#)
            .await;
        assert!(ask(&request, "partner").await.unwrap());
        assert!(!ask(&desks(&run, &nobody), "partner").await.unwrap());

        // The desks cannot be read: no. The seller cannot be read: an error, which is not kept.
        run.sql(r#"UPDATE "Seller" SET "officialPartner" = true WHERE id = 'partner'; ALTER TABLE "Profile" RENAME COLUMN email TO email_away"#)
            .await;
        let shut = ask(
            &desks(&run, &serde_json::json!(["desk@example.test"])),
            "partner",
        )
        .await;
        run.sql(r#"ALTER TABLE "Profile" RENAME COLUMN email_away TO email; ALTER TABLE "Seller" RENAME COLUMN "taxActive" TO away"#)
            .await;
        let request = desks(&run, &nobody);
        let failed = ask(&request, "partner").await;
        run.sql(r#"ALTER TABLE "Seller" RENAME COLUMN away TO "taxActive""#)
            .await;
        assert!(!shut.unwrap());
        assert!(failed.is_err());
        assert!(ask(&request, "partner").await.unwrap());
    }
}

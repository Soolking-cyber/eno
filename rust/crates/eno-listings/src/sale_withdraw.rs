//! `src/lib/core/sale-withdraw.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::trade_loop::SALE_CONFIRM_NOTIFICATION;
use eno_db::Db;

/// A listing back on sale asks nobody: every "did you buy this?" about it leaves the bells, whoever was asked. A failure is logged and never
/// fails the relist.
///
/// ⚠️ `Notification` has no index on `listingId`: only for a real relist, never for a sync that sends `active` again.
pub async fn withdraw_sale_questions(db: &Db, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let gone =
        sqlx::query(r#"DELETE FROM "Notification" WHERE type = $1 AND "listingId" = ANY($2)"#)
            .bind(SALE_CONFIRM_NOTIFICATION)
            .bind(ids)
            .execute(db.one_write())
            .await;
    if let Err(error) = gone {
        tracing::error!(%error, op = "sale-withdraw.withdrawSaleQuestions");
    }
}

//! `src/lib/listing-photo-desk.ts`; unit `shared:lib#27`, note `shared-lib-27.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eno_base::edition::EditionConfig;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, sqlx};
use tokio::sync::Mutex;

const LIVES: Duration = Duration::from_secs(10 * 60);

type Ids = Arc<HashSet<String>>;
type Kept = Option<(Instant, Vec<String>, Ids)>;
/// One reads while the others wait for it. A failure is not kept.
static KEPT: Mutex<Kept> = Mutex::const_new(None);

async fn desk_ids(db: &Db, emails: Vec<String>) -> Result<Ids, DbError> {
    let mut kept = KEPT.lock().await;
    if let Some((at, of, ids)) = &*kept
        && at.elapsed() < LIVES
        && *of == emails
    {
        return Ok(ids.clone());
    }
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT s.id FROM "Seller" s JOIN "Profile" p ON p.id = s."ownerId" WHERE p.email = ANY($1)"#,
    )
    .bind(&emails)
    .fetch_all(db)
    .await?;
    let ids = Arc::new(ids.into_iter().collect::<HashSet<_>>());
    *kept = Some((Instant::now(), emails, ids.clone()));
    Ok(ids)
}

/// Whether the shop is one of the site's own desks, whose photos nobody has to check.
pub async fn is_photo_desk_seller(ctx: &Cx, seller_id: &str) -> Result<bool, Error> {
    if seller_id.is_empty() {
        return Ok(false);
    }
    let config = EditionConfig::from_env(|name| ctx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let mut emails: Vec<String> = Vec::new();
    for email in [
        config.hidden_desk_emails,
        config.visa_emails,
        config.trip_emails,
    ]
    .concat()
    {
        if !emails.contains(&email) {
            emails.push(email);
        }
    }
    // No address, no question: also when the database cannot answer.
    if emails.is_empty() {
        return Ok(false);
    }
    Ok(desk_ids(&ctx.db, emails).await?.contains(seller_id))
}

/// A test starts from other rows than the one before it.
#[cfg(test)]
pub(crate) async fn forget() {
    *KEPT.lock().await = None;
}

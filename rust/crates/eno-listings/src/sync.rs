//! `src/lib/core/sync.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! A partner sends its catalogue, each row under the partner's own id. New ids are created by the importer, known ones edited as by hand, and
//! a full sync hides the listings that are not in it.
//!
//! ⚠️ A row that would go back on sale and may not fails before anything of it is written. A hiring post whose stored
//! text is refused fails at the status and stays hidden.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::publish_guard::IdentityBlockCode;
use eno_base::taxonomy::LICENCE_CHECK_SUBCATEGORIES;
use eno_core::catalogue_seller::DeskScope;
use eno_core::cx::{Cx, Error};
use eno_core::listing_index::remove_from_index;
use eno_db::sqlx;
use eno_db::{BoxFuture, DbError, DbTime};
use eno_send::webhooks::{ListingEvent, dispatch_listing_events_batch};
use eno_trust::compliance_seller_publish_gate::{Decision, seller_publish_decision};
use eno_trust::enforcement::bulk_posting_budget;
use eno_trust::licence_check::{LicenceError, licence_blocked_ids};
use eno_trust::released_charge_gate::{released_charge_gate_for, released_charge_standing};
use futures_util::{StreamExt, stream};
use indexmap::IndexMap;
use js_compat::text::{trim, utf16_truncate};
use js_compat::value::to_text;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::bulk::{
    BULK_MAX_ROWS, BulkOutcome, BulkRow, BulkSeller, bulk_import_core, claim_rehosted_images,
    discard_rehosted_images, rehost_listing_image,
};
use crate::categories::scope_of;
use crate::listings::{Refusal, UpdateOpts, set_status, update};

/// Rows a call may bring. The callers hold it.
pub const SYNC_MAX_ROWS: usize = BULK_MAX_ROWS;

const VALID_STATUS: [&str; 3] = ["active", "sold", "hidden"];
/// UTF-16 units.
const EXTERNAL_ID_MAX: usize = 128;
const IMAGES_MAX: usize = 8;

/// The webhooks of 200 new listings, each delivery with a limit of its own.
const EVENTS_LIMIT: Duration = Duration::from_secs(600);
/// To take one listing out of the search index.
const REMOVAL_LIMIT: Duration = Duration::from_secs(15);
const REMOVALS_AT_ONCE: usize = 4;

/// A row as it was sent: `externalId` (or `external_id`), `categorySlug`, `title`, `description`, `price`, `district`, `condition`, `images`,
/// `status`. ⚠️ A key that is absent leaves its field alone, one that is `null` does not.
#[derive(Clone, Debug)]
pub struct SyncRow(pub Value);

impl SyncRow {
    fn external_id(&self) -> String {
        let sent = |key: &str| self.0.get(key).filter(|id| !id.is_null());
        let id = sent("externalId").or_else(|| sent("external_id"));
        let id = id.map(|id| to_text(Some(id))).unwrap_or_default();
        // Postgres cannot store a NUL, so such an id is none (DECISIONS-2 27).
        if id.contains('\0') {
            return String::new();
        }
        utf16_truncate(trim(&id), EXTERNAL_ID_MAX)
    }

    fn images(&self) -> Option<&Vec<Value>> {
        self.0.get("images")?.as_array()
    }

    /// Asks to be on sale. Only the plain word counts here, though the status of a list of one word is read as that word further on.
    fn wants_active(&self) -> bool {
        self.0.get("status").and_then(Value::as_str) == Some("active")
    }

    fn to_bulk(&self, external_id: &str) -> BulkRow {
        let names = [
            ("category_slug", "categorySlug"),
            ("title", "title"),
            ("description", "description"),
            ("price", "price"),
            ("district", "district"),
            ("condition", "condition"),
        ];
        let mut row: Map<String, Value> = names
            .into_iter()
            .filter_map(|(to, from)| Some((to.to_owned(), self.0.get(from)?.clone())))
            .collect();
        if let Some(images) = self.images() {
            let urls: Vec<String> = images
                .iter()
                .map(|url| trim(&to_text(Some(url))).to_owned())
                .filter(|url| !url.is_empty())
                .collect();
            row.insert("image_urls".to_owned(), urls.join("|").into());
        }
        row.insert("external_id".to_owned(), external_id.into());
        BulkRow(Value::Object(row))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    /// Touches only the rows that are sent.
    Partial,
    /// Hides what is active and was not sent.
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncAction {
    Created,
    Updated,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SyncRowResult {
    pub external_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub action: SyncAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Where a refused text stands and what it says: `<field>:<snippet>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl SyncRowResult {
    fn done(external_id: String, id: String, action: SyncAction) -> Self {
        Self {
            external_id: Some(external_id),
            id: Some(id),
            action,
            error: None,
            detail: None,
        }
    }

    fn failed(external_id: Option<String>, id: Option<String>, error: impl Into<String>) -> Self {
        Self {
            external_id,
            id,
            action: SyncAction::Failed,
            error: Some(error.into()),
            detail: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SyncOutcome {
    pub created: usize,
    pub updated: usize,
    pub retired: u64,
    pub failed: usize,
    pub results: Vec<SyncRowResult>,
    /// Why rows were refused, when it was the seller's identity.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "identity_code"
    )]
    pub blocked: Option<IdentityBlockCode>,
}

fn identity_code<S: Serializer>(
    code: &Option<IdentityBlockCode>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    code.map(IdentityBlockCode::as_str).serialize(serializer)
}

/// What a sync leaves to the importer, the edit and the work after the answer; the tests stand in for them.
trait Work: Sync {
    fn import<'a>(
        &'a self,
        seller: &'a BulkSeller,
        rows: &'a [BulkRow],
        decision: Decision,
    ) -> BoxFuture<'a, Result<BulkOutcome, Error>>;
    fn rehost<'a>(&'a self, url: &'a str, seller: &'a str) -> BoxFuture<'a, Option<String>>;
    fn claim<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()>;
    fn discard<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()>;
    /// `updateListingCore(id, body, { photoRefusal: false })`: a refused photo is taken off the listing later and never fails the row, whose
    /// price and stock would be lost.
    fn update<'a>(
        &'a self,
        id: &'a str,
        body: &'a Map<String, Value>,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>>;
    fn set_status<'a>(
        &'a self,
        id: &'a str,
        status: &'a str,
        decision: Decision,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>>;
    /// Tells the partner's webhooks, after the answer.
    fn created(&self, ids: Vec<String>, seller: &str);
    /// Takes hidden listings out of the search index, after the answer.
    fn retired(&self, ids: Vec<String>);
}

struct Live<'c>(&'c Cx);

impl Work for Live<'_> {
    fn import<'a>(
        &'a self,
        seller: &'a BulkSeller,
        rows: &'a [BulkRow],
        decision: Decision,
    ) -> BoxFuture<'a, Result<BulkOutcome, Error>> {
        Box::pin(bulk_import_core(self.0, seller, rows, Some(decision)))
    }

    fn rehost<'a>(&'a self, url: &'a str, seller: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(rehost_listing_image(self.0, url, Some(seller)))
    }

    fn claim<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()> {
        Box::pin(claim_rehosted_images(self.0, fresh))
    }

    fn discard<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()> {
        Box::pin(discard_rehosted_images(self.0, fresh))
    }

    fn update<'a>(
        &'a self,
        id: &'a str,
        body: &'a Map<String, Value>,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>> {
        let opts = UpdateOpts {
            photo_refusal: false,
            require_apply_by: false,
        };
        Box::pin(async move { Ok(update(self.0, id, body, opts).await?.map(drop)) })
    }

    fn set_status<'a>(
        &'a self,
        id: &'a str,
        status: &'a str,
        decision: Decision,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>> {
        Box::pin(async move {
            let done = set_status(self.0, id, status, None, Some(decision)).await?;
            Ok(done.map(drop))
        })
    }

    fn created(&self, ids: Vec<String>, seller: &str) {
        let (cx, seller) = (self.0.clone(), seller.to_owned());
        self.0
            .db
            .spawn_tracked("listing.created", EVENTS_LIMIT, async move {
                dispatch_listing_events_batch(&cx, &ListingEvent::Created, &ids, &seller).await;
            });
    }

    fn retired(&self, ids: Vec<String>) {
        let cx = self.0.clone();
        let rounds = u32::try_from(ids.len().div_ceil(REMOVALS_AT_ONCE)).unwrap_or(u32::MAX);
        let limit = REMOVAL_LIMIT.saturating_mul(rounds);
        self.0
            .db
            .spawn_tracked("sync.removeFromIndex", limit, async move {
                let cx = &cx;
                stream::iter(ids)
                    .for_each_concurrent(REMOVALS_AT_ONCE, |id| async move {
                        let removal = remove_from_index(cx, &id);
                        if tokio::time::timeout(REMOVAL_LIMIT, removal).await.is_err() {
                            tracing::warn!(id, "a hidden listing stays in the search index");
                        }
                    })
                    .await;
            });
    }
}

fn licence(error: LicenceError) -> Error {
    match error {
        LicenceError::Db(error) => Error::Db(error),
        error => Error::Other(error.to_string()),
    }
}

/// A listing the shop has already.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Known {
    id: String,
    external_id: String,
    status: String,
    subcategory_slug: Option<String>,
    verified: bool,
}

/// Brings the shop's listings in line with `rows`. Rows fail one by one and are named in `results`; the sync itself goes on. Call it inside
/// `Db::run_to_end`.
///
/// # Errors
/// The database's. What was written before stays.
pub async fn sync_listings_core(
    cx: &Cx,
    seller: &BulkSeller,
    rows: &[SyncRow],
    mode: SyncMode,
) -> Result<SyncOutcome, Error> {
    sync_with(cx, &Live(cx), seller, rows, mode).await
}

async fn sync_with<W: Work>(
    cx: &Cx,
    work: &W,
    seller: &BulkSeller,
    rows: &[SyncRow],
    mode: SyncMode,
) -> Result<SyncOutcome, Error> {
    let scope = scope_of(cx)?;
    // ⛔ Here and not only in the routes: an account that is held may not touch its listings through any caller.
    if let Some(owner) = seller.owner_id {
        let desks = DeskScope::new(scope.clone());
        let budget = bulk_posting_budget(&cx.db, &desks, owner, &seller.id).await?;
        if let Some(shut) = budget.blocked {
            let refused = |row: &SyncRow| {
                let ext = Some(row.external_id()).filter(|ext| !ext.is_empty());
                SyncRowResult::failed(ext, None, shut.error)
            };
            return Ok(SyncOutcome {
                created: 0,
                updated: 0,
                retired: 0,
                failed: rows.len(),
                results: rows.iter().map(refused).collect(),
                blocked: None,
            });
        }
    }
    let mut results: Vec<SyncRowResult> = Vec::new();

    // Once for the whole call. It refuses only what would become public: a new price on a live listing passes.
    let decision = seller_publish_decision(cx, seller.owner_id, false, None).await?;
    let refused = match decision {
        Decision::Allowed => None,
        Decision::Refused(code) => Some(code),
    };

    // An id sent twice is one listing: the place of its first row, the content of its last.
    let mut valid: IndexMap<String, &SyncRow> = IndexMap::new();
    for row in rows {
        let ext = row.external_id();
        if ext.is_empty() {
            let error = "externalId is required";
            results.push(SyncRowResult::failed(None, None, error));
        } else {
            valid.insert(ext, row);
        }
    }
    let ext_ids: Vec<&str> = valid.keys().map(String::as_str).collect();
    let known: Vec<Known> = if ext_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            r#"SELECT id, "externalId", status, "subcategorySlug", verified FROM "Listing" WHERE "sellerId" = $1 AND "externalId" = ANY($2)"#,
        )
        .bind(&seller.id)
        .bind(&ext_ids)
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?
    };
    let known: HashMap<&str, &Known> = known
        .iter()
        .map(|listing| (listing.external_id.as_str(), listing))
        .collect();

    let mut created_ids: Vec<String> = Vec::new();
    let to_create: Vec<(&String, &&SyncRow)> = valid
        .iter()
        .filter(|(ext, _)| !known.contains_key(ext.as_str()))
        .collect();
    if !to_create.is_empty() {
        let new: Vec<BulkRow> = to_create
            .iter()
            .map(|(ext, row)| row.to_bulk(ext))
            .collect();
        let imported = work.import(seller, &new, decision).await?;
        for ((ext, _), made) in to_create.iter().zip(imported.results) {
            let ext = (*ext).clone();
            results.push(match made.id.filter(|id| !id.is_empty()) {
                Some(id) => {
                    created_ids.push(id.clone());
                    SyncRowResult::done(ext, id, SyncAction::Created)
                }
                None => {
                    let error = made.error.filter(|error| !error.is_empty());
                    let error = error.unwrap_or_else(|| "create failed".to_owned());
                    SyncRowResult::failed(Some(ext), None, error)
                }
            });
        }
        // The importer tells nobody.
        if !created_ids.is_empty() {
            work.created(created_ids.clone(), &seller.id);
        }
    }

    let to_update: Vec<(&String, &SyncRow, &Known)> = valid
        .iter()
        .filter_map(|(ext, row)| Some((ext, *row, *known.get(ext.as_str())?)))
        .collect();
    let standing = if to_update.is_empty() {
        None
    } else {
        released_charge_standing(&cx.db, seller.owner_id).await?
    };
    // ⛔ A listing that was moved into e-Visa or Legal & permits in the dashboard is not put back on sale here before its licence was
    // checked. One that is not verified stays hidden from buyers whatever its status, so it is not asked about.
    let revived_in_aisle: Vec<String> = to_update
        .iter()
        .filter(|(_, row, listing)| {
            let aisle = listing.subcategory_slug.as_deref().unwrap_or("");
            row.wants_active()
                && listing.status != "active"
                && listing.verified
                && LICENCE_CHECK_SUBCATEGORIES.contains(&aisle)
        })
        .map(|(_, _, listing)| listing.id.clone())
        .collect();
    let blocked = licence_blocked_ids(&cx.db, &scope, &revived_in_aisle, None).await;
    let licence_blocked: HashSet<String> = blocked.map_err(licence)?;

    let mut updated = 0;
    for (ext, row, listing) in to_update {
        let fail =
            |error: &str| SyncRowResult::failed(Some(ext.clone()), Some(listing.id.clone()), error);
        // ⛔ eno.vn took this one down; a seller's own deletion gives the id free. It is neither edited nor put back.
        if listing.status == LISTING_REMOVED {
            results.push(fail("listing_removed"));
            continue;
        }
        if row.wants_active() && listing.status != "active" {
            if let Some(code) = refused {
                results.push(fail(code.as_str()));
                continue;
            }
            // Counted anew for each row: this call has taken down and created some itself.
            if let Some(standing) = standing
                && released_charge_gate_for(&cx.db, standing, &seller.id)
                    .await?
                    .remaining
                    <= 0
            {
                results.push(fail("released_charge_listing_cap"));
                continue;
            }
            if licence_blocked.contains(&listing.id) {
                results.push(fail("licence_check_required"));
                continue;
            }
        }
        results.push(
            match change(work, seller, row, &listing.id, decision).await {
                Ok(Ok(())) => {
                    updated += 1;
                    SyncRowResult::done(ext.clone(), listing.id.clone(), SyncAction::Updated)
                }
                Ok(Err(refusal)) => SyncRowResult {
                    detail: refusal.detail.filter(|detail| !detail.is_empty()),
                    ..fail(refusal.error)
                },
                Err(error) => {
                    tracing::error!(op = "sync.update", id = %listing.id, %error);
                    fail("update failed")
                }
            },
        );
    }

    // ⛔ Never without an id: a full sync whose rows all lack one would hide the whole shop.
    let mut retired = 0;
    if mode == SyncMode::Full && !ext_ids.is_empty() {
        let ids: Vec<String> = sqlx::query_scalar(
            r#"SELECT id FROM "Listing"
                WHERE "sellerId" = $1 AND status = 'active' AND "externalId" IS NOT NULL AND "externalId" <> ALL($2)"#,
        )
        .bind(&seller.id)
        .bind(&ext_ids)
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
        if !ids.is_empty() {
            // `active` once more: a listing removed since the read must not come back as a hidden one.
            retired = sqlx::query(
                r#"UPDATE "Listing" SET status = 'hidden', "updatedAt" = $2 WHERE id = ANY($1) AND status = 'active'"#,
            )
            .bind(&ids)
            .bind(DbTime::now())
            .execute(cx.db.one_write())
            .await
            .map_err(DbError::from)?
            .rows_affected();
            work.retired(ids);
        }
    }

    let failed = results
        .iter()
        .filter(|result| result.action == SyncAction::Failed)
        .count();
    let blocked = refused.filter(|code| {
        let cost_a_row = |r: &SyncRowResult| r.error.as_deref() == Some(code.as_str());
        results.iter().any(cost_a_row)
    });
    Ok(SyncOutcome {
        created: created_ids.len(),
        updated,
        retired,
        failed,
        results,
        blocked,
    })
}

/// One known listing: its fields first, then its status.
async fn change<W: Work>(
    work: &W,
    seller: &BulkSeller,
    row: &SyncRow,
    id: &str,
    decision: Decision,
) -> Result<Result<(), Refusal>, Error> {
    let mut body = Map::new();
    for key in ["title", "description", "price", "district", "condition"] {
        if let Some(value) = row.0.get(key) {
            body.insert(key.to_owned(), value.clone());
        }
    }
    // The pictures this row stored: a listing holds them from now on, or they go again when the edit is refused.
    let mut fresh: Vec<String> = Vec::new();
    if let Some(images) = row.images() {
        let mut hosted: Vec<String> = Vec::new();
        for image in images.iter().take(IMAGES_MAX) {
            let source = to_text(Some(image));
            let Some(url) = work.rehost(&source, &seller.id).await else {
                continue;
            };
            if url != source {
                fresh.push(url.clone());
            }
            hosted.push(url);
        }
        body.insert("images".to_owned(), json!(hosted));
    }
    if !body.is_empty() {
        if let Err(refusal) = work.update(id, &body).await? {
            work.discard(&fresh).await;
            return Ok(Err(refusal));
        }
        work.claim(&fresh).await;
    }
    if let Some(status) = row.0.get("status") {
        let status = to_text(Some(status));
        if VALID_STATUS.contains(&status.as_str()) {
            return work.set_status(id, &status, decision).await;
        }
    }
    Ok(Ok(()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "sync_tests.rs"]
mod tests;

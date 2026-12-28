//! `src/lib/listing-photo-pass.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
//!
//! Reads the photos of one listing and acts on them: all of them bad holds the listing, some bad ones are taken out, a held listing with good
//! photos goes public again. A photo nobody could read changes nothing; the listing waits in the queue for the next pass.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::review_seat_accounts::REVIEW_SEAT_HELD_NOTE;
use eno_core::cx::{Cx, Error};
use eno_core::listing_surfaces::refresh_listing_surfaces;
use eno_db::{BoxFuture, DbError, DbTime, Tx, cuid, sqlx};
use futures_util::{StreamExt, stream};
use js_compat::json as js_json;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ai_guard::PhotoCheckLane;
use crate::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use crate::compliance_identity_holds::edition_scope;
use crate::licence_stamp::LICENCE_HELD_NOTE;
use crate::listing_photo_check::{ExemptInput, Refused, TEXTS, flyer_rule_for, photo_check_exempt};
use crate::listing_photo_desk::is_photo_desk_seller;
use crate::listing_photo_hold::{
    PHOTO_HELD_NOTE, RemovedPhoto, StrippedPhotos, stripped_photos_of,
};
use crate::listing_photo_hooks::{enqueue_photo_checks, photo_check_done, photo_rules_live};
use crate::listing_photo_refusal::photo_key;
use crate::listing_photo_verdict::{
    Confirm, PhotoClearance, Source, Verdict, VerdictOptions, listing_photo_verdict,
};
use crate::publish_listings::{PublishMode, publish_listings};
use crate::storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones};

const LISTINGS_BUCKET: &str = "listings";
/// How long a photo that was taken out can be put back.
pub const STRIPPED_KEEP_MS: i64 = 180 * 24 * 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoVerdict {
    Ok,
    Bad(Refused),
    Unknown { budget: bool },
}

/// What a pass does or, without the switch, would do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoPlan {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<bool>,
    /// The places of the photos that go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strip: Option<Vec<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<bool>,
    /// A photo could not be judged: the listing is looked at again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
}

#[must_use]
pub fn plan_photo_pass(v: &[PhotoVerdict], held: bool) -> PhotoPlan {
    let places = v.iter().enumerate();
    let bad: Vec<usize> = places
        .filter(|(_, verdict)| matches!(verdict, PhotoVerdict::Bad(_)))
        .map(|(at, _)| at)
        .collect();
    let mut plan = PhotoPlan::default();
    let unknown = |v: &PhotoVerdict| matches!(v, PhotoVerdict::Unknown { .. });
    if v.iter().any(unknown) {
        plan.pending = Some(true);
    }
    let good = v.contains(&PhotoVerdict::Ok);
    if !bad.is_empty() && !good {
        if plan.pending.is_none() && !held {
            plan.hold = Some(true);
        }
        return plan;
    }
    if plan.pending.is_none() && held && !v.is_empty() {
        plan.release = Some(true);
    }
    if !bad.is_empty() {
        plan.strip = Some(bad);
    }
    plan
}

/// Asked before a listing is held or loses photos: the breaker of a whole run.
pub trait MayWrite: Send + Sync {
    fn may_write<'a>(
        &'a self,
        listing_id: &'a str,
        seller_id: &'a str,
        plan: &'a PhotoPlan,
    ) -> BoxFuture<'a, Result<bool, Error>>;
}

#[derive(Clone, Default)]
pub struct PhotoPassOptions {
    /// None: as the switch says.
    pub dry_run: Option<bool>,
    /// The shops whose breaker an admin opened by hand.
    pub allow: HashSet<String>,
    pub may_write: Option<Arc<dyn MayWrite>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    Gone,
    Exempt,
    /// Another mark holds the listing back already.
    Marked,
    NotPublic,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Wrote {
    Held,
    Stripped,
    Released,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Breaker {
    Storefront,
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PhotoPassResult {
    Skipped {
        skip: Skip,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        plan: PhotoPlan,
        dry_run: bool,
        wrote: Vec<Wrote>,
        #[serde(skip_serializing_if = "Option::is_none")]
        breaker: Option<Breaker>,
        #[serde(skip_serializing_if = "Option::is_none")]
        budget: Option<bool>,
    },
}

/// Where the verdicts come from; a test has its own.
pub(crate) trait Judge: Send + Sync {
    fn judge<'a>(
        &'a self,
        ctx: &'a Cx,
        key: String,
        options: VerdictOptions,
    ) -> BoxFuture<'a, Verdict>;
}

struct Models;

impl Judge for Models {
    fn judge<'a>(
        &'a self,
        ctx: &'a Cx,
        key: String,
        options: VerdictOptions,
    ) -> BoxFuture<'a, Verdict> {
        let source = Source {
            key: Some(key),
            ..Source::default()
        };
        Box::pin(listing_photo_verdict(ctx, source, options))
    }
}

#[derive(Clone, sqlx::FromRow)]
struct Row {
    id: String,
    images: String,
    status: String,
    verified: bool,
    held: bool,
    notes: Option<String>,
    seller_id: String,
    subcategory: Option<String>,
    category: String,
    owner: Option<Uuid>,
    official_partner: bool,
    handle: Option<String>,
    locale: Option<String>,
    email: Option<String>,
}

impl Row {
    /// Hidden by this very pass.
    fn photo_held(&self) -> bool {
        !self.verified && self.notes.as_deref() == Some(PHOTO_HELD_NOTE)
    }
}

pub async fn photo_pass_by_id(
    ctx: &Cx,
    id: &str,
    lane: PhotoCheckLane,
    o: &PhotoPassOptions,
) -> PhotoPassResult {
    pass_with(ctx, &Models, id, lane, o).await
}

pub(crate) async fn pass_with(
    ctx: &Cx,
    judge: &dyn Judge,
    id: &str,
    lane: PhotoCheckLane,
    o: &PhotoPassOptions,
) -> PhotoPassResult {
    pass(ctx, judge, id, lane, o).await.unwrap_or_else(|error| {
        tracing::error!(op = "listing-photo.pass", listing = id, %error, "photo check");
        PhotoPassResult::Skipped { skip: Skip::Failed }
    })
}

const AT_ONCE: usize = 4;

async fn pass(
    ctx: &Cx,
    judge: &dyn Judge,
    id: &str,
    lane: PhotoCheckLane,
    o: &PhotoPassOptions,
) -> Result<PhotoPassResult, Error> {
    let skip = |skip| Ok(PhotoPassResult::Skipped { skip });
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT l.id, l.images, l.status, l.verified, l."identityHold" AS held, l."verificationNotes" AS notes, l."sellerId" AS seller_id,
               l."subcategorySlug" AS subcategory, c.slug AS category, s."ownerId" AS owner, s."officialPartner" AS official_partner,
               h.handle, p.locale, p.email
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
             LEFT JOIN "Handle" h ON h."sellerId" = s.id LEFT JOIN "Profile" p ON p.id = s."ownerId" WHERE l.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&ctx.db)
    .await
    .map_err(DbError::from)?;
    let Some(row) = row.filter(|row| row.status != LISTING_REMOVED) else {
        return skip(Skip::Gone);
    };
    let held = row.photo_held();
    let exempt = photo_check_exempt(&ExemptInput {
        category: &row.category,
        subcategory: row.subcategory.as_deref(),
        seller_id: &row.seller_id,
        handle: row.handle.as_deref(),
        ownerless: row.owner.is_none(),
        official_partner: row.official_partner,
        owner_email: row.email.as_deref(),
    }) || is_photo_desk_seller(ctx, &row.seller_id).await?;
    if exempt && !held {
        return skip(Skip::Exempt);
    }
    if matches!(
        row.notes.as_deref(),
        Some(LICENCE_HELD_NOTE | REVIEW_SEAT_HELD_NOTE)
    ) {
        return skip(Skip::Marked);
    }
    if !held && !row.verified && !row.held {
        return skip(Skip::NotPublic);
    }

    let images = parse_images(&row.images);
    let verdicts = if exempt {
        Vec::new()
    } else {
        let refused_before = if held {
            held_keys(ctx, id).await?
        } else {
            HashSet::new()
        };
        verdicts_of(ctx, judge, &row, &images, lane, &refused_before).await
    };
    let plan = if exempt {
        PhotoPlan {
            release: Some(true),
            ..PhotoPlan::default()
        }
    } else {
        plan_photo_pass(&verdicts, held)
    };
    let budget = verdicts
        .contains(&PhotoVerdict::Unknown { budget: true })
        .then_some(true);
    let dry_run = o.dry_run.unwrap_or(!photo_rules_live(&ctx.config));
    if dry_run {
        return Ok(PhotoPassResult::Done {
            plan,
            dry_run,
            wrote: Vec::new(),
            breaker: None,
            budget,
        });
    }

    let mut breaker = None;
    if plan.hold.is_some() || plan.strip.is_some() {
        if !storefront_may_write(ctx, &row.seller_id, &o.allow).await? {
            breaker = Some(Breaker::Storefront);
        } else if let Some(run) = &o.may_write
            && !run.may_write(&row.id, &row.seller_id, &plan).await?
        {
            breaker = Some(Breaker::Run);
        }
    }
    let mut wrote = Vec::new();
    if breaker.is_none() {
        let done = write(ctx, &row, &images, &verdicts, &plan, &mut wrote).await;
        // Also after a failure half way: what was written shows.
        if !wrote.is_empty() {
            refresh_listing_surfaces(ctx, vec![id.to_owned()], "photoCheck", true, false);
        }
        done?;
    }
    let again = plan.pending.is_some()
        || breaker.is_some()
        || (plan.release.is_some() && !wrote.contains(&Wrote::Released));
    if again {
        enqueue_photo_checks(&ctx.db, &[id.to_owned()]).await;
    } else {
        photo_check_done(&ctx.db, id).await;
    }
    Ok(PhotoPassResult::Done {
        plan,
        dry_run,
        wrote,
        breaker,
        budget,
    })
}

async fn write(
    ctx: &Cx,
    row: &Row,
    images: &[String],
    verdicts: &[PhotoVerdict],
    plan: &PhotoPlan,
    wrote: &mut Vec<Wrote>,
) -> Result<(), Error> {
    if plan.hold.is_some() && hold(ctx, row, &refused(ctx, images, verdicts, None)).await? {
        wrote.push(Wrote::Held);
    }
    let mut checked = Some(row.images.clone());
    if let Some(remove) = &plan.strip {
        let removed = refused(ctx, images, verdicts, Some(remove));
        checked = strip(ctx, row, images, removed, remove).await?;
        if checked.is_some() {
            wrote.push(Wrote::Stripped);
        }
    }
    if plan.release.is_some()
        && let Some(checked) = checked
        && release(ctx, row, &checked).await?
    {
        wrote.push(Wrote::Released);
    }
    Ok(())
}

/// Each address once, however often the listing shows it.
async fn verdicts_of(
    ctx: &Cx,
    judge: &dyn Judge,
    row: &Row,
    images: &[String],
    lane: PhotoCheckLane,
    refused_before: &HashSet<String>,
) -> Vec<PhotoVerdict> {
    let mut once: Vec<&String> = Vec::new();
    for url in images {
        if !once.contains(&url) {
            once.push(url);
        }
    }
    let one = |url: &'_ String| {
        let url = url.clone();
        async move {
            let Some(key) = photo_key(&ctx.config, &url) else {
                return (url, PhotoVerdict::Unknown { budget: false });
            };
            let confirm = if refused_before.contains(&key) {
                Confirm::Both
            } else {
                Confirm::After
            };
            let options = VerdictOptions {
                listing_id: Some(row.id.clone()),
                confirm: Some(confirm),
                ..VerdictOptions::new(lane, flyer_rule_for(&row.category))
            };
            let verdict = match judge.judge(ctx, key, options).await {
                Verdict::Ok { .. } => PhotoVerdict::Ok,
                Verdict::Refused {
                    rule,
                    confirmed: true,
                    ..
                } => PhotoVerdict::Bad(rule),
                Verdict::Budget => PhotoVerdict::Unknown { budget: true },
                Verdict::Refused { .. } | Verdict::Unavailable => {
                    PhotoVerdict::Unknown { budget: false }
                }
            };
            (url, verdict)
        }
    };
    let found: HashMap<String, PhotoVerdict> = stream::iter(once)
        .map(one)
        .buffer_unordered(AT_ONCE)
        .collect()
        .await;
    let known = |url: &String| found.get(url).copied();
    let missing = PhotoVerdict::Unknown { budget: false };
    images
        .iter()
        .map(|url| known(url).unwrap_or(missing))
        .collect()
}

/// The photos the listing was last held for: they need both models to come back.
async fn held_keys(ctx: &Cx, id: &str) -> Result<HashSet<String>, DbError> {
    let detail: Option<String> = sqlx::query_scalar(
        r#"SELECT detail::text FROM compliance_audit WHERE action = 'listing.photo.held' AND "subjectType" = 'listing' AND "subjectId" = $1
            ORDER BY id DESC LIMIT 1"#,
    )
    .bind(id)
    .fetch_optional(&ctx.db)
    .await?;
    let detail = detail.and_then(|detail| js_json::parse(&detail).ok());
    let photos = detail
        .as_ref()
        .and_then(|detail| detail.get("photos")?.as_array());
    let keys = photos
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("key")?.as_str());
    Ok(keys.map(str::to_owned).collect())
}

const WEEK_MS: i64 = 7 * 24 * 3_600_000;

/// At most ten listings of a shop, or a quarter of it, a week. Past that somebody has to look: the models may be wrong about this shop.
async fn storefront_may_write(
    ctx: &Cx,
    seller_id: &str,
    allow: &HashSet<String>,
) -> Result<bool, DbError> {
    let tripped = format!("listing-photo:tripped:{seller_id}");
    if allow.contains(seller_id) {
        ctx.db.kv().delete(&tripped).await?;
        return Ok(true);
    }
    if ctx.db.kv().get::<Value>(&tripped).await?.is_some() {
        return Ok(false);
    }
    let now = DbTime::now();
    let (week, rows): (i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM compliance_audit a JOIN "Listing" l ON l.id = a."subjectId"
                    WHERE l."sellerId" = $1 AND a."subjectType" = 'listing' AND a.action IN ('listing.photo.held', 'listing.photo.stripped')
                      AND a."occurredAt" >= $2),
                  (SELECT count(*) FROM "Listing" WHERE "sellerId" = $1
                      AND ((status = 'active' AND verified) OR "verificationNotes" = $3))"#,
    )
    .bind(seller_id)
    .bind(DbTime::from_millis(now.millis() - WEEK_MS))
    .bind(PHOTO_HELD_NOTE)
    .fetch_one(&ctx.db)
    .await?;
    if week < 10 || (week + 1).saturating_mul(4) <= rows {
        return Ok(true);
    }
    let at = js_compat::date::to_iso_string(now.millis() as f64).unwrap_or_default();
    ctx.db
        .kv()
        .set(&tripped, &json!({ "at": at }), None)
        .await?;
    Ok(false)
}

fn refused(
    ctx: &Cx,
    images: &[String],
    verdicts: &[PhotoVerdict],
    only: Option<&[usize]>,
) -> Vec<RemovedPhoto> {
    let one = |(at, (url, verdict)): (usize, (&String, &PhotoVerdict))| {
        let PhotoVerdict::Bad(rule) = verdict else {
            return None;
        };
        if only.is_some_and(|only| !only.contains(&at)) {
            return None;
        }
        Some(RemovedPhoto {
            i: i64::try_from(at).ok()?,
            url: url.clone(),
            key: photo_key(&ctx.config, url)?,
            rule: Some(json!(rule.as_str())),
        })
    };
    let photos = images.iter().zip(verdicts).enumerate();
    photos.filter_map(one).collect()
}

async fn wait_five_seconds(tx: &mut Tx<'_>) -> Result<(), DbError> {
    sqlx::query("SELECT set_config('lock_timeout', '5000ms', true)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn by_system<'a>(action: &'a str, listing: &'a str, detail: &'a Value) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::System,
        actor_id: None,
        actor_ip: None,
        action,
        subject_type: SubjectType::Listing,
        subject_id: listing,
        detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    }
}

/// Only while the listing is still as it was judged.
async fn hold(ctx: &Cx, row: &Row, photos: &[RemovedPhoto]) -> Result<bool, DbError> {
    let photos: Vec<Value> = photos
        .iter()
        .map(|p| json!({ "i": p.i, "key": p.key, "rule": p.rule }))
        .collect();
    let detail = json!({ "wasPublic": row.verified && row.status == "active", "parked": row.held, "photos": photos });
    let row = row.clone();
    ctx.db
        .transaction(move |tx| {
            Box::pin(async move {
                wait_five_seconds(tx).await?;
                let done = sqlx::query(
                    r#"UPDATE "Listing" SET verified = false, "identityHold" = false, "verificationNotes" = $6, "updatedAt" = $7
                        WHERE id = $1 AND status <> 'removed' AND images = $2 AND verified = $3 AND "identityHold" = $4
                          AND "verificationNotes" IS NOT DISTINCT FROM $5"#,
                )
                .bind(&row.id)
                .bind(&row.images)
                .bind(row.verified)
                .bind(row.held)
                .bind(&row.notes)
                .bind(PHOTO_HELD_NOTE)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
                if done.rows_affected() != 1 {
                    return Ok(false);
                }
                append_audit(tx, by_system("listing.photo.held", &row.id, &detail)).await?;
                bell(tx, &row, Wrote::Held).await?;
                Ok(true)
            })
        })
        .await
}

/// The photos that stay, as they are stored now. None: the listing has changed since it was judged.
async fn strip(
    ctx: &Cx,
    row: &Row,
    images: &[String],
    removed: Vec<RemovedPhoto>,
    remove: &[usize],
) -> Result<Option<String>, Error> {
    let kept = images.iter().enumerate();
    let kept: Vec<&String> = kept
        .filter(|(at, _)| !remove.contains(at))
        .map(|(_, url)| url)
        .collect();
    let kept = js_json::stringify(&kept)?;
    let detail = json!({ "before": images, "removed": removed });
    let gone: Vec<TombstoneRef> = removed
        .into_iter()
        .map(|photo| TombstoneRef {
            bucket: LISTINGS_BUCKET.to_owned(),
            path: photo.key,
        })
        .collect();
    let now = DbTime::now();
    let (cx, row, new) = (ctx.clone(), row.clone(), kept.clone());
    let done: Result<bool, Error> = ctx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                wait_five_seconds(tx).await?;
                // A mark on a listing that is public is left over from before.
                let stale = row.verified && row.notes.as_deref() == Some(PHOTO_HELD_NOTE);
                let done = sqlx::query(
                    r#"UPDATE "Listing" SET images = $7, "verificationNotes" = CASE WHEN $8 THEN NULL ELSE "verificationNotes" END, "updatedAt" = $9
                        WHERE id = $1 AND status <> 'removed' AND images = $2 AND status = $3 AND verified = $4 AND "identityHold" = $5
                          AND "verificationNotes" IS NOT DISTINCT FROM $6"#,
                )
                .bind(&row.id)
                .bind(&row.images)
                .bind(&row.status)
                .bind(row.verified)
                .bind(row.held)
                .bind(&row.notes)
                .bind(new)
                .bind(stale)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                if done.rows_affected() != 1 {
                    return Ok(false);
                }
                append_audit(tx, by_system("listing.photo.stripped", &row.id, &detail)).await?;
                let keep = json!({ "graceMs": STRIPPED_KEEP_MS });
                let reason = TombstoneReason::ListingPhotoStripped;
                write_tombstones(&cx, tx, &gone, &reason, now, &keep).await?;
                bell(tx, &row, Wrote::Stripped).await?;
                Ok(true)
            })
        })
        .await;
    Ok(done?.then_some(kept))
}

/// Public again, unless a report is open, the owner is held back or the photos are no longer those that were judged.
async fn release(ctx: &Cx, row: &Row, checked: &str) -> Result<bool, Error> {
    let scope = edition_scope(ctx)?;
    let desk = scope.desk_seller_ids().await;
    let desk = desk.map_err(|error| Error::Other(error.to_string()))?;
    let mode = PublishMode::PhotoRelease {
        checked_images: checked,
    };
    let done = publish_listings(ctx, &scope, std::slice::from_ref(&row.id), &desk, mode).await?;
    if done.affected == 0 && done.held == 0 {
        return Ok(false);
    }
    let detail = json!({ "parked": done.held > 0 });
    let tell = done.affected > 0 && row.status == "active";
    let (id, row) = (row.id.clone(), row.clone());
    let noted: Result<(), DbError> = ctx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                append_audit(tx, by_system("listing.photo.released", &row.id, &detail)).await?;
                if tell {
                    bell(tx, &row, Wrote::Released).await?;
                }
                Ok(())
            })
        })
        .await;
    if let Err(error) = noted {
        tracing::error!(op = "listing-photo.released", listing = %id, %error, "photo check");
    }
    Ok(true)
}

/// Tells the owner, if the shop has one.
async fn bell(tx: &mut Tx<'_>, row: &Row, kind: Wrote) -> Result<(), DbError> {
    let (Some(owner), Some(texts)) = (row.owner, TEXTS.as_ref()) else {
        return Ok(());
    };
    let (text, url) = match kind {
        Wrote::Held => (&texts.bells.held, format!("/listings/{}/edit", row.id)),
        Wrote::Stripped => (&texts.bells.stripped, format!("/listings/{}/edit", row.id)),
        Wrote::Released => (&texts.bells.released, format!("/listings/{}", row.id)),
    };
    let locale = row.locale.as_deref();
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, url, read, "createdAt") VALUES ($1, $2, 'system', $3, $4, $5, false, $6)"#,
    )
    .bind(cuid())
    .bind(owner)
    .bind(text.title.for_locale(locale))
    .bind(text.body.for_locale(locale))
    .bind(url)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Puts photos back behind the nearest photo that stood before them and is still there. Answers the new list and what came back.
#[must_use]
pub fn restore_order(
    current: &[String],
    strips: &[StrippedPhotos],
    keys: &[String],
) -> (Vec<String>, Vec<RemovedPhoto>) {
    let mut images = current.to_vec();
    let mut restored = Vec::new();
    for strip in strips {
        for photo in &strip.removed {
            if !keys.contains(&photo.key) || images.contains(&photo.url) {
                continue;
            }
            let stood = strip.before.iter().position(|url| *url == photo.url);
            let before = strip.before.iter().take(stood.unwrap_or(0)).rev();
            let place = before
                .filter_map(|url| images.iter().position(|there| there == url))
                .next()
                .map_or(0, |at| at + 1);
            images.insert(place, photo.url.clone());
            restored.push(photo.clone());
        }
    }
    (images, restored)
}

const MARGIN: Duration = Duration::from_secs(24 * 3600);

/// An admin puts photos back that a pass took out. Answers the addresses that came back; none: the listing is gone or was changed at the same
/// moment, and nothing was written.
pub async fn restore_stripped_photos(
    ctx: &Cx,
    listing_id: &str,
    keys: &[String],
    admin: &str,
    clearances: &[PhotoClearance],
) -> Result<Option<Vec<String>>, DbError> {
    let (id, keys, admin) = (listing_id.to_owned(), keys.to_vec(), admin.to_owned());
    let clearances = clearances.to_vec();
    let put: Result<Option<Vec<String>>, DbError> = ctx
        .db
        .transaction(move |tx| {
            Box::pin(async move { restore(tx, &id, &keys, &admin, &clearances).await })
        })
        .await;
    let put = put?;
    if put.as_ref().is_some_and(|urls| !urls.is_empty()) {
        let ids = vec![listing_id.to_owned()];
        refresh_listing_surfaces(ctx, ids, "photoCheck", true, false);
    }
    Ok(put)
}

async fn restore(
    tx: &mut Tx<'_>,
    id: &str,
    keys: &[String],
    admin: &str,
    clearances: &[PhotoClearance],
) -> Result<Option<Vec<String>>, DbError> {
    wait_five_seconds(tx).await?;
    let stored: Option<String> =
        sqlx::query_scalar(r#"SELECT images FROM "Listing" WHERE id = $1 AND status <> 'removed'"#)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    let Some(stored) = stored else {
        return Ok(None);
    };
    // A day less than the files are kept: one that goes tonight is not promised.
    let margin = i64::try_from(MARGIN.as_millis()).unwrap_or(0);
    let since = DbTime::from_millis(DbTime::now().millis() - STRIPPED_KEEP_MS + margin);
    let details: Vec<String> = sqlx::query_scalar(
        r#"SELECT detail::text FROM compliance_audit WHERE action = 'listing.photo.stripped' AND "subjectType" = 'listing' AND "subjectId" = $1
            AND "occurredAt" > $2 ORDER BY id DESC"#,
    )
    .bind(id)
    .bind(since)
    .fetch_all(&mut **tx)
    .await?;
    let strips: Vec<StrippedPhotos> = details
        .iter()
        .filter_map(|detail| stripped_photos_of(&js_json::parse(detail).ok()?))
        .collect();
    let (images, restored) = restore_order(&parse_images(&stored), &strips, keys);
    if !restored.is_empty() {
        let new = Value::from(images).to_string();
        let done = sqlx::query(
            r#"UPDATE "Listing" SET images = $3, "updatedAt" = $4 WHERE id = $1 AND status <> 'removed' AND images = $2"#,
        )
        .bind(id)
        .bind(&stored)
        .bind(new)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        if done.rows_affected() != 1 {
            return Ok(None);
        }
    }
    let said = |action, detail| (action, detail);
    let mut rows: Vec<(&str, Value)> = keys
        .iter()
        .map(|key| said("listing.photo.override", json!({ "key": key })))
        .collect();
    rows.extend(clearances.iter().map(|c| {
        let detail = json!({ "key": c.key, "sha": c.sha, "rule": c.rule.as_str() });
        said("listing.photo.cleared", detail)
    }));
    for (action, detail) in &rows {
        append_audit(tx, by_admin(action, id, admin, detail)).await?;
    }
    if restored.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let back: Vec<&str> = restored.iter().map(|photo| photo.key.as_str()).collect();
    sqlx::query(
        r#"DELETE FROM "StorageTombstone" WHERE bucket = $1 AND path = ANY($2) AND reason = 'listing_photo_stripped'"#,
    )
    .bind(LISTINGS_BUCKET)
    .bind(back)
    .execute(&mut **tx)
    .await?;
    let photos: Vec<Value> = restored
        .iter()
        .map(|photo| json!({ "i": photo.i, "key": photo.key }))
        .collect();
    let detail = json!({ "restored": photos });
    append_audit(tx, by_admin("listing.photo.restored", id, admin, &detail)).await?;
    Ok(Some(restored.into_iter().map(|photo| photo.url).collect()))
}

fn by_admin<'a>(
    action: &'a str,
    listing: &'a str,
    admin: &'a str,
    detail: &'a Value,
) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(admin),
        ..by_system(action, listing, detail)
    }
}

/// `Listing.images`: the texts in it, none when it is no list.
fn parse_images(stored: &str) -> Vec<String> {
    let Ok(Value::Array(items)) = js_json::parse(stored) else {
        return Vec::new();
    };
    let text = |item| match item {
        Value::String(url) => Some(url),
        _ => None,
    };
    items.into_iter().filter_map(text).collect()
}

#[cfg(test)]
#[path = "shared_lib_3_db_tests.rs"]
mod db_tests;
#[cfg(test)]
#[path = "listing_photo_tests.rs"]
mod tests;

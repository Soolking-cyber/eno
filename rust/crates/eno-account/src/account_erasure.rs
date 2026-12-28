//! `src/lib/core/account-erasure.ts`; unit `shared:lib/core#1`, note `shared-lib_core-1.md`.
//!
//! The one way an account is erased, asked for by its person or by an admin with a written request.
//!
//! Deleted: the shop with its listings and the reviews it received, the threads, the grants, the profile and, last, the login. Kept: the
//! reviews the person wrote, without a name; settled reports; the record that an identity was checked, without the person; who called whom,
//! without this person; the sign-in records the law asks for.
//!
//! ⛔ An account under enforcement or with an open report is not erased: a deletion must never be how a case disappears.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::{Duration, Instant};

use eno_auth::apple_siwa::{
    APPLE_MIN_CALL_MS, Apple, AppleConfig, ErasureQueue, IdentityState, SettleOpts, SettleOutcome,
    SettleTarget, Settled, UserState, has_queued_tokens, is_gotrue_user_not_found,
    queue_tokens_for_erasure, queue_unsettled_tokens,
};
use eno_base::{
    apple_signin::{AppleFlag, is_apple_relay_email},
    calls_types::CallEndReason,
    listing_image::listing_object_key,
    utils::mask_email_handle,
};
use eno_calls::{
    server_finish::after_call_ended,
    server_session::{EndedCallRow, end_calls_of_in},
};
use eno_core::{
    cx::{Cx, Error},
    listing_surfaces::refresh_listing_surfaces,
    outcome_store::purge_profile_sessions,
    supabase_admin::{
        BUSINESS_VERIFICATION_BUCKET, TEACHER_CVS_BUCKET, TEACHER_VIDEOS_BUCKET, admin_storage,
    },
    teachers_revalidate::{district_pages_of, revalidate_teacher_pages},
};
use eno_db::{BoxFuture, DbError, DbTime, Tx, TxOptions, sqlx};
use eno_fetch::{Bounds, Call, Method, Redirects};
use eno_trust::{
    business_verification_store::parse_verification_docs,
    compliance_audit::{ActorType, AuditInput, SubjectType, append_audit},
    listing_photo_hold::stripped_photos_of,
    storage_purge::purge_storage_objects,
    storage_tombstones::{TombstoneReason, TombstoneRef, clear_tombstones, write_tombstones},
};
use indexmap::IndexMap;
use js_compat::{json as js_json, text::utf16_truncate};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Nobody's id. The erased person's place in `DealConfirmationEvent` holds it.
pub const NIL_UUID: Uuid = Uuid::nil();

/// All of Apple's work while the person waits: the look at the identity, the wait for the lock and every call. What is not settled by then
/// stays queued for the daily retry.
pub const APPLE_ERASURE_BUDGET_MS: i64 = 9_000;

const APPLE_BUDGET: Duration = Duration::from_millis(APPLE_ERASURE_BUDGET_MS.unsigned_abs());
const APPLE_MIN_CALL: Duration = Duration::from_millis(APPLE_MIN_CALL_MS.unsigned_abs());

/// An account with hundreds of listings writes hundreds of tombstones.
const ERASURE_LIMIT: Duration = Duration::from_secs(30);
/// The tombstones of a whole folder.
const TOMBSTONES_LIMIT: Duration = Duration::from_secs(30);

const LOGIN_DELETE: Bounds = Bounds::new(Duration::from_secs(8), 64 * 1024);

/// Private: the papers of the visa desk, `<user>/<application>/<file>`.
const VISA_BUCKET: &str = "visa-documents";
/// The most the storage server lists at once.
const LIST_PAGE: u32 = 1000;
/// More than this is no person's folder: something is wrong, and the erasure must say so.
const MOST_LISTED: usize = 100_000;

/// UTF-16 units of an admin's reason. The audit row outlives the person.
const REASON_MAX: usize = 120;

/// What became of the stored files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeCounts {
    pub deleted: u64,
    pub kept: u64,
    pub foreign: u64,
    /// Not finished here: the sweep of the tombstones goes on with them.
    pub failed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EraseActor {
    Itself,
    Admin { email: String, reason: String },
}

/// What happened to the person's Sign in with Apple. ⛔ In doubt `Manual`: a needless "check your Apple Account" costs a look, a missing one
/// leaves eno in it for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AppleEraseStatus {
    /// Proven to be no Apple account.
    None,
    /// eno is gone from the Apple Account.
    Revoked,
    /// The daily retry has it.
    Queued,
    /// Only the person can see to it.
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EraseOutcome {
    Erased {
        purge: PurgeCounts,
        apple: AppleEraseStatus,
    },
    NotFound,
    /// Nothing was touched. An admin settles the reports or lifts the action first.
    UnderReview,
}

/// What an erasure does outside the database and the storage. The tests stand in for it.
trait Outside: Send + Sync {
    /// Whether anybody can have signed in with Apple here.
    fn on_offer(&self) -> bool;
    fn identity(&self, user: Uuid) -> BoxFuture<'_, IdentityState>;
    fn settle(
        &self,
        target: SettleTarget,
        opts: SettleOpts,
    ) -> BoxFuture<'_, Result<Vec<SettleOutcome>, DbError>>;
    fn user_state(&self, user: Uuid) -> BoxFuture<'_, UserState>;
    /// The pages and the search entries of deleted listings, the home page and the teachers' page.
    fn surfaces(&self, listings: Vec<String>);
    fn teacher_pages<'a>(
        &'a self,
        listing: Option<&'a str>,
        districts: &'a [Option<String>],
    ) -> BoxFuture<'a, ()>;
    fn call_ended(&self, call: EndedCallRow) -> BoxFuture<'_, ()>;
    fn purge<'a>(&'a self, urls: &'a [String]) -> BoxFuture<'a, Result<Value, Error>>;
}

struct Live {
    cx: Cx,
    apple: Apple,
}

impl Live {
    fn new(cx: &Cx) -> Self {
        let flag = AppleFlag::parse(cx.config.get("NEXT_PUBLIC_APPLE_SIGNIN"));
        Self {
            cx: cx.clone(),
            apple: Apple::new(AppleConfig::new(&cx.config, &flag), cx.fetch.clone()),
        }
    }
}

impl Outside for Live {
    fn on_offer(&self) -> bool {
        self.apple.on_offer()
    }

    fn identity(&self, user: Uuid) -> BoxFuture<'_, IdentityState> {
        Box::pin(self.apple.identity_state(user))
    }

    fn settle(
        &self,
        target: SettleTarget,
        opts: SettleOpts,
    ) -> BoxFuture<'_, Result<Vec<SettleOutcome>, DbError>> {
        Box::pin(self.apple.settle_queued_tokens(&self.cx.db, target, opts))
    }

    fn user_state(&self, user: Uuid) -> BoxFuture<'_, UserState> {
        Box::pin(self.apple.auth_user_state(&self.cx.db, user))
    }

    fn surfaces(&self, listings: Vec<String>) {
        refresh_listing_surfaces(&self.cx, listings, "accountErasure", true, true);
    }

    fn teacher_pages<'a>(
        &'a self,
        listing: Option<&'a str>,
        districts: &'a [Option<String>],
    ) -> BoxFuture<'a, ()> {
        Box::pin(revalidate_teacher_pages(&self.cx, listing, districts))
    }

    fn call_ended(&self, call: EndedCallRow) -> BoxFuture<'_, ()> {
        Box::pin(after_call_ended(&self.cx, call, CallEndReason::Hangup))
    }

    fn purge<'a>(&'a self, urls: &'a [String]) -> BoxFuture<'a, Result<Value, Error>> {
        Box::pin(purge_storage_objects(&self.cx, urls))
    }
}

/// Erases the account. It runs to its end even if the visitor leaves.
///
/// `apple_linked`: the caller's session names Apple. It can only add the notice about the Apple Account, never take it away.
///
/// # Errors
/// The database's, up to the commit: nothing is deleted then. What fails later is logged and never turns a finished erasure into an error.
pub async fn erase_account(
    cx: &Cx,
    profile: Uuid,
    actor: EraseActor,
    apple_linked: bool,
) -> Result<EraseOutcome, Error> {
    let own = cx.clone();
    cx.db
        .run_to_end(
            async move { erase(&own, &Live::new(&own), profile, actor, apple_linked).await },
        )
        .await
}

/// What Apple's status depends on beside the tokens.
struct AppleSigns<'a> {
    identity: IdentityState,
    on_offer: bool,
    linked: bool,
    email: Option<&'a str>,
}

async fn erase(
    cx: &Cx,
    outside: &impl Outside,
    id: Uuid,
    actor: EraseActor,
    apple_linked: bool,
) -> Result<EraseOutcome, Error> {
    let profile: Option<(Option<String>, String, Option<String>)> = sqlx::query_as(
        r#"SELECT "avatarUrl", "enforcementState", email FROM "Profile" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some((avatar, state, email)) = profile else {
        return Ok(EraseOutcome::NotFound);
    };
    let open: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Report" WHERE status = 'open'
             AND ("targetProfileId" = $1 OR "targetSellerId" = (SELECT id FROM "Seller" WHERE "ownerId" = $1))"#,
    )
    .bind(id)
    .fetch_one(&cx.db)
    .await
    .map_err(DbError::from)?;
    if matches!(state.as_str(), "held" | "suspended") || open > 0 {
        return Ok(EraseOutcome::UnderReview);
    }

    // Before anything is deleted: GoTrue forgets the identity with the login.
    let asked = Instant::now();
    let on_offer = outside.on_offer();
    let identity = if on_offer {
        outside.identity(id).await
    } else {
        IdentityState::None
    };
    let identity_time = asked.elapsed();
    // Not in the transaction: a failed read there would end the erasure, here it only leaves a district page old.
    let teacher = teacher_row(cx, id).await;

    let by = match &actor {
        EraseActor::Itself => "self".to_owned(),
        EraseActor::Admin { email, .. } => {
            let masked = mask_email_handle(Some(email)).unwrap_or_default();
            format!("admin:{masked}")
        }
    };
    let gone = {
        let own = cx.clone();
        cx.db
            .transaction_with(TxOptions::limit(ERASURE_LIMIT), move |tx| {
                Box::pin(async move { delete_rows(&own, tx, id, avatar, &actor).await })
            })
            .await?
    };

    purge_pages(outside, &gone.listings, teacher).await;
    for mut call in gone.calls {
        // Neither a line in the thread nor a push may name the person any more.
        for person in [&mut call.row.caller_id, &mut call.row.callee_id] {
            *person = person.filter(|person| *person != id);
        }
        outside.call_ended(call).await;
    }

    // ⛔ Before the login goes: Postgres deletes the visa cases with it, and with them the last trace of the scans. If their files cannot be
    // queued, the login stays: that can be put right by hand, a lost passport scan cannot be found.
    let desk = queue_folder(
        cx,
        VISA_BUCKET,
        id,
        "desk_list_failed",
        TombstoneReason::VisaApplicationDeleted,
    )
    .await
    .inspect_err(|error| {
        tracing::error!(op = "account-erasure.desk-objects", %error);
        tracing::error!(
            "[account-delete] desk objects NOT queued — auth user kept so the cascade cannot orphan them {id}"
        );
    })
    .ok();
    // The rows named some of these files; an upload that was never sent in has no row. ⛔ The log line is the only way back to them.
    let owned = queue_folder(
        cx,
        BUSINESS_VERIFICATION_BUCKET,
        id,
        "verification_list_failed",
        TombstoneReason::AccountDeleted,
    )
    .await
    .unwrap_or_else(|error| {
        tracing::error!(op = "account-erasure.verification-objects", %error);
        tracing::error!(
            "[account-delete] INCOMPLETE ERASURE — private verification prefix \"{id}/\" was not enumerated; objects under it are orphaned and must be removed by hand"
        );
        0.0
    });

    // After the rows and before the login, also when the login stays: for the person the account is gone.
    let deadline = Instant::now() + APPLE_BUDGET.saturating_sub(identity_time);
    let missing_table = gone.apple.missing_table;
    let settled = settle_apple_tokens(cx, outside, id, gone.apple, deadline).await;
    let login_gone = desk.is_some() && delete_login(cx, id).await;
    // Until now a sign-in elsewhere could still store a token.
    let mut swept = 0;
    if login_gone && !missing_table {
        match queue_unsettled_tokens(&cx.db, id).await {
            Ok(keys) => swept = keys.len(),
            Err(error) => tracing::error!(op = "account-erasure.apple-sweep", %error),
        }
    }
    let signs = AppleSigns {
        identity,
        on_offer,
        linked: apple_linked,
        email: email.as_deref(),
    };
    let apple = apple_erase_status(&settled, swept, &signs);
    tracing::info!(
        by,
        desk_queued = desk.unwrap_or_default(),
        owned_queued = owned,
        ?apple,
        "[account-delete] completed {id}"
    );
    let purge = purge_files(cx, outside, id, &gone.urls).await;
    Ok(EraseOutcome::Erased { purge, apple })
}

/// What the transaction leaves to the work after its commit.
struct Gone {
    listings: Vec<String>,
    /// Every address of a picture or a video, foreign ones too.
    urls: Vec<String>,
    calls: Vec<EndedCallRow>,
    apple: ErasureQueue,
}

async fn delete_rows(
    cx: &Cx,
    tx: &mut Tx<'_>,
    id: Uuid,
    avatar: Option<String>,
    actor: &EraseActor,
) -> Result<Gone, Error> {
    let mut urls: Vec<String> = avatar.into_iter().filter(|url| !url.is_empty()).collect();
    let mut private: Vec<TombstoneRef> = Vec::new();
    // First of all: these rows are found only through the shop and its threads.
    if exists(tx, "public.outcome_action").await? {
        purge_profile_sessions(&mut **tx, id, true).await?;
    }
    let listings = delete_shop(tx, id, &mut urls, &mut private).await?;
    // The name stands under the review for everybody to read.
    run(
        tx,
        r#"UPDATE "Review" SET author = 'Anonymous' WHERE "authorProfileId" = $1"#,
        id,
    )
    .await?;

    // The row goes with the profile, its files would not.
    let teacher: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT p."cvPath", p."videoPath" FROM "TeacherPrivate" p JOIN "TeacherProfile" t ON t.id = p."teacherProfileId"
           WHERE t."profileId" = $1"#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(DbError::from)?;
    let (cv, video) = teacher.unwrap_or_default();
    for (bucket, path) in [(TEACHER_CVS_BUCKET, cv), (TEACHER_VIDEOS_BUCKET, video)] {
        private.extend(path.and_then(|path| file(bucket, &path)));
    }
    forget_identity(tx, id, &mut private).await?;

    // ⛔ In this commit: from the moment the rows are gone something must still know the files.
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL");
    let host = host.unwrap_or_default();
    let mut files: Vec<TombstoneRef> = urls
        .iter()
        .filter_map(|url| listing_object_key(url, host))
        .map(|object| TombstoneRef {
            bucket: object.bucket.to_owned(),
            path: object.key,
        })
        .collect();
    files.extend(private);
    let reason = TombstoneReason::AccountDeleted;
    write_tombstones(cx, tx, &files, &reason, DbTime::now(), &Value::Null).await?;
    record(tx, id, actor, files.len()).await?;

    let calls = forget_calls(tx, id).await?;
    forget_deals(tx, id).await?;
    let apple = queue_tokens_for_erasure(tx, id).await?;
    // The person's sign-ins for assistants, also those without a shop. Never a key of a shop that lives on.
    run(
        tx,
        // Prisma's `startsWith` leaves the `_` a wildcard: any fourth character does.
        r#"DELETE FROM "ApiKey" WHERE "profileId" = $1 AND ("sellerId" IS NULL OR prefix LIKE 'oag_%')"#,
        id,
    )
    .await?;
    must_go(run(tx, r#"DELETE FROM "Profile" WHERE id = $1"#, id).await?)?;
    Ok(Gone {
        listings,
        urls,
        calls,
        apple,
    })
}

/// The shop as it is now: one made since the first look must not stay without an owner. Its listings' ids.
async fn delete_shop(
    tx: &mut Tx<'_>,
    id: Uuid,
    urls: &mut Vec<String>,
    private: &mut Vec<TombstoneRef>,
) -> Result<Vec<String>, Error> {
    type Shop = (String, Option<String>, Option<String>, Option<String>);
    let shop: Option<Shop> = sqlx::query_as(
        r#"SELECT id, "avatarUrl", "bannerUrl", "bannerMobileUrl" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(DbError::from)?;
    let Some((seller, avatar, banner, phone_banner)) = shop else {
        return Ok(Vec::new());
    };
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        r#"SELECT id, images, video FROM "Listing" WHERE "sellerId" = $1 ORDER BY id"#,
    )
    .bind(&seller)
    .fetch_all(&mut **tx)
    .await
    .map_err(DbError::from)?;
    let mut listings = Vec::with_capacity(rows.len());
    for (listing, images, video) in rows {
        listings.push(listing);
        urls.extend(images_of(&images));
        urls.extend(video.filter(|video| !video.is_empty()));
    }
    if !listings.is_empty() {
        // Photos the photo check took off are kept for 180 days. They go now.
        let strips: Vec<String> = sqlx::query_scalar(
            r#"SELECT detail::text FROM compliance_audit
               WHERE action = 'listing.photo.stripped' AND "subjectType" = 'listing' AND "subjectId" = ANY($1) ORDER BY id"#,
        )
        .bind(&listings)
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
        for detail in strips {
            let photos = stripped_photos_of(&js_json::parse(&detail)?);
            let removed = photos.into_iter().flat_map(|photos| photos.removed);
            urls.extend(removed.map(|photo| photo.url));
        }
    }
    let pictures = [avatar, banner, phone_banner];
    urls.extend(pictures.into_iter().flatten().filter(|url| !url.is_empty()));
    let papers: Vec<String> = sqlx::query_scalar(
        r#"SELECT documents::text FROM "SellerVerification" WHERE "sellerId" = $1 ORDER BY id"#,
    )
    .bind(&seller)
    .fetch_all(&mut **tx)
    .await
    .map_err(DbError::from)?;
    for papers in papers {
        let papers = parse_verification_docs(&js_json::parse(&papers)?);
        private.extend(
            papers
                .iter()
                .filter_map(|paper| file(BUSINESS_VERIFICATION_BUCKET, &paper.path)),
        );
    }

    // A settled report is kept for three years, but would go with its listing.
    sqlx::query(r#"UPDATE "Report" SET "listingId" = NULL WHERE "listingId" = ANY($1)"#)
        .bind(&listings)
        .execute(&mut **tx)
        .await
        .map_err(DbError::from)?;
    // Postgres does not let the shop go while a review names it.
    for sql in [
        r#"DELETE FROM "Review" WHERE "sellerId" = $1"#,
        r#"DELETE FROM "Listing" WHERE "sellerId" = $1"#,
    ] {
        let done = sqlx::query(sql).bind(&seller).execute(&mut **tx).await;
        done.map_err(DbError::from)?;
    }
    let done = sqlx::query(r#"DELETE FROM "Seller" WHERE id = $1"#)
        .bind(&seller)
        .execute(&mut **tx)
        .await
        .map_err(DbError::from)?;
    must_go(done.rows_affected())?;
    Ok(listings)
}

/// `[...JSON.parse(images)]`: the items of a list, the characters of a text. What is no text names no file of ours, and is counted.
fn images_of(images: &str) -> Vec<String> {
    match js_json::parse(images) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .map(|item| match item {
                Value::String(url) => url,
                other => other.to_string(),
            })
            .collect(),
        Ok(Value::String(text)) => text.chars().map(String::from).collect(),
        _ => Vec::new(),
    }
}

/// The record that somebody was checked stays, by its hash; who it was goes, and the photos of the document.
async fn forget_identity(
    tx: &mut Tx<'_>,
    id: Uuid,
    private: &mut Vec<TombstoneRef>,
) -> Result<(), Error> {
    let checks: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT id, evidence::text FROM identity_verifications WHERE "profileId" = $1 ORDER BY id"#,
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(DbError::from)?;
    for (check, evidence) in checks {
        let evidence = match evidence.as_deref().map(js_json::parse).transpose()? {
            Some(Value::Object(evidence)) => evidence,
            _ => Map::new(),
        };
        for name in ["documentPath", "selfiePath"] {
            let path = evidence.get(name).and_then(Value::as_str);
            private.extend(path.and_then(|path| file(BUSINESS_VERIFICATION_BUCKET, path)));
        }
        let kept = js_json::stringify(&without_person(evidence))?;
        let done = sqlx::query(
            r#"UPDATE identity_verifications SET "fullName" = NULL, nationality = NULL, "residenceCountry" = NULL,
                      "residenceSource" = NULL, evidence = $2::text::jsonb
               WHERE id = $1"#,
        )
        .bind(&check)
        .bind(kept)
        .execute(&mut **tx)
        .await
        .map_err(DbError::from)?;
        must_go(done.rows_affected())?;
    }
    Ok(())
}

/// ⛔ Whatever is named after a nationality goes, also a name that is new. Any other kind of fact about the person needs its name here on the
/// day it is first written.
fn without_person(mut evidence: Map<String, Value>) -> Map<String, Value> {
    evidence.retain(|name, _| {
        !matches!(
            name.as_str(),
            "documentPath" | "selfiePath" | "decisionInput" | "corrections"
        ) && !name.starts_with("nationality")
    });
    evidence
}

/// Who erased it, why, and how many files were queued. No name: this row stays.
async fn record(
    tx: &mut Tx<'_>,
    id: Uuid,
    actor: &EraseActor,
    objects: usize,
) -> Result<(), Error> {
    let own = id.to_string();
    let (actor_type, actor_id, by, reason) = match actor {
        EraseActor::Itself => (ActorType::User, &own, "self", "self_service".to_owned()),
        EraseActor::Admin { email, reason } => {
            let reason = utf16_truncate(reason, REASON_MAX);
            (ActorType::Admin, email, "admin", reason)
        }
    };
    let row = AuditInput {
        actor_type,
        actor_id: Some(actor_id),
        actor_ip: None,
        action: "account.erased",
        subject_type: SubjectType::Profile,
        subject_id: &own,
        detail: &json!({ "by": by, "reason": reason, "objects": objects }),
        legal_basis: None,
    };
    Ok(append_audit(tx, row).await?)
}

/// That a call was made is kept, without this person. A call that runs now ends first.
async fn forget_calls(tx: &mut Tx<'_>, id: Uuid) -> Result<Vec<EndedCallRow>, Error> {
    if !exists(tx, "public.call_session").await? {
        return Ok(Vec::new());
    }
    let ended = end_calls_of_in(tx, id, CallEndReason::Hangup).await?;
    for sql in [
        "UPDATE public.call_session SET caller_id = NULL WHERE caller_id = $1",
        "UPDATE public.call_session SET callee_id = NULL WHERE callee_id = $1",
        "DELETE FROM public.call_lock WHERE profile_id = $1",
        "DELETE FROM public.call_consent WHERE granter_id = $1 OR grantee_id = $1",
        "UPDATE public.call_config SET cohort = array_remove(cohort, $1) WHERE $1 = ANY(cohort)",
    ] {
        run(tx, sql, id).await?;
    }
    Ok(ended)
}

/// The deals go. ⛔ Their events stay without the person: a seller's daily cap counts them.
async fn forget_deals(tx: &mut Tx<'_>, id: Uuid) -> Result<(), Error> {
    if exists(tx, r#"public."DealConfirmation""#).await? {
        run(
            tx,
            r#"DELETE FROM "DealConfirmation" WHERE "buyerProfileId" = $1 OR "sellerProfileId" = $1"#,
            id,
        )
        .await?;
    }
    if exists(tx, r#"public."DealConfirmationEvent""#).await? {
        for sql in [
            r#"UPDATE "DealConfirmationEvent" SET "actorProfileId" = $2 WHERE "actorProfileId" = $1"#,
            r#"UPDATE "DealConfirmationEvent" SET "buyerProfileId" = $2 WHERE "buyerProfileId" = $1"#,
        ] {
            let done = sqlx::query(sql).bind(id).bind(NIL_UUID).execute(&mut **tx);
            done.await.map_err(DbError::from)?;
        }
    }
    Ok(())
}

/// Tables of our own scripts: a database without them erases as before.
async fn exists(tx: &mut Tx<'_>, table: &str) -> Result<bool, DbError> {
    let there = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL").bind(table);
    Ok(there.fetch_one(&mut **tx).await?)
}

/// One statement about this person; how many rows it touched.
async fn run(tx: &mut Tx<'_>, sql: &'static str, id: Uuid) -> Result<u64, DbError> {
    let done = sqlx::query(sql).bind(id).execute(&mut **tx).await?;
    Ok(done.rows_affected())
}

/// Somebody else took the row meanwhile: the whole erasure is taken back, as Prisma's P2025 does.
fn must_go(rows: u64) -> Result<(), DbError> {
    if rows == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

fn file(bucket: &str, path: &str) -> Option<TombstoneRef> {
    (!path.is_empty()).then(|| TombstoneRef {
        bucket: bucket.to_owned(),
        path: path.to_owned(),
    })
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TeacherRow {
    listing_id: Option<String>,
    current_district_key: Option<String>,
    current_district: Option<String>,
}

async fn teacher_row(cx: &Cx, id: Uuid) -> Option<TeacherRow> {
    sqlx::query_as(
        r#"SELECT "listingId", "currentDistrictKey", "currentDistrict" FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .unwrap_or_else(|error| {
        let error = DbError::from(error);
        tracing::error!(op = "account-erasure.teacher-row", %error);
        None
    })
}

async fn purge_pages(outside: &impl Outside, listings: &[String], teacher: Option<TeacherRow>) {
    outside.surfaces(listings.to_vec());
    let Some(teacher) = teacher else { return };
    let listing = teacher.listing_id.filter(|id| !listings.contains(id));
    let districts = district_pages_of(Some((
        teacher.current_district_key.as_deref(),
        teacher.current_district.as_deref(),
    )));
    outside.teacher_pages(listing.as_deref(), &districts).await;
}

/// Every entry of a folder. ⛔ "Could not be listed" is an error, never "nothing there": what is passed over here is a passport scan nobody
/// will look for again.
async fn entries(
    cx: &Cx,
    bucket: &str,
    folder: &str,
    label: &str,
) -> Result<Vec<(String, bool)>, Error> {
    let bucket = admin_storage(cx.storage.as_ref())?.bucket(bucket);
    let mut out = Vec::new();
    for offset in (0..).step_by(LIST_PAGE as usize) {
        let page = bucket.list(folder, LIST_PAGE, offset).await;
        let page = page.map_err(|error| Error::Other(format!("{label}: {error}")))?;
        // Only a short page is the last one.
        let last = page.len() < LIST_PAGE as usize;
        // A folder has no id.
        out.extend(page.into_iter().map(|entry| {
            let is_file = entry.id.is_some_and(|id| !id.is_empty());
            (entry.name, is_file)
        }));
        if last {
            break;
        }
        if out.len() > MOST_LISTED {
            let error = format!("{label}: more than {MOST_LISTED} entries under \"{folder}\"");
            return Err(Error::Other(error));
        }
    }
    Ok(out)
}

/// Queues all files under the person's folder, and one folder further down. How many.
async fn queue_folder(
    cx: &Cx,
    bucket: &str,
    id: Uuid,
    label: &str,
    reason: TombstoneReason,
) -> Result<f64, Error> {
    let mut files = Vec::new();
    for (name, is_file) in entries(cx, bucket, &id.to_string(), label).await? {
        let path = format!("{id}/{name}");
        if is_file {
            files.extend(file(bucket, &path));
            continue;
        }
        for (name, is_file) in entries(cx, bucket, &path, label).await? {
            if is_file {
                files.extend(file(bucket, &format!("{path}/{name}")));
            }
        }
    }
    let own = cx.clone();
    cx.db
        .transaction_with(TxOptions::limit(TOMBSTONES_LIMIT), move |tx| {
            Box::pin(async move {
                write_tombstones(&own, tx, &files, &reason, DbTime::now(), &Value::Null).await
            })
        })
        .await
}

/// Deletes the login, which ends every session. True when it is gone, also if it was gone before.
async fn delete_login(cx: &Cx, id: Uuid) -> bool {
    let settings = ["NEXT_PUBLIC_SUPABASE_URL", "SUPABASE_SECRET_KEY"];
    let [Some(url), Some(key)] = settings.map(|name| cx.config.get(name)) else {
        tracing::error!(
            "[account-delete] SUPABASE_SECRET_KEY missing — auth user not removed {id}"
        );
        return false;
    };
    let call = Call::new(Method::DELETE, format!("{url}/auth/v1/admin/users/{id}"))
        .secret("apikey", key)
        .bearer(key)
        // Nobody else may see the key.
        .redirects(Redirects::HandBack);
    let reply = match cx.fetch.send(call, LOGIN_DELETE).await {
        Ok(reply) => reply,
        Err(error) => {
            tracing::error!(%error, "[account-delete] auth user removal errored {id}");
            return false;
        }
    };
    let status = reply.status();
    if reply.ok() {
        return true;
    }
    tracing::error!(status, "[account-delete] auth user removal failed {id}");
    // ⛔ Not any 404: a gateway without the route left the login where it is.
    let body = reply.text().await.unwrap_or_default();
    is_gotrue_user_not_found(status, &body)
}

/// What the revocation after the commit achieved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AppleSettled {
    revoked: usize,
    dead: usize,
    /// Still queued for the daily retry.
    pending: usize,
    /// Tokens of this account found at all.
    seen: usize,
    /// They could not even be queued: nobody will try again.
    unowned: bool,
}

/// Revokes the tokens the transaction queued, those of one Apple ID together. None is started that `deadline` leaves no time for.
async fn settle_apple_tokens(
    cx: &Cx,
    outside: &impl Outside,
    user: Uuid,
    queue: ErasureQueue,
    deadline: Instant,
) -> AppleSettled {
    let mut done = AppleSettled::default();
    if queue.missing_table {
        return done;
    }
    let keys = if queue.failed {
        match queue_unsettled_tokens(&cx.db, user).await {
            Ok(keys) => keys,
            Err(error) => {
                tracing::error!(op = "account-erasure.apple-handover", %error);
                done.unowned = true;
                return done;
            }
        }
    } else {
        queue.keys
    };
    done.seen = keys.len();
    let mut by_sub: IndexMap<String, Vec<String>> = IndexMap::new();
    for key in keys {
        by_sub.entry(key.apple_sub).or_default().push(key.client_id);
    }
    for (apple_sub, client_ids) in by_sub {
        let clients = client_ids.len();
        if deadline.saturating_duration_since(Instant::now()) < APPLE_MIN_CALL {
            done.pending += clients;
            continue;
        }
        let target = SettleTarget {
            user_id: user,
            apple_sub,
            client_ids,
        };
        let opts = SettleOpts {
            live_check: false,
            deadline: Some(deadline),
            ..SettleOpts::default()
        };
        match outside.settle(target, opts).await {
            Ok(outcomes) => {
                for outcome in outcomes {
                    match outcome.outcome {
                        Settled::Revoked => done.revoked += 1,
                        Settled::Manual => done.dead += 1,
                        Settled::Retried { .. } | Settled::Deferred => done.pending += 1,
                        // Settled elsewhere, or a sign-in made it active again and the sweep finds it.
                        Settled::Skipped | Settled::Dropped | Settled::GaveUp { .. } => {}
                    }
                }
            }
            Err(error) => {
                tracing::error!(op = "account-erasure.apple-settle", %error);
                done.pending += clients;
            }
        }
    }
    done
}

/// The first that fits. A dead token beside a revoked one is an older sign-in with the same Apple ID: the revocation removed eno.
fn apple_erase_status(
    done: &AppleSettled,
    swept: usize,
    signs: &AppleSigns<'_>,
) -> AppleEraseStatus {
    if done.pending > 0 || swept > 0 {
        return AppleEraseStatus::Queued;
    }
    if done.unowned {
        return AppleEraseStatus::Manual;
    }
    if done.revoked > 0 {
        return AppleEraseStatus::Revoked;
    }
    // Where nobody can have used Apple, a GoTrue that does not answer says nothing about Apple.
    let identity = match signs.identity {
        IdentityState::Apple => true,
        IdentityState::Unknown => signs.on_offer,
        IdentityState::None => false,
    };
    if done.dead > 0
        || done.seen > 0
        || identity
        || signs.linked
        || is_apple_relay_email(signs.email)
    {
        AppleEraseStatus::Manual
    } else {
        AppleEraseStatus::None
    }
}

/// The answer of [`purge_storage_objects`].
#[derive(Default, Deserialize)]
#[serde(default)]
struct Purged {
    #[serde(flatten)]
    counts: PurgeCounts,
    residue: Value,
    settled: Vec<TombstoneRef>,
}

/// The fast way for the public files; the sweep of the tombstones does what is left.
async fn purge_files(cx: &Cx, outside: &impl Outside, id: Uuid, urls: &[String]) -> PurgeCounts {
    let answer = outside.purge(urls).await;
    let answer = answer.and_then(|answer| Ok(serde_json::from_value::<Purged>(answer)?));
    let Purged {
        counts,
        residue,
        settled,
    } = match answer {
        Ok(purged) => purged,
        Err(error) => {
            tracing::error!(%error, "[account-delete] storage purge failed (sweep will) {id}");
            Purged {
                counts: PurgeCounts {
                    failed: urls.len() as u64,
                    ..PurgeCounts::default()
                },
                ..Purged::default()
            }
        }
    };
    if let Err(error) = clear_tombstones(cx, &settled).await {
        tracing::error!(%error, "[account-delete] tombstones not cleared (sweep will) {id}");
    }
    if counts.failed > 0 {
        tracing::error!(?counts, %residue, "[account-delete] storage purge INCOMPLETE {id}");
    } else {
        tracing::info!(?counts, "[account-delete] storage purged {id}");
    }
    counts
}

/// For a deletion asked for once more after it succeeded: what to say about Apple. The caller has seen that the profile is gone. `None`
/// unless GoTrue itself says that the login is gone too: a session that merely failed to load is no finished deletion.
pub async fn apple_status_after_erasure(
    cx: &Cx,
    user: Uuid,
    apple_linked: bool,
    email: Option<&str>,
) -> Option<AppleEraseStatus> {
    status_after(cx, &Live::new(cx), user, apple_linked, email).await
}

async fn status_after(
    cx: &Cx,
    outside: &impl Outside,
    user: Uuid,
    apple_linked: bool,
    email: Option<&str>,
) -> Option<AppleEraseStatus> {
    if outside.user_state(user).await != UserState::Gone {
        return None;
    }
    let queued = has_queued_tokens(&cx.db, user).await;
    Some(if queued == Some(true) {
        AppleEraseStatus::Queued
    } else if (queued.is_none() && outside.on_offer())
        || apple_linked
        || is_apple_relay_email(email)
    {
        AppleEraseStatus::Manual
    } else {
        AppleEraseStatus::None
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "account_erasure_tests.rs"]
mod tests;

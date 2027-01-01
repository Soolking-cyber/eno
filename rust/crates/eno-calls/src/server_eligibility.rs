//! `src/lib/calls/server/eligibility.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! Who may call whom, and in which thread. Each refusal is a code that the button can explain.
//!
//! - Threads: of a listing between two people, and the chats with the rental and the jobs desk, where somebody answers. ⛔ Never one about a
//!   visa or a trip: eno.vn's licence does not let it show those, and the line of a call shows the title of the listing.
//! - The caller has a verified identity. For video, and in the thread of a teacher, the other person too. The team is exempt from this only.
//! - Nobody known to be under 18, of those who need a verified identity: for sound alone the other person's year is not looked at.
//! - The other person allowed calls from this one in this thread. It is asked separately ([`has_call_consent`]), and so are the limits.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::http::StatusCode;
use eno_base::calls_types::{CallEndReason, CallMedia};
use eno_base::edition::EditionConfig;
use eno_base::rental_check_desk_ids::RENTAL_DESK_SELLER_IDS;
use eno_base::support_thread::SUPPORT_SELLER_ID;
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_base::teachers_job_dms_constants::JOBS_DESK_SELLER_ID;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_core::ios_hide_visa_server::is_evisa_thread;
use eno_core::review_seat_listings::{SeatOpts, review_seat_meets_teacher};
use eno_core::thread_kind::{ThreadKind, thread_kind};
use eno_db::{Db, DbError, DbTime, Window, sqlx};
use eno_trust::enforcement::messaging_gate;
use eno_trust::kyc_identity::verified_profile_ids;
use eno_trust::user_blocks::{blocking_on, is_blocked_between, is_staff_profile};
use serde::{Deserialize, Serialize};
use time::Duration;
use uuid::Uuid;

use crate::server_config::{CallsConfig, CallsMode, read_calls_config, reset_calls_config_cache};
use crate::server_session::pair_call_counts;

/// As the routes answer it: `{"error": error}` with this status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub error: CallRefusalCode,
    pub status: StatusCode,
}

impl Refusal {
    const fn forbidden(error: CallRefusalCode) -> Self {
        Self {
            error,
            status: StatusCode::FORBIDDEN,
        }
    }

    const fn too_many(error: CallRefusalCode) -> Self {
        Self {
            error,
            status: StatusCode::TOO_MANY_REQUESTS,
        }
    }
}

/// Every code is one of `src/lib/api/errors.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallRefusalCode {
    NotParticipant,
    Blocked,
    RateLimited,
    CallsUnavailable,
    CallsNotVerified,
    CallsPeerNotVerified,
    CallsConsentRequired,
    CallsThreadUnavailable,
    CallsCooldown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct ConversationForCall {
    pub id: String,
    pub buyer_profile_id: Uuid,
    /// `None`: a shop that nobody runs yet.
    pub seller_profile_id: Option<Uuid>,
    pub seller_id: String,
    pub listing_id: Option<String>,
    /// Whether there is one is all that counts here, and all that is read: then it is the thread's own id.
    pub visa_application_id: Option<String>,
    pub listing_type: Option<String>,
}

pub async fn load_conversation_for_call(
    db: &Db,
    id: &str,
) -> Result<Option<ConversationForCall>, DbError> {
    let convo = sqlx::query_as(
        r#"SELECT c.id, c."buyerProfileId", c."sellerProfileId", c."sellerId", c."listingId",
                  CASE WHEN public.has_visa_case(c.id) THEN c.id END AS "visaApplicationId", l."listingType"
             FROM "Conversation" c
             LEFT JOIN "Listing" l ON l.id = c."listingId"
            WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(convo)
}

/// The other person of the thread. `None` for somebody who is not in it, and for a shop that nobody runs.
#[must_use]
pub fn counterpart_of(c: &ConversationForCall, p: Uuid) -> Option<Uuid> {
    if c.buyer_profile_id == p {
        c.seller_profile_id
    } else if c.seller_profile_id == Some(p) {
        Some(c.buyer_profile_id)
    } else {
        None
    }
}

/// The desks where somebody answers. Both sites' rental desks: they share one database. Not the support desk, whose answers only go one way.
fn is_callable_desk(seller: &str) -> bool {
    seller == JOBS_DESK_SELLER_ID || RENTAL_DESK_SELLER_IDS.contains(&seller)
}

/// What the row alone says. `desks`: the shops of our own visas and trips.
fn thread_refusal(c: &ConversationForCall, person: Uuid, desks: &[String]) -> Option<Refusal> {
    if c.buyer_profile_id != person && c.seller_profile_id != Some(person) {
        return Some(Refusal::forbidden(CallRefusalCode::NotParticipant));
    }
    let present = |id: &Option<String>| id.as_deref().is_some_and(|id| !id.is_empty());
    let someone = counterpart_of(c, person).is_some_and(|other| other != person);
    let desk = is_callable_desk(&c.seller_id);
    let allowed = someone
        && !present(&c.visa_application_id)
        && c.seller_id != SUPPORT_SELLER_ID
        && !desks.contains(&c.seller_id)
        // ⛔ Without a listing only with those desks: any other such chat lost its listing, and nobody can say what it was about. And a desk's
        // chat with a listing is about something it handles, not about somebody's thing.
        && desk != present(&c.listing_id);
    (!allowed).then_some(Refusal::forbidden(CallRefusalCode::CallsThreadUnavailable))
}

/// Whether calls and the consent to them are possible in this thread at all. ⛔ The one place for it: a consent on a thread about a visa
/// must not exist either.
///
/// # Errors
/// The database's, and settings without an edition.
pub async fn thread_permit_refusal(
    cx: &Cx,
    convo: &ConversationForCall,
    profile_id: Uuid,
) -> Result<Option<Refusal>, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let desks = scope.desk_seller_ids().await;
    let desks = desks.map_err(|error| Error::Other(error.to_string()))?;
    if let Some(refusal) = thread_refusal(convo, profile_id, &desks) {
        return Ok(Some(refusal));
    }
    let kind = thread_kind(&cx.db, &cx.config, convo.listing_id.as_deref()).await;
    let ours =
        kind != ThreadKind::Listing || is_evisa_thread(&cx.db, &cx.config, &convo.id).await?;
    Ok(ours.then_some(Refusal::forbidden(CallRefusalCode::CallsThreadUnavailable)))
}

/// A verified identity whose document does not say "under 18".
async fn verified_adult(cx: &Cx, person: Uuid, now: DbTime) -> Result<bool, DbError> {
    // By the decisions alone: the login of this service may not read the papers. ⛔ All of them, a revoked one too.
    let verified = verified_profile_ids(&cx.db, &[person], DbTime::now(), None).await?;
    if !verified.contains(&person) {
        return Ok(false);
    }
    // The year in Vietnam. A year does not say whether the birthday was already, so the year of the 18th birthday counts as under 18.
    let year = (now.as_utc() + Duration::hours(7)).year();
    let minor: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM "identity_verifications" WHERE "profileId" = $1 AND status = 'verified' AND "birthYear" >= $2 LIMIT 1"#,
    )
    .bind(person)
    .bind(year - 18)
    .fetch_optional(&cx.db)
    .await?;
    Ok(minor.is_none())
}

/// Which of the two is of the team.
struct Staff {
    caller: bool,
    callee: bool,
}

/// What must hold for as long as a call lasts: the switch, no suspension, no block. The rules of thread and identity are about its start: a
/// listing sold meanwhile hangs nobody up.
async fn standing(
    cx: &Cx,
    config: &CallsConfig,
    caller: Uuid,
    callee: Uuid,
    media: CallMedia,
) -> Result<Result<Staff, CallRefusalCode>, DbError> {
    const OFF: Result<Staff, CallRefusalCode> = Err(CallRefusalCode::CallsUnavailable);
    if config.mode == CallsMode::Off || !blocking_on(&cx.config) {
        return Ok(OFF);
    }
    let staff = tokio::try_join!(is_staff_profile(cx, caller), is_staff_profile(cx, callee))?;
    let staff = Staff {
        caller: staff.0,
        callee: staff.1,
    };
    if !config.admits(caller, staff.caller)
        || !config.admits(callee, staff.callee)
        || (media == CallMedia::Video && !config.video)
        || messaging_gate(&cx.db, caller).await?.is_some()
        || messaging_gate(&cx.db, callee).await?.is_some()
    {
        return Ok(OFF);
    }
    if is_blocked_between(cx, Some(caller), Some(callee)).await? {
        return Ok(Err(CallRefusalCode::Blocked));
    }
    Ok(Ok(staff))
}

#[derive(Clone, Debug)]
pub struct Permit {
    pub callee_id: Uuid,
    pub teacher_thread: bool,
    /// The switch as it was read for this answer.
    pub config: Arc<CallsConfig>,
}

/// Whether these two may call each other here. Without the consent and the limits. For the button, the request and the start, and again
/// when the other person answers.
///
/// # Errors
/// The database's: no call then.
pub async fn call_permit(
    cx: &Cx,
    convo: &ConversationForCall,
    caller_id: Uuid,
    media: CallMedia,
    now: DbTime,
) -> Result<Result<Permit, Refusal>, Error> {
    let no = |error| Ok(Err(Refusal::forbidden(error)));
    let config = read_calls_config(&cx.db).await;
    if config.mode == CallsMode::Off || !blocking_on(&cx.config) {
        return no(CallRefusalCode::CallsUnavailable);
    }
    if let Some(refusal) = thread_permit_refusal(cx, convo, caller_id).await? {
        return Ok(Err(refusal));
    }
    let Some(callee_id) = counterpart_of(convo, caller_id) else {
        return no(CallRefusalCode::CallsThreadUnavailable);
    };
    let staff = match standing(cx, &config, caller_id, callee_id, media).await? {
        Ok(staff) => staff,
        Err(error) => return no(error),
    };
    let teacher_thread = convo.listing_type.as_deref() == Some(TEACHER_LISTING_TYPE);
    // ⛔ Whoever tests this site for an app shop never rings a teacher, nor a teacher them, in any thread.
    let seat = SeatOpts {
        teacher_seller: convo.seller_profile_id.filter(|_| teacher_thread),
        either_way: true,
        ..SeatOpts::default()
    };
    if review_seat_meets_teacher(&cx.db, caller_id, Some(callee_id), seat).await? {
        return no(CallRefusalCode::CallsThreadUnavailable);
    }
    if !staff.caller && !verified_adult(cx, caller_id, now).await? {
        return no(CallRefusalCode::CallsNotVerified);
    }
    let both = media == CallMedia::Video || teacher_thread;
    if both && !staff.callee && !verified_adult(cx, callee_id, now).await? {
        return no(CallRefusalCode::CallsPeerNotVerified);
    }
    Ok(Ok(Permit {
        callee_id,
        teacher_thread,
        config,
    }))
}

/// Whether a call that goes on must end now, asked at every heartbeat: `Blocked` after a block, `KillSwitch` for any other reason.
///
/// Before it ends anything it looks at the switch again without the cache: "off" may be half a minute old, and the owner may have switched
/// calls on since. While the switch cannot be read, nobody is hung up.
///
/// # Errors
/// The database's.
pub async fn live_call_refusal(
    cx: &Cx,
    caller: Option<Uuid>,
    callee: Option<Uuid>,
    media: CallMedia,
) -> Result<Option<CallEndReason>, Error> {
    // The erasure of an account ended the call itself.
    let (Some(caller), Some(callee)) = (caller, callee) else {
        return Ok(None);
    };
    let judge = async || {
        let config = read_calls_config(&cx.db).await;
        let judged = standing(cx, &config, caller, callee, media).await?;
        Ok::<_, DbError>(judged.err())
    };
    if judge().await?.is_none() {
        return Ok(None);
    }
    reset_calls_config_cache();
    let Some(refusal) = judge().await? else {
        return Ok(None);
    };
    if !read_calls_config(&cx.db).await.read_ok {
        return Ok(None);
    }
    Ok(Some(if refusal == CallRefusalCode::Blocked {
        CallEndReason::Blocked
    } else {
        CallEndReason::KillSwitch
    }))
}

/// Whether `granter_id` allows calls from `grantee_id` in this thread.
pub async fn has_call_consent(
    cx: &Cx,
    conversation_id: &str,
    granter_id: Uuid,
    grantee_id: Uuid,
) -> Result<bool, DbError> {
    let consent: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM public.call_consent
          WHERE conversation_id = $1 AND granter_id = $2 AND grantee_id = $3 AND revoked_at IS NULL",
    )
    .bind(conversation_id)
    .bind(granter_id)
    .bind(grantee_id)
    .fetch_optional(&cx.db)
    .await?;
    Ok(consent.is_some())
}

/// Of the words on the card that asks for the consent. A new one whenever they change.
pub const CALL_CONSENT_COPY_VERSION: &str = "allow-calls-v1";
/// Of the consent of somebody who asked to call: they never saw the card, and it must not look as if they had.
pub const CALL_CONSENT_IMPLIED_VERSION: &str = "implied-by-request-v1";

/// ⛔ The table is the proof of a consent. An implied one never overwrites a row, be it a yes or a withdrawal: the person's own word counts
/// for more. Goes on to its end when the visitor leaves.
pub async fn set_call_consent(
    cx: &Cx,
    conversation_id: &str,
    granter_id: Uuid,
    grantee_id: Uuid,
    allow: bool,
    copy_version: &str,
) -> Result<(), DbError> {
    const IMPLIED: &str = "INSERT INTO public.call_consent (conversation_id, granter_id, grantee_id, copy_version, granted_at, revoked_at)
        VALUES ($1, $2, $3, $4, now(), NULL)
        ON CONFLICT (conversation_id, granter_id, grantee_id) DO NOTHING";
    const GIVEN: &str = "INSERT INTO public.call_consent (conversation_id, granter_id, grantee_id, copy_version, granted_at, revoked_at)
        VALUES ($1, $2, $3, $4, now(), NULL)
        ON CONFLICT (conversation_id, granter_id, grantee_id)
        DO UPDATE SET copy_version = EXCLUDED.copy_version, granted_at = now(), revoked_at = NULL";
    const WITHDRAWN: &str = "UPDATE public.call_consent SET revoked_at = now()
        WHERE conversation_id = $1 AND granter_id = $2 AND grantee_id = $3 AND revoked_at IS NULL";
    let sql = match (allow, copy_version) {
        (true, CALL_CONSENT_IMPLIED_VERSION) => IMPLIED,
        (true, _) => GIVEN,
        (false, _) => WITHDRAWN,
    };
    let write = sqlx::query(sql)
        .bind(conversation_id.to_owned())
        .bind(granter_id)
        .bind(grantee_id);
    let write = if allow {
        write.bind(copy_version.to_owned())
    } else {
        write
    };
    let db = cx.db.clone();
    let work = async move { Ok(write.execute(db.one_write()).await.map(|_| ())?) };
    cx.db.run_to_end(work).await
}

/// After so many calls to one person without an answer in a day, a pause.
const PAIR_UNANSWERED: i32 = 3;
/// Whom so many different people called within an hour, nobody new can call.
const INBOUND_PEOPLE: i32 = 5;
/// Younger accounts may call less.
const NEW_ACCOUNT: Duration = Duration::days(7);

/// The limits, hour and day first. ⚠️ The attempt counts for them even if a later one refuses.
pub async fn call_limit_refusal(
    cx: &Cx,
    caller_id: Uuid,
    callee_id: Uuid,
    now: DbTime,
) -> Result<Option<Refusal>, DbError> {
    const LIMITED: Refusal = Refusal::too_many(CallRefusalCode::RateLimited);
    let caller = caller_id.to_string();
    let count = async |name, most, window| {
        cx.db
            .rate_limit_strict(name, &caller, most, window)
            .await
            .success
    };
    if !count("calls:start:h", 10, Window::hours(1)).await {
        return Ok(Some(LIMITED));
    }
    let since: Option<DbTime> =
        sqlx::query_scalar(r#"SELECT "createdAt" FROM "Profile" WHERE id = $1"#)
            .bind(caller_id)
            .fetch_optional(&cx.db)
            .await?;
    let young = since.is_none_or(|since| now.as_utc() - since.as_utc() < NEW_ACCOUNT);
    let (name, most) = if young {
        ("calls:start:d:new", 5)
    } else {
        ("calls:start:d", 30)
    };
    if !count(name, most, Window::days(1)).await {
        return Ok(Some(LIMITED));
    }
    let calls = pair_call_counts(cx, caller_id, callee_id).await?;
    let crowd = calls.inbound >= INBOUND_PEOPLE && calls.known == 0;
    Ok((calls.unanswered >= PAIR_UNANSWERED || crowd)
        .then_some(Refusal::too_many(CallRefusalCode::CallsCooldown)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "server_eligibility_tests.rs"]
mod tests;

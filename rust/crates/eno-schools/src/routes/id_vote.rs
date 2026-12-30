//! `src/app/api/schools/[id]/vote/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! ▲, ▼ or clear on a school. The vote is stored at once and counted when it is read, so the answer says whether it counts yet.
//!
//! Also here, for the other public routes of `/api/schools`: who asks, how a request ends, the fields of a body, and who may write.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    convert::Infallible,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{FromRequestParts, Path, Request, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use eno_base::edition::{Edition, EditionConfig};
use eno_bridge::Purge;
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use eno_guard::{
    ApiError, ClientIp, ErrorCode, JSON_BODY_CAP, Json, Limit, code, enforce, exports,
    read_json_within,
};
use eno_session::admin::{Caller, Own, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::text::trim;
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::queries::{CountsFrom, SchoolReads, WriteRefusal, WriterFacts, write_eligibility};

/// Going through a whole list is fine; a script is not.
const LIMIT: Limit = Limit {
    bucket: "school-vote",
    max: 120,
    window_sec: 3600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = post(&cx, &door, id, request).await;
        door.answer(answer)
    };
    Router::new().route("/api/schools/{id}/vote", exports().post(post).done())
}

// ── Who asks and how a request ends ──

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// `[id]` of the address. One that no row can have, because it is no text or holds a NUL, is empty: not found.
pub(super) struct RowId(pub String);

impl<S: Send + Sync> FromRequestParts<S> for RowId {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Infallible> {
        let id = Path::<String>::from_request_parts(parts, state).await;
        let id = id.map(|Path(id)| id).unwrap_or_default();
        Ok(Self(if id.contains('\0') { String::new() } else { id }))
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

#[derive(Debug)]
pub(super) enum Failure {
    Refused(ApiError),
    /// What TypeScript throws: `route()` logs it and says `internal_error`.
    Broke(Error),
}

impl From<ApiError> for Failure {
    fn from(refusal: ApiError) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Broke(error)
    }
}

impl From<DbError> for Failure {
    fn from(error: DbError) -> Self {
        Self::Broke(error.into())
    }
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

pub(super) const fn refused(code: ErrorCode, status: StatusCode) -> Failure {
    Failure::Refused(ApiError::new(code, status))
}

pub(super) const fn not_found() -> Failure {
    refused(code!("not_found"), StatusCode::NOT_FOUND)
}

pub(super) const fn forbidden(code: ErrorCode) -> Failure {
    refused(code, StatusCode::FORBIDDEN)
}

/// `route()` around one request.
pub(super) struct Door {
    db: Db,
    /// None without a sign-in service, where TypeScript throws.
    pub caller: Option<Caller>,
    path: String,
    method: String,
}

impl Door {
    pub fn new(cx: &Cx, auth: &Auth, request: &Request) -> Self {
        let http = auth.get_or_init(|| SupabaseHttp::new(&cx.config));
        let caller = http.as_ref().ok().and_then(Option::as_ref).map(|http| {
            let visitor = request.extensions().get::<ClientIp>();
            let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
            // No sign-in record here: until sign-in moves, only Next writes it.
            Caller::new(cx, http, request.headers(), visitor)
                .with_credit(Arc::new(Credit(cx.db.clone())))
        });
        Self {
            db: cx.db.clone(),
            caller,
            path: request.uri().path().to_owned(),
            method: request.method().as_str().to_owned(),
        }
    }

    pub fn caller(&self) -> Result<&Caller, Failure> {
        let caller = self.caller.as_ref();
        caller.ok_or_else(|| Error::Other("no sign-in with these settings".to_owned()).into())
    }

    /// ⛔ Asked before anything else by a route that can hand on: Next refreshes such a session, and with it does the whole request.
    pub fn ends_soon(&self) -> bool {
        self.caller.as_ref().is_some_and(Caller::needs_a_refresh)
    }

    /// `auth: 'profile'` and then the limit, both before the body is read.
    pub async fn member(&self, limit: Option<&Limit>) -> Result<Own, Failure> {
        let caller = self.caller()?;
        let account = caller.account().await?;
        let id = account.ok_or(ApiError::auth_required())?.id;
        if let Some(limit) = limit {
            enforce(&self.db, limit, &id.to_string()).await?;
        }
        Ok(Own {
            id,
            session: caller.session_id().await,
        })
    }

    /// The answer with the caller's cookies, on a refusal too.
    pub fn answer(self, answer: Result<Response, Failure>) -> Response {
        let mut answer = answer.unwrap_or_else(|failure| match failure {
            Failure::Refused(refusal) => refusal.into_response(),
            Failure::Broke(error) => {
                let (path, method) = (&self.path, &self.method);
                tracing::error!(%error, op = "route.unhandled", path, method, "a request failed");
                ApiError::internal().into_response()
            }
        });
        if let Some(caller) = &self.caller {
            put_set_cookies(caller, answer.headers_mut());
        }
        answer
    }
}

/// Runs the work of a request to its end, also when the visitor leaves: a write and the refresh of its pages belong together.
pub(super) async fn finish<T: Serialize + Send + 'static>(
    db: &Db,
    work: impl Future<Output = Result<T, Failure>> + Send + 'static,
) -> Result<Response, Failure> {
    Ok(Json(db.run_to_end(work).await?).into_response())
}

/// `/schools` and the school's own page.
pub(super) async fn refresh(cx: &Cx, slug: &str) {
    let mut pages = Purge::default();
    pages.path("/schools");
    pages.path(&format!("/schools/{slug}"));
    cx.bridge.refresh(&cx.db, pages).await;
}

// ── The body ──

/// The body as `parse` reads it. Whatever is wrong with it, `route()` says `bad_request`, or `payload_too_large`.
pub(super) async fn body_of<T>(
    request: Request,
    parse: impl FnOnce(&Fields<'_>) -> Option<T>,
) -> Result<T, Failure> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let parsed = body.as_object().and_then(|body| parse(&Fields(body)));
    parsed.ok_or_else(|| ApiError::bad_request().into())
}

/// The fields of an object as zod reads them. None everywhere: refused.
pub(super) struct Fields<'a>(pub &'a Map<String, Value>);

impl<'a> Fields<'a> {
    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key)
    }

    /// `.optional()`: absent is fine, null is not.
    pub fn optional<T>(
        &self,
        key: &str,
        read: impl FnOnce(&Self) -> Option<T>,
    ) -> Option<Option<T>> {
        match self.get(key) {
            None => Some(None),
            Some(_) => read(self).map(Some),
        }
    }

    /// `.nullable().optional()`: absent and null are the same.
    pub fn nullish<T>(
        &self,
        key: &str,
        read: impl FnOnce(&Self) -> Option<T>,
    ) -> Option<Option<T>> {
        match self.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(_) => read(self).map(Some),
        }
    }

    pub fn string(&self, key: &str) -> Option<&'a str> {
        self.get(key)?.as_str()
    }

    pub fn boolean(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    /// `z.literal(true)`.
    pub fn yes(&self, key: &str) -> Option<bool> {
        self.boolean(key).filter(|yes| *yes)
    }

    /// `z.enum(values)`.
    pub fn one_of(&self, key: &str, values: &[&'static str]) -> Option<&'static str> {
        let given = self.string(key)?;
        values.iter().copied().find(|value| *value == given)
    }

    /// `z.string().trim().min(min).max(max)`. zod 4 counts code points, not the UTF-16 units of `length`.
    pub fn trimmed(&self, key: &str, min: i64, max: i64) -> Option<String> {
        let text = trim(self.string(key)?);
        let length = i64::try_from(text.chars().count()).ok()?;
        (min..=max).contains(&length).then(|| text.to_owned())
    }

    /// [`Fields::trimmed`] for a text that is stored. A NUL cannot be, so it is a bad body.
    pub fn text(&self, key: &str, min: i64, max: i64) -> Option<String> {
        self.trimmed(key, min, max)
            .filter(|text| !text.contains('\0'))
    }

    /// `z.union([z.literal(1), z.literal(-1), z.literal(0)])`.
    pub fn vote(&self) -> Option<i32> {
        let value = self.get("value")?.as_f64()?;
        [1, -1, 0].into_iter().find(|v| f64::from(*v) == value)
    }
}

// ── Who may write ──

/// What an account may, by the rules of this site.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub(super) struct Standing {
    account_type: Option<String>,
    enforcement_state: String,
    trust_tier: String,
    created_at: DbTime,
    has_phone: bool,
    /// Has a teacher profile, of any status.
    teacher: bool,
}

impl Standing {
    /// Of a session that ended meanwhile: a guest.
    pub async fn of(db: &Db, me: Own) -> Result<Self, Failure> {
        let standing: Option<Self> = sqlx::query_as(
            r#"SELECT "accountType", "enforcementState", "trustTier", "createdAt", "hasPhone", teacher FROM public.own_school_standing($1, $2)"#,
        )
        .bind(me.id)
        .bind(me.session)
        .fetch_optional(db)
        .await?;
        standing.ok_or_else(|| ApiError::auth_required().into())
    }

    /// Anyone in good standing, a school's own account too.
    pub fn is_good(&self) -> bool {
        self.enforcement_state == "good_standing" && self.trust_tier != "restricted"
    }
}

/// Votes, reviews and helpful votes share one rule; the first that fails answers.
pub(super) async fn gate(db: &Db, me: Own) -> Result<CountsFrom, Failure> {
    let standing = Standing::of(db, me).await?;
    let facts = WriterFacts {
        account_type: standing.account_type.as_deref(),
        enforcement_state: &standing.enforcement_state,
        trust_tier: &standing.trust_tier,
        created_at: standing.created_at,
        has_phone: standing.has_phone,
    };
    write_eligibility(&facts, standing.teacher, DbTime::now()).map_err(|refusal| {
        forbidden(match refusal {
            WriteRefusal::BusinessAccount => code!("business_account"),
            WriteRefusal::AccountRestricted => code!("account_restricted"),
            WriteRefusal::PhoneRequired => code!("phone_required"),
            WriteRefusal::TeacherProfileRequired => code!("teacher_profile_required"),
        })
    })
}

/// The reads of these routes use no listing, so the scope they are built with hides and allows nothing.
pub(super) fn no_scope(db: &Db) -> EditionScope {
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: Vec::new(),
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    EditionScope::new(db.clone(), &edition)
}

/// The answer to a vote that was stored.
pub(super) async fn counted(
    db: &Db,
    me: Own,
    value: i32,
    counts: CountsFrom,
) -> Result<Value, Failure> {
    let scope = no_scope(db);
    // Only a verified person's vote may count: said here, so that the number does not silently stay.
    let person = SchoolReads::new(db, &scope).is_counted_voter(me.id).await?;
    Ok(json!({
        "ok": true,
        "value": value,
        "countsNow": counts.counts_now && person,
        "countsFrom": counts.counts_from,
        "needsIdentity": !person,
    }))
}

/// The answer to a vote taken back.
pub(super) fn cleared() -> Value {
    json!({ "ok": true, "value": 0 })
}

// ── The vote ──

const SCHOOL_VOTE: &str = "SELECT public.own_school_vote_set($1, $2, $3, $4)";

/// 1, -1, or 0 to take it back. False: the database refused it by the same rules as [`gate`].
pub(super) async fn set_vote(
    db: &Db,
    set: &'static str,
    me: Own,
    on: &str,
    value: i32,
) -> Result<bool, Failure> {
    let set = sqlx::query_scalar(set)
        .bind(me.id)
        .bind(me.session)
        .bind(on)
        .bind(value)
        .fetch_one(db.one_write())
        .await?;
    Ok(set)
}

struct Ballot {
    value: i32,
    /// "I've worked or interviewed here as a teacher".
    confirm: bool,
}

impl Ballot {
    fn parse(f: &Fields<'_>) -> Option<Self> {
        Some(Self {
            value: f.vote()?,
            confirm: f.optional("confirm", |f| f.yes("confirm"))?.is_some(),
        })
    }
}

async fn post(cx: &Cx, door: &Door, id: String, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?;
    let ballot = body_of(request, Ballot::parse).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { cast(&db, me, &id, &ballot).await }).await
}

async fn cast(db: &Db, me: Own, school: &str, ballot: &Ballot) -> Result<Value, Failure> {
    let found: Option<(String, Option<Uuid>)> = sqlx::query_as(
        r#"select s.status, o."ownerId" from "School" s left join "Seller" o on o.id = s."sellerId" where s.id = $1"#,
    )
    .bind(school)
    .fetch_optional(db)
    .await?;
    let (status, owner) = found.ok_or_else(not_found)?;
    // Taking a vote back works for a hidden school, an account that may no longer vote and the school's own shop: a vote left against
    // its owner's wish could start to count again.
    if ballot.value == 0 {
        set_vote(db, SCHOOL_VOTE, me, school, 0).await?;
        return Ok(cleared());
    }
    if status != "active" {
        return Err(not_found());
    }
    // Refused here, not only left out when counting: a stored vote would count on the day the shop is unlinked.
    if owner == Some(me.id) {
        return Err(forbidden(code!("forbidden")));
    }
    let counts = gate(db, me).await?;
    if !ballot.confirm {
        return Err(refused(code!("stint_required"), StatusCode::BAD_REQUEST));
    }
    // The table's trigger writes the change to `SchoolVoteEvent`. Not set: the school or the account changed in this moment.
    if !set_vote(db, SCHOOL_VOTE, me, school, ballot.value).await? {
        return Err(not_found());
    }
    counted(db, me, ballot.value, counts).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "schools_tests.rs"]
mod tests;

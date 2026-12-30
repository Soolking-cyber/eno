//! `src/app/api/profile/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The person changes their own name or photo. Another phone number is Next's to take, with the whole request; a form that sends the number the
//! account has already changes nothing about it. What the routes under `/api/profile/` share stands here too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    errors::unlisted_error,
    feed_text::cut_text,
    listing_image::is_listing_image_url,
    phone::{contains_phone_number, normalize_phone},
    publish_guard::contains_contact_info,
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, Window};
use eno_guard::{ApiError, ClientIp, ErrorCode, Json, code, exports, read_json_within};
use eno_listings::seller_pdp_refresh::{ProfilePicture, purge_seller_pdps};
use eno_session::admin::{Caller, Own, PhoneCredit, Profile, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::{
    text::{trim, utf16_len},
    value::{to_text, truthy},
};
use serde_json::{Value, json};
use uuid::Uuid;

/// The largest body that is read.
pub(super) const MAX_BODY: usize = 10 * 1024 * 1024;
const MAX_NAME: f64 = 80.0;
const MIN_NAME: usize = 2;
const MIN_PHONE_DIGITS: usize = 9;

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let auth = Auth::default();
    let patch = move |State(cx): State<Cx>, request: Request| {
        let auth = auth.clone();
        async move {
            let own = cx.clone();
            let work = async move |_, me, request| patch_profile(own, me, request).await;
            for_own(cx, &auth, "/api/profile", to_next, request, work).await
        }
    };
    Router::new().route("/api/profile", exports().patch(patch).done())
}

async fn patch_profile(cx: Cx, me: Own, request: Request) -> Result<Value, Refusal> {
    let body = read_body(request).await?;
    let phone = body.get("phone");
    // ⛔ Before the limiter, which Next asks again.
    if let Some(phone) = phone
        && !stands(&cx.db, me, phone).await?
    {
        return Err(Refusal::ToNext);
    }
    // ⛔ With a number a limiter that is down refuses, as in Next. Without one it lets a new name pass.
    let (name, key) = ("profile-update", me.id.to_string());
    let limit = if phone.is_some() {
        let strict = cx.db.rate_limit_strict(name, &key, 20, Window::hours(1));
        strict.await
    } else {
        cx.db.rate_limit(name, &key, 20, Window::hours(1)).await
    };
    if !limit.success {
        // Without the time to wait, unlike the limit of `route()`.
        let refused = ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
        return Err(refused.into());
    }
    let change = Change::read(&cx, &body)?;
    // The number alone changes nothing but when the profile was saved last, as in Next.
    if phone.is_some() || change.display_name.is_some() || change.avatar_url.is_some() {
        let db = cx.db.clone();
        db.run_to_end(async move { change.save(&cx, me).await })
            .await?;
    }
    Ok(json!({ "ok": true }))
}

/// Whether the number is the one the account has, so that Next would neither refuse nor change it.
async fn stands(db: &Db, me: Own, phone: &Value) -> Result<bool, DbError> {
    let Some(sent) = text(Some(phone)) else {
        return Ok(false);
    };
    let sent = normalize_phone(&sent);
    if truthy(Some(phone)) && digits(&sent).len() < MIN_PHONE_DIGITS {
        return Ok(false);
    }
    let same = sqlx::query_scalar("SELECT public.own_phone_stands($1, $2, $3)");
    let same = same.bind(me.id).bind(me.session).bind(sent);
    Ok(same.fetch_one(db).await?)
}

/// None: the visitor did not send it. `Some(None)`: taken away.
#[derive(Default)]
struct Change {
    display_name: Option<String>,
    avatar_url: Option<Option<String>>,
}

impl Change {
    fn read(cx: &Cx, body: &Value) -> Result<Self, Refusal> {
        let mut change = Self::default();
        if let Some(value) = body.get("displayName") {
            let too_short = bad(code!("name_too_short"));
            // `null` too: it is kept as the text `null`.
            let text = Some(value).filter(|value| !has_no_text(value));
            let text = to_text(Some(text.ok_or(too_short)?));
            let name = cut_text(trim(&text), MAX_NAME);
            if utf16_len(&name) < MIN_NAME {
                return Err(too_short.into());
            }
            screen_name(&name)?;
            change.display_name = Some(name);
        }
        if let Some(value) = body.get("avatarUrl") {
            let bad_avatar = bad(code!("bad_avatar"));
            let url = if truthy(Some(value)) {
                Some(text(Some(value)).ok_or(bad_avatar)?)
            } else {
                None
            };
            let storage = cx
                .config
                .get("NEXT_PUBLIC_SUPABASE_URL")
                .unwrap_or_default();
            let shown = url.as_ref().filter(|url| !url.is_empty());
            if shown.is_some_and(|url| !is_listing_image_url(&Value::String(url.clone()), storage))
            {
                return Err(bad_avatar.into());
            }
            change.avatar_url = Some(url);
        }
        // Postgres takes no NUL in a text.
        if change.display_name.as_deref().is_some_and(has_nul) {
            return Err(bad(code!("name_too_short")).into());
        }
        if change.avatar_url.iter().flatten().any(|url| has_nul(url)) {
            return Err(bad(code!("bad_avatar")).into());
        }
        Ok(change)
    }

    async fn save(self, cx: &Cx, me: Own) -> Result<(), Refusal> {
        let saved =
            sqlx::query_scalar("SELECT shop FROM public.own_profile_save($1, $2, $3, $4, $5)");
        let saved = saved.bind(me.id).bind(me.session).bind(self.display_name);
        let saved = saved
            .bind(self.avatar_url.is_some())
            .bind(self.avatar_url.flatten());
        let shop: Option<Option<String>> = saved.fetch_optional(cx.db.one_write()).await?;
        // The shop of a person shows this photo on its listing pages, and those are kept for 30 days.
        if let Some(shop) = shop.ok_or(ApiError::auth_required())? {
            purge_seller_pdps(cx, &shop, "profile.photo").await;
        }
        Ok(())
    }
}

/// What the profile gave its shop to show before the write.
pub(super) fn picture(before: &Profile) -> ProfilePicture {
    ProfilePicture {
        avatar_url: before.avatar_url.clone(),
        account_type: before.account_type.clone(),
    }
}

/// ⛔ Everybody reads the name, so it holds no way to reach the person. The check of a listing refuses the same names.
pub(super) fn screen_name(name: &str) -> Result<(), Refusal> {
    if contains_phone_number(name) {
        return Err(bad(code!("no_phone_in_name")).into());
    }
    if contains_contact_info(name) {
        return Err(bad(code!("no_contact_in_name")).into());
    }
    Ok(())
}

pub(super) fn bad(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::BAD_REQUEST)
}

/// `.replace(/\D/g, '')`
pub(super) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

pub(super) fn has_nul(text: &str) -> bool {
    text.contains('\0')
}

/// `String(value || '')`. None for an object whose `toString` JSON has replaced.
pub(super) fn text(value: Option<&Value>) -> Option<String> {
    if value.is_some_and(has_no_text) {
        return None;
    }
    Some(if truthy(value) {
        to_text(value)
    } else {
        String::new()
    })
}

pub(super) fn has_no_text(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(has_no_text),
        Value::Object(fields) => fields.contains_key("toString"),
        _ => false,
    }
}

/// Prisma's `update`: a row that is not there is an error.
pub(super) fn one_row(done: sqlx::postgres::PgQueryResult) -> Result<(), DbError> {
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

/// `await req.json()`, whatever the content type. A bare `null` is refused too.
pub(super) async fn read_body(request: Request) -> Result<Value, Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    body.ok()
        .filter(|body| !body.is_null())
        .ok_or(Refusal::InvalidBody)
}

/// Why a route here does not say `ok`.
pub(super) enum Refusal {
    /// 400 with a text of its own that no list of codes holds.
    InvalidBody,
    Code(ApiError),
    /// Only Next can do it, with the whole request. ⛔ Never once something was counted or written.
    ToNext,
    /// Nobody expected it: it is logged, the visitor reads `internal_error`.
    Fault(Error),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Fault(error.into())
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// A request whose visitor is known.
pub(super) struct Asked {
    pub cx: Cx,
    pub caller: Arc<Caller>,
    pub profile: Profile,
    pub request: Request,
}

/// `route({ auth: 'profile' })`: the auth server is asked, so a session that was ended is refused at once, and the account has its row.
pub(super) async fn for_profile<F>(
    cx: Cx,
    auth: &Auth,
    path: &'static str,
    request: Request,
    work: impl FnOnce(Asked) -> F,
) -> Response
where
    F: Future<Output = Result<Value, Refusal>>,
{
    answered(
        &cx.clone(),
        auth,
        path,
        None,
        request,
        async |caller, request| {
            let profile = caller.profile().await.map_err(Refusal::Fault)?;
            let profile = profile.ok_or(ApiError::auth_required())?;
            work(Asked {
                cx,
                caller,
                profile,
                request,
            })
            .await
        },
    )
    .await
}

/// The same for a route that knows of the person only who they are and with which session they ask. ⛔ A session about to end goes to Next with
/// the whole request before anything else, for Next refreshes it.
pub(super) async fn for_own<F>(
    cx: Cx,
    auth: &Auth,
    path: &'static str,
    to_next: fn() -> Response,
    request: Request,
    work: impl FnOnce(Db, Own, Request) -> F,
) -> Response
where
    F: Future<Output = Result<Value, Refusal>>,
{
    let next = Some(to_next);
    answered(&cx, auth, path, next, request, async |caller, request| {
        let account = caller.account().await.map_err(Refusal::Fault)?;
        let me = Own {
            id: account.ok_or(ApiError::auth_required())?.id,
            session: caller.session_id().await,
        };
        work(cx.db.clone(), me, request).await
    })
    .await
}

/// `route()` around `work`: its answer or its refusal, with the cookies of a session that Next had to refresh. With `to_next` Next gets such a
/// request instead.
pub(super) async fn answered(
    cx: &Cx,
    auth: &Auth,
    path: &'static str,
    to_next: Option<fn() -> Response>,
    request: Request,
    work: impl AsyncFnOnce(Arc<Caller>, Request) -> Result<Value, Refusal>,
) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        // `createSupabaseServer()` throws.
        tracing::error!(path, "no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let caller = Caller::new(cx, http, request.headers(), visitor)
        .with_credit(Arc::new(Credit(cx.db.clone())));
    if let Some(to_next) = to_next.filter(|_| caller.needs_a_refresh()) {
        return to_next();
    }
    let caller = Arc::new(caller);
    let method = request.method().clone();
    let mut answer = match work(caller.clone(), request).await {
        Ok(body) => Json(body).into_response(),
        Err(Refusal::InvalidBody) => unlisted_error(StatusCode::BAD_REQUEST, "Invalid body"),
        Err(Refusal::Code(error)) => error.into_response(),
        Err(Refusal::ToNext) if let Some(to_next) = to_next => return to_next(),
        Err(Refusal::ToNext) => ApiError::internal().into_response(),
        Err(Refusal::Fault(error)) => {
            tracing::error!(op = "route.unhandled", %error, path, %method);
            ApiError::internal().into_response()
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

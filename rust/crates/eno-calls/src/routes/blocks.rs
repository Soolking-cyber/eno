//! `src/app/api/blocks/route.ts`; unit `area:blocks#1`, note `area-blocks-1.md`.
//!
//! `POST` blocks the person behind a thread or a shop, or a shop nobody of the members runs, and takes it back. `GET` lists the visitor's
//! blocks and the shops to hide.
//!
//! ⛔ No account id comes in or goes out: a block in the list is named by a handle that only its own visitor can use, and only to unblock.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{calls_types::CallEndReason, edition::EditionConfig, utils::mask_email_handle};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use eno_guard::{
    ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_session::admin::{Caller, Own, PhoneCredit, put_set_cookies};
use eno_trust::{
    trust::record_phone_verified,
    user_blocks::{
        BlockContext, BlockError, BlockHandles, BlockSurface, blocking_on, hidden_seller_ids_for,
        is_block_handle, is_missing_table, is_shop_only_block, is_staff_profile, set_seller_block,
        set_user_block, unblock_by_handle,
    },
};
use js_compat::url::Query;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(not(test))]
use crate::server_finish::after_call_ended;
use crate::server_session::end_calls_between;
#[cfg(test)]
use tests::after_call_ended;

const LIMIT: Limit = Limit {
    bucket: "user-block",
    max: 30,
    window_sec: 3600,
    strict: false,
};
/// For the work after an answer.
const AFTER: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let known = Arc::new(Known::default());
    let for_post = Arc::clone(&known);
    let get = async move |State(cx): State<Cx>, request: Request| {
        let only_ids = only_ids(&request);
        let read = async |caller: &Caller, _| list(&cx, &known, caller, only_ids).await;
        for_caller(&cx, &known, None, request, read).await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let write = async |caller: &Caller, request| change(&cx, caller, request).await;
        for_caller(&cx, &for_post, None, request, write).await
    };
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/blocks", route)
}

/// The shops to hide, which every page asks for. The list of the settings page goes on to Next by `to_next`: a handle needs the secret of
/// the site, and a person without a name is shown by their address.
pub fn ids(to_next: fn() -> Response) -> Router<Cx> {
    let known = Arc::new(Known::default());
    let get = async move |State(cx): State<Cx>, request: Request| {
        if !only_ids(&request) {
            return to_next();
        }
        let read = async |caller: &Caller, _| list(&cx, &known, caller, true).await;
        for_caller(&cx, &known, Some(to_next), request, read).await
    };
    Router::new().route("/api/blocks", exports().get(get).done())
}

fn only_ids(request: &Request) -> bool {
    // With its question mark, because a second one belongs to the first name.
    let query = request.uri().query().map(|query| format!("?{query}"));
    Query::parse(&query.unwrap_or_default()).get("only") == Some("ids")
}

/// What the settings say, read at the first request that needs it.
#[derive(Default)]
struct Known {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Result<EditionScope, String>>,
}

impl Known {
    fn scope(&self, cx: &Cx) -> Result<&EditionScope, Stop> {
        let scope = self.scope.get_or_init(|| {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            Ok(EditionScope::new(cx.db.clone(), &edition))
        });
        scope.as_ref().map_err(Stop::failed)
    }
}

/// Why there is no answer.
enum Stop {
    Said(ApiError),
    /// For the log; the visitor reads `internal_error`.
    Failed(Error),
}

impl Stop {
    fn failed(error: impl ToString) -> Self {
        Self::Failed(Error::Other(error.to_string()))
    }

    const fn not_found() -> Self {
        Self::Said(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))
    }

    const fn cannot_block_self() -> Self {
        let code = code!("cannot_block_self");
        Self::Said(ApiError::new(code, StatusCode::BAD_REQUEST))
    }

    const fn cannot_block_staff() -> Self {
        let code = code!("cannot_block_staff");
        Self::Said(ApiError::new(code, StatusCode::FORBIDDEN))
    }

    const fn unavailable(status: StatusCode) -> Self {
        Self::Said(ApiError::new(code!("blocking_unavailable"), status))
    }
}

impl From<ApiError> for Stop {
    fn from(refusal: ApiError) -> Self {
        Self::Said(refusal)
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<BlockError> for Stop {
    fn from(error: BlockError) -> Self {
        match error {
            BlockError::Db(error) => error.into(),
            other => Self::failed(other),
        }
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// `route()` around one request. `to_next` takes one whose session must be refreshed.
async fn for_caller(
    cx: &Cx,
    known: &Known,
    to_next: Option<fn() -> Response>,
    request: Request,
    work: impl AsyncFnOnce(&Caller, Request) -> Result<Value, Stop>,
) -> Response {
    let (path, method) = (request.uri().path().to_owned(), request.method().clone());
    let Ok(Some(http)) = known.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        // `getCurrentProfile()` throws there.
        tracing::error!(
            op = "route.unhandled",
            path,
            "no sign-in with these settings"
        );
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
    let mut answer = match work(&caller, request).await {
        Ok(answer) => Json(answer).into_response(),
        Err(Stop::Said(refusal)) => refusal.into_response(),
        Err(Stop::Failed(error)) => {
            tracing::error!(%error, op = "route.unhandled", path, %method);
            ApiError::internal().into_response()
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn member(caller: &Caller) -> Result<Uuid, Stop> {
    let profile = caller.account().await?;
    Ok(profile.ok_or(ApiError::auth_required())?.id)
}

// ── POST ──

async fn change(cx: &Cx, caller: &Caller, request: Request) -> Result<Value, Stop> {
    const INVALID: ApiError = ApiError::new(code!("invalid_body"), StatusCode::BAD_REQUEST);
    let me = member(caller).await?;
    enforce(&cx.db, &LIMIT, &me.to_string()).await?;
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("invalid_body")))?;
    let wish = Wish::read(&body).ok_or(INVALID)?;
    if !blocking_on(&cx.config) {
        return Err(Stop::unavailable(StatusCode::NOT_FOUND));
    }
    let blocked = wish.block;
    // To its end, also when the visitor leaves: a block that is stored must end the call between the two.
    let own = cx.clone();
    let work = async move { set(&own, me, wish).await };
    cx.db.run_to_end(work).await?;
    Ok(json!({ "blocked": blocked }))
}

#[derive(Debug, PartialEq)]
struct Wish {
    target: Target,
    block: bool,
}

#[derive(Debug, PartialEq)]
enum Target {
    /// Whoever is on the other side of it.
    Thread(String),
    /// `listing`: where the visitor was.
    Shop { id: String, listing: Option<String> },
    /// One of the visitor's own blocks. It may only be taken back.
    Handle(String),
}

impl Wish {
    /// `bodySchema`: exactly one target; other keys are passed over.
    fn read(body: &Value) -> Option<Self> {
        let body = body.as_object()?;
        // In characters, as zod counts. No row has an id with a NUL: PostgreSQL does not store it.
        let id = |key: &str| match body.get(key) {
            None => Some(None),
            Some(Value::String(id))
                if (1..=64).contains(&id.chars().count()) && !id.contains('\0') =>
            {
                Some(Some(id.clone()))
            }
            Some(_) => None,
        };
        let handle = match body.get("handle") {
            None => None,
            Some(handle) => Some(handle.as_str().filter(|handle| is_block_handle(handle))?),
        };
        let block = body.get("blocked")?.as_bool()?;
        let listing = id("listingId")?;
        let target = match (id("conversationId")?, id("sellerId")?, handle) {
            (None, Some(id), None) => Target::Shop { id, listing },
            // A listing never comes without its shop.
            _ if listing.is_some() => return None,
            (Some(id), None, None) => Target::Thread(id),
            (None, None, Some(handle)) if !block => Target::Handle(handle.to_owned()),
            _ => return None,
        };
        Some(Self { target, block })
    }
}

async fn set(cx: &Cx, me: Uuid, wish: Wish) -> Result<(), Stop> {
    let Wish { target, block } = wish;
    let (person, context) = match target {
        Target::Handle(handle) => return take_back(cx, me, &handle).await,
        Target::Thread(id) => {
            let person = other_side(&cx.db, me, &id).await?;
            let context = BlockContext {
                surface: BlockSurface::Chat,
                conversation_id: Some(id),
                seller_id: None,
                listing_id: None,
            };
            (person, context)
        }
        Target::Shop { id, listing } => {
            let owner: Option<Option<Uuid>> =
                sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#)
                    .bind(&id)
                    .fetch_optional(&cx.db)
                    .await?;
            let owner = owner.ok_or(Stop::not_found())?;
            if owner == Some(me) {
                return Err(Stop::cannot_block_self());
            }
            let listing = match listing {
                Some(listing) => listing_of(&cx.db, listing, &id).await?,
                None => None,
            };
            let context = BlockContext {
                surface: if listing.is_some() {
                    BlockSurface::Listing
                } else {
                    BlockSurface::Storefront
                },
                conversation_id: None,
                seller_id: Some(id.clone()),
                listing_id: listing,
            };
            if is_shop_only_block(cx, owner).await? {
                return set_shop(cx, me, &id, block, &context).await;
            }
            (owner, context)
        }
    };
    // A thread with a desk has nobody on the other side.
    let person = person.ok_or(Stop::not_found())?;
    if person == me {
        return Err(Stop::cannot_block_self());
    }
    if block && (is_staff_profile(cx, person).await? || is_staff_profile(cx, me).await?) {
        return Err(Stop::cannot_block_staff());
    }
    set_user_block(cx, me, person, block, &context).await?;
    if !block {
        return Ok(());
    }
    end_calls(cx, me, person).await;
    // ⛔ After the end of the call, which a failure here must not prevent. The visitor is told that the shop's listings are hidden, so a
    // failure is a 500; a second try finds the person blocked already.
    if let Some(shop) = &context.seller_id {
        match set_seller_block(cx, me, shop, true, &context, false).await {
            Err(error @ BlockError::SellerBlocksMissing) => {
                tracing::error!(op = "blocks.ownShopRow", %error, "the shop of a blocked person");
            }
            other => other?,
        }
    }
    Ok(())
}

async fn take_back(cx: &Cx, me: Uuid, handle: &str) -> Result<(), Stop> {
    match unblock_by_handle(cx, me, handle).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Stop::not_found()),
        Err(error @ BlockError::HandleKeyMissing) => {
            tracing::error!(op = "blocks.unblockByHandle", %error, "no block can be found");
            Err(Stop::unavailable(StatusCode::SERVICE_UNAVAILABLE))
        }
        Err(error) => Err(error.into()),
    }
}

async fn other_side(db: &Db, me: Uuid, thread: &str) -> Result<Option<Uuid>, Stop> {
    let sides: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT "buyerProfileId", "sellerProfileId" FROM "Conversation" WHERE id = $1"#,
    )
    .bind(thread)
    .fetch_optional(db)
    .await?;
    let (buyer, seller) = sides.ok_or(Stop::not_found())?;
    if buyer == me {
        Ok(seller)
    } else if seller == Some(me) {
        Ok(Some(buyer))
    } else {
        Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into())
    }
}

/// The listing, if it is this shop's. Another one is not named in the note.
async fn listing_of(db: &Db, listing: String, shop: &str) -> Result<Option<String>, Stop> {
    let its: Option<String> =
        sqlx::query_scalar(r#"SELECT "sellerId" FROM "Listing" WHERE id = $1"#)
            .bind(&listing)
            .fetch_optional(db)
            .await?;
    Ok(its.is_some_and(|its| its == shop).then_some(listing))
}

/// A shop without an owner, or of the team.
async fn set_shop(
    cx: &Cx,
    me: Uuid,
    shop: &str,
    block: bool,
    context: &BlockContext,
) -> Result<(), Stop> {
    // One of the team would hide the shop from their own review.
    if block && is_staff_profile(cx, me).await? {
        return Err(Stop::cannot_block_staff());
    }
    match set_seller_block(cx, me, shop, block, context, true).await {
        Err(error @ BlockError::SellerBlocksMissing) => {
            tracing::error!(op = "blocks.sellerBlock", %error, "no shop can be blocked");
            Err(Stop::unavailable(StatusCode::SERVICE_UNAVAILABLE))
        }
        other => Ok(other?),
    }
}

/// ⛔ The call between the two ends before the answer; only its relay logins and its record wait. It never fails the block: a call this
/// misses ends at its next heartbeat.
async fn end_calls(cx: &Cx, me: Uuid, person: Uuid) {
    const WHY: CallEndReason = CallEndReason::Blocked;
    match end_calls_between(cx, me, person, WHY).await {
        Ok(ended) => {
            for call in ended {
                let own = cx.clone();
                let work = async move { after_call_ended(&own, call, WHY).await };
                cx.db.spawn_tracked("blocks.afterCallEnded", AFTER, work);
            }
        }
        // Calls have not come to this database yet.
        Err(Error::Db(error)) if is_missing_table(&error) => {}
        Err(error) => {
            tracing::error!(op = "blocks.endCalls", %error, "a call may go on after a block");
        }
    }
}

// ── GET ──

/// The list of the settings page, and the ids that `hidden-sellers.ts` hides. `only_ids` leaves the list out.
async fn list(cx: &Cx, known: &Known, caller: &Caller, only_ids: bool) -> Result<Value, Stop> {
    let own = Own {
        id: member(caller).await?,
        session: caller.session_id().await,
    };
    let me = own.id;
    if !blocking_on(&cx.config) {
        return Ok(json!({ "enabled": false, "blocked": [], "hiddenSellerIds": [] }));
    }
    let shown = Shown {
        scope: known.scope(cx)?,
        memo: RequestMemo::new(),
    };
    let hidden = async {
        let ids = hidden_seller_ids_for(cx, own).await?;
        shown.only(ids, |id| id).await
    };
    if only_ids {
        return Ok(json!({ "enabled": true, "hiddenSellerIds": hidden.await? }));
    }
    let shops = async { shown.only(shops(&cx.db, me).await?, |shop| &shop.id).await };
    let (people, shops, hidden) = tokio::try_join!(people(&cx.db, me), shops, hidden)?;
    let blocked = rows(
        BlockHandles::from_config(&cx.config).as_ref(),
        me,
        people,
        shops,
    );
    Ok(json!({ "enabled": true, "blocked": blocked, "hiddenSellerIds": hidden }))
}

/// The shops this site shows at all. ⛔ The database is shared, and a desk of the other site may not even be named here.
struct Shown<'a> {
    scope: &'a EditionScope,
    memo: RequestMemo,
}

impl Shown<'_> {
    /// `isSellerHiddenHere` for all of them, asked once: `editionSellerScope` is the same rule as a filter.
    async fn only<T>(&self, mut all: Vec<T>, id: impl Fn(&T) -> &String) -> Result<Vec<T>, Stop> {
        if all.is_empty() {
            return Ok(all);
        }
        let scope = self.scope.seller_scope(Some(&self.memo)).await;
        if let Some(scope) = scope.map_err(Stop::failed)? {
            let (r#in, not_in) = (scope.r#in, scope.not_in.unwrap_or_default());
            all.retain(|one| {
                let id = id(one);
                !not_in.contains(id) && r#in.as_ref().is_none_or(|r#in| r#in.contains(id))
            });
        }
        Ok(all)
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Person {
    created_at: DbTime,
    id: Uuid,
    display_name: Option<String>,
    email: Option<String>,
    avatar_url: Option<String>,
    avatar_color: String,
}

async fn people(db: &Db, me: Uuid) -> Result<Vec<Person>, Stop> {
    Ok(sqlx::query_as(
        r#"SELECT b."createdAt", p.id, p."displayName", p.email, p."avatarUrl", p."avatarColor"
             FROM "ForumUserBlock" b JOIN "Profile" p ON p.id = b."blockedProfileId"
            WHERE b."blockerProfileId" = $1 ORDER BY b."createdAt" DESC, p.id LIMIT 1000"#,
    )
    .bind(me)
    .fetch_all(db)
    .await?)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Shop {
    created_at: DbTime,
    id: String,
    owner_id: Option<Uuid>,
    name: String,
    avatar_url: Option<String>,
    avatar_color: String,
}

async fn shops(db: &Db, me: Uuid) -> Result<Vec<Shop>, Stop> {
    let shops = sqlx::query_as(
        r#"SELECT b."createdAt", s.id, s."ownerId", s.name, s."avatarUrl", s."avatarColor"
             FROM "SellerBlock" b JOIN "Seller" s ON s.id = b."sellerId"
            WHERE b."blockerProfileId" = $1 ORDER BY b."createdAt" DESC, s.id LIMIT 1000"#,
    );
    match shops.bind(me).fetch_all(db).await.map_err(DbError::from) {
        Err(error) if is_missing_table(&error) => Ok(Vec::new()),
        other => Ok(other?),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    kind: &'static str,
    /// None without the secret: the block can then not be taken back from the list.
    handle: Option<String>,
    name: String,
    avatar_url: Option<String>,
    avatar_color: String,
    blocked_at: DbTime,
}

/// The newest first; of the same millisecond the people first.
fn rows(
    handles: Option<&BlockHandles>,
    me: Uuid,
    people: Vec<Person>,
    mut shops: Vec<Shop>,
) -> Vec<Row> {
    // The shop of a blocked person is that person's block, listed once.
    let blocked: HashSet<Uuid> = people.iter().map(|person| person.id).collect();
    shops.retain(|shop| shop.owner_id.is_none_or(|owner| !blocked.contains(&owner)));
    let people = people.into_iter().map(|person| Row {
        kind: "person",
        handle: handles.map(|handles| handles.person(me, person.id)),
        // ⛔ Never the whole address.
        name: person
            .display_name
            .filter(|name| !name.is_empty())
            .or_else(|| mask_email_handle(person.email.as_deref()))
            .unwrap_or_else(|| "eno user".to_owned()),
        avatar_url: person.avatar_url,
        avatar_color: person.avatar_color,
        blocked_at: person.created_at,
    });
    let shops = shops.into_iter().map(|shop| Row {
        kind: "shop",
        handle: handles.map(|handles| handles.shop(me, &shop.id)),
        name: shop.name,
        avatar_url: shop.avatar_url,
        avatar_color: shop.avatar_color,
        blocked_at: shop.created_at,
    });
    let mut rows: Vec<Row> = people.chain(shops).collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.blocked_at));
    rows
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "blocks_tests.rs"]
mod tests;

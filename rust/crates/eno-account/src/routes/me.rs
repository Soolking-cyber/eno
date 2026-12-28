//! `src/app/api/me/route.ts`; unit `area:me#1`, note `area-me-1.md`.
//!
//! Who am I, and do I have a shop? Every page with a header asks this before it knows whether anybody is signed in, so a guest gets 200 with
//! `{"user":null}`, never 401.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError};
use eno_guard::{ClientIp, Json, bare_500, only_get};
use eno_listings::storefront::shop_share_url;
use eno_session::admin::{Caller, PhoneCredit, Profile, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use serde::Serialize;
use uuid::Uuid;

const PATH: &str = "/api/me";

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// Every key is always there: the page throws an answer away that lacks `accountType` or `sellerId`.
#[derive(Serialize)]
struct Me {
    user: Option<User>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct User {
    /// The page compares it with the account it meant to ask about: a sign-in in another tab may have come between.
    id: Uuid,
    display_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    avatar_url: Option<String>,
    avatar_color: String,
    trust_score: i32,
    trust_tier: String,
    account_type: Option<String>,
    business_name: Option<String>,
    handle: Option<String>,
    shop_handle: Option<String>,
    shop_url: Option<String>,
    seller_id: Option<String>,
    seller: Option<Shop>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shop {
    name: String,
    phone: Option<String>,
    official_partner: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SellerRow {
    id: String,
    name: String,
    phone: Option<String>,
    official_partner: bool,
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| me(&cx, &auth, request).await;
    Router::new().route(PATH, only_get(get))
}

/// `GET /api/me`
async fn me(cx: &Cx, auth: &Auth, request: Request) -> Response {
    let http = match auth.get_or_init(|| SupabaseHttp::new(&cx.config)) {
        Ok(Some(http)) => http,
        // `createSupabaseServer()` throws, and nothing here catches it.
        _ => {
            tracing::error!(path = PATH, "no sign-in with these settings");
            return bare_500();
        }
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let credit = Arc::new(Credit(cx.db.clone()));
    let caller = Caller::new(cx, http, request.headers(), visitor).with_credit(credit);
    let mut answer = match who(cx, &caller).await {
        Ok(user) => Json(Me { user }).into_response(),
        Err(error) => {
            tracing::error!(%error, path = PATH, "a request failed");
            bare_500()
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn who(cx: &Cx, caller: &Caller) -> Result<Option<User>, Error> {
    match caller.profile().await? {
        Some(profile) => Ok(Some(user_of(cx, profile).await?)),
        None => Ok(None),
    }
}

async fn user_of(cx: &Cx, profile: Profile) -> Result<User, Error> {
    let seller: Option<SellerRow> = sqlx::query_as(
        r#"SELECT "id", "name", "phone", "officialPartner" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(profile.id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    // Two rows at most: a handle has one owner, and an owner one handle. Without a shop `$2` is NULL and equals nothing.
    let handles: Vec<(String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT "handle", "profileId" FROM "Handle" WHERE "profileId" = $1 OR "sellerId" = $2"#,
    )
    .bind(profile.id)
    .bind(seller.as_ref().map(|seller| &seller.id))
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    let of = |person: bool| {
        let mut found = handles.iter();
        let found = found.find(|(_, owner)| owner.is_some() == person);
        found.map(|(handle, _)| handle.clone())
    };
    let shop_handle = of(false);
    // The address is a nicety: without it the page still learns who is signed in.
    let shop_url = match shop_handle.as_deref() {
        None | Some("") => None,
        Some(handle) => shop_share_url(cx, handle).await.ok(),
    };
    Ok(User {
        id: profile.id,
        display_name: profile.display_name,
        email: profile.email,
        phone: profile.phone,
        avatar_url: profile.avatar_url,
        avatar_color: profile.avatar_color,
        trust_score: profile.trust_score,
        trust_tier: profile.trust_tier,
        account_type: profile.account_type,
        business_name: profile.business_name,
        handle: of(true),
        shop_handle,
        shop_url,
        seller_id: seller.as_ref().map(|seller| seller.id.clone()),
        seller: seller.map(|seller| Shop {
            name: seller.name,
            phone: seller.phone,
            official_partner: seller.official_partner,
        }),
    })
}

#[cfg(test)]
#[path = "me_tests.rs"]
mod tests;

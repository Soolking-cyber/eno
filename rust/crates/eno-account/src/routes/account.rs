//! `src/app/api/account/route.ts`; unit `area:account#1`, note `area-account-1.md`.
//!
//! What a signed-in person sees of their own account: the profile, the shop and its listings. A guest gets 200 with `{"account":null}`,
//! never 401: the page asks before it knows whether anybody is signed in.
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
use eno_base::{listing_removed::LISTING_REMOVED, types::SerializedListing};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use eno_guard::{ClientIp, Json, bare_500, only_get};
use eno_listings::serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, serialize_listing};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use serde::Serialize;
use sqlx::QueryBuilder;
use uuid::Uuid;

const PATH: &str = "/api/account";

#[derive(Serialize)]
struct Answer {
    account: Option<Account>,
}

#[derive(Serialize)]
struct Account {
    profile: Person,
    seller: Option<Shop>,
    listings: Vec<SerializedListing>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Person {
    display_name: Option<String>,
    email: Option<String>,
    avatar_url: Option<String>,
    avatar_color: String,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct Shop {
    id: String,
    verified_seller: bool,
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// Who asks, for the routes under `/api/account`.
pub(super) struct Door {
    path: &'static str,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl Door {
    pub(super) const fn new(path: &'static str) -> Self {
        Self {
            path,
            auth: OnceLock::new(),
        }
    }

    /// `None` where the settings name no sign-in service: `createSupabaseServer()` throws, and nothing in these routes catches it.
    pub(super) fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!(path = self.path, "no sign-in with these settings");
            return None;
        };
        let caller = Caller::new(cx, http, request.headers(), visitor_of(request));
        Some(caller.with_credit(Arc::new(Credit(cx.db.clone()))))
    }

    /// What goes out: the answer, or Next's bare 500 where TypeScript throws, with the cookies of a session that changed.
    pub(super) fn answer(&self, caller: &Caller, done: Result<Response, Error>) -> Response {
        let mut answer = done.unwrap_or_else(|error| {
            tracing::error!(%error, path = self.path, "a request failed");
            bare_500()
        });
        put_set_cookies(caller, answer.headers_mut());
        answer
    }
}

/// The visitor's address, if the request could prove one.
pub(super) fn visitor_of(request: &Request) -> Option<IpAddr> {
    let ClientIp(ip) = request.extensions().get()?;
    ip.parse().ok()
}

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let Some(caller) = door.caller(&cx, &request) else {
            return bare_500();
        };
        let account = account_of(&cx.db, &caller).await;
        let done = account.map(|account| Json(Answer { account }).into_response());
        door.answer(&caller, done)
    };
    Router::new().route(PATH, only_get(get))
}

async fn account_of(db: &Db, caller: &Caller) -> Result<Option<Account>, Error> {
    let Some(profile) = caller.profile().await? else {
        return Ok(None);
    };
    let seller: Option<Shop> =
        sqlx::query_as(r#"SELECT id, "verifiedSeller" FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(profile.id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let listings = match &seller {
        Some(seller) => listings_of(db, &seller.id).await?,
        None => Vec::new(),
    };
    Ok(Some(Account {
        profile: Person {
            display_name: profile.display_name,
            email: profile.email,
            avatar_url: profile.avatar_url,
            avatar_color: profile.avatar_color,
        },
        seller,
        listings,
    }))
}

/// Every listing but the removed ones, sold, hidden and held ones too, the newest first. One whose pictures are no list fails them all.
async fn listings_of(db: &Db, seller: &str) -> Result<Vec<SerializedListing>, Error> {
    let mut query = QueryBuilder::new(format!(
        r#"SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} WHERE l."sellerId" = "#
    ));
    query.push_bind(seller).push(" AND l.status <> ");
    query.push_bind(LISTING_REMOVED);
    query.push(r#" ORDER BY l."postedAt" DESC, l.id"#);
    let rows: Vec<ListingRow> = query
        .build_query_as()
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    let now = DbTime::now();
    let shown = rows.into_iter().map(|mut row| {
        // TypeScript does not read the owner here: no listing says that the shop is a business, or shows the owner's photo.
        row.owner = None;
        serialize_listing(&row, now).map_err(|error| Error::Other(error.to_string()))
    });
    shown.collect()
}

#[cfg(test)]
#[path = "account_tests.rs"]
pub(super) mod tests;

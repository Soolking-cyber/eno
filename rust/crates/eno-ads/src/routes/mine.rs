//! `src/app/api/ads/mine/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! What `/dashboard/ads` asks for every ten seconds: the shop's ads with their figures, and its bank orders that still wait for their transfer.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::State,
    http::request::Parts,
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, Json, only_get};
use eno_session::admin::{Caller, put_set_cookies};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    bank::ShopOrder,
    dashboard::{DashboardAd, Owner, dashboard_ads, open_orders},
    stats::AdStatsError,
};

const PATH: &str = "/api/ads/mine";

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// The server says for the whole group that no cache keeps an answer.
pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Parts| mine(&cx, &auth, &request).await;
    Router::new().route(PATH, only_get(get))
}

/// Without a shop both lists are empty.
#[derive(Serialize)]
struct Lists {
    ads: Vec<DashboardAd>,
    orders: Vec<ShopOrder>,
}

#[derive(Serialize)]
struct Mine {
    #[serde(flatten)]
    lists: Lists,
    updated_at: DbTime,
}

async fn mine(cx: &Cx, auth: &Auth, request: &Parts) -> Response {
    // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(path = PATH, "no sign-in with these settings");
        return ApiError::auth_required().into_response();
    };
    let visitor = request.extensions.get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(cx, http, &request.headers, visitor).asking_each_time();
    let mut answer = match lists(&cx.db, &caller).await {
        Ok(lists) => {
            let updated_at = DbTime::now();
            Json(Mine { lists, updated_at }).into_response()
        }
        Err(refusal) => refusal.into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn lists(db: &Db, caller: &Caller) -> Result<Lists, ApiError> {
    let me = caller.profile_id().await.filter(|id| !id.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let owner = Owner {
        person: Uuid::try_parse(me).map_err(|error| unhandled(&error))?,
        // A token that names no session would open nothing, and that must not read as "no ads".
        session: Some(caller.session().await.ok_or(ApiError::auth_required())?),
    };
    // TypeScript answers with empty lists where a table is missing. Here that is an error: a shop must not read that its ads are gone.
    let lists = read(db, owner).await.map_err(|error| unhandled(&error))?;
    // Nothing at all is also what a session that has just ended reads, and that must not look like a shop without ads and orders.
    if lists.ads.is_empty() && lists.orders.is_empty() {
        let on = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM public.own_account($1, $2))");
        let on = on.bind(owner.person).bind(owner.session).fetch_one(db);
        let on: bool = on.await.map_err(|error| unhandled(&error))?;
        if !on {
            return Err(ApiError::auth_required());
        }
    }
    Ok(lists)
}

/// One after the other: a page that asks every ten seconds takes one place of the pool.
async fn read(db: &Db, owner: Owner) -> Result<Lists, AdStatsError> {
    let ads = dashboard_ads(db, owner, DbTime::now()).await?;
    let orders = open_orders(db, owner, DbTime::now()).await;
    let orders = orders.map_err(AdStatsError::Db)?;
    Ok(Lists { ads, orders })
}

fn unhandled(error: &dyn Display) -> ApiError {
    tracing::error!(%error, op = "route.unhandled", path = PATH, method = "GET");
    ApiError::internal()
}

#[cfg(test)]
#[path = "mine_tests.rs"]
mod tests;

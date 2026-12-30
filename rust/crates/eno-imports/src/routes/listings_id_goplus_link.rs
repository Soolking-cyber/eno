//! `src/app/api/listings/[id]/goplus-link/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! Where a partner's listing comes from: a GoPlus room's own page, the link a phone of a shop eno runs is bought through, or the product's
//! page on another partner's site.
//!
//! ⛔ The one place such an address leaves the server, and only to the shop's own account and eno's admins. Everybody else signed in reads
//! `null`, as for a listing without one.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::{
    affiliate_commission::is_commission_link, eno_run_partners::is_eno_run_partner,
    partner_source_link::partner_source_url_ok,
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, exports};
use eno_listings::routes::{
    id_sale_confirmation::known_user,
    id_status::{Asked, Door, Failure, one_listing},
};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::goplus_listing::room_page_url;

const READS: Limit = Limit {
    bucket: "goplus-link",
    max: 60,
    window_sec: 60,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let thrown = || ApiError::internal().into_response();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, thrown, |asked, _| async move {
            link(&asked).await
        })
        .await
    };
    let route = exports().get(get).done();
    Router::new().route("/api/listings/{id}/goplus-link", route)
}

/// Without the addresses, which this login may not read: whoever could be told one goes on to Next, everybody else reads `null`. That is the owner
/// of a partner's shop, whatever the listing, and who may be an admin by the word of the token.
pub fn for_most(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::default());
    let thrown = || ApiError::internal().into_response();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, thrown, move |asked, _| async move {
            Ok(null_for_most(&asked).await?.unwrap_or_else(to_next))
        })
        .await
    };
    let route = exports().get(get).done();
    Router::new().route("/api/listings/{id}/goplus-link", route)
}

/// `None`: for Next, and then nothing was counted.
async fn null_for_most(asked: &Asked) -> Result<Option<Response>, Failure> {
    let caller = asked.caller()?;
    if caller.needs_a_refresh() || caller.admin_by_claims().await {
        return Ok(None);
    }
    if let Some(user) = caller
        .profile_id()
        .await
        .and_then(|id| Uuid::parse_str(id).ok())
    {
        let partner: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Seller" WHERE "ownerId" = $1 AND "officialPartner")"#,
        )
        .bind(user)
        .fetch_one(&asked.cx.db)
        .await?;
        if partner {
            return Ok(None);
        }
    }
    known_user(asked, &READS).await?;
    let nothing = Answer {
        url: None,
        kind: None,
    };
    Ok(Some(
        (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(nothing),
        )
            .into_response(),
    ))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    external_id: Option<String>,
    seller_id: String,
    owner_id: Option<String>,
    official_partner: bool,
    handle: Option<String>,
    url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Goplus,
    Purchase,
    Source,
}

#[derive(Serialize)]
struct Answer {
    url: Option<String>,
    kind: Option<Kind>,
}

impl Row {
    /// The address, as it is stored, and what it is. ⛔ A stored one counts only on the hosts its kind allows.
    fn link(&self) -> Option<(String, Kind)> {
        let partner = self.official_partner;
        let room = room_page_url(self.external_id.as_deref()).filter(|_| partner);
        if let Some(room) = room {
            return Some((room, Kind::Goplus));
        }
        let url = self.url.as_deref()?;
        let (seller, owner) = (Some(&*self.seller_id), self.owner_id.as_deref());
        let kind =
            if is_eno_run_partner(seller, owner, Some(partner)) && is_commission_link(Some(url)) {
                Kind::Purchase
            } else if partner && partner_source_url_ok(self.handle.as_deref(), Some(url)) {
                Kind::Source
            } else {
                return None;
            };
        Some((url.to_owned(), kind))
    }
}

async fn read(asked: &Asked) -> Result<Option<Row>, Failure> {
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT l."externalId", l."sellerId", s."ownerId"::text AS "ownerId", s."officialPartner", h.handle, b.url
 FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" LEFT JOIN "Handle" h ON h."sellerId" = s.id
 LEFT JOIN "PartnerPurchaseLink" b ON b."listingId" = l.id WHERE l.id = "#,
    );
    q.push_bind(&asked.id);
    asked.push_scope(&mut q, None, false).await?;
    Ok(q.build_query_as().fetch_optional(&asked.cx.db).await?)
}

async fn link(asked: &Asked) -> Result<Response, Failure> {
    let user = known_user(asked, &READS).await?;
    let row = read(asked).await?;
    let mut answer = Answer {
        url: None,
        kind: None,
    };
    if let Some(row) = row
        && let Some((url, kind)) = row.link()
    {
        // The token's own word only spares an ordinary visitor the question to the auth server.
        let caller = asked.caller()?;
        let entitled = row.owner_id.as_deref() == Some(&*user)
            || (caller.admin_by_claims().await && caller.admin().await.is_some());
        if entitled {
            answer = Answer {
                url: Some(url),
                kind: Some(kind),
            };
        }
    }
    // No shared cache and no browser may keep what an admin was told.
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(answer)).into_response())
}

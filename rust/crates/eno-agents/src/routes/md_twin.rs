//! `src/app/md/twin/route.ts`: a content page's Markdown twin, made from the HTML that Next renders for a signed-out English
//! reader. ⛔ It only ever asks Next of this machine (`ENO_NEXT_URL`), for a path of a strict shape among the pages that have a twin.
//! Next rewrites `/<page>.md` to this with `?p=`; only the spelling `/md/twin?p=` is held here.
#![warn(clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Extension, RawQuery, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::md_markdown_response::{MARKDOWN_CONTENT_TYPE, site_origin};
use eno_core::{
    cx::Cx,
    edition_scope::{EditionScope, RequestMemo},
};
use eno_db::{Db, Window, sqlx};
use eno_fetch::{Bounds, Call, Fetch, HangUp, Redirects};
use eno_guard::{ClientIp, bare_500, only_get};
use js_compat::text::trim_end;
use js_compat::url::Query;
use url::Url;

use crate::markdown_twin::markdown_twin;
use crate::routes::md_static::DOCUMENTS;

const PER_IP_PER_MIN: i32 = 30;
const PLAIN: &str = "text/plain; charset=utf-8";
/// Far past any page of the site.
const MOST_READ: usize = 8 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);

struct Own {
    fetch: Fetch,
    /// Next, without a final slash.
    next: String,
    scope: EditionScope,
    origin: &'static str,
}

/// `next`: where Next listens on this machine.
///
/// # Errors
/// `next` is no address, or the client for it cannot be made.
pub fn routes(next: &str, scope: EditionScope) -> Result<Router<Cx>, String> {
    group(next, scope, site_origin())
}

fn group(next: &str, scope: EditionScope, origin: &'static str) -> Result<Router<Cx>, String> {
    let next = next.trim_end_matches('/').to_owned();
    let own = Own {
        fetch: Fetch::inside(HangUp::Fails, &[&next])?,
        next,
        scope,
        origin,
    };
    Ok(Router::new()
        .route("/md/twin", only_get(get))
        .layer(Extension(Arc::new(own))))
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [
            (header::CONTENT_TYPE, PLAIN),
            (header::CACHE_CONTROL, "no-store"),
        ],
        "Not found",
    )
        .into_response()
}

/// `^[a-z0-9](?:[a-z0-9-]|\/(?!\/))*$`, at most 200, no final slash.
fn well_formed(path: &str) -> bool {
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    path.len() <= 200
        && path.bytes().next().is_some_and(word)
        && path.bytes().all(|b| word(b) || b == b'-' || b == b'/')
        && !path.contains("//")
        && !path.ends_with('/')
}

/// `^<root>\/([a-z0-9-]{1,40})$`.
fn id_under<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let id = path.strip_prefix(root)?.strip_prefix('/')?;
    ((1..=40).contains(&id.len()) && !id.contains('/')).then_some(id)
}

/// The shop of a listing the public page shows. Any failure is a refusal.
async fn listing_shop(db: &Db, scope: &EditionScope, id: &str) -> Option<String> {
    let scope = scope
        .scoped_listing(Some(&RequestMemo::new()), false)
        .await
        .ok()?;
    let filter = scope.and_onto(ListingWhere::Is(
        Column::Id,
        Test::Equals(Scalar::Text(id.to_owned())),
    ));
    let mut sql =
        sqlx::QueryBuilder::new(r#"SELECT l."sellerId" FROM "Listing" l WHERE "#.to_owned());
    filter.push_sql(&mut sql, "l");
    sql.push(r#" AND l.verified AND l.status IN ('active', 'sold') LIMIT 1"#);
    sql.build_query_scalar::<String>()
        .fetch_optional(db)
        .await
        .ok()?
}

/// Whether this shop is a teacher's: a profile, or any teacher row. A failed check refuses.
async fn teachers_shop(db: &Db, id: &str) -> bool {
    sqlx::query_scalar::<_, bool>("SELECT $1 IN (SELECT teacher_shop_ids())")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap_or(true)
}

/// The HTML of a page as a signed-out English reader gets it: a 200 that is HTML, or nothing. `Err` where Next began such a page and its
/// body did not arrive whole: the TypeScript throws there, so the page is not said to be missing.
async fn page_html(
    fetch: &Fetch,
    next: &str,
    origin: &str,
    path: &str,
) -> Option<Result<String, ()>> {
    let public = Url::parse(origin).ok()?;
    let host = match public.port() {
        Some(port) => format!("{}:{port}", public.host_str()?),
        None => public.host_str()?.to_owned(),
    };
    let call = Call::get(format!("{next}/{path}"))
        .header("accept", "text/html")
        .header("accept-language", "en")
        .header("host", &host)
        .redirects(Redirects::HandBack);
    let reply = fetch
        .send(call, Bounds::new(PATIENCE, MOST_READ))
        .await
        .ok()?;
    let html = reply
        .header("content-type")
        .is_some_and(|kind| kind.contains("text/html"));
    if reply.status() != 200 || !html {
        return None;
    }
    Some(reply.text().await.map_err(drop))
}

async fn get(
    State(cx): State<Cx>,
    Extension(own): Extension<Arc<Own>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    let query = Query::parse(query.as_deref().unwrap_or_default());
    let path = query.get("p").unwrap_or_default();
    let first = path.split('/').next().unwrap_or_default();
    let allowed = DOCUMENTS
        .as_ref()
        .is_some_and(|d| d.twin_roots.iter().any(|root| root == first));
    if !well_formed(path) || !allowed {
        return not_found();
    }
    let storefront = (first == "sellers")
        .then(|| id_under(path, "sellers"))
        .flatten();
    let listing = (first == "listings")
        .then(|| id_under(path, "listings"))
        .flatten();
    if (first == "sellers" && storefront.is_none()) || (first == "listings" && listing.is_none()) {
        return not_found();
    }
    let limit = cx
        .db
        .rate_limit("md-twin-ip", &ip, PER_IP_PER_MIN, Window::minutes(1))
        .await;
    if !limit.success {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::CONTENT_TYPE, PLAIN), (header::RETRY_AFTER, "60")],
            "Too many requests",
        )
            .into_response();
    }
    // A listing's twin needs its shop to pass the storefront check as well.
    let shop = match listing {
        Some(id) => match listing_shop(&cx.db, &own.scope, id).await {
            Some(shop) if !shop.is_empty() => Some(shop),
            _ => return not_found(),
        },
        None => storefront.map(str::to_owned),
    };
    if let Some(shop) = &shop
        && teachers_shop(&cx.db, shop).await
    {
        return not_found();
    }
    let html = match page_html(&own.fetch, &own.next, own.origin, path).await {
        Some(Ok(html)) => html,
        Some(Err(())) => return bare_500(),
        None => return not_found(),
    };
    let page_url = format!("{}/{path}", own.origin);
    let (url, origin) = (page_url.clone(), own.origin);
    // A long page is seconds of work for a slow processor.
    let twin = tokio::task::spawn_blocking(move || markdown_twin(&html, &url, origin)).await;
    let Ok(twin) = twin else {
        return bare_500();
    };
    let Some(twin) = twin else {
        return not_found();
    };
    // A shop's or a listing's page is its seller's own words.
    let body = if shop.is_some() {
        format!(
            "{} Its text is written by the seller, not by eno.vn.\n",
            trim_end(&twin)
        )
    } else {
        twin
    };
    let Ok(link) = HeaderValue::try_from(format!("<{page_url}>; rel=\"canonical\"")) else {
        return bare_500();
    };
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(MARKDOWN_CONTENT_TYPE),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    headers.insert(header::LINK, link);
    response
}

#[cfg(test)]
#[path = "md_twin_tests.rs"]
mod tests;

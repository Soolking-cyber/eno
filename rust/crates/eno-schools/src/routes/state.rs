//! `src/app/api/schools/state/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! `GET ?ids=a,b,c[&reviews=x,y]`: the live counts and the caller's own votes. ⛔ Never kept: the page around it is the same for everybody,
//! and this is the part that is not.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_guard::{ClientIp, Json, Limit, enforce, only_get};
use indexmap::IndexMap;
use js_compat::{json::as_javascript, url::Query};
use serde_json::json;
use uuid::Uuid;

use super::id_vote::{Auth, Door, Failure, no_scope};
use crate::queries::{SchoolReads, my_review_votes};
use eno_session::admin::Own;

/// Generous: the staff of a school, or everybody behind a phone company's address, share one.
pub(super) const LIMIT: Limit = Limit {
    bucket: "school-state",
    max: 1200,
    window_sec: 3600,
    strict: false,
};
const MOST_IDS: usize = 400;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let ip = request.extensions().get::<ClientIp>();
        let ip = ip.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string());
        let query = Query::parse(request.uri().query().unwrap_or_default());
        let answer = read(&cx, &door, &ip, &query).await;
        door.answer(answer)
    };
    Router::new().route("/api/schools/state", only_get(get))
}

/// The ids of a list, `/^[A-Za-z0-9_-]{8,64}$/`; what is no id is dropped. One named twice counts twice toward the 400.
fn ids(query: &Query, name: &str) -> Vec<String> {
    let id = |text: &&str| {
        (8..=64).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    let list = query.get(name).unwrap_or_default().split(',');
    list.filter(id).take(MOST_IDS).map(str::to_owned).collect()
}

async fn read(cx: &Cx, door: &Door, ip: &str, query: &Query) -> Result<Response, Failure> {
    enforce(&cx.db, &LIMIT, ip).await?;
    let schools = ids(query, "ids");
    let reviews = ids(query, "reviews");
    let caller = door.caller()?;
    let me = caller.profile_id().await;
    let me = me.filter(|id| !id.is_empty()).map(Uuid::parse_str);
    let me = me
        .transpose()
        .map_err(|_| Error::Other("the token names no account".to_owned()))?;
    let me = match me {
        Some(id) => Some(Own {
            id,
            session: caller.session_id().await,
        }),
        None => None,
    };
    let scope = no_scope(&cx.db);
    let reads = SchoolReads::new(&cx.db, &scope);
    let state = reads.live_state(&schools, me).await?;
    let mine = async {
        match me {
            Some(me) if !reviews.is_empty() => my_review_votes(&cx.db, &reviews, me).await,
            _ => Ok(IndexMap::new()),
        }
    };
    let (my_reviews, counts) = tokio::try_join!(mine, reads.live_review_counts(&reviews))?;
    let body = as_javascript(json!({
        "counts": state.counts,
        "mine": state.mine,
        "verified": state.verified,
        "myReviews": my_reviews,
        "reviewCounts": counts,
        "signedIn": me.is_some(),
    }));
    let never_kept = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    Ok((never_kept, Json(body)).into_response())
}

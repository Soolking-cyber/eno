//! `src/app/api/schools/reviews/[id]/vote/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! "Helpful" ▲, ▼ or clear on a published review. Nobody votes on their own review.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, sqlx};
use eno_guard::{Limit, code, exports};
use eno_session::admin::Own;
use serde_json::Value;

use super::id_vote::{
    Auth, Door, Failure, RowId, body_of, cleared, counted, finish, forbidden, gate, not_found,
    set_vote,
};

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-review-vote",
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
    let route = exports().post(post).done();
    Router::new().route("/api/schools/reviews/{id}/vote", route)
}

async fn post(cx: &Cx, door: &Door, id: String, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?;
    let value = body_of(request, |f| f.vote()).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { cast(&db, me, &id, value).await }).await
}

const REVIEW_VOTE: &str = "SELECT public.own_review_vote_set($1, $2, $3, $4)";

#[derive(sqlx::FromRow)]
struct Review {
    /// It and its school are public.
    shown: bool,
    /// The caller wrote it, or owns the school's shop.
    own: bool,
    of_own_school: bool,
}

async fn cast(db: &Db, me: Own, review: &str, value: i32) -> Result<Value, Failure> {
    let found: Option<Review> = sqlx::query_as(
        "SELECT shown, own, of_own_school FROM public.school_review_for($1, $2, $3)",
    )
    .bind(me.id)
    .bind(me.session)
    .bind(review)
    .fetch_optional(db)
    .await?;
    let found = found.ok_or_else(not_found)?;
    // Taking it back is always allowed; casting needs a public review.
    if value == 0 {
        set_vote(db, REVIEW_VOTE, me, review, 0).await?;
        return Ok(cleared());
    }
    if !found.shown {
        return Err(not_found());
    }
    if found.own || found.of_own_school {
        return Err(forbidden(code!("forbidden")));
    }
    let counts = gate(db, me).await?;
    if !set_vote(db, REVIEW_VOTE, me, review, value).await? {
        return Err(not_found());
    }
    counted(db, me, value, counts).await
}

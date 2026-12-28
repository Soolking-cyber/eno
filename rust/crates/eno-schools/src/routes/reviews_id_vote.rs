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
use eno_db::{Db, DbTime, sqlx};
use eno_guard::{Limit, code, exports};
use eno_session::admin::Profile;
use serde_json::Value;
use uuid::Uuid;

use super::id_vote::{
    Auth, Door, Failure, RowId, body_of, cleared, counted, finish, forbidden, gate, not_found,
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
    finish(&cx.db, async move { cast(&db, &me, &id, value).await }).await
}

#[derive(sqlx::FromRow)]
struct Review {
    writer: Uuid,
    status: String,
    school: String,
    owner: Option<Uuid>,
}

async fn cast(db: &Db, me: &Profile, review: &str, value: i32) -> Result<Value, Failure> {
    let found: Option<Review> = sqlx::query_as(
        r#"select r."profileId" as writer, r.status, s.status as school, o."ownerId" as owner from "SchoolReview" r
 join "School" s on s.id = r."schoolId" left join "Seller" o on o.id = s."sellerId" where r.id = $1"#,
    )
    .bind(review)
    .fetch_optional(db)
    .await?;
    let found = found.ok_or_else(not_found)?;
    // Taking it back is always allowed; casting needs a public review.
    if value == 0 {
        sqlx::query(r#"delete from "SchoolReviewVote" where "reviewId" = $1 and "profileId" = $2"#)
            .bind(review)
            .bind(me.id)
            .execute(db.one_write())
            .await?;
        return Ok(cleared());
    }
    if found.status != "published" || found.school != "active" {
        return Err(not_found());
    }
    if found.writer == me.id || found.owner == Some(me.id) {
        return Err(forbidden(code!("forbidden")));
    }
    let counts = gate(db, me).await?;
    sqlx::query(
        r#"insert into "SchoolReviewVote" ("reviewId", "profileId", value, "createdAt", "updatedAt") values ($1, $2, $3, $4, $4)
 on conflict ("reviewId", "profileId") do update set value = excluded.value, "updatedAt" = excluded."updatedAt""#,
    )
    .bind(review)
    .bind(me.id)
    .bind(value)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    counted(db, me, value, counts).await
}

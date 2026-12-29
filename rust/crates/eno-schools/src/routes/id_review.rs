//! `src/app/api/schools/[id]/review/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! The caller's own review of one school: read it for the form, write or edit it, take it back (the row is deleted).
//!
//! ⛔ Every write waits for a moderator: that is the legal safeguard, so nothing a teacher writes is public before one approved it.
//! ⛔ Pay goes out to its author alone.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    publish_guard::{PublishBlockCode, assert_clean_texts},
    schools_constants::{
        BAD_TAGS, EMPLOYMENTS, GOOD_TAGS, HCMC_AREAS, REVIEW_ADVICE_MAX, REVIEW_TEXT_MAX,
        REVIEW_TEXT_MIN, ROLES, TENURES,
    },
};
use eno_core::cx::{Cx, Error};
use eno_db::{DbTime, cuid, sqlx};
use eno_fetch::{Bounds, Fetch};
use eno_guard::{ErrorCode, Json, Limit, code, exports};
use eno_session::admin::Own;
use js_compat::{number::round, value::to_number};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::id_vote::{
    Auth, Door, Failure, Fields, RowId, body_of, finish, forbidden, gate, not_found, refresh,
    refused,
};
use crate::{
    logic::{PayPeriod, pay_in_band, screen_review_text, to_vnd},
    queries::has_teacher_profile,
};

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-review",
    max: 10,
    window_sec: 3600,
    strict: true,
};
/// The same budget; taking a review back does not wait for a limiter that is down.
pub(super) const LIMIT_DELETE: Limit = Limit {
    strict: false,
    ..LIMIT
};
pub(super) const RATES: &str = "https://open.er-api.com/v6/latest/VND";
/// Five seconds for everything; the answer is about 3 KB.
const RATES_BOUNDS: Bounds = Bounds::new(Duration::from_secs(5), 1 << 20);

/// `assertCleanTexts`, with the code it refuses with.
pub(super) type Screen = fn(&[Option<&str>]) -> Option<ErrorCode>;

#[derive(Clone)]
pub(super) struct Rules {
    pub screen: Screen,
    /// Where the rate of the dollar is asked.
    pub rates: Arc<str>,
}

pub(super) fn screen(texts: &[Option<&str>]) -> Option<ErrorCode> {
    let blocked = assert_clean_texts(texts).err()?;
    Some(match blocked.code {
        PublishBlockCode::BannedWords => code!("banned_words"),
        _ => code!("contact_in_text"),
    })
}

pub fn routes() -> Router<Cx> {
    routes_with(Rules {
        screen,
        rates: RATES.into(),
    })
}

/// The GET alone: a review is written and taken back by Next.
pub fn reads() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = get(&cx, &door, &id).await;
        door.answer(answer)
    };
    Router::new().route("/api/schools/{id}/review", exports().get(get).done())
}

pub(super) fn routes_with(rules: Rules) -> Router<Cx> {
    let auth = Auth::default();
    let (for_post, for_delete) = (auth.clone(), auth.clone());
    let get = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = get(&cx, &door, &id).await;
        door.answer(answer)
    };
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &for_post, &request);
        let answer = post(&cx, &door, rules, id, request).await;
        door.answer(answer)
    };
    let delete = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &for_delete, &request);
        let answer = delete(&cx, &door, id).await;
        door.answer(answer)
    };
    let route = exports().get(get).post(post).delete(delete).done();
    Router::new().route("/api/schools/{id}/review", route)
}

/// What a writer sees of the own review.
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct Mine {
    id: String,
    current: bool,
    tenure: String,
    left_year: Option<i32>,
    show_left_year: bool,
    role: String,
    employment: String,
    district: Option<String>,
    pros: String,
    cons: String,
    advice: Option<String>,
    good_tags: Vec<String>,
    bad_tags: Vec<String>,
    pay_amount: Option<i32>,
    pay_currency: Option<String>,
    pay_period: Option<String>,
    status: String,
    reject_reason: Option<String>,
    updated_at: DbTime,
}

/// The columns of [`Mine`].
macro_rules! mine {
    () => {
        r#"id, "current", tenure, "leftYear", "showLeftYear", role, employment, district, pros, cons, advice,
 coalesce("goodTags", '{}') as "goodTags", coalesce("badTags", '{}') as "badTags", "payAmount", "payCurrency", "payPeriod", status,
 "rejectReason", "updatedAt""#
    };
}

async fn get(cx: &Cx, door: &Door, school: &str) -> Result<Response, Failure> {
    let me = door.member(None).await?;
    let review: Option<Mine> = sqlx::query_as(
        r#"SELECT id, "current", tenure, "leftYear", "showLeftYear", role, employment, district, pros, cons, advice, "goodTags", "badTags",
                  "payAmount", "payCurrency", "payPeriod", status, "rejectReason", "updatedAt"
             FROM public.own_school_review($1, $2, $3)"#,
    )
    .bind(me.id)
    .bind(me.session)
    .bind(school)
    .fetch_optional(&cx.db)
    .await?;
    let review = review.filter(|review| review.status != "removed");
    // Without a teacher profile the form offers to make one, instead of a save that would be refused.
    let teacher = has_teacher_profile(&cx.db, me.id).await?;
    Ok(Json(json!({ "review": review, "teacher": teacher })).into_response())
}

// ── POST ──

struct Pay {
    amount: f64,
    currency: &'static str,
    period: &'static str,
}

pub(super) struct Sent {
    current: bool,
    tenure: &'static str,
    left_year: Option<i32>,
    show_left_year: bool,
    role: &'static str,
    employment: &'static str,
    district: Option<&'static str>,
    pros: String,
    cons: String,
    advice: Option<String>,
    good_tags: Vec<&'static str>,
    bad_tags: Vec<&'static str>,
    pay: Option<Pay>,
}

impl Sent {
    pub(super) fn parse(f: &Fields<'_>) -> Option<Self> {
        f.yes("confirm")?;
        Some(Self {
            current: f.boolean("current")?,
            tenure: f.one_of("tenure", &TENURES)?,
            left_year: f.nullish("leftYear", left_year)?,
            show_left_year: f.optional("showLeftYear", |f| f.boolean("showLeftYear"))?
                == Some(true),
            role: f.one_of("role", &ROLES)?,
            employment: f.one_of("employment", &EMPLOYMENTS)?,
            district: f.nullish("district", |f| f.one_of("district", &HCMC_AREAS))?,
            pros: f.text("pros", REVIEW_TEXT_MIN, REVIEW_TEXT_MAX)?,
            cons: f.text("cons", REVIEW_TEXT_MIN, REVIEW_TEXT_MAX)?,
            advice: f
                .nullish("advice", |f| f.text("advice", 0, REVIEW_ADVICE_MAX))?
                .filter(|advice| !advice.is_empty()),
            good_tags: f
                .optional("goodTags", |f| tags(f.get("goodTags")?, &GOOD_TAGS))?
                .unwrap_or_default(),
            bad_tags: f
                .optional("badTags", |f| tags(f.get("badTags")?, &BAD_TAGS))?
                .unwrap_or_default(),
            pay: f.nullish("pay", |f| pay(&Fields(f.get("pay")?.as_object()?)))?,
        })
    }
}

/// From 1990 to this year, asked anew each time: a process started in December takes January's year.
fn left_year(f: &Fields<'_>) -> Option<i32> {
    let year = f.get("leftYear")?.as_f64()?;
    (1990..=DbTime::now().as_utc().year()).find(|y| f64::from(*y) == year)
}

/// At most as many entries as there are tags, repeated ones counted; then each once, in the order they came.
fn tags(value: &Value, known: &[&'static str]) -> Option<Vec<&'static str>> {
    let list = value.as_array().filter(|list| list.len() <= known.len())?;
    let mut tags = Vec::new();
    for tag in list {
        let tag = known.iter().copied().find(|k| tag == k)?;
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    Some(tags)
}

fn pay(f: &Fields<'_>) -> Option<Pay> {
    let amount = f.get("amount")?.as_f64()?;
    Some(Pay {
        amount: (amount > 0.0 && amount <= 1e9).then_some(amount)?,
        currency: f.one_of("currency", &["VND", "USD"])?,
        period: f.one_of("period", &["hour", "month"])?,
    })
}

/// VND for one dollar, asked now. None: the service gave no rate.
///
/// Live by design: a kept error would refuse every dollar amount for hours, and dollar pay is rare.
pub(super) async fn vnd_per_usd(fetch: &Fetch, url: &str) -> Option<f64> {
    let answer = fetch.get(url, None, RATES_BOUNDS).await.ok()?;
    if !answer.ok() {
        return None;
    }
    let answer = answer.json().await.ok()?;
    if answer.get("result").and_then(Value::as_str) != Some("success") {
        return None;
    }
    let usd = to_number(answer.get("rates").and_then(|rates| rates.get("USD")));
    (usd.is_finite() && usd > 0.0)
        .then(|| round(1.0 / usd))
        .filter(|rate| *rate != 0.0)
}

/// Pay as it is stored: whole units, and the đồng amount made from the rounded one, as the table's check wants it.
struct Paid {
    amount: i32,
    currency: &'static str,
    period: &'static str,
    vnd: i32,
    rate: Option<f64>,
}

async fn paid(cx: &Cx, url: &str, pay: &Pay) -> Result<Paid, Failure> {
    let rate = if pay.currency == "USD" {
        let rate = vnd_per_usd(&cx.fetch, url).await;
        Some(rate.ok_or_else(|| refused(code!("fx_unavailable"), StatusCode::SERVICE_UNAVAILABLE))?)
    } else {
        None
    };
    let period = match pay.period {
        "hour" => PayPeriod::Hour,
        _ => PayPeriod::Month,
    };
    let amount = round(pay.amount);
    let vnd = to_vnd(amount, pay.currency, rate).filter(|vnd| pay_in_band(*vnd, period));
    let vnd =
        vnd.ok_or_else(|| refused(code!("pay_out_of_range"), StatusCode::UNPROCESSABLE_ENTITY))?;
    Ok(Paid {
        // Whole numbers of at most a thousand million.
        amount: amount as i32,
        currency: pay.currency,
        period: pay.period,
        vnd: vnd as i32,
        rate,
    })
}

async fn post(
    cx: &Cx,
    door: &Door,
    rules: Rules,
    id: String,
    request: Request,
) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?;
    let sent = body_of(request, Sent::parse).await?;
    let own = cx.clone();
    finish(
        &cx.db,
        async move { write(&own, &rules, me, id, sent).await },
    )
    .await
}

async fn write(
    cx: &Cx,
    rules: &Rules,
    me: Own,
    school: String,
    sent: Sent,
) -> Result<Value, Failure> {
    let db = &cx.db;
    let found: Option<Option<Uuid>> = sqlx::query_scalar(
        r#"select o."ownerId" from "School" s left join "Seller" o on o.id = s."sellerId" where s.id = $1 and s.status = 'active'"#,
    )
    .bind(&school)
    .fetch_optional(db)
    .await?;
    let owner = found.ok_or_else(not_found)?;
    let counts = gate(db, me).await?;
    if owner == Some(me.id) {
        return Err(forbidden(code!("forbidden")));
    }
    let texts = [
        Some(sent.pros.as_str()),
        Some(sent.cons.as_str()),
        sent.advice.as_deref(),
    ];
    // Links first: the contact screen catches them too, but its message would not say what to change.
    let flags = screen_review_text(&texts)
        .map_err(|_| refused(code!("links_not_allowed"), StatusCode::UNPROCESSABLE_ENTITY))?;
    if let Some(code) = (rules.screen)(&texts) {
        return Err(refused(code, StatusCode::UNPROCESSABLE_ENTITY));
    }
    let paid = match &sent.pay {
        Some(pay) => Some(paid(cx, &rules.rates, pay).await?),
        None => None,
    };
    let me = me.id;
    let before: bool = sqlx::query_scalar(
        r#"select exists (select 1 from "SchoolReview" where "schoolId" = $1 and "profileId" = $2)"#,
    )
    .bind(&school)
    .bind(me)
    .fetch_one(db)
    .await?;
    let in_school = school.clone();
    // The new text and the reset of its helpful votes land together or not at all.
    let review = db
        .transaction(move |tx| {
            Box::pin(async move {
                let now = DbTime::now();
                let paid = paid.as_ref();
                let saved: Mine = sqlx::query_as(SAVE)
                    .bind(cuid())
                    .bind(in_school)
                    .bind(me)
                    .bind(sent.current)
                    .bind(sent.tenure)
                    .bind(sent.left_year.filter(|_| !sent.current))
                    .bind(sent.show_left_year && !sent.current)
                    .bind(sent.role)
                    .bind(sent.employment)
                    .bind(sent.district)
                    .bind(sent.pros)
                    .bind(sent.cons)
                    .bind(sent.advice)
                    .bind(sent.good_tags)
                    .bind(sent.bad_tags)
                    .bind(paid.map(|p| p.amount))
                    .bind(paid.map(|p| p.currency))
                    .bind(paid.map(|p| p.period))
                    .bind(paid.map(|p| p.vnd))
                    .bind(paid.and_then(|p| p.rate))
                    .bind(paid.and_then(|p| p.rate).map(|_| now))
                    .bind(flags)
                    .bind(now)
                    .fetch_one(&mut **tx)
                    .await?;
                // ⛔ They judged the old text.
                if before {
                    sqlx::query(r#"delete from "SchoolReviewVote" where "reviewId" = $1"#)
                        .bind(&saved.id)
                        .execute(&mut **tx)
                        .await?;
                }
                Ok::<_, Failure>(saved)
            })
        })
        .await?;
    // The old text leaves the cached page now. After any earlier review, not only a public one: a moderator may have approved it meanwhile.
    if before {
        let slug: Option<String> = sqlx::query_scalar(r#"select slug from "School" where id = $1"#)
            .bind(&school)
            .fetch_optional(db)
            .await?;
        if let Some(slug) = slug {
            refresh(cx, &slug).await;
        }
    }
    Ok(json!({ "ok": true, "review": review, "countsNow": counts.counts_now }))
}

/// Edits included, a review goes back to the moderators, and what they or the school said about the old text goes.
const SAVE: &str = concat!(
    r#"insert into "SchoolReview" (id, "schoolId", "profileId", "current", tenure, "leftYear", "showLeftYear", role, employment, district,
 pros, cons, advice, "goodTags", "badTags", "payAmount", "payCurrency", "payPeriod", "payVnd", "fxRate", "fxDate", flags, status,
 "submittedAt", "createdAt", "updatedAt")
 values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, 'pending', $23, $23, $23)
 on conflict ("schoolId", "profileId") do update set "current" = excluded."current", tenure = excluded.tenure,
 "leftYear" = excluded."leftYear", "showLeftYear" = excluded."showLeftYear", role = excluded.role, employment = excluded.employment,
 district = excluded.district, pros = excluded.pros, cons = excluded.cons, advice = excluded.advice, "goodTags" = excluded."goodTags",
 "badTags" = excluded."badTags", "payAmount" = excluded."payAmount", "payCurrency" = excluded."payCurrency",
 "payPeriod" = excluded."payPeriod", "payVnd" = excluded."payVnd", "fxRate" = excluded."fxRate", "fxDate" = excluded."fxDate",
 flags = excluded.flags, status = excluded.status, "moderatedAt" = null, "moderatedBy" = null, "rejectReason" = null,
 "submittedAt" = excluded."submittedAt", "replyText" = null, "replyAt" = null, "updatedAt" = excluded."updatedAt"
 returning "#,
    mine!()
);

// ── DELETE ──

async fn delete(cx: &Cx, door: &Door, school: String) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT_DELETE)).await?.id;
    let own = cx.clone();
    finish(&cx.db, async move { remove(&own, me, &school).await }).await
}

async fn remove(cx: &Cx, me: Uuid, school: &str) -> Result<Value, Failure> {
    let found: Option<(String, String)> = sqlx::query_as(
        r#"select r.id, s.slug from "SchoolReview" r join "School" s on s.id = r."schoolId" where r."schoolId" = $1 and r."profileId" = $2"#,
    )
    .bind(school)
    .bind(me)
    .fetch_optional(&cx.db)
    .await?;
    let (review, slug) = found.ok_or_else(not_found)?;
    let gone = sqlx::query(r#"delete from "SchoolReview" where id = $1"#)
        .bind(review)
        .execute(cx.db.one_write())
        .await?;
    // Taken back twice at once: the second is an error, as in TypeScript.
    if gone.rows_affected() == 0 {
        return Err(Error::Other("the review went away meanwhile".to_owned()).into());
    }
    refresh(cx, &slug).await;
    Ok(json!({ "ok": true }))
}

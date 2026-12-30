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
use eno_core::cx::Cx;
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

/// `to_next` hands a write on whose session must be refreshed.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let rules = Rules {
        screen,
        rates: RATES.into(),
    };
    routes_with(rules, to_next)
}

pub(super) fn routes_with(rules: Rules, to_next: fn() -> Response) -> Router<Cx> {
    let auth = Auth::default();
    let (for_post, for_delete) = (auth.clone(), auth.clone());
    let get = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = get(&cx, &door, &id).await;
        door.answer(answer)
    };
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &for_post, &request);
        if door.ends_soon() {
            return to_next();
        }
        let answer = post(&cx, &door, rules, id, request).await;
        door.answer(answer)
    };
    let delete = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &for_delete, &request);
        if door.ends_soon() {
            return to_next();
        }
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
    let paid = paid.as_ref();
    let said = json!({
        "current": sent.current,
        "tenure": sent.tenure,
        "leftYear": sent.left_year.filter(|_| !sent.current),
        "showLeftYear": sent.show_left_year && !sent.current,
        "role": sent.role,
        "employment": sent.employment,
        "district": sent.district,
        "pros": sent.pros,
        "cons": sent.cons,
        "advice": sent.advice,
        "goodTags": sent.good_tags,
        "badTags": sent.bad_tags,
        "payAmount": paid.map(|p| p.amount),
        "payCurrency": paid.map(|p| p.currency),
        "payPeriod": paid.map(|p| p.period),
        "payVnd": paid.map(|p| p.vnd),
        "fxRate": paid.and_then(|p| p.rate),
        "flags": flags,
    });
    // The new text and the reset of its helpful votes land together or not at all.
    let saved: Option<Saved> = sqlx::query_as(
        r#"SELECT again, slug, id, "current", tenure, "leftYear", "showLeftYear", role, employment, district, pros, cons, advice, "goodTags",
                  "badTags", "payAmount", "payCurrency", "payPeriod", status, "rejectReason", "updatedAt"
             FROM public.own_school_review_save($1, $2, $3, $4, $5)"#,
    )
    .bind(me.id)
    .bind(me.session)
    .bind(cuid())
    .bind(&school)
    .bind(said)
    .fetch_optional(db.one_write())
    .await?;
    // The school was closed, or the account lost its standing, since it was asked above.
    let saved = saved.ok_or_else(not_found)?;
    // The old text leaves the cached page now. After any earlier review, not only a public one: a moderator may have approved it meanwhile.
    if saved.again {
        refresh(cx, &saved.slug).await;
    }
    Ok(json!({ "ok": true, "review": saved.review, "countsNow": counts.counts_now }))
}

#[derive(sqlx::FromRow)]
struct Saved {
    again: bool,
    slug: String,
    #[sqlx(flatten)]
    review: Mine,
}

// ── DELETE ──

async fn delete(cx: &Cx, door: &Door, school: String) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT_DELETE)).await?;
    let own = cx.clone();
    finish(&cx.db, async move { remove(&own, me, &school).await }).await
}

async fn remove(cx: &Cx, me: Own, school: &str) -> Result<Value, Failure> {
    let slug: Option<String> =
        sqlx::query_scalar("SELECT public.own_school_review_drop($1, $2, $3)")
            .bind(me.id)
            .bind(me.session)
            .bind(school)
            .fetch_one(cx.db.one_write())
            .await?;
    refresh(cx, &slug.ok_or_else(not_found)?).await;
    Ok(json!({ "ok": true }))
}

//! `src/app/api/admin/schools/route.ts`; unit `area:admin-schools#1`, note `area-admin-schools-1.md`.
//!
//! `POST {action, …}`: moderation for `/schools`. Reviews (approve, reject, reply), reports, hiding a school, proofs of employment
//! (verify, reject, revoke), suggested schools (add, duplicate, reject) and closing a year of the awards. Admins only. Every change of
//! what a page shows refreshes that page after the commit.
//!
//! ⛔ `seenUpdatedAt` is the version the moderator read: a write lands only on that version, so nobody publishes, rejects or answers a
//! text they did not see.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::schools_constants::{PURGE_AFTER_DAYS, REVIEWS_NEED_PROOF, SchoolKind};
use eno_bridge::{Pattern, Purge};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbErrorKind, DbTime, Tx, cuid, sqlx};
use eno_guard::{ApiError, ClientIp, ErrorCode, Json, code, exports, read_bytes};
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::text::trim;
use serde_json::{Map, Value, json};
use time::{Date, Month, PrimitiveDateTime, Time};
use uuid::Uuid;

use crate::{
    awards::{FinaliseResult, finalise_awards},
    employment::{Claim, claim_proof_key},
    suggest::{CheckedSuggestion, SuggestionInput, SuggestionRefusal, check_suggestion},
};

const PATH: &str = "/api/admin/schools";
/// `route()`'s cap on a JSON body.
const MAX_BODY: usize = 64 * 1024;
/// `Number.MAX_SAFE_INTEGER`: what zod's `int()` allows.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;
/// `checkSuggestion`: [`check_suggestion`] on the site.
type Check = fn(&SuggestionInput<'_>) -> Result<CheckedSuggestion, SuggestionRefusal>;

#[derive(Clone, Copy)]
struct Rules {
    check: Check,
    /// `REVIEWS_NEED_PROOF`.
    proofs: bool,
    /// The clock the awards are closed by.
    now: fn() -> DbTime,
}

pub fn routes() -> Router<Cx> {
    routes_with(Rules {
        check: check_suggestion,
        proofs: REVIEWS_NEED_PROOF,
        now: DbTime::now,
    })
}

fn routes_with(rules: Rules) -> Router<Cx> {
    let auth = Auth::default();
    let post =
        async move |State(cx): State<Cx>, request: Request| post(cx, &auth, rules, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

async fn post(cx: Cx, auth: &Auth, rules: Rules, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&"no sign-in with these settings");
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    // Asked before the body is read.
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => handle(cx, rules, admin, request).await,
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn handle(cx: Cx, rules: Rules, admin: String, request: Request) -> Response {
    let bytes = match read_bytes(request, MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(fault) => return fault.or(code!("bad_request")).into_response(),
    };
    let Some(action) = js_compat::json::parse_bytes(&bytes)
        .ok()
        .and_then(|body| Action::parse(&body))
    else {
        return ApiError::bad_request().into_response();
    };
    let db = cx.db.clone();
    // To the end even if the visitor leaves: a write and the refresh of its pages belong together.
    let done = db
        .run_to_end(async move { act(&cx, rules, admin, action).await })
        .await;
    match done {
        Ok(body) => Json(body).into_response(),
        Err(Fault::Refused(code, status)) => ApiError::new(code, status).into_response(),
        Err(Fault::Db(error)) => unhandled(&error),
        Err(Fault::Other(error)) => unhandled(&error),
    }
}

fn unhandled(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = PATH, method = "POST", "a request failed");
    ApiError::internal().into_response()
}

#[derive(Debug)]
enum Fault {
    Refused(ErrorCode, StatusCode),
    Db(DbError),
    Other(Error),
}

impl From<DbError> for Fault {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Fault {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

impl Fault {
    fn is_unique_violation(&self) -> bool {
        matches!(self, Self::Db(error) if error.kind() == DbErrorKind::UniqueViolation)
    }
}

const fn not_found() -> Fault {
    Fault::Refused(code!("not_found"), StatusCode::NOT_FOUND)
}

const fn conflict(code: ErrorCode) -> Fault {
    Fault::Refused(code, StatusCode::CONFLICT)
}

const fn refused(code: ErrorCode) -> Fault {
    Fault::Refused(code, StatusCode::BAD_REQUEST)
}

/// The body, as zod leaves it: strings trimmed where the schema trims, unknown keys dropped.
#[derive(Debug, PartialEq)]
enum Action {
    Approve {
        review_id: String,
        seen: DbTime,
    },
    Reject {
        review_id: String,
        reason: String,
        seen: DbTime,
    },
    Reply {
        review_id: String,
        text: String,
        seen: DbTime,
    },
    Resolve {
        report_id: String,
        status: &'static str,
    },
    SchoolStatus {
        school_id: String,
        status: &'static str,
    },
    ProofVerify {
        proof_id: String,
        seen: DbTime,
    },
    ProofReject {
        proof_id: String,
        reason: String,
        seen: DbTime,
    },
    ProofRevoke {
        proof_id: String,
        reason: String,
    },
    SuggestionAdd {
        suggestion_id: String,
        name: String,
        kind: &'static str,
        website: Option<String>,
        districts: Vec<String>,
    },
    SuggestionDuplicate {
        suggestion_id: String,
        school_slug: String,
    },
    SuggestionReject {
        suggestion_id: String,
        reason: String,
    },
    AwardsFinalise {
        year: f64,
    },
}

/// What zod 4 counts for `min` and `max`: code points, not the UTF-16 units of `length`.
fn length(text: &str) -> usize {
    text.chars().count()
}

/// The fields of the body.
struct Fields<'a>(&'a Map<String, Value>);

impl<'a> Fields<'a> {
    fn string(&self, key: &str) -> Option<&'a str> {
        self.0.get(key)?.as_str()
    }

    /// `z.string().max(40)`. No row has a NUL in its key and Postgres refuses the question, so such an id is
    /// answered as one that names nothing.
    fn id(&self, key: &str) -> Option<String> {
        let id = self.string(key).filter(|id| length(id) <= 40)?;
        Some(named(id))
    }

    /// `z.string().trim().min(min).max(max)`. A NUL cannot be stored, so it is a bad body.
    fn text(&self, key: &str, min: usize, max: usize) -> Option<String> {
        let text = trim(self.string(key)?);
        ((min..=max).contains(&length(text)) && !text.contains('\0')).then(|| text.to_owned())
    }

    fn reason(&self) -> Option<String> {
        self.text("reason", 3, 500)
    }

    fn one_of(&self, key: &str, values: &[&'static str]) -> Option<&'static str> {
        let given = self.string(key)?;
        values.iter().copied().find(|value| *value == given)
    }

    fn seen(&self) -> Option<DbTime> {
        date_time(self.string("seenUpdatedAt")?)
    }
}

fn named(id: &str) -> String {
    if id.contains('\0') {
        String::new()
    } else {
        id.to_owned()
    }
}

impl Action {
    fn parse(body: &Value) -> Option<Self> {
        let f = Fields(body.as_object()?);
        Some(match f.string("action")? {
            "approve" => Self::Approve {
                review_id: f.id("reviewId")?,
                seen: f.seen()?,
            },
            "reject" => Self::Reject {
                review_id: f.id("reviewId")?,
                reason: f.reason()?,
                seen: f.seen()?,
            },
            "reply" => Self::Reply {
                review_id: f.id("reviewId")?,
                text: f.text("text", 0, 2000)?,
                seen: f.seen()?,
            },
            "resolve" => Self::Resolve {
                report_id: f.id("reportId")?,
                status: f.one_of("status", &["resolved", "dismissed"])?,
            },
            "school_status" => Self::SchoolStatus {
                school_id: f.id("schoolId")?,
                status: f.one_of("status", &["active", "hidden"])?,
            },
            "proof_verify" => Self::ProofVerify {
                proof_id: f.id("proofId")?,
                seen: f.seen()?,
            },
            "proof_reject" => Self::ProofReject {
                proof_id: f.id("proofId")?,
                reason: f.reason()?,
                seen: f.seen()?,
            },
            "proof_revoke" => Self::ProofRevoke {
                proof_id: f.id("proofId")?,
                reason: f.reason()?,
            },
            "suggestion_add" => Self::SuggestionAdd {
                suggestion_id: f.id("suggestionId")?,
                name: f.text("name", 2, 120)?,
                kind: SchoolKind::parse(f.string("kind")?)?.as_str(),
                // `.nullish()`: absent and null are the same.
                website: match f.0.get("website") {
                    None | Some(Value::Null) => None,
                    // A NUL here is not one any more once it is an address.
                    Some(_) => Some(f.text_or_nul("website", 0, 300)?),
                },
                districts: districts(f.0.get("districts")?)?,
            },
            "suggestion_duplicate" => Self::SuggestionDuplicate {
                suggestion_id: f.id("suggestionId")?,
                school_slug: named(&f.text_or_nul("schoolSlug", 1, 80)?),
            },
            "suggestion_reject" => Self::SuggestionReject {
                suggestion_id: f.id("suggestionId")?,
                reason: f.reason()?,
            },
            "awards_finalise" => Self::AwardsFinalise {
                year: f
                    .0
                    .get("year")?
                    .as_f64()
                    .filter(|year| year.fract() == 0.0 && year.abs() <= MAX_SAFE_INTEGER)?,
            },
            _ => return None,
        })
    }
}

impl Fields<'_> {
    /// [`Fields::text`] where a NUL is not refused: a key that is only looked up ([`named`]), and an address.
    fn text_or_nul(&self, key: &str, min: usize, max: usize) -> Option<String> {
        let text = trim(self.string(key)?);
        (min..=max).contains(&length(text)).then(|| text.to_owned())
    }
}

/// `z.array(z.string().max(60)).max(30)`.
fn districts(value: &Value) -> Option<Vec<String>> {
    let list = value.as_array().filter(|list| list.len() <= 30)?;
    list.iter()
        .map(|district| {
            let district = district.as_str().filter(|d| length(d) <= 60)?;
            Some(district.to_owned())
        })
        .collect()
}

/// `z.string().datetime()` and then `new Date()`: `YYYY-MM-DDTHH:MM:SS(.digits)?Z` with a date of the calendar. Digits past
/// the milliseconds are dropped.
fn date_time(text: &str) -> Option<DbTime> {
    let bytes = text.strip_suffix('Z')?.as_bytes();
    let (head, fraction) = bytes.split_at_checked(19)?;
    let shaped = head.iter().enumerate().all(|(at, b)| match at {
        4 | 7 => *b == b'-',
        10 => *b == b'T',
        13 | 16 => *b == b':',
        _ => b.is_ascii_digit(),
    });
    let fraction = match fraction {
        [] => &[][..],
        [b'.', digits @ ..] if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) => {
            digits
        }
        _ => return None,
    };
    if !shaped {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<u16> {
        let digits = head.get(from..to)?;
        Some(digits.iter().fold(0, |n, d| n * 10 + u16::from(d - b'0')))
    };
    let small = |from| u8::try_from(number(from, from + 2)?).ok();
    let millis = (0..3).fold(0_u16, |n, at| {
        n * 10 + fraction.get(at).map_or(0, |d| u16::from(d - b'0'))
    });
    let month = Month::try_from(small(5)?).ok()?;
    let date = Date::from_calendar_date(i32::from(number(0, 4)?), month, small(8)?).ok()?;
    let time = Time::from_hms_milli(small(11)?, small(14)?, small(17)?, millis).ok()?;
    Some(PrimitiveDateTime::new(date, time).into())
}

/// `purge(slug)`: the list and the school's page.
fn school_pages(pages: &mut Purge, slug: &str) {
    pages.path("/schools");
    pages.path(&format!("/schools/{slug}"));
}

fn ok() -> Value {
    json!({ "ok": true })
}

async fn refresh(cx: &Cx, slug: &str) {
    let mut pages = Purge::default();
    school_pages(&mut pages, slug);
    cx.bridge.refresh(&cx.db, pages).await;
}

async fn act(cx: &Cx, rules: Rules, admin: String, action: Action) -> Result<Value, Fault> {
    let db = &cx.db;
    match action {
        Action::Approve { review_id, seen } => {
            let slug = decide(db, rules.proofs, &admin, &review_id, seen, None).await?;
            refresh(cx, &slug).await;
        }
        Action::Reject {
            review_id,
            reason,
            seen,
        } => {
            let slug = decide(db, rules.proofs, &admin, &review_id, seen, Some(reason)).await?;
            refresh(cx, &slug).await;
        }
        Action::Reply {
            review_id,
            text,
            seen,
        } => {
            let slug = reply(db, &review_id, &text, seen).await?;
            refresh(cx, &slug).await;
        }
        Action::Resolve { report_id, status } => resolve(db, &admin, &report_id, status).await?,
        Action::SchoolStatus { school_id, status } => {
            let slug = school_status(db, &school_id, status).await?;
            let mut pages = Purge::default();
            school_pages(&mut pages, &slug);
            // The awards pages name and link schools too.
            pages.pattern(Pattern::SchoolAwards);
            cx.bridge.refresh(db, pages).await;
        }
        Action::ProofVerify { proof_id, seen } => {
            let slug = decide_proof(db, &admin, &proof_id, seen, None).await?;
            refresh(cx, &slug).await;
        }
        Action::ProofReject {
            proof_id,
            reason,
            seen,
        } => {
            let slug = decide_proof(db, &admin, &proof_id, seen, Some(reason)).await?;
            refresh(cx, &slug).await;
        }
        Action::ProofRevoke { proof_id, reason } => {
            let mut pages = Purge::default();
            for slug in revoke(db, admin, &proof_id, reason).await? {
                school_pages(&mut pages, &slug);
            }
            cx.bridge.refresh(db, pages).await;
        }
        Action::SuggestionAdd {
            suggestion_id,
            name,
            kind,
            website,
            districts,
        } => {
            // The row passes the importer's own validation, before anything is read.
            let checked = (rules.check)(&SuggestionInput {
                name: &name,
                kind,
                website: website.as_deref(),
                districts: Some(&districts),
                note: Some(""),
            })
            .map_err(suggestion_refused)?;
            let slug = add_school(db, admin, suggestion_id, &checked.row).await?;
            refresh(cx, &slug).await;
            return Ok(json!({ "ok": true, "slug": slug }));
        }
        Action::SuggestionDuplicate {
            suggestion_id,
            school_slug,
        } => duplicate(db, admin, suggestion_id, &school_slug).await?,
        Action::SuggestionReject {
            suggestion_id,
            reason,
        } => reject_suggestion(db, &admin, &suggestion_id, &reason).await?,
        Action::AwardsFinalise { year } => {
            let closed = finalise_awards(cx, year, &admin, (rules.now)()).await?;
            let (already, places, slugs) = match closed {
                FinaliseResult::Closed {
                    already,
                    places,
                    slugs,
                } => (already, places, slugs),
                FinaliseResult::YearOpen => return Err(conflict(code!("award_year_open"))),
                FinaliseResult::ReviewsPending { .. } => {
                    return Err(conflict(code!("award_reviews_pending")));
                }
                FinaliseResult::YearInvalid => return Err(refused(code!("award_year_invalid"))),
            };
            let mut pages = Purge::default();
            pages.path("/schools");
            pages.pattern(Pattern::SchoolAwards);
            for slug in &slugs {
                pages.path(&format!("/schools/{slug}"));
            }
            cx.bridge.refresh(db, pages).await;
            return Ok(json!({ "ok": true, "already": already, "places": places }));
        }
    }
    Ok(ok())
}

fn suggestion_refused(refusal: SuggestionRefusal) -> Fault {
    refused(match refusal {
        SuggestionRefusal::WebsiteInvalid => code!("website_invalid"),
        SuggestionRefusal::DistrictInvalid => code!("district_invalid"),
        SuggestionRefusal::ContactInText => code!("contact_in_text"),
        SuggestionRefusal::BannedWords => code!("banned_words"),
        SuggestionRefusal::SchoolNameInvalid => code!("school_name_invalid"),
    })
}

/// Approve (`reason` is `None`) or reject a review, at the version the moderator saw. Answers the school's slug.
async fn decide(
    db: &Db,
    proofs: bool,
    admin: &str,
    review_id: &str,
    seen: DbTime,
    reason: Option<String>,
) -> Result<String, Fault> {
    let review: Option<(String, Uuid, String, String)> = sqlx::query_as(
        r#"select r.status, r."profileId", r."schoolId", s.slug from "SchoolReview" r
 join "School" s on s.id = r."schoolId" where r.id = $1"#,
    )
    .bind(review_id)
    .fetch_optional(db)
    .await?;
    let Some((status, profile, school, slug)) = review.filter(|review| review.0 != "removed")
    else {
        return Err(not_found());
    };
    // Approve only what is waiting; reject (or unpublish) only what is waiting or live.
    let approve = reason.is_none();
    let (to, from): (_, &[&str]) = if approve {
        ("published", &["pending"])
    } else {
        ("rejected", &["pending", "published"])
    };
    let write = sqlx::query(
        r#"update "SchoolReview" set status = $4, "moderatedAt" = $5, "moderatedBy" = $6, "rejectReason" = $7, "updatedAt" = $5
 where id = $1 and status = any($2) and "updatedAt" = $3"#,
    )
    .bind(review_id.to_owned())
    .bind(from.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
    .bind(seen)
    .bind(to)
    .bind(DbTime::now())
    .bind(admin.to_owned())
    .bind(reason);
    // Approve only with a verified proof of employment, read under a row lock in the same transaction as the write.
    let done = if approve && proofs {
        db.transaction(move |tx| {
            Box::pin(async move {
                let proof: Option<String> = sqlx::query_scalar(
                    r#"select status from "SchoolEmployment" where "profileId" = $1 and "schoolId" = $2 for update"#,
                )
                .bind(profile)
                .bind(school)
                .fetch_optional(&mut **tx)
                .await?;
                if proof.as_deref() != Some("verified") {
                    return Err(conflict(code!("proof_not_verified")));
                }
                Ok::<_, Fault>(write.execute(&mut **tx).await?.rows_affected())
            })
        })
        .await?
    } else {
        write.execute(db.one_write()).await?.rows_affected()
    };
    if done == 0 {
        return Err(conflict(if from.contains(&status.as_str()) {
            code!("review_changed_reload")
        } else {
            code!("invalid_status_transition")
        }));
    }
    Ok(slug)
}

/// The school's reply under a published review; an empty text takes it away.
async fn reply(db: &Db, review_id: &str, text: &str, seen: DbTime) -> Result<String, Fault> {
    let slug: Option<String> = sqlx::query_scalar(
        r#"select s.slug from "SchoolReview" r join "School" s on s.id = r."schoolId" where r.id = $1"#,
    )
    .bind(review_id)
    .fetch_optional(db)
    .await?;
    let slug = slug.ok_or_else(not_found)?;
    let now = DbTime::now();
    let text = (!text.is_empty()).then_some(text);
    let done = sqlx::query(
        r#"update "SchoolReview" set "replyText" = $3, "replyAt" = $4, "updatedAt" = $5
 where id = $1 and status = 'published' and "updatedAt" = $2"#,
    )
    .bind(review_id)
    .bind(seen)
    .bind(text)
    .bind(text.map(|_| now))
    .bind(now)
    .execute(db.one_write())
    .await?
    .rows_affected();
    if done == 0 {
        let status: Option<String> =
            sqlx::query_scalar(r#"select status from "SchoolReview" where id = $1"#)
                .bind(review_id)
                .fetch_optional(db)
                .await?;
        return Err(conflict(if status.as_deref() == Some("published") {
            code!("review_changed_reload")
        } else {
            code!("invalid_status_transition")
        }));
    }
    Ok(slug)
}

/// Only an open report: two moderators on stale views must not overwrite each other.
async fn resolve(db: &Db, admin: &str, report_id: &str, status: &str) -> Result<(), Fault> {
    let found: Option<String> =
        sqlx::query_scalar(r#"select id from "SchoolReport" where id = $1"#)
            .bind(report_id)
            .fetch_optional(db)
            .await?;
    let id = found.ok_or_else(not_found)?;
    let done = sqlx::query(
        r#"update "SchoolReport" set status = $2, "resolvedBy" = $3, "resolvedAt" = $4 where id = $1 and status = 'open'"#,
    )
    .bind(id)
    .bind(status)
    .bind(admin)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?
    .rows_affected();
    if done == 0 {
        return Err(conflict(code!("already_resolved")));
    }
    Ok(())
}

async fn school_status(db: &Db, school_id: &str, status: &str) -> Result<String, Fault> {
    let slug: Option<String> = sqlx::query_scalar(r#"select slug from "School" where id = $1"#)
        .bind(school_id)
        .fetch_optional(db)
        .await?;
    let slug = slug.ok_or_else(not_found)?;
    let done = sqlx::query(r#"update "School" set status = $2, "updatedAt" = $3 where id = $1"#)
        .bind(school_id)
        .bind(status)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?
        .rows_affected();
    // Gone in between: Prisma's `update` throws.
    if done == 0 {
        return Err(Error::Other("the school is gone".to_owned()).into());
    }
    Ok(slug)
}

fn purge_at(now: DbTime) -> Result<DbTime, Fault> {
    DbTime::from_millis(now.millis() + PURGE_AFTER_DAYS * 86_400_000)
        .ok_or_else(|| Error::Other("the time is out of range".to_owned()).into())
}

#[derive(sqlx::FromRow)]
struct Proof {
    status: String,
    profile: Uuid,
    hash: Option<String>,
    purge_at: Option<DbTime>,
    slug: String,
}

/// Verify (`reason` is `None`) or reject a waiting proof, at the version the moderator saw. Answers the school's slug.
async fn decide_proof(
    db: &Db,
    admin: &str,
    proof_id: &str,
    seen: DbTime,
    reason: Option<String>,
) -> Result<String, Fault> {
    let proof: Option<Proof> = sqlx::query_as(
        r#"select e.status, e."profileId" as profile, e."linkedinHash" as hash, e."purgeAt" as purge_at, s.slug
 from "SchoolEmployment" e join "School" s on s.id = e."schoolId" where e.id = $1"#,
    )
    .bind(proof_id)
    .fetch_optional(db)
    .await?;
    let proof = proof.ok_or_else(not_found)?;
    let verify = reason.is_none();
    let hash = proof.hash.clone().filter(|hash| !hash.is_empty());
    if verify && hash.is_none() {
        return Err(conflict(code!("invalid_status_transition")));
    }
    let now = DbTime::now();
    let until = purge_at(now)?;
    // What a compare-and-set that misses means, by the row as it was read.
    let missed = if proof.status == "pending"
        && proof
            .purge_at
            .is_some_and(|end| end.millis() > now.millis())
    {
        code!("review_changed_reload")
    } else {
        code!("invalid_status_transition")
    };
    let (id, by, profile) = (proof_id.to_owned(), admin.to_owned(), proof.profile);
    let claimed = hash.clone().filter(|_| verify);
    let done = db
        .transaction(move |tx| {
            Box::pin(async move {
                // The compare-and-set first: a stale card must not claim the key below. Only inside its date. Flags stay.
                let done = sqlx::query(
                    r#"update "SchoolEmployment" set status = $4, "decidedAt" = $3, "decidedBy" = $5, "rejectReason" = $6,
 "purgeAt" = $7, "updatedAt" = $3 where id = $1 and status = 'pending' and "updatedAt" = $2 and "purgeAt" > $3"#,
                )
                .bind(id)
                .bind(seen)
                .bind(now)
                .bind(if verify { "verified" } else { "rejected" })
                .bind(by)
                .bind(reason)
                .bind(until)
                .execute(&mut **tx)
                .await?
                .rows_affected();
                if done == 0 {
                    return Err(conflict(missed));
                }
                // A profile proves employment for one account, for good. A refusal rolls the verification back.
                if let Some(hash) = claimed {
                    match claim_proof_key(tx, &hash, profile).await? {
                        Claim::Ok => {}
                        Claim::Taken => return Err(conflict(code!("linkedin_already_used"))),
                        Claim::Rejected => return Err(conflict(code!("proof_rejected"))),
                    }
                }
                Ok::<_, Fault>(())
            })
        })
        .await;
    match (done, hash) {
        (Ok(()), _) => Ok(proof.slug),
        // Two verifications claiming one profile at the same moment: whose it now is decides the answer.
        (Err(error), Some(hash)) if error.is_unique_violation() => {
            let owner: Option<Option<Uuid>> = sqlx::query_scalar(
                r#"select "profileId" from "SchoolProofKey" where kind = 'linkedin' and hash = $1"#,
            )
            .bind(hash)
            .fetch_optional(db)
            .await?;
            Err(conflict(
                if owner.is_some_and(|owner| owner != Some(profile)) {
                    code!("linkedin_already_used")
                } else {
                    code!("review_changed_reload")
                },
            ))
        }
        (Err(error), _) => Err(error),
    }
}

/// Take a proof back, with everything the account proved by the same profiles. No version: it is about the account's
/// profiles, not about the card. Answers the slugs of the schools touched.
async fn revoke(
    db: &Db,
    admin: String,
    proof_id: &str,
    reason: String,
) -> Result<Vec<String>, Fault> {
    let proof: Option<(String, Uuid, String)> = sqlx::query_as(
        r#"select id, "profileId", "schoolId" from "SchoolEmployment" where id = $1"#,
    )
    .bind(proof_id)
    .fetch_optional(db)
    .await?;
    let (id, profile, school) = proof.ok_or_else(not_found)?;
    let now = DbTime::now();
    let until = purge_at(now)?;
    db.transaction(move |tx| {
        Box::pin(
            async move { revoke_in(tx, &admin, &reason, &id, profile, school, now, until).await },
        )
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn revoke_in(
    tx: &mut Tx<'_>,
    admin: &str,
    reason: &str,
    id: &str,
    profile: Uuid,
    school: String,
    now: DbTime,
    until: DbTime,
) -> Result<Vec<String>, Fault> {
    // Every profile this account has ever proved with is burnt, whatever the row holds now.
    let owned: Vec<(String, Option<DbTime>)> = sqlx::query_as(
        r#"select hash, "rejectedAt" from "SchoolProofKey" where kind = 'linkedin' and "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_all(&mut **tx)
    .await?;
    let live = owned.iter().any(|(_, rejected)| rejected.is_none());
    let burnt: Vec<String> = owned.into_iter().map(|(hash, _)| hash).collect();
    const DECIDE: &str = r#"update "SchoolEmployment" set status = 'rejected', "decidedAt" = $2, "decidedBy" = $3,
 "rejectReason" = $4, "purgeAt" = $5, "updatedAt" = $2 where id = any($1) and status = any($6)"#;
    let from: &[&str] = if live {
        &["verified", "pending"]
    } else {
        &["verified"]
    };
    let target = vec![id.to_owned()];
    let done = sqlx::query(DECIDE)
        .bind(&target)
        .bind(now)
        .bind(admin)
        .bind(reason)
        .bind(until)
        .bind(from)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    // A row already withdrawn or rejected keeps when that happened: only who decided and why change.
    let closed = if live && done == 0 {
        sqlx::query(
            r#"update "SchoolEmployment" set status = 'rejected', "decidedBy" = $2, "rejectReason" = $3, "updatedAt" = $4
 where id = $1 and status in ('withdrawn', 'rejected')"#,
        )
        .bind(id)
        .bind(admin)
        .bind(reason)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?
        .rows_affected()
    } else {
        0
    };
    if done + closed == 0 {
        return Err(conflict(code!("invalid_status_transition")));
    }
    let mut schools = vec![school];
    if !burnt.is_empty() {
        // Every live proof this account made with those profiles goes too. Never another account's.
        let siblings: Vec<(String, String)> = sqlx::query_as(
            r#"select id, "schoolId" from "SchoolEmployment"
 where "linkedinHash" = any($1) and "profileId" = $2 and status in ('pending', 'verified') order by id"#,
        )
        .bind(&burnt)
        .bind(profile)
        .fetch_all(&mut **tx)
        .await?;
        if !siblings.is_empty() {
            let (ids, theirs): (Vec<String>, Vec<String>) = siblings.into_iter().unzip();
            sqlx::query(DECIDE)
                .bind(ids)
                .bind(now)
                .bind(admin)
                .bind(reason)
                .bind(until)
                // Those just read: by id alone in TypeScript.
                .bind(&["pending", "verified", "rejected", "withdrawn"][..])
                .execute(&mut **tx)
                .await?;
            schools.extend(theirs);
        }
        // Those profiles can never prove employment again, for anyone.
        sqlx::query(
            r#"update "SchoolProofKey" set "rejectedAt" = $3 where kind = 'linkedin' and hash = any($1) and "profileId" = $2"#,
        )
        .bind(&burnt)
        .bind(profile)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    // Every review those proofs backed is unpublished, not just hidden.
    sqlx::query(
        r#"update "SchoolReview" set status = 'rejected', "moderatedAt" = $3, "moderatedBy" = $4, "rejectReason" = $5,
 "updatedAt" = $3 where "profileId" = $1 and "schoolId" = any($2) and status in ('pending', 'published')"#,
    )
    .bind(profile)
    .bind(&schools)
    .bind(now)
    .bind(admin)
    .bind(reason)
    .execute(&mut **tx)
    .await?;
    let slugs = sqlx::query_scalar(r#"select slug from "School" where id = any($1)"#)
        .bind(&schools)
        .fetch_all(&mut **tx)
        .await?;
    Ok(slugs)
}

/// The text of a field of the row `clean` made.
fn field<'a>(row: &'a Value, key: &str) -> Result<&'a str, Fault> {
    row[key]
        .as_str()
        .ok_or_else(|| Error::Other(format!("the checked row has no {key}")).into())
}

fn list(row: &Value, key: &str) -> Vec<String> {
    let list = row[key].as_array().into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The suggested school becomes a school, in one transaction. Answers its slug.
async fn add_school(
    db: &Db,
    admin: String,
    suggestion_id: String,
    row: &Value,
) -> Result<String, Fault> {
    let base = field(row, "slug")?.to_owned();
    let name = field(row, "name")?.to_owned();
    let kind = field(row, "kind")?.to_owned();
    let website = row["website"].as_str().map(str::to_owned);
    let districts = list(row, "districts");
    let aliases = list(row, "aliases");
    let now = DbTime::now();
    let added = db
        .transaction(move |tx| {
            Box::pin(async move {
                let name_key = answer_suggestion(tx, &suggestion_id, "added", None, &admin, now).await?;
                // An alias never moves: a name another school answers to means this is that school.
                let taken: Option<String> = sqlx::query_scalar(
                    r#"select alias from "SchoolAlias" where alias = any($1) limit 1"#,
                )
                .bind(&aliases)
                .fetch_optional(&mut **tx)
                .await?;
                if taken.is_some() {
                    return Err(conflict(code!("alias_taken")));
                }
                let slug = free_slug(tx, &base).await?;
                let school = cuid();
                sqlx::query(
                    r#"insert into "School" (id, slug, name, kind, website, districts, status, "createdAt", "updatedAt")
 values ($1, $2, $3, $4, $5, $6, 'active', $7, $7)"#,
                )
                .bind(&school)
                .bind(&slug)
                .bind(name)
                .bind(kind)
                .bind(website)
                .bind(districts)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
                sqlx::query(
                    r#"insert into "SchoolAlias" (alias, "schoolId") select unnest($1::text[]), $2"#,
                )
                .bind(&aliases)
                .bind(&school)
                .execute(&mut **tx)
                .await?;
                // This suggestion, and every other one still waiting under one of the school's names or the name as
                // suggested.
                let mut names = aliases;
                names.push(name_key);
                sqlx::query(
                    r#"update "SchoolSuggestion" set status = 'added', "schoolId" = $3, "decidedAt" = $4, "decidedBy" = $5,
 "updatedAt" = $4 where id = $1 or (status = 'pending' and "nameKey" = any($2))"#,
                )
                .bind(suggestion_id)
                .bind(names)
                .bind(school)
                .bind(now)
                .bind(admin)
                .execute(&mut **tx)
                .await?;
                Ok::<_, Fault>(slug)
            })
        })
        .await;
    // Two moderators adding the same name at once: the alias or slug key refuses the second.
    added.map_err(|error| {
        if error.is_unique_violation() {
            conflict(code!("alias_taken"))
        } else {
            error
        }
    })
}

/// The base slug, or with `-2` … `-20`.
async fn free_slug(tx: &mut Tx<'_>, base: &str) -> Result<String, Fault> {
    let mut slug = base.to_owned();
    let mut i = 2;
    loop {
        let taken: Option<String> =
            sqlx::query_scalar(r#"select id from "School" where slug = $1"#)
                .bind(&slug)
                .fetch_optional(&mut **tx)
                .await?;
        if taken.is_none() {
            return Ok(slug);
        }
        if i > 20 {
            return Err(refused(code!("school_name_invalid")));
        }
        // A slug is ASCII. Never "foo--2", which `clean` refuses.
        let head = base.get(..76).unwrap_or(base).trim_end_matches('-');
        slug = format!("{head}-{i}");
        i += 1;
    }
}

/// Give a waiting suggestion its answer. Answers its `nameKey`; one that is not waiting is `already_resolved`.
async fn answer_suggestion(
    tx: &mut Tx<'_>,
    id: &str,
    status: &str,
    school: Option<&str>,
    admin: &str,
    now: DbTime,
) -> Result<String, Fault> {
    let name_key: Option<String> =
        sqlx::query_scalar(r#"select "nameKey" from "SchoolSuggestion" where id = $1"#)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    let done = sqlx::query(
        r#"update "SchoolSuggestion" set status = $2, "schoolId" = coalesce($3, "schoolId"), "decidedAt" = $4, "decidedBy" = $5,
 "updatedAt" = $4 where id = $1 and status = 'pending'"#,
    )
    .bind(id)
    .bind(status)
    .bind(school)
    .bind(now)
    .bind(admin)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    name_key
        .filter(|_| done > 0)
        .ok_or_else(|| conflict(code!("already_resolved")))
}

async fn duplicate(db: &Db, admin: String, suggestion_id: String, slug: &str) -> Result<(), Fault> {
    // Any school, hidden ones too.
    let school: Option<String> = sqlx::query_scalar(r#"select id from "School" where slug = $1"#)
        .bind(slug)
        .fetch_optional(db)
        .await?;
    let school = school.ok_or_else(not_found)?;
    let now = DbTime::now();
    db.transaction(move |tx| {
        Box::pin(async move {
            let name_key = answer_suggestion(
                tx,
                &suggestion_id,
                "duplicate",
                Some(&school),
                &admin,
                now,
            )
            .await?;
            // Every other suggestion of the same name still waiting.
            sqlx::query(
                r#"update "SchoolSuggestion" set status = 'duplicate', "schoolId" = $2, "decidedAt" = $3, "decidedBy" = $4,
 "updatedAt" = $3 where status = 'pending' and "nameKey" = $1"#,
            )
            .bind(name_key)
            .bind(school)
            .bind(now)
            .bind(admin)
            .execute(&mut **tx)
            .await?;
            Ok::<_, Fault>(())
        })
    })
    .await
}

async fn reject_suggestion(db: &Db, admin: &str, id: &str, reason: &str) -> Result<(), Fault> {
    let now = DbTime::now();
    let done = sqlx::query(
        r#"update "SchoolSuggestion" set status = 'rejected', "rejectReason" = $2, "decidedAt" = $3, "decidedBy" = $4,
 "updatedAt" = $3 where id = $1 and status = 'pending'"#,
    )
    .bind(id)
    .bind(reason)
    .bind(now)
    .bind(admin)
    .execute(db.one_write())
    .await?
    .rows_affected();
    if done == 0 {
        return Err(conflict(code!("already_resolved")));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "admin_schools_tests.rs"]
mod tests;

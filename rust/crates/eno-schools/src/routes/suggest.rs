//! `src/app/api/schools/suggest/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! A teacher asks us to add a school. `GET`: the caller's own suggestions. `POST`: `listed` (it is there already), `possible` (a listed
//! school has the same website; sent again with `confirmNew` it is stored) or `suggestion` (stored, a moderator decides).
//!
//! ⛔ A hidden school is never answered as listed: hiding it was a moderator's decision. The suggestion is stored.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::schools_constants::{SCHOOL_KINDS, SUGGESTION_NOTE_MAX};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbTime, cuid, sqlx};
use eno_guard::{Json, Limit, code, exports};
use eno_session::admin::Own;
use serde::Serialize;
use serde_json::{Value, json};

use super::id_vote::{Auth, Door, Failure, Fields, Standing, body_of, finish, forbidden, refused};
use crate::suggest::{
    CheckedSuggestion, SuggestionInput, SuggestionRefusal, check_suggestion, website_key,
};

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-suggest",
    max: 10,
    window_sec: 86_400,
    strict: true,
};

/// [`check_suggestion`] on the site.
pub(super) type Check = fn(&SuggestionInput<'_>) -> Result<CheckedSuggestion, SuggestionRefusal>;

pub fn routes() -> Router<Cx> {
    routes_with(check_suggestion)
}

pub(super) fn routes_with(check: Check) -> Router<Cx> {
    let auth = Auth::default();
    let for_post = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = get(&cx, &door).await;
        door.answer(answer)
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = Door::new(&cx, &for_post, &request);
        let answer = post(&cx, &door, check, request).await;
        door.answer(answer)
    };
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/schools/suggest", route)
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct SchoolName {
    slug: String,
    name: String,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct OwnRow {
    id: String,
    name: String,
    kind: String,
    status: String,
    reject_reason: Option<String>,
    created_at: DbTime,
    /// Both only of a school that is public.
    slug: Option<String>,
    school: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    id: String,
    name: String,
    kind: String,
    status: String,
    created_at: DbTime,
    reject_reason: Option<String>,
    school: Option<SchoolName>,
}

impl From<OwnRow> for Shown {
    fn from(s: OwnRow) -> Self {
        let school = s.slug.zip(s.school);
        Self {
            reject_reason: s.reject_reason.filter(|_| s.status == "rejected"),
            id: s.id,
            name: s.name,
            kind: s.kind,
            status: s.status,
            created_at: s.created_at,
            school: school.map(|(slug, name)| SchoolName { slug, name }),
        }
    }
}

async fn get(cx: &Cx, door: &Door) -> Result<Response, Failure> {
    let me = door.member(None).await?;
    let rows: Vec<OwnRow> = sqlx::query_as(
        r#"SELECT id, name, kind, status, "rejectReason", "createdAt", slug, school FROM public.own_school_suggestions($1, $2)"#,
    )
    .bind(me.id)
    .bind(me.session)
    .fetch_all(&cx.db)
    .await?;
    let shown: Vec<Shown> = rows.into_iter().map(Shown::from).collect();
    Ok(Json(json!({ "suggestions": shown })).into_response())
}

pub(super) struct Suggestion {
    name: String,
    kind: &'static str,
    website: Option<String>,
    /// Empty: none.
    district: Option<String>,
    note: Option<String>,
    confirm_new: bool,
}

impl Suggestion {
    pub(super) fn parse(f: &Fields<'_>) -> Option<Self> {
        let kinds = SCHOOL_KINDS.map(|kind| kind.as_str());
        let district = f.nullish("district", |f| f.trimmed("district", 0, 60))?;
        Some(Self {
            name: f.text("name", 2, 120)?,
            kind: f.one_of("kind", &kinds)?,
            // A NUL here is not one any more once it is an address.
            website: f.nullish("website", |f| f.trimmed("website", 0, 300))?,
            district: district.filter(|district| !district.is_empty()),
            note: f.nullish("note", |f| f.text("note", 0, SUGGESTION_NOTE_MAX))?,
            confirm_new: f.optional("confirmNew", |f| f.boolean("confirmNew"))? == Some(true),
        })
    }
}

async fn post(cx: &Cx, door: &Door, check: Check, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?;
    let sent = body_of(request, Suggestion::parse).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { suggest(&db, check, me, sent).await }).await
}

/// Anyone in good standing, a school's own account too: a moderator decides every one.
async fn suggest(db: &Db, check: Check, me: Own, sent: Suggestion) -> Result<Value, Failure> {
    if !Standing::of(db, me).await?.is_good() {
        return Err(forbidden(code!("account_restricted")));
    }
    let districts: Vec<String> = sent.district.into_iter().collect();
    let checked = check(&SuggestionInput {
        name: &sent.name,
        kind: sent.kind,
        website: sent.website.as_deref(),
        districts: Some(&districts),
        note: sent.note.as_deref(),
    });
    let checked = checked.map_err(|refusal| {
        let code = match refusal {
            SuggestionRefusal::ContactInText => code!("contact_in_text"),
            SuggestionRefusal::BannedWords => code!("banned_words"),
            SuggestionRefusal::WebsiteInvalid => code!("website_invalid"),
            SuggestionRefusal::DistrictInvalid => code!("district_invalid"),
            SuggestionRefusal::SchoolNameInvalid => code!("school_name_invalid"),
        };
        refused(code, StatusCode::BAD_REQUEST)
    })?;

    // Listed already under one of its names?
    let listed: Option<SchoolName> = sqlx::query_as(
        r#"select s.slug, s.name from "SchoolAlias" a join "School" s on s.id = a."schoolId"
 where a.alias = any($1) and s.status = 'active' order by a.alias limit 1"#,
    )
    .bind(texts(&checked.row, "aliases"))
    .fetch_optional(db)
    .await?;
    if let Some(school) = listed {
        return Ok(json!({ "listed": school }));
    }
    // The same website: probably that school under another name. Asked, never refused.
    if let Some(host) = checked.host.as_deref().filter(|_| !sent.confirm_new) {
        let sites: Vec<(String, String, String)> = sqlx::query_as(
            r#"select slug, name, website from "School" where status = 'active' and website is not null order by id"#,
        )
        .fetch_all(db)
        .await?;
        let same = sites
            .into_iter()
            .find(|(_, _, website)| website_key(Some(website)).as_deref() == Some(host));
        if let Some((slug, name, _)) = same {
            return Ok(json!({ "possible": SchoolName { slug, name } }));
        }
    }
    let made = store(db, me, checked).await?;
    Ok(json!({ "suggestion": made }))
}

fn texts(row: &Value, key: &str) -> Vec<String> {
    let list = row[key].as_array().into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

async fn store(db: &Db, me: Own, checked: CheckedSuggestion) -> Result<Shown, Failure> {
    let CheckedSuggestion {
        row,
        name_key,
        host,
        note,
    } = checked;
    let field = |key: &str| {
        let text = row[key].as_str().map(str::to_owned);
        text.ok_or_else(|| Error::Other(format!("the checked row has no {key}")))
    };
    let (name, kind) = (field("name")?, field("kind")?);
    let website = row["website"].as_str().map(str::to_owned);
    let districts = texts(&row, "districts");
    let id = cuid();
    // One account's suggestions are decided one after the other, so two at once cannot both pass the limit.
    let (outcome, created_at): (String, DbTime) = sqlx::query_as(
        "SELECT outcome, made_at FROM public.own_school_suggest($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(me.id)
    .bind(me.session)
    .bind(&id)
    .bind(&name)
    .bind(&kind)
    .bind(website)
    .bind(districts)
    .bind(note)
    .bind(name_key)
    .bind(host)
    .fetch_one(db.one_write())
    .await?;
    match outcome.as_str() {
        "made" => Ok(Shown {
            id,
            name,
            kind,
            status: "pending".to_owned(),
            created_at,
            reject_reason: None,
            school: None,
        }),
        "twice" => Err(refused(code!("already_submitted"), StatusCode::CONFLICT)),
        _ => Err(refused(
            code!("too_many_suggestions"),
            StatusCode::TOO_MANY_REQUESTS,
        )),
    }
}

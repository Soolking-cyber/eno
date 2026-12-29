//! `src/app/api/classroom/plans/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! `PUT { seatId, brief, focus, openingLine, baseId?, baseUpdatedAt? }`: the teacher's own plan for the next session of a seat. It is
//! approved at once, so no report overwrites it. ⛔ A teacher who changed a plan never replaces another one that arrived meanwhile.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{DbTime, LockKey, Tx, cuid, sqlx};
use eno_guard::{Limit, code, exports};
use eno_teachers::text_screen::teacher_text_refusal;
use js_compat::text::{is_space, utf16_truncate};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::me::{
    Asked, Door, HOUR, Refusal, bad_request, conflict, has_nul, no_store, not_found, plain,
};
use crate::{
    guards::{Open, require_teacher},
    http::read_capped,
    plans::{PlanFocus, PlanRow, clean_brief, parse_focus, pick_plan},
    seats::seat_of_teacher,
};

const LIMIT: Limit = plain("classroom-plan", 120, HOUR);
const MAX_BODY: usize = 8_000;
const OPENING_MAX: usize = 200;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/plans");
    let put = door.profile(Some(&LIMIT), save);
    Router::new().route(door.path, exports().put(put).done())
}

/// A plan as the teacher's pages get it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlanShown {
    id: String,
    source: String,
    status: String,
    brief: String,
    focus: PlanFocus,
    opening_line: String,
    updated_at: DbTime,
}

impl From<&PlanRow> for PlanShown {
    fn from(plan: &PlanRow) -> Self {
        Self {
            id: plan.id.clone(),
            source: plan.source.clone(),
            status: plan.status.clone(),
            brief: plan.brief.clone(),
            // Read again: a text that was cut may end in a space.
            focus: parse_focus(&plan.focus),
            opening_line: plan.opening_line.clone(),
            updated_at: plan.updated_at,
        }
    }
}

/// The plans of a seat (`$1`) that no session has used, the newest first.
pub(super) const WAITING: &str = r#"SELECT id, source, status, brief, focus, "openingLine", "updatedAt", "fromSessionId"
      FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status <> 'used' ORDER BY "updatedAt" DESC, id LIMIT 10"#;

/// A row of [`WAITING`].
pub(super) type Waiting = (
    String,
    String,
    String,
    String,
    Value,
    String,
    DbTime,
    Option<String>,
);

pub(super) fn plan_of(row: Waiting) -> PlanRow {
    let (id, source, status, brief, focus, opening_line, updated_at, from_session_id) = row;
    PlanRow {
        id,
        source,
        status,
        brief,
        focus,
        opening_line,
        updated_at,
        from_session_id,
    }
}

/// Which plan the teacher had before them.
enum Base {
    /// The page did not say.
    Unknown,
    /// None waited.
    Nothing,
    Plan {
        id: String,
        updated_at: Option<String>,
    },
}

impl Base {
    fn of(body: &Map<String, Value>) -> Self {
        match body.get("baseId") {
            Some(Value::Null) => Self::Nothing,
            Some(Value::String(id)) => Self::Plan {
                id: id.clone(),
                updated_at: body
                    .get("baseUpdatedAt")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            },
            _ => Self::Unknown,
        }
    }

    /// The time is compared as text, to the millisecond.
    fn has_changed(&self, open: &[PlanRow], current: Option<&PlanRow>) -> bool {
        match self {
            Self::Unknown => false,
            Self::Nothing => current.is_some(),
            Self::Plan { id, updated_at } => {
                let base = open.iter().find(|plan| plan.id == *id);
                !base.is_some_and(|base| {
                    updated_at.as_ref() == Some(&base.updated_at.to_string())
                        && current.is_some_and(|current| current.id == base.id)
                })
            }
        }
    }
}

struct Draft {
    brief: String,
    focus: PlanFocus,
    opening_line: String,
}

impl Draft {
    fn read(body: &Map<String, Value>) -> Result<Self, Refusal> {
        let part = |name| body.get(name).unwrap_or(&Value::Null);
        let brief = clean_brief(part("brief"));
        if brief.is_empty() {
            return Err(bad_request().into());
        }
        let draft = Self {
            brief,
            focus: parse_focus(part("focus")),
            opening_line: opening_line(part("openingLine")),
        };
        for text in draft.texts() {
            if let Some(code) = teacher_text_refusal("bio", Some(text)) {
                return Err(Refusal::Text(code.as_str()));
            }
        }
        if draft.texts().any(|text| has_nul(text)) {
            return Err(bad_request().into());
        }
        Ok(draft)
    }

    fn texts(&self) -> impl Iterator<Item = &String> {
        let focus = &self.focus;
        [&self.brief, &self.opening_line]
            .into_iter()
            .chain(&focus.goals)
            .chain(&focus.focus_words)
            .chain(&focus.recycle)
            .chain(&focus.drill)
    }
}

/// On one line, at most [`OPENING_MAX`] UTF-16 units.
fn opening_line(value: &Value) -> String {
    let words = value.as_str().unwrap_or_default().split(is_space);
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    utf16_truncate(&words.join(" "), OPENING_MAX)
}

async fn save(asked: Asked) -> Result<Response, Refusal> {
    let (cx, me) = (asked.cx, asked.me.id);
    let teacher = require_teacher(&cx, me, Open::Checked).await?;
    let body = read_capped(asked.request, MAX_BODY).await?;
    let seat = body.get("seatId").and_then(Value::as_str);
    let seat = match seat.filter(|id| !has_nul(id)) {
        Some(id) => seat_of_teacher(&cx.db, id, &teacher.id).await?,
        None => None,
    };
    let seat = seat.filter(|seat| seat.status != "removed");
    let seat = seat.ok_or(not_found(code!("seat_not_found")))?;
    let (draft, base) = (Draft::read(&body)?, Base::of(&body));
    let now = DbTime::now();
    let plan = cx
        .db
        .transaction(move |tx| Box::pin(replace(tx, seat.id, draft, base, now)));
    let plan = PlanShown::from(&plan.await?);
    Ok(no_store(StatusCode::OK, json!({ "plan": plan })))
}

/// One plan waits for each seat: the teacher's takes the place of whatever waited.
async fn replace(
    tx: &mut Tx<'_>,
    seat: String,
    draft: Draft,
    base: Base,
    now: DbTime,
) -> Result<PlanRow, Refusal> {
    let lock = LockKey::extended(format!("eno-classroom-plan:{seat}"));
    tx.lock(&lock).await?;
    let open = sqlx::query_as::<_, Waiting>(WAITING).bind(&seat);
    let open = open.fetch_all(&mut **tx).await?;
    let open: Vec<PlanRow> = open.into_iter().map(plan_of).collect();
    let current = pick_plan(&open);
    if base.has_changed(&open, current) {
        return Err(conflict(code!("plan_changed")).into());
    }
    sqlx::query(r#"DELETE FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status <> 'used'"#)
        .bind(&seat)
        .execute(&mut **tx)
        .await?;
    let plan = PlanRow {
        id: cuid(),
        source: "teacher".to_owned(),
        status: "approved".to_owned(),
        brief: draft.brief,
        focus: json!(draft.focus),
        opening_line: draft.opening_line,
        updated_at: now,
        from_session_id: current.and_then(|current| current.from_session_id.clone()),
    };
    sqlx::query(
        r#"INSERT INTO "ClassroomPlan"
             (id, "enrollmentId", source, status, brief, focus, "openingLine", "fromSessionId", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"#,
    )
    .bind(&plan.id)
    .bind(&seat)
    .bind(&plan.source)
    .bind(&plan.status)
    .bind(&plan.brief)
    .bind(&plan.focus)
    .bind(&plan.opening_line)
    .bind(&plan.from_session_id)
    .bind(DbTime::now())
    .bind(plan.updated_at)
    .execute(&mut **tx)
    .await?;
    Ok(plan)
}

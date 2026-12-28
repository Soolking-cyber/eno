//! `src/app/api/reach/rental-journey/route.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! The rental journey for Reach, behind the gate of the outcome export.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{bare_500, only_get};
use eno_listings::rental_journey_metrics::{
    JourneyReport, load_journey_input, summarise_journey_with,
};
use serde::Serialize;

use crate::outcome_export::{Cohorts, Live};
use crate::routes::reach_outcomes::{gate, json_reply, query_of, refused};

pub fn routes() -> Router<Cx> {
    routes_with(Live)
}

pub(crate) fn routes_with<C: Cohorts>(cohorts: C) -> Router<Cx> {
    Router::new().route(
        "/api/reach/rental-journey",
        only_get(
            move |State(cx): State<Cx>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                answer(
                    &cohorts,
                    &cx,
                    &headers,
                    query.as_deref(),
                    DbTime::now().millis(),
                )
                .await
            },
        ),
    )
}

#[derive(Serialize)]
struct Body {
    #[serde(flatten)]
    report: JourneyReport,
    weeks: Vec<String>,
}

pub(crate) async fn answer<C: Cohorts>(
    cohorts: &C,
    cx: &Cx,
    headers: &HeaderMap,
    query: Option<&str>,
    now: i64,
) -> Response {
    if let Err(refusal) = gate(&cx.config, headers, "REACH_OUTCOMES_EXPORT") {
        return refusal;
    }
    let query = query_of(query);
    let range = match cohorts.resolve_range(query.get("from"), query.get("to"), now) {
        Ok(range) => range,
        Err(code) => return refused(StatusCode::BAD_REQUEST, code),
    };
    let floor = cohorts.min_cell(cx.config.get("REACH_OUTCOMES_MIN_CELL"));
    let week_of = |at| cohorts.week_key(at);
    let district_of = |raw: Option<&str>| cohorts.district(raw);
    let (from, to) = (range.from, range.to_exclusive);
    let input = match load_journey_input(&cx.db, from, to, week_of, district_of).await {
        Ok(input) => input,
        Err(error) => {
            tracing::error!(%error, "reach/rental-journey failed");
            return bare_500();
        }
    };
    let report = summarise_journey_with(
        week_of,
        &input.convs,
        input.empties.as_deref(),
        now,
        floor,
        input.sessions_captured,
    );
    let body = Body {
        report,
        weeks: range.week_keys,
    };
    json_reply(StatusCode::OK, &body)
}

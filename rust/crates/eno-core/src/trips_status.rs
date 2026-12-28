//! `src/lib/trips/status.ts`: which moves a trip-assistance case may make, who may make them, and the one write that moves it.
//! A status travels as free text: one that nobody knows has no moves.

use eno_db::{Db, DbError, DbTime, cuid};
use serde::Serialize;

/// Each status with the ones it may move to, in the order on screen. A status without moves ends the case. No status implies a payment.
pub const TRIP_TRANSITIONS: &[(&str, &[&str])] = &[
    ("requested", &["reviewing", "cancelled"]),
    ("reviewing", &["quoted", "declined", "cancelled"]),
    ("quoted", &["accepted", "declined", "cancelled"]),
    ("accepted", &["arranging", "cancelled"]),
    ("arranging", &["completed", "cancelled"]),
    ("completed", &[]),
    ("declined", &[]),
    ("cancelled", &[]),
];

fn moves(from: &str) -> Option<&'static [&'static str]> {
    TRIP_TRANSITIONS
        .iter()
        .find(|(status, _)| *status == from)
        .map(|(_, next)| *next)
}

/// What is legal, not what somebody may do: a list of buttons comes from [`admin_next_statuses`].
#[must_use]
pub fn next_trip_statuses(from: &str) -> &'static [&'static str] {
    moves(from).unwrap_or_default()
}

#[must_use]
pub fn can_transition(from: &str, next: &str) -> bool {
    next_trip_statuses(from).contains(&next)
}

/// An unknown status is not terminal.
#[must_use]
pub fn is_terminal_status(status: &str) -> bool {
    moves(status).is_some_and(<[_]>::is_empty)
}

/// The statuses of a case that is still live, in the order of the map.
#[must_use]
pub fn open_statuses() -> Vec<&'static str> {
    TRIP_TRANSITIONS
        .iter()
        .filter(|(_, next)| !next.is_empty())
        .map(|(status, _)| *status)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TripActorType {
    Traveller,
    Admin,
    System,
}

impl TripActorType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Traveller => "traveller",
            Self::Admin => "admin",
            Self::System => "system",
        }
    }
}

/// Who may take a move; nobody, if it is not legal.
#[must_use]
pub fn edge_actors(from: &str, to: &str) -> &'static [TripActorType] {
    use TripActorType::{Admin, System, Traveller};
    if !can_transition(from, to) {
        return &[];
    }
    match (from, to) {
        // The quote writes the amounts and the status in one statement. Any other way in would announce a quote that does not exist, and
        // the case could never be quoted again.
        ("reviewing", "quoted") => &[System],
        ("quoted", "accepted" | "declined") => &[Traveller],
        (_, "cancelled") => &[Admin, Traveller],
        _ => &[Admin],
    }
}

#[must_use]
pub fn admin_can_take(from: &str, to: &str) -> bool {
    edge_actors(from, to).contains(&TripActorType::Admin)
}

#[must_use]
pub fn traveller_can_take(from: &str, to: &str) -> bool {
    edge_actors(from, to).contains(&TripActorType::Traveller)
}

/// The moves to offer an operator.
#[must_use]
pub fn admin_next_statuses(from: &str) -> Vec<&'static str> {
    next_trip_statuses(from)
        .iter()
        .copied()
        .filter(|to| admin_can_take(from, to))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TripTransitionError {
    InvalidStatusTransition,
    NotFound,
    CaseChangedReload,
    UpdateFailed,
}

impl TripTransitionError {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidStatusTransition => "invalid_status_transition",
            Self::NotFound => "not_found",
            Self::CaseChangedReload => "case_changed_reload",
            Self::UpdateFailed => "update_failed",
        }
    }
}

impl From<DbError> for TripTransitionError {
    fn from(_: DbError) -> Self {
        Self::UpdateFailed
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Transition<'a> {
    pub id: &'a str,
    /// The status the caller has read. The case only moves if it is still there.
    pub expected_prior: &'a str,
    pub next: &'a str,
    pub actor_type: TripActorType,
    /// A profile's id or an operator's address.
    pub actor_ref: &'a str,
}

/// Moves a case and records the move. Answers the new status. Whether the actor may take the move is the caller's question.
///
/// A move to the status the case already has is a success without a record, but it is still proved against the row, and it writes: the
/// queue's order, the closing time of an ended case and, for an operator, who has it. Goes on to its end when the visitor leaves.
///
/// # Errors
/// When the move is not legal, or the case has gone or moved since the caller read it, or the update fails. A lost record is no error:
/// the case has moved by then.
pub async fn apply_trip_transition(
    db: &Db,
    t: Transition<'_>,
) -> Result<String, TripTransitionError> {
    if t.next != t.expected_prior && !can_transition(t.expected_prior, t.next) {
        return Err(TripTransitionError::InvalidStatusTransition);
    }
    let own = db.clone();
    let [id, prior, next, actor] = [t.id, t.expected_prior, t.next, t.actor_ref].map(str::to_owned);
    let actor_type = t.actor_type;
    db.run_to_end(async move {
        let t = Transition {
            id: &id,
            expected_prior: &prior,
            next: &next,
            actor_type,
            actor_ref: &actor,
        };
        apply(&own, t).await?;
        Ok(next)
    })
    .await
}

async fn apply(db: &Db, t: Transition<'_>) -> Result<(), TripTransitionError> {
    let now = DbTime::now();
    let claimed = sqlx::query(
        r#"UPDATE "TripAssistanceRequest"
              SET status = $3, "resolvedAt" = $4, "updatedAt" = $5, "assignedAdmin" = coalesce($6, "assignedAdmin")
            WHERE id = $1 AND status = $2"#,
    )
    .bind(t.id)
    .bind(t.expected_prior)
    .bind(t.next)
    .bind(is_terminal_status(t.next).then_some(now))
    .bind(now)
    .bind((t.actor_type == TripActorType::Admin).then_some(t.actor_ref))
    .execute(db.one_write())
    .await
    .map_err(|error| failed(error, "[trips] status update"))?;

    if claimed.rows_affected() == 0 {
        // Only for the message: the row may come or go between the two statements.
        let exists = sqlx::query_scalar::<_, String>(
            r#"SELECT id FROM "TripAssistanceRequest" WHERE id = $1"#,
        )
        .bind(t.id)
        .fetch_optional(db)
        .await;
        return Err(match exists {
            Ok(Some(_)) => TripTransitionError::CaseChangedReload,
            Ok(None) => TripTransitionError::NotFound,
            Err(error) => {
                failed(error, "[trips] status lookup");
                TripTransitionError::NotFound
            }
        });
    }
    if t.next != t.expected_prior {
        record(db, t).await;
    }
    Ok(())
}

/// `metaJson`: nothing of the traveller's.
#[derive(Serialize)]
struct Move<'a> {
    from: &'a str,
    to: &'a str,
}

async fn record(db: &Db, t: Transition<'_>) {
    let meta = js_compat::json::stringify(&Move {
        from: t.expected_prior,
        to: t.next,
    });
    let saved = sqlx::query(
        r#"INSERT INTO "TripAssistanceEvent" (id, "requestId", "actorType", "actorRef", event, "metaJson", "createdAt")
           VALUES ($1, $2, $3, $4, 'status_changed', $5, $6)"#,
    )
    .bind(cuid())
    .bind(t.id)
    .bind(t.actor_type.as_str())
    .bind(t.actor_ref)
    // Two plain names always become text.
    .bind(meta.ok())
    .bind(DbTime::now())
    .execute(db.one_write())
    .await;
    if let Err(error) = saved {
        failed(error, "[trips] status event");
    }
}

fn failed(error: sqlx::Error, what: &'static str) -> TripTransitionError {
    let error = DbError::from(error);
    tracing::error!(%error, "{what}");
    error.into()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sqlx::{Connection, PgConnection};
    use std::time::Duration;

    /// Written by the TypeScript.
    #[derive(Deserialize)]
    struct Fixture {
        map: Vec<(String, Vec<String>)>,
        open: Vec<String>,
        pure: Vec<Pure>,
        base: Vec<String>,
        wipe: String,
        /// Prints the cases and events that are left.
        state: String,
        cases: Vec<Case>,
    }

    /// The last four have one entry for each `from` of the list, as the target.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pure {
        from: String,
        terminal: bool,
        next: Vec<String>,
        admin_next: Vec<String>,
        can: String,
        admin: String,
        traveller: String,
        actors: String,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        sql: Vec<String>,
        /// What another connection has written and commits once the call waits for it.
        hold: Option<String>,
        undo: Vec<String>,
        id: String,
        prior: String,
        next: String,
        actor: String,
        who: String,
        answer: Value,
        left: String,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_trips-2.json")).unwrap()
    }

    #[test]
    fn the_same_map_as_typescript() {
        let Fixture {
            map, open, pure, ..
        } = fixture();
        let own: Vec<_> = TRIP_TRANSITIONS
            .iter()
            .map(|(from, next)| {
                let next = next.iter().map(ToString::to_string).collect();
                ((*from).to_owned(), next)
            })
            .collect::<Vec<(String, Vec<String>)>>();
        assert_eq!(own, map);
        assert_eq!(open_statuses(), open);

        for line in &pure {
            let from = line.from.as_str();
            let flags = |test: fn(&str, &str) -> bool| -> String {
                pure.iter()
                    .map(|to| if test(from, &to.from) { '1' } else { '0' })
                    .collect()
            };
            let actors: Vec<String> = pure
                .iter()
                .map(|to| {
                    edge_actors(from, &to.from)
                        .iter()
                        .map(|actor| &actor.as_str()[..1])
                        .collect()
                })
                .collect();
            assert_eq!(is_terminal_status(from), line.terminal, "{from:?}");
            assert_eq!(next_trip_statuses(from), line.next, "{from:?}");
            assert_eq!(admin_next_statuses(from), line.admin_next, "{from:?}");
            assert_eq!(flags(can_transition), line.can, "{from:?}");
            assert_eq!(flags(admin_can_take), line.admin, "{from:?}");
            assert_eq!(flags(traveller_can_take), line.traveller, "{from:?}");
            assert_eq!(actors.join(","), line.actors, "{from:?}");
        }
    }

    async fn answer(db: &Db, case: &Case) -> Value {
        let actor_type = match case.actor.as_str() {
            "traveller" => TripActorType::Traveller,
            "admin" => TripActorType::Admin,
            "system" => TripActorType::System,
            other => panic!("{other}"),
        };
        let transition = Transition {
            id: &case.id,
            expected_prior: &case.prior,
            next: &case.next,
            actor_type,
            actor_ref: &case.who,
        };
        match apply_trip_transition(db, transition).await {
            Ok(status) => json!({ "ok": true, "status": status }),
            Err(error) => json!({ "ok": false, "error": error.as_str() }),
        }
    }

    async fn run(connection: &mut PgConnection, sql: &str) {
        let sql = sqlx::AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(connection).await.unwrap();
    }

    /// Until somebody waits for a lock.
    async fn until_blocked(admin: &mut PgConnection, name: &str) {
        for _ in 0..1000 {
            let waits: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'")
                .fetch_one(&mut *admin).await.unwrap();
            if waits > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{name}: never waited");
    }

    /// `TRIPS_STATUS_DB="$(fleetdb shared-lib_trips-2)"`: a throwaway database with the site's tables. It is emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_and_rows_as_typescript() {
        let url = std::env::var("TRIPS_STATUS_DB").unwrap();
        assert!(
            url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let Fixture {
            base,
            wipe,
            state,
            cases,
            ..
        } = fixture();
        for sql in &base {
            run(&mut admin, sql).await;
        }
        for case in &cases {
            run(&mut admin, &wipe).await;
            for sql in &case.sql {
                run(&mut admin, sql).await;
            }
            let got = if let Some(hold) = &case.hold {
                let mut other = PgConnection::connect(&url).await.unwrap();
                run(&mut other, "BEGIN").await;
                run(&mut other, hold).await;
                let release = async {
                    until_blocked(&mut admin, &case.name).await;
                    run(&mut other, "COMMIT").await;
                };
                tokio::join!(answer(&db, case), release).0
            } else {
                answer(&db, case).await
            };
            for sql in &case.undo {
                run(&mut admin, sql).await;
            }
            let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(state.clone()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            assert_eq!(got, case.answer, "{}", case.name);
            assert_eq!(left, case.left, "{}", case.name);
        }
        eprintln!("{} cases compared", cases.len());

        // A visitor who leaves while the update waits: the move and its record are still made.
        let case = cases
            .iter()
            .find(|case| case.name == "race: touched, not moved")
            .unwrap();
        run(&mut admin, &wipe).await;
        run(&mut admin, &case.sql[0]).await;
        run(&mut admin, "BEGIN").await;
        run(&mut admin, case.hold.as_ref().unwrap()).await;
        let mut watcher = PgConnection::connect(&url).await.unwrap();
        tokio::select! {
            _ = answer(&db, case) => panic!("did not wait"),
            () = until_blocked(&mut watcher, "left") => {}
        }
        run(&mut admin, "COMMIT").await;
        assert!(db.shutdown(Duration::from_secs(5)).await);
        let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(state))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(left, case.left);
    }
}

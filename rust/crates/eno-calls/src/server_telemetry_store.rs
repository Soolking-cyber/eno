//! `src/lib/calls/server/telemetry-store.ts`; unit `area:calls#3`, note `area-calls-3.md`.

use eno_base::calls_types::CallRole;
use eno_db::{Db, DbError, sqlx};
use js_compat::json;
use serde_json::Value;

use crate::telemetry::{Summary, contains_ip_like, role_name};

/// Stores one summary, once per call, side and number: a repeat keeps the first row and is `true` as well. `false` when it was refused: a
/// wrong shape, another call's id, or the other side's role. What is stored is the parsed summary, never the body.
///
/// `call_id` as Postgres prints it: the body's id is compared letter by letter.
pub async fn store_telemetry(
    db: &Db,
    call_id: &str,
    role: CallRole,
    input: &Value,
) -> Result<bool, DbError> {
    let Some(summary) = Summary::parse(input) else {
        return Ok(false);
    };
    if summary.call_id != call_id || summary.role != role {
        return Ok(false);
    }
    // No summary matches today. This catches the day somebody adds a text field.
    let Some(payload) = json::stringify(&summary)
        .ok()
        .filter(|text| !contains_ip_like(text))
    else {
        return Ok(false);
    };
    let writer = db.clone();
    // The last summary comes from a phone that is leaving: it must not be cut short.
    db.run_to_end(async move {
        // Bound as text: jsonb keeps 40 and 40.0 apart, and JavaScript writes 40.
        sqlx::query(
            "INSERT INTO public.call_telemetry (call_id, role, seq, payload)
             VALUES ($1::text::uuid, $2, $3, $4::text::jsonb)
             ON CONFLICT (call_id, role, seq) DO NOTHING",
        )
        .bind(summary.call_id)
        .bind(role_name(role))
        .bind(summary.seq)
        .bind(payload)
        .execute(writer.one_write())
        .await?;
        Ok(true)
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::sqlx::{Connection, Executor, PgConnection};
    use eno_db::{DbConfig, DbErrorKind, RoleCheck};

    use super::*;

    /// `oracle/store.ts` ran the same steps with the TypeScript function on the same empty table.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn as_the_typescript_function_stores() {
        let url = std::env::var("ENO_CALLS_TEST_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::open(&config).unwrap();
        // `Db` refuses to change a table.
        let mut admin = PgConnection::connect(&url).await.unwrap();
        admin
            .execute("DELETE FROM public.call_telemetry")
            .await
            .unwrap();
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/area-calls-3-store.json"))
                .unwrap();
        let steps = recorded["steps"].as_array().unwrap();
        assert!(steps.len() > 15);
        for step in steps {
            let role = match step["role"].as_str().unwrap() {
                "caller" => CallRole::Caller,
                _ => CallRole::Callee,
            };
            let input = json::parse(step["body"].as_str().unwrap()).unwrap();
            let answer = store_telemetry(&db, step["callId"].as_str().unwrap(), role, &input).await;
            assert_eq!(answer.unwrap(), step["answer"], "{step}");
        }
        let rows: Vec<(String, String, i32, String, bool)> = sqlx::query_as(
            "SELECT call_id::text, role, seq, payload::text, abs(extract(epoch FROM now() - created_at)) < 60
             FROM public.call_telemetry ORDER BY call_id, role, seq",
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert!(rows.iter().all(|row| row.4));
        let rows = rows
            .into_iter()
            .map(|(call, role, seq, payload, _)| (call, role, seq, payload))
            .collect::<Vec<_>>();
        assert_eq!(serde_json::to_value(rows).unwrap(), recorded["rows"]);

        // A database error is an error, not a refusal.
        admin
            .execute("ALTER TABLE public.call_telemetry RENAME TO call_telemetry_away")
            .await
            .unwrap();
        let step = &steps[0];
        let input = json::parse(step["body"].as_str().unwrap()).unwrap();
        let answer = store_telemetry(
            &db,
            step["callId"].as_str().unwrap(),
            CallRole::Caller,
            &input,
        )
        .await;
        admin
            .execute("ALTER TABLE public.call_telemetry_away RENAME TO call_telemetry")
            .await
            .unwrap();
        assert_eq!(answer.unwrap_err().kind(), DbErrorKind::SchemaMismatch);
    }
}

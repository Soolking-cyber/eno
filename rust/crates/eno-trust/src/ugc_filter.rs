//! `src/lib/ugc-filter.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::app_review_gates::Gate;
use eno_base::edition::Edition;
use eno_base::severe_abuse_words::{SevereCategory, find_severe_abuse};
use eno_db::{Db, DbTime};
use js_compat::intl::{Zone, iso_day};

/// Which rules for the app stores are on.
pub use eno_base::app_review_gates::Gates as ReviewGates;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UgcSurface {
    Chat,
    Review,
    HelpComment,
    HelpPost,
}

impl UgcSurface {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Review => "review",
            Self::HelpComment => "help-comment",
            Self::HelpPost => "help-post",
        }
    }
}

const fn category_name(c: SevereCategory) -> &'static str {
    match c {
        SevereCategory::Slur => "slur",
        SevereCategory::Minors => "minors",
        SevereCategory::Solicitation => "solicitation",
        SevereCategory::Threat => "threat",
    }
}

pub const UGC_FILTER_COUNTER_PREFIX: &str = "ugc-filter:";
const COUNTER_LIVES: Duration = Duration::from_secs(400 * 24 * 60 * 60);

#[must_use]
pub fn ugc_filter_counter_key(
    day: &str,
    edition: Edition,
    s: UgcSurface,
    c: SevereCategory,
) -> String {
    let (edition, surface, category) = (edition.as_str(), s.as_str(), category_name(c));
    format!("{UGC_FILTER_COUNTER_PREFIX}{day}:{edition}:{surface}:{category}")
}

/// Whether one of the texts holds a severe word. What was refused is counted by day and kind, the text itself is kept nowhere.
pub async fn refuse_objectionable(
    db: &Db,
    gates: &ReviewGates,
    edition: Edition,
    s: UgcSurface,
    texts: &[Option<&str>],
) -> bool {
    if !gates.on(Gate::UgcSafety) {
        return false;
    }
    let Some((_, category)) = texts.iter().find_map(|text| find_severe_abuse(*text)) else {
        return false;
    };
    let day = iso_day(DbTime::now().millis() as f64, Zone::Vietnam).unwrap_or_default();
    let key = ugc_filter_counter_key(&day, edition, s, category);
    if let Err(error) = db.kv().incr_by(&key, 1, Some(COUNTER_LIVES)).await {
        tracing::error!(op = "ugc-filter.count", %error, "a refused text was not counted");
    }
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_key_of_a_counter() {
        let key = ugc_filter_counter_key(
            "2026-10-05",
            Edition::Marketplace,
            UgcSurface::HelpPost,
            SevereCategory::Slur,
        );
        assert_eq!(key, "ugc-filter:2026-10-05:marketplace:help-post:slur");
    }

    /// `oracle/db.ts` counted one refusal at each of these moments.
    #[test]
    fn the_day_turns_at_midnight_in_vietnam() {
        let mut n = 0;
        for case in cases(include_str!("../tests/fixtures/shared-lib-63-db.jsonl")) {
            if case["kind"] == "day" {
                let ms = case["ms"].as_f64().unwrap();
                let day = iso_day(ms, Zone::Vietnam).unwrap();
                assert!(
                    case["key"].as_str().unwrap().contains(&format!(":{day}:")),
                    "{case}"
                );
                n += 1;
            }
        }
        assert!(n >= 4);
    }

    /// `SHARED_LIB_63_DB="$(fleetdb shared-lib-63)"`: a throwaway database with the site's tables, which are emptied.
    async fn database() -> (Db, PgConnection) {
        let url = std::env::var("SHARED_LIB_63_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        (
            Db::open(&config).unwrap(),
            PgConnection::connect(&url).await.unwrap(),
        )
    }

    /// The rows `oracle/db.ts` wrote.
    async fn seed(admin: &mut PgConnection, case: &Value) {
        let mut sql = r#"SET session_replication_role = replica; TRUNCATE "Profile","Seller","Listing","Conversation","Notification","ForumUserBlock","Category",kv_store CASCADE"#.to_owned();
        for statement in case["sql"].as_array().unwrap() {
            sql.push(';');
            sql.push_str(statement.as_str().unwrap());
        }
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(admin)
            .await
            .unwrap();
    }

    fn cases(kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_63_FULL")
            .map(|dir| std::fs::read_to_string(format!("{dir}/db.jsonl")).unwrap());
        full.unwrap_or_else(|_| kept.to_owned())
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn as_typescript_on_an_equal_store() {
        let (db, mut admin) = database().await;
        let (mut refused, mut broken) = (0, 0);
        for case in cases(include_str!("../tests/fixtures/shared-lib-63-db.jsonl")) {
            let away = case["kind"] == "ugc-broken";
            if case["kind"] != "ugc" && !away {
                continue;
            }
            seed(&mut admin, &case).await;
            if away {
                let sql = "ALTER FUNCTION kv_incrby(text,bigint,int) RENAME TO kv_away";
                sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
                broken += 1;
            }
            let gates = case["env"]["NEXT_PUBLIC_APP_REVIEW_GATES"].as_str();
            let gates = ReviewGates::parse(gates.unwrap_or_default());
            let mut got = Vec::new();
            for call in case["calls"].as_array().unwrap() {
                let Some(texts) = call[0]["texts"].as_array() else {
                    continue;
                };
                let texts: Vec<_> = texts.iter().map(Value::as_str).collect();
                let surface = [
                    UgcSurface::Chat,
                    UgcSurface::Review,
                    UgcSurface::HelpComment,
                    UgcSurface::HelpPost,
                ]
                .into_iter()
                .find(|s| call[0]["surface"] == s.as_str())
                .unwrap();
                let answer =
                    refuse_objectionable(&db, &gates, Edition::Marketplace, surface, &texts).await;
                refused += usize::from(answer);
                got.push(json!([call[0], answer]));
            }
            if away {
                let sql = "ALTER FUNCTION kv_away(text,bigint,int) RENAME TO kv_incrby";
                sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
            }
            let left: Vec<(String, Value, i32)> = sqlx::query_as(
                r#"SELECT regexp_replace(key, '\d{4}-\d\d-\d\d', 'DAY'), value, round(extract(epoch FROM expires_at - now()) / 60)::int
                    FROM kv_store ORDER BY key COLLATE "C""#,
            )
            .fetch_all(&mut admin)
            .await
            .unwrap();
            got.push(json!(["counters", left]));
            assert_eq!(Value::Array(got), case["calls"], "{}", case["env"]);
        }
        assert!(refused > 5 && broken > 0, "{refused} {broken}");
    }
}

//! What the service's login can really do, tried statement by statement on every table of the database.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use eno_db::{DbErrorKind, RoleCheck};
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection, Row};

/// One test changes a grant for a moment while another checks them all.
static GRANTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DENIED: &str = "42501";

async fn tables(owner: &mut PgConnection) -> BTreeMap<(String, String), Vec<String>> {
    let rows = sqlx::query(
        "SELECT n.nspname, c.relname, a.attname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
           JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
          WHERE c.relkind IN ('r', 'p', 'v', 'm') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname !~ '^pg_' ORDER BY 1, 2, a.attnum",
    )
    .fetch_all(owner)
    .await
    .expect("tables");
    let mut out: BTreeMap<_, Vec<String>> = BTreeMap::new();
    for r in rows {
        out.entry((r.get::<String, _>(0), r.get::<String, _>(1)))
            .or_default()
            .push(r.get::<String, _>(2));
    }
    out
}

/// The SQLSTATE of the refusal, or `None` if the server ran it. Always rolled back.
async fn attempt(db: &mut PgConnection, sql: String) -> Option<String> {
    db.execute("BEGIN").await.expect("begin");
    let result = db.execute(AssertSqlSafe(sql)).await;
    db.execute("ROLLBACK").await.expect("rollback");
    result.err().map(|e| {
        e.as_database_error()
            .and_then(|e| e.code().map(|c| c.into_owned()))
            .unwrap_or_else(|| e.to_string())
    })
}

async fn login() -> PgConnection {
    let url = std::env::var("ENO_GATE_TEST_DB")
        .expect("run scripts/db-gate/test.sh")
        .replacen("postgres@", "eno_rust_bench@", 1);
    PgConnection::connect(&url).await.expect("login")
}

/// The one file that lists the grants: table → command → columns.
fn listed() -> BTreeMap<String, BTreeMap<String, BTreeSet<String>>> {
    let file = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/db-gate/bench/grants.toml"
    ))
    .expect("grants");
    let mut out: BTreeMap<_, BTreeMap<_, BTreeSet<_>>> = BTreeMap::new();
    let mut table = None;
    for line in file.lines() {
        if let Some(name) = line
            .strip_prefix("[tables.")
            .and_then(|l| l.strip_suffix(']'))
        {
            table = Some(name.to_owned());
        } else if let (Some(table), Some((cmd, list))) = (&table, line.split_once(" = [")) {
            let columns = list
                .trim_end_matches(']')
                .split(", ")
                .map(|c| c.trim_matches('"').to_owned())
                .collect();
            out.entry(table.clone())
                .or_default()
                .insert(cmd.to_owned(), columns);
        }
    }
    out
}

#[tokio::test]
async fn nothing_outside_the_list_can_be_read_or_written() {
    let _alone = GRANTS.lock().await;
    let mut owner = common::owner().await;
    let all = tables(&mut owner).await;
    let listed = listed();
    // `DO INSTEAD NOTHING` answers an UPDATE or DELETE of the audit log for every login, without a rights check.
    let ruled: Vec<String> = sqlx::query_scalar("SELECT DISTINCT tablename::text FROM pg_rules WHERE schemaname = 'public' AND definition LIKE '%DO INSTEAD NOTHING%'")
        .fetch_all(&mut owner)
        .await
        .expect("rules");
    assert_eq!(ruled, ["compliance_audit"]);
    let mut db = login().await;
    let (mut refused, mut allowed) = (0, 0);
    // Both lists were read; how many tables have rights is the files' business.
    assert!(all.len() > 100 && listed.len() >= 7);
    for ((schema, name), columns) in &all {
        let target = format!(r#""{schema}"."{name}""#);
        let grants = (schema == "public").then(|| listed.get(name)).flatten();
        let has = |cmd: &str, column: &str| {
            grants
                .and_then(|g| g.get(cmd))
                .is_some_and(|c| c.contains(column))
        };
        for column in columns {
            for (cmd, sql) in [
                (
                    "select",
                    format!(r#"SELECT "{column}" FROM {target} LIMIT 1"#),
                ),
                (
                    "update",
                    format!(r#"UPDATE {target} SET "{column}" = NULL WHERE false"#),
                ),
                (
                    "insert",
                    format!(r#"INSERT INTO {target} ("{column}") SELECT NULL WHERE false"#),
                ),
            ] {
                let code = attempt(&mut db, sql.clone()).await;
                // A listed command may still fail for another reason, such as a generated column.
                if has(cmd, column) {
                    assert_ne!(code.as_deref(), Some(DENIED), "{sql}");
                    allowed += 1;
                } else if cmd == "update" && ruled.contains(name) {
                    assert_eq!(code, None, "{sql}");
                } else {
                    assert_eq!(code.as_deref(), Some(DENIED), "{sql}");
                    refused += 1;
                }
            }
        }
        for sql in [
            format!("DELETE FROM {target}"),
            format!("TRUNCATE {target}"),
            format!("LOCK TABLE {target} IN ACCESS EXCLUSIVE MODE"),
            format!("DROP TABLE {target}"),
            format!("ALTER TABLE {target} DISABLE ROW LEVEL SECURITY"),
            format!("CREATE POLICY p ON {target} USING (true)"),
        ] {
            let code = attempt(&mut db, sql.clone()).await;
            if code.is_none() && ruled.contains(name) && sql.starts_with("DELETE") {
                continue;
            }
            let code = code.expect("must be refused");
            assert!(["42501", "42809"].contains(&code.as_str()), "{sql}: {code}");
            refused += 1;
        }
    }
    println!(
        "{} tables: {refused} statements refused, {allowed} allowed",
        all.len()
    );
    assert!(refused > 3000 && allowed > 130);
}

#[tokio::test]
async fn the_login_cannot_raise_itself() {
    let mut db = login().await;
    for sql in [
        "CREATE TABLE public.x (a int)",
        "CREATE SCHEMA x",
        "CREATE FUNCTION public.x() RETURNS int LANGUAGE sql AS 'SELECT 1'",
        "CREATE EXTENSION hstore",
        "CREATE ROLE x",
        "ALTER ROLE eno_rust_bench BYPASSRLS",
        "ALTER ROLE eno_rust_bench SUPERUSER",
        "ALTER ROLE eno_rust_bench CONNECTION LIMIT 90",
        "SET ROLE postgres",
        "SET ROLE service_role",
        "SET SESSION AUTHORIZATION postgres",
        "SET row_security = off; SELECT id FROM \"Listing\" LIMIT 1",
        "COPY \"Category\" TO '/tmp/eno-gate'",
        "COPY \"Category\" (id) TO PROGRAM 'cat'",
        "SELECT pg_read_file('/etc/passwd')",
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'postgres'",
        "SELECT rolpassword FROM pg_authid",
        "SELECT rl_sweep()",
        "SELECT kv_keep_restore()",
        "ALTER SYSTEM SET work_mem = '1GB'",
    ] {
        let code = attempt(&mut db, sql.to_owned()).await;
        assert!(code.is_some(), "{sql} was accepted");
    }
}

/// The grants decide. If one slips in by mistake, the missing policy still hides every row.
#[tokio::test]
async fn a_mistaken_grant_shows_no_rows() {
    let _alone = GRANTS.lock().await;
    let mut owner = common::owner().await;
    let mut db = login().await;
    owner
        .execute(r#"INSERT INTO "PriceChange" (id, "listingId", "oldPrice", "newPrice") SELECT 'db-gate', id, 1, 2 FROM "Listing" LIMIT 1 ON CONFLICT DO NOTHING"#)
        .await
        .expect("a row to hide");
    owner
        .execute(r#"GRANT SELECT ON "PriceChange" TO eno_rust_bench"#)
        .await
        .expect("the mistake");
    let exists: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "PriceChange""#)
        .fetch_one(&mut owner)
        .await
        .expect("rows");
    let seen: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "PriceChange""#)
        .fetch_one(&mut db)
        .await
        .expect("allowed by the grant");
    owner
        .execute(r#"REVOKE SELECT ON "PriceChange" FROM eno_rust_bench"#)
        .await
        .expect("undo");
    assert!(exists > 0, "the owner sees rows");
    assert_eq!(seen, 0);
}

#[tokio::test]
async fn the_service_refuses_to_start_on_a_powerful_login() {
    assert_eq!(
        common::connect_as("postgres", RoleCheck::LeastPrivilege)
            .await
            .err()
            .map(|e| e.kind()),
        Some(DbErrorKind::RoleTooPowerful)
    );
    assert!(common::connect_as("postgres", RoleCheck::Off).await.is_ok());
    assert!(
        common::connect_as("eno_rust_bench", RoleCheck::LeastPrivilege)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn every_connection_carries_the_limits() {
    let db = common::service().await;
    for (name, want) in [
        ("statement_timeout", "30s"),
        ("idle_in_transaction_session_timeout", "10s"),
        ("lock_timeout", "10s"),
        ("client_connection_check_interval", "1s"),
        ("plan_cache_mode", "force_custom_plan"),
        ("search_path", "public"),
        ("application_name", "eno-axum"),
        ("TimeZone", "UTC"),
    ] {
        let got: String = sqlx::query_scalar("SELECT current_setting($1)")
            .bind(name)
            .fetch_one(&db)
            .await
            .expect("setting");
        assert_eq!(got, want, "{name}");
    }
}

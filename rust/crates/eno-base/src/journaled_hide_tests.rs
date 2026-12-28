//! `journaled_hide.rs` against what the TypeScript, through its own Prisma client, answered and left behind on the same rows.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    sql: HashMap<String, String>,
    setup: Vec<String>,
    candidates: Vec<Value>,
    bulk: usize,
    state: String,
    hide: Value,
    rows: Value,
    after_hide: String,
    between: Vec<String>,
    since: String,
    dry: Value,
    after_dry: String,
    applied: Value,
    after_apply: String,
    again: Value,
    plain: String,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-25-hide.json")).unwrap()
}

fn candidate(v: &Value) -> HideCandidate {
    let text = |key: &str| v[key].as_str().map(str::to_owned);
    HideCandidate {
        id: text("id").unwrap(),
        rule: text("rule").unwrap(),
        matched: text("matched"),
        title: text("title").unwrap(),
        expect_updated_at: text("expectUpdatedAt"),
    }
}

fn target(path: PathBuf, kind: HideKind, importer: &str) -> JournalTarget {
    JournalTarget {
        path,
        kind,
        importer: Some(importer.to_owned()),
    }
}

/// Postgres returns the rows of an UPDATE in any order.
fn short(ids: &[String]) -> Value {
    let mut ids = ids.to_vec();
    ids.sort();
    let (named, bulk): (Vec<String>, Vec<String>) =
        ids.into_iter().partition(|id| id.starts_with('l'));
    json!({ "named": named, "bulk": bulk.len(), "first": bulk.first() })
}

fn told(r: &RestoreOutcome) -> Value {
    json!({ "total": r.total, "unstamped": r.unstamped, "restorable": short(&r.restorable), "restored": short(&r.restored) })
}

/// A folder of this test run alone.
fn folder(name: &str) -> PathBuf {
    let folder = format!("eno-hide-{}-{name}", std::process::id());
    std::env::temp_dir().join(folder)
}

#[test]
fn the_journal_is_typescript_s_byte_for_byte() {
    let plain = fixture().plain;
    let journal: HideJournal = serde_json::from_str(&plain).unwrap();
    assert_eq!(journal.kind, HideKind::HideAccesstrade);
    let folder = folder("bytes");
    let path = folder.join("a/b/journal.json");
    write_journal(&path, &journal).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), plain);

    let named = HideJournal {
        importer: Some("shop".to_owned()),
        rows: Vec::new(),
        ..journal
    };
    write_journal(&path, &named).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"createdAt\": \"NOW\",\n  \"importer\": \"shop\",\n"));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_journal_that_cannot_be_written_is_an_error() {
    let folder = folder("blocked");
    fs::write(&folder, "a file").unwrap();
    let journal: HideJournal = serde_json::from_str(&fixture().plain).unwrap();
    assert!(write_journal(&folder.join("journal.json"), &journal).is_err());
    fs::remove_file(folder).unwrap();
}

async fn run(admin: &mut PgConnection, statements: &[String]) {
    for sql in statements {
        let sql = AssertSqlSafe(sql.clone());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

async fn left(admin: &mut PgConnection, state: &str) -> String {
    let sql = AssertSqlSafe(state.to_owned());
    sqlx::query_scalar(sql).fetch_one(admin).await.unwrap()
}

/// `SHARED_LIB_25_DB="$(fleetdb shared-lib-25)"`: a throwaway database with the site's tables. It is emptied.
/// Also needs `eno_run_partner_sql` (shared-lib-15).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("SHARED_LIB_25_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let f = fixture();
    assert_eq!(*SNAPSHOT_SQL, f.sql["snapshot"]);
    assert_eq!(*HIDE_SQL, f.sql["hide"]);
    assert_eq!(*RESTORABLE_SQL, f.sql["restorable"]);
    assert_eq!(*RESTORE_SQL, f.sql["restore"]);
    assert_eq!(restorable_where("$9"), f.sql["where"]);

    run(&mut admin, &f.setup).await;
    let before = left(&mut admin, &f.state).await;
    let folder = folder("db");
    let path = folder.join("a/b/journal.json");
    let mut candidates: Vec<HideCandidate> = f.candidates.iter().map(candidate).collect();
    candidates.extend((1..=f.bulk).map(|n| HideCandidate {
        id: format!("b{n:04}"),
        rule: "bulk".to_owned(),
        matched: None,
        title: "T".to_owned(),
        expect_updated_at: None,
    }));

    // Nothing to hide: no file.
    let none = target(path.clone(), HideKind::HideAdBanned, "");
    let gone = vec![candidates[2].clone(), candidates[20].clone()];
    let none = journaled_hide(&db, gone, none).await.unwrap();
    assert_eq!(none, HideOutcome::default());
    assert!(!folder.exists());

    // No journal: nothing is hidden.
    fs::write(&folder, "a file").unwrap();
    let blocked = target(path.clone(), HideKind::HideAdBanned, "");
    let blocked = journaled_hide(&db, candidates.clone(), blocked).await;
    assert!(matches!(blocked, Err(HideError::Journal(_))));
    assert_eq!(left(&mut admin, &f.state).await, before);
    fs::remove_file(&folder).unwrap();

    let import = target(path.clone(), HideKind::ImportScreenHide, "shop");
    let out = journaled_hide(&db, candidates.clone(), import)
        .await
        .unwrap();
    assert_eq!(out.journal.as_ref(), Some(&path));
    let hide = json!({ "journaled": out.journaled, "hidden": short(&out.hidden) });
    assert_eq!(hide, f.hide);
    assert_eq!(left(&mut admin, &f.state).await, f.after_hide);
    let text = fs::read_to_string(&path).unwrap();
    let mut journal: HideJournal = serde_json::from_str(&text).unwrap();
    assert_eq!(journal.rows.len(), out.journaled);
    assert_eq!(json!(journal.rows[..20]), f.rows);
    assert_eq!(journal.importer.as_deref(), Some("shop"));
    let shape = js_compat::date::parse(&journal.created_at).unwrap();
    assert_eq!(to_iso_string(shape).as_ref(), Some(&journal.created_at));

    run(&mut admin, &f.between).await;
    journal.created_at = f.since;
    for stamp in [None, Some(String::new())] {
        journal.rows.push(HideJournalRow {
            updated_at: stamp,
            ..journal.rows[0].clone()
        });
    }
    let dry = journaled_restore(&db, &journal, false).await.unwrap();
    assert_eq!(told(&dry), f.dry);
    assert_eq!(left(&mut admin, &f.state).await, f.after_dry);
    let applied = journaled_restore(&db, &journal, true).await.unwrap();
    assert_eq!(told(&applied), f.applied);
    assert_eq!(left(&mut admin, &f.state).await, f.after_apply);
    let again = journaled_restore(&db, &journal, true).await.unwrap();
    assert_eq!(told(&again), f.again);

    // The small journal, whole; an empty importer is left out.
    run(&mut admin, &f.setup).await;
    let first = candidates[..3].to_vec();
    let small = target(path.clone(), HideKind::HideAccesstrade, "");
    journaled_hide(&db, first, small).await.unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let journal: HideJournal = serde_json::from_str(&text).unwrap();
    assert_eq!(text.replace(&journal.created_at, "NOW"), f.plain);
    fs::remove_dir_all(folder).unwrap();
}

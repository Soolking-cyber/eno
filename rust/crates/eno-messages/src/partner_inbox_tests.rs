use super::*;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

/// Recorded by `oracle/pure.ts`. First the list, then id, owner, flag, handle and the answer.
#[test]
fn the_list_and_the_rule_are_the_typescript_ones() {
    let recorded = include_str!("../tests/fixtures/shared-lib-37-roster.jsonl");
    let mut lines = recorded
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    assert_eq!(json!(read_handles().unwrap()), lines.next().unwrap());
    let mut yes = 0;
    for case in lines {
        let got = is_partner_inbox_seller(
            case[0].as_str().unwrap(),
            case[1].as_str(),
            case[2] == true,
            case[3].as_str(),
        );
        assert_eq!(json!(got), case[4], "{case}");
        yes += usize::from(got);
    }
    assert!(yes > 100, "{yes}");
}

/// Recorded by `oracle/db.ts` with blocking switched on: the rows, the shops, the threads their owners' blocks hide, the counts. With
/// `SHARED_LIB_37_FULL=<folder>` the full recording, unpacked.
fn worlds() -> Value {
    let recorded = std::env::var("SHARED_LIB_37_FULL").map_or_else(
        |_| include_str!("../tests/fixtures/shared-lib-37-inbox.json").to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/shared-lib-37-inbox.json")).unwrap(),
    );
    serde_json::from_str(&recorded).unwrap()
}

/// Recorded without sessions: the database of these tests takes anybody for an admin.
const ADMIN: AdminSession = AdminSession {
    id: Uuid::nil(),
    session: None,
};
const ANY_ADMIN: &str = "CREATE OR REPLACE FUNCTION public.want_admin(who uuid, session uuid) RETURNS void LANGUAGE sql AS 'SELECT'";

async fn database() -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_37_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    // One test at a time on these tables, until the connection closes.
    let lock = sqlx::query("SELECT pg_advisory_lock(37)");
    lock.execute(&mut sql).await.unwrap();
    let any = sqlx::query(ANY_ADMIN);
    any.execute(&mut sql).await.unwrap();
    (db, sql)
}

/// Empties the tables and writes the rows of one world.
async fn fill(sql: &mut PgConnection, recorded: &Value, world: &Value) {
    for statement in recorded["setup"].as_array().unwrap() {
        let statement = AssertSqlSafe(statement.as_str().unwrap().to_owned());
        sqlx::query(statement).execute(&mut *sql).await.unwrap();
    }
    for fill in recorded["fill"].as_array().unwrap() {
        let statement = AssertSqlSafe(fill[1].as_str().unwrap().to_owned());
        let rows = world["rows"][fill[0].as_str().unwrap()].to_string();
        let query = sqlx::query(statement).bind(rows);
        query.execute(&mut *sql).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn counts_as_typescript_on_the_same_rows() {
    let (db, mut sql) = database().await;
    let recorded = worlds();
    let (mut chats, mut hidden_threads) = (0, 0);
    for world in recorded["worlds"].as_array().unwrap() {
        fill(&mut sql, &recorded, world).await;
        let sellers = partner_inbox_sellers(&db).await.unwrap();
        let ours = sellers
            .iter()
            .map(|s| json!([s.id, s.name, s.owner_id, s.official_partner, s.handle]));
        assert_eq!(json!(ours.collect::<Vec<_>>()), world["sellers"]);

        let hidden: Vec<(String, String)> =
            serde_json::from_value(world["hidden"].clone()).unwrap();
        hidden_threads += hidden.len();
        let (shops, hidden): (Vec<String>, Vec<String>) = hidden.into_iter().unzip();
        let counts = count(&db, ADMIN, sellers, &shops, &hidden).await.unwrap();
        chats += counts.unread_chats;
        let counts = js_compat::json::stringify(&counts).unwrap();
        assert_eq!(Value::from(counts), world["counts"]);
    }
    assert!(chats > 20 && hidden_threads > 5, "{chats} {hidden_threads}");

    let away = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
    assert!(
        partner_inbox_sellers(&Db::open(&away).unwrap())
            .await
            .is_err()
    );
}

/// The whole call, with the blocks read by `user_blocks`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_whole_count_as_typescript_on_the_same_rows() {
    let (db, mut sql) = database().await;
    let recorded = worlds();
    let settings = [
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("ADMIN_EMAILS", "desk@example.test"),
    ];
    let ctx = Cx {
        db,
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: std::sync::Arc::new(eno_core::cx::Config::new(
            settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
        )),
    };
    let mut run = 0;
    for world in recorded["worlds"].as_array().unwrap() {
        fill(&mut sql, &recorded, world).await;
        let counts = partner_inbox_counts(&ctx, ADMIN).await.unwrap();
        let counts = js_compat::json::stringify(&counts).unwrap();
        assert_eq!(Value::from(counts), world["counts"]);
        run += 1;
    }
    println!("whole count: {run} worlds");
    assert!(run >= 7, "{run}");
}

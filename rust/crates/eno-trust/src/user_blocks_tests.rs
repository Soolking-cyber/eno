//! `oracle/blocks.ts` and `oracle/handle.ts` ran the TypeScript: the answers and the rows left must be equal.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};

use super::*;

fn config(settings: &Value) -> Config {
    let settings = settings.as_object().unwrap().iter();
    Config::new(settings.map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned())))
}

fn id(value: &Value) -> Option<Uuid> {
    value.as_str().map(|id| Uuid::parse_str(id).unwrap())
}

#[test]
fn handles_as_typescript() {
    let person = |n: u128| Uuid::from_u128(0x4000_8000_0000_0000_0000 | n);
    let mut compared = 0;
    for line in include_str!("../tests/fixtures/shared-lib-64-handles.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let handles = BlockHandles::from_config(&config(&case["secrets"]));
        let handles = handles.as_ref();
        assert_eq!(handles.is_none(), case["missing"] != false, "{line}");
        let people =
            [(1, 2), (2, 1), (1, 3)].map(|(a, b)| handles.map(|h| h.person(person(a), person(b))));
        let shops = ["s0", "", "đ:x"].map(|shop| handles.map(|h| h.shop(person(1), shop)));
        assert_eq!(
            json!([people, shops]),
            json!([case["person"], case["shop"]])
        );
        for shape in case["shape"].as_array().unwrap() {
            assert_eq!(
                is_block_handle(shape[0].as_str().unwrap()),
                shape[1],
                "{shape}"
            );
        }
        compared += 1;
    }
    assert_eq!(compared, 6);
}

fn context(c: &Value) -> BlockContext {
    let text = |name: &str| c[name].as_str().map(str::to_owned);
    BlockContext {
        surface: match c["surface"].as_str().unwrap() {
            "chat" => BlockSurface::Chat,
            "listing" => BlockSurface::Listing,
            "storefront" => BlockSurface::Storefront,
            "settings" => BlockSurface::Settings,
            other => panic!("{other}"),
        },
        conversation_id: text("conversationId"),
        seller_id: text("sellerId"),
        listing_id: text("listingId"),
    }
}

fn said<T: serde::Serialize>(answer: Result<T, BlockError>) -> Value {
    match answer {
        Ok(answer) => json!(answer),
        Err(BlockError::Db(_)) => json!({ "error": "db" }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

async fn answer(cx: &Cx, op: &str, a: &Value) -> Value {
    let (me, other) = (id(&a["a"]), id(&a["b"]));
    let on = a["on"] == true;
    match op {
        "block" => {
            let context = context(&a["context"]);
            let done = set_user_block(cx, me.unwrap(), other.unwrap(), on, &context).await;
            said(done.map(|()| "done"))
        }
        "shop" => {
            let (shop, context) = (a["shop"].as_str().unwrap(), context(&a["context"]));
            let note = a["note"] != false;
            let done = set_seller_block(cx, me.unwrap(), shop, on, &context, note).await;
            said(done.map(|()| "done"))
        }
        "unblock" => {
            let handles = BlockHandles::from_config(&cx.config).unwrap();
            let me = me.unwrap();
            let handle = if let Some(person) = id(&a["person"]) {
                handles.person(id(&a["of"]).unwrap_or(me), person)
            } else if let Some(shop) = a["shop"].as_str() {
                handles.shop(me, shop)
            } else {
                a["handle"].as_str().unwrap().to_owned()
            };
            said(unblock_by_handle(cx, me, &handle).await)
        }
        "between" => {
            let state = match block_state_between(cx, me, other).await.unwrap() {
                BlockState::None => "none",
                BlockState::Mine => "mine",
                BlockState::Theirs => "theirs",
            };
            let between = is_blocked_between(cx, me, other).await.unwrap();
            json!([between, state, is_shop_only_block(cx, other).await.unwrap()])
        }
        "lists" => {
            let me = me.unwrap();
            json!({
                "by": profiles_blocked_by(cx, me).await.unwrap(),
                "threads": blocked_conversation_ids(cx, me).await.unwrap(),
                "hidden": hidden_seller_ids_for(cx, eno_session::admin::Own { id: me, session: Some(me) }).await.unwrap(),
                "staff": is_staff_profile(cx, me).await.unwrap(),
            })
        }
        other => panic!("{other}"),
    }
}

/// The shops bought from follow in no order in the TypeScript, so they are compared sorted; those blocked keep theirs.
async fn sort_bought(admin: &mut PgConnection, me: Option<Uuid>, lists: &mut Value) {
    let sql = r#"SELECT count(*) FROM "SellerBlock" WHERE "blockerProfileId" = $1"#;
    let blocked = sqlx::query_scalar::<_, i64>(sql).bind(me);
    let blocked = usize::try_from(blocked.fetch_one(admin).await.unwrap_or(0)).unwrap();
    let hidden = lists["hidden"].as_array_mut().unwrap();
    let from = blocked.min(hidden.len());
    hidden[from..].sort_by_key(ToString::to_string);
}

async fn run(admin: &mut PgConnection, sql: String) {
    let done = sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await;
    done.unwrap();
}

async fn seed(admin: &mut PgConnection, rows: impl Iterator<Item = &Value>) {
    let tables = "Conversation ForumUserBlock SellerBlock Feedback Seller Profile kv_store";
    for table in tables.split(' ') {
        run(admin, format!(r#"DELETE FROM "{table}""#)).await;
    }
    for row in rows {
        let table = row[0].as_str().unwrap();
        let columns = row[1].as_object().unwrap().keys();
        let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        );
        let query = sqlx::query(AssertSqlSafe(sql)).bind(row[1].to_string());
        query.execute(&mut *admin).await.unwrap();
    }
}

async fn left(admin: &mut PgConnection) -> Value {
    const ROWS: [(&str, &str); 4] = [
        (
            "people",
            r#"select "blockerProfileId" || ' ' || "blockedProfileId" from "ForumUserBlock" order by 1"#,
        ),
        (
            "shops",
            r#"select "blockerProfileId" || ' ' || "sellerId" from "SellerBlock" order by 1"#,
        ),
        (
            "notes",
            r#"select jsonb_build_array(kind, message, email, "profileId", url, "userAgent", status, abs(extract(epoch from now() at time zone 'utc' - "createdAt")) < 60)::text from "Feedback" order by 1"#,
        ),
        (
            "keys",
            "select jsonb_build_array(key, value, round(extract(epoch from expires_at - now()) / 600))::text from kv_store order by 1",
        ),
    ];
    let mut out = json!({});
    for (name, sql) in ROWS {
        let rows = sqlx::query_scalar::<_, String>(sql).fetch_all(&mut *admin);
        out[name] = json!(rows.await.unwrap());
    }
    out
}

/// Everybody who has an account, now or later: `own_shops_to_hide` answers nobody else.
pub(crate) const ALL_SIGNED_IN: &str = r#"
    CREATE OR REPLACE FUNCTION public.test_signs_in() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$
    BEGIN
      INSERT INTO auth.users (id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
      INSERT INTO auth.sessions (id, user_id) VALUES (NEW.id, NEW.id) ON CONFLICT DO NOTHING;
      RETURN NEW;
    END $$;
    DROP TRIGGER IF EXISTS test_signs_in ON public."Profile";
    CREATE TRIGGER test_signs_in AFTER INSERT ON public."Profile" FOR EACH ROW EXECUTE FUNCTION public.test_signs_in()"#;

/// `ENO_SHARED_LIB_64_DB="$(fleetdb shared-lib-64)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn blocks_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_64_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_64_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/blocks.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-64-blocks.jsonl");
    let text = full.as_deref().unwrap_or(kept);
    let text = text.replace("P#", "00000000-0000-4000-8000-0000000000");
    let mut lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    let first: Value = lines.next().unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, ALL_SIGNED_IN.to_owned()).await;
    let mut compared = 0;
    for case in lines {
        let mut settings = first[if case["on"] == true { "on" } else { "off" }].clone();
        settings["SUPABASE_SECRET_KEY"] = json!("a-secret-for-tests");
        let config_of_db = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&config_of_db).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(config(&settings)),
        };
        let more = case["seed"].as_array().unwrap();
        seed(
            &mut admin,
            first["world"].as_array().unwrap().iter().chain(more),
        )
        .await;
        let calls = case["calls"].as_array().unwrap();
        let mut gone: Vec<&str> = Vec::new();
        for (call, want) in calls.iter().zip(case["out"].as_array().unwrap()) {
            let op = call[0].as_str().unwrap();
            if op == "hide" || op == "show" {
                let what = call[1].as_str().unwrap();
                rename(&mut admin, what, op == "hide").await;
                gone.retain(|gone| *gone != what);
                if op == "hide" {
                    gone.push(what);
                }
                continue;
            }
            // The function wants the table, which every database has.
            if op == "lists" && gone.contains(&"shops") {
                continue;
            }
            let (mut got, mut want) = (answer(&cx, op, &call[1]).await, want.clone());
            if op == "lists" {
                sort_bought(&mut admin, id(&call[1]["a"]), &mut got).await;
                sort_bought(&mut admin, id(&call[1]["a"]), &mut want).await;
            }
            assert_eq!(got, want, "{call} of {case}");
            compared += 1;
        }
        for what in gone {
            rename(&mut admin, what, false).await;
        }
        assert_eq!(left(&mut admin).await, case["left"], "{case}");
    }
    assert!(compared > 200, "{compared}");
    println!("{compared} calls");
}

async fn rename(admin: &mut PgConnection, what: &str, hide: bool) {
    let table = match what {
        "shops" => "SellerBlock",
        "notes" => "Feedback",
        "keys" => "kv_store",
        other => panic!("{other}"),
    };
    let (from, to) = (table.to_owned(), format!("{table}_gone"));
    let (from, to) = if hide { (from, to) } else { (to, from) };
    run(admin, format!(r#"ALTER TABLE "{from}" RENAME TO "{to}""#)).await;
}

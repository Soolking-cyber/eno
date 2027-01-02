#![allow(clippy::unwrap_used)]

use std::{collections::HashMap, sync::Mutex};

use eno_base::review_seat_accounts::is_review_seat_email;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{Connection, PgConnection};

use super::*;

/// A recorded call of `messaging-tools.ts` against mocks: what it was given, then what it did.
#[derive(Deserialize)]
struct Case {
    tool: String,
    args: Map<String, Value>,
    emails: HashMap<String, Option<String>>,
    listing: Option<Wanted>,
    same: Option<String>,
    newest: Option<String>,
    sides: Option<Sides>,
    facts: Option<Vec<Fact>>,
    types: Option<HashMap<String, Option<String>>>,
    inbox: Option<(u16, Value)>,
    thread: Option<(u16, Value)>,
    start: Option<(u16, Value)>,
    send: Option<(u16, Value)>,
    offer: Option<(u16, Value)>,
    deny: Option<String>,
    reset: Option<i32>,
    want: Value,
    calls: Vec<Value>,
    limits: Vec<Value>,
}

const ME: &str = "00000000-0000-4000-8000-000000000001";

struct Fake<'a> {
    case: &'a Case,
    calls: Mutex<Vec<Value>>,
    limits: Mutex<Vec<Value>>,
}

impl World for Fake<'_> {
    async fn seat(&self, profile: &str) -> Result<Option<bool>, Error> {
        let email = self.case.emails.get(profile);
        Ok(email.map(|email| is_review_seat_email(email.as_deref())))
    }

    async fn listing(&self, _: &str) -> Result<Option<Wanted>, Error> {
        Ok(self.case.listing.clone())
    }

    async fn thread_of_listing(&self, _: &str, _: &str) -> Result<Option<String>, Error> {
        Ok(self.case.same.clone())
    }

    async fn newest_thread_with(&self, _: &str, _: &str) -> Result<Option<String>, Error> {
        Ok(self.case.newest.clone())
    }

    async fn sides(&self, _: &str) -> Result<Option<Sides>, Error> {
        Ok(self.case.sides.clone())
    }

    async fn facts(&self, ids: &[String]) -> Result<Vec<Fact>, Error> {
        let facts = self.case.facts.iter().flatten();
        Ok(facts.filter(|f| ids.contains(&f.id)).cloned().collect())
    }

    async fn listing_type(&self, id: &str) -> Result<Option<String>, Error> {
        let types = self.case.types.as_ref();
        Ok(types.and_then(|t| t.get(id).cloned().flatten()))
    }

    async fn route(&self, call: Call<'_>) -> (u16, Value) {
        let (kind, id, body, answer) = match call {
            Call::Inbox => ("inbox", None, None, &self.case.inbox),
            Call::Thread(id) => ("thread", Some(id), None, &self.case.thread),
            Call::Start(body) => ("start", None, Some(body), &self.case.start),
            Call::Send(id, body) => ("send", Some(id), Some(body), &self.case.send),
            Call::Offer(id, body) => ("offer", Some(id), Some(body), &self.case.offer),
        };
        self.calls.lock().unwrap().push(json!([kind, id, body]));
        answer.clone().unwrap_or((599, Value::Null))
    }

    async fn limit(&self, bucket: &str, key: &str, limit: i32) -> (bool, i32) {
        self.limits
            .lock()
            .unwrap()
            .push(json!([bucket, key, limit]));
        if self.case.deny.as_deref() == Some(bucket) {
            (false, self.case.reset.unwrap_or_default())
        } else {
            (true, 1)
        }
    }
}

/// Text as the server writes it: whole numbers without `.0`, and half an emoji (a cut text) as U+FFFD.
fn written(value: &Value) -> String {
    js_compat::json::stringify(value).unwrap()
}

async fn replay(lines: &str) -> usize {
    let mut count = 0;
    for line in lines.lines() {
        // The TypeScript cuts `last_message` in the middle of an emoji; here the half is U+FFFD.
        let case: Case = js_compat::json::parse(line)
            .and_then(serde_json::from_value)
            .unwrap();
        let fake = Fake {
            case: &case,
            calls: Mutex::default(),
            limits: Mutex::default(),
        };
        let asking = Asking {
            me: ME,
            key_id: "k1",
            issuer: "https://eno.vn",
            tool: &case.tool,
        };
        let got = match run(&fake, &asking, &case.args).await {
            Ok(ok) => json!({ "ok": ok }),
            Err(ToolFailure::Tool(e)) => json!({ "err": [e.code, e.message] }),
            Err(other) => json!({ "internal": format!("{other:?}") }),
        };
        let got = js_compat::json::parse(&written(&got)).unwrap();
        assert_eq!(got, case.want, "{line}");
        let calls = fake.calls.into_inner().unwrap();
        let calls = js_compat::json::parse(&written(&calls.into())).unwrap();
        assert_eq!(calls, Value::from(case.calls.clone()), "{line}");
        assert_eq!(fake.limits.into_inner().unwrap(), case.limits, "{line}");
        count += 1;
    }
    count
}

#[tokio::test]
async fn the_recorded_calls() {
    let kept = include_str!("../tests/fixtures/shared-lib_mcp-3-calls.jsonl");
    assert!(replay(kept).await >= 60);
    // The whole recording, unpacked, when a path to it is given.
    if let Ok(path) = std::env::var("ENO_MCP3_FULL") {
        let full = std::fs::read_to_string(path).unwrap();
        println!("replayed {}", replay(&full).await);
    }
}

#[test]
fn the_arguments_as_zod_parses_them() {
    let lines = include_str!("../tests/fixtures/shared-lib_mcp-3-args.jsonl");
    let mut count = 0;
    for line in lines.lines() {
        let (tool, raw, want): (String, Value, Value) = serde_json::from_str(line).unwrap();
        let got = match parse_messaging_args(&tool, &raw) {
            Ok(ok) => json!({ "ok": ok }),
            Err(err) => json!({ "err": err }),
        };
        assert_eq!(got, want, "{line}");
        count += 1;
    }
    assert_eq!(count, 144);
}

#[test]
fn the_offer_bounds() {
    let lines = include_str!("../tests/fixtures/shared-lib_mcp-3-offers.jsonl");
    let mut count = 0;
    for line in lines.lines() {
        let (amount, price, role, want): (f64, Option<f64>, String, Option<String>) =
            serde_json::from_str(line).unwrap();
        let role = if role == "seller" {
            Role::Seller
        } else {
            Role::Buyer
        };
        assert_eq!(offer_problem(amount, price, role), want, "{line}");
        count += 1;
    }
    assert_eq!(count, 552);
    assert!(offer_problem(f64::NAN, Some(1.0), Role::Buyer).is_some());
    assert!(offer_problem(20_000.0, Some(f64::NAN), Role::Buyer).is_some());
}

#[test]
fn the_six_tools() {
    let tools = messaging_tools();
    let got: Vec<_> = tools
        .iter()
        .map(|t| {
            let a = &t.def.annotations;
            let hints = [
                a.read_only_hint,
                a.destructive_hint,
                a.idempotent_hint,
                a.open_world_hint,
            ];
            (t.def.name, t.def.scope.as_str(), hints, t.def.retired.len())
        })
        .collect();
    let read = [true, false, true, false];
    let send = [false, true, false, true];
    let want = [
        ("list_conversations", "messages:read", read, 0),
        ("get_conversation", "messages:read", read, 0),
        ("contact_seller", "messages:write", send, 2),
        ("send_message", "messages:write", send, 2),
        ("make_offer", "messages:write", send, 0),
        (
            "decline_offer",
            "messages:write",
            [false, true, true, true],
            0,
        ),
    ];
    assert_eq!(got, want);
    assert_eq!(tools[3].def.retired[0].0, "offer_amount");
    assert!(tools[5].input["required"].is_array() && tools[5].output["properties"].is_object());
}

#[test]
fn the_handler_can_run_on_any_thread() {
    fn send<T: Send>(_: T) {}
    fn check(cx: &Cx, auth: &ApiAuth) {
        send(call_messaging_tool(
            cx,
            auth,
            "list_conversations",
            Map::new(),
        ));
    }
    let _ = check;
}

/// The ids and moments of new rows are each side's own: numbered in the order they appear.
fn renumbered(text: &str) -> String {
    let mut ids: Vec<String> = Vec::new();
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars().chain(['\n']) {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.') {
            word.push(c);
            continue;
        }
        // An address ends in its id.
        let (head, tail) = word.rsplit_once(':').unwrap_or(("", &word));
        if word.len() == 24 && word.ends_with('Z') && word.starts_with("20") {
            out.push_str("<time>");
        } else if tail.len() >= 24
            && tail.starts_with('c')
            && tail.chars().all(char::is_alphanumeric)
        {
            let at = ids.iter().position(|id| id == tail).unwrap_or_else(|| {
                ids.push(tail.to_owned());
                ids.len() - 1
            });
            out.push_str(head);
            out.push_str(&format!("<id{at}>"));
        } else {
            out.push_str(&word);
        }
        word.clear();
        out.push(c);
    }
    out
}

/// `ENO_MCP3_DB` is `W/bin/fleetdb shared-lib_mcp-3`; it is emptied. The same calls on the same rows as `oracle/e2e.ts` made with the
/// real chat routes: the same answers, messages, unread counts and budgets.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_tools_on_a_database_as_typescript_leaves_it() {
    let url = std::env::var("ENO_MCP3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/shared-lib_mcp-3-seed.sql");
    sqlx::raw_sql(seed).execute(&mut owner).await.unwrap();
    let sessions = r#"DELETE FROM auth.sessions; INSERT INTO auth.users(id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
        INSERT INTO auth.sessions(id, user_id) SELECT id, id FROM "Profile""#;
    sqlx::raw_sql(sessions).execute(&mut owner).await.unwrap();
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let config = Config::new(settings.map(|(n, v)| (n.to_owned(), v.to_owned())));
    let db = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::open(&db).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    let kept = Kept::default();
    let flow = include_str!("../tests/fixtures/shared-lib_mcp-3-flow.json");
    let calls: Vec<(String, String, Map<String, Value>)> = serde_json::from_str(flow).unwrap();
    let (mut conversation, mut offer) = (Value::Null, Value::Null);
    let mut answers = Vec::new();
    for (who, tool, raw) in calls {
        let args: Map<String, Value> = raw
            .into_iter()
            .map(|(key, value)| match value.as_str() {
                Some("$0") => (key, conversation.clone()),
                Some("$offer") => (key, offer.clone()),
                _ => (key, value),
            })
            .collect();
        let auth = ApiAuth {
            key_id: "k1".to_owned(),
            seller_id: String::new(),
            profile_id: who.clone(),
        };
        let me = Uuid::try_parse(&who).unwrap();
        // The seed's people have a session each, with their own id.
        let got = match call_with(&cx, &kept, &auth, (me, Some(me)), &tool, &args).await {
            Ok(ok) => json!({ "ok": ok }),
            Err(ToolFailure::Tool(e)) => json!({ "err": [e.code, e.message] }),
            Err(other) => json!({ "internal": format!("{other:?}") }),
        };
        if conversation.is_null() {
            conversation = got["ok"]["conversation_id"].clone();
        }
        if let Some(list) = got["ok"]["messages"].as_array() {
            let pending = list
                .iter()
                .rev()
                .find(|m| m["offer"]["status"] == "pending" && m["from"] == "them");
            if let Some(pending) = pending {
                offer = pending["id"].clone();
            }
        }
        answers.push(got);
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
    let state: String = sqlx::query_scalar(
        r#"SELECT json_build_object(
          'messages', (SELECT json_agg(x) FROM (SELECT c."listingId" AS listing, m."senderProfileId" AS sender, m.kind, m.body,
              m."offerAmount" AS amount, m."offerStatus" AS status FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
              ORDER BY m."createdAt", m.id) x),
          'conversations', (SELECT json_agg(x) FROM (SELECT "listingId" AS listing, "buyerUnread" AS buyer, "sellerUnread" AS seller,
              "lastMessageText" AS last FROM "Conversation" ORDER BY "listingId") x),
          'budgets', (SELECT json_agg(x) FROM (SELECT name, sum(count)::int AS count FROM rl_window GROUP BY name ORDER BY name) x)
        )::text"#,
    )
    .fetch_one(&mut owner)
    .await
    .unwrap();
    let state = js_compat::json::parse(&state).unwrap();
    let want = include_str!("../tests/fixtures/shared-lib_mcp-3-flow.out.json");
    let want = js_compat::json::parse(want).unwrap();
    let got = json!({ "answers": answers, "state": state });
    let got = js_compat::json::parse(&written(&got)).unwrap();
    for (at, (got, want)) in got["answers"]
        .as_array()
        .unwrap()
        .iter()
        .zip(want["answers"].as_array().unwrap())
        .enumerate()
    {
        let (got, want) = (written(got), written(want));
        assert_eq!(renumbered(&got), renumbered(&want), "call {at}");
    }
    assert_eq!(renumbered(&written(&got)), renumbered(&written(&want)));
}

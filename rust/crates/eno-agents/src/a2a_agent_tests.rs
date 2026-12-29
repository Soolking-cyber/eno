//! Expected values from TypeScript: `oracle/rec.ts` of the unit (the card, `requestedVersion`, `handleA2A` over a scripted
//! runner, and `searchRunner` over the real tools).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::Mutex;

use axum::http::HeaderValue;
use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::cx::{Config, Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{BoxFuture, Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;

use super::*;

const CASES: [&str; 4] = [
    include_str!("../tests/fixtures/shared-lib_a2a-1-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_a2a-1-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_a2a-1-3.jsonl"),
    include_str!("../tests/fixtures/shared-lib_a2a-1-4.jsonl"),
];
const CARDS: &str = include_str!("../tests/fixtures/shared-lib_a2a-1-cards.jsonl");
const RUNNER: &str = include_str!("../tests/fixtures/shared-lib_a2a-1-runner.jsonl");

fn rows(text: &str) -> impl Iterator<Item = Value> + '_ {
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

fn printed<T: Serialize>(value: &T) -> String {
    js_compat::json::stringify(value).unwrap()
}

fn site_of(origin: &str) -> Site {
    Site::from_config(&Config::new([(
        "NEXT_PUBLIC_APP_URL".to_owned(),
        origin.to_owned(),
    )]))
}

#[test]
fn the_card_is_that_of_the_typescript() {
    let mut compared = 0;
    for row in rows(CARDS).chain(rows(CASES[0]).filter(|row| row[0] == "card")) {
        let card = agent_card(&site_of(row[1].as_str().unwrap()));
        let body = printed(&card);
        assert_eq!(body, row[2].as_str().unwrap());
        assert_eq!(
            eno_oauth::web_bot_auth::document_etag(&body),
            row[3].as_str().unwrap()
        );
        compared += 1;
    }
    assert_eq!(compared, 4);
}

/// The script of one case stands for the search tools.
struct Scripted<'a> {
    script: &'a Value,
    calls: Mutex<Vec<Value>>,
    spent: Mutex<u64>,
}

impl Runner for Scripted<'_> {
    async fn allow_call(&self) -> bool {
        *self.spent.lock().unwrap() += 1;
        self.script["allow"] != false
    }

    async fn tool(&self, name: &str, args: &Map<String, Value>) -> Result<Value, SearchError> {
        self.calls.lock().unwrap().push(json!([name, args]));
        match &self.script["error"] {
            Value::Null => Ok(self.script["result"].clone()),
            Value::String(_) => Err(SearchError::Internal(Error::Other("boom".to_owned()))),
            thrown => {
                let code = [
                    "not_found",
                    "invalid_input",
                    "not_available",
                    "internal_error",
                    "other",
                ]
                .into_iter()
                .find(|code| thrown[0] == *code)
                .unwrap();
                let message = thrown[1].as_str().unwrap().to_owned();
                Err(SearchError::Tool(SearchToolError { code, message }))
            }
        }
    }
}

/// The two random ids, checked and replaced as the recording replaced them.
fn without_ids(mut out: Value) -> Value {
    let Some(mut message) = out.get_mut("result") else {
        return out;
    };
    if message.get("message").is_some_and(Value::is_object) {
        message = &mut message["message"];
    }
    for key in ["messageId", "contextId"] {
        let Some(id) = message.get(key).and_then(Value::as_str) else {
            continue;
        };
        if uuid::Uuid::parse_str(id).is_ok_and(|u| u.get_version_num() == 4)
            && id.len() == 36
            && id == id.to_ascii_lowercase()
        {
            message[key] = "<uuid>".into();
        }
    }
    out
}

#[tokio::test]
async fn versions_and_requests_answer_as_typescript() {
    let site = site_of("https://eno.vn/");
    let (mut versions, mut calls) = (0, 0);
    let mut wrong = Vec::new();
    for case in CASES.iter().flat_map(|text| rows(text)) {
        match case[0].as_str().unwrap() {
            "card" => {}
            "version" => {
                versions += 1;
                let mut headers = HeaderMap::new();
                if let Some(value) = case[1].as_str() {
                    // As `Headers` holds them: one byte for each character.
                    let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
                    headers.insert("a2a-version", HeaderValue::from_bytes(&bytes).unwrap());
                }
                let got = requested_version(&headers, case[2].as_str(), case[3].get(0));
                let got = match got {
                    Ok(A2aVersion::V03) => json!("0.3"),
                    Ok(A2aVersion::V10) => json!("1.0"),
                    Err(unsupported) => json!({ "unsupported": unsupported }),
                };
                if got != case[4] {
                    wrong.push(format!("{case} got {got}"));
                }
            }
            "rpc" => {
                calls += 1;
                let v = if case[2] == "1.0" {
                    A2aVersion::V10
                } else {
                    A2aVersion::V03
                };
                let run = Scripted {
                    script: &case[3],
                    calls: Mutex::default(),
                    spent: Mutex::default(),
                };
                let out = handle_a2a(&case[1], v, &site, &run).await;
                let got = printed(&out.map(without_ids));
                let asked = Value::Array(run.calls.into_inner().unwrap());
                let spent = run.spent.into_inner().unwrap();
                if got != printed(&case[4])
                    || printed(&asked) != printed(&case[5])
                    || spent != case[6].as_u64().unwrap()
                {
                    wrong.push(format!(
                        "{}\n got {got} {asked} {spent}\n want {} {} {}",
                        case[1], case[4], case[5], case[6]
                    ));
                }
            }
            other => panic!("{other}"),
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
    assert_eq!(versions + calls + 1, 411, "{versions} {calls}");
}

struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        unreachable!("no ads are asked")
    }
}

/// What TypeScript's `searchRunner` answers before it needs a row, over a database that is never asked.
#[tokio::test]
async fn the_search_runner_refuses_and_lists_as_typescript() {
    // Nothing listens: a query would fail the test.
    let url = "postgres://nobody@127.0.0.1:1/none";
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            "https://eno.vn".to_owned(),
        )])),
    };
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db, &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let run = search_runner(SearchDeps::new(&cx, scope, feeds), || async { true });
    assert!(run.allow_call().await);

    // The route hands this future to a server that moves it between threads.
    fn sendable<T: Send>(_: &T) {}
    let site = site_of("https://eno.vn");
    let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "SendMessage",
        "params": { "message": { "parts": [{ "text": "categories" }] } } });
    let answer = handle_a2a(&msg, A2aVersion::V10, &site, &run);
    sendable(&answer);
    let answer = answer.await.unwrap();
    assert_eq!(
        answer["result"]["message"]["parts"][1]["data"]["skill"],
        "categories"
    );

    let mut compared = 0;
    for case in rows(RUNNER) {
        let got = run
            .tool(case[0].as_str().unwrap(), case[1].as_object().unwrap())
            .await;
        let got = match got {
            Ok(out) => json!({ "ok": out }),
            Err(SearchError::Tool(e)) => json!({ "err": [e.code, e.message] }),
            Err(e) => panic!("{e}"),
        };
        assert_eq!(printed(&got), printed(&case[2]), "{case}");
        compared += 1;
    }
    assert_eq!(compared, 11);
}

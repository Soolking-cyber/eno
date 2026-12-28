//! Expected values are what `docs-tools.ts` answered (`w/shared-lib_mcp-2/oracle/x.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;

use super::*;

fn rows(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The rows of a kept recording and, when `ENO_MCP2_FULL` names the unpacked `oracle/full/all.jsonl.gz`, those of the whole one too.
fn recorded(name: &str, kept: &str) -> Vec<Value> {
    let mut all = rows(kept);
    if let Ok(path) = std::env::var("ENO_MCP2_FULL") {
        let full = std::fs::read_to_string(path).unwrap();
        let of_this = full.lines().filter_map(|line| line.strip_prefix(name));
        let more = of_this.map(|line| serde_json::from_str(line.trim_start()).unwrap());
        let before = all.len();
        all.extend(more);
        println!("{name}: {} of the whole recording", all.len() - before);
        assert!(all.len() >= 2 * before, "{name}");
    }
    all
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

const IDS: [&str; 4] = ["llms", "agents", "auth", "pricing"];
const PATHS: [&str; 4] = ["/llms.txt", "/agents.md", "/auth.md", "/pricing.md"];
const ORIGIN: &str = "https://eno.vn";

/// The four documents as `set` describes them; a document it does not name is a 404.
fn stand_ins(set: &Value) -> Vec<Source> {
    IDS.iter()
        .zip(PATHS)
        .map(|(&id, path)| {
            let spec = set.get(id).cloned().unwrap_or(json!({ "status": 404 }));
            let load = async move {
                if spec["reject"] == true {
                    return Err("x".to_owned());
                }
                let status = u16::try_from(spec["status"].as_u64().unwrap_or(200)).unwrap();
                let body = if spec["badRead"] == true {
                    Err("y".to_owned())
                } else {
                    Ok(spec["body"].as_str().unwrap_or("").to_owned())
                };
                Ok((status, body))
            };
            Source {
                id,
                path,
                load: Box::pin(load),
            }
        })
        .collect()
}

#[test]
fn search_as_typescript() {
    let cases = recorded(
        "shared-lib_mcp-2-search.jsonl",
        include_str!("../tests/fixtures/shared-lib_mcp-2-search.jsonl"),
    );
    assert!(cases.len() > 100);
    for row in cases {
        let docs: Vec<Doc> = row["docs"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, pair)| Doc {
                id: IDS[i],
                title: text(&pair[0]).to_owned(),
                url: format!("u{i}"),
                text: text(&pair[1]).to_owned(),
            })
            .collect();
        let limit = usize::try_from(row["limit"].as_u64().unwrap()).unwrap();
        let hits = search_docs(&docs, text(&row["q"]), limit);
        assert_eq!(serde_json::to_value(hits).unwrap(), row["out"], "{row}");
    }
}

#[tokio::test]
async fn titles_as_typescript() {
    for row in recorded(
        "shared-lib_mcp-2-title.jsonl",
        include_str!("../tests/fixtures/shared-lib_mcp-2-title.jsonl"),
    ) {
        let set = json!({ "auth": { "body": row["text"] } });
        let docs = DocsCache::default()
            .load(ORIGIN, 0, || stand_ins(&set))
            .await;
        assert_eq!(docs[0].title, text(&row["title"]), "{row}");
        assert_eq!(docs[0].text, text(&row["out"]), "{row}");
    }
}

#[tokio::test]
async fn which_documents_and_for_how_long_as_typescript() {
    for row in recorded(
        "shared-lib_mcp-2-load.jsonl",
        include_str!("../tests/fixtures/shared-lib_mcp-2-load.jsonl"),
    ) {
        let cache = DocsCache::default();
        for step in row["steps"].as_array().unwrap() {
            let now = 1_000_000 + step["at"].as_i64().unwrap();
            let mut loaded = false;
            let docs = cache
                .load(ORIGIN, now, || {
                    loaded = true;
                    stand_ins(&row["srcs"])
                })
                .await;
            let got: Vec<Value> = docs.iter().map(|d| json!([d.id, d.title, d.url])).collect();
            assert_eq!(loaded, step["loaded"] == true, "{row} {step}");
            assert_eq!(Value::Array(got), step["docs"], "{row} {step}");
        }
    }
}

#[test]
fn arguments_as_typescript() {
    for row in recorded(
        "shared-lib_mcp-2-args.jsonl",
        include_str!("../tests/fixtures/shared-lib_mcp-2-args.jsonl"),
    ) {
        let tool = DocsTool::by_name(text(&row["name"])).unwrap();
        let got = tool.parse_args(row.get("args"));
        let expected = match row.get("ok") {
            Some(ok) => Ok(text(ok).to_owned()),
            None => Err(text(&row["err"]).to_owned()),
        };
        assert_eq!(got, expected, "{row}");
    }
    assert!(DocsTool::by_name("delete_everything").is_none());
    assert!(DocsTool::by_name("").is_none());
}

#[tokio::test]
async fn handlers_as_typescript() {
    let small: Value =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_mcp-2-sets.json")).unwrap();
    let big = json!({
        "llms": { "body": format!("# big\n{}😀tail", "a".repeat(59993)) },
        "agents": { "body": "b".repeat(60000) },
        "auth": { "body": "c".repeat(60001) },
        "pricing": { "body": format!("{}z", "é".repeat(60000)) },
    });
    let sets = [small, big];
    for row in recorded(
        "shared-lib_mcp-2-calls.jsonl",
        include_str!("../tests/fixtures/shared-lib_mcp-2-calls.jsonl"),
    ) {
        let tool = DocsTool::by_name(text(&row["name"])).unwrap();
        let set = &sets[usize::try_from(row["set"].as_u64().unwrap()).unwrap()];
        let arg = tool.parse_args(row.get("args")).unwrap();
        let loaded = AtomicUsize::new(0);
        let cache = DocsCache::default();
        let docs = async {
            loaded.fetch_add(1, Ordering::SeqCst);
            cache.load(ORIGIN, 0, || stand_ins(set)).await
        };
        let got = tool.handle(&arg, docs).await;
        assert_eq!(loaded.into_inner() == 1, row["loaded"] == true, "{row}");
        match got {
            Ok(mut found) => {
                if let Some(long) = found["text"].as_str().filter(|t| utf16_len(t) > 1000) {
                    let length = utf16_len(long);
                    let head = utf16_slice(long, 0, Some(20));
                    let tail = utf16_slice(long, -20, None);
                    found["text"] = json!(format!("{length}:{head}|{tail}"));
                }
                assert_eq!(found.to_string(), text(&row["out"]), "{row}");
            }
            Err(refusal) => {
                assert_eq!(refusal.code, text(&row["code"]), "{row}");
                assert_eq!(refusal.message, text(&row["message"]), "{row}");
            }
        }
    }
}

#[tokio::test]
async fn one_load_for_all_who_wait_and_it_outlives_its_caller() {
    let cache = DocsCache::default();
    let built = Arc::new(AtomicUsize::new(0));
    let (open, gate) = watch::channel(false);
    let slow = || {
        let (built, mut gate) = (built.clone(), gate.clone());
        vec![Source {
            id: "agents",
            path: "/agents.md",
            load: Box::pin(async move {
                built.fetch_add(1, Ordering::SeqCst);
                gate.wait_for(|open| *open).await.unwrap();
                Ok((200, Ok("# A".to_owned())))
            }),
        }]
    };
    // The first caller gives up while the load runs.
    let first = tokio::time::timeout(
        std::time::Duration::from_millis(20),
        cache.load("o", 5, slow),
    );
    assert!(first.await.is_err());
    let release = async {
        tokio::task::yield_now().await;
        open.send(true).unwrap();
    };
    let (a, b, ()) = tokio::join!(cache.load("p", 5, slow), cache.load("q", 5, slow), release);
    assert_eq!(
        (a[0].url.as_str(), b[0].url.as_str()),
        ("o/agents.md", "o/agents.md")
    );
    assert_eq!(cache.load("r", 6, slow).await[0].title, "A");
    assert_eq!(built.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_builder_that_panics_loses_its_own_document() {
    let mut list = stand_ins(&json!({ "llms": { "body": "# L" }, "auth": { "body": "# X" } }));
    list[0].load = Box::pin(async { panic!("builder") });
    let (docs, failed) = fetch_docs(ORIGIN, list).await;
    assert!(failed);
    assert_eq!(docs.iter().map(|d| d.id).collect::<Vec<_>>(), ["auth"]);
}

fn cx() -> Cx {
    let url = "postgres://nobody@127.0.0.1:9/none";
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            ORIGIN.to_owned(),
        )])),
    }
}

async fn real() -> Vec<(&'static str, String)> {
    let docs = DocsCache::default()
        .load(ORIGIN, 0, || sources(&cx()))
        .await;
    docs.iter().map(|d| (d.id, d.title.clone())).collect()
}

#[tokio::test]
async fn the_real_documents() {
    let docs = real().await;
    for (id, title) in [
        ("llms", "eno.vn"),
        (
            "auth",
            "eno.vn auth.md — authentication for the Partner API",
        ),
        ("pricing", "eno.vn pricing"),
    ] {
        assert!(docs.contains(&(id, title.to_owned())), "{docs:?}");
    }
}

#[tokio::test]
#[ignore = "waits for shared:app/md/agents#1"]
async fn the_real_agents_document() {
    let docs = real().await;
    assert_eq!(docs.iter().map(|d| d.0).collect::<Vec<_>>(), IDS);
    assert_eq!(docs[1].1, "eno.vn for agents");
}

#[test]
fn descriptors_are_the_two_tools() {
    let names: Vec<&str> = docs_tool_descriptors()
        .iter()
        .map(|d| text(&d["name"]))
        .collect();
    assert_eq!(names, ["search_docs", "get_doc"]);
}

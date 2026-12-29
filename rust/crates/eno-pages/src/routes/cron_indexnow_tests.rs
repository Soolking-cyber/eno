//! The route with a given collector, a stand-in engine and a throwaway database, against what the TypeScript route did with
//! the same (`oracle/route.test.ts`); and the router's own answers, which touch nothing.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, header};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use js_compat::order::compare_utf16;
use tower::ServiceExt;

use super::*;
use crate::cron_indexnow_collect::Child;

#[path = "../cron_indexnow_stand_in.rs"]
mod stand_in;
use stand_in::{Answer, Engine, cases, fnv};

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn cx(db: Db, settings: &[(&str, &str)]) -> Cx {
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        )),
    }
}

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

#[tokio::test]
async fn refusals_touch_nothing() {
    // Nothing listens here: an answer other than these would be a 500.
    let db = open("postgresql://nobody@127.0.0.1:1/none");
    let routes = routes().with_state(cx(db, &[("CRON_SECRET", "t")]));
    for (method, uri, key, status, body) in [
        (Method::GET, PATH, None, 401, r#"{"error":"forbidden"}"#),
        (
            Method::GET,
            PATH,
            Some("Bearer no"),
            401,
            r#"{"error":"forbidden"}"#,
        ),
        (Method::HEAD, PATH, Some("Bearer t"), 405, ""),
        (Method::POST, PATH, Some("Bearer t"), 405, ""),
        (Method::OPTIONS, PATH, None, 204, ""),
        (
            Method::GET,
            "/api/cron/indexnow?dry=maybe",
            Some("Bearer t"),
            400,
            r#"{"error":"bad_request"}"#,
        ),
        (
            Method::GET,
            "/api/cron/indexnow?dry=1",
            Some("Bearer t"),
            200,
            r#"{"skipped":"no_key"}"#,
        ),
    ] {
        let mut request = Request::builder().method(method.clone()).uri(uri);
        if let Some(key) = key {
            request = request.header(header::AUTHORIZATION, key);
        }
        let answer = routes
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(answer.status().as_u16(), status, "{method} {uri}");
        let got = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(got, body.as_bytes(), "{method} {uri}");
    }
}

/// `JSON.stringify` with every object's names sorted.
fn canon(value: &Value) -> String {
    match value {
        Value::Array(list) => {
            let list: Vec<String> = list.iter().map(canon).collect();
            format!("[{}]", list.join(","))
        }
        Value::Object(map) => {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort_by(|a, b| compare_utf16(a, b));
            let fields: Vec<String> = names
                .into_iter()
                .map(|n| format!("{}:{}", canon(&Value::from(n.as_str())), canon(&map[n])))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        other => js_compat::json::stringify(other).unwrap(),
    }
}

fn short(text: String) -> String {
    if text.encode_utf16().count() <= 600 {
        return text;
    }
    format!("fnv:{}", fnv(&text))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn collected(step: &Value) -> Collected {
    let spec = step["urls"].as_array().unwrap();
    let mut urls = indexmap::IndexMap::new();
    for u in spec {
        if u.as_array().unwrap().len() == 2 {
            urls.insert(text(&u[0]), text(&u[1]));
        } else {
            for i in u[2].as_i64().unwrap()..u[3].as_i64().unwrap() {
                urls.insert(format!("https://eno.vn{}{i}", text(&u[1])), text(&u[4]));
            }
        }
    }
    Collected {
        urls,
        frozen: step["frozen"]
            .as_array()
            .unwrap()
            .iter()
            .map(text)
            .collect(),
        children: vec![Child {
            path: "/sitemaps/pages.xml".to_owned(),
            locs: spec.len(),
        }],
    }
}

/// `CRON_INDEXNOW_DB` is a database of `fleetdb`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_answers() {
    let url = std::env::var("CRON_INDEXNOW_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = open(&url);
    let engine = Engine::start();
    let scenarios = cases(include_bytes!(
        "../../tests/fixtures/cron-indexnow-route.jsonl.gz"
    ));
    let mut steps = 0;
    for (i, scenario) in scenarios.iter().enumerate() {
        for name in [SNAPSHOT_KEY, HOLD_KEY, LEASE_KEY] {
            db.kv().delete(name).await.unwrap();
        }
        for (j, step) in scenario.as_array().unwrap().iter().enumerate() {
            let at = format!("scenario {i} step {j}: {}", step["query"]);
            for (name, value) in step["pre"].as_object().unwrap() {
                if value.is_null() {
                    db.kv().delete(name).await.unwrap();
                } else {
                    db.kv().set(name, value, None).await.unwrap();
                }
            }
            let key = step["env"]["INDEXNOW_KEY"].as_str().unwrap_or(KEY);
            let cx = cx(
                db.clone(),
                &[
                    ("CRON_SECRET", "t"),
                    ("INDEXNOW_KEY", key),
                    ("INDEXNOW_ENDPOINT", &engine.url),
                ],
            );
            engine.answer(vec![Answer {
                status: step["statuses"][0]
                    .as_u64()
                    .map(|s| u16::try_from(s).unwrap()),
                body: text(&step["detail"]).into_bytes(),
            }]);
            let mut headers = HeaderMap::new();
            if let Some(auth) = step["auth"].as_str() {
                headers.insert(header::AUTHORIZATION, auth.trim_end().parse().unwrap());
            }
            let query = text(&step["query"]);
            let query = query.strip_prefix('?').map(str::to_owned);
            let collect = {
                let (db, step) = (db.clone(), step.clone());
                async move {
                    if step["steal"] == true {
                        db.kv()
                            .set(LEASE_KEY, &"someone-elses-token", None)
                            .await
                            .unwrap();
                    }
                    match step["throws"].as_str() {
                        Some(message) => Err(SourceError {
                            message: message.to_owned(),
                        }),
                        None => Ok(collected(&step)),
                    }
                }
            };
            let now = DbTime::from_millis(step["now"].as_i64().unwrap()).unwrap();
            let answer = respond(cx, query, headers, collect, move || now).await;
            assert_eq!(
                u64::from(answer.status().as_u16()),
                step["status"].as_u64().unwrap(),
                "{at}"
            );
            let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
            // The text of a failed call is the runtime's own (decision 15).
            let body = String::from_utf8(body.to_vec())
                .unwrap()
                .replace("\"not reached\"", "\"fetch failed\"");
            assert_eq!(short(body), text(&step["body"]), "{at}");
            let posts: Vec<String> = engine.posts().into_iter().map(|p| short(p.1)).collect();
            assert_eq!(serde_json::to_value(posts).unwrap(), step["posts"], "{at}");
            let mut kept = Vec::new();
            for name in [SNAPSHOT_KEY, HOLD_KEY, LEASE_KEY] {
                let value = db.kv().get::<Value>(name).await.unwrap();
                kept.push(value.map(|v| short(canon(&v))));
            }
            assert_eq!(serde_json::to_value(kept).unwrap(), step["kv"], "{at}");
            steps += 1;
        }
    }
    assert!(steps > 700, "{steps}");
}

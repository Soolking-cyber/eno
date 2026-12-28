//! Every expected value is a recording of the TypeScript (`fleet/w/shared-lib-1/oracle/x.ts`). `ENO_FULL=<folder>` runs the same
//! tests over the full recording, unpacked there.

#![allow(clippy::unwrap_used)]

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use serde_json::json;

use super::*;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/accesstrade_crawl"
);

fn recording(file: &str) -> Vec<Value> {
    let folder = std::env::var("ENO_FULL").unwrap_or_else(|_| FIXTURES.to_owned());
    let text = std::fs::read_to_string(format!("{folder}/{file}.jsonl")).unwrap();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| js_compat::json::parse(l).unwrap())
        .collect()
}

pub(crate) fn cases(file: &str, group: &str) -> Vec<Value> {
    let found: Vec<Value> = recording(file)
        .into_iter()
        .filter(|c| c["group"].as_str().unwrap().starts_with(group))
        .collect();
    assert!(!found.is_empty(), "no case {file} {group}");
    found
}

fn page_of(name: &str) -> String {
    std::fs::read_to_string(format!("{FIXTURES}/{name}")).unwrap()
}

fn js(v: &Value) -> String {
    js_compat::json::stringify(v).unwrap()
}

/// The scenarios of `reads-<kind>*`.
pub(crate) fn scenarios(kind: &str) -> Vec<Value> {
    let files: &[&str] = match kind {
        "hh" => &["reads-hh", "reads-hh-random", "reads-hh-long"],
        "sd" => &["reads-sd"],
        _ => &["reads-price"],
    };
    files.iter().flat_map(|f| recording(f)).collect()
}

enum Answer {
    Reply(u16, Option<String>, String),
    Error(String),
}

/// The fake shop of one scenario, its clock and what was asked of both.
pub(crate) struct Fake {
    routes: Mutex<HashMap<String, VecDeque<std::sync::Arc<Answer>>>>,
    calls: Mutex<Vec<Value>>,
    now: Mutex<i64>,
    step: i64,
    pub(crate) held: Vec<String>,
}

const START: i64 = 1_000_000;

impl Fake {
    pub(crate) fn of(case: &Value) -> Self {
        let pages = case["pages"].as_array().unwrap();
        let answer = |r: &Value| {
            std::sync::Arc::new(if let Some(status) = r.as_u64() {
                Answer::Reply(u16::try_from(status).unwrap(), None, String::new())
            } else if let Some(page) = r.get("page") {
                let body = &pages[usize::try_from(page.as_u64().unwrap()).unwrap()];
                Answer::Reply(200, None, body.as_str().unwrap().to_owned())
            } else if let Some(error) = r.get("error") {
                Answer::Error(error.as_str().unwrap().to_owned())
            } else {
                let status = u16::try_from(r["status"].as_u64().unwrap()).unwrap();
                Answer::Reply(
                    status,
                    r["location"].as_str().map(str::to_owned),
                    String::new(),
                )
            })
        };
        let routes = case["routes"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(url, replies)| {
                let replies = replies.as_array().unwrap().iter().map(answer).collect();
                (url.clone(), replies)
            })
            .collect();
        Self {
            routes: Mutex::new(routes),
            calls: Mutex::new(Vec::new()),
            now: Mutex::new(START),
            step: case["step"].as_i64().unwrap(),
            held: case["held"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect(),
        }
    }

    pub(crate) fn log(&self) -> Value {
        Value::Array(self.calls.lock().unwrap().clone())
    }
}

impl Sleeper for Fake {
    fn sleep(&self, ms: u64) -> BoxFuture<'_, ()> {
        self.calls.lock().unwrap().push(json!(["sleep", ms]));
        *self.now.lock().unwrap() += i64::try_from(ms).unwrap();
        Box::pin(async {})
    }

    fn now_ms(&self) -> i64 {
        *self.now.lock().unwrap()
    }
}

impl PageTransport for Fake {
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<PageReply, String>> {
        self.calls.lock().unwrap().push(json!(["get", url]));
        *self.now.lock().unwrap() += self.step;
        let answer = self.routes.lock().unwrap().get_mut(url).map(|q| {
            if q.len() > 1 {
                q.pop_front().unwrap()
            } else {
                q[0].clone()
            }
        });
        let out = match answer.as_deref() {
            None => Ok(PageReply {
                status: 404,
                location: None,
                body: String::new(),
            }),
            Some(Answer::Reply(status, location, body)) => Ok(PageReply {
                status: *status,
                location: location.clone(),
                body: body.clone(),
            }),
            Some(Answer::Error(e)) => Err(e.clone()),
        };
        Box::pin(async { out })
    }
}

fn read_shape(r: &CrawlRead) -> Value {
    let rows: Vec<Value> = r
        .rows
        .values()
        .map(|r| {
            json!({ "sku": r.sku, "name": r.name, "price": r.price, "url": r.url, "inStock": r.in_stock, "images": r.images, "desc": r.desc })
        })
        .collect();
    json!({
        "rows": rows, "unknown": r.unknown, "skippedNew": r.skipped_new, "newSkus": r.new_skus, "complete": r.complete,
        "shelfProven": r.shelf_proven,
        "log": { "pages": r.log.pages, "failed": r.log.failed, "fatal": r.log.fatal, "reason": r.log.reason },
    })
}

async fn replay(kind: &str) {
    for case in scenarios(kind) {
        let fake = Fake::of(&case);
        let opts = CrawlOpts {
            deadline_ms: case["deadline"].as_i64().unwrap_or(START + 100_000_000),
            with_photos: case["withPhotos"].as_bool().unwrap(),
            held: &fake.held,
            transport: &fake,
            delay_ms: 7,
            sleeper: &fake,
        };
        let read = if kind == "hh" {
            read_hoang_ha_used(&opts).await
        } else {
            read_shop_dunk_used(&opts).await
        };
        let got = match read {
            Ok(read) => read_shape(&read),
            Err(e) => json!({ "throws": e.to_string() }),
        };
        assert_eq!(js(&got), js(&case["out"]), "{}", case["name"]);
        assert_eq!(fake.log(), case["calls"], "{}", case["name"]);
    }
}

#[tokio::test]
async fn hoang_ha_is_read_request_for_request_as_typescript_reads_it() {
    replay("hh").await;
}

#[tokio::test]
async fn shop_dunk_is_read_request_for_request_as_typescript_reads_it() {
    replay("sd").await;
}

#[test]
fn text_functions_answer_as_typescript() {
    for c in cases("text", "new") {
        let title = c["in"].as_str().unwrap();
        assert_eq!(json!(is_new_goods_title(title)), c["out"], "{title:?}");
    }
    for c in cases("text", "imei") {
        let s = c["in"].as_str().unwrap();
        assert_eq!(json!(strip_imei(s)), c["out"], "{s:?}");
    }
    for c in cases("text", "gone") {
        let status = u16::try_from(c["in"][0].as_u64().unwrap()).unwrap();
        let got = is_hoang_ha_model_gone(status, c["in"][1].as_str());
        assert_eq!(json!(got), c["out"], "{}", c["in"]);
    }
    for c in cases("text", "next") {
        let got = hoang_ha_next_page(c["in"].as_str().unwrap());
        assert_eq!(js(&json!(got)), js(&c["out"]), "{}", c["in"]);
    }
    for c in cases("text", "listing") {
        let got = is_hoang_ha_listing(c["in"].as_str().unwrap());
        assert_eq!(json!(got), c["out"], "{}", c["in"]);
    }
}

/// JavaScript's `/i` without `/u` folds no letter above U+007F to an ASCII one (`ı`, `ſ`, `K`); `regress` does.
#[test]
fn letters_that_only_look_ascii_fold_as_in_typescript() {
    let lines = recording("folds");
    let mut wrong = Vec::new();
    for c in &lines[1..] {
        let base = lines[0][usize::try_from(c["base"].as_u64().unwrap()).unwrap()].as_str();
        let at = usize::try_from(c["at"].as_u64().unwrap()).unwrap();
        let cut = usize::try_from(c["cut"].as_u64().unwrap()).unwrap();
        let chars: Vec<char> = base.unwrap().chars().collect();
        let mut s: String = chars[..at].iter().collect();
        s.push_str(c["put"].as_str().unwrap());
        s.extend(&chars[at + cut..]);
        let got = match c["f"].as_str().unwrap() {
            "imei" => json!(strip_imei(&s)),
            "title" => json!(is_new_goods_title(&s)),
            _ => {
                let units: Vec<Value> = parse_hoang_ha_units(&s)
                    .unwrap()
                    .iter()
                    .map(|(sku, u)| {
                        json!([
                            sku,
                            u.as_ref().map(hoang_ha_desc),
                            u.as_ref().map(|u| &u.name)
                        ])
                    })
                    .collect();
                json!({ "next": hoang_ha_next_page(&s), "units": units, "gallery": parse_hoang_ha_gallery(&s) })
            }
        };
        if js(&got) != js(&c["out"]) {
            wrong.push(format!(
                "{s}\n  got  {}\n  want {}",
                js(&got),
                js(&c["out"])
            ));
        }
    }
    assert!(lines.len() > 100);
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn edited(c: &Value) -> String {
    if let Some(html) = c["html"].as_str() {
        return html.to_owned();
    }
    let page = page_of(c["file"].as_str().unwrap());
    c["edits"].as_array().unwrap().iter().fold(page, |page, e| {
        page.replace(e[0].as_str().unwrap(), e[1].as_str().unwrap())
    })
}

fn thrown<T>(r: Result<T, CrawlError>, ok: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => ok(v),
        Err(e) => json!({ "throws": e.to_string() }),
    }
}

#[test]
fn hoang_ha_pages_parse_as_typescript() {
    for c in recording("hh") {
        if c["group"] == "clean" {
            let got = thrown(plain(c["in"].as_str().unwrap()), |s| json!(s));
            assert_eq!(got, c["out"], "{}", c["in"]);
            continue;
        }
        let html = edited(&c);
        let units = thrown(parse_hoang_ha_units(&html), |units| {
            units
                .into_iter()
                .map(|(sku, u)| {
                    let u = u.map(|u| {
                        json!({ "name": u.name, "price": u.price, "url": u.url, "badges": u.badges, "spec": u.spec,
                            "warranty": u.warranty, "store": u.store, "thumb": u.thumb, "desc": hoang_ha_desc(&u) })
                    });
                    json!([sku, u])
                })
                .collect()
        });
        let got = json!({
            "cats": parse_hoang_ha_category_links(&html), "models": parse_hoang_ha_model_links(&html),
            "ids": parse_hoang_ha_unit_ids(&html), "listing": is_hoang_ha_listing(&html), "next": hoang_ha_next_page(&html),
            "units": units, "gallery": parse_hoang_ha_gallery(&html),
        });
        assert_eq!(js(&got), js(&c["out"]), "{} {}", c["file"], c["edits"]);
    }
}

#[test]
fn shop_dunk_pages_parse_as_typescript() {
    for c in recording("sd") {
        let html = edited(&c);
        let got = if c["group"].as_str().unwrap().contains("shelf") {
            let page = u32::try_from(c["arg"].as_u64().unwrap()).unwrap();
            thrown(parse_shop_dunk_shelf(&html, page), |s| {
                json!(s.map(|s| {
                    let models: Vec<Value> = s.models.iter().map(|(id, units)| json!({ "id": id, "units": units })).collect();
                    json!({ "totalModels": s.total_models, "totalUnits": s.total_units, "totalPages": s.total_pages, "models": models })
                }))
            })
        } else {
            thrown(
                parse_shop_dunk_model(&html, c["arg"].as_str().unwrap()),
                |m| {
                    json!(m.map(|m| {
                    let grades: Vec<Value> = m
                        .grades
                        .iter()
                        .map(|g| {
                            json!({ "id": g.id, "name": g.name, "units": g.units, "price": g.price, "unit": g.unit,
                                "images": g.images, "desc": g.desc })
                        })
                        .collect();
                    json!({ "name": m.name, "listed": m.listed, "grades": grades })
                }))
                },
            )
        };
        assert_eq!(js(&got), js(&c["out"]), "{} {}", c["file"], c["edits"]);
    }
}

#[tokio::test]
async fn the_transport_asks_once_and_follows_nothing() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut asked = Vec::new();
        for answer in [
            "HTTP/1.1 301 Moved\r\nLocation: /kho-san-pham-cu/a\r\nContent-Length: 4\r\n\r\ngone",
            "HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n\u{feff}M\u{e1}y",
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            let mut piece = [0; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut piece).await.unwrap();
                assert!(n > 0);
                head.extend_from_slice(&piece[..n]);
            }
            asked.push(String::from_utf8(head).unwrap().to_ascii_lowercase());
            socket.write_all(answer.as_bytes()).await.unwrap();
        }
        asked
    });
    let fetch = Fetch::inside(eno_fetch::HangUp::Fails, &[&origin]).unwrap();
    let transport = FetchTransport(&fetch);
    let moved = transport.get(&format!("{origin}/x")).await.unwrap();
    assert_eq!(
        (moved.status, moved.location.as_deref(), moved.body.as_str()),
        (301, Some("/kho-san-pham-cu/a"), "")
    );
    let page = transport.get(&format!("{origin}/y")).await.unwrap();
    assert_eq!((page.status, page.body.as_str()), (200, "Máy"));
    let asked = server.await.unwrap();
    assert!(asked[0].contains("accept: text/html\r\n"));
    assert!(asked[0].contains(&format!("user-agent: {}\r\n", UA.to_ascii_lowercase())));
}

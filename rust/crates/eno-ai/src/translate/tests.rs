//! Replays what `oracle/x.ts` recorded from TypeScript: the same texts, rows and provider answers must give the same answers,
//! the same calls in the same order, the same log lines and the same rows. The language detector is another unit's: its answers
//! are recorded ones.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;

use eno_db::{DbConfig, RoleCheck};

use super::*;

/// The lines of every fixture file whose name starts so.
fn fixture(name: &str) -> Vec<Value> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut out = Vec::new();
    for part in 0.. {
        let Ok(text) = std::fs::read_to_string(format!("{dir}/{name}-{part}.jsonl")) else {
            break;
        };
        out.extend(text.lines().map(|l| serde_json::from_str(l).unwrap()));
    }
    assert!(!out.is_empty(), "{name}");
    out
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|t| match t.as_array() {
            // ['rep', letter, times]
            Some(rep) => s(&rep[1]).repeat(usize::try_from(rep[2].as_u64().unwrap()).unwrap()),
            None => s(t).to_owned(),
        })
        .collect()
}

#[derive(Default)]
struct World {
    boxed: Value,
    gemini: Value,
    queue: VecDeque<Value>,
    brief: bool,
    trace: Vec<Value>,
}

/// `{ values, rejects }` of `localTranslate`.
fn read_local(answer: &Value) -> LocalResult {
    let values = answer.get("values").and_then(Value::as_array);
    let rejects = answer.get("rejects").and_then(Value::as_object);
    LocalResult {
        values: values
            .into_iter()
            .flatten()
            .map(|v| v.as_str().map(str::to_owned))
            .collect(),
        rejects: rejects
            .into_iter()
            .flatten()
            .map(|(reason, n)| (reason.clone(), n.as_u64().unwrap_or(0)))
            .collect(),
    }
}

struct Fake {
    world: Arc<Mutex<World>>,
    words: HashMap<String, (Option<&'static str>, usize)>,
}

fn shown(brief: bool, texts: &[String]) -> Value {
    if brief {
        json!([
            texts.len(),
            texts.iter().map(|t| text::utf16_len(t)).sum::<usize>()
        ])
    } else {
        json!(texts)
    }
}

impl Neighbours for Fake {
    fn detect(&self, t: &str) -> Option<&'static str> {
        self.words
            .get(&hash(t))
            .unwrap_or_else(|| panic!("no word {t:?}"))
            .0
    }
    fn undiacriticked_run(&self, t: &str) -> usize {
        self.words.get(&hash(t)).unwrap().1
    }
    fn gemini_configured(&self) -> bool {
        !self.world.lock().unwrap().gemini.is_null()
    }
    fn gemini<'a>(
        &'a self,
        texts: &'a [String],
        target: &'a str,
        wait: Duration,
    ) -> Boxed<'a, Option<Vec<String>>> {
        Box::pin(async move {
            let mut w = self.world.lock().unwrap();
            let line = json!([
                "gm",
                shown(w.brief, texts),
                target,
                u64::try_from(wait.as_millis()).unwrap()
            ]);
            w.trace.push(line);
            let skip = match w.gemini.as_str() {
                Some("echo") => 0,
                Some("short") => 1,
                _ => return None,
            };
            Some(
                texts
                    .iter()
                    .skip(skip)
                    .map(|t| format!("[gm]{t}"))
                    .collect(),
            )
        })
    }
    fn box_configured(&self) -> bool {
        !self.world.lock().unwrap().boxed.is_null()
    }
    fn box_translate<'a>(
        &'a self,
        texts: &'a [String],
        source: &'a str,
        target: &'a str,
        timeout_ms: Option<i64>,
        interactive: bool,
        short_ok: bool,
    ) -> Boxed<'a, Option<LocalResult>> {
        Box::pin(async move {
            let mut w = self.world.lock().unwrap();
            let line = json!([
                "box",
                shown(w.brief, texts),
                source,
                target,
                timeout_ms,
                interactive,
                short_ok
            ]);
            w.trace.push(line);
            if w.boxed["down"]
                .as_array()
                .is_some_and(|down| down.iter().any(|d| d == source))
            {
                return None;
            }
            let mut rejects = Map::new();
            let values = texts
                .iter()
                .map(|t| {
                    for rule in w.boxed["refuse"].as_array().into_iter().flatten() {
                        if t.contains(s(&rule[0])) {
                            let n = rejects.get(s(&rule[1])).and_then(Value::as_u64);
                            rejects.insert(s(&rule[1]).into(), (n.unwrap_or(0) + 1).into());
                            return None;
                        }
                    }
                    Some(format!("[mt:{source}>{target}]{t}"))
                })
                .collect::<Vec<_>>();
            Some(read_local(&json!({ "values": values, "rejects": rejects })))
        })
    }
}

/// Azure on this machine.
fn serve(stream: TcpStream, world: &Mutex<World>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let path = line.split(' ').nth(1).unwrap().to_owned();
    let (mut length, mut region, mut key, mut kind) = (0, Value::Null, false, String::new());
    loop {
        let mut head = String::new();
        reader.read_line(&mut head).unwrap();
        let Some((name, value)) = head.trim_end().split_once(": ") else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap(),
            "content-type" => kind = value.to_owned(),
            "ocp-apim-subscription-region" => region = value.into(),
            "ocp-apim-subscription-key" => key = value == "k",
            _ => {}
        }
    }
    assert!(key);
    assert_eq!(kind, "application/json; charset=UTF-8");
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    let sent: Vec<String> = serde_json::from_str::<Vec<Value>>(&body)
        .unwrap()
        .iter()
        .map(|t| s(&t["Text"]).to_owned())
        .collect();
    let answer = {
        let mut w = world.lock().unwrap();
        let seen = if w.brief {
            shown(true, &sent)
        } else {
            body.into()
        };
        w.trace.push(json!(["az", path, region, seen]));
        w.queue
            .pop_front()
            .unwrap_or_else(|| json!({ "b": "ECHO" }))
    };
    let mut stream = stream;
    let out = match s(&answer["b"]) {
        "DROP" => return,
        "ECHO" => Value::from(
            sent.iter()
                .map(|t| json!({ "translations": [{ "text": format!("[az]{t}") }] }))
                .collect::<Vec<_>>(),
        )
        .to_string(),
        other => other.to_owned(),
    };
    let after = answer["h"]
        .as_str()
        .map_or(String::new(), |h| format!("retry-after: {h}\r\n"));
    let status = answer["s"].as_u64().unwrap_or(200);
    write!(
        stream,
        "HTTP/1.1 {status} X\r\n{after}content-length: {}\r\nconnection: close\r\n\r\n{out}",
        out.len()
    )
    .unwrap();
}

fn azure_server(world: Arc<Mutex<World>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            serve(stream.unwrap(), &world);
        }
    });
    address
}

struct Pure {
    words: HashMap<String, (Option<&'static str>, usize)>,
    titles: HashMap<(String, Option<String>), bool>,
}

fn pure() -> Pure {
    let mut words = HashMap::new();
    let mut titles = HashMap::new();
    for line in fixture("translate-pure") {
        match s(&line[0]) {
            "word" => {
                let lang = line[2][0]
                    .as_str()
                    .map(|l| &*Box::leak(l.to_owned().into_boxed_str()));
                let run = usize::try_from(line[2][1].as_u64().unwrap()).unwrap();
                words.insert(s(&line[1]).to_owned(), (lang, run));
            }
            "title" => {
                let title_vi = line[2].as_str().map(str::to_owned);
                titles.insert(
                    (s(&line[1]).to_owned(), title_vi),
                    line[3].as_bool().unwrap(),
                );
            }
            _ => {}
        }
    }
    Pure { words, titles }
}

#[test]
fn pure_answers_as_typescript() {
    let (mut spelled, mut machine) = (0, 0);
    for line in fixture("translate-pure") {
        match s(&line[0]) {
            "spelled" => {
                let ours = spelled_place(s(&line[1]), s(&line[2]));
                assert_eq!(ours.as_deref(), line[3].as_str(), "{line}");
                spelled += 1;
            }
            "machine" => {
                assert_eq!(written_by_machine(s(&line[1])), line[2], "{line}");
                machine += 1;
            }
            _ => {}
        }
    }
    assert!(spelled > 250 && machine > 10, "{spelled} {machine}");
    // What `Number(retry-after)` makes of a header.
    for (header, ms) in [
        ("", 800),
        ("0", 800),
        ("-1", 800),
        ("Wed, 21 Oct 2015 07:28:00 GMT", 800),
        ("1.5", 1500),
        (" 2 ", 2000),
        ("0x3", 3000),
        ("Infinity", 5000),
        ("3600", 5000),
    ] {
        assert_eq!(retry_wait(header, 1), Duration::from_millis(ms), "{header}");
    }
}

async fn rows(db: &Db) -> Vec<(String, String, String, String)> {
    sqlx::query_as(r#"SELECT hash, target, value, id FROM "Translation""#)
        .fetch_all(db)
        .await
        .unwrap()
}

/// `admin` may clear and fill the table, `db` has the rights of the service.
async fn replay(admin: &Db, db: &Db, case: &Value, pure: &Pure) -> usize {
    let name = s(&case["name"]);
    sqlx::query(r#"DELETE FROM "Translation""#)
        .execute(admin.one_write())
        .await
        .unwrap();
    let mut seeds = HashSet::new();
    for row in case["rows"].as_array().unwrap() {
        seeds.insert(s(&row[3]).to_owned());
        sqlx::query(
            r#"INSERT INTO "Translation" (id, hash, target, value) VALUES ($1, $2, $3, $4)"#,
        )
        .bind(s(&row[3]))
        .bind(hash(s(&row[0])))
        .bind(s(&row[1]))
        .bind(s(&row[2]))
        .execute(admin.one_write())
        .await
        .unwrap();
    }
    let world = Arc::new(Mutex::new(World {
        boxed: case["box"].clone(),
        gemini: case["gm"].clone(),
        queue: case["az"].as_array().unwrap().iter().cloned().collect(),
        brief: case["brief"] == true,
        trace: Vec::new(),
    }));
    let endpoint = azure_server(world.clone());
    let azure = Azure::new(
        (case["key"] == true).then_some("k"),
        (case["key"] == true).then_some("southeastasia"),
        Some(&endpoint),
    );
    let fake = Fake {
        world: world.clone(),
        words: pure.words.clone(),
    };
    let translator = Translator::with(db.clone(), azure, Arc::new(fake));

    let mut steps = 0;
    for (n, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        let at = format!("{name} step {n}");
        world.lock().unwrap().trace.clear();
        LOGGED.with(|log| log.borrow_mut().clear());
        let target = step["target"].as_str().unwrap_or_default();
        let texts = step.get("texts").map(strings).unwrap_or_default();
        let mut ret = Value::Null;
        match s(&step["fn"]) {
            "batch" => {
                let o = &step["opts"];
                let opts = BatchOpts {
                    cached_only: o["cachedOnly"] == true,
                    refresh_broken_templates: o["refreshBrokenTemplates"] == true,
                    skip_write: o["skipWrite"] == true,
                    source_hint: o["sourceHint"].as_array().map(|pairs| {
                        pairs
                            .iter()
                            .map(|p| (s(&p[0]).to_owned(), s(&p[1]).to_owned()))
                            .collect()
                    }),
                    source: o["source"].as_str(),
                };
                let mut stats = Stats::default();
                let out = translator
                    .translate_batch(&texts, target, opts, Some(&mut stats))
                    .await
                    .unwrap();
                let sorted = |set: &HashSet<String>| {
                    let mut list: Vec<&String> = set.iter().collect();
                    list.sort();
                    json!(list)
                };
                if case["brief"] == true {
                    ret = hash(&js_json::stringify(&out).unwrap()).into();
                    let ours = json!([
                        stats.provider_failed,
                        stats.failed.len(),
                        stats.refused.len()
                    ]);
                    assert_eq!(ours, step["stats"], "{at}");
                } else {
                    ret = json!(out);
                    let ours = json!([
                        stats.provider_failed,
                        sorted(&stats.failed),
                        sorted(&stats.refused)
                    ]);
                    assert_eq!(ours, step["stats"], "{at}");
                }
            }
            "stats" => {
                ret = json!(translator.uncached_stats(&texts, target).await.unwrap());
            }
            "warm" => translator.warm_translations(&texts).await,
            "cached" => {
                let langs = step["langs"]
                    .as_array()
                    .map(|l| l.iter().map(s).collect::<Vec<_>>());
                let checked = step["checked"] == true;
                let out = translator
                    .cached_translations(&texts, langs.as_deref(), true, checked)
                    .await
                    .unwrap();
                ret = json!(out);
            }
            "saved" => {
                ret = json!(translator.saved_translations(&texts, target).await.unwrap());
            }
            _ => {
                let cards = step["cards"].as_array().unwrap().clone();
                let out = localize(db, cards, step["lang"].as_str(), |title, title_vi| {
                    pure.titles[&(title.to_owned(), title_vi.map(str::to_owned))]
                })
                .await;
                // As text: `titleI18n` goes where JavaScript puts it.
                assert_eq!(
                    js_json::stringify(&out).unwrap(),
                    js_json::stringify(&step["ret"]).unwrap(),
                    "{at}"
                );
                ret = json!(out);
            }
        }
        assert_eq!(ret, step["ret"], "{at}");
        let trace = std::mem::take(&mut world.lock().unwrap().trace);
        assert_eq!(Value::from(trace), step["trace"], "{at}");
        let logs = LOGGED.with(|log| json!(*log.borrow()));
        assert_eq!(logs, step["logs"], "{at}");
        assert_eq!(
            translator.azure_usable(now_ms()),
            step["usable"] == true,
            "{at}"
        );
        steps += 1;
    }

    if case["brief"] != true {
        let mut left: Vec<_> = rows(db)
            .await
            .into_iter()
            .map(|(hashed, target, value, id)| {
                let mut engine = hash(&format!("{hashed}|{target}"));
                engine.truncate(24);
                let made = !seeds.contains(&id) && id != format!("c{engine}");
                assert!(!made || (id.len() == 25 && id.starts_with('c')), "{id}");
                let id = if made { "new".to_owned() } else { id };
                [hashed, target, value, id]
            })
            .collect();
        left.sort_by_key(|r| format!("{}{}", r[0], r[1]));
        assert_eq!(json!(left), case["after"], "{name}");
    }
    steps
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_typescript() {
    let url = std::env::var("ENO_FLEET_DB_URL").expect("ENO_FLEET_DB_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let admin = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The rights of `oracle/grants.toml` and no more; `role.mjs --apply` made the login.
    let login = url.replacen("//postgres@", "//eno_rust_lib_31@", 1);
    let db = Db::open(&DbConfig::new(&login).unwrap()).unwrap();
    let pure = pure();
    let (mut cases, mut steps) = (0, 0);
    for case in fixture("translate-keyed")
        .iter()
        .chain(&fixture("translate-keyless"))
    {
        steps += replay(&admin, &db, case, &pure).await;
        cases += 1;
    }
    assert!(cases == 67 && steps == 128, "{cases} {steps}");

    // With the hour's budget used up, warming asks nobody.
    for _ in 0..WARM_GLOBAL_HOURLY {
        db.rate_limit_strict(
            "warm-translate-global",
            "global",
            WARM_GLOBAL_HOURLY,
            Window::hours(1),
        )
        .await;
    }
    let world = Arc::new(Mutex::new(World {
        gemini: "echo".into(),
        ..World::default()
    }));
    let fake = Fake {
        world: world.clone(),
        words: HashMap::new(),
    };
    let translator = Translator::with(db.clone(), None, Arc::new(fake));
    translator
        .warm_translations(&["Sofa for sale".to_owned()])
        .await;
    assert!(world.lock().unwrap().trace.is_empty());
    println!("{cases} scenarios, {steps} steps");
}

/// While the database fails (`oracle/down.ts`): the strict readers and the batches hand the error on, the others answer without the rows
/// and still spell the places. A server that hangs up on every connection stands in for it.
#[tokio::test]
async fn a_failing_database_as_typescript() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = reads.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            seen.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    let config = DbConfig::new(&format!("postgresql://nobody@127.0.0.1:{port}/none")).unwrap();
    let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
    let world = Arc::new(Mutex::new(World {
        gemini: "echo".into(),
        ..World::default()
    }));
    let fake = Fake {
        world: world.clone(),
        words: pure().words,
    };
    let translator = Translator::with(db.clone(), None, Arc::new(fake));
    let mut compared = 0;
    for case in fixture("translate-down") {
        reads.store(0, Ordering::SeqCst);
        let target = case["target"].as_str().unwrap_or_default();
        let texts = case.get("texts").map(strings).unwrap_or_default();
        let got = match s(&case["fn"]) {
            "cached" => {
                let langs = case["langs"]
                    .as_array()
                    .map(|l| l.iter().map(s).collect::<Vec<_>>());
                translator
                    .cached_translations(
                        &texts,
                        langs.as_deref(),
                        case["strict"] == true,
                        case["checked"] == true,
                    )
                    .await
                    .map(|out| json!(out))
            }
            "saved" => translator
                .saved_translations(&texts, target)
                .await
                .map(|out| json!(out)),
            "batch" => translator
                .translate_batch(&texts, target, BatchOpts::default(), None)
                .await
                .map(|out| json!(out)),
            "stats" => translator
                .uncached_stats(&texts, target)
                .await
                .map(|out| json!(out)),
            "localize" => {
                let cards = case["cards"].as_array().unwrap().clone();
                Ok(json!(
                    localize(&db, cards, case["lang"].as_str(), |_, _| true).await
                ))
            }
            // The hour's budget cannot be counted either, which refuses as a used up one does.
            _ => {
                translator.warm_translations(&texts).await;
                reads.store(0, Ordering::SeqCst);
                Ok(Value::Null)
            }
        };
        match got {
            Ok(got) => assert_eq!(Some(&got), case.get("ret"), "{case}"),
            Err(_) => assert_eq!(case["throws"], true, "{case}"),
        }
        assert_eq!(
            reads.load(Ordering::SeqCst) > 0,
            case["read"] == true,
            "{case}"
        );
        assert_eq!(
            world.lock().unwrap().trace.len() as u64,
            case["asked"].as_u64().unwrap(),
            "{case}"
        );
        compared += 1;
    }
    assert!(compared > 90, "{compared}");
}

/// A handler and a job hold these across threads. Never called: compiling is the check.
#[allow(dead_code)]
fn futures_are_send(translator: &Translator, db: &Db) {
    fn send<T: Send>(_: T) {}
    send(translator.translate_batch(&[], "", BatchOpts::default(), None));
    send(translator.uncached_stats(&[], ""));
    send(translator.warm_translations(&[]));
    send(cached_translations(db, &[], None, false, false));
    send(saved_translations(db, &[], ""));
    send(localize_listing_titles::<Value>(db, Vec::new(), None));
}

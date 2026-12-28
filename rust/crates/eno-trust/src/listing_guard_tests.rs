//! What the TypeScript answered (`w/shared-lib-26/oracle/{pure,db}.ts`). `SHARED_LIB_26_FULL=<folder>` reads the large recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::HangUp;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::listing_guard_copy::is_listing_guard_code;

/// The database tests of this unit empty the same tables.
pub(crate) static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `formatMoneyFull(price, '₫', 'en')`, whose own file is another unit's (shared:lib#67).
fn money(price: f64, currency: &str, locale: MoneyLocale) -> String {
    assert_eq!((currency, locale), ("₫", MoneyLocale::En));
    let digits = js_compat::number::to_string(js_compat::number::round(price));
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out + " đ"
}

fn cases() -> Vec<Value> {
    let text = match std::env::var("SHARED_LIB_26_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/guard.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/shared-lib-26-guard.jsonl").to_owned(),
    };
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn jev(url: &str, money: Money) -> Jev {
    let config = Config::new([("TYPESAFE_API_KEY".to_owned(), " test-key ".to_owned())]);
    Jev {
        url: format!("{url}/v1/systemone"),
        limit: Duration::from_millis(400),
        money,
        ..Jev::new(&config, Fetch::inside(HangUp::Fails, &[url]).unwrap())
    }
}

#[test]
fn as_the_typescript() {
    let jev = jev("http://127.0.0.1:1", money);
    let mut seen = 0;
    for case in cases() {
        let c = &case;
        let (from, got) = match c[0].as_str().unwrap() {
            "guardcopy" => {
                let all = ListingGuardCode::ALL.map(|code| json!([code, code.refusal()]));
                (1, json!([all]))
            }
            "code" => (2, json!([is_listing_guard_code(c[1].as_str().unwrap())])),
            "floor" => {
                // NaN is null in JSON.
                let price = c[2].as_f64().unwrap_or(f64::NAN);
                (
                    3,
                    json!([price_floor_problem(c[1].as_str().unwrap(), price)]),
                )
            }
            "post" => {
                let l: GuardListing = serde_json::from_value(c[1].clone()).unwrap();
                let post = Post::of(&l);
                (2, json!([post.free_problem(), jev.state(&post)]))
            }
            other => panic!("{other}"),
        };
        assert_eq!(
            got.as_array().unwrap(),
            &c.as_array().unwrap()[from..],
            "{case}"
        );
        seen += 1;
    }
    assert!(seen > 130, "{seen}");
    for code in ListingGuardCode::ALL {
        assert_eq!(json!(code), code.as_str());
    }
}

#[test]
fn the_words_for_jev_with_the_real_price() {
    let jev = jev("http://127.0.0.1:1", format_money_full);
    for case in cases().iter().filter(|case| case[0] == "post") {
        let l: GuardListing = serde_json::from_value(case[1].clone()).unwrap();
        assert_eq!(jev.state(&Post::of(&l)), case[3], "{case}");
    }
}

/// Words that must stand in the question, status, body.
type Answers = Arc<Mutex<Vec<(String, u16, String)>>>;

struct Service {
    url: String,
    answers: Answers,
    /// The bodies that came in.
    asked: Arc<Mutex<Vec<String>>>,
}

impl Service {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let service = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            answers: Arc::default(),
            asked: Arc::default(),
        };
        let (answers, asked) = (service.answers.clone(), service.asked.clone());
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (answers, asked) = (answers.clone(), asked.clone());
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let (head, body) = loop {
                        let mut piece = [0; 4096];
                        let size = stream.read(&mut piece).await.unwrap();
                        assert!(size > 0, "the question broke off");
                        got.extend_from_slice(&piece[..size]);
                        let text = String::from_utf8_lossy(&got).into_owned();
                        // The question is one JSON object with two levels in it.
                        if text.ends_with("}}}")
                            && let Some((head, body)) = text.split_once("\r\n\r\n")
                        {
                            break (head.to_lowercase(), body.to_owned());
                        }
                    };
                    for line in [
                        "post /v1/systemone http/1.1",
                        "authorization: bearer test-key",
                        "content-type: application/json",
                    ] {
                        assert!(head.lines().any(|l| l == line), "{line} in {head}");
                    }
                    let (_, status, answer) = {
                        let answers = answers.lock().unwrap();
                        let found = answers.iter().find(|(words, ..)| body.contains(words));
                        found.unwrap().clone()
                    };
                    asked.lock().unwrap().push(body);
                    if answer == "WAIT" {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                    let answer = if status == 204 { "" } else { &answer };
                    let length = answer.len();
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{answer}"
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                });
            }
        });
        service
    }

    fn set(&self, answers: Vec<(String, u16, String)>) {
        *self.answers.lock().unwrap() = answers;
        self.asked.lock().unwrap().clear();
    }

    /// The hash of each body, as the recording has them.
    fn asked(&self) -> Vec<String> {
        let mut asked: Vec<String> = self.asked.lock().unwrap().iter().map(|s| sha(s)).collect();
        asked.sort();
        asked
    }
}

fn sha(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct World {
    cx: Cx,
    admin: PgConnection,
    today: String,
}

impl World {
    async fn start() -> Self {
        let url = std::env::var("SHARED_LIB_26_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let desk = "desk@example.test".to_owned();
        let settings = [
            (
                "NEXT_PUBLIC_ENO_EDITION".to_owned(),
                "marketplace".to_owned(),
            ),
            ("HIDDEN_DESK_OWNER_EMAILS".to_owned(), desk.clone()),
            ("VISA_SHOP_OWNER_EMAIL".to_owned(), desk.clone()),
            ("TRIP_DESK_OWNER_EMAIL".to_owned(), desk),
        ];
        Self {
            cx: Cx {
                db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
                fetch: Fetch::public().unwrap(),
                bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
                storage: None,
                config: Arc::new(Config::new(settings)),
            },
            admin: PgConnection::connect(&url).await.unwrap(),
            today: to_iso_string(DbTime::now().millis() as f64).unwrap()[..10].to_owned(),
        }
    }

    async fn sql(&mut self, sql: &str) {
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
    }

    async fn counters(&mut self, start: &Value) {
        self.sql("TRUNCATE kv_store").await;
        for pair in start.as_array().unwrap() {
            let key = pair[0].as_str().unwrap().replace("DAY", &self.today);
            self.sql(&format!("SELECT kv_incrby('{key}', {}, 1000)", pair[1]))
                .await;
        }
    }

    async fn counted(&mut self) -> Value {
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT key, value::text, (expires_at > now() + interval '47 hours')::text FROM kv_store ORDER BY key",
        )
        .fetch_all(&mut self.admin)
        .await
        .unwrap();
        rows.into_iter()
            .map(|(key, value, long)| json!([key.replace(&self.today, "DAY"), value, long]))
            .collect()
    }
}

fn recording() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-26-guard-db.json"
    ))
    .unwrap()
}

fn name(trouble: &Trouble) -> &'static str {
    match trouble {
        Trouble::Status(_) => "listing_guard_jev_http",
        Trouble::Shape => "listing_guard_jev_shape",
        Trouble::Timeout => "listing_guard_jev_timeout",
        Trouble::Failed(_) => "error",
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn asks_counts_and_refuses_as_the_typescript() {
    let _alone = ALONE.lock().await;
    let file = recording();
    let service = Service::start().await;
    let jev = jev(&service.url, money);
    let mut world = World::start().await;
    for sql in file["seed"].as_array().unwrap() {
        world.sql(sql.as_str().unwrap()).await;
    }
    for case in file["cases"].as_array().unwrap() {
        let l: GuardListing = serde_json::from_value(case["l"].clone()).unwrap();
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        let answer = (
            String::new(),
            status,
            case["body"].as_str().unwrap().to_owned(),
        );
        service.set(vec![answer]);
        world.counters(&case["kv"]).await;
        let got = assert_with(&world.cx, &jev, &l).await;
        let code = got.err().map(|refused| refused.code.as_str());
        assert_eq!(json!(code), case["code"], "{case}");
        assert_eq!(json!(service.asked().first()), case["asked"], "{case}");
        assert_eq!(world.counted().await, case["after"], "{case}");

        // The same question once more, for what the log says of its answer.
        let log = &case["logs"][0];
        if !case["asked"].is_null() {
            match jev.ask("test-key", &Post::of(&l)).await {
                Ok(verdict) => {
                    let line = &log[1];
                    assert_eq!(Some(verdict.promo), line["promo"].as_f64(), "{case}");
                    assert_eq!(verdict.fake_price, line["fakePrice"].as_f64(), "{case}");
                    assert_eq!(Some(verdict.tokens), line["tokens"].as_f64(), "{case}");
                    assert_eq!(json!(verdict.problem()), line["refused"], "{case}");
                }
                // A number too large for JSON's reader: Infinity in TypeScript, no JSON here. Only the line in the log differs.
                Err(trouble) if case["body"].as_str().unwrap().contains("1e400") => {
                    assert_eq!(
                        (name(&trouble), &log[0]),
                        ("error", &json!("listing_guard_jev_shape"))
                    );
                }
                Err(trouble) => assert_eq!(name(&trouble), log[0], "{case}"),
            }
        }
    }

    let table: Vec<(String, u16, String)> = serde_json::from_value(file["table"].clone()).unwrap();
    for case in file["bulk"].as_array().unwrap() {
        let rows: Vec<Option<GuardRow>> = serde_json::from_value(case["rows"].clone()).unwrap();
        service.set(table.clone());
        world.counters(&case["kv"]).await;
        let seller = case["seller"].as_str().unwrap();
        let got = problems_with(&world.cx, &jev, seller, &rows, BULK_BUDGET).await;
        assert_eq!(json!(got), case["got"], "{case}");
        assert_eq!(json!(service.asked()), case["asked"], "{case}");
        assert_eq!(world.counted().await, case["after"], "{case}");
    }

    // The time is up before the first question: nothing is asked and nothing is charged.
    world.counters(&json!([])).await;
    service.set(table);
    let row = GuardRow {
        category: "electronics".to_owned(),
        listing_type: "sell".to_owned(),
        title: "GRAND OPENING".to_owned(),
        price: 5_000.0,
        ..GuardRow::default()
    };
    let rows = vec![Some(row.clone()); 9];
    // Four are under way when it runs out; the late ones are not started.
    let slow = [(String::new(), 200, "WAIT".to_owned())];
    service.set(slow.to_vec());
    let budget = Duration::from_millis(100);
    let got = problems_with(&world.cx, &jev, "s1", &rows, budget).await;
    assert_eq!(got, vec![None; 9]);
    assert_eq!(service.asked().len(), AT_ONCE);

    // Without a key nobody is asked and nothing is charged. The counters are gone: the post goes on.
    world.counters(&json!([])).await;
    let l: GuardListing = serde_json::from_value(file["cases"][0]["l"].clone()).unwrap();
    assert_eq!(assert_listing_guard(&world.cx, &l).await, Ok(()));
    let got = listing_guard_problems(&world.cx, "s1", &[Some(row), None]).await;
    assert_eq!(got, [None, None]);
    assert_eq!(world.counted().await, json!([]));
    world
        .sql("ALTER FUNCTION kv_incrby(text, bigint, integer) RENAME TO kv_incrby_away")
        .await;
    let down = assert_with(&world.cx, &jev, &l).await;
    world
        .sql("ALTER FUNCTION kv_incrby_away(text, bigint, integer) RENAME TO kv_incrby")
        .await;
    assert_eq!(down, Ok(()));
}

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::HashMap,
    fmt::Write as _,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use super::*;

/// What a stand-in does with a question.
#[derive(Clone)]
pub(crate) enum Answer {
    HangUp,
    Wait,
    /// Sent as they are. A NUL at the end keeps the connection open after a part of an answer.
    Bytes(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Asked {
    /// `POST /path`
    pub(crate) path: String,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) body: String,
}

/// A server on this machine that answers with raw bytes and keeps what it was asked.
pub(crate) struct StandIn {
    pub(crate) base: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl StandIn {
    pub(crate) async fn start(answer: impl Fn(&str) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::<Mutex<Vec<Asked>>>::default();
        let (kept, answer) = (asked.clone(), Arc::new(answer));
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (kept, answer) = (kept.clone(), answer.clone());
                tokio::spawn(async move { serve(stream, &kept, &*answer).await });
            }
        });
        Self { base, asked }
    }

    /// Everything asked since the last call.
    pub(crate) fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

async fn serve(mut stream: TcpStream, asked: &Mutex<Vec<Asked>>, answer: &impl Fn(&str) -> Answer) {
    let mut got = Vec::new();
    let question = loop {
        if stream.read_buf(&mut got).await.unwrap_or(0) == 0 {
            return;
        }
        if let Some(question) = whole(&got) {
            break question;
        }
    };
    let path = question.path.clone();
    asked.lock().unwrap().push(question);
    match answer(path.split(' ').nth(1).unwrap()) {
        Answer::HangUp => {}
        Answer::Wait => std::future::pending().await,
        Answer::Bytes(text) => {
            let part = text.strip_suffix('\0');
            let _ = stream.write_all(part.unwrap_or(&text).as_bytes()).await;
            if part.is_some() {
                std::future::pending::<()>().await;
            }
            let _ = stream.shutdown().await;
        }
    }
}

fn whole(got: &[u8]) -> Option<Asked> {
    let text = String::from_utf8_lossy(got);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let mut lines = head.lines();
    let first = lines.next()?;
    let headers: HashMap<_, _> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
        .collect();
    let size: usize = headers.get("content-length")?.parse().ok()?;
    (body.len() >= size).then(|| Asked {
        path: first.rsplit_once(' ').unwrap().0.to_owned(),
        headers,
        body: body.to_owned(),
    })
}

/// The fixtures hold no text that looks like a key.
fn with_prefix(secret: &str) -> String {
    secret.replace("{p}", "whsec_")
}

fn event(name: &str) -> ListingEvent {
    [
        ListingEvent::Created,
        ListingEvent::Updated,
        ListingEvent::StatusChanged,
        ListingEvent::Deleted,
    ]
    .into_iter()
    .find(|event| event.as_str() == name)
    .unwrap()
}

/// A delivery TypeScript signed.
#[derive(Deserialize)]
struct Signed {
    secret: String,
    event: String,
    listing: String,
    status: Option<String>,
    id: String,
    ts: String,
    at: String,
    signature: String,
    body: String,
}

fn compare_signatures(recorded: &str) -> usize {
    for line in recorded.lines() {
        let case: Signed = serde_json::from_str(line).unwrap();
        let at = js_compat::date::parse(&case.at).unwrap();
        let at = DbTime::from_millis(at as i64).unwrap();
        let mut extra = Map::new();
        extra.extend(
            case.status
                .map(|status| ("status".to_owned(), status.into())),
        );
        let message = Message {
            event: event(&case.event),
            listing_id: case.listing,
            extra,
        };
        let body = message.body(&case.id, at).unwrap();
        assert_eq!(body, case.body);
        let seconds = case.ts.parse().unwrap();
        let signature = sign(&with_prefix(&case.secret), &case.id, seconds, &body);
        assert_eq!(signature, Some(case.signature), "{line}");
    }
    recorded.lines().count()
}

#[test]
fn signs_as_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib-67-signatures.jsonl");
    assert!(!recorded.contains(&with_prefix("{p}")));
    assert_eq!(compare_signatures(recorded), 110);
}

/// `ENO_LIB67_SIGNATURES`: the unpacked `oracle/full/signatures.jsonl.gz`.
#[test]
#[ignore = "needs the full recording"]
fn signs_the_full_recording() {
    let path = std::env::var("ENO_LIB67_SIGNATURES").unwrap();
    let recorded = std::fs::read_to_string(path).unwrap();
    assert_eq!(compare_signatures(&recorded), 237);
}

#[test]
fn a_new_secret_is_24_random_bytes() {
    let (one, two) = (generate_webhook_secret(), generate_webhook_secret());
    assert_ne!(one, two);
    let encoded = one.strip_prefix("whsec_").unwrap();
    assert_eq!(encoded.len(), 32);
    assert_eq!(base64::encode(&base64::decode_lenient(encoded)), encoded);
}

#[derive(Deserialize)]
struct World {
    setup: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    hooks: Vec<Row>,
    call: Called,
    left: Vec<Left>,
    asked: Vec<(String, String, Value)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: String,
    seller_id: String,
    url: String,
    secret: String,
    events: String,
    enabled: bool,
    failure_count: i32,
    last_error: Option<String>,
    last_delivery_at: Option<String>,
}

#[derive(Deserialize)]
struct Called {
    event: String,
    listing: Option<String>,
    seller: Option<String>,
    status: Option<String>,
    batch: Option<Vec<String>>,
}

/// A row afterwards.
#[derive(Debug, PartialEq, Deserialize, sqlx::FromRow)]
struct Left {
    id: String,
    enabled: bool,
    failures: i32,
    error: Option<String>,
    /// `old` as it was, `new` since the call.
    at: Option<String>,
}

fn answer(path: &str) -> Answer {
    let mut parts = path.split('/').skip(1);
    match (parts.next(), parts.next()) {
        (Some("s"), Some(status)) => {
            let mut text = format!("HTTP/1.1 {status} X\r\nconnection: close\r\n");
            if status.starts_with('3') {
                text.push_str("location: /s/200/target\r\n");
            }
            if matches!(status, "204" | "304") {
                text.push_str("\r\n");
            } else {
                write!(text, "content-length: 1\r\n\r\nx").unwrap();
            }
            Answer::Bytes(text)
        }
        (Some("wait"), _) => Answer::Wait,
        (Some("garbage"), _) => Answer::Bytes("garbage\r\n\r\n".to_owned()),
        _ => Answer::HangUp,
    }
}

/// The delivery is signed with the secret of its hook, now, and says who we are.
fn check_head(asked: &Asked, hooks: &[Row]) {
    let head = |name: &str| asked.headers[name].as_str();
    // The last part of the path names the hook.
    fn name(url: &str) -> Option<&str> {
        url.split('?').next()?.rsplit('/').next()
    }
    let hook = hooks
        .iter()
        .find(|hook| name(&hook.url) == name(&asked.path))
        .unwrap();
    let (id, seconds) = (
        head("webhook-id"),
        head("webhook-timestamp").parse().unwrap(),
    );
    let signature = sign(&with_prefix(&hook.secret), id, seconds, &asked.body);
    assert_eq!(Some(head("webhook-signature")), signature.as_deref());
    assert_eq!(head("content-type"), "application/json");
    assert_eq!(head("user-agent"), "eno.vn-webhooks/1");
    assert!(!asked.headers.contains_key("transfer-encoding"));
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!(body["id"], id);
    let uuid = uuid::Uuid::parse_str(id.strip_prefix("msg_").unwrap()).unwrap();
    assert_eq!(uuid.get_version_num(), 4);
    let at = js_compat::date::parse(body["created_at"].as_str().unwrap()).unwrap() as i64;
    assert_eq!(at / 1000, seconds);
    assert!((DbTime::now().millis() - at).abs() < 60_000);
}

/// `ENO_LIB67_DB="$(fleetdb shared-lib-67)"`; it is emptied. `ENO_LIB67_WEBHOOKS`: the unpacked `oracle/full/webhooks.jsonl.gz`, else the
/// fixture.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn delivers_and_books_as_typescript() {
    let url = std::env::var("ENO_LIB67_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let recorded = std::env::var("ENO_LIB67_WEBHOOKS").map_or_else(
        |_| include_str!("../tests/fixtures/shared-lib-67-webhooks.jsonl").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recorded.lines();
    let world: World = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut setup = vec![
        "SET session_replication_role = replica".to_owned(),
        r#"TRUNCATE "WebhookEndpoint", "Listing", "Seller" CASCADE"#.to_owned(),
    ];
    setup.extend(world.setup);
    for sql in setup {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let server = StandIn::start(answer).await;
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&server.base]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::default(),
    };
    let mut seen = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        run(&cx, &mut admin, &server, case, line).await;
        seen += 1;
    }
    println!("{seen} calls");
    assert!(seen >= 34);
}

async fn run(cx: &Cx, admin: &mut PgConnection, server: &StandIn, case: Case, line: &str) {
    sqlx::query(r#"TRUNCATE "WebhookEndpoint""#)
        .execute(&mut *admin)
        .await
        .unwrap();
    for hook in &case.hooks {
        sqlx::query(
            r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, secret, events, enabled, "failureCount", "lastError", "lastDeliveryAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text::timestamp)"#,
        )
        .bind(&hook.id)
        .bind(&hook.seller_id)
        .bind(hook.url.replacen("{base}", &server.base, 1))
        .bind(with_prefix(&hook.secret))
        .bind(&hook.events)
        .bind(hook.enabled)
        .bind(hook.failure_count)
        .bind(&hook.last_error)
        .bind(&hook.last_delivery_at)
        .execute(&mut *admin)
        .await
        .unwrap();
    }
    let start = Instant::now();
    let Called {
        event: name,
        listing,
        seller,
        status,
        batch,
    } = &case.call;
    let event = event(name);
    if let Some(ids) = batch {
        dispatch_listing_events_batch(cx, &event, ids, seller.as_deref().unwrap()).await;
    } else {
        let extra = status.as_ref().map(|status| json!({ "status": status }));
        let listing = listing.as_deref().unwrap();
        dispatch_listing_event(cx, &event, listing, seller.as_deref(), extra.as_ref()).await;
    }
    assert!(start.elapsed() < Duration::from_secs(10), "{line}");
    let left: Vec<Left> = sqlx::query_as(
        r#"SELECT id, enabled, "failureCount" AS failures, "lastError" AS error,
                  CASE WHEN "lastDeliveryAt" = '2026-01-02 03:04:05.678' THEN 'old' WHEN "lastDeliveryAt" > now() AT TIME ZONE 'UTC' - interval '1 minute' THEN 'new' END AS at
           FROM "WebhookEndpoint" ORDER BY id"#,
    )
    .fetch_all(admin)
    .await
    .unwrap();
    let key = |left: &Left| left.id.clone();
    let mut expected = case.left;
    expected.sort_by_key(key);
    let mut left = left;
    left.sort_by_key(key);
    assert_eq!(left, expected, "{line}");

    let asked = server.asked();
    let sorted = |mut all: Vec<String>| {
        all.sort();
        all
    };
    let ours = asked.iter().map(|asked| {
        check_head(asked, &case.hooks);
        let body: Value = serde_json::from_str(&asked.body).unwrap();
        format!("{} {} {}", asked.path, body["type"], body["data"])
    });
    let theirs = case.asked.iter();
    let theirs = theirs.map(|(path, event, data)| format!("{path} \"{event}\" {data}"));
    assert_eq!(sorted(ours.collect()), sorted(theirs.collect()), "{line}");
}

/// Addresses that never answer do not hold up the others, nor the rest of the batch.
#[tokio::test]
async fn an_address_that_works_hears_of_every_listing_beside_two_that_hang() {
    let server = StandIn::start(answer).await;
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&server.base]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::default(),
    };
    let hooks = ["wait/1", "wait/2", "s/200"].map(|path| {
        Arc::new(Hook {
            id: path.to_owned(),
            url: format!("{}/{path}", server.base),
            secret: generate_webhook_secret(),
            events: "*".to_owned(),
        })
    });
    let ids: Vec<String> = (0..LISTINGS_AT_ONCE).map(|n| format!("l{n}")).collect();
    // Less than one delivery that hangs takes.
    let batch = deliver_batch(&cx, &hooks, ListingEvent::Created, &ids);
    let ended = tokio::time::timeout(Duration::from_secs(5), batch).await;
    assert!(ended.is_err(), "nothing hung");
    let asked = server.asked();
    let heard = asked.iter().filter(|asked| asked.path == "POST /s/200");
    let mut heard: Vec<String> = heard
        .map(|asked| {
            let body: Value = serde_json::from_str(&asked.body).unwrap();
            body["data"]["listing_id"].as_str().unwrap().to_owned()
        })
        .collect();
    heard.sort_by_key(|id| id[1..].parse::<usize>().unwrap());
    assert_eq!(heard, ids);
}

/// The fifteenth failure in a row switches the endpoint off, but not when a delivery arrives between the count and the switch: a trigger
/// stands in for it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_delivery_in_between_keeps_the_endpoint_on() {
    let url = std::env::var("ENO_LIB67_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::default(),
    };
    sqlx::raw_sql(
        r#"INSERT INTO "Seller" (id, name) VALUES ('between-seller', 'x');
           CREATE SCHEMA between_test;
           CREATE FUNCTION between_test.arrived() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN UPDATE "WebhookEndpoint" SET "failureCount" = 0 WHERE id = NEW.id; RETURN NULL; END $$;
           CREATE TRIGGER arrived AFTER UPDATE ON "WebhookEndpoint" FOR EACH ROW
             WHEN (NEW.id = 'between' AND NEW."failureCount" = 15 AND OLD."failureCount" = 14) EXECUTE FUNCTION between_test.arrived()"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let mut left = Vec::new();
    for (id, failures) in [("off", 14), ("on", 13), ("between", 14)] {
        sqlx::query(
            r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, secret, "failureCount") VALUES ($1, 'between-seller', 'https://hooks.example/in', 's', $2)"#,
        )
        .bind(id)
        .bind(failures)
        .execute(&mut admin)
        .await
        .unwrap();
        let hook = Arc::new(Hook {
            id: id.to_owned(),
            url: String::new(),
            secret: String::new(),
            events: "*".to_owned(),
        });
        record_failure(&cx, &hook, "HTTP 500".to_owned()).await;
        let row: (bool, i32) = sqlx::query_as(
            r#"DELETE FROM "WebhookEndpoint" WHERE id = $1 RETURNING enabled, "failureCount""#,
        )
        .bind(id)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        left.push(row);
    }
    sqlx::raw_sql(r#"DROP TRIGGER arrived ON "WebhookEndpoint"; DROP SCHEMA between_test CASCADE; DELETE FROM "Seller" WHERE id = 'between-seller'"#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(left, [(false, 15), (true, 14), (true, 0)]);
}

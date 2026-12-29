//! What `oracle/routes.ts` recorded: the ten route files of `area:auth#1` with everything of TypeScript behind them, on a real database and on
//! one that is down. A run begins with empty tables and new routes, and its steps follow each other. `~n~` stands for a text of the first
//! line of the file, `$pair` for the pair last shown.
//!
//! `AREA_AUTH_1_FULL=<folder>`: the whole recordings, unpacked, in the place of the fixtures.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use axum::{
    body::Body,
    http::{Method, header::RETRY_AFTER},
};
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use sha2::{Digest, Sha256};

use super::{
    super::{
        apple_nonce, carry, carry_take, email_link, handoff_consent, handoff_open, handoff_redeem,
        handoff_url, native_config,
        providers::tests::{NOWHERE, cx, request, send},
    },
    *,
};
use crate::facebook_connect::{hex, tests::Service};
use crate::handoff::HANDOFF_PAIR_KEY;

const DOWN: &[&str] = &[
    include_str!("../../tests/fixtures/area-auth-1-down-1.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-down-2.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-down-3.jsonl"),
];
const MAIL: &[&str] = &[
    include_str!("../../tests/fixtures/area-auth-1-mail-1.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-mail-2.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-mail-3.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-mail-4.jsonl"),
];
const DATABASE: &[&str] = &[
    include_str!("../../tests/fixtures/area-auth-1-database-1.jsonl"),
    include_str!("../../tests/fixtures/area-auth-1-database-2.jsonl"),
];

/// The lines of a recording, the first line of each file among them.
pub(crate) fn recorded(name: &str) -> Vec<Value> {
    let full = std::env::var("AREA_AUTH_1_FULL").ok();
    let full = full.map(|folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")));
    let full = full.map(Result::unwrap);
    let files = match (&full, name) {
        (Some(text), _) => vec![text.as_str()],
        (None, "down") => DOWN.to_vec(),
        (None, "mail") => MAIL.to_vec(),
        (None, "database") => DATABASE.to_vec(),
        (None, other) => panic!("{other}"),
    };
    let mut lines = Vec::new();
    for file in files {
        let (head, rest) = file.split_once('\n').unwrap();
        let head: Value = serde_json::from_str(head).unwrap();
        let words = head["words"].as_array().unwrap().clone();
        lines.push(head);
        for line in rest.lines() {
            let mut line = line.to_owned();
            // A word can hold the one after it.
            for (at, word) in words.iter().enumerate().rev() {
                line = line.replace(&format!("~{at}~"), word.as_str().unwrap());
            }
            lines.push(serde_json::from_str(&line).unwrap());
        }
    }
    lines
}

fn sha(text: &str) -> String {
    hex(&Sha256::digest(text))
}

fn every_route() -> Router<Cx> {
    routes()
        .merge(apple_nonce::routes())
        .merge(carry::routes())
        .merge(carry_take::routes())
        .merge(email_link::routes())
        .merge(handoff_consent::routes())
        .merge(handoff_open::routes())
        .merge(handoff_redeem::routes())
        .merge(handoff_url::routes())
        .merge(native_config::routes())
}

/// What stands in the tables `now` and did not `before`, each list after the number of rows that went.
fn added(before: &Value, now: &Value) -> Value {
    let mut out = json!({});
    for (table, now) in now.as_object().unwrap() {
        let (none, now) = (Vec::new(), now.as_array().unwrap());
        let before = before[table].as_array().unwrap_or(&none);
        let gone = before.iter().filter(|row| !now.contains(row)).count();
        let new = now.iter().filter(|row| !before.contains(row));
        let mut rows = vec![json!(gone)];
        rows.extend(new.cloned());
        if gone > 0 || rows.len() > 1 {
            out[table] = json!(rows);
        }
    }
    out
}

struct Replay {
    service: Service,
    /// The database, and the statements for it.
    admin: Option<(PgConnection, String, String)>,
    routes: Router,
    before: Value,
    pair: String,
    /// Whether the first question of this run to the auth server was seen.
    asked: bool,
}

impl Replay {
    async fn rows(&mut self) -> Value {
        let Some((admin, _, rows)) = &mut self.admin else {
            return Value::Null;
        };
        let rows = sqlx::query_scalar(AssertSqlSafe(rows.clone()));
        let rows: String = rows.fetch_one(admin).await.unwrap();
        serde_json::from_str(&rows).unwrap()
    }

    async fn sql(&mut self, sql: &str) {
        let (admin, ..) = self.admin.as_mut().unwrap();
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
        sql.execute(admin).await.unwrap();
    }

    async fn begin(&mut self, run: &Value, database: &str) {
        let env = run["env"].as_object().unwrap();
        let mut settings: Vec<(&str, &str)> = vec![
            ("RESEND_API_KEY", "resend-key"),
            ("RESEND_BASE_URL", &self.service.url),
        ];
        for (name, value) in env {
            let value = match value.as_str().unwrap() {
                "SERVER" => &self.service.url,
                value => value,
            };
            settings.push((name, value));
        }
        // What the server's script derives; any key does for a pair made and read here.
        let text = |name: &str| env.get(name).and_then(Value::as_str);
        let secret = text("IDENTITY_HASH_PEPPER").or(text("SUPABASE_SECRET_KEY"));
        let key = secret.map(sha);
        settings.extend(key.as_deref().map(|key| (HANDOFF_PAIR_KEY, key)));
        let mut cx = cx(None, database, &settings);
        cx.fetch = self.service.fetch.clone();
        self.routes = every_route().with_state(cx);
        if let Some((_, empty, _)) = &self.admin {
            let empty = empty.clone();
            self.sql(&empty).await;
        }
        self.before = self.rows().await;
        (self.pair, self.asked) = (String::new(), false);
    }

    async fn ask(&mut self, step: &Value) -> Value {
        let ask = &step["ask"];
        let auth = match &step["auth"] {
            Value::Null => json!({ "status": 404, "body": "{}" }),
            auth if auth[0] == 0 => json!({ "fail": true }),
            auth => json!({ "status": auth[0], "body": auth[1] }),
        };
        let refused = r#"{"statusCode":422,"name":"validation_error","message":"x"}"#;
        let mail = if step["mailFails"] == true {
            json!({ "status": 422, "body": refused })
        } else {
            json!({ "body": r#"{"id":"x"}"# })
        };
        let answers = json!({ "generate_link": auth, "emails": mail });
        self.service.answers(&answers);

        let method = Method::from_bytes(ask[0].as_str().unwrap().as_bytes()).unwrap();
        // A fragment stays in the browser.
        let path = ask[1].as_str().unwrap().split('#').next().unwrap();
        let mut request = request(method, path);
        let mut ip = "anon";
        for (name, value) in ask[2].as_object().unwrap() {
            let value = value.as_str().unwrap();
            if name == "cf-connecting-ip" {
                if !value.is_empty() {
                    ip = value;
                }
                continue;
            }
            // The spaces around a value belong to no header.
            let value = HeaderValue::from_str(value.trim()).unwrap();
            let name: axum::http::HeaderName = name.parse().unwrap();
            request.headers_mut().insert(name, value);
        }
        request.extensions_mut().insert(ClientIp(ip.into()));
        let body = match &ask[3] {
            Value::Null => String::new(),
            Value::String(text) => text.replace("$pair", &self.pair),
            long => "x".repeat(long["x"].as_u64().unwrap().try_into().unwrap()),
        };
        *request.body_mut() = Body::from(body);

        let start = eno_db::DbTime::now().millis();
        let (status, headers, mut text) = send(&self.routes, request).await;
        let header = |name: &str| {
            let value = headers.get(name)?.to_str().unwrap();
            Some(value.to_owned())
        };
        if let Some((_, rest)) = text.split_once(r#""pair":""#) {
            rest[..6].clone_into(&mut self.pair);
            text = text.replace(&self.pair, "$pair");
        }
        let mut retry = header(RETRY_AFTER.as_str());
        if let Some((_, rest)) = text.split_once(r#""retryAfterSeconds":"#) {
            assert_eq!(rest.strip_suffix('}'), retry.as_deref());
            text = text.replace(retry.as_deref().unwrap(), "<n>");
            retry = Some("<n>".to_owned());
        }
        assert!(headers.get_all("set-cookie").iter().count() <= 1);
        let cookie = header("set-cookie").map(|cookie| {
            let mut cookie = cookie;
            if let Some(raw) = cookie.strip_prefix("eno_apple_nonce=") {
                let raw = raw[..43].to_owned();
                text = text.replace(&sha(&raw), "<hash>");
                cookie = cookie.replace(&raw, "<raw>");
            }
            let (_, rest) = cookie.split_once("Expires=").unwrap();
            let (at, rest) = rest.split_once("; Max-Age=").unwrap();
            let age: i64 = rest.split(';').next().unwrap().parse().unwrap();
            let near = (-1000..=5000).step_by(250);
            let mut near =
                near.map(|more| crate::native_auth::http_date(start + age * 1000 + more));
            assert!(near.any(|then| then == at), "{cookie}");
            cookie.replace(at, "<then>")
        });
        if status != 500 || !text.is_empty() {
            assert_eq!(headers["content-type"], eno_guard::JSON_CONTENT_TYPE);
        }
        let mut out = json!({ "status": status, "body": text });
        for (name, value) in [
            ("cache", header("cache-control")),
            ("pragma", header("pragma")),
            ("cookie", cookie),
            ("retry", retry),
        ] {
            if let Some(value) = value {
                out[name] = json!(value);
            }
        }
        self.calls(step, &mut out);
        if self.admin.is_some() {
            let now = self.rows().await;
            let new = added(&self.before, &now);
            self.before = now;
            if new != json!({}) {
                out["rows"] = new;
            }
        }
        out
    }

    /// What the auth server and the mail service were asked, as the recording has it.
    fn calls(&mut self, step: &Value, out: &mut Value) {
        let (mails, asked): (Vec<_>, Vec<_>) = self
            .service
            .asked()
            .into_iter()
            .partition(|call| call[1] == "/emails");
        if !asked.is_empty() {
            let mut asked = asked;
            let first = &mut asked[0];
            if self.asked {
                *first = first[4].clone();
            } else {
                // The three that `Service` does not keep: a test of `email_link.rs` has them.
                let rest = step["out"]["asked"][0].as_array().unwrap();
                first.as_array_mut().unwrap().extend_from_slice(&rest[5..]);
            }
            self.asked = true;
            out["asked"] = json!(asked);
        }
        if !mails.is_empty() {
            let mails = mails.iter().enumerate().map(|(at, call)| {
                let mail: Value = serde_json::from_str(call[4].as_str().unwrap()).unwrap();
                let part = |name: &str| mail[name].as_str().unwrap().to_owned();
                let whole = step["out"]["mails"][at][3].as_str().unwrap().contains(' ');
                let text = part("text");
                let text = if whole { text } else { sha(&text) };
                let to = mail["to"].get(0).unwrap_or(&mail["to"]);
                json!([to, part("subject"), sha(&part("html")), text])
            });
            out["mails"] = json!(mails.collect::<Vec<_>>());
        }
    }
}

/// Every step of a recording, answered here.
async fn replay(name: &str, database: Option<&str>, least: usize) {
    let lines = recorded(name);
    let mut it = Replay {
        service: Service::start(),
        admin: None,
        routes: Router::new(),
        before: Value::Null,
        pair: String::new(),
        asked: false,
    };
    if let Some(url) = database {
        let admin = PgConnection::connect(url).await.unwrap();
        let text = |name: &str| lines[0][name].as_str().unwrap().to_owned();
        it.admin = Some((admin, text("empty"), text("rows")));
        let helpers = include_str!("../../../../../scripts/rust-login-sign-in-helpers.sql");
        // The recordings have an auth server of their own.
        it.sql(&helpers.replace("https://sb.eno.vn/", "https://sb.example.test/"))
            .await;
    }
    let (mut run, mut count, mut wrong) = (Value::Null, 0, Vec::new());
    for line in &lines {
        if line.get("words").is_some() {
            continue;
        }
        if line.get("run").is_some() {
            it.begin(line, database.unwrap_or(NOWHERE)).await;
            run = line["run"].clone();
        } else if let Some(sql) = line.get("sql") {
            it.sql(sql.as_str().unwrap()).await;
            it.before = Value::Null;
        } else {
            count += 1;
            let mut expected = line["out"].clone();
            expected.as_object_mut().unwrap().shift_remove("warned");
            // An address with a login in it, which TypeScript keeps.
            if line["ask"].to_string().contains("https://u:p@") {
                let limits = expected["rows"]["limits"].take();
                expected = json!({ "status": 400, "body": r#"{"error":"bad_url_host"}"# });
                if !limits.is_null() {
                    expected["rows"] = json!({ "limits": limits });
                }
            }
            let got = it.ask(line).await;
            if got != expected {
                let ask = &line["ask"];
                wrong.push(format!("{run} {ask}\n  ours {got}\n  want {expected}"));
            }
        }
    }
    let few = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    let (few, wrong) = (few.join("\n"), wrong.len());
    assert!(wrong == 0, "{wrong} of {count} differ:\n{few}");
    assert!(count >= least, "{count}");
}

#[tokio::test]
async fn the_answers_of_typescript_when_the_database_is_down() {
    replay("down", None, 750).await;
}

/// `AREA_AUTH_1_DB="$(fleetdb area-auth-1)"`: a throwaway database with the site's tables. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_and_the_rows_of_typescript() {
    let url = std::env::var("AREA_AUTH_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    replay("mail", Some(&url), 250).await;
    replay("database", Some(&url), 364).await;
}

#[tokio::test]
async fn each_address_has_its_one_method() {
    let routes = every_route().with_state(cx(None, NOWHERE, &[]));
    for (path, get) in [
        ("apple/nonce", false),
        ("carry", false),
        ("carry/take", false),
        ("email-link", false),
        ("handoff/claim", false),
        ("handoff/consent", false),
        ("handoff/open", false),
        ("handoff/redeem", false),
        ("handoff/url", true),
        ("native-config", true),
    ] {
        let path = format!("/api/auth/{path}");
        let (status, headers, _) = send(&routes, request(Method::OPTIONS, &path)).await;
        let allow = if get {
            "GET, HEAD, OPTIONS"
        } else {
            "OPTIONS, POST"
        };
        assert_eq!(
            (status, headers["allow"].to_str().unwrap()),
            (204, allow),
            "{path}"
        );
        let other = if get { Method::POST } else { Method::GET };
        let (status, ..) = send(&routes, request(other, &path)).await;
        assert_eq!(status, 405, "{path}");
    }
}

/// The recording shows the names and the keys of the limits, and those numbers that a few requests can reach. This shows the rest.
#[test]
fn the_limits_are_those_of_the_contract() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let source = [
        include_str!("apple_nonce.rs"),
        include_str!("carry.rs"),
        include_str!("carry_take.rs"),
        include_str!("email_link.rs"),
        include_str!("handoff_consent.rs"),
        include_str!("handoff_open.rs"),
        include_str!("handoff_redeem.rs"),
    ];
    for (source, bucket) in source.iter().zip([
        "apple-nonce",
        "auth-carry",
        "auth-carry-take",
        "auth-email-ip",
        "handoff-consent",
        "handoff-open",
        "handoff-redeem",
    ]) {
        let line = file
            .lines()
            .find(|line| line.contains(&format!(r#""bucket":"{bucket}""#)));
        let line = line.unwrap().trim_end_matches(',');
        let limit: Value = serde_json::from_str(line).unwrap();
        let window = match limit["window"].as_str().unwrap() {
            "10 m" => 600,
            "1 h" => 3600,
            other => panic!("{other}"),
        };
        let expected = format!(
            "bucket: \"{bucket}\",\n    max: {},\n    window_sec: {window},\n    strict: {},",
            limit["limit"], limit["strict"]
        );
        assert!(source.contains(&expected), "{expected}");
    }
}

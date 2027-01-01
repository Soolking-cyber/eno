//! `oracle/erase.ts` recorded the TypeScript on the same rows, with the same stand-ins for Apple, the pages, the end of a call and the purge
//! of public files, and with the storage and GoTrue as a server of the test. The database: `CORE1_DB="$(fleetdb shared-lib_core-1)"`; its
//! tables are emptied.

use std::sync::{Arc, Mutex};

use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use eno_fetch::{Fetch, HangUp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::MutexGuard;

use super::*;
use crate::routes::{
    account::tests::Bench,
    delete::tests::{APPLE, RECORD, RIGHTS},
};

const LOGIN: &str = "eno_account_erase";

const PERSON: &str = "00000000-0000-4000-8000-000000000001";

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What was asked, in its order.
type Calls = Arc<Mutex<Vec<Value>>>;

fn say(calls: &Calls, call: Value) {
    calls.lock().unwrap().push(call);
}

async fn all(admin: &mut PgConnection, statements: &Value, host: &str) {
    for sql in statements.as_array().into_iter().flatten() {
        let sql = sql.as_str().unwrap().replace("{HOST}", host);
        let sql = sql.replace("{SEAT}", STORE_REVIEW_SEAT_EMAILS[0]);
        let done = sqlx::query(AssertSqlSafe(sql)).execute(&mut *admin);
        done.await.unwrap();
    }
}

async fn request(stream: &mut TcpStream) -> (String, String) {
    let mut request = Vec::new();
    loop {
        let mut some = [0; 4096];
        let n = stream.read(&mut some).await.unwrap();
        request.extend_from_slice(&some[..n]);
        let text = String::from_utf8_lossy(&request).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            assert!(n > 0, "a cut request");
            continue;
        };
        let head = head.to_ascii_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok());
        if body.len() >= length.unwrap_or(0) {
            return (head, body.to_owned());
        }
    }
}

/// The storage and GoTrue of one case: `files` by bucket and folder (`"down"`: an error; a number: so many files), `login`, the answer to the
/// deletion of the login, and `during`, what happens in the database meanwhile.
async fn serve(mut stream: TcpStream, how: &Value, calls: &Calls, url: &str) {
    let (head, body) = request(&mut stream).await;
    assert!(head.contains("\r\nauthorization: bearer login"), "{head}");
    let mut words = head.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let (status, answer) = if let Some(bucket) = path.strip_prefix("/storage/v1/object/list/") {
        let body: Value = serde_json::from_str(&body).unwrap();
        say(calls, json!(["list", bucket, body]));
        let folder = body["prefix"].as_str().unwrap();
        let folder = folder.get(PERSON.len() + 1..).unwrap_or_default();
        let number = |name: &str| usize::try_from(body[name].as_u64().unwrap()).unwrap();
        let entries: Vec<(String, Option<String>)> = match &how["files"][bucket][folder] {
            Value::Number(n) => (0..n.as_u64().unwrap())
                .map(|n| (format!("f{n:05}"), Some("x".to_owned())))
                .collect(),
            Value::Array(list) => serde_json::from_value(Value::from(list.clone())).unwrap(),
            _ => Vec::new(),
        };
        if how["files"][bucket][folder] == "down" {
            let error =
                json!({ "statusCode": "500", "error": "Internal", "message": "storage down" });
            (500, error.to_string())
        } else {
            let page = entries.iter().skip(number("offset")).take(number("limit"));
            let page: Vec<Value> = page
                .map(|(name, id)| json!({ "name": name, "id": id, "created_at": null, "metadata": null }))
                .collect();
            (200, Value::from(page).to_string())
        }
    } else {
        assert_eq!(method, "delete");
        assert!(head.contains("\r\napikey: login"), "{head}");
        let user = path.strip_prefix("/auth/v1/admin/users/").unwrap();
        say(calls, json!(["login", user]));
        let mut admin = PgConnection::connect(url).await.unwrap();
        all(&mut admin, &how["during"], "").await;
        match how["login"].as_array() {
            None => (200, "{}".to_owned()),
            Some(answer) => {
                let body = match &answer[1] {
                    Value::Null => String::new(),
                    Value::String(text) => text.clone(),
                    body => body.to_string(),
                };
                (answer[0].as_u64().unwrap(), body)
            }
        }
    };
    let reply = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
        answer.len()
    );
    stream.write_all(reply.as_bytes()).await.unwrap();
}

/// The server's address. `how` is read at every request.
async fn server(how: Arc<Mutex<Value>>, calls: Calls, url: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let how = how.lock().unwrap().clone();
            serve(stream, &how, &calls, &url).await;
        }
    });
    address
}

struct Noted {
    how: Value,
    calls: Calls,
}

impl Outside for Noted {
    fn on_offer(&self) -> bool {
        self.how["offer"] == true
    }

    fn identity(&self, user: Uuid) -> BoxFuture<'_, IdentityState> {
        say(&self.calls, json!(["identity", user]));
        let slow = Duration::from_millis(self.how["slow"].as_u64().unwrap_or(0));
        let state = match self.how["identity"].as_str() {
            Some("apple") => IdentityState::Apple,
            Some("unknown") => IdentityState::Unknown,
            _ => IdentityState::None,
        };
        Box::pin(async move {
            tokio::time::sleep(slow).await;
            state
        })
    }

    fn settle(
        &self,
        target: SettleTarget,
        opts: SettleOpts,
    ) -> BoxFuture<'_, Result<Vec<SettleOutcome>, DbError>> {
        let left = opts
            .deadline
            .unwrap()
            .saturating_duration_since(Instant::now());
        say(
            &self.calls,
            json!([
                "settle",
                target.user_id,
                target.apple_sub,
                target.client_ids,
                opts.live_check,
                left.as_secs_f64().round() as u64
            ]),
        );
        let outcome = |client: String| {
            let error = "network";
            let outcome = match client.split('.').next().unwrap() {
                "revoked" => Settled::Revoked,
                "manual" => Settled::Manual,
                "retried" => Settled::Retried { error },
                "deferred" => Settled::Deferred,
                "dropped" => Settled::Dropped,
                "gave_up" => Settled::GaveUp { error, attempts: 9 },
                _ => Settled::Skipped,
            };
            SettleOutcome {
                client_id: client,
                outcome,
            }
        };
        let answer = if target.apple_sub.contains("throws") {
            Err(sqlx::Error::RowNotFound.into())
        } else {
            Ok(target.client_ids.into_iter().map(outcome).collect())
        };
        Box::pin(async move { answer })
    }

    fn user_state(&self, _: Uuid) -> BoxFuture<'_, UserState> {
        let state = match self.how["user"].as_str() {
            Some("present") => UserState::Present,
            Some("gone") => UserState::Gone,
            _ => UserState::Unknown,
        };
        Box::pin(async move { state })
    }

    fn surfaces(&self, listings: Vec<String>) {
        say(
            &self.calls,
            json!(["surfaces", listings, "accountErasure", true, true]),
        );
    }

    fn teacher_pages<'a>(
        &'a self,
        listing: Option<&'a str>,
        districts: &'a [Option<String>],
    ) -> BoxFuture<'a, ()> {
        say(&self.calls, json!(["teacher", listing, districts]));
        Box::pin(async {})
    }

    fn call_ended(&self, call: EndedCallRow) -> BoxFuture<'_, ()> {
        let row = call.row;
        say(
            &self.calls,
            json!(["ended", row.id, row.caller_id, row.callee_id, "hangup"]),
        );
        Box::pin(async {})
    }

    fn purge<'a>(&'a self, urls: &'a [String]) -> BoxFuture<'a, Result<Value, Error>> {
        say(&self.calls, json!(["purge", urls]));
        let failed = self.how["failed"].as_u64().unwrap_or(0);
        let answer = json!({
            "deleted": urls.len(), "kept": 1, "foreign": 2, "failed": failed, "residue": [],
            "settled": [{ "bucket": "listings", "path": "face.webp" }, { "bucket": "listings", "path": "none.webp" }],
        });
        Box::pin(async move { Ok(answer) })
    }
}

struct Run {
    /// Of the login that erases.
    url: String,
    admin: PgConnection,
    how: Arc<Mutex<Value>>,
    calls: Calls,
    host: String,
    _turn: MutexGuard<'static, ()>,
}

impl Run {
    async fn start() -> Self {
        let turn = ONE_AT_A_TIME.lock().await;
        let url = std::env::var("CORE1_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let (how, calls) = (Arc::new(Mutex::new(Value::Null)), Calls::default());
        let host = server(Arc::clone(&how), Arc::clone(&calls), url.clone()).await;
        Self {
            admin: PgConnection::connect(&url).await.unwrap(),
            url,
            how,
            calls,
            host,
            _turn: turn,
        }
    }

    /// From here on the rights that are asked for, and no others.
    async fn narrow(&mut self) {
        let mut bench = Bench(PgConnection::connect(&self.url).await.unwrap());
        // The auth server's own column, which the function for the record names and no throwaway database has.
        let theirs = "ALTER TABLE auth.sessions ADD COLUMN IF NOT EXISTS created_at timestamptz";
        for sql in [theirs, RECORD, APPLE] {
            bench.run(sql).await;
        }
        self.url = bench.login(&self.url, LOGIN, RIGHTS).await;
    }

    fn cx(&self, more: &[(&str, &str)], storage: bool) -> Cx {
        let settings = [
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("NEXT_PUBLIC_SUPABASE_URL", self.host.as_str()),
        ];
        let settings = settings.iter().chain(more);
        let config = DbConfig::new(&self.url).unwrap().role_check(RoleCheck::Off);
        let host = self.host.as_str();
        Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::inside(HangUp::Fails, &[host]).unwrap(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: storage.then(|| Storage::new(host, Some(host), "login").unwrap()),
            config: Arc::new(Config::new(
                settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            )),
        }
    }

    /// The world before a case, and the case's own changes.
    async fn world(&mut self, world: &Value, how: &Value) -> Noted {
        all(&mut self.admin, world, &self.host).await;
        all(&mut self.admin, &how["before"], &self.host).await;
        *self.how.lock().unwrap() = how.clone();
        self.calls.lock().unwrap().clear();
        Noted {
            how: how.clone(),
            calls: Arc::clone(&self.calls),
        }
    }

    async fn show(&mut self, sql: &str) -> Value {
        let text: String = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn called(&self) -> Value {
        let calls = json!(*self.calls.lock().unwrap()).to_string();
        serde_json::from_str(&calls.replace(&self.host, "{HOST}")).unwrap()
    }
}

/// The world's SQL, the SQL that shows it, the world untouched, the plain erasure, the calls.
fn world() -> [Value; 5] {
    let text = include_str!("../tests/fixtures/shared-lib_core-1-erase-world.jsonl");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    [
        lines[0][1].clone(),
        lines[0][2].clone(),
        lines[1][1].clone(),
        lines[2][1].clone(),
        lines[3][1].clone(),
    ]
}

fn cases(kind: &str) -> Vec<Value> {
    let text = include_str!("../tests/fixtures/shared-lib_core-1-erase.jsonl");
    let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    lines.filter(|case: &Value| case[0] == kind).collect()
}

fn actor(how: &Value) -> EraseActor {
    let text = |name: &str| how["actor"][name].as_str().unwrap().to_owned();
    if how["actor"]["kind"] == "admin" {
        EraseActor::Admin {
            email: text("email"),
            reason: text("reason"),
        }
    } else {
        EraseActor::Itself
    }
}

fn answer(outcome: &EraseOutcome) -> Value {
    match outcome {
        EraseOutcome::Erased { purge, apple } => {
            json!({ "ok": true, "purge": purge, "apple": apple })
        }
        EraseOutcome::NotFound => json!({ "ok": false, "code": "not_found" }),
        EraseOutcome::UnderReview => json!({ "ok": false, "code": "under_review" }),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_erasures_as_in_typescript() {
    // One reason is cut through an emoji.
    assert_eq!(replay("erase", false).await, (63, 1));
}

/// Every table, file and call again: a right that is not listed would leave something of a person behind or undo the erasure.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_erasures_with_the_listed_rights() {
    assert_eq!(replay("erase", true).await, (63, 1));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_live_call_ends_with_the_account_as_in_typescript() {
    assert_eq!(replay("live", false).await, (3, 0));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_live_call_ends_with_the_listed_rights() {
    assert_eq!(replay("live", true).await, (3, 0));
}

/// The tokens come from `UPDATE … RETURNING`, whose order neither side defines: the clients of one settlement are sorted.
fn in_order(mut calls: Value) -> Value {
    for call in calls.as_array_mut().unwrap() {
        if call[0] == "settle" {
            let clients = call[3].as_array_mut().unwrap();
            clients.sort_by_key(|client| client.as_str().unwrap().to_owned());
        }
    }
    calls
}

/// How many cases, and how many of them have a reason cut through an emoji.
async fn replay(kind: &str, narrow: bool) -> (usize, usize) {
    let mut run = Run::start().await;
    if narrow {
        run.narrow().await;
    }
    let [sql, show, untouched, plain, calls] = world();
    let (sql, show) = (sql, show.as_str().unwrap().to_owned());
    let cx = run.cx(&[("SUPABASE_SECRET_KEY", "login")], true);
    let cases = cases(kind);
    let (mut cut, mut wrong) = (0, Vec::new());
    let mut check = |what: &str, how: &Value, got: &Value, want: &Value| {
        if got != want {
            wrong.push(format!("{what}: {how}\n  got  {got}\n  want {want}"));
        }
    };
    for case in &cases {
        let how = &case[1];
        let noted = run.world(&sql, how).await;
        let who = Uuid::parse_str(how["who"].as_str().unwrap_or(PERSON)).unwrap();
        let linked = how["linked"] == true;
        let got = erase(&cx, &noted, who, actor(how), linked).await;
        all(&mut run.admin, &how["undo"], "").await;
        let now = run.show(&show).await;
        // A reason cut through an emoji: Postgres refuses the half from TypeScript, here it is U+FFFD (DECISIONS-2 24).
        if how["actor"]["reason"]
            .as_str()
            .is_some_and(|r| r.contains('🚲'))
        {
            assert_eq!(case[2], "throws");
            assert!(matches!(got.unwrap(), EraseOutcome::Erased { .. }));
            let reason = format!("{}\u{fffd}", "é".repeat(119));
            assert_eq!(now["audit"][0][6]["reason"], reason);
            cut += 1;
            continue;
        }
        let got = got.map_or_else(|_| json!("throws"), |outcome| answer(&outcome));
        check("answer", how, &got, &case[2]);
        let want: Vec<&Value> = case[3]
            .as_array()
            .unwrap()
            .iter()
            .map(|at| &calls[usize::try_from(at.as_u64().unwrap()).unwrap()])
            .collect();
        check(
            "calls",
            how,
            &in_order(run.called()),
            &in_order(json!(want)),
        );
        let mut left = if got["ok"] == true {
            plain.clone()
        } else {
            untouched.clone()
        };
        for (part, rows) in case[4].as_object().unwrap() {
            left[part] = rows.clone();
        }
        for (part, rows) in left.as_object().unwrap() {
            check(part, how, &now[part], rows);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    (cases.len(), cut)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_repeated_request_is_answered_as_in_typescript() {
    let mut run = Run::start().await;
    let cx = run.cx(&[], true);
    let token = |queued: &str| {
        json!([
            "DELETE FROM apple_siwa_token",
            format!(
                "INSERT INTO apple_siwa_token (user_id, client_id, apple_sub, token_enc, queued_at) VALUES ('{PERSON}', 'a', 'A', 'enc', {queued})"
            )
        ])
    };
    let cases = cases("after");
    assert_eq!(cases.len(), 30);
    for case in &cases {
        let queue = case[2].as_str().unwrap();
        let setup = token(if queue == "some" { "now()" } else { "NULL" });
        all(&mut run.admin, &setup, "").await;
        let (break_it, mend) = match queue {
            "broken" => (
                json!(["ALTER TABLE apple_siwa_token RENAME COLUMN queued_at TO gone"]),
                json!(["ALTER TABLE apple_siwa_token RENAME COLUMN gone TO queued_at"]),
            ),
            "missing" => (
                json!(["ALTER TABLE apple_siwa_token RENAME TO apple_x"]),
                json!(["ALTER TABLE apple_x RENAME TO apple_siwa_token"]),
            ),
            _ => (Value::Null, Value::Null),
        };
        all(&mut run.admin, &break_it, "").await;
        let noted = Noted {
            how: json!({ "user": case[1], "offer": case[3] }),
            calls: Calls::default(),
        };
        let user = Uuid::parse_str(PERSON).unwrap();
        let linked = case[4] == true;
        let got = status_after(&cx, &noted, user, linked, case[5].as_str()).await;
        all(&mut run.admin, &mend, "").await;
        assert_eq!(json!(got), case[6], "{case}");
    }
}

/// What only Rust can meet: the files without a login for them, and the settings without the key of GoTrue.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_a_storage_or_a_key_the_login_stays() {
    let mut run = Run::start().await;
    let [sql, ..] = world();
    let person = Uuid::parse_str(PERSON).unwrap();
    for (storage, key, lists) in [(false, "login", 0), (true, "", 2)] {
        let noted = run.world(&sql, &json!({})).await;
        let cx = run.cx(&[("SUPABASE_SECRET_KEY", key)], storage);
        let got = erase(&cx, &noted, person, EraseActor::Itself, false)
            .await
            .unwrap();
        assert!(matches!(got, EraseOutcome::Erased { .. }));
        let called = run.called();
        let count = |name: &str| {
            let calls = called.as_array().unwrap().iter();
            calls.filter(|call| call[0] == name).count()
        };
        assert_eq!((count("list"), count("login")), (lists, 0), "{called}");
    }
}

#[test]
fn only_what_names_the_person_leaves_the_evidence() {
    let evidence = json!({
        "documentPath": "a", "selfiePath": "b", "decisionInput": {}, "corrections": [], "nationality": "GBR", "nationalityWhatever": 1,
        "checksPassed": ["mrz"], "consentVersion": "1", "Nationality": 2, "documentpath": 3,
    });
    let Value::Object(evidence) = evidence else {
        return;
    };
    let kept: Vec<String> = without_person(evidence)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        kept,
        [
            "checksPassed",
            "consentVersion",
            "Nationality",
            "documentpath"
        ]
    );
}

#[test]
fn a_status_is_sent_as_one_word() {
    let words = [
        (AppleEraseStatus::None, "none"),
        (AppleEraseStatus::Revoked, "revoked"),
        (AppleEraseStatus::Queued, "queued"),
        (AppleEraseStatus::Manual, "manual"),
    ];
    for (status, word) in words {
        assert_eq!(json!(status), word);
    }
}

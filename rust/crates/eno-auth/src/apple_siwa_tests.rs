//! The cases come from `oracle/pure.ts` and `oracle/db.ts`, which run the TypeScript.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::{
    cell::RefCell,
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::HangUp;
use sqlx::{Connection, PgConnection};

use super::*;

// ── The log ──

pub(crate) use eno_base::log::ErrorInfo;

thread_local! {
    /// Every task of a test runs on the test's own thread.
    static LOG: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn log_warn(event: &str, context: Map<String, Value>) {
    LOG.with_borrow_mut(|log| log.push(json!([event, context])));
}

pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
    LOG.with_borrow_mut(|log| log.push(json!(["error", context])));
}

pub(crate) fn logged() -> Vec<Value> {
    LOG.take()
}

// ── Apple and GoTrue on this machine ──

struct Question {
    line: String,
    head: HashMap<String, String>,
    form: HashMap<String, String>,
    body: String,
}

impl Question {
    fn read(stream: &mut TcpStream) -> Self {
        let mut got = Vec::new();
        loop {
            let mut piece = [0; 8192];
            let size = stream.read(&mut piece).unwrap();
            assert!(size > 0, "a question that broke off");
            got.extend_from_slice(&piece[..size]);
            let whole = String::from_utf8_lossy(&got).into_owned();
            let Some((head, body)) = whole.split_once("\r\n\r\n") else {
                continue;
            };
            let mut lines = head.lines();
            let line = lines.next().unwrap().to_owned();
            let head: HashMap<_, _> = lines
                .filter_map(|line| line.split_once(": "))
                .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
                .collect();
            let length = head.get("content-length");
            if body.len() >= length.map_or(0, |length| length.parse().unwrap()) {
                let form = js_compat::url::parse_query(body).into_iter().collect();
                let body = body.to_owned();
                return Self {
                    line,
                    head,
                    form,
                    body,
                };
            }
        }
    }

    /// As `oracle/db.ts` names it, and the token in it.
    fn name(&self) -> (String, Option<&String>) {
        let path = self.line.split(' ').nth(1).unwrap();
        // An address with a slash at its end gives two of them.
        let admin = path.trim_start_matches('/');
        if let Some(user) = admin.strip_prefix("auth/v1/admin/users/") {
            return (format!("user {user}"), None);
        }
        let what = path.strip_prefix("/auth/").unwrap();
        let what = match self.form.get("grant_type").map(String::as_str) {
            Some("authorization_code") => "probe",
            _ if what == "token" => "validate",
            _ => what,
        };
        let token = self.form.get("token").or(self.form.get("refresh_token"));
        (format!("{what} {}", self.form["client_id"]), token)
    }
}

#[derive(Default)]
struct Desk {
    /// By [`Question::name`]; `*` for any. Without one: 200 and `{}`.
    answers: HashMap<String, Value>,
    asked: Vec<Question>,
}

type Shared = Arc<Mutex<Desk>>;

fn server() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let desk = Shared::default();
    let kept = desk.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, desk) = (stream.unwrap(), kept.clone());
            std::thread::spawn(move || {
                let question = Question::read(&mut stream);
                let answer = {
                    let mut desk = desk.lock().unwrap();
                    let name = question.name().0;
                    desk.asked.push(question);
                    let answer = desk.answers.get(&name).or(desk.answers.get("*"));
                    answer.cloned().unwrap_or(json!({ "body": "{}" }))
                };
                if let Some(delay) = answer["delay"].as_u64() {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                if answer["end"] == "throw" {
                    return;
                }
                let status = answer["status"].as_u64().unwrap_or(200);
                let body = answer["body"].as_str().unwrap_or_default();
                let missing = if answer["end"] == "cut" { 9 } else { 0 };
                let size = body.len() + missing;
                let head = format!(
                    "HTTP/1.1 {status} x\r\ncontent-length: {size}\r\nlocation: /auth/token\r\nconnection: close\r\n\r\n"
                );
                // The other side may have stopped waiting.
                let _ = stream.write_all(format!("{head}{body}").as_bytes());
            });
        }
    });
    (url, desk)
}

fn asked(desk: &Shared) -> Vec<Question> {
    std::mem::take(&mut desk.lock().unwrap().asked)
}

// ── Settings ──

const NO_FLAG: AppleFlag = AppleFlag {
    ios: false,
    web_test: false,
    web: false,
};

fn apple(env: &[(&str, &str)], flag: &AppleFlag, url: &str) -> Apple {
    let env = env.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    let mut cfg = AppleConfig::new(&Config::new(env), flag);
    url.clone_into(&mut cfg.apple);
    Apple::new(cfg, Fetch::inside(HangUp::Fails, &[url]).unwrap())
}

fn plain(env: &[(&str, &str)]) -> Apple {
    apple(env, &NO_FLAG, "http://127.0.0.1:1")
}

fn fixture(name: &str) -> Value {
    let home = std::env::var("ENO_SIWA_CASES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures").to_owned());
    let file = format!("{home}/shared-lib_auth-1-{name}.json");
    let text = std::fs::read_to_string(file).unwrap();
    json::parse(&text.replace('@', "00000000-0000-4000-8000-0000000000")).unwrap()
}

fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn person(v: &Value) -> Uuid {
    Uuid::parse_str(text(v)).unwrap()
}

/// The fixtures hold keys as bare DER, so that no file of the repository looks like a private key.
fn wrapped(der: &str) -> String {
    let line = |word: &str| format!("-----{word} PRIVATE KEY-----\n");
    format!("{}{der}\n{}", line("BEGIN"), line("END"))
}

/// A key of the fixtures by its name, or the text itself.
pub(crate) fn private_key(name: &str) -> String {
    let der = &fixture("sealed")["keys"][name];
    der.as_str().map_or_else(|| name.to_owned(), wrapped)
}

const TEAM: [(&str, &str); 2] = [
    ("APPLE_SIWA_TEAM_ID", "TEAM123456"),
    ("APPLE_SIWA_KEY_ID", "KEY1234567"),
];

fn with_key(key: &str) -> Vec<(&str, &str)> {
    let mut env = TEAM.to_vec();
    env.push(("APPLE_SIWA_PRIVATE_KEY", key));
    env
}

fn verifies(der: &str, jwt: &str) -> bool {
    let algorithm = &aws_lc_rs::signature::ECDSA_P256_SHA256_FIXED_SIGNING;
    let key = EcdsaKeyPair::from_pkcs8(algorithm, &decode_lenient(der)).unwrap();
    let public = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.public_key());
    let (signed, signature) = jwt.rsplit_once('.').unwrap();
    let signature = decode_lenient(signature);
    public.verify(signed.as_bytes(), &signature).is_ok()
}

// ── Without a database ──

#[test]
fn a_key_is_read_as_bun_reads_it() {
    let cases = fixture("sealed");
    let keys = &cases["keys"];
    let rows = |name: &str, width: usize| {
        let der = text(&keys[name]).as_bytes();
        let rows = der.chunks(width).map(|row| str::from_utf8(row).unwrap());
        rows.collect::<Vec<_>>().join("\n")
    };
    let p256 = rows("p256", 64);
    let parts = [
        ("<B>", p256.clone()),
        ("<1>", rows("p256", 10_000)),
        ("<76>", rows("p256", 76)),
        ("<10>", rows("p256", 10)),
        ("<E>", rows("sec1", 64)),
        ("<384>", rows("p384", 64)),
        ("<521>", rows("p521", 64)),
        ("<ED>", rows("ed25519", 64)),
        ("<RSA>", rows("rsa", 64)),
        ("<HALF>", p256[..80].to_owned()),
    ];
    let mut seen = HashMap::new();
    for case in list(&cases["forms"]) {
        let form = text(&case[0]).replace("‹begin ", "-----BEGIN ");
        let (mut form, how, wanted) = (form, text(&case[1]), text(&case[2]));
        for (name, part) in &parts {
            form = form.replacen(name, part, 1);
        }
        let base64 = js_compat::base64::encode(form.as_bytes());
        let value = match how {
            "raw" => form,
            "base64" => base64,
            "url" => encode_url(form.as_bytes()),
            _ => {
                let rows = base64.as_bytes().chunks(76);
                let rows = rows.map(|row| str::from_utf8(row).unwrap());
                rows.collect::<Vec<_>>().join("\n")
            }
        };
        let apple = plain(&with_key(&value));
        let got = match apple.mint_client_secret("s", 0) {
            Err(NoSecret::Unconfigured) => "unconfigured".to_owned(),
            Err(NoSecret::Unfit) => "throws".to_owned(),
            Ok(jwt) => {
                let signature = decode_lenient(jwt.rsplit('.').next().unwrap());
                if signature.len() == 64 {
                    assert!(verifies(text(&keys["p256"]), &jwt), "{case}");
                }
                format!("signs {}", signature.len())
            }
        };
        // An RSA key signs in TypeScript, and Apple refuses the client.
        let wanted = if wanted == "signs 256" {
            "throws"
        } else {
            wanted
        };
        assert_eq!(got, wanted, "{case}");
        let bad = apple.cfg.signing_key().is_none() && !trim(&value).is_empty();
        let line = vec![json!(["[auth] apple_key_invalid", {}])];
        assert_eq!(logged(), if bad { line } else { vec![] }, "{case}");
        *seen.entry(got).or_insert(0) += 1;
    }
    assert!(
        seen["signs 64"] > 70 && seen["unconfigured"] > 100,
        "{seen:?}"
    );
}

#[test]
fn the_client_secret_is_the_one_typescript_signs() {
    let cases = fixture("sealed");
    let der = text(&cases["keys"]["p256"]);
    let key = wrapped(der);
    let mut signed = 0;
    for case in list(&cases["mints"]) {
        let env = [
            ("APPLE_SIWA_TEAM_ID", text(&case[0])),
            ("APPLE_SIWA_KEY_ID", text(&case[1])),
            ("APPLE_SIWA_PRIVATE_KEY", key.as_str()),
        ];
        let got = plain(&env).mint_client_secret(text(&case[2]), case[3].as_i64().unwrap());
        if case[4] == "unconfigured" {
            assert_eq!(got, Err(NoSecret::Unconfigured), "{case}");
            continue;
        }
        let got = got.unwrap();
        // The recording holds a token as its two JSON texts and its signature.
        let coded = |at: usize| encode_url(text(&case[4][at]).as_bytes());
        let wanted = format!("{}.{}.{}", coded(0), coded(1), text(&case[4][2]));
        assert!(verifies(der, &got) && verifies(der, &wanted), "{case}");
        let body = |jwt: &str| jwt.rsplit_once('.').unwrap().0.to_owned();
        assert_eq!(body(&got), body(&wanted), "{case}");
        signed += 1;
    }
    assert!(signed > 15);
}

#[test]
fn nonces_payloads_and_settings_are_read_alike() {
    let cases = fixture("sealed");
    for case in list(&cases["nonces"]) {
        assert_eq!(hash_apple_nonce(text(&case[0])), text(&case[1]));
    }
    let nonce = new_apple_nonce().unwrap();
    assert_eq!(
        (nonce.raw.len(), decode_lenient(&nonce.raw).len()),
        (43, 32)
    );
    assert_eq!(nonce.hashed, hash_apple_nonce(&nonce.raw));
    assert_ne!(nonce.raw, new_apple_nonce().unwrap().raw);

    let mut left_out = 0;
    for case in list(&cases["jwts"]) {
        let token = text(&case[0]);
        let part = token.split('.').nth(1).unwrap_or_default();
        if part.contains('Ł') {
            // Bun reads a letter beyond Latin-1 by its lower byte (here `A`), `decode_lenient` skips it.
            continue;
        }
        if decode_lenient(part) == br#"{"a":1e999}"# {
            // Beyond a double: JavaScript reads Infinity, `json::parse` refuses (decision 21).
            left_out += 1;
            assert_eq!(decode_jwt_payload(token), None);
            continue;
        }
        let got = json::stringify(&decode_jwt_payload(token)).unwrap();
        assert_eq!(got, json::stringify(&case[1]).unwrap(), "{case}");
    }
    assert_eq!(left_out, 3);

    for case in list(&cases["offers"]) {
        let env = case[0].as_object().unwrap().iter();
        let env: Vec<_> = env.map(|(k, v)| (k.as_str(), text(v))).collect();
        let has = |word: &str| list(&case[1]).iter().any(|flag| flag == word);
        let flag = AppleFlag {
            ios: has("ios"),
            web_test: has("web-test"),
            web: has("web"),
        };
        let apple = apple(&env, &flag, "http://127.0.0.1:1");
        let got = json!([
            case[0],
            case[1],
            apple.services_id(),
            apple.bundle_id(),
            apple.native_bundle_id(),
            apple.on_offer()
        ]);
        assert_eq!(got, *case);
    }
}

#[test]
fn a_sealed_token_is_the_same_text_in_both_apps() {
    let cases = fixture("sealed");
    let mut sealed = 0;
    for case in list(&cases["seals"]) {
        let apple = plain(&[("APPLE_TOKEN_ENC_KEY", text(&case[0]))]);
        let (token, user, client) = (text(&case[1]), person(&case[2]), text(&case[3]));
        let Some(wanted) = case[4].as_str() else {
            assert_eq!(apple.seal(token, user, client), None, "{case}");
            continue;
        };
        let iv = decode_lenient(wanted.split('.').nth(1).unwrap());
        let got = apple.seal_with(iv.try_into().unwrap(), token, user, client);
        assert_eq!(got.as_deref(), Some(wanted), "{case}");
        let again = apple.seal(token, user, client).unwrap();
        assert_ne!(again, wanted);
        let open = [
            apple.open(wanted, user, client),
            apple.open(&again, user, client),
        ];
        assert_eq!(json!(open), json!([case[5], case[5]]), "{case}");
        sealed += 1;
    }
    let apple = plain(&[("APPLE_TOKEN_ENC_KEY", &"ab".repeat(32))]);
    let (mut opened, mut other) = (0, 0);
    for case in list(&cases["opens"]) {
        let user = text(&case[1]);
        if user != user.to_lowercase() {
            // An id is a `Uuid` here, so it has one spelling. TypeScript would not open the token.
            other += 1;
            continue;
        }
        let got = apple.open(text(&case[0]), person(&case[1]), text(&case[2]));
        assert_eq!(json!(got), case[3], "{case}");
        opened += usize::from(got.is_some());
    }
    assert!(sealed > 20 && opened > 8 && other <= 1, "{sealed} {opened}");
    assert!(!format!("{apple:?}").contains("ab"));
}

#[tokio::test]
async fn every_question_and_answer_is_the_one_of_typescript() {
    let (cases, keys) = (fixture("calls"), fixture("sealed"));
    let key = wrapped(text(&keys["keys"]["p256"]));
    let (url, desk) = server();
    let apple_with = |env: &[(&str, &str)]| apple(env, &NO_FLAG, &url);
    let (ours, bare) = (apple_with(&with_key(&key)), apple_with(&[]));
    for case in list(&cases["calls"]) {
        let answers = HashMap::from([("*".to_owned(), case[3].clone())]);
        desk.lock().unwrap().answers = answers;
        let apple = if case[6].is_null() { &ours } else { &bare };
        let (client, word) = (case[1].as_str(), text(&case[2]));
        let name = client.unwrap_or_default();
        let plain = |answer: Result<(), AppleCallError>| match answer {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        let got = match text(&case[0]) {
            "exchange" => match apple.exchange_code(name, word).await {
                Ok(e) => json!({ "ok": true, "refreshToken": e.refresh_token, "sub": e.sub }),
                Err(error) => plain(Err(error)),
            },
            "validate" => plain(apple.validate_refresh(name, word, CALL_LIMIT).await),
            "revoke" => plain(apple.revoke(name, word, CALL_LIMIT).await),
            _ => json!(apple.probe_client(client).await.unwrap()),
        };
        assert_eq!(got, case[5], "{case}");
        let asked: Vec<Value> = asked(&desk)
            .iter()
            .map(|q| {
                let path = q.line.split(' ').nth(1).unwrap();
                let secret = &q.form["client_secret"];
                let claims = decode_jwt_payload(secret).unwrap();
                let life = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
                assert!(verifies(text(&keys["keys"]["p256"]), secret));
                let now = OffsetDateTime::now_utc().unix_timestamp();
                assert!((now - claims["iat"].as_i64().unwrap()).abs() < 5);
                let body = q.body.replace(secret.as_str(), "SECRET");
                json!([
                    format!("{APPLE_ISSUER}{path}"),
                    q.line.split(' ').next(),
                    q.head["content-type"],
                    q.head["accept"],
                    body,
                    claims["sub"],
                    life
                ])
            })
            .collect();
        let wanted = case[4]
            .as_u64()
            .map(|at| cases["sent"][usize::try_from(at).unwrap()].clone());
        assert_eq!(asked, wanted.into_iter().collect::<Vec<_>>(), "{case}");
    }

    for case in list(&cases["users"]) {
        let env = case[0].as_object().unwrap().iter();
        let env: Vec<_> = env
            .map(|(k, v)| (k.as_str(), text(v).replace("https://sb.example.test", &url)))
            .collect();
        let env: Vec<_> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        desk.lock().unwrap().answers = HashMap::from([("*".to_owned(), case[1].clone())]);
        let user = Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap();
        let state = match apple_with(&env).identity_state(user).await {
            IdentityState::Apple => "apple",
            IdentityState::None => "none",
            IdentityState::Unknown => "unknown",
        };
        assert_eq!(state, case[3], "{case}");
        let asked: Vec<Value> = asked(&desk)
            .iter()
            .map(|q| {
                let path = q.line.split(' ').nth(1).unwrap();
                json!([
                    format!("https://sb.example.test{path}"),
                    "GET",
                    q.head["apikey"],
                    q.head["authorization"]
                ])
            })
            .collect();
        assert_eq!(json!(asked), case[2], "{case}");
    }
    for case in list(&cases["missing"]) {
        let status = u16::try_from(case[0].as_u64().unwrap()).unwrap();
        assert_eq!(
            json!(is_gotrue_user_not_found(status, text(&case[1]))),
            case[2],
            "{case}"
        );
    }
}

#[tokio::test]
async fn a_key_that_cannot_sign_is_never_taken_for_a_silent_apple() {
    for name in ["ed25519", "rsa"] {
        let key = private_key(name);
        let (url, desk) = server();
        let apple = apple(&with_key(&key), &NO_FLAG, &url);
        assert_eq!(apple.probe_client(Some("a")).await, Err(UnfitKey));
        assert_eq!(
            apple.probe_client(None).await,
            Ok(ProbeResult::Unconfigured)
        );
        let refused = apple.exchange_code("a", "c").await.err();
        assert_eq!(refused, Some(AppleCallError::Network));
        assert!(asked(&desk).is_empty());
    }
}

#[tokio::test]
async fn a_redirect_is_not_followed_with_a_token_in_hand() {
    let key = wrapped(text(&fixture("sealed")["keys"]["p256"]));
    let (url, desk) = server();
    let apple = apple(&with_key(&key), &NO_FLAG, &url);
    for status in [302, 307, 308] {
        desk.lock().unwrap().answers =
            HashMap::from([("*".to_owned(), json!({ "status": status }))]);
        let answer = apple.revoke("a", "t", CALL_LIMIT).await;
        assert_eq!(answer, Err(AppleCallError::Rejected));
        assert_eq!(asked(&desk).len(), 1);
    }
}

// ── With a database: APPLE_SIWA_DB=$(fleetdb …) ──

const DATABASE: &str = include_str!("../tests/sql/apple_siwa_test_database.sql");
const FUNCTIONS: &str = include_str!("../tests/sql/apple_siwa_functions.sql");
const GRANT: &str = include_str!("../tests/sql/apple_siwa_test_grant.sql");
const FILL: &str = include_str!("../tests/sql/apple_siwa_test_fill.sql");
const LEFT: &str = include_str!("../tests/sql/apple_siwa_test_left.sql");

pub(crate) struct Bench {
    /// `postgres`, for the rows and the damage.
    admin: Db,
    /// The service's login: no right on schema `auth`.
    pub(crate) db: Db,
    pub(crate) apple: Apple,
    desk: Shared,
}

impl Bench {
    async fn new() -> Self {
        Self::on(&std::env::var("APPLE_SIWA_DB").unwrap(), &[]).await
    }

    /// `more` is added to the settings.
    pub(crate) async fn on(url: &str, more: &[(&str, &str)]) -> Self {
        assert!(
            url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let open =
            |url: &str, check| Db::open(&DbConfig::new(url).unwrap().role_check(check)).unwrap();
        let admin = open(url, RoleCheck::Off);
        for statement in DATABASE.split("\n-- next\n") {
            run(&admin, statement, None).await;
        }
        // As a person runs the file: whole.
        let mut person = PgConnection::connect(url).await.unwrap();
        sqlx::raw_sql(FUNCTIONS).execute(&mut person).await.unwrap();
        run(&admin, GRANT, None).await;
        let (gate, desk) = server();
        let key = wrapped(text(&fixture("sealed")["keys"]["p256"]));
        let secret = "cd".repeat(32);
        let mut env = with_key(&key);
        env.extend([
            ("APPLE_TOKEN_ENC_KEY", secret.as_str()),
            ("NEXT_PUBLIC_SUPABASE_URL", &gate),
            ("SUPABASE_SECRET_KEY", "word"),
        ]);
        env.extend_from_slice(more);
        Self {
            db: open(
                &url.replace("postgres@", "eno_rust_siwa_test@"),
                RoleCheck::LeastPrivilege,
            ),
            apple: apple(&env, &NO_FLAG, &gate),
            admin,
            desk,
        }
    }

    pub(crate) async fn fill(&self, rows: &Value) {
        for statement in FILL.split("\n-- next\n") {
            let rows = statement.contains("$1").then(|| rows.to_string());
            run(&self.admin, statement, rows).await;
        }
    }

    /// As `oracle/db.ts` writes it.
    pub(crate) async fn left(&self) -> Value {
        type Row = (
            String,
            String,
            String,
            String,
            Option<i32>,
            Option<i32>,
            bool,
            i32,
            Option<String>,
        );
        let rows: Vec<Row> = self
            .admin
            .transaction(|tx| {
                Box::pin(async move {
                    Ok::<_, DbError>(sqlx::query_as(LEFT).fetch_all(&mut **tx).await?)
                })
            })
            .await
            .unwrap();
        let rows = rows.into_iter().map(|(u, c, s, enc, q, n, touched, a, e)| {
            let token = self.apple.open(&enc, Uuid::parse_str(&u).unwrap(), &c);
            json!([u, c, s, token, q, n, touched, a, e])
        });
        rows.collect()
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        let name = |q: &Question| {
            let (name, token) = q.name();
            token.map_or(name.clone(), |token| format!("{name} {token}"))
        };
        asked(&self.desk).iter().map(name).collect()
    }
}

async fn run(db: &Db, statement: &'static str, rows: Option<String>) {
    let done = db.transaction(move |tx| {
        Box::pin(async move {
            let query = sqlx::query(statement);
            let query = match rows {
                Some(rows) => query.bind(rows),
                None => query,
            };
            query.execute(&mut **tx).await?;
            Ok::<_, DbError>(())
        })
    });
    done.await
        .unwrap_or_else(|error| panic!("{error}: {statement}"));
}

/// A sealed token by its account and client.
pub(crate) type Seals<'a> = HashMap<(&'a str, &'a str), &'a Value>;

pub(crate) fn seals(cases: &Value) -> Seals<'_> {
    let seals = list(&cases["seals"]).iter();
    seals.map(|s| ((text(&s[0]), text(&s[1])), &s[2])).collect()
}

fn damage(name: &str) -> [&'static str; 2] {
    match name {
        "no_table" => [
            "ALTER TABLE public.apple_siwa_token RENAME TO apple_siwa_away",
            "ALTER TABLE public.apple_siwa_away RENAME TO apple_siwa_token",
        ],
        "no_identities" => [
            "ALTER TABLE auth.identities RENAME TO identities_away",
            "ALTER TABLE auth.identities_away RENAME TO identities",
        ],
        "no_users" => [
            "ALTER TABLE auth.users RENAME TO users_away",
            "ALTER TABLE auth.users_away RENAME TO users",
        ],
        "no_flows" => [
            "ALTER TABLE auth.flow_state RENAME TO flow_away",
            "ALTER TABLE auth.flow_away RENAME TO flow_state",
        ],
        "no_schema" => [
            "ALTER SCHEMA auth RENAME TO auth_away",
            "ALTER SCHEMA auth_away RENAME TO auth",
        ],
        "identities_right" => [
            "REVOKE EXECUTE ON FUNCTION public.apple_siwa_identity(text, uuid) FROM eno_rust_siwa_test",
            "GRANT EXECUTE ON FUNCTION public.apple_siwa_identity(text, uuid) TO eno_rust_siwa_test",
        ],
        "identities_reader" => [
            "ALTER FUNCTION public.apple_siwa_identity(text, uuid) RENAME TO siwa_away",
            "ALTER FUNCTION public.siwa_away(text, uuid) RENAME TO apple_siwa_identity",
        ],
        "flows_right" => [
            "REVOKE EXECUTE ON FUNCTION public.apple_siwa_code_provider(text) FROM eno_rust_siwa_test",
            "GRANT EXECUTE ON FUNCTION public.apple_siwa_code_provider(text) TO eno_rust_siwa_test",
        ],
        "flows_reader" => [
            "ALTER FUNCTION public.apple_siwa_code_provider(text) RENAME TO siwa_away",
            "ALTER FUNCTION public.siwa_away(text) RENAME TO apple_siwa_code_provider",
        ],
        "users_right" => [
            "REVOKE EXECUTE ON FUNCTION public.apple_siwa_auth_user(uuid) FROM eno_rust_siwa_test",
            "GRANT EXECUTE ON FUNCTION public.apple_siwa_auth_user(uuid) TO eno_rust_siwa_test",
        ],
        "users_reader" => [
            "ALTER FUNCTION public.apple_siwa_auth_user(uuid) RENAME TO siwa_away",
            "ALTER FUNCTION public.siwa_away(uuid) RENAME TO apple_siwa_auth_user",
        ],
        other => panic!("{other}"),
    }
}

fn words(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|v| text(v).to_owned())
        .collect()
}

fn soon(args: &Value) -> Option<Instant> {
    let left = args["left"].as_i64()?;
    let size = Duration::from_millis(left.unsigned_abs());
    Some(if left < 0 {
        Instant::now() - size
    } else {
        Instant::now() + size
    })
}

fn outcomes(all: &[SettleOutcome]) -> Value {
    let one = |o: &SettleOutcome| {
        let word = match o.outcome {
            Settled::Revoked => "revoked",
            Settled::Manual => "manual",
            Settled::Dropped => "dropped",
            Settled::Deferred => "deferred",
            Settled::Skipped => "skipped",
            Settled::Retried { .. } => "retried",
            Settled::GaveUp { .. } => "gave_up",
        };
        let mut out = json!({ "clientId": o.client_id, "outcome": word });
        if let Settled::Retried { error } | Settled::GaveUp { error, .. } = o.outcome {
            out["error"] = json!(error);
        }
        if let Settled::GaveUp { attempts, .. } = o.outcome {
            out["attempts"] = json!(attempts);
        }
        out
    };
    all.iter().map(one).collect()
}

fn keys(mut keys: Vec<QueuedKey>) -> Value {
    keys.sort_by(|a, b| a.client_id.cmp(&b.client_id));
    let one = |k: &QueuedKey| json!({ "userId": k.user_id, "clientId": k.client_id, "appleSub": k.apple_sub });
    keys.iter().map(one).collect()
}

impl Bench {
    async fn answer(&self, what: &str, args: &Value) -> Result<Value, DbError> {
        let (db, apple) = (&self.db, &self.apple);
        Ok(match what {
            "settle" => {
                let target = SettleTarget {
                    user_id: person(&args["target"]["userId"]),
                    apple_sub: text(&args["target"]["appleSub"]).to_owned(),
                    client_ids: words(&args["target"]["clientIds"]),
                };
                let opts = SettleOpts {
                    live_check: args["live"] == true,
                    refused_clients: words(&args["refused"]),
                    give_up_after_ms: args["giveUp"].as_i64(),
                    deadline: soon(args),
                };
                outcomes(&apple.settle_queued_tokens(db, target, opts).await?)
            }
            "store" => {
                let token = StoreToken {
                    user_id: person(&args["userId"]),
                    client_id: text(&args["clientId"]).to_owned(),
                    apple_sub: text(&args["appleSub"]).to_owned(),
                    refresh_token: text(&args["refreshToken"]).to_owned(),
                };
                match apple.store_token(db, token).await {
                    Stored::Stored => json!("stored"),
                    Stored::Unconfigured => json!("unconfigured"),
                    Stored::Failed => json!("failed"),
                }
            }
            "erase" => {
                let user = person(args);
                let erase = db.transaction(move |tx| {
                    Box::pin(async move {
                        sqlx::query("INSERT INTO public.siwa_marker (n) VALUES (1)")
                            .execute(&mut **tx)
                            .await?;
                        let queue = queue_tokens_for_erasure(tx, user).await?;
                        sqlx::query("INSERT INTO public.siwa_marker (n) VALUES (2)")
                            .execute(&mut **tx)
                            .await?;
                        Ok::<_, DbError>(queue)
                    })
                });
                let queue = erase.await?;
                json!({ "keys": keys(queue.keys), "missingTable": queue.missing_table, "failed": queue.failed })
            }
            "unsettled" => keys(queue_unsettled_tokens(db, person(args)).await?),
            "has" => json!(has_queued_tokens(db, person(args)).await),
            "stale" => {
                let mut rows = drop_stale_queued(db, args.as_i64().unwrap()).await;
                rows.sort_by(|a, b| (a.user_id, &a.client_id).cmp(&(b.user_id, &b.client_id)));
                rows.iter().map(|d| json!({ "userId": d.user_id, "clientId": d.client_id, "attempts": d.attempts })).collect()
            }
            "oldest" => json!(
                oldest_queued_ms(db)
                    .await?
                    .map(|ms| (ms / 3_600_000.0).round())
            ),
            "due" => {
                let hours = |at: OffsetDateTime| {
                    ((OffsetDateTime::now_utc() - at).as_seconds_f64() / 3600.0).round()
                };
                let rows = due_revocations(db, args.as_i64().unwrap()).await?;
                rows.iter()
                    .map(|r| {
                        json!([
                            r.user_id,
                            r.client_id,
                            r.apple_sub,
                            r.token_enc,
                            r.queued_at.map(hours),
                            r.attempts,
                            r.last_error
                        ])
                    })
                    .collect()
            }
            "present" => json!(token_table_present(db).await?),
            "orphans" => {
                let found = apple
                    .queue_orphaned_tokens(db, args["limit"].as_i64().unwrap(), soon(args))
                    .await?;
                json!({ "candidates": found.candidates, "queued": found.queued, "unconfirmed": found.unconfirmed })
            }
            "user" => match apple.auth_user_state(db, person(args)).await {
                UserState::Present => json!("present"),
                UserState::Gone => json!("gone"),
                UserState::Unknown => json!("unknown"),
            },
            "code" => json!(
                pkce_code_provider(db, text(args))
                    .await
                    .map(|c| json!({ "provider": c.provider, "userId": c.user_id }))
            ),
            "tables" => json!(probe_auth_tables(db).await),
            other => panic!("{other}"),
        })
    }

    pub(crate) async fn run(&self, statement: &'static str) {
        run(&self.admin, statement, None).await;
    }

    /// The rows, the answers and the damage of one case; what mends the damage.
    pub(crate) async fn prepare(&self, given: &Value, seals: &Seals<'_>) -> Option<&'static str> {
        let mut rows = given.clone();
        for row in rows["rows"].as_array_mut().into_iter().flatten() {
            if row["enc"].is_null() {
                row["enc"] = seals[&(text(&row["u"]), text(&row["c"]))].clone();
            }
        }
        for name in ["rows", "profiles", "users", "identities", "flows"] {
            if rows[name].is_null() {
                rows[name] = json!([]);
            }
        }
        self.fill(&rows).await;
        let answers = given["answers"].as_object().cloned().unwrap_or_default();
        self.desk.lock().unwrap().answers = answers.into_iter().collect();
        let broken = given["broken"].as_str().map(damage);
        if let Some([break_it, _]) = broken {
            self.run(break_it).await;
        }
        logged();
        broken.map(|[_, mend]| mend)
    }

    async fn recorded_cases(&self, name: &str) {
        let cases = fixture(name);
        let seals = seals(&cases);
        for case in list(&cases["cases"]) {
            let (given, wanted) = (&case[3], &case[4]);
            let mend = self.prepare(given, &seals).await;
            let out = self.answer(text(&case[1]), &case[2]).await;
            if let Some(mend) = mend {
                self.run(mend).await;
            }
            let out = out.unwrap_or_else(|error| json!({ "throws": error.sqlstate() }));
            let got = json!([out, logged(), self.asked(), self.left().await]);
            let wants = json!([
                wanted["out"],
                wanted["log"],
                wanted["asked"],
                wanted["left"]
            ]);
            assert_eq!(
                json::stringify(&got).unwrap(),
                json::stringify(&wants).unwrap(),
                "{case}"
            );
            let marks: i64 = sqlx::query_scalar("SELECT count(*) FROM public.siwa_marker")
                .fetch_one(&self.admin)
                .await
                .unwrap();
            assert_eq!(json!(marks), wanted["marks"], "{case}");
        }
        assert!(list(&cases["cases"]).len() > 80);
    }

    fn token(user: &str, sub: &str) -> StoreToken {
        StoreToken {
            user_id: Uuid::parse_str(user).unwrap(),
            client_id: "vn.eno.web".into(),
            apple_sub: sub.into(),
            refresh_token: "r-new".into(),
        }
    }

    /// One row of `ONE`, queued for a day.
    async fn one_queued(&self) -> SettleTarget {
        self.fill(
            &json!({ "rows": [], "profiles": [], "users": [], "identities": [], "flows": [] }),
        )
        .await;
        assert_eq!(
            self.apple
                .store_token(&self.db, Self::token(ONE, SUB))
                .await,
            Stored::Stored
        );
        assert_eq!(
            queue_unsettled_tokens(&self.db, Uuid::parse_str(ONE).unwrap())
                .await
                .unwrap()
                .len(),
            1
        );
        SettleTarget {
            user_id: Uuid::parse_str(ONE).unwrap(),
            apple_sub: SUB.into(),
            client_ids: vec!["vn.eno.web".into()],
        }
    }

    async fn a_store_never_lands_inside_a_settle(&self) {
        let target = self.one_queued().await;
        self.desk.lock().unwrap().answers = HashMap::from([(
            "validate vn.eno.web".to_owned(),
            json!({ "body": "{}", "delay": 900 }),
        )]);
        let live = SettleOpts {
            live_check: true,
            ..SettleOpts::default()
        };
        let settle = self.apple.settle_queued_tokens(&self.db, target, live);
        let stores = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let start = Instant::now();
            assert_eq!(
                self.apple
                    .store_token(&self.db, Self::token(TWO, "002.other"))
                    .await,
                Stored::Stored
            );
            assert!(
                start.elapsed() < Duration::from_millis(400),
                "another Apple ID waits for nobody"
            );
            let same = self
                .apple
                .store_token(&self.db, Self::token(TWO, SUB))
                .await;
            (same, start.elapsed())
        };
        let (settled, (stored, waited)) = tokio::join!(settle, stores);
        assert_eq!(
            outcomes(&settled.unwrap()),
            json!([{ "clientId": "vn.eno.web", "outcome": "revoked" }])
        );
        assert_eq!(stored, Stored::Stored);
        assert!(waited > Duration::from_millis(500), "{waited:?}");
        assert_eq!(list(&self.left().await).len(), 1);
    }

    /// The lock is held by the statement TypeScript sends.
    async fn waits_for_the_lock_end_in_time(&self) {
        let target = self.one_queued().await;
        let hold = self.admin.transaction(|tx| {
            Box::pin(async move {
                sqlx::query("SELECT pg_advisory_xact_lock(hashtext('apple-siwa:001.abc'))")
                    .execute(&mut **tx)
                    .await?;
                tokio::time::sleep(Duration::from_millis(4500)).await;
                Ok::<_, DbError>(())
            })
        });
        let waits = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            logged();
            let start = Instant::now();
            assert_eq!(
                self.apple
                    .store_token(&self.db, Self::token(TWO, SUB))
                    .await,
                Stored::Failed
            );
            let store = start.elapsed();
            assert_eq!(
                logged(),
                [
                    json!(["[auth] apple_token_not_kept", { "reason": "busy", "client": "vn.eno.web" }])
                ]
            );
            let start = Instant::now();
            let soon = SettleOpts {
                deadline: Some(start + Duration::from_millis(600)),
                ..SettleOpts::default()
            };
            let late = self
                .apple
                .settle_queued_tokens(&self.db, target.clone(), soon)
                .await;
            assert_eq!(late.unwrap_err().kind(), DbErrorKind::LockNotAvailable);
            let settle = start.elapsed();
            let patient = self
                .apple
                .settle_queued_tokens(&self.db, target, SettleOpts::default())
                .await;
            assert_eq!(patient.unwrap()[0].outcome, Settled::Revoked);
            (store, settle)
        };
        let (held, (store, settle)) = tokio::join!(hold, waits);
        held.unwrap();
        assert!((1900..2600).contains(&store.as_millis()), "{store:?}");
        assert!((400..1200).contains(&settle.as_millis()), "{settle:?}");
    }

    /// They read schema `auth` as `postgres`, and PostgREST offers whatever its roles may call in `public`.
    async fn only_the_service_may_call_the_functions(&self) {
        let grants = self.admin.transaction(|tx| {
            Box::pin(async move {
                let grants = sqlx::query_as(
                    "SELECT p.proname::text, CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE a.grantee::regrole::text END
                     FROM pg_proc p, aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
                     WHERE p.pronamespace = 'public'::regnamespace AND starts_with(p.proname, 'apple_siwa_')
                       AND a.grantee <> p.proowner ORDER BY 1, 2",
                );
                Ok::<Vec<(String, String)>, DbError>(grants.fetch_all(&mut **tx).await?)
            })
        });
        let ours = ["auth_tables", "auth_user", "code_provider", "identity"].map(|name| {
            (
                format!("apple_siwa_{name}"),
                "eno_rust_siwa_test".to_owned(),
            )
        });
        assert_eq!(grants.await.unwrap(), ours);
    }

    /// What the TypeScript login would see without BYPASSRLS, this one sees without the right to the functions.
    async fn a_lost_right_reads_as_cannot_tell(&self) {
        let target = self.one_queued().await;
        self.desk.lock().unwrap().answers.clear();
        run(
            &self.admin,
            "REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM eno_rust_siwa_test",
            None,
        )
        .await;
        asked(&self.desk);
        logged();
        let live = SettleOpts {
            live_check: true,
            ..SettleOpts::default()
        };
        let settled = self
            .apple
            .settle_queued_tokens(&self.db, target.clone(), live)
            .await
            .unwrap();
        assert_eq!(settled[0].outcome, Settled::Revoked);
        assert_eq!(pkce_code_provider(&self.db, "c").await, None);
        assert_eq!(
            self.apple.auth_user_state(&self.db, target.user_id).await,
            UserState::Present
        );
        assert_eq!(
            json!(probe_auth_tables(&self.db).await),
            json!({ "flowState": "unreadable", "identities": "unreadable", "users": "unreadable", "error": "42501" })
        );
        assert_eq!(
            logged(),
            [
                json!(["[auth] apple_identity_unverified", {}]),
                json!(["[auth] apple_flow_state_unreadable", { "code": "42501" }])
            ]
        );
        run(&self.admin, GRANT, None).await;
    }

    async fn an_erasure_that_fails_later_queues_nothing(&self) {
        self.one_queued().await;
        assert_eq!(
            self.apple
                .store_token(&self.db, Self::token(ONE, SUB))
                .await,
            Stored::Stored
        );
        let user = Uuid::parse_str(ONE).unwrap();
        let undone = self.db.transaction(move |tx| {
            Box::pin(async move {
                assert_eq!(queue_tokens_for_erasure(tx, user).await?.keys.len(), 1);
                sqlx::query("SELECT 1 / 0").execute(&mut **tx).await?;
                Ok::<_, DbError>(())
            })
        });
        assert_eq!(
            undone.await.unwrap_err().sqlstate().as_deref(),
            Some("22012")
        );
        assert_eq!(has_queued_tokens(&self.db, user).await, Some(false));
    }
}

const ONE: &str = "00000000-0000-4000-8000-000000000001";
const TWO: &str = "00000000-0000-4000-8000-000000000002";
const SUB: &str = "001.abc";

/// One test, because its parts share the tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_table_is_left_as_typescript_leaves_it() {
    let bench = Bench::new().await;
    bench.only_the_service_may_call_the_functions().await;
    bench.recorded_cases("settles").await;
    bench.recorded_cases("table").await;
    bench.a_store_never_lands_inside_a_settle().await;
    bench.waits_for_the_lock_end_in_time().await;
    bench.a_lost_right_reads_as_cannot_tell().await;
    bench.an_erasure_that_fails_later_queues_nothing().await;
}

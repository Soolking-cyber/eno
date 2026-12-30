//! `oracle/route.ts`: the eight real TypeScript routes on the same rows, answers and rows left. The caller was mocked there (its unit is
//! `shared:lib#3`); here the token carries the id, and a stand-in auth server accepts it. `assertCleanTexts` and `checkSuggestion` are
//! answered with what TypeScript answered; `the_screens_with_the_real_rules` holds the real ones against the same texts.

use std::{
    collections::HashMap,
    fmt::Write as _,
    io::{Read, Write as _},
    net::TcpListener,
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderMap, HeaderName, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use js_compat::{base64, url::encode_component};
use regress::Regex;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::task::JoinHandle;

use super::super::{
    id_complaint, id_proof, id_review, reviews_id_report, reviews_id_vote, state, suggest,
};
use super::*;
use crate::suggest::{CheckedSuggestion, SuggestionInput, SuggestionRefusal, check_suggestion};

macro_rules! fixtures {
    ($($name:literal),+ $(,)?) => {
        [$(include_str!(concat!("../../tests/fixtures/area-schools-1-", $name))),+]
    };
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const DB_CASES: [&str; 8] = fixtures!(
    "db-0.jsonl",
    "db-1.jsonl",
    "db-2.jsonl",
    "db-3.jsonl",
    "db-4.jsonl",
    "db-5.jsonl",
    "db-6.jsonl",
    "db-7.jsonl",
);
const BODIES: [&str; 3] = fixtures!("body-0.jsonl", "body-1.jsonl", "body-2.jsonl");

static HEAD: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(fixtures!("head.json")[0]).unwrap());
static SCREENS: LazyLock<Value> =
    LazyLock::new(|| expand(&serde_json::from_str(fixtures!("screens.json")[0]).unwrap()));

/// The long runs of a text are kept as `\u{1}c\u{2}count\u{1}`.
fn expand(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let mut parts = text.split('\u{1}');
            let mut out = parts.next().unwrap().to_owned();
            while let (Some(run), Some(rest)) = (parts.next(), parts.next()) {
                let (c, count) = run.split_once('\u{2}').unwrap();
                out.push_str(&c.repeat(count.parse().unwrap()));
                out.push_str(rest);
            }
            out.into()
        }
        Value::Array(list) => list.iter().map(expand).collect(),
        Value::Object(map) => {
            let map = map.iter().map(|(key, value)| (key.clone(), expand(value)));
            Value::Object(map.collect())
        }
        other => other.clone(),
    }
}

fn lines(files: &'static [&'static str]) -> impl Iterator<Item = Value> {
    let lines = files.iter().flat_map(|file| file.lines());
    lines.map(|line| expand(&serde_json::from_str(line).unwrap()))
}

/// What TypeScript's `assertCleanTexts` said.
fn screened(texts: &[Option<&str>]) -> Option<ErrorCode> {
    let key = json!(texts).to_string();
    let mut all = SCREENS["screened"].as_array().unwrap().iter();
    let found = all.find(|entry| entry[0] == key);
    let found = found.unwrap_or_else(|| panic!("TypeScript never screened {key}"));
    match found[1].as_str()? {
        "contact_in_text" => Some(code!("contact_in_text")),
        "banned_words" => Some(code!("banned_words")),
        other => panic!("{other}"),
    }
}

/// What TypeScript's `checkSuggestion` said.
fn checked(input: &SuggestionInput<'_>) -> Result<CheckedSuggestion, SuggestionRefusal> {
    let note = input.note.unwrap_or_default();
    let key = json!([input.name, input.kind, input.website, input.districts, note]);
    let mut all = SCREENS["checked"].as_array().unwrap().iter();
    let found = all.find(|entry| entry[0] == key);
    let answer = &found.unwrap_or_else(|| panic!("TypeScript never checked {key}"))[1];
    match answer["no"].as_str() {
        Some("website_invalid") => Err(SuggestionRefusal::WebsiteInvalid),
        Some("district_invalid") => Err(SuggestionRefusal::DistrictInvalid),
        Some("contact_in_text") => Err(SuggestionRefusal::ContactInText),
        Some("banned_words") => Err(SuggestionRefusal::BannedWords),
        Some("school_name_invalid") => Err(SuggestionRefusal::SchoolNameInvalid),
        Some(other) => panic!("{other}"),
        None => {
            let ok = &answer["ok"];
            Ok(CheckedSuggestion {
                row: ok["row"].clone(),
                name_key: ok["nameKey"].as_str().unwrap().to_owned(),
                host: ok["host"].as_str().map(str::to_owned),
                note: ok["note"].as_str().unwrap().to_owned(),
            })
        }
    }
}

// ── Stand-ins on this machine ──

fn reply(status: u64, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// `answer` gets the head and the body of each request.
fn server(answer: impl Fn(&str, String) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut one) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                head.push(one[0]);
            }
            // A connection the client opened and did not need.
            if head.is_empty() {
                continue;
            }
            let head = String::from_utf8(head).unwrap().to_lowercase();
            let size = head.split_once("content-length: ");
            let size = size.map_or(0, |(_, rest)| {
                rest.split("\r\n").next().unwrap().parse().unwrap()
            });
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            let answer = answer(&head, String::from_utf8(body).unwrap());
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("Bearer {head}.{claims}.c2ln")
}

const PEOPLE: usize = 9;

fn person(n: usize) -> String {
    format!("0000000{n}-0000-4000-8000-00000000abcd")
}

type Shared<T> = Arc<Mutex<T>>;

struct Site {
    db: Db,
    auth: String,
    next: String,
    rates: String,
    /// The bodies Next's purge address got.
    asked: Shared<Vec<Value>>,
    rate: Shared<(u64, String)>,
}

impl Site {
    fn new(database: &str) -> Self {
        let asked = Shared::<Vec<Value>>::default();
        let rate = Shared::<(u64, String)>::default();
        let tokens: HashMap<String, String> = (1..=PEOPLE)
            .map(|n| (bearer(&person(n)).to_lowercase(), person(n)))
            .chain([(bearer("").to_lowercase(), person(1))])
            .collect();
        let auth = server(move |head, _| {
            let token = head
                .lines()
                .find_map(|line| line.strip_prefix("authorization: "));
            let id = &tokens[token.unwrap()];
            reply(200, &json!({ "id": id }).to_string())
        });
        let (pages, answer) = (asked.clone(), rate.clone());
        let next = server(move |_, body| {
            // It is also shown the sessions of who signed in, in a request without a body.
            if !body.is_empty() {
                let body = serde_json::from_str(&body).unwrap();
                pages.lock().unwrap().push(body);
            }
            reply(200, "")
        });
        let rates = server(move |_, _| {
            let (status, body) = &*answer.lock().unwrap();
            reply(*status, body)
        });
        let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
        Self {
            db: Db::open(&config).unwrap(),
            auth,
            next,
            rates,
            asked,
            rate,
        }
    }

    /// All eight files in one router, as the server mounts them.
    fn routes(&self, secret: bool, rates_up: bool) -> Router {
        let mut settings = vec![
            ("NEXT_PUBLIC_SUPABASE_URL", self.auth.clone()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k".to_owned()),
        ];
        if secret {
            settings.push(("SCHOOL_PROOF_SECRET", "s".repeat(32)));
        }
        let settings = settings.into_iter().map(|(name, v)| (name.to_owned(), v));
        let cx = Cx {
            db: self.db.clone(),
            fetch: Fetch::inside(HangUp::Fails, &[&self.rates, CLOSED]).unwrap(),
            bridge: Bridge::new(&self.next, &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        };
        let rates: &str = if rates_up { &self.rates } else { CLOSED };
        let rules = id_review::Rules {
            screen: screened,
            rates: rates.into(),
        };
        routes()
            .merge(id_review::routes_with(rules, handed_on))
            .merge(id_proof::routes())
            .merge(id_complaint::routes())
            .merge(reviews_id_vote::routes())
            .merge(reviews_id_report::routes())
            .merge(state::routes())
            .merge(suggest::routes_with(checked))
            .with_state(cx)
    }
}

/// Nobody here has a session that ends soon.
fn handed_on() -> axum::response::Response {
    axum::response::IntoResponse::into_response(axum::http::StatusCode::MISDIRECTED_REQUEST)
}

fn path(route: &str, id: &str) -> String {
    let id = || encode_component(id);
    match route {
        "suggest" => "/api/schools/suggest".to_owned(),
        "rvote" => format!("/api/schools/reviews/{}/vote", id()),
        "report" => format!("/api/schools/reviews/{}/report", id()),
        _ => format!("/api/schools/{}/{route}", id()),
    }
}

async fn send(
    routes: Router,
    method: &str,
    path: &str,
    who: Option<&str>,
    body: Option<&str>,
) -> (u16, HeaderMap, String) {
    let who = who.map(|who| (header::AUTHORIZATION, bearer(who)));
    send_as(routes, method, path, who, body).await
}

async fn send_as(
    routes: Router,
    method: &str,
    path: &str,
    who: Option<(HeaderName, String)>,
    body: Option<&str>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(path);
    if let Some((name, value)) = who {
        request = request.header(name, value);
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_owned()));
    let mut request = request.body(body).unwrap();
    let visitor = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(visitor);
    let answer = Handler::call(any_service(routes), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

// ── Without a database ──

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let sites = file["sites"].as_array().unwrap().iter();
    let theirs: Vec<&Value> = sites
        .filter(|site| {
            let file = site["file"].as_str().unwrap();
            file.starts_with("src/app/api/schools/")
        })
        .collect();
    let ours = [
        ("[id]/complaint", id_complaint::LIMIT),
        ("[id]/proof", id_proof::LIMIT),
        ("[id]/review", id_review::LIMIT),
        ("[id]/review", id_review::LIMIT_DELETE),
        ("[id]/vote", LIMIT),
        ("reviews/[id]/report", reviews_id_report::LIMIT),
        ("reviews/[id]/vote", reviews_id_vote::LIMIT),
        ("state", state::LIMIT),
        ("suggest", suggest::LIMIT),
    ];
    assert_eq!(theirs.len(), ours.len());
    for (route, limit) in ours {
        let file = format!("src/app/api/schools/{route}/route.ts");
        let window = match limit.window_sec {
            3600 => "1 h",
            86_400 => "1 d",
            other => panic!("{other}"),
        };
        let found = theirs.iter().any(|site| {
            site["file"] == file
                && site["bucket"] == limit.bucket
                && site["limit"] == limit.max
                && site["window"] == window
                && site["strict"] == limit.strict
        });
        assert!(found, "{file} {limit:?}");
    }
    assert_eq!(HEAD["rates"], id_review::RATES);
}

struct Sent {
    route: String,
    body: String,
    status: u16,
    text: String,
}

/// The cases about the body alone, sent to a school or review that does not exist, and suggestions by an account that may not suggest.
fn bodies() -> impl Iterator<Item = Sent> {
    lines(&BODIES).map(|case| {
        let route = case[0].as_str().unwrap().to_owned();
        let answer = usize::try_from(case[1].as_u64().unwrap()).unwrap();
        let answer = HEAD["answers"][answer].as_str().unwrap();
        let (status, text) = answer.split_once(' ').unwrap();
        let (mut status, mut text) = (status.parse().unwrap(), text.to_owned());
        let body = match case[2].as_str() {
            None => case[3].as_str().unwrap().to_owned(),
            Some(key) => {
                let mut body = HEAD["bases"][&route].clone();
                match case.get(3) {
                    Some(value) => body[key] = value.clone(),
                    None => drop(body.as_object_mut().unwrap().shift_remove(key)),
                }
                // A text with a NUL cannot be stored: a bad body here.
                let stored = ["pros", "cons", "advice", "detail", "name", "note"];
                let nul = case[3].as_str().is_some_and(|text| text.contains('\0'));
                if nul && stored.contains(&key) {
                    (status, text) = (400, r#"{"error":"bad_request"}"#.to_owned());
                }
                body.to_string()
            }
        };
        // A number beyond a double is no body here (DECISIONS-2 21); as a year it is refused there too.
        Sent {
            route,
            body,
            status,
            text,
        }
    })
}

#[test]
fn bodies_are_read_as_zod_reads_them() {
    let mut compared = 0;
    for sent in bodies().filter(|sent| sent.body.len() <= JSON_BODY_CAP) {
        let body = js_compat::json::parse_bytes(sent.body.as_bytes()).ok();
        let read = body.as_ref().and_then(Value::as_object).map(|body| {
            let f = Fields(body);
            match sent.route.as_str() {
                "vote" => Ballot::parse(&f).is_some(),
                "rvote" => f.vote().is_some(),
                "report" => reviews_id_report::Report::parse(&f).is_some(),
                "complaint" => id_complaint::Complaint::parse(&f).is_some(),
                "review" => id_review::Sent::parse(&f).is_some(),
                "proof" => id_proof::Action::parse(&f).is_some(),
                "suggest" => suggest::Suggestion::parse(&f).is_some(),
                other => panic!("{other}"),
            }
        });
        let refused = sent.status == 400;
        assert_eq!(
            read != Some(true),
            refused,
            "{} {:.300}",
            sent.route,
            sent.body
        );
        compared += 1;
    }
    assert!(compared > 2700, "{compared}");
}

#[tokio::test]
async fn a_guest_is_a_401_and_the_methods_are_those_of_the_files() {
    let site = Site::new(NOWHERE);
    let routes = site.routes(false, false);
    for (route, methods, allow) in [
        ("vote", &["POST"][..], "OPTIONS, POST"),
        (
            "review",
            &["DELETE", "GET", "POST"],
            "DELETE, GET, HEAD, OPTIONS, POST",
        ),
        ("proof", &["GET", "POST"], "GET, HEAD, OPTIONS, POST"),
        ("complaint", &["POST"], "OPTIONS, POST"),
        ("rvote", &["POST"], "OPTIONS, POST"),
        ("report", &["POST"], "OPTIONS, POST"),
        ("suggest", &["GET", "POST"], "GET, HEAD, OPTIONS, POST"),
    ] {
        let path = path(route, "a");
        for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
            let (status, _, text) = send(routes.clone(), method, &path, None, Some("{")).await;
            let expected = if methods.contains(&method) {
                (401, r#"{"error":"auth_required"}"#)
            } else {
                (405, "")
            };
            assert_eq!((status, &*text), expected, "{method} {path}");
        }
        let (status, head, _) = send(routes.clone(), "OPTIONS", &path, None, None).await;
        assert_eq!(
            (status, &head[header::ALLOW]),
            (204, &allow.parse().unwrap())
        );
    }
    let (status, ..) = send(routes.clone(), "POST", "/api/schools/state", None, None).await;
    assert_eq!(status, 405);
    // The limiter of the counts is not strict, but without a database there are none.
    let query = "/api/schools/state?ids=school-1";
    let (status, _, text) = send(routes, "GET", query, None, None).await;
    assert_eq!((status, &*text), (500, r#"{"error":"internal_error"}"#));
}

/// An ended session is refreshed by Next, and its cookies go out with whatever the route answers.
#[tokio::test]
async fn the_cookies_of_a_refreshed_session_are_on_every_answer() {
    let mut site = Site::new(NOWHERE);
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", &*site.auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let http = SupabaseHttp::new(&Config::new(settings)).unwrap().unwrap();
    let name = http.cookie_name();
    let token = bearer(&person(1));
    let token = token.strip_prefix("Bearer ").unwrap();
    let session = |ends: u64| {
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": ends });
        format!("{name}={session}")
    };
    let (ended, fresh) = (session(1), session(4_102_444_800));
    // Signed out by Next, and refreshed: that one goes on to the database, which is not there.
    for (user, set, status) in [
        (Value::Null, format!("{name}=; Path=/; Max-Age=0"), 401),
        (person(1).into(), format!("{fresh}; Path=/; Secure"), 500),
    ] {
        let body = json!({ "userId": user }).to_string();
        let size = body.len();
        let answer = format!(
            "HTTP/1.1 200 X\r\nConnection: close\r\nSet-Cookie: {set}\r\nContent-Length: {size}\r\n\r\n{body}"
        );
        site.next = server(move |_, _| answer.clone());
        for (method, route) in [
            ("POST", "vote"),
            ("GET", "review"),
            ("POST", "review"),
            ("DELETE", "review"),
            ("GET", "proof"),
            ("POST", "proof"),
            ("POST", "complaint"),
            ("POST", "rvote"),
            ("POST", "report"),
            ("GET", "suggest"),
            ("POST", "suggest"),
        ] {
            let who = Some((header::COOKIE, ended.clone()));
            let routes = site.routes(false, false);
            let (got, head, text) =
                send_as(routes, method, &path(route, "a"), who, Some("{}")).await;
            // These two are Next's then, cookies and all.
            if route == "review" && method != "GET" {
                assert_eq!((got, &*text), (421, ""), "{method}");
                continue;
            }
            assert_eq!(got, status, "{method} {route} {text}");
            let got: Vec<_> = head.get_all(header::SET_COOKIE).iter().collect();
            assert_eq!(got, [&*set], "{method} {route}");
        }
    }
}

/// `AbortSignal.timeout(5000)`: no rate, and the writer is told so instead of waiting on.
#[tokio::test]
async fn the_rate_of_the_dollar_is_waited_for_five_seconds() {
    let silent = server(|_, _| {
        thread::sleep(Duration::from_secs(30));
        String::new()
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&silent]).unwrap();
    let start = Instant::now();
    assert_eq!(id_review::vnd_per_usd(&fetch, &silent).await, None);
    let took = start.elapsed().as_secs_f64();
    assert!((4.9..9.0).contains(&took), "{took}");
}

// ── With one ──

/// The throwaway database of `AREA_SCHOOLS_1_DB`, and no other.
fn database() -> String {
    let url = std::env::var("AREA_SCHOOLS_1_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn run(sql: &mut PgConnection, statements: &Value) {
    for statement in statements.as_array().into_iter().flatten() {
        let statement = AssertSqlSafe(statement.as_str().unwrap().to_owned());
        sqlx::raw_sql(statement).execute(&mut *sql).await.unwrap();
    }
}

/// Everybody who has an account, now or later: the functions of `scripts/rust-login-teachers.sql` answer nobody else.
const ALL_SIGNED_IN: &str = r#"
    CREATE OR REPLACE FUNCTION public.test_signs_in() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$
    BEGIN
      INSERT INTO auth.users (id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
      INSERT INTO auth.sessions (id, user_id) VALUES (NEW.id, NEW.id) ON CONFLICT DO NOTHING;
      RETURN NEW;
    END $$;
    DROP TRIGGER IF EXISTS test_signs_in ON public."Profile";
    CREATE TRIGGER test_signs_in AFTER INSERT ON public."Profile" FOR EACH ROW EXECUTE FUNCTION public.test_signs_in()"#;

/// Send while another transaction holds rows the request needs. Gives the request once it waits for them, and that transaction.
async fn held<T: Send + 'static>(
    url: &str,
    hold: &Value,
    request: impl Future<Output = T> + Send + 'static,
) -> (JoinHandle<T>, PgConnection) {
    let mut other = PgConnection::connect(url).await.unwrap();
    run(&mut other, &json!(["BEGIN"])).await;
    run(&mut other, hold).await;
    let answer = tokio::spawn(request);
    let mut watch = PgConnection::connect(url).await.unwrap();
    let waiting = "select count(*) from pg_stat_activity where datname = current_database() and wait_event_type = 'Lock'";
    let mut turns = 0;
    loop {
        let n: i64 = sqlx::query_scalar(waiting)
            .fetch_one(&mut watch)
            .await
            .unwrap();
        if n > 0 {
            break;
        }
        turns += 1;
        assert!(turns < 300, "nobody waited: {hold}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (answer, other)
}

async fn while_held<T: Send + 'static>(
    url: &str,
    hold: &Value,
    request: impl Future<Output = T> + Send + 'static,
) -> T {
    let (answer, mut other) = held(url, hold, request).await;
    run(&mut other, &json!(["COMMIT"])).await;
    answer.await.unwrap()
}

/// New ids and times of now get one name; the times of the seeded rows end in `:00.123Z`.
fn settled(text: &str) -> String {
    let pattern =
        r#""id":"c[a-z0-9]{24}"|"(?:createdAt|updatedAt)":"[^"]+"|"retryAfterSeconds":\d+"#;
    let mut out = String::new();
    let mut from = 0;
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        let whole = &text[found.range()];
        let (name, _) = whole.split_once(':').unwrap();
        out.push_str(&text[from..found.start()]);
        match name {
            r#""id""# => out.push_str(r#""id":"new""#),
            r#""retryAfterSeconds""# => out.push_str(r#""retryAfterSeconds":N"#),
            _ if whole.ends_with(r#":00.123Z""#) => out.push_str(whole),
            _ => write!(out, r#"{name}:"now""#).unwrap(),
        }
        from = found.end();
    }
    out.push_str(&text[from..]);
    out
}

fn names(head: &HeaderMap) -> String {
    let mut all: Vec<String> = head
        .iter()
        .filter(|(name, _)| *name != header::CONTENT_LENGTH && *name != header::RETRY_AFTER)
        .map(|(name, value)| format!("{name},{}", value.to_str().unwrap()))
        .collect();
    all.sort();
    if head.contains_key(header::RETRY_AFTER) {
        all.push("retry-after".to_owned());
    }
    all.join(";")
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_rows_and_pages_as_typescript() {
    let url = database();
    // The login of the Rust service with the grants of these routes, if there is one: `oracle/grants.toml`.
    let login = std::env::var("AREA_SCHOOLS_1_LOGIN").unwrap_or_else(|_| url.clone());
    let site = Site::new(&login);
    let mut sql = PgConnection::connect(&url).await.unwrap();
    run(&mut sql, &json!([ALL_SIGNED_IN])).await;
    let dump = HEAD["dump"].as_str().unwrap();
    let mut rows = json!({});
    let mut wrong = Vec::new();
    let (mut compared, mut changes) = (0, 0);
    for case in lines(&DB_CASES) {
        if case["reset"] == true {
            run(&mut sql, &HEAD["seed"]).await;
        }
        // The one question about the account (`own_school_standing`) looks for a teacher profile too, so without that table nothing is suggested.
        let away = case["before"][0].as_str().unwrap_or_default();
        let unsaved = away.starts_with(r#"ALTER TABLE "TeacherProfile" RENAME"#)
            && case["r"] == "suggest"
            && case["status"] == 200
            && case["m"] == "POST";
        run(&mut sql, &case["before"]).await;
        if let Some(status) = case["fx"]["status"].as_u64() {
            let body = case["fx"]["body"].as_str().unwrap().to_owned();
            *site.rate.lock().unwrap() = (status, body);
        }
        let routes = site.routes(case["secret"] == true, case["fx"].is_object());
        let route = case["r"].as_str().unwrap().to_owned();
        let id = case["id"].as_str().unwrap();
        let address = match route.as_str() {
            "state" => format!("/api/schools/state{id}"),
            _ => path(&route, id),
        };
        let method = case["m"].as_str().unwrap().to_owned();
        let who = case["who"].as_str().map(str::to_owned);
        let body = case["b"].as_str().map(str::to_owned);
        let request =
            async move { send(routes, &method, &address, who.as_deref(), body.as_deref()).await };
        let (status, head, text) = if case["hold"].is_array() {
            while_held(&url, &case["hold"], request).await
        } else {
            request.await
        };
        run(&mut sql, &case["after"]).await;

        let mut theirs = (
            case["status"].as_u64().unwrap(),
            case["text"].as_str().unwrap().to_owned(),
        );
        // An id with a NUL names nothing.
        let nul = id.contains('\0') || case["b"].as_str().is_some_and(|b| b.contains("\\u0000"));
        if theirs.0 == 500 && nul {
            theirs = (404, r#"{"error":"not_found"}"#.to_owned());
        }
        // Meanwhile somebody else's request of the same person wrote the first review, or took it back. TypeScript has looked before, so it
        // leaves the old page standing, or fails.
        let mut pages_wanted = case["purged"].clone();
        if route == "review" && case["hold"].is_array() {
            match (case["m"].as_str().unwrap(), theirs.0) {
                ("POST", 200) => pages_wanted = json!(["/schools", "/schools/alpha-school"]),
                ("DELETE", 500) => theirs = (404, r#"{"error":"not_found"}"#.to_owned()),
                _ => {}
            }
        }
        let mut ours = (u64::from(status), settled(&text));
        // No order was asked of the database for the caller's own votes, in either language.
        if route == "state" && status == 200 {
            let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
            let (a, b) = (read(&ours.1), read(&theirs.1));
            let keys = |v: &Value| -> Vec<String> {
                let counts = v["counts"].as_object().unwrap().keys();
                let all = v.as_object().unwrap().keys().chain(counts);
                all.cloned().collect()
            };
            if a == b && keys(&a) == keys(&b) {
                ours.1.clone_from(&theirs.1);
            }
        }
        let headers = names(&head);
        let asked = std::mem::take(&mut *site.asked.lock().unwrap());
        assert!(asked.len() <= 1, "{asked:?}");
        let pages = asked.first().map_or(json!([]), |asked| {
            assert_eq!(
                (&asked["patterns"], &asked["tags"]),
                (&json!([]), &json!([]))
            );
            asked["paths"].clone()
        });
        let left: String = sqlx::query_scalar(AssertSqlSafe(dump.to_owned()))
            .fetch_one(&mut sql)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        if let Some(changed) = case["rows"].as_object() {
            for (table, now) in changed {
                if !unsaved || table != "sug" {
                    rows[table] = now.clone();
                }
            }
            changes += 1;
        }
        // The vote for the text that was replaced: TypeScript did not see it, and left it.
        if let Some(votes) = rows["helpful"].as_array_mut()
            && case["hold"].is_array()
            && case["m"] == "POST"
            && route == "review"
        {
            votes.retain(|vote| vote[0] != "rival");
        }
        compared += 1;
        let mut note = String::new();
        if unsaved {
            assert_eq!(ours.0, 500);
        } else if ours != theirs || case["headers"] != *headers || pages_wanted != pages {
            write!(note, "\n   got {ours:?} {headers} {pages}").unwrap();
        }
        for (table, theirs) in rows.as_object().unwrap() {
            if left[table] != *theirs {
                write!(note, "\n  {table}\n   got {}\n  want {theirs}", left[table]).unwrap();
            }
        }
        if !note.is_empty() {
            let mut case = case;
            case["rows"].take();
            wrong.push(format!("{case}{note}"));
        }
    }
    let first = wrong.iter().take(6).map(|w| format!("{w:.3000}"));
    let first: Vec<String> = first.collect();
    assert!(
        wrong.is_empty(),
        "{} of {compared} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
    assert!(compared > 600 && changes > 250, "{compared} {changes}");

    // The bodies once more, through the routes.
    run(&mut sql, &HEAD["seed"]).await;
    let routes = site.routes(false, false);

    // Two of one moment: by id here, by chance in TypeScript.
    let same =
        r#"UPDATE "SchoolSuggestion" SET "createdAt" = '2026-04-01' WHERE id IN ('g5', 'g6')"#;
    run(&mut sql, &json!([same])).await;
    let list = path("suggest", "");
    let (_, _, text) = send(routes.clone(), "GET", &list, Some(&person(2)), None).await;
    let list: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (&list["suggestions"][4]["id"], &list["suggestions"][5]["id"]),
        (&json!("g5"), &json!("g6"))
    );
    let (member, held) = (person(1), person(6));
    let mut read = 0;
    for sent in bodies() {
        run(&mut sql, &json!(["DELETE FROM rl_window"])).await;
        let who = if sent.route == "suggest" {
            &held
        } else {
            &member
        };
        let address = path(&sent.route, "nope");
        let got = send(
            routes.clone(),
            "POST",
            &address,
            Some(who),
            Some(&sent.body),
        )
        .await;
        assert_eq!(
            (got.0, &got.2),
            (sent.status, &sent.text),
            "{} {:.300}",
            sent.route,
            sent.body
        );
        read += 1;
    }
    assert!(site.asked.lock().unwrap().is_empty());
    a_visitor_who_leaves(&url, &site, &mut sql).await;
    println!("compared {compared} cases with rows, {changes} changes, {read} bodies");
}

/// The visitor goes away while the review is being taken back: it goes all the same, and its pages are refreshed.
async fn a_visitor_who_leaves(url: &str, site: &Site, sql: &mut PgConnection) {
    run(sql, &HEAD["seed"]).await;
    let routes = site.routes(false, false);
    let request = async move {
        let (path, who) = (path("review", "school-1"), person(2));
        send(routes, "DELETE", &path, Some(&who), None).await
    };
    let hold = json!([r#"SELECT 1 FROM "SchoolReview" WHERE id = 'review-b1' FOR UPDATE"#]);
    let (answer, mut other) = held(url, &hold, request).await;
    answer.abort();
    assert!(answer.await.unwrap_err().is_cancelled());
    let left = r#"SELECT count(*) FROM "SchoolReview" WHERE id = 'review-b1'"#;
    let before: i64 = sqlx::query_scalar(left).fetch_one(&mut *sql).await.unwrap();
    run(&mut other, &json!(["COMMIT"])).await;
    let mut turns = 0;
    while site.asked.lock().unwrap().is_empty() {
        turns += 1;
        assert!(turns < 500, "the pages were not refreshed");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let after: i64 = sqlx::query_scalar(left).fetch_one(&mut *sql).await.unwrap();
    assert_eq!((before, after), (1, 0));
    let asked = std::mem::take(&mut *site.asked.lock().unwrap());
    let pages = json!(["/schools", "/schools/alpha-school"]);
    assert_eq!(asked[0]["paths"], pages);
}

/// The same texts with the site's own rules.
#[test]
fn the_screens_with_the_real_rules() {
    for entry in SCREENS["screened"].as_array().unwrap() {
        let texts: Vec<Option<String>> = serde_json::from_str(entry[0].as_str().unwrap()).unwrap();
        let texts: Vec<Option<&str>> = texts.iter().map(Option::as_deref).collect();
        assert_eq!(id_review::screen(&texts), screened(&texts), "{texts:?}");
    }
    for entry in SCREENS["checked"].as_array().unwrap() {
        let key = &entry[0];
        let districts: Vec<String> = serde_json::from_value(key[3].clone()).unwrap();
        let input = SuggestionInput {
            name: key[0].as_str().unwrap(),
            kind: key[1].as_str().unwrap(),
            website: key[2].as_str(),
            districts: Some(&districts),
            note: key[4].as_str(),
        };
        assert_eq!(check_suggestion(&input), checked(&input), "{key}");
    }
}

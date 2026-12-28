//! `src/app/api/business-intake/route.ts`; unit `area:business-intake#1`, note `area-business-intake-1.md`.
//!
//! The form of ucp.eno.vn: a shop's website and a way to reach its owner. Staff import the products by hand. One Feedback row of the kind
//! `business`, worked in Admin › Partners.
//!
//! Anonymous on purpose: the page has no session and none is read. Both limits are strict. The visitor's address is used for the limit only and never saved.

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, cuid};
use eno_guard::{ClientIp, Json, Limit, RateLimiter, error_text, exports, read_json_within};
use serde_json::json;

use crate::business_intake::{Contact, Intake, Lead, intake_message, validate_intake};

/// The key is the address as it is, not its /64.
const PER_VISITOR: Limit = Limit {
    bucket: "business-intake",
    max: 5,
    window_sec: 3600,
    strict: true,
};
/// For the whole site: what a flood from many addresses can write. Only a lead about to be saved counts.
const PER_DAY: Limit = Limit {
    bucket: "business-intake-day",
    max: 300,
    window_sec: 86_400,
    strict: true,
};
const WHOLE_SITE: &str = "all";
/// A longer body is read as no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
const MAX_USER_AGENT: usize = 400;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/business-intake", exports().post(post).done())
}

async fn post(
    State(Cx { db, .. }): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> Response {
    // Neither 429 has a Retry-After: the form reads `error` alone.
    if !db.check(&PER_VISITOR, &ip).await.allowed {
        return error_text(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let user_agent = user_agent(request.headers());
    let body = read_json_within(request, MAX_BODY).await;
    let Some(body) = body.ok().filter(|b| b.is_object() || b.is_array()) else {
        return error_text(StatusCode::BAD_REQUEST, "bad_body");
    };
    let lead = match validate_intake(&body) {
        Intake::Drop => return saved(),
        Intake::Invalid(error) => return error_text(StatusCode::BAD_REQUEST, error.as_str()),
        Intake::Lead(lead) => lead,
    };
    // A visitor who leaves now has still sent the form.
    let own = db.clone();
    let done = db.run_to_end(async move {
        if !own.check(&PER_DAY, WHOLE_SITE).await.allowed {
            return Ok(false);
        }
        save(&own, &lead, user_agent.as_deref()).await?;
        Ok::<_, DbError>(true)
    });
    match done.await {
        Ok(true) => saved(),
        Ok(false) => {
            tracing::warn!("[business-intake] site-wide day cap reached");
            // Not `rate_limited`: this sender did not try too often, and the form offers an email address instead.
            error_text(StatusCode::TOO_MANY_REQUESTS, "busy")
        }
        Err(error) => {
            tracing::error!(%error, "[business-intake] create failed");
            error_text(StatusCode::SERVICE_UNAVAILABLE, "save_failed")
        }
    }
}

fn saved() -> Response {
    (StatusCode::CREATED, Json(json!({ "ok": true }))).into_response()
}

async fn save(db: &Db, lead: &Lead, user_agent: Option<&str>) -> Result<(), DbError> {
    let email = match &lead.contact {
        Contact::Email(address) => Some(address),
        Contact::Phone(_) => None,
    };
    sqlx::query(
        r#"INSERT INTO "Feedback" (id, kind, message, email, url, "userAgent", status, "createdAt")
           VALUES ($1, 'business', $2, $3, $4, $5, 'open', $6)"#,
    )
    .bind(cuid())
    .bind(intake_message(lead))
    .bind(email)
    .bind(&lead.website)
    .bind(user_agent)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// The first `User-Agent`, cut. JavaScript reads a header as Latin-1: each byte is one character.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::USER_AGENT)?.as_bytes();
    let text: String = value
        .iter()
        .copied()
        .map(char::from)
        .take(MAX_USER_AGENT)
        .collect();
    Some(text).filter(|text| !text.is_empty())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use axum::{
        body::{Body, to_bytes},
        handler::Handler,
        http::{HeaderValue, Method},
        routing::any_service,
    };
    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde::Deserialize;
    use serde_json::Value;
    use sqlx::{Connection, PgConnection};

    use super::*;

    /// A request and what the TypeScript route answered and left (`oracle/route.ts`).
    #[derive(Deserialize)]
    struct Case {
        name: String,
        ip: String,
        /// Each character is one byte.
        agent: Vec<String>,
        body: String,
        /// In the place of a long body: its fields, with a name to repeat.
        times: Option<Value>,
        before: Vec<String>,
        after: Vec<String>,
        status: u16,
        headers: Vec<(String, String)>,
        text: String,
        left: String,
        /// Level and event name of each line of the route itself.
        log: Vec<(String, String)>,
    }

    struct Line {
        ours: bool,
        level: String,
        /// The event name.
        message: String,
        /// Every field, the message too.
        all: String,
    }

    impl tracing::field::Visit for Line {
        fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
            let text = format!("{v:?}");
            self.all += &format!("{f}={text} ");
            if f.name() == "message" {
                self.message = text;
            }
        }
    }

    /// The lines a live server writes, of every crate; without a subscriber crate.
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<Line>>>);

    impl tracing::Subscriber for Log {
        fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
            *m.level() <= tracing::Level::INFO
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut line = Line {
                ours: event.metadata().target().starts_with("eno_account"),
                level: event.metadata().level().as_str().to_lowercase(),
                message: String::new(),
                all: String::new(),
            };
            event.record(&mut line);
            self.0.lock().unwrap().push(line);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The contact, name and website of a form, as sent and as saved.
    fn personal(body: &str) -> Vec<String> {
        let Ok(body) = serde_json::from_str::<Value>(body) else {
            return Vec::new();
        };
        let sent =
            ["contact", "name", "website"].map(|name| body[name].as_str().map(str::to_owned));
        let mut all: Vec<_> = sent.into_iter().flatten().collect();
        if let Intake::Lead(lead) = validate_intake(&body) {
            let (Contact::Email(contact) | Contact::Phone(contact)) = lead.contact;
            all.extend([contact, lead.website]);
            all.extend(lead.name);
        }
        all.retain(|text| !text.trim().is_empty());
        all
    }

    fn cx(database: &str) -> Cx {
        Cx {
            db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::default()),
        }
    }

    fn request(method: Method, ip: &str, body: impl Into<Body>) -> Request {
        Request::builder()
            .method(method)
            .uri("/api/business-intake")
            .extension(ClientIp(Arc::from(ip)))
            .body(body.into())
            .unwrap()
    }

    /// Status, headers and body.
    async fn ask(cx: &Cx, request: Request) -> (u16, Vec<(String, String)>, String) {
        let service = any_service(routes().with_state(cx.clone()));
        let answer = Handler::call(service, request, ()).await;
        let status = answer.status().as_u16();
        let headers = answer.headers().iter();
        let headers = headers.map(|(name, v)| (name.to_string(), v.to_str().unwrap().to_owned()));
        let headers = headers.collect();
        let body = to_bytes(answer.into_body(), 1000).await.unwrap();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    async fn run(connection: &mut PgConnection, sql: &str) {
        let sql = sqlx::AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(connection).await.unwrap();
    }

    #[test]
    fn the_limits_are_those_of_the_typescript_code() {
        let file = include_str!("../../../../contract/rate-limits.json");
        let file: Value = serde_json::from_str(file).unwrap();
        let sites = file["sites"].as_array().unwrap().iter();
        let sites: Vec<_> = sites
            .filter(|site| site["file"] == "src/app/api/business-intake/route.ts")
            .collect();
        let site = |limit: Limit, key: &str, window: &str| {
            json!({
                "file": "src/app/api/business-intake/route.ts", "kind": "window", "key": key, "window": window,
                "bucket": limit.bucket, "limit": limit.max, "strict": limit.strict,
            })
        };
        let day = site(PER_DAY, &format!("'{WHOLE_SITE}'"), "1 d");
        assert_eq!(sites, [&site(PER_VISITOR, "ip", "1 h"), &day]);
        assert_eq!((PER_VISITOR.window_sec, PER_DAY.window_sec), (3600, 86_400));
    }

    /// Nobody listens at the database's address: a form is then refused, never taken unlimited.
    #[tokio::test]
    async fn every_method_answers_as_next_does() {
        let cx = cx("postgresql://nobody@127.0.0.1:9/none");
        for (method, status, text) in [
            (Method::POST, 429, r#"{"error":"rate_limited"}"#),
            (Method::OPTIONS, 204, ""),
            (Method::GET, 405, ""),
            (Method::HEAD, 405, ""),
            (Method::PUT, 405, ""),
            (Method::PATCH, 405, ""),
            (Method::DELETE, 405, ""),
        ] {
            let got = ask(&cx, request(method.clone(), "203.0.113.9", "{}")).await;
            assert_eq!((got.0, got.2.as_str()), (status, text), "{method}");
            let allow = got.1.iter().find(|(name, _)| name == "allow");
            if method == Method::OPTIONS {
                assert_eq!(allow.unwrap().1, "OPTIONS, POST");
            }
        }
    }

    /// `INTAKE_DB="$(fleetdb area-business-intake-1)"`: a throwaway database with the site's tables. Two of them are emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_and_rows_as_typescript() {
        let url = std::env::var("INTAKE_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let log = Log::default();
        // With one listener in the process, a line that another test's thread reaches first stays silent for all of them.
        let _second = tracing::Dispatch::new(log.clone());
        let _guard = tracing::subscriber::set_default(log.clone());
        let cx = cx(&url);
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let mut lines =
            include_str!("../../tests/fixtures/area-business-intake-1-route.jsonl").lines();
        let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let empty = head["empty"][0].as_str().unwrap();
        let state = head["state"].as_str().unwrap();

        let mut count = 0;
        for line in lines {
            let mut case: Case = serde_json::from_str(line).unwrap();
            if let Some(mut fields) = case.times {
                let (piece, times): (String, usize) =
                    serde_json::from_value(fields["name"].take()).unwrap();
                fields["name"] = piece.repeat(times).into();
                case.body = fields.to_string();
            }
            run(&mut admin, empty).await;
            for sql in &case.before {
                run(&mut admin, sql).await;
            }
            let personal = personal(&case.body);
            let mut request = request(Method::POST, &case.ip, case.body);
            for agent in &case.agent {
                let bytes: Vec<u8> = agent.chars().map(|c| u8::try_from(c).unwrap()).collect();
                let value = HeaderValue::from_bytes(&bytes).unwrap();
                request.headers_mut().append(header::USER_AGENT, value);
            }
            log.0.lock().unwrap().clear();
            let (status, headers, text) = ask(&cx, request).await;
            let lines = std::mem::take(&mut *log.0.lock().unwrap());
            for Line { all, .. } in &lines {
                let leak = personal.iter().any(|text| all.contains(text.as_str()));
                assert!(!leak, "{}: {all}", case.name);
            }
            let ours = lines.into_iter().filter(|line| line.ours);
            let ours: Vec<_> = ours.map(|line| (line.level, line.message)).collect();
            assert_eq!(ours, case.log, "{}", case.name);
            for sql in &case.after {
                run(&mut admin, sql).await;
            }
            let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(state.to_owned()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            // Next's server names the length itself, axum does it in the answer.
            let headers: Vec<_> = headers
                .into_iter()
                .filter(|(name, _)| name != "content-length")
                .collect();
            assert_eq!(
                (status, headers, text, left),
                (case.status, case.headers, case.text, case.left),
                "{}",
                case.name
            );
            count += 1;
        }
        assert_eq!(count, 50);

        // JavaScript reads the second and the third; no form sends them.
        run(&mut admin, empty).await;
        let fields = r#""website":"shop.vn","contact":"0912345678","consent":true"#;
        for (ip, body) in [
            (
                "198.51.100.1",
                format!("{{{fields}}}{}", " ".repeat(MAX_BODY)),
            ),
            ("198.51.100.2", format!(r#"{{{fields},"ms":1e400}}"#)),
            (
                "198.51.100.3",
                format!(r#"{{{fields},"x":{}{}}}"#, "[".repeat(200), "]".repeat(200)),
            ),
        ] {
            let got = ask(&cx, request(Method::POST, ip, body)).await;
            assert_eq!((got.0, got.2.as_str()), (400, r#"{"error":"bad_body"}"#));
        }

        // The visitor leaves while the row waits for a lock; it is saved all the same.
        let mut other = PgConnection::connect(&url).await.unwrap();
        run(&mut other, r#"BEGIN; LOCK TABLE "Feedback""#).await;
        let form = request(Method::POST, "198.51.100.4", format!("{{{fields}}}"));
        let left = tokio::time::timeout(Duration::from_millis(500), ask(&cx, form)).await;
        assert!(left.is_err());
        run(&mut other, "COMMIT").await;
        let mut rows = 0_i64;
        for _ in 0..200 {
            rows = sqlx::query_scalar(r#"SELECT count(*) FROM "Feedback""#)
                .fetch_one(&mut admin)
                .await
                .unwrap();
            if rows > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(rows, 1);
    }
}

//! `src/app/api/csp-report/route.ts`; unit `area:csp-report#1`, note `area-csp-report-1.md`.
//!
//! Browsers send here what the content policy blocked, or would block, and each report becomes one line in the log. Whatever happens, the
//! answer is an empty 204: it tells a prober nothing, not even that there is a limit.

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::StatusCode,
};
use eno_base::log::mask_string;
use eno_core::cx::Cx;
use eno_guard::{ClientIp, Limit, RateLimiter, exports, read_json_within};
use js_compat::{
    text::utf16_truncate,
    value::{to_text, truthy},
};
use serde_json::Value;

/// Not strict, so that no report of a real visitor is lost.
const LIMIT: Limit = Limit {
    bucket: "csp-report",
    max: 60,
    window_sec: 60,
    strict: false,
};
const MAX_BODY: usize = 16 * 1024;
/// Microsoft Clarity's advertising pixel is blocked on purpose on every page view: it would bury the rest.
const EXPECTED_BLOCK: &str = "https://c.clarity.ms/c.gif";
/// How much of an address is logged, in UTF-16 units.
const SHOWN: usize = 200;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/csp-report", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> StatusCode {
    if let Some(data) = read(&cx.db, &ip, request).await {
        for line in lines(&data, mask_string) {
            tracing::warn!("{line}");
        }
    }
    StatusCode::NO_CONTENT
}

/// The body of a request within the limit. The content type is not looked at: browsers send two of their own.
async fn read(limiter: &impl RateLimiter, ip: &str, request: Request) -> Option<Value> {
    if !limiter.check(&LIMIT, ip).await.allowed {
        return None;
    }
    read_json_within(request, MAX_BODY).await.ok()
}

/// One line for each report, in order. `mask` hides personal data, before the cut: half an address would not be recognised.
fn lines(data: &Value, mask: impl Fn(&str) -> String) -> Vec<String> {
    // The Reporting API sends a list of `{ type, body }`, `report-uri` one object.
    let reports: Vec<&Value> = match data {
        Value::Array(batch) => batch.iter().map(|item| inner(item, "body")).collect(),
        one => vec![inner(one, "csp-report")],
    };
    let mut lines = Vec::new();
    for report in reports {
        if !report.is_object() && !report.is_array() {
            continue;
        }
        let blocked = first(report, &["blocked-uri", "blockedURL", "blocked-url"]);
        // As in TypeScript, the list ends here.
        let Some(blocked) = text(blocked, "unknown") else {
            break;
        };
        if blocked.starts_with(EXPECTED_BLOCK) {
            continue;
        }
        let directive = first(
            report,
            &[
                "violated-directive",
                "effectiveDirective",
                "effective-directive",
            ],
        );
        let doc = first(report, &["document-uri", "documentURL"]);
        let (Some(directive), Some(doc)) = (text(directive, "unknown"), text(doc, "")) else {
            break;
        };
        // `enforce`: the policy blocked it. `report`: only the stricter policy on trial saw it.
        let disposition = report.get("disposition").and_then(Value::as_str);
        let disposition = disposition.filter(|name| matches!(*name, "report" | "enforce"));
        let disposition = disposition.unwrap_or("unknown");
        lines.push(format!(
            "[csp] {} disp={disposition} blocked={} doc={}",
            mask(&directive),
            utf16_truncate(&mask(&blocked), SHOWN),
            utf16_truncate(&mask(&doc), SHOWN),
        ));
    }
    lines
}

/// `value?.[key] ?? value`
fn inner<'a>(value: &'a Value, key: &str) -> &'a Value {
    value
        .get(key)
        .filter(|inner| !inner.is_null())
        .unwrap_or(value)
}

/// `report[a] || report[b] || …`
fn first<'a>(report: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .map(|key| report.get(key))
        .find(|value| truthy(*value))
        .flatten()
}

/// `String(value || or)`. None where JavaScript throws.
fn text(value: Option<&Value>, or: &str) -> Option<String> {
    match value {
        None => Some(or.to_owned()),
        Some(value) if has_no_text(value) => None,
        value => Some(to_text(value)),
    }
}

/// An object with a `toString` of its own, which in JSON is never a function, cannot become text; nor can a list that holds one.
fn has_no_text(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.contains_key("toString"),
        Value::Array(items) => items.iter().any(has_no_text),
        _ => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        future::Future,
        sync::{Arc, Mutex},
    };

    use axum::{body::Body, handler::Handler, http::Method};
    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use eno_guard::Verdict;
    use serde_json::json;

    use super::*;

    fn run<T>(work: impl Future<Output = T>) -> T {
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        runtime.enable_all().build().unwrap().block_on(work)
    }

    /// Answers what it is told to and keeps what it was asked.
    struct Counter {
        allowed: bool,
        asked: Mutex<Vec<(Limit, String)>>,
    }

    impl Counter {
        fn new(allowed: bool) -> Self {
            let asked = Mutex::default();
            Self { allowed, asked }
        }
    }

    impl RateLimiter for Counter {
        async fn check(&self, limit: &Limit, key: &str) -> Verdict {
            self.asked.lock().unwrap().push((*limit, key.to_owned()));
            Verdict {
                allowed: self.allowed,
                reset_sec: 1,
            }
        }
    }

    fn request(body: impl Into<Body>) -> Request {
        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/csp-report")
            .extension(ClientIp(Arc::from("203.0.113.9")));
        request.body(body.into()).unwrap()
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

    /// What the TypeScript route logs for each body, recorded with Bun. TypeScript does not mask, so nothing is masked here.
    #[test]
    fn the_lines_are_those_of_the_typescript_route() {
        let cases = include_str!("../../tests/fixtures/area-csp-report-1.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 200);
        let counter = Counter::new(true);
        for case in &cases {
            let body: Vec<u8> = if let Some(text) = case["text"].as_str() {
                text.into()
            } else if let Some(bytes) = case["bytes"].as_array() {
                let byte = |b: &Value| u8::try_from(b.as_u64().unwrap()).unwrap();
                bytes.iter().map(byte).collect()
            } else {
                let times = case["repeat"][1].as_u64().unwrap();
                let body = case["repeat"][0].as_str().unwrap().repeat(times as usize);
                (body + case["repeat"][2].as_str().unwrap()).into()
            };
            let data = run(read(&counter, "203.0.113.9", request(body)));
            // JavaScript reads these and Rust does not; the answer is the same.
            if case.get("onlyJavascript").is_some() {
                assert_eq!(data, None);
                continue;
            }
            let mut runs: Vec<(String, u64)> = Vec::new();
            for line in data.iter().flat_map(|data| lines(data, str::to_owned)) {
                match runs.last_mut() {
                    Some((last, times)) if *last == line => *times += 1,
                    _ => runs.push((line, 1)),
                }
            }
            assert_eq!(json!(runs), case["lines"], "{case}");
        }
    }

    #[test]
    fn a_line_is_masked_before_it_is_cut() {
        let mask = |text: &str| text.replace("SECRET", "***");
        let report = |blocked: &str| json!({ "violated-directive": "SECRET", "blocked-uri": blocked, "document-uri": blocked });
        let start = "x".repeat(197);
        let found = lines(&report(&format!("{start}SECRET-end")), mask);
        assert_eq!(
            found,
            [format!(
                "[csp] *** disp=unknown blocked={start}*** doc={start}***"
            )]
        );
    }

    /// As a browser sends it, with an address in the page's query.
    const REPORT: &str = r#"{"csp-report":{"document-uri":"https://eno.vn/en?to=someone@example.com","violated-directive":"script-src","blocked-uri":"https://ads.example/x.js","disposition":"enforce"}}"#;

    #[test]
    fn a_report_is_logged_without_the_address() {
        let found = lines(&serde_json::from_str(REPORT).unwrap(), mask_string);
        assert_eq!(found.len(), 1);
        assert!(!found[0].contains("someone@"), "{}", found[0]);
        let start = "[csp] script-src disp=enforce blocked=https://ads.example/x.js doc=https://eno.vn/en?to=";
        assert!(found[0].starts_with(start), "{}", found[0]);
        // The longest body the route reads.
        let long = json!({ "csp-report": { "document-uri": "a.".repeat(MAX_BODY / 2) } });
        assert_eq!(lines(&long, mask_string).len(), 1);
    }

    #[test]
    fn a_refused_request_is_counted_and_not_read() {
        let body = r#"{"csp-report":{}}"#;
        for (allowed, data) in [(false, None), (true, Some(json!({ "csp-report": {} })))] {
            let counter = Counter::new(allowed);
            assert_eq!(run(read(&counter, "2001:db8::1", request(body))), data);
            let asked = counter.asked.into_inner().unwrap();
            assert_eq!(asked, [(LIMIT, "2001:db8::1".to_owned())]);
        }
        let mut named = request(body);
        let length = (MAX_BODY + 1).into();
        named.headers_mut().insert("content-length", length);
        assert_eq!(run(read(&Counter::new(true), "a", named)), None);
    }

    #[test]
    fn the_limit_is_that_of_the_typescript_code() {
        let file = include_str!("../../../../contract/rate-limits.json");
        let file: Value = serde_json::from_str(file).unwrap();
        let sites = file["sites"].as_array().unwrap().iter();
        let sites: Vec<_> = sites
            .filter(|site| site["file"] == "src/app/api/csp-report/route.ts")
            .collect();
        assert_eq!(
            sites,
            [&json!({
                "file": "src/app/api/csp-report/route.ts", "kind": "window", "key": "clientIp(req)", "window": "1 m",
                "bucket": LIMIT.bucket, "limit": LIMIT.max, "strict": LIMIT.strict,
            })]
        );
        assert_eq!(LIMIT.window_sec, 60);
    }

    /// Nobody listens at the database's address, so this also shows that the answer does not depend on it.
    #[test]
    fn every_answer_is_empty() {
        run(async {
            let cx = cx("postgresql://nobody@127.0.0.1:9/none");
            for (method, body, status) in [
                (Method::POST, REPORT, 204),
                (Method::POST, "[]", 204),
                (Method::POST, "", 204),
                (Method::POST, "{", 204),
                (Method::OPTIONS, "", 204),
                (Method::GET, "", 405),
                (Method::HEAD, "", 405),
                (Method::PUT, "[]", 405),
                (Method::PATCH, "[]", 405),
                (Method::DELETE, "", 405),
            ] {
                let mut request = request(body);
                *request.method_mut() = method.clone();
                let route = exports().post(post).done();
                let answer = Handler::call(route, request, cx.clone()).await;
                assert_eq!(answer.status().as_u16(), status, "{method} {body}");
                assert!(answer.headers().get("content-type").is_none(), "{method}");
                let body = axum::body::to_bytes(answer.into_body(), 9).await.unwrap();
                assert!(body.is_empty(), "{method}");
            }
        });
    }

    /// Run by hand beside `oracle/limit.ts`, which spends the budget of `198.51.100.7` first: both servers must count in one row.
    #[test]
    #[ignore = "needs CSP_REPORT_DB, the address of an empty test database"]
    fn both_servers_share_one_budget() {
        let database = std::env::var("CSP_REPORT_DB").unwrap();
        run(async {
            let db = cx(&database).db;
            let passed = async |ip: &str| read(&db, ip, request("[]")).await.is_some();
            assert!(!passed("198.51.100.7").await);
            let mut all = Vec::new();
            for _ in 0..62 {
                all.push(passed("2001:db8::7").await);
            }
            let refused = all.iter().filter(|passed| !**passed).count();
            assert_eq!((refused, all[60], all[61]), (2, false, false));
        });
    }
}

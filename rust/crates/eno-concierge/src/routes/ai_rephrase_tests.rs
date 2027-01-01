#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router, body::Body, body::to_bytes, extract::Request, handler::Handler, response::Response,
    routing::any_service,
};
use eno_ai::{
    claude_first::{
        Ai, AiEnv, CallOpts, GeminiApi, GeminiError, GenRequest, GenResponse, claude_first,
    },
    gemini::GeminiClients,
};
use eno_base::gemini_model::CLAUDE_MODEL;
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use futures_util::{future::BoxFuture, stream::BoxStream};
use js_compat::base64;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Mutex as AsyncMutex, Semaphore},
    time::timeout,
};

use super::{MAX_BODY, answer, place, routes};

/// The tests with a database share it.
pub(in crate::routes) static DATABASE: AsyncMutex<()> = AsyncMutex::const_new(());

/// `ENO_AI_DB="$(fleetdb area-ai-1)"`
pub(in crate::routes) fn database() -> String {
    let url = std::env::var("ENO_AI_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// A visitor whose session has just ended: Next refreshes it, and the auth server knows the new one. Both are one stand-in here.
pub(in crate::routes) struct Visitor {
    pub cx: Cx,
    /// The cookie as the browser sends it.
    pub ended: String,
    /// What Next sets.
    pub fresh: String,
    /// Of this run only, so that the limits of the day start at nothing.
    pub run: String,
}

impl Visitor {
    pub(in crate::routes) async fn new(database: &str, more: &[(&str, &str)]) -> Self {
        let now = DbTime::now().millis();
        let me = format!("00000000-0000-4000-8000-{now:012x}");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mut config = vec![
            ("NEXT_PUBLIC_SUPABASE_URL", base.as_str()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ];
        config.extend_from_slice(more);
        let config = config
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v.to_owned()));
        let config = Arc::new(Config::new(config));
        let http = SupabaseHttp::new(&config).unwrap().unwrap();
        // A token that only the auth server can judge.
        let cookie = |left: i64| {
            let end = now / 1000 + left;
            let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
            let (head, body) = (json!({ "alg": "HS256" }), json!({ "sub": me, "exp": end }));
            let token = format!("{}.{}.{}", part(head), part(body), part(json!("x")));
            let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": end });
            format!("{}={session}", http.cookie_name())
        };
        let (ended, fresh) = (cookie(-5), format!("{}; Path=/; Secure", cookie(3600)));
        let (person, set) = (me.clone(), fresh.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = vec![0; 65536];
                let size = stream.read(&mut got).await.unwrap();
                let got = String::from_utf8_lossy(&got[..size]).into_owned();
                let (cookie, body) = if got.starts_with("POST /api/internal/session ") {
                    let body = json!({ "userId": person });
                    (format!("Set-Cookie: {set}\r\n"), body)
                } else {
                    let user = json!({ "id": person, "email": "a@example.test", "app_metadata": {}, "user_metadata": {} });
                    (String::new(), user)
                };
                let body = body.to_string();
                let answer = format!(
                    "HTTP/1.1 200 x\r\nContent-Type: application/json\r\nConnection: close\r\n{cookie}Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&database).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(&base, &"b".repeat(64)).unwrap(),
            storage: None,
            config,
        };
        Self {
            cx,
            ended,
            fresh,
            run: me,
        }
    }

    pub(in crate::routes) fn clients(&self) -> Arc<GeminiClients> {
        Arc::new(GeminiClients::new(AiEnv::new(self.cx.config.clone())))
    }

    /// Through the router, as the server would. Status, cookies, body.
    pub(in crate::routes) async fn post(
        &self,
        routes: &Router<Cx>,
        path: &str,
        signed_in: bool,
        body: impl Into<Body>,
    ) -> (u16, Vec<String>, String) {
        let mut request = Request::post(path).extension(ClientIp(Arc::from(self.run.as_str())));
        if signed_in {
            request = request.header("cookie", &self.ended);
        }
        let service = any_service(routes.clone().with_state(self.cx.clone()));
        let response = Handler::call(service, request.body(body.into()).unwrap(), ()).await;
        let set = response.headers().get_all("set-cookie").iter();
        let set = set.map(|v| v.to_str().unwrap().to_owned()).collect();
        let (status, body) = read(response).await;
        (status, set, body)
    }
}

pub(in crate::routes) const NO_DATABASE: &str = "postgresql://nobody@127.0.0.1:9/none";
pub(in crate::routes) const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;

/// The model: it keeps what it was asked and answers the script. No script is a failure.
pub(in crate::routes) struct Stub {
    say: Option<String>,
    /// It answers only once there is a permit.
    may: Arc<Semaphore>,
    pub asked: Arc<Mutex<Vec<Value>>>,
}

impl GeminiApi for Stub {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        let asked = json!({ "model": req.model, "contents": req.contents, "config": req.config });
        self.asked.lock().unwrap().push(asked);
        let out = match &self.say {
            Some(text) => Ok(GenResponse {
                text: text.clone(),
                candidates: Vec::new(),
                usage_metadata: None,
                model_version: None,
            }),
            None => Err(GeminiError {
                name: "Error".to_owned(),
                status: None,
                message: "down".to_owned(),
            }),
        };
        Box::pin(async move {
            let _may = self.may.acquire().await;
            out
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _req: &'a GenRequest,
        _o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        panic!("no stream here")
    }

    fn count_tokens<'a>(
        &'a self,
        _req: &'a GenRequest,
        _o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        panic!("no count here")
    }
}

/// Without an Anthropic key the client hands the request to Gemini as it is.
pub(in crate::routes) fn model(say: Option<&str>) -> (Ai, Arc<Mutex<Vec<Value>>>) {
    slow_model(say, Arc::new(Semaphore::new(1)))
}

pub(in crate::routes) fn slow_model(
    say: Option<&str>,
    may: Arc<Semaphore>,
) -> (Ai, Arc<Mutex<Vec<Value>>>) {
    let asked = Arc::<Mutex<Vec<Value>>>::default();
    let stub = Stub {
        say: say.map(str::to_owned),
        may,
        asked: asked.clone(),
    };
    let ai = claude_first(&AiEnv::default(), Some(Arc::new(stub)), CLAUDE_MODEL).unwrap();
    (ai, asked)
}

/// A long prompt is stored as its difference from the first of its kind.
#[derive(Default)]
pub(in crate::routes) struct Prompts(Vec<char>);

impl Prompts {
    pub(in crate::routes) fn open(&mut self, packed: &Value) -> String {
        if let Some(base) = packed.get("base").and_then(Value::as_str) {
            self.0 = base.chars().collect();
            return base.to_owned();
        }
        let n = |key: &str| usize::try_from(packed[key].as_u64().unwrap()).unwrap();
        let head: String = self.0[..n("p")].iter().collect();
        let tail: String = self.0[self.0.len() - n("s")..].iter().collect();
        format!("{head}{}{tail}", packed["m"].as_str().unwrap())
    }
}

/// Numbers as JavaScript writes them, so that 5.0 and 5 are one.
pub(in crate::routes) fn norm(value: &Value) -> Value {
    serde_json::from_str(&js_compat::json::stringify(value).unwrap()).unwrap()
}

pub(in crate::routes) async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 1 << 22).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

const CASES: [&str; 1] = [include_str!(
    "../../tests/fixtures/area-ai-1-rephrase-1.jsonl"
)];

#[tokio::test]
async fn answers_as_the_typescript() {
    let mut prompts = Prompts::default();
    let mut n = 0;
    for line in CASES.iter().flat_map(|file| file.lines()) {
        // The recording may hold half of a character, which `serde_json` alone refuses.
        let case = js_compat::json::parse(line).unwrap();
        let (ai, asked) = model(case["case"]["model"].as_str());
        let body = case["case"]["body"].as_str().unwrap().to_owned();
        let request = Request::new(Body::from(body));
        let (status, out) = read(answer(&ai, async { Ok(()) }, request).await).await;
        assert_eq!(json!(status), case["status"], "{line}");
        assert_eq!(out, case["out"].as_str().unwrap(), "{line}");
        let mut calls = Vec::new();
        for call in case["calls"].as_array().unwrap() {
            let mut call = call[1].clone();
            call["contents"] = prompts.open(&call["contents"]).into();
            calls.push(norm(&call));
        }
        let asked: Vec<Value> = asked.lock().unwrap().iter().map(norm).collect();
        assert_eq!(asked, calls, "{line}");
        n += 1;
    }
    assert!(n >= 50, "{n}");
}

#[tokio::test]
async fn a_refused_caller_is_answered_before_the_body_is_read() {
    let (ai, asked) = model(Some("x"));
    let refused = eno_guard::error_text(axum::http::StatusCode::UNAUTHORIZED, "auth_required");
    let request = Request::new(Body::from("not json"));
    let (status, out) = read(answer(&ai, async { Err(Box::new(refused)) }, request).await).await;
    assert_eq!(
        (status, out.as_str()),
        (401, r#"{"error":"auth_required"}"#)
    );
    assert!(asked.lock().unwrap().is_empty());
}

/// Next takes a long body and the route cuts the text itself.
#[tokio::test]
async fn a_long_body_is_read_up_to_a_megabyte() {
    let long = |size: usize| {
        let frame = r#"{"text":""}"#.len();
        json!({ "text": "x".repeat(size - frame) }).to_string()
    };
    for (size, status, asks) in [
        (100_000, 200, 1),
        (MAX_BODY, 200, 1),
        (MAX_BODY + 1, 400, 0),
    ] {
        let (ai, asked) = model(Some("better"));
        let request = Request::new(Body::from(long(size)));
        let (got, _) = read(answer(&ai, async { Ok(()) }, request).await).await;
        assert_eq!((got, asked.lock().unwrap().len()), (status, asks), "{size}");
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_few_large_bodies_are_in_memory() {
    let named = |length: Option<usize>| {
        let length = length.map(|length| ("content-length".parse().unwrap(), length.into()));
        length.into_iter().collect::<axum::http::HeaderMap>()
    };
    let large = Semaphore::new(1);
    let first = place(&large, &named(None)).await.unwrap();
    assert!(first.is_some());
    for length in [0, eno_guard::JSON_BODY_CAP, MAX_BODY + 1] {
        assert!(place(&large, &named(Some(length))).await.unwrap().is_none());
    }
    let refused = place(&large, &named(Some(MAX_BODY))).await.unwrap_err();
    assert_eq!(refused.status(), 503);
    drop(first);
    let next = place(&large, &named(Some(MAX_BODY))).await.unwrap();
    assert!(next.is_some());
}

/// While the model works, nothing of the body is there and its place is free: more of them reach it than there are places.
#[tokio::test]
async fn a_model_keeps_no_large_body_in_memory() {
    let may = Arc::new(Semaphore::new(0));
    let (ai, asked) = slow_model(Some("better"), may.clone());
    let one = || {
        let body = json!({ "text": "x".repeat(100_000) }).to_string();
        answer(&ai, async { Ok(()) }, Request::new(Body::from(body)))
    };
    let all = async { tokio::join!(one(), one(), one(), one()) };
    let see = async {
        while asked.lock().unwrap().len() < 4 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        may.add_permits(4);
    };
    let done = timeout(Duration::from_secs(2), async { tokio::join!(all, see) });
    let ((a, b, c, d), ()) = done.await.unwrap();
    assert!([a, b, c, d].iter().all(|answer| answer.status() == 200));
}

#[tokio::test]
async fn without_a_model_nobody_is_asked_who_they_are() {
    let visitor = Visitor::new(NO_DATABASE, &[]).await;
    let routes = routes(visitor.clients());
    let got = visitor
        .post(&routes, super::PATH, true, r#"{"text":"a bike"}"#)
        .await;
    let expected = r#"{"error":"ai_unavailable"}"#;
    assert_eq!(got, (503, Vec::new(), expected.to_owned()));
}

/// No request of this test gets as far as the model.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_somebody_signed_in_and_their_new_cookies_go_on_the_answer() {
    let _turn = DATABASE.lock().await;
    let visitor = Visitor::new(&database(), &[("GEMINI_API_KEY", "k")]).await;
    let routes = routes(visitor.clients());
    let got = visitor.post(&routes, super::PATH, false, "{}").await;
    assert_eq!(got, (401, Vec::new(), SIGNED_OUT.to_owned()));
    let got = visitor.post(&routes, super::PATH, true, "{}").await;
    let short = r#"{"error":"too_short"}"#.to_owned();
    assert_eq!(got, (400, vec![visitor.fresh.clone()], short));
}

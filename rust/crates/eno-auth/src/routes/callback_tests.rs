//! Apple's settings and the auth server's record of a code are other files'. With a database: the hand-off and the profile.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use axum::{
    body::Body,
    http::{Method, header::SET_COOKIE},
};
use eno_db::sqlx::{self, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;
use crate::{
    handoff::nonce_hash,
    routes::{
        confirm,
        return_tests::{Case, Events, compare, context, signed, text},
    },
};

struct World {
    given: Value,
    client: Option<String>,
    events: Events,
}

impl World {
    fn event(&self, event: Value) {
        self.events.lock().unwrap().push(event);
    }
}

impl Outside for World {
    fn apple_on_offer(&self) -> bool {
        self.given["apple"] != false
    }

    fn apple_client(&self) -> Option<&str> {
        self.client.as_deref()
    }

    async fn provider_of(&self, code: &str) -> Option<CodeProvider> {
        self.event(json!(["flow", code]));
        let flow = &self.given["flow"];
        if flow == "hangs" {
            std::future::pending::<()>().await;
        }
        Some(CodeProvider {
            provider: text(&flow["provider"])?,
            user_id: flow["userId"].as_str().map(|id| id.parse().unwrap()),
        })
    }

    async fn keep_apple(&self, token: StoreToken) {
        let id = token.user_id.to_string();
        self.event(json!([
            "store",
            id,
            token.client_id,
            token.apple_sub,
            token.refresh_token
        ]));
    }

    async fn park(&self, nonce: &str, code: &str, _: &str) -> Result<bool, Error> {
        self.event(json!(["park", nonce, code]));
        if self.given["park"] == "throws" {
            return Err(Error::Other("no database".to_owned()));
        }
        Ok(self.given["park"] != false)
    }
}

async fn ask(case: Case) -> Response {
    let kit = Kit::new(&case.cx);
    let visit = Visit::new(&case.request);
    let client = case
        .world
        .get("client")
        .map_or(Some("vn.eno.web".to_owned()), text);
    let world = World {
        given: case.world,
        client,
        events: case.events,
    };
    callback(&case.cx, &kit, &visit, &world).await
}

#[tokio::test]
async fn errors_and_hand_ons_are_typescripts() {
    let recorded = include_str!("../../tests/fixtures/area-page-lang-1-callback.jsonl");
    compare("callback", recorded, 80, ask).await;
}

#[tokio::test]
async fn a_code_signs_in_as_in_typescript() {
    let recorded = include_str!("../../tests/fixtures/area-page-lang-1-exchange.jsonl");
    compare("callback", recorded, 25, ask).await;
}

async fn send(routes: Router, method: Method, uri: &str, cookie: &str) -> Response {
    let request = Request::builder().method(method).uri(uri);
    let request = request.header("host", "eno.vn").header("cookie", cookie);
    routes
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_head_spends_nothing() {
    let events = Events::default();
    let cx = context(json!({}), false, &json!({}), &events, None, None).await;
    let both = routes().merge(confirm::routes()).with_state(cx);
    let link = signed("/auth/confirm?token_hash=h&type=email");
    for uri in ["/auth/callback?code=c", &link] {
        for (method, status) in [
            (Method::HEAD, 405),
            (Method::POST, 405),
            (Method::OPTIONS, 204),
            (Method::GET, 307),
        ] {
            let answer = send(both.clone(), method.clone(), uri, "").await;
            assert_eq!(answer.status().as_u16(), status, "{method} {uri}");
        }
    }
    // The confirm's one question; without a verifier the callback has none.
    assert_eq!(events.lock().unwrap().len(), 1);
}

/// The answer is that of any other failure, and the auth server is not asked.
#[tokio::test]
async fn a_link_we_did_not_sign_is_not_asked_about() {
    let events = Events::default();
    let cx = context(json!({}), false, &json!({}), &events, None, None).await;
    let ours = signed("/auth/confirm?token_hash=h&type=email");
    let other_kind = ours.replace("type=email", "type=signup");
    let other_hash = ours.replace("token_hash=h", "token_hash=i");
    for (link, asked) in [
        ("/auth/confirm?token_hash=h&type=email", 0),
        ("/auth/confirm?token_hash=h&type=email&sig=x", 0),
        (&other_kind, 0),
        (&other_hash, 0),
        (&ours, 1),
    ] {
        let routes = confirm::routes().with_state(cx.clone());
        let answer = send(routes, Method::GET, link, "").await;
        assert_eq!(answer.status().as_u16(), 307, "{link}");
        assert_eq!(answer.headers()["location"], "https://eno.vn/?auth_error=1");
        assert_eq!(events.lock().unwrap().len(), asked, "{link}");
    }
}

/// Next, which makes the profile the cookies ask for.
async fn next_app(database: String, id: Uuid) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let got = String::from_utf8_lossy(&got).into_owned();
            assert!(got.contains("sb-127-auth-token=base64-"), "{got}");
            let mut db = PgConnection::connect(&database).await.unwrap();
            let sql = r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ($1, 'u', now())"#;
            sqlx::query(sql).bind(id).execute(&mut db).await.unwrap();
            let body = format!(r#"{{"userId":"{id}"}}"#);
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 X\r\nSet-Cookie: made=1; Path=/\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

/// `AREA_PAGE_LANG_1_DB="$(fleetdb area-page-_lang_-1)"`: a throwaway database with the site's tables, two of which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_new_account_answers_first_and_a_hand_off_waits() {
    let url = std::env::var("AREA_PAGE_LANG_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let table = "DROP TABLE IF EXISTS public.auth_handoff; CREATE TABLE public.auth_handoff (nonce_hash text PRIMARY KEY, auth_url text, code text,
        pair_hmac text, pair_expires timestamptz, browser_hash text, attempts smallint NOT NULL DEFAULT 0, state text NOT NULL,
        created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL); TRUNCATE \"Profile\" CASCADE";
    sqlx::raw_sql(table).execute(&mut admin).await.unwrap();

    let id = Uuid::from_u128(7);
    let next = next_app(url.clone(), id).await;
    let session = json!({
        "access_token": "a.b.c", "refresh_token": "r", "expires_in": 3600, "expires_at": 4_102_444_800_i64, "user": { "id": id },
    });
    let answers = json!({ "verify": [[200, session.to_string()]] });
    let cx = context(
        answers,
        false,
        &json!({}),
        &Events::default(),
        Some(&url),
        Some(&next),
    )
    .await;
    let link = &signed("/auth/confirm?token_hash=h&type=email&next=%2Fx%3Fa%3D1");
    let to = |answer: &Response| answer.headers()["location"].to_str().unwrap().to_owned();
    let cookies = |answer: &Response| answer.headers().get_all(SET_COOKIE).iter().count();
    for (sql, expected, set) in [
        // No row: Next makes it, and its cookie goes along.
        ("SELECT 1", "https://eno.vn/onboard?next=%2Fx%3Fa%3D1", 2),
        ("SELECT 1", "https://eno.vn/onboard?next=%2Fx%3Fa%3D1", 1),
        (
            r#"UPDATE "Profile" SET "accountType" = 'individual'"#,
            "https://eno.vn/x?a=1",
            1,
        ),
    ] {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
        let answer = send(
            confirm::routes().with_state(cx.clone()),
            Method::GET,
            link,
            "",
        )
        .await;
        assert_eq!((to(&answer).as_str(), cookies(&answer)), (expected, set));
    }

    let nonce = "n".repeat(43);
    let there = format!("/auth/callback?handoff={nonce}&code=c-1&via=zalo");
    let back = |ok: u8| format!("https://eno.vn/auth/escape/confirm?h={nonce}&ok={ok}&via=zalo");
    let routes = routes().with_state(cx);
    let answer = send(routes.clone(), Method::GET, &there, "").await;
    assert_eq!((to(&answer), cookies(&answer)), (back(0), 0));
    let row = "INSERT INTO public.auth_handoff (nonce_hash, state, expires_at) VALUES ($1, 'pending', now() + interval '1 minute')";
    sqlx::query(row)
        .bind(nonce_hash(&nonce))
        .execute(&mut admin)
        .await
        .unwrap();
    // The second one finds a code there and changes nothing.
    for (ok, set) in [(1, 1), (0, 0)] {
        let answer = send(routes.clone(), Method::GET, &there, "").await;
        assert_eq!((to(&answer), cookies(&answer)), (back(ok), set));
    }
    let kept: (String, String, bool) =
        sqlx::query_as("SELECT code, state, browser_hash IS NOT NULL FROM public.auth_handoff")
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(
        kept,
        ("c-1".to_owned(), "awaiting_consent".to_owned(), true)
    );
}

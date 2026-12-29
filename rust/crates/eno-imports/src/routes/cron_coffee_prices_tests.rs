//! `oracle/route.ts` recorded the TypeScript route with the sheet, the lots and `updateListingCore` stood in; here the same stand in.

use std::sync::Mutex;

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, Request, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck, sqlx::Connection as _};
use eno_fetch::{Fetch, HangUp};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

const ROUTE: [&str; 4] = [
    include_str!("../../tests/fixtures/coffee_sync/route-1.jsonl"),
    include_str!("../../tests/fixtures/coffee_sync/route-2.jsonl"),
    include_str!("../../tests/fixtures/coffee_sync/route-3.jsonl"),
    include_str!("../../tests/fixtures/coffee_sync/route-4.jsonl"),
];
const DRY: &str = include_str!("../../tests/fixtures/coffee_sync/dry.jsonl");
const EDIT: &str = include_str!("../../tests/fixtures/coffee_sync/edit.json");

#[derive(Default)]
struct Fake {
    lots: Vec<Lot>,
    fail: Map<String, Value>,
    db_down: bool,
    updates: Mutex<Vec<Value>>,
    logs: Mutex<Vec<Value>>,
}

impl Outside for Fake {
    fn lots<'a>(&'a self, _: &'a Cx) -> BoxFuture<'a, Result<Vec<Lot>, Error>> {
        Box::pin(async {
            if self.db_down {
                return Err(Error::Other("db down".to_owned()));
            }
            Ok(self.lots.clone())
        })
    }

    fn update<'a>(
        &'a self,
        _: &'a Cx,
        id: &'static str,
        price: f64,
    ) -> BoxFuture<'a, Result<Value, Error>> {
        Box::pin(async move {
            let how = self.fail.get(id).and_then(Value::as_str);
            if how == Some("throw") {
                return Err(Error::Other("db timeout".to_owned()));
            }
            self.updates
                .lock()
                .unwrap()
                .push(json!([id, { "price": price }]));
            Ok(match how {
                Some("listing_check_limit") => {
                    json!({ "ok": false, "code": 422, "error": how, "detail": "why" })
                }
                Some(error) => json!({ "ok": false, "code": 422, "error": error }),
                None => json!({ "ok": true }),
            })
        })
    }

    fn log(&self, message: String, context: Value) {
        self.logs.lock().unwrap().push(json!([message, context]));
    }
}

/// Answers each call with this and keeps what was asked.
async fn sheet(status: u64, body: String) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/q", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            let mut part = [0; 4096];
            // The request ends where its JSON body does.
            while !got.ends_with(b"}}") {
                match stream.read(&mut part).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&part[..n]),
                }
            }
            seen.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&got).into_owned());
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(body.as_bytes()).await;
        }
    });
    (url, asked)
}

fn cx(url: &str, db: &str, extra: &[(&str, &str)]) -> Cx {
    let mut config = vec![
        ("CRON_SECRET".to_owned(), "sekret".to_owned()),
        (
            "NEXT_PUBLIC_ENO_EDITION".to_owned(),
            "marketplace".to_owned(),
        ),
    ];
    config.extend(
        extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
    Cx {
        db: Db::open(&DbConfig::new(db).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[url]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

const NO_DB: &str = "postgresql://postgres@127.0.0.1:9/none";

async fn ask(
    routes: Router<Cx>,
    cx: &Cx,
    method: Method,
    query: &str,
    auth: Option<&str>,
) -> (u16, Option<String>, String) {
    let uri = format!("{PATH}{query}");
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = auth {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes.with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, kind, String::from_utf8(body.to_vec()).unwrap())
}

/// The log lines, without the two whose message is the runtime's own text (decision 16).
fn comparable(logs: &Value) -> Vec<String> {
    let logs = logs.as_array().unwrap().iter();
    logs.map(|line| {
        let ctx = &line[1];
        let runtime = ctx["step"] == "sheet fetch" || ctx["op"] == "route.unhandled";
        let message = if runtime { &Value::Null } else { &line[0] };
        js_compat::json::stringify(&json!([message, ctx])).unwrap()
    })
    .collect()
}

#[tokio::test]
async fn the_route_answers_as_typescript() {
    let mut count = 0;
    for line in ROUTE.iter().flat_map(|file| file.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        let body = case["sheet"].as_str().unwrap().to_owned();
        let (url, asked) = sheet(case["status"].as_u64().unwrap(), body).await;
        let fake = Arc::new(Fake {
            lots: case["lots"]
                .as_array()
                .unwrap()
                .iter()
                .map(|lot| Lot {
                    id: lot["id"].as_str().unwrap().to_owned(),
                    price: lot["price"].as_f64().unwrap(),
                    status: lot["status"].as_str().unwrap().to_owned(),
                })
                .collect(),
            fail: case["fail"].as_object().unwrap().clone(),
            db_down: case["dbThrows"] == true,
            ..Fake::default()
        });
        let cx = cx(&url, NO_DB, &[]);
        let routes = router(fake.clone(), url.clone().into());
        let query = case["query"].as_str().unwrap();
        let auth = case["auth"].as_str();
        let (status, kind, got) = ask(routes, &cx, Method::GET, query, auth).await;
        let out = &case["out"];
        assert_eq!(u64::from(status), out["status"].as_u64().unwrap(), "{name}");
        assert_eq!(got, out["body"].as_str().unwrap(), "{name}");
        assert!(kind.unwrap().starts_with("application/json"), "{name}");
        let updates = Value::from(fake.updates.lock().unwrap().clone());
        assert_eq!(
            js_compat::json::stringify(&updates).unwrap(),
            js_compat::json::stringify(&out["updates"]).unwrap(),
            "{name}"
        );
        let logs = Value::from(fake.logs.lock().unwrap().clone());
        assert_eq!(comparable(&logs), comparable(&out["logs"]), "{name}");
        let asked = asked.lock().unwrap();
        // A refused caller asks the sheet nothing.
        assert_eq!(asked.is_empty(), matches!(status, 400 | 401), "{name}");
        if let Some(question) = asked.first() {
            let question = question.to_ascii_lowercase();
            assert!(question.starts_with("post /q http/1.1\r\n"), "{question}");
            assert!(question.contains("content-type: application/json\r\n"));
            assert!(question.contains(&format!("user-agent: {AGENT}\r\n")));
            let sent = js_compat::json::stringify(&sheet_query()).unwrap();
            assert!(question.ends_with(&sent.to_ascii_lowercase()));
        }
        count += 1;
    }
    assert_eq!(count, 37);
}

#[test]
fn the_dry_parameter_is_read_as_typescript_reads_it() {
    let mut count = 0;
    for line in DRY.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let got = match read_dry_run(case["a"].as_str().unwrap()) {
            Some(dry) => dry.to_string(),
            None => "400".to_owned(),
        };
        assert_eq!(case["r"], got.as_str(), "{line}");
        count += 1;
    }
    assert!(count > 400, "{count}");
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let url = "http://127.0.0.1:9/q";
    let cx = cx(url, NO_DB, &[]);
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::DELETE, 405),
    ] {
        let fake = Arc::new(Fake::default());
        let routes = router(fake.clone(), url.into());
        let got = ask(routes, &cx, method.clone(), "", Some("Bearer sekret")).await;
        assert_eq!(got.0, status, "{method}");
        assert!(fake.logs.lock().unwrap().is_empty());
    }
}

/// The read of the lots on real rows. The tables are cut down to the columns the queries name.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_lots_are_eno_tradings_inside_the_scope() {
    let db_url = std::env::var("ENO_COFFEE_SYNC_DB").unwrap();
    assert!(db_url.contains("@127.0.0.1:5571/"), "only the fleet's own");
    let cx = cx(
        "http://127.0.0.1:9/q",
        &db_url,
        &[("HIDDEN_DESK_OWNER_EMAILS", "desk@test.invalid")],
    );
    let id = |i: usize| COFFEE_ROWS[i].0.as_str();
    let seller = ENO_TRADING_SELLER_ID;
    // `fleetdb` gives the site's own tables, empty; the rows left by an earlier run are removed.
    let setup = format!(
        r#"DELETE FROM "Listing"; DELETE FROM "Seller"; DELETE FROM "Profile"; DELETE FROM "Category";
        INSERT INTO "Profile" (id, email, "updatedAt") VALUES
            ('00000000-0000-4000-8000-000000000001', 'desk@test.invalid', now()),
            ('00000000-0000-4000-8000-000000000002', 'shop@test.invalid', now());
        INSERT INTO "Seller" (id, "ownerId", name) VALUES
            ('desk', '00000000-0000-4000-8000-000000000001', 'd'),
            ('{seller}', '00000000-0000-4000-8000-000000000002', 'e'),
            ('somebody', NULL, 's');
        INSERT INTO "Category" (id, slug, name, "nameVi", color, icon) VALUES
            ('teach', 'teachers', 't', 't', 'c', 'i'), ('goods', 'goods', 'g', 'g', 'c', 'i');
        INSERT INTO "Listing" (id, price, status, "priceUnit", "sellerId", "categoryId",
            title, description, images, location, city, "updatedAt")
        SELECT id, price, status, unit, seller, category, 't', 'd', '[]', 'l', 'c', now() FROM (VALUES
            ('{}', 114000, 'active', 'VND/kg', '{seller}', 'goods'),
            ('{}', 76500.5, 'hidden', 'VND/kg', '{seller}', 'goods'),
            ('{}', 1, 'active', 'VND', '{seller}', 'goods'),
            ('{}', 1, 'active', 'VND/kg', 'somebody', 'goods'),
            ('{}', 1, 'active', 'VND/kg', '{seller}', 'teach'),
            ('not-pinned', 1, 'active', 'VND/kg', '{seller}', 'goods')
        ) AS rows (id, price, status, unit, seller, category)"#,
        id(0),
        id(1),
        id(2),
        id(3),
        id(4),
    );
    // The pool takes prepared reads only; the tables are made on a connection of their own.
    let mut admin = sqlx::PgConnection::connect(&db_url).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(setup))
        .execute(&mut admin)
        .await
        .unwrap();
    let lots = App.lots(&cx).await.unwrap();
    let mut expected = vec![
        Lot {
            id: id(0).to_owned(),
            price: 114_000.0,
            status: "active".to_owned(),
        },
        Lot {
            id: id(1).to_owned(),
            price: 76_500.5,
            status: "hidden".to_owned(),
        },
    ];
    expected.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(lots, expected);

    // An allow-list without eno Trading leaves nothing, and no desk refuses.
    let allowed = Cx {
        config: Arc::new(Config::new([
            (
                "NEXT_PUBLIC_ENO_EDITION".to_owned(),
                "marketplace".to_owned(),
            ),
            (
                "HIDDEN_DESK_OWNER_EMAILS".to_owned(),
                "desk@test.invalid".to_owned(),
            ),
            (
                "MARKETPLACE_ALLOWED_OWNER_EMAILS".to_owned(),
                "desk@test.invalid".to_owned(),
            ),
        ])),
        ..cx.clone()
    };
    assert!(App.lots(&allowed).await.unwrap().is_empty());
    let nobody = Cx {
        config: Arc::new(Config::new([
            (
                "NEXT_PUBLIC_ENO_EDITION".to_owned(),
                "marketplace".to_owned(),
            ),
            (
                "HIDDEN_DESK_OWNER_EMAILS".to_owned(),
                "none@test.invalid".to_owned(),
            ),
        ])),
        ..cx.clone()
    };
    assert!(App.lots(&nobody).await.is_err());
}

/// `oracle/edit.ts`: two runs of the TypeScript route with the real `updateListingCore` on real rows. Here the real
/// `update_listing_core` writes the prices, the price history, the badges and the one message to a buyer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_prices_go_through_the_real_edit_path() {
    let db_url = std::env::var("ENO_COFFEE_SYNC_DB").unwrap();
    assert!(db_url.contains("@127.0.0.1:5571/"), "only the fleet's own");
    let case: Value = serde_json::from_str(EDIT).unwrap();
    let mut admin = sqlx::PgConnection::connect(&db_url).await.unwrap();
    for statement in case["seed"].as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let (url, _) = sheet(200, case["sheet"].as_str().unwrap().to_owned()).await;
    let runs = case["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for (i, expected) in runs.iter().enumerate() {
        let cx = cx(
            &url,
            &db_url,
            &[
                ("HIDDEN_DESK_OWNER_EMAILS", "desk@test.invalid"),
                ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9"),
            ],
        );
        let routes = router(Arc::new(App), url.clone().into());
        let (status, _, body) = ask(routes, &cx, Method::GET, "", Some("Bearer sekret")).await;
        assert_eq!(
            u64::from(status),
            expected["status"].as_u64().unwrap(),
            "run {i}: {body}"
        );
        assert_eq!(body, expected["body"].as_str().unwrap(), "run {i}");
        // What the edit leaves to be done after the answer.
        assert!(cx.db.shutdown(Duration::from_secs(60)).await, "run {i}");
        let dump = case["dump"].as_str().unwrap().to_owned();
        let rows: String = sqlx::query_scalar(sqlx::AssertSqlSafe(dump))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let rows: Value = serde_json::from_str(&rows).unwrap();
        for part in ["prices", "bells"] {
            assert_eq!(rows[part], expected["rows"][part], "run {i}: {part}");
        }
        // As text: the recording went through JavaScript, which writes `0.000` as `0`.
        let lots = |rows: &Value| -> Vec<String> {
            let lots = rows["lots"].as_array().unwrap().iter();
            lots.map(|lot| js_compat::json::stringify(lot).unwrap())
                .collect()
        };
        assert_eq!(lots(&rows), lots(&expected["rows"]), "run {i}");
    }
}

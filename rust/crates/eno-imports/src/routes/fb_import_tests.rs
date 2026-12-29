//! The six route files of the import against `tests/fixtures/area-fb-import-1-*`, recorded from the TypeScript routes by
//! `w/area-fb-import-1/oracle/routes.ts`. The models, the photos, `createListingCore`, the sort and the mail were stand-ins there and are here; the
//! jobs, the shop, its handle, the enforcement gate and the limiter are the real ones.
//! `AREA_FB_IMPORT_1_DB="$(fleetdb area-fb-import-1)"`: it is emptied.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::type_complexity
)]

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::body::{Body, to_bytes};
use eno_base::{
    guides_registry::Lang,
    publish_guard::{PublishBlockCode, PublishBlocked},
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Error};
use eno_db::{BoxFuture, DbConfig, RoleCheck, sqlx::AssertSqlSafe};
use eno_db::{sqlx::Connection, sqlx::PgConnection};
use eno_fetch::{Fetch, HangUp};
use eno_listings::listings::{CreateError, CreateInput, Created};
use eno_send::mail::MailMessage;
use js_compat::base64;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::super::{
    fb_import_available, fb_import_items_id, fb_import_items_id_publish, fb_import_worker_claim,
    fb_import_worker_report::{self, Later},
};
use super::*;
use crate::{
    fb_import_publish::{Live, Outside},
    fb_import_sort::Field,
};

const BASE: &str = include_str!("../../tests/fixtures/area-fb-import-1-base.json");
const DUMP: &str = include_str!("../../tests/fixtures/area-fb-import-1-dump.sql");
const READ: &[&str] = &[include_str!(
    "../../tests/fixtures/area-fb-import-1-read-0.jsonl"
)];
const EDIT: &[&str] = &[
    include_str!("../../tests/fixtures/area-fb-import-1-edit-0.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-edit-1.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-edit-2.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-edit-3.jsonl"),
];
const PUBLISH: &[&str] = &[
    include_str!("../../tests/fixtures/area-fb-import-1-publish-0.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-publish-1.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-publish-2.jsonl"),
    include_str!("../../tests/fixtures/area-fb-import-1-publish-3.jsonl"),
];
const WORKER: &[&str] = &[include_str!(
    "../../tests/fixtures/area-fb-import-1-worker-0.jsonl"
)];

const NOBODY: &str = "http://127.0.0.1:9";
/// Of the one draft that the recorded publishes have.
const MARK: &str = "fb:10001";
/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// The recorded case that Rust answers in another way: [`the_mark_is_taken`].
const TAKEN: &str = "the stamp is taken";

/// An id Prisma or `cuid()` made.
fn norm(id: &str) -> &str {
    if id.len() > 20 { "NEW" } else { id }
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for statement in sql.as_array().into_iter().flatten() {
        let statement = statement.as_str().unwrap().to_owned();
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// The stand-ins of the recording, told by a case's `world`.
struct Told {
    world: Value,
    url: String,
    calls: Mutex<Vec<Value>>,
}

impl Told {
    fn call(&self, call: Value) {
        self.calls.lock().unwrap().push(call);
    }
}

async fn during(url: &str, sql: &Value) {
    if sql.is_array() {
        run(&mut PgConnection::connect(url).await.unwrap(), sql).await;
    }
}

struct Stand(Arc<Told>);

impl Outside for Stand {
    fn translate(
        &self,
        _: &Cx,
        text: &str,
        field: Field,
        lang: Lang,
    ) -> BoxFuture<'static, Option<String>> {
        let kind = if field == Field::Title {
            "title"
        } else {
            "description"
        };
        let to = if lang == Lang::En { "en" } else { "vi" };
        self.0.call(json!(["translate", text, kind, to]));
        let (told, answer) = (self.0.clone(), format!("{to}:{text}"));
        Box::pin(async move {
            during(&told.url, &told.world["during"]).await;
            told.world["words"][&answer].as_str().map(str::to_owned)
        })
    }

    fn rehost<'a>(
        &'a self,
        _: &'a Cx,
        url: &'a str,
        seller: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        self.0.call(json!(["rehost", url, norm(seller)]));
        let hosted = match self.0.world["photos"].get(url) {
            Some(told) => told.as_str().map(str::to_owned),
            None => url
                .rsplit('/')
                .next()
                .map(|name| format!("https://ours.example/{name}")),
        };
        Box::pin(async move { hosted })
    }

    fn claim<'a>(&'a self, _: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()> {
        if !photos.is_empty() {
            self.0.call(json!(["claim", photos]));
        }
        Box::pin(async {})
    }

    fn discard<'a>(&'a self, _: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()> {
        if !photos.is_empty() {
            self.0.call(json!(["discard", photos]));
        }
        Box::pin(async {})
    }

    fn create<'a>(
        &'a self,
        _: &'a Cx,
        input: CreateInput,
    ) -> BoxFuture<'a, Result<Created, CreateError>> {
        let CreateInput {
            seller, category, ..
        } = input;
        let imported = input.imported.unwrap();
        // The listing is made with its mark: `create` starts the photo check at once.
        assert_eq!(imported.external_id.as_deref(), Some(MARK));
        let referer = input.headers.get(header::REFERER);
        let asked = json!({
            "seller": [norm(&seller.id), seller.trust_tier, seller.trust_score, seller.phone, seller.owner_id],
            "guest": input.guest_create,
            "category": [category.id, category.slug, category.name, category.name_vi],
            "title": input.title,
            "price": input.price,
            "imported": { "titleVi": imported.title_vi, "descriptionVi": imported.description_vi },
            "body": input.body,
            "apply": input.require_apply_by,
            "referer": referer.map(|value| value.to_str().unwrap()),
        });
        assert_eq!(input.client_ip, "127.0.0.1");
        self.0.call(json!(["create", asked]));
        Box::pin(async move {
            let (url, world) = (&self.0.url, &self.0.world);
            during(url, &world["during"]).await;
            let told = &world["create"];
            if let Some(blocked) = told["blocked"].as_array() {
                let code: PublishBlockCode = serde_json::from_value(blocked[0].clone()).unwrap();
                let detail = blocked.get(1).and_then(Value::as_str).map(str::to_owned);
                return Err(CreateError::Blocked(PublishBlocked { code, detail }));
            }
            if told["fail"] == true {
                return Err(CreateError::Failed(Error::Other("boom".to_owned())));
            }
            if told["gone"] != true {
                let mut admin = PgConnection::connect(url).await.unwrap();
                let made = sqlx::query(
                    r#"INSERT INTO "Listing" (id, "sellerId", "categoryId", title, description, price, location, city, images, "externalId", "updatedAt")
                       VALUES ('made', $1, 'c1', 'x', 'x', 1, 'x', 'x', '[]', $2, '2025-01-01')"#,
                )
                .bind(&seller.id)
                .bind(MARK)
                .execute(&mut admin)
                .await;
                if let Err(error) = made {
                    return Err(CreateError::Failed(Error::Other(error.to_string())));
                }
            }
            Ok(Created {
                id: "made".to_owned(),
                verified: true,
                held: false,
            })
        })
    }
}

impl Later for Stand {
    fn sort(&self, _: &Cx) {
        self.0.call(json!(["sort", 100]));
    }

    fn mail(&self, _: &Cx, m: MailMessage) {
        assert!(m.headers.is_empty() && m.attachments.is_empty() && m.from_name.is_none());
        let mail = json!({ "to": m.to, "subject": m.subject, "text": m.text, "html": m.html });
        self.0.call(json!(["mail", mail]));
    }
}

/// The auth server: whoever the token says, with the phone in it, and whether Facebook is on. `None`: it is broken.
async fn auth_server(facebook: Option<bool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let Ok(byte) = stream.read_u8().await else {
                        return;
                    };
                    head.push(byte);
                }
                let head = String::from_utf8(head).unwrap();
                let (status, answer) = if head.starts_with("GET /auth/v1/settings ") {
                    let status = if facebook.is_some() { 200 } else { 500 };
                    (status, json!({ "external": { "facebook": facebook } }))
                } else {
                    let token = head.lines().find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("authorization")
                            .then(|| value.trim())
                    });
                    let claims = token.and_then(|t| t.split('.').nth(1)).unwrap_or_default();
                    let claims: Value =
                        serde_json::from_slice(&base64::decode_lenient(claims)).unwrap_or_default();
                    let confirmed = "2020-01-01T00:00:00Z";
                    (
                        200,
                        json!({ "id": claims["sub"], "phone": claims["phone"], "phone_confirmed_at": confirmed }),
                    )
                };
                let answer = answer.to_string();
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

fn bearer(who: u64, phone: &Value) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let sub = format!("00000000-0000-4000-8000-0000000000{who:02}");
    // As the auth server keeps it: without a plus.
    let phone = phone.as_str().map(|phone| phone.trim_start_matches('+'));
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "phone": phone });
    format!(
        "Bearer {}.{}.c2ln",
        part(json!({ "alg": "HS256" })),
        part(claims)
    )
}

fn service(database: &str, auth: &str, world: &Value) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let token = match world.get("token") {
        Some(token) => token.as_str().unwrap_or_default(),
        None => "worker",
    };
    let app = if world["connect"] == false { "" } else { "app" };
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ("FB_IMPORT_WORKER_TOKEN", token),
        ("FACEBOOK_APP_ID", app),
        ("FACEBOOK_APP_SECRET", "s"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[auth]).unwrap(),
        bridge: Bridge::new(NOBODY, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn all_routes(cx: &Cx, told: &Arc<Told>) -> Router {
    let probe = FacebookProbe::new(&cx.config, cx.fetch.clone());
    let stand = || Arc::new(Stand(told.clone()));
    routes(probe.clone())
        .merge(fb_import_available::routes(probe))
        .merge(fb_import_items_id::routes_with(stand()))
        .merge(fb_import_items_id_publish::routes_with(stand()))
        .merge(fb_import_worker_claim::routes())
        .merge(fb_import_worker_report::routes_with(stand()))
        .with_state(cx.clone())
}

struct Answered {
    status: u16,
    cache: Option<String>,
    body: String,
    retry: Option<String>,
}

async fn ask(
    routes: &Router,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: String,
) -> Answered {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::REFERER, "https://eno.vn/x");
    if let Some(auth) = auth {
        request = request.header(header::AUTHORIZATION, auth);
    }
    let mut request = request.body(Body::from(body)).unwrap();
    let ip = ClientIp("127.0.0.1".into());
    request.extensions_mut().insert(ip);
    let answer = routes.clone().oneshot(request).await.unwrap();
    let named = |name| {
        let value: Option<&HeaderValue> = answer.headers().get(name);
        value.map(|value| value.to_str().unwrap().to_owned())
    };
    let (cache, retry) = (named(header::CACHE_CONTROL), named(header::RETRY_AFTER));
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
    Answered {
        status,
        cache,
        body: String::from_utf8(body.to_vec()).unwrap(),
        retry,
    }
}

/// As JavaScript would have read it: 500000 and 500000.0 are one number.
fn js(value: &Value) -> Value {
    parse(&js_compat::json::stringify(value).unwrap()).unwrap()
}

fn digits_away(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('N') {
            out.push('N');
        }
    }
    out
}

/// What `facebook_connect_state` of the live database says; without it the question fails.
async fn connected(admin: &mut PgConnection, world: &Value) {
    let drop = json!(["DROP FUNCTION IF EXISTS public.facebook_connect_state(uuid)"]);
    run(admin, &drop).await;
    if !world["connected"].is_null() {
        let state = format!(
            "CREATE FUNCTION public.facebook_connect_state(uuid) RETURNS TABLE (connected boolean, made_by_connect boolean, email text)
             LANGUAGE sql AS 'SELECT {}, false, NULL::text'",
            world["connected"]
        );
        run(admin, &json!([state])).await;
    }
}

fn database() -> String {
    let url = std::env::var("AREA_FB_IMPORT_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

async fn replay(files: &[&str], least: usize) {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let base: Value = serde_json::from_str(BASE).unwrap();
    let mut servers = std::collections::HashMap::new();
    for on in [None, Some(false), Some(true)] {
        servers.insert(on, auth_server(on).await);
    }
    let (mut wrong, mut n) = (Vec::new(), 0);
    for line in files.iter().flat_map(|file| file.lines()) {
        n += 1;
        let case: Value = serde_json::from_str(line).unwrap();
        let world = &case["world"];
        if case["name"] == TAKEN {
            continue;
        }
        run(&mut admin, &base).await;
        run(&mut admin, &case["sql"]).await;
        connected(&mut admin, world).await;
        let told = Arc::new(Told {
            world: world.clone(),
            url: url.clone(),
            calls: Mutex::default(),
        });
        let cx = service(&url, &servers[&world["signIn"].as_bool()], world);
        let routes = all_routes(&cx, &told);
        let who = world["who"].as_u64();
        let auth = who.map(|who| bearer(who, &world["phone"]));
        let auth = auth.as_deref().or(case["token"].as_str());
        let (method, path) = (
            case["method"].as_str().unwrap(),
            case["path"].as_str().unwrap(),
        );
        let body = || case["body"].as_str().unwrap_or_default().to_owned();
        let times = case["times"].as_u64().unwrap_or(1);
        for _ in 1..times {
            ask(&routes, method, path, auth, body()).await;
        }
        // Another connection has the row from before the read until after the write began.
        let mut race = None;
        if world["race"].is_array() {
            let mut other = PgConnection::connect(&url).await.unwrap();
            run(&mut other, &json!(["BEGIN"])).await;
            run(&mut other, &world["race"]).await;
            race = Some(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(700)).await;
                run(&mut other, &json!(["COMMIT"])).await;
            }));
        }
        let answer = ask(&routes, method, path, auth, body()).await;
        if let Some(race) = race {
            race.await.unwrap();
        }
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        let mut text = answer.body;
        if times > 1 {
            assert!(answer.retry.is_some());
            text = digits_away(&text);
        }
        if let Some((before, lease)) = text.split_once(r#""leaseId":""#) {
            let (lease, after) = lease.split_once('"').unwrap();
            assert_eq!(lease.len(), 36);
            text = format!(r#"{before}"leaseId":"L"{after}"#);
        }
        let mut state = Value::Null;
        if method != "GET" {
            let dump: String = sqlx::query_scalar(DUMP)
                .fetch_one(&mut admin)
                .await
                .unwrap();
            state = parse(&dump).unwrap();
            if !path.ends_with("/publish") {
                state.as_object_mut().unwrap().shift_remove("sellers");
            }
        }
        let calls = Value::from(std::mem::take(&mut *told.calls.lock().unwrap()));
        let got = json!([answer.status, answer.cache, text, js(&state), js(&calls)]);
        let want = json!([
            case["status"],
            case["cache"],
            case["answer"],
            js(&case["state"]),
            js(&case["calls"])
        ]);
        if got != want {
            wrong.push(format!("{}\n {got}\n {want}", case["name"]));
        }
    }
    assert!(n >= least, "{n} cases");
    let shown: String = wrong.join("\n").chars().take(9000).collect();
    assert!(wrong.is_empty(), "{} of {n} wrong\n{shown}", wrong.len());
}

// One test, because all of them empty the same database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_routes_as_typescript() {
    let _guard = ONE_AT_A_TIME.lock().await;
    replay(READ, 21).await;
    replay(EDIT, 113).await;
    replay(PUBLISH, 91).await;
    replay(WORKER, 48).await;
    the_mark_is_taken().await;
    crafted().await;
    slow_translation().await;
}

/// Another try posted the same draft while this one made its listing. TypeScript keeps both listings, the second without a mark. Here the
/// second is not made, since its mark comes with it, and the next try finds the first.
async fn the_mark_is_taken() {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let cases = PUBLISH.iter().flat_map(|file| file.lines());
    let mut cases = cases.map(|line| serde_json::from_str::<Value>(line).unwrap());
    let case = cases.find(|case| case["name"] == TAKEN).unwrap();
    run(&mut admin, &serde_json::from_str(BASE).unwrap()).await;
    run(&mut admin, &case["sql"]).await;
    let told = Arc::new(Told {
        world: case["world"].clone(),
        url: url.clone(),
        calls: Mutex::default(),
    });
    let cx = service(&url, &auth_server(Some(true)).await, &told.world);
    let routes = all_routes(&cx, &told);
    let me = bearer(1, &Value::Null);
    let path = case["path"].as_str().unwrap();
    for expected in [
        r#"{"ok":false,"code":"publish_failed"}"#,
        r#"{"ok":true,"listingId":"L1"}"#,
    ] {
        let body = case["body"].as_str().unwrap().to_owned();
        let got = ask(&routes, "POST", path, Some(&me), body).await;
        assert_eq!(got.body, expected);
    }
    let calls = told.calls.lock().unwrap().clone();
    let discarded = json!(["discard", ["https://ours.example/10001.jpg"]]);
    assert_eq!(calls.last(), Some(&discarded));
    let listings: Vec<String> = sqlx::query_scalar(r#"SELECT id FROM "Listing""#)
        .fetch_all(&mut admin)
        .await
        .unwrap();
    assert_eq!(listings, ["L1"]);
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// [`Stand`] with the real `create`, looked at right after it: that is where the photo check already runs.
struct RealCreate(Stand);

impl Outside for RealCreate {
    fn translate(
        &self,
        cx: &Cx,
        text: &str,
        field: Field,
        lang: Lang,
    ) -> BoxFuture<'static, Option<String>> {
        self.0.translate(cx, text, field, lang)
    }

    fn rehost<'a>(
        &'a self,
        cx: &'a Cx,
        url: &'a str,
        seller: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        self.0.rehost(cx, url, seller)
    }

    fn claim<'a>(&'a self, _: &'a Cx, _: &'a [String]) -> BoxFuture<'a, ()> {
        Box::pin(async {
            let mut admin = PgConnection::connect(&self.0.0.url).await.unwrap();
            let rows: Vec<(Option<String>, String, Option<String>)> =
                sqlx::query_as(r#"SELECT "externalId", images, "titleVi" FROM "Listing""#)
                    .fetch_all(&mut admin)
                    .await
                    .unwrap();
            self.0.0.call(json!(["claim", rows]));
        })
    }

    fn discard<'a>(&'a self, cx: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()> {
        self.0.discard(cx, photos)
    }

    fn create<'a>(
        &'a self,
        cx: &'a Cx,
        input: CreateInput,
    ) -> BoxFuture<'a, Result<Created, CreateError>> {
        Live.create(cx, input)
    }
}

/// `AREA_FB_IMPORT_1_DB` as above.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_real_create_makes_the_listing_with_its_mark() {
    let _guard = ONE_AT_A_TIME.lock().await;
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, &serde_json::from_str(BASE).unwrap()).await;
    let auth = auth_server(Some(true)).await;
    let photo = format!("{auth}/storage/v1/object/public/listings/bulk/0123456789abcdef.webp");
    let rows = json!([
        // Of `scripts/rust-login-reads.sql`: the throwaway database has it not.
        r#"CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text LANGUAGE sql STABLE AS $$
           SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id $$"#,
        r#"INSERT INTO "FacebookImportJob" (id, "profileId", "fbName", "pictureShas", status, "updatedAt")
           VALUES ('j', '00000000-0000-4000-8000-000000000001', 'n', '{}', 'ready', '2025-01-01')"#,
        r#"INSERT INTO "FacebookImportItem" (id, "jobId", "fbItemId", raw, status, "categorySlug", "listingType", title, description, "titleVi",
             "descriptionVi", price, condition, "updatedAt")
           VALUES ('i', 'j', '10001', '{"photos":["https://a.fbcdn.net/1.jpg"]}', 'draft', 'furniture-appliances', 'sell', 'A good chair', 'Solid oak',
             'Ghế tốt', 'Gỗ sồi chắc chắn', 500000, 'used', '2025-01-01')"#,
    ]);
    run(&mut admin, &rows).await;
    let told = Arc::new(Told {
        world: json!({ "photos": { "https://a.fbcdn.net/1.jpg": photo } }),
        url: url.clone(),
        calls: Mutex::default(),
    });
    let cx = service(&url, &auth, &told.world);
    let outside = Arc::new(RealCreate(Stand(told.clone())));
    let routes = fb_import_items_id_publish::routes_with(outside).with_state(cx.clone());
    let publish =
        r#"{"contactPhone":"0900000001","place":{"province":"Hồ Chí Minh","ward":"Quận 12"}}"#;
    let path = "/api/fb-import/items/i/publish";
    let me = bearer(1, &Value::Null);
    let got = ask(&routes, "POST", path, Some(&me), publish.to_owned()).await;
    assert_eq!(got.status, 201, "{}", got.body);
    let calls = told.calls.lock().unwrap().clone();
    let images = json!([photo]).to_string();
    let claimed = json!(["claim", [[MARK, images, "Ghế tốt"]]]);
    assert_eq!(calls.last(), Some(&claimed));
    // What `create` started has its end too.
    assert!(cx.db.shutdown(Duration::from_secs(60)).await);
    let left: (Option<String>, String) = sqlx::query_as(
        r#"SELECT i."listingId", i.status FROM "FacebookImportItem" i JOIN "Listing" l ON l.id = i."listingId""#,
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(left.1, "published");
}

/// Where Rust does not answer as TypeScript does (decision 27): there a NUL is a 500.
async fn crafted() {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, &serde_json::from_str(BASE).unwrap()).await;
    let rows = json!([
        r#"INSERT INTO "FacebookImportJob" (id, "profileId", "fbName", "pictureShas", status, "leaseId", "leaseUntil", "updatedAt")
           VALUES ('j', '00000000-0000-4000-8000-000000000001', 'n', '{}', 'reading', 'L1', '2099-01-01', '2025-01-01')"#,
        r#"INSERT INTO "FacebookImportItem" (id, "jobId", "fbItemId", raw, status, "updatedAt") VALUES ('i', 'j', '10001', '{}', 'draft', '2025-01-01')"#,
    ]);
    run(&mut admin, &rows).await;
    let told = Arc::new(Told {
        world: json!({}),
        url: url.clone(),
        calls: Mutex::default(),
    });
    let cx = service(&url, &auth_server(Some(true)).await, &told.world);
    let routes = all_routes(&cx, &told);
    let me = bearer(1, &Value::Null);
    let publish = r#"{"contactPhone":"0900000001","place":{"province":"x","ward":"y"}}"#;
    let report = |id: &str, title: &str| {
        let item = json!({ "fbItemId": "10002", "title": title, "description": null, "priceAmount": null, "currency": null,
            "location": null, "condition": null, "photos": [] });
        json!({ "kind": "items", "jobId": id, "leaseId": "L1", "items": [item] }).to_string()
    };
    let item = "/api/fb-import/items";
    let worker = "/api/fb-import/worker/report";
    let nul_title = r#"{"title":"a\u0000bc"}"#.to_owned();
    let nul_district = r#"{"district":"a\u0000"}"#.to_owned();
    let nul_shelf = r#"{"subcategorySlug":"a\u0000"}"#.to_owned();
    let invalid = r#"{"error":"invalid_body"}"#;
    let gone = r#"{"error":"not_found"}"#;
    let taken = r#"{"ok":false,"code":"not_available"}"#;
    let price = || r#"{"price":5}"#.to_owned();
    for (method, path, auth, body, status, answer) in [
        ("PATCH", format!("{item}/i"), &*me, nul_title, 400, invalid),
        (
            "PATCH",
            format!("{item}/i"),
            &me,
            nul_district,
            400,
            invalid,
        ),
        ("PATCH", format!("{item}/i"), &me, nul_shelf, 400, invalid),
        ("PATCH", format!("{item}/%00"), &me, price(), 404, gone),
        ("PATCH", format!("{item}/%ff"), &me, price(), 404, gone),
        (
            "PATCH",
            format!("{item}/%69"),
            &me,
            price(),
            200,
            r#"{"id":"i","status":"draft","reason":"no_category"}"#,
        ),
        (
            "POST",
            format!("{item}/%00/publish"),
            &me,
            publish.to_owned(),
            400,
            taken,
        ),
        (
            "POST",
            worker.to_owned(),
            "Bearer worker",
            report("j", "a\0"),
            400,
            invalid,
        ),
        (
            "POST",
            worker.to_owned(),
            "Bearer worker",
            report("j\0", "a"),
            400,
            invalid,
        ),
        (
            "POST",
            worker.to_owned(),
            "Bearer worker",
            report("j", "a"),
            200,
            r#"{"ok":true}"#,
        ),
    ] {
        let got = ask(&routes, method, &path, Some(auth), body).await;
        assert_eq!((got.status, got.body.as_str()), (status, answer), "{path}");
    }
    // Over what Next hands on, it is no JSON.
    let long = format!(r#"{{"x":"{}"}}"#, "x".repeat(MOST_READ));
    let got = ask(&routes, "PATCH", &format!("{item}/i"), Some(&me), long).await;
    assert_eq!((got.status, got.body.as_str()), (400, invalid));
    for (method, path, status) in [
        ("HEAD", "/api/fb-import/available", 200),
        ("POST", "/api/fb-import/available", 405),
        ("GET", "/api/fb-import/items/i", 405),
        ("GET", "/api/fb-import/items/i/publish", 405),
        ("GET", "/api/fb-import/worker/claim", 405),
        ("OPTIONS", "/api/fb-import/worker/report", 204),
    ] {
        let got = ask(&routes, method, path, None, String::new()).await;
        assert_eq!(got.status, status, "{method} {path}");
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// A model that does not answer: the edit is saved, and the seller waits twelve seconds at most.
async fn slow_translation() {
    let url = database();
    let world = json!({ "during": ["SELECT pg_sleep(16)"], "words": { "vi:Oak chair": "Ghế" } });
    let told = Arc::new(Told {
        world,
        url: url.clone(),
        calls: Mutex::default(),
    });
    let cx = service(&url, &auth_server(Some(true)).await, &told.world);
    let routes = all_routes(&cx, &told);
    let me = bearer(1, &Value::Null);
    let body = r#"{"title":"Oak chair"}"#.to_owned();
    let start = Instant::now();
    let got = ask(&routes, "PATCH", "/api/fb-import/items/i", Some(&me), body).await;
    let took = start.elapsed();
    assert_eq!(got.status, 200);
    assert!((12..15).contains(&took.as_secs()), "{took:?}");
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let words: (Option<String>, Option<String>) =
        sqlx::query_as(r#"SELECT title, "titleVi" FROM "FacebookImportItem" WHERE id = 'i'"#)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(words, (Some("Oak chair".to_owned()), None));
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

/// The database is away: the error of the first question, not a hang or a false answer.
#[tokio::test]
async fn without_a_database() {
    let told = Arc::new(Told {
        world: json!({}),
        url: String::new(),
        calls: Mutex::default(),
    });
    let nowhere = "postgresql://postgres@127.0.0.1:9/none";
    let cx = service(nowhere, &auth_server(Some(true)).await, &told.world);
    let routes = all_routes(&cx, &told);
    let me = bearer(1, &Value::Null);
    let publish = r#"{"contactPhone":"0900000001","place":{"province":"x","ward":"y"}}"#;
    let failed = r#"{"error":"internal_error"}"#;
    for (method, path, auth, body, status, answer) in [
        (
            "GET",
            "/api/fb-import/available",
            None,
            "",
            200,
            r#"{"on":true}"#,
        ),
        (
            "GET",
            "/api/fb-import",
            None,
            "",
            401,
            r#"{"error":"auth_required"}"#,
        ),
        ("GET", "/api/fb-import", Some(&*me), "", 500, failed),
        // This limit lets a request through when it cannot count.
        (
            "PATCH",
            "/api/fb-import/items/i",
            Some(&*me),
            r#"{"price":5}"#,
            500,
            failed,
        ),
        (
            "POST",
            "/api/fb-import/worker/claim",
            Some("Bearer worker"),
            "{}",
            500,
            failed,
        ),
        (
            "POST",
            "/api/fb-import/worker/report",
            Some("Bearer worker"),
            r#"{"kind":"error","jobId":"a","leaseId":"b"}"#,
            500,
            failed,
        ),
    ] {
        let got = ask(&routes, method, path, auth, body.to_owned()).await;
        assert_eq!((got.status, got.body.as_str()), (status, answer), "{path}");
    }
    // This one does not.
    let path = "/api/fb-import/items/i/publish";
    let got = ask(&routes, "POST", path, Some(&me), publish.to_owned()).await;
    assert_eq!(got.status, 429);
    assert!(told.calls.lock().unwrap().is_empty());
}

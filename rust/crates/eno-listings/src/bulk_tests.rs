//! `oracle/bulk.ts` recorded the TypeScript on the same rows, with the same stand-ins for the fetch, the photo work, the storage and the work
//! after the answer. The database: `CORE1_DB="$(fleetdb shared-lib_core-1)"`; its tables are emptied.

use eno_photos::PhotoError;
use std::collections::BTreeMap;
use std::sync::Arc;

use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use eno_fetch::{Fetch, HangUp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::MutexGuard;

use super::*;
use crate::categories::tests::as_login;

const PUBLIC: &str = "https://files.example/storage/v1/object/public/listings/";
/// Written short in the fixtures.
const LONG: &str = "{Y2000}";

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Run {
    url: String,
    admin: PgConnection,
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
        Self {
            admin: PgConnection::connect(&url).await.unwrap(),
            url,
            _turn: turn,
        }
    }

    async fn sql(&mut self, sql: &str) {
        let sql = sql.replace("{SEAT}", STORE_REVIEW_SEAT_EMAILS[0]);
        let done = sqlx::query(AssertSqlSafe(sql)).execute(&mut self.admin);
        done.await.unwrap();
    }

    async fn all(&mut self, statements: &Value) {
        for sql in statements.as_array().unwrap() {
            self.sql(sql.as_str().unwrap()).await;
        }
    }

    async fn json(&mut self, sql: &'static str) -> Value {
        let text: String = sqlx::query_scalar(sql)
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn cx(&self, server: &str, more: &[(&str, &str)]) -> Cx {
        let settings = [
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
            ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
            ("NEXT_PUBLIC_SUPABASE_URL", "https://files.example"),
        ];
        let settings = settings.iter().chain(more);
        let url = as_login(&self.url, "bulk");
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::inside(HangUp::Fails, &[server]).unwrap(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: Some(Storage::new("https://files.example", Some(server), "login").unwrap()),
            config: Arc::new(Config::new(
                settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            )),
        }
    }
}

const NOWHERE: &str = "http://127.0.0.1:9";

/// Notes what it is asked.
struct Noted<'c> {
    cx: &'c Cx,
    calls: Mutex<Vec<Value>>,
    stored: Mutex<usize>,
    after: Mutex<Vec<String>>,
}

impl<'c> Noted<'c> {
    fn new(cx: &'c Cx) -> Self {
        Self {
            cx,
            calls: Mutex::default(),
            stored: Mutex::default(),
            after: Mutex::default(),
        }
    }

    fn say(&self, call: Value) {
        self.calls.lock().unwrap().push(call);
    }
}

/// The 16 digits after an `h`.
fn hash_in(url: &str) -> Option<&str> {
    url.match_indices('h').find_map(|(at, _)| {
        let digits = url.get(at + 1..at + 17)?;
        digits
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            .then_some(digits)
    })
}

impl Outside for Noted<'_> {
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>> {
        self.say(json!(["fetch", url]));
        let fails = ["dead", "e404", "empty"];
        let fails = fails.into_iter().any(|word| url.contains(word));
        Box::pin(async move { (!fails).then(|| url.as_bytes().to_vec()) })
    }

    fn store<'a>(
        &'a self,
        photo: Vec<u8>,
        before: BeforeUpload<'a>,
    ) -> BoxFuture<'a, Result<Option<String>, Error>> {
        Box::pin(async move {
            let url = String::from_utf8(photo).unwrap();
            let number = {
                let mut stored = self.stored.lock().unwrap();
                *stored += 1;
                *stored
            };
            let words = ["stuck", "notomb"];
            let tag = words.into_iter().find(|word| url.contains(word));
            let tag = tag.map_or_else(String::new, |tag| format!("-{tag}"));
            let hash = hash_in(&url).map_or_else(String::new, |hash| format!("-h{hash}"));
            let path = format!("bulk/{number}{tag}{hash}.webp");
            if before(path.clone()).await.is_err() || url.contains("noupload") {
                return Ok(None);
            }
            if url.contains("boom") {
                return Err(Error::Other("boom".to_owned()));
            }
            self.say(json!(["store", path]));
            Ok(Some(format!("{PUBLIC}{path}")))
        })
    }

    fn remove<'a>(&'a self, paths: &'a [String]) -> BoxFuture<'a, Result<Vec<String>, Error>> {
        self.say(json!(["remove", "listings", paths]));
        let stuck = paths.iter().any(|path| path.contains("stuck"));
        Box::pin(async move {
            if stuck {
                return Err(Error::Other("storage down".to_owned()));
            }
            // TypeScript has the full key: what it asks for is gone.
            Ok(paths.to_vec())
        })
    }

    fn guard<'a>(
        &'a self,
        seller: &'a str,
        rows: &'a [Option<GuardRow>],
    ) -> BoxFuture<'a, Vec<Option<ListingGuardCode>>> {
        let asked = |row: &GuardRow| {
            json!({
                "category": row.category, "subcategory": row.subcategory, "listingType": row.listing_type, "title": row.title,
                "description": row.description, "price": number(row.price), "district": row.district,
            })
        };
        let asked: Vec<Option<Value>> = rows.iter().map(|row| row.as_ref().map(asked)).collect();
        self.say(json!(["guard", seller, asked]));
        Box::pin(listing_guard_problems(self.cx, seller, rows))
    }

    fn after(&self, texts: Vec<String>, ids: Vec<String>) {
        if !texts.is_empty() {
            self.say(json!(["warm", texts]));
        }
        *self.after.lock().unwrap() = ids;
    }
}

/// As JavaScript writes it.
fn number(n: f64) -> Value {
    serde_json::from_str(&js_compat::json::stringify(&n).unwrap()).unwrap()
}

/// Numbers by their value: `5` and `5.0` are one number in JavaScript.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

fn fixture() -> (Value, Vec<Value>) {
    let read = |text: &str| -> Vec<Value> {
        text.lines()
            .map(|line| js_compat::json::parse(&line.replace(LONG, &"y ".repeat(2000))).unwrap())
            .collect()
    };
    let setup = read(include_str!(
        "../tests/fixtures/shared-lib_core-1-bulk-0.jsonl"
    ));
    let cases = [
        include_str!("../tests/fixtures/shared-lib_core-1-bulk-1.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-1-bulk-2.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-1-bulk-3.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-1-bulk-4.jsonl"),
        include_str!("../tests/fixtures/shared-lib_core-1-bulk-5.jsonl"),
    ];
    let cases = cases.into_iter().flat_map(read).collect();
    (setup.into_iter().next().unwrap(), cases)
}

const TOMBSTONES: &str = r#"SELECT coalesce(jsonb_agg(jsonb_build_array(bucket, path, reason) ORDER BY path COLLATE "C"), '[]')::text
                            FROM "StorageTombstone""#;
const CHARGED: &str = "SELECT coalesce(jsonb_agg(jsonb_build_array(name, key, n) ORDER BY name, key), '[]')::text
                       FROM (SELECT name, key, sum(count)::int AS n FROM rl_window GROUP BY 1, 2) w";

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_imports_as_in_typescript() {
    let mut run = Run::start().await;
    let (setup, cases) = fixture();
    run.all(&setup[1]).await;
    let mut count = 0;
    for case in cases.iter().filter(|case| case[0].is_object()) {
        run.all(&setup[2]).await;
        let (who, how) = (&case[0], &case[2]);
        if let Some(spent) = how["spent"].as_i64() {
            run.sql(&format!(
                "INSERT INTO rl_window (name, key, window_start, count, expires_at) VALUES ('rehost-images', '{}',
                 to_timestamp(floor(extract(epoch from now()) / 3600) * 3600), {spent}, now() + interval '2 hours')",
                who["id"].as_str().unwrap()
            ))
            .await;
        }
        let gate: &[_] = if how["gate"] == true {
            &[("IDENTITY_GATE_ENFORCED", "1")]
        } else {
            &[]
        };
        let cx = run.cx(NOWHERE, gate);
        let noted = Noted::new(&cx);
        let seller = BulkSeller {
            id: who["id"].as_str().unwrap().to_owned(),
            owner_id: who["ownerId"]
                .as_str()
                .map(|id| Uuid::parse_str(id).unwrap()),
            trust_tier: who["trustTier"].as_str().unwrap().to_owned(),
            trust_score: i32::try_from(who["trustScore"].as_i64().unwrap()).unwrap(),
        };
        let rows: Vec<BulkRow> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .map(BulkRow)
            .collect();
        let given = how["given"].as_str().map(|given| {
            IdentityBlockCode::parse(given).map_or(Decision::Allowed, Decision::Refused)
        });
        let mut got = import(&cx, &noted, &seller, &rows, given).await.unwrap();
        let mut ids = Vec::new();
        for result in &mut got.results {
            if let Some(id) = &mut result.id {
                let name = format!("new{}", ids.len());
                ids.push(std::mem::replace(id, name));
            }
        }
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            case[3].to_string(),
            "{case}"
        );
        assert_eq!(*noted.after.lock().unwrap(), ids);
        let calls = Value::from(noted.calls.into_inner().unwrap());
        assert!(same(&calls, &case[4]), "{calls}\n{}", case[4]);

        let rows: Vec<(String, String, bool)> = sqlx::query_as(
            r#"SELECT (to_jsonb(l) - ARRAY['id', 'createdAt', 'postedAt', 'updatedAt', 'rankScore'])::text, round("rankScore"::numeric, 5)::text,
                      least("createdAt", "postedAt", "updatedAt") > now() - interval '1 minute'
               FROM "Listing" l WHERE id = ANY($1) ORDER BY array_position($1, id)"#,
        )
        .bind(&ids)
        .fetch_all(&mut run.admin)
        .await
        .unwrap();
        assert_eq!(rows.len(), ids.len());
        for ((row, rank, fresh), want) in rows.iter().zip(case[5].as_array().unwrap()) {
            assert!(fresh);
            let mut left: BTreeMap<String, Value> = serde_json::from_str(row).unwrap();
            left.retain(|name, value| !same(value, setup[3].get(name).unwrap_or(&Value::Null)));
            assert!(
                same(&json!([rank, left]), want),
                "{}\n{want}",
                json!([rank, left])
            );
        }
        let mut stones = case[6].clone();
        let stones = stones.as_array_mut().unwrap();
        stones.sort_by_key(|stone| stone[1].as_str().unwrap().to_owned());
        assert_eq!(run.json(TOMBSTONES).await, json!(stones), "{case}");
        assert_eq!(run.json(CHARGED).await, case[7], "{case}");
        let total = run.json(r#"SELECT count(*)::text FROM "Listing""#).await;
        assert_eq!(total, case[8]);
        cx.db.shutdown(Duration::from_secs(5)).await;
        count += 1;
    }
    assert_eq!(count, 75);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn pictures_are_settled_as_in_typescript() {
    let mut run = Run::start().await;
    let (setup, cases) = fixture();
    run.all(&setup[1]).await;
    let cx = run.cx(NOWHERE, &[]);
    let mut count = 0;
    for case in cases.iter().filter(|case| case[0] == "settle") {
        run.sql(r#"DELETE FROM "StorageTombstone""#).await;
        run.sql(
            r#"INSERT INTO "StorageTombstone" (id, bucket, path, reason) SELECT (n - 1)::text, 'listings', path, 'r'
               FROM unnest(ARRAY['bulk/1.webp', 'bulk/2.webp', 'bulk/2.webp?x=1', 'x/bulk/3.webp', 'bulk/', 'bulk/4.webp', 'bulk/stuck.webp',
                                 'bulk/5.mp4']) WITH ORDINALITY AS p(path, n)"#,
        )
        .await;
        let urls: Vec<String> = serde_json::from_value(case[2].clone()).unwrap();
        let noted = Noted::new(&cx);
        if case[1] == "claim" {
            claim_rehosted_images(&cx, &urls).await;
        } else {
            discard(&cx, &noted, &urls).await;
        }
        assert_eq!(json!(*noted.calls.lock().unwrap()), case[3], "{case}");
        let left = run
            .json(r#"SELECT coalesce(jsonb_agg(path ORDER BY id), '[]')::text FROM "StorageTombstone""#)
            .await;
        assert_eq!(left, case[4], "{case}");
        count += 1;
    }
    run.all(&setup[2]).await;
    for case in cases.iter().filter(|case| case[0] == "rehost") {
        let noted = Noted::new(&cx);
        let got = rehost(&cx, &noted, case[1].as_str().unwrap(), case[2].as_str()).await;
        assert_eq!(json!(got), case[3], "{case}");
        assert_eq!(json!(*noted.calls.lock().unwrap()), case[4], "{case}");
        let charged = "SELECT coalesce(sum(count), 0)::int::text FROM rl_window";
        assert_eq!(run.json(charged).await, case[5], "{case}");
        run.sql(r#"DELETE FROM "StorageTombstone""#).await;
        count += 1;
    }
    assert_eq!(count, 14);
}

/// Answers by the path: `/ok`, `/404`, `/empty`, `/long` (says more than the cap), `/hop` (goes on to `/ok`), `/loop`; the storage's
/// `POST` and `DELETE`, of which it deletes only the first `deletes` files a call and names those. It returns the heads and bodies it was sent.
async fn server(deletes: usize) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = Vec::new();
            loop {
                let mut some = [0; 4096];
                let n = stream.read(&mut some).await.unwrap();
                request.extend_from_slice(&some[..n]);
                let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
                let Some((head, _)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
                    .unwrap_or(0);
                if n == 0 || request.len() >= head.len() + 4 + length {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).into_owned();
            let path = text.split(' ').nth(1).unwrap().to_owned();
            let gone = text.starts_with("DELETE ").then(|| {
                let (_, body) = text.split_once("\r\n\r\n").unwrap();
                let body: Value = serde_json::from_str(body).unwrap();
                let names = body["prefixes"].as_array().unwrap().iter().take(deletes);
                Value::from_iter(names.map(|name| json!({ "name": name }))).to_string()
            });
            let gone = gone.unwrap_or_else(|| "[]".to_owned());
            log.lock().unwrap().push(text);
            let reply = match path.as_str() {
                "/ok" => "200 OK\r\ncontent-length: 5\r\n\r\nphoto".to_owned(),
                "/empty" => "200 OK\r\ncontent-length: 0\r\n\r\n".to_owned(),
                "/long" => format!("200 OK\r\ncontent-length: {}\r\n\r\n", IMG_MAX_BYTES + 1),
                "/hop" => "302 Found\r\nlocation: /ok\r\ncontent-length: 0\r\n\r\n".to_owned(),
                "/loop" => "302 Found\r\nlocation: /loop\r\ncontent-length: 0\r\n\r\n".to_owned(),
                "/404" => "404 Not Found\r\ncontent-length: 2\r\n\r\nno".to_owned(),
                _ => format!(
                    "200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{gone}",
                    gone.len()
                ),
            };
            let reply = format!(
                "HTTP/1.1 {}",
                reply.replacen("\r\n", "\r\nconnection: close\r\n", 1)
            );
            // The caller may have gone.
            let _ = stream.write_all(reply.as_bytes()).await;
        }
    });
    (url, seen)
}

/// Any bytes are a photo.
#[derive(Clone, Copy)]
struct AnyPhoto;

impl Grey for AnyPhoto {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Ok((0..72).collect())
    }
}

impl media::Pixels for AnyPhoto {
    async fn on_white(&self, photo: &[u8], _: u32) -> Result<media::Normalized, PhotoError> {
        Ok(media::Normalized {
            png: photo.to_vec(),
            width: 900,
            height: 600,
        })
    }
    async fn grey(&self, _: &[u8], _: media::Region) -> Result<Vec<u8>, PhotoError> {
        Ok(vec![0; 16])
    }
    async fn webp(&self, png: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Ok(png.to_vec())
    }
    async fn small_webp(&self, photo: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Ok(photo.to_vec())
    }
}

impl ai_moderation::Pixels for AnyPhoto {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Ok(photo.to_vec())
    }
}

/// The real fetch, storage and work after the answer, on a server of this machine.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_picture_is_fetched_stored_and_removed() {
    let mut run = Run::start().await;
    let (setup, _) = fixture();
    run.all(&setup[1]).await;
    let (url, seen) = server(usize::MAX).await;
    let cx = run.cx(&url, &[]);
    let live = Live {
        cx: &cx,
        pixels: AnyPhoto,
        later: AnyPhoto,
    };
    for (path, want) in [
        ("/ok", Some("photo")),
        ("/hop", Some("photo")),
        ("/404", None),
        ("/empty", None),
        ("/long", None),
        ("/loop", None),
    ] {
        let got = live.fetch(&format!("{url}{path}")).await;
        assert_eq!(got.as_deref(), want.map(str::as_bytes), "{path}");
    }
    // One question and three redirects.
    let asked = |path: &str| {
        let start = format!("GET {path} ");
        let seen = seen.lock().unwrap();
        seen.iter().filter(|text| text.starts_with(&start)).count()
    };
    assert_eq!(asked("/loop"), 4);

    let ours = rehost(&cx, &live, &format!("{url}/ok"), Some("s1"))
        .await
        .unwrap();
    let path = ours.strip_prefix(PUBLIC).unwrap();
    assert!(
        path.starts_with("bulk/") && path.contains("-900x600-h"),
        "{path}"
    );
    let stones = run.json(TOMBSTONES).await;
    assert_eq!(
        stones,
        json!([["listings", path, "listing_image_rehost_pending"]])
    );
    let upload = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        upload.starts_with(&format!("POST /storage/v1/object/listings/{path} ")),
        "{upload}"
    );
    assert!(upload.ends_with("\r\n\r\nphoto"), "{upload}");

    discard(&cx, &live, std::slice::from_ref(&ours)).await;
    let removal = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        removal.starts_with("DELETE /storage/v1/object/listings "),
        "{removal}"
    );
    assert!(
        removal.ends_with(&json!({ "prefixes": [path] }).to_string()),
        "{removal}"
    );
    assert_eq!(run.json(TOMBSTONES).await, json!([]));

    // Before the photo process there is no picture, and no file is left behind.
    assert_eq!(
        rehost_listing_image(&cx, &format!("{url}/ok"), None).await,
        None
    );
    assert_eq!(run.json(TOMBSTONES).await, json!([]));

    let seller = BulkSeller {
        id: "s1".to_owned(),
        owner_id: Some(Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap()),
        trust_tier: "standard".to_owned(),
        trust_score: 70,
    };
    let row = |title: &str| {
        BulkRow(json!({
            "category_slug": "furniture-appliances", "title": title, "description": "Clean", "price": 2_000_000, "image_urls": format!("{url}/ok"),
        }))
    };
    let rows = ["Oak desk", "Grey sofa"].map(row);
    let done = import(&cx, &live, &seller, &rows, None).await.unwrap();
    assert_eq!((done.created, done.failed), (2, 0), "{done:?}");
    assert_eq!(run.json(TOMBSTONES).await, json!([]));
    // The checks after the answer end by themselves.
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

/// The login of this service may not delete a photo: the storage answers 200 and names none. The sweep must still know of the file.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_picture_the_storage_keeps_stays_on_the_list() {
    let mut run = Run::start().await;
    let (setup, _) = fixture();
    run.all(&setup[1]).await;
    for deletes in [0, 1] {
        run.all(&setup[2]).await;
        run.sql(r#"DELETE FROM "StorageTombstone""#).await;
        let (url, _) = server(deletes).await;
        let cx = run.cx(&url, &[]);
        let live = Live {
            cx: &cx,
            pixels: AnyPhoto,
            later: AnyPhoto,
        };
        let mut ours = Vec::new();
        for _ in 0..2 {
            let photo = rehost(&cx, &live, &format!("{url}/ok"), None).await;
            ours.push(photo.unwrap());
        }
        discard(&cx, &live, &ours).await;
        let mut kept: Vec<&str> = ours[deletes..]
            .iter()
            .map(|url| url.strip_prefix(PUBLIC).unwrap())
            .collect();
        kept.sort_unstable();
        let kept: Vec<Value> = kept
            .into_iter()
            .map(|path| json!(["listings", path, "listing_image_rehost_pending"]))
            .collect();
        assert_eq!(run.json(TOMBSTONES).await, json!(kept), "{deletes}");

        // The same through a row that is refused for its photos: a flat needs more than one.
        run.sql(r#"DELETE FROM "StorageTombstone""#).await;
        let seller = BulkSeller {
            id: "s1".to_owned(),
            owner_id: Some(Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap()),
            trust_tier: "standard".to_owned(),
            trust_score: 70,
        };
        let row = BulkRow(json!({
            "category_slug": "rentals", "title": "Quiet apartment by the park", "description": "Two rooms", "price": 9_000_000,
            "image_urls": format!("{url}/ok"),
        }));
        let done = import(&cx, &live, &seller, &[row], None).await.unwrap();
        let why = done.results[0].error.as_deref().unwrap();
        assert!(why.contains("photos from different angles"), "{why}");
        let left = run.json(TOMBSTONES).await;
        assert_eq!(left.as_array().unwrap().len(), 1 - deletes, "{left}");
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    }
}

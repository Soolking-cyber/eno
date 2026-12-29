//! Against `oracle/push.ts` (whole sends, with Google and Apple answered on this machine), `oracle/surfaces.ts` and `oracle/db.ts`.
//! `ENO_LIB32_FULL=<folder>` has the full recordings, unpacked. The keys are made here, in the forms the recording names.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::Arc;

use aws_lc_rs::encoding::{AsDer, EcPrivateKeyRfc5915Der, Pkcs8V1Der};
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED, KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey,
};
use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::HangUp;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

fn cases(name: &str, committed: &str) -> Vec<Value> {
    let text = std::env::var("ENO_LIB32_FULL").map_or_else(
        |_| committed.to_owned(),
        |dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
    );
    let lines = text.split('\n').filter(|line| !line.is_empty());
    lines.map(|line| parse(line).unwrap()).collect()
}

fn pem(label: &str, der: &[u8]) -> String {
    let line = "-".repeat(5);
    let text = base64::encode(der);
    let rows: Vec<&str> = text
        .as_bytes()
        .chunks(64)
        .map(|row| std::str::from_utf8(row).unwrap())
        .collect();
    format!(
        "{line}BEGIN {label}{line}\n{}\n{line}END {label}{line}\n",
        rows.join("\n")
    )
}

struct Keys {
    rsa: RsaKeyPair,
    ec: EcdsaKeyPair,
    /// `ec` as PKCS #8.
    ec_file: Vec<u8>,
}

impl Keys {
    fn new() -> Self {
        let kind = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let ec_file = EcdsaKeyPair::generate_pkcs8(kind, &SystemRandom::new()).unwrap();
        Self {
            rsa: RsaKeyPair::generate(KeySize::Rsa2048).unwrap(),
            ec: EcdsaKeyPair::from_pkcs8(kind, ec_file.as_ref()).unwrap(),
            ec_file: ec_file.as_ref().to_vec(),
        }
    }

    fn write(&self, form: &str, rsa: bool) -> String {
        let rsa_file: Pkcs8V1Der<'_> = self.rsa.as_der().unwrap();
        let pkcs8 = if rsa {
            rsa_file.as_ref()
        } else {
            &self.ec_file
        };
        match form {
            "pkcs8" => pem("PRIVATE KEY", pkcs8),
            // A PKCS #8 key of 2048 bits is 26 bytes and then the key itself.
            "pkcs1" => pem("RSA PRIVATE KEY", &pkcs8[26..]),
            "sec1" => {
                let key = self.ec.private_key();
                let der: EcPrivateKeyRfc5915Der<'_> = key.as_der().unwrap();
                pem("EC PRIVATE KEY", der.as_ref())
            }
            _ => "BEGIN nothing".to_owned(),
        }
    }

    fn config(&self, case: &Value) -> Config {
        let how = &case["keys"];
        let account = match how["json"].as_str().unwrap() {
            "null" => "null".to_owned(),
            "bad" => "{".to_owned(),
            _ => {
                let mut account = Map::new();
                if how["email"] == true {
                    account.insert("client_email".to_owned(), json!("push@example.test"));
                }
                if how["rsa"] != "none" {
                    let key = self.write(how["rsa"].as_str().unwrap(), true);
                    account.insert("private_key".to_owned(), json!(key));
                }
                Value::Object(account).to_string()
            }
        };
        let stored = |text: String| {
            let plain = text.starts_with('{') || text.contains("BEGIN");
            if how["base64"] == true || !plain {
                base64::encode(text.as_bytes())
            } else {
                text
            }
        };
        let env = case["env"].as_object().unwrap().iter();
        Config::new(env.map(|(name, value)| {
            let value = match value.as_str().unwrap() {
                "<fcm>" => stored(account.clone()),
                "<apns>" => stored(self.write(how["ec"].as_str().unwrap(), false)),
                value => value.to_owned(),
            };
            (name.clone(), value)
        }))
    }

    /// The head and the claims of a signed text, once its signature has been checked.
    fn open(&self, token: &str) -> (String, String) {
        let (text, signature) = token.rsplit_once('.').unwrap();
        let signature = base64::decode_lenient(signature);
        let (head, claims) = text.split_once('.').unwrap();
        let read = |part| String::from_utf8(base64::decode_lenient(part)).unwrap();
        let (head, claims) = (read(head), read(claims));
        let text = text.as_bytes();
        if head.contains("RS256") {
            let key = self.rsa.public_key().as_ref();
            UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key).verify(text, &signature)
        } else {
            let key = self.ec.public_key().as_ref();
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key).verify(text, &signature)
        }
        .unwrap();
        (head, claims)
    }
}

struct Question {
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

impl Question {
    fn header(&self, name: &str) -> Value {
        self.headers.get(name).map_or(Value::Null, |v| json!(v))
    }

    /// As the recording writes it, and the device it is for.
    fn written(&self, keys: &Keys) -> (Value, Option<String>) {
        let content = self.header("content-type");
        if self.path == "/token" {
            let (grant, assertion) = self.body.split_once("&assertion=").unwrap();
            let (head, claims) = keys.open(assertion);
            let times: Value = parse(&claims).unwrap();
            let iat = times["iat"].as_i64().unwrap();
            assert!((DbTime::now().millis() / 1000 - iat).abs() < 60);
            let written = format!(r#""iat":{iat},"exp":{}"#, iat + 3600);
            let claims = claims.replace(&written, r#""iat":0,"exp":3600"#);
            return (json!(["oauth", content, grant, head, claims]), None);
        }
        let authorization = self.headers["authorization"].as_str();
        if let Some(device) = self.path.strip_prefix("/3/device/") {
            let jwt = authorization.strip_prefix("bearer ").unwrap();
            let (head, claims) = keys.open(jwt);
            let (rest, _) = claims.rsplit_once(r#","iat":"#).unwrap();
            let question = json!([
                "apns",
                self.path,
                self.header("apns-topic"),
                self.header("apns-push-type"),
                self.header("apns-priority"),
                content,
                self.body,
                head,
                format!("{rest}}}")
            ]);
            return (question, Some(device.to_owned()));
        }
        let url = format!("{FCM_URL}{}", self.path);
        let body = parse(&self.body).unwrap();
        let device = body["message"]["token"].as_str().map(str::to_owned);
        let question = json!(["fcm", url, authorization, content, self.body]);
        (question, device)
    }
}

async fn question(stream: &mut TcpStream) -> Option<Question> {
    let mut got = Vec::new();
    loop {
        let mut piece = [0; 4096];
        let size = stream.read(&mut piece).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&piece[..size]);
        let text = String::from_utf8_lossy(&got).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let mut lines = head.split("\r\n");
        let path = lines.next()?.split(' ').nth(1)?.to_owned();
        let pairs = lines.filter_map(|line| line.split_once(": "));
        let headers: HashMap<String, String> = pairs
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect();
        if body.len() >= headers["content-length"].parse().unwrap() {
            return Some(Question {
                path,
                headers,
                body: body.to_owned(),
            });
        }
    }
}

/// Google and Apple.
struct Services {
    base: String,
    asked: Arc<Mutex<Vec<Value>>>,
    case: Arc<Mutex<Value>>,
}

impl Services {
    async fn start(keys: Arc<Keys>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let services = Self {
            base: format!("http://{}", listener.local_addr().unwrap()),
            asked: Arc::default(),
            case: Arc::default(),
        };
        let (asked, case) = (services.asked.clone(), services.case.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (asked, case, keys) = (asked.clone(), case.clone(), keys.clone());
                tokio::spawn(async move {
                    let question = question(&mut stream).await.unwrap();
                    let (written, device) = question.written(&keys);
                    asked.lock().unwrap().push(written);
                    let answer = {
                        let case = case.lock().unwrap();
                        device.map_or(case["oauth"].clone(), |d| case["answers"][&d].clone())
                    };
                    if answer["broken"] == true {
                        return;
                    }
                    let body = answer["body"].as_str().unwrap();
                    let status = answer["status"].as_u64().unwrap();
                    let size = body.len();
                    let answer =
                        format!("HTTP/1.1 {status} X\r\ncontent-length: {size}\r\n\r\n{body}");
                    stream.write_all(answer.as_bytes()).await.unwrap();
                });
            }
        });
        services
    }

    fn asked(&self) -> Vec<Value> {
        sorted(std::mem::take(&mut *self.asked.lock().unwrap()))
    }
}

fn sorted(mut list: Vec<Value>) -> Vec<Value> {
    list.sort_by_key(Value::to_string);
    list
}

#[tokio::test]
async fn whole_sends_as_typescript() {
    let keys = Arc::new(Keys::new());
    let services = Services::start(keys.clone()).await;
    let fetch = Fetch::inside(HangUp::Fails, &[&services.base]).unwrap();
    let recorded = include_str!("../tests/fixtures/shared-lib-32-sends.jsonl");
    let cases = cases("sends", recorded);
    for case in &cases {
        *services.case.lock().unwrap() = case.clone();
        let mut apps = Apps::from_config(&keys.config(case));
        if let Some(fcm) = &mut apps.fcm {
            assert_eq!(
                (fcm.oauth_url.as_str(), fcm.url.as_str()),
                (OAUTH_URL, FCM_URL)
            );
            fcm.oauth_url = format!("{}/token", services.base);
            fcm.url.clone_from(&services.base);
        }
        if let Some(apns) = &mut apps.apns {
            let host = std::mem::replace(&mut apns.host, services.base.clone());
            assert!(case["host"] == "" || case["host"] == host, "{case}");
        }
        let devices: Vec<Device> = case["devices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| Device {
                token: d["token"].as_str().unwrap().to_owned(),
                platform: d["platform"].as_str().unwrap().to_owned(),
            })
            .collect();
        let push = Push {
            to: "p1",
            payload: &case["payload"],
            badge: case["badge"].as_i64(),
        };
        let kept = Kept::new();
        let photos = Mutex::new(Vec::new());
        let photos = &photos;
        let photo = |thread: String| async move {
            photos.lock().unwrap().push(thread);
            match case["photo"].as_str() {
                Some("throws") => Err(Error::Other("photo".to_owned())),
                photo => Ok(photo.map(str::to_owned)),
            }
        };
        let off = apps.is_off() || devices.is_empty();
        let send = async || {
            if off {
                return Ok((0, Vec::new()));
            }
            apps.deliver(&fetch, &kept, &push, &devices, photo).await
        };

        let (out, mut dead) = match send().await {
            Ok((sent, dead)) => (json!(sent), dead),
            Err(_) => (json!("throws"), Vec::new()),
        };
        dead.sort();
        assert_eq!(out, case["out"], "{case}");
        assert_eq!(
            services.asked(),
            sorted(case["asked"].as_array().unwrap().clone())
        );
        let deleted = case["deleted"].as_array().cloned().unwrap_or_default();
        assert_eq!(json!(dead), json!(deleted), "{case}");
        assert_eq!(json!(*photos.lock().unwrap()), case["photoAsked"], "{case}");

        let again = send().await.is_ok();
        let logins = services.asked().iter().filter(|q| q[0] == "oauth").count();
        let again = if again {
            json!(logins)
        } else {
            json!("throws")
        };
        assert_eq!(again, case["again"], "{case}");

        if let (Some(apns), Some(badge)) = (&apps.apns, push.badge) {
            let iphones: Vec<Device> = devices
                .iter()
                .filter(|device| device.platform == IOS)
                .cloned()
                .collect();
            let _ = apns.sync_badge(&fetch, &kept, badge, &iphones).await;
        }
        let sync = sorted(case["sync"].as_array().unwrap().clone());
        assert_eq!(services.asked(), sync, "{case}");
    }
    assert!(cases.len() > 40);
}

#[test]
fn threads_as_typescript() {
    let cases = cases(
        "threads",
        include_str!("../tests/fixtures/shared-lib-32-threads.jsonl"),
    );
    for case in &cases {
        let got = thread_of(case[0].as_str(), case[1].as_str());
        assert_eq!(json!(got), case[2], "{case}");
    }
    assert_eq!(cases.len(), 144);
}

/// The loader's answer is the recorded one: `listing_image_source` belongs to another unit.
#[test]
fn photos_as_typescript() {
    let cases = cases(
        "photos",
        include_str!("../tests/fixtures/shared-lib-32-photos.jsonl"),
    );
    for case in &cases {
        let loader = |_: &str| case[2].as_str().unwrap().to_owned();
        let got = case[0]
            .as_str()
            .and_then(|src| app_image_url_with(src, loader));
        assert_eq!(json!(got), case[3], "{case}");
    }
    assert_eq!(cases.len(), 56);
}

/// `push.rs` and the routes start both as tasks: this compiles only while they can.
#[allow(dead_code)]
fn both_can_be_spawned(cx: Cx) {
    fn task(_: impl Future<Output = ()> + Send + 'static) {}
    let other = cx.clone();
    task(async move {
        let _ = send_native_push_to_profile(&cx, "", &Value::Null).await;
    });
    task(async move { sync_badge_to_profile(&other, "").await });
}

#[test]
fn a_device_id_cannot_change_the_address() {
    let apns = Apns {
        key_id: String::new(),
        team_id: String::new(),
        key: String::new(),
        bundle_id: "vn.eno.app".to_owned(),
        host: "https://api.push.apple.com".to_owned(),
    };
    for device in ["", "../../x", "a?b", "a#b", "a b", "a/b", "é", "a%2fb"] {
        assert!(apns.call("j", device, "alert").is_none(), "{device}");
    }
    assert!(apns.call("j", "0aF9:-_", "alert").is_some());
}

#[tokio::test(start_paused = true)]
async fn a_photo_that_hangs_costs_the_photo_only() {
    let start = tokio::time::Instant::now();
    assert_eq!(photo_in_time(std::future::pending()).await, None);
    assert_eq!(start.elapsed(), PHOTO_WAIT);
}

/// `ENO_LIB32_DB="$(fleetdb shared-lib-32)"`, which is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_typescript() {
    let url = std::env::var("ENO_LIB32_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let run = async |sql: &'static str, value: String| {
        let query = sqlx::query(sql).bind(value);
        query.execute(cx.db.one_write()).await.unwrap();
    };
    for table in [
        "NativePushToken",
        "Conversation",
        "Listing",
        "Seller",
        "Category",
        "Profile",
    ] {
        let sql = sqlx::AssertSqlSafe(format!(r#"DELETE FROM "{table}""#));
        sqlx::query(sql).execute(cx.db.one_write()).await.unwrap();
    }
    let case = parse(include_str!("../tests/fixtures/shared-lib-32-db.jsonl")).unwrap();
    let rows = |table: &str| case["tables"][table].as_array().unwrap().clone();
    let insert = |table: &str, row: &Value| {
        let names: Vec<String> = row.as_object().unwrap().keys().cloned().collect();
        let names = format!("\"{}\"", names.join("\", \""));
        format!(
            r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        )
    };
    for table in ["Profile", "Category", "Seller", "Listing", "Conversation"] {
        for row in rows(table) {
            sqlx::query(sqlx::AssertSqlSafe(insert(table, &row)))
                .bind(row.to_string())
                .execute(cx.db.one_write())
                .await
                .unwrap();
        }
    }

    let mut photos = 0;
    for (id, photo) in case["photos"].as_object().unwrap() {
        let images = conversation_images(&cx, id).await.unwrap();
        let src = images.as_deref().and_then(first_text);
        let loader = |src: &str| {
            let src = js_compat::url::encode_component(src);
            format!("/_next/image?url={src}&w=640&q=60")
        };
        let got = src.and_then(|src| app_image_url_with(&src, loader));
        assert_eq!(json!(got), *photo, "{id}");
        photos += usize::from(got.is_some());
    }
    assert!(photos > 10, "{photos}");

    let me = rows("Profile")[0]["id"].as_str().unwrap().to_owned();
    for token in ["a", "b", "c"] {
        run(
            r#"INSERT INTO "NativePushToken" (id, "profileId", token, platform) SELECT $1, id, $1, CASE $1 WHEN 'b' THEN 'android' ELSE 'ios' END FROM "Profile""#,
            token.to_owned(),
        )
        .await;
    }
    run(
        r#"INSERT INTO "NativePushToken" (id, token, platform) VALUES ($1, $1, 'ios')"#,
        "nobody's".to_owned(),
    )
    .await;
    let me = profile_uuid(&me).unwrap();
    let tokens = async |platform| {
        let devices = devices_of(&cx.db, me, platform).await.unwrap();
        devices.into_iter().map(|d| d.token).collect::<Vec<_>>()
    };
    assert_eq!(tokens(None).await, ["a", "b", "c"]);
    assert_eq!(tokens(Some(IOS)).await, ["a", "c"]);
    let dead = ["a".to_owned(), "nobody's".to_owned()];
    forget_devices(&cx.db, me, &dead).await.unwrap();
    assert_eq!(tokens(None).await, ["b", "c"]);
    let all: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "NativePushToken""#)
        .fetch_one(&cx.db)
        .await
        .unwrap();
    assert_eq!(all, 3);
}

/// A device leaves the list only when its token is the fault, never because of what was sent to it.
#[test]
fn a_message_that_is_refused_is_no_dead_device() {
    let about = |field: &str| {
        json!({ "error": { "status": "INVALID_ARGUMENT", "details": [
            { "errorCode": "INVALID_ARGUMENT" }, { "fieldViolations": [{ "field": field, "description": "x" }] } ] } })
    };
    for (answer, dead) in [
        (json!({ "error": { "status": "NOT_FOUND" } }), true),
        (json!({ "error": { "status": "UNREGISTERED" } }), true),
        (about("message.token"), true),
        (about("message.android.notification"), false),
        (json!({ "error": { "status": "INVALID_ARGUMENT" } }), false),
        (json!({ "error": { "status": "UNAVAILABLE" } }), false),
        (Value::Null, false),
    ] {
        assert_eq!(fcm_token_is_dead(&answer), dead, "{answer}");
    }
}

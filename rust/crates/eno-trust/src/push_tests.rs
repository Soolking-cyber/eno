//! `oracle/push.ts` and `oracle/push-db.ts` of `shared-lib-43` recorded what web-push 4.0.0 writes and what the TypeScript sends with it. No
//! key stands in the recordings: each is the SHA-256 of a word.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey as Signer};
use eno_bridge::Bridge;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::Value;
use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn hash(word: &str) -> [u8; 32] {
    Sha256::digest(word).into()
}

fn key(word: &str) -> PrivateKey {
    PrivateKey::from_private_key(&ECDH_P256, &hash(word)).unwrap()
}

fn public(key: &PrivateKey) -> String {
    base64::encode_url(key.compute_public_key().unwrap().as_ref())
}

/// The public and the secret key of the site, as the settings hold them.
fn site() -> (String, String) {
    (public(&key("site")), base64::encode_url(&hash("site")))
}

/// A browser that asked for notices.
struct Browser {
    key: PrivateKey,
    auth: Vec<u8>,
}

impl Browser {
    /// Opens what RFC 8291 says a browser opens.
    fn open(&self, sealed: &[u8]) -> Vec<u8> {
        let (salt, rest) = sealed.split_at(16);
        assert_eq!(rest[..5], [0, 0, 16, 0, 65]);
        let (theirs, mut rest) = rest[5..].split_at(65);
        let expand = |salt: &[u8], secret: &[u8], info: &[u8], out: &mut [u8]| {
            Hkdf::<Sha256>::new(Some(salt), secret)
                .expand(info, out)
                .unwrap();
        };
        let mut secret = [0; 32];
        let ours = self.key.compute_public_key().unwrap();
        let info = [b"WebPush: info\0", ours.as_ref(), theirs].concat();
        agree(
            &self.key,
            UnparsedPublicKey::new(&ECDH_P256, theirs),
            (),
            |shared| {
                expand(&self.auth, shared, &info, &mut secret);
                Ok(())
            },
        )
        .unwrap();
        let (mut key, mut base) = ([0; 16], [0; 12]);
        expand(salt, &secret, b"Content-Encoding: aes128gcm\0", &mut key);
        expand(salt, &secret, b"Content-Encoding: nonce\0", &mut base);
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).unwrap());
        let (mut text, mut at) = (Vec::new(), 0_u8);
        while !rest.is_empty() {
            let (record, more) = rest.split_at(rest.len().min(RECORD));
            let (mut nonce, mut record) = (base, record.to_vec());
            nonce[11] ^= at;
            let nonce = Nonce::assume_unique_for_key(nonce);
            let open = key.open_in_place(nonce, Aad::empty(), &mut record).unwrap();
            let (end, open) = open.split_last().unwrap();
            assert_eq!(*end, if more.is_empty() { 2 } else { 1 });
            text.extend(open);
            (rest, at) = (more, at + 1);
        }
        text
    }
}

fn recorded(kind: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_43_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/web-push.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-43-web-push.jsonl");
    let lines = full.as_deref().unwrap_or(kept).lines();
    let cases: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|case: &Value| case["f"] == kind)
        .collect();
    assert!(!cases.is_empty(), "{kind}");
    cases
}

fn number(value: &Value) -> usize {
    usize::try_from(value.as_u64().unwrap()).unwrap()
}

#[test]
fn the_sealed_text_is_that_of_web_push() {
    for case in recorded("seal") {
        let i = &case["i"];
        let text: Vec<u8> = (0..=250).cycle().take(number(&case["n"])).collect();
        let browser = Browser {
            key: key(&format!("theirs {i}")),
            auth: hash(&format!("auth {i}"))[..number(&case["auth"])].to_vec(),
        };
        let (theirs, auth) = (public(&browser.key), base64::encode_url(&browser.auth));
        let salt = hash(&format!("salt {i}"))[..16].try_into().unwrap();
        let ours = key(&format!("ours {i}"));
        let sealed = seal(&text, &theirs, &auth, &ours, &salt).unwrap();
        assert_eq!(sealed.len(), number(&case["length"]), "{case}");
        let sha: String = Sha256::digest(&sealed)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(json!(sha), case["sha"], "{case}");
        assert_eq!(browser.open(&sealed), text);
    }
}

#[test]
fn a_browsers_key_that_cannot_be_used() {
    let theirs = key("theirs 0");
    let (good, auth) = (public(&theirs), base64::encode_url(&hash("auth 0")[..16]));
    for case in recorded("browser") {
        let (key, auth) = match case["name"].as_str().unwrap() {
            "ok" => (good.clone(), auth.clone()),
            "padded" => (format!("{good}="), format!("{auth}==")),
            "+/" => (base64::encode(&base64::decode_lenient(&good)), auth.clone()),
            "cut" => (good[..80].to_owned(), auth.clone()),
            "long" => (format!("{good}AAAA"), auth.clone()),
            "short auth" => (good.clone(), auth[..20].to_owned()),
            "no key" => (String::new(), auth.clone()),
            "no auth" => (good.clone(), String::new()),
            "no point" => {
                let mut off = base64::decode_lenient(&good);
                off[64] ^= 1;
                (base64::encode_url(&off), auth.clone())
            }
            other => unreachable!("{other}"),
        };
        let sealed = seal(b"x", &key, &auth, &theirs, &[0; 16]);
        assert_eq!(json!(sealed.is_some()), case["ok"], "{case}");
    }
}

#[test]
fn the_keys_of_the_site() {
    let form = |name: &Value, text: &str| match name.as_str().unwrap() {
        "ok" => text.to_owned(),
        "padded" => format!("{text}="),
        "cut" => text[..text.len() - 4].to_owned(),
        "long" => format!("{text}AAAA"),
        "space" => format!(" {text}"),
        "plus" => format!("+{}", &text[1..]),
        "empty" => String::new(),
        other => unreachable!("{other}"),
    };
    let (public, secret) = site();
    for case in recorded("site") {
        let (public, secret) = (form(&case["p"], &public), form(&case["k"], &secret));
        let sender = Sender::new(&public, &secret, case["subject"].as_str().unwrap());
        assert_eq!(json!(sender.is_some()), case["ok"], "{case}");
    }
    let config = |values: &[(&str, &str)]| {
        let values = values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
        Sender::from_config(&Config::new(values))
    };
    let both = [
        ("NEXT_PUBLIC_VAPID_PUBLIC_KEY", public.as_str()),
        ("VAPID_PRIVATE_KEY", secret.as_str()),
    ];
    assert_eq!(config(&both).unwrap().subject, "mailto:support@eno.vn");
    assert!(config(&both[..1]).is_none() && config(&both[1..]).is_none());
}

fn urgency(value: &Value) -> Option<Urgency> {
    let all = [
        Urgency::VeryLow,
        Urgency::Low,
        Urgency::Normal,
        Urgency::High,
    ];
    value
        .as_str()
        .map(|name| all.into_iter().find(|u| u.as_str() == name).unwrap())
}

fn seconds(value: &Value) -> Option<u32> {
    value.as_u64().map(|s| u32::try_from(s).unwrap())
}

#[test]
fn the_headers_of_web_push() {
    const NOW: i64 = 1_790_000_000;
    let (public, secret) = site();
    let sender = Sender::new(&public, &secret, "mailto:support@eno.vn").unwrap();
    let signer = Signer::new(&ECDSA_P256_SHA256_FIXED, base64::decode_lenient(&public));
    for case in recorded("headers") {
        let d = PushDelivery {
            urgency: urgency(&case["urgency"]),
            ttl_sec: seconds(&case["ttlSec"]),
            topic: case["topic"].as_str().map(str::to_owned),
            skip_badge: false,
        };
        let headers = sender.headers(case["endpoint"].as_str().unwrap(), &d, NOW * 1000 + 999);
        let got = headers.map(|headers| {
            // `Call::body` writes the type.
            let mut got =
                json!({ "Content-Type": "application/octet-stream", "Authorization": null });
            for (name, value) in headers {
                got[name] = json!(value);
            }
            if let Some(signed) = got["Authorization"].as_str() {
                let (token, key) = signed
                    .strip_prefix("vapid t=")
                    .unwrap()
                    .split_once(", k=")
                    .unwrap();
                assert_eq!(key, public);
                let (text, signature) = token.rsplit_once('.').unwrap();
                signer
                    .verify(text.as_bytes(), &base64::decode_lenient(signature))
                    .unwrap();
                let said = text.split('.').map(|part| {
                    let part = String::from_utf8(base64::decode_lenient(part)).unwrap();
                    part.replace(&format!("{}", NOW + 43_200), "NOW+43200")
                });
                got["Authorization"] = json!(said.collect::<Vec<_>>());
            }
            got
        });
        assert_eq!(json!(got), case["out"], "{case}");
    }
}

#[test]
fn only_push_services_are_written_to() {
    for case in recorded("endpoint") {
        let got = is_allowed_push_endpoint(case["url"].as_str().unwrap());
        assert_eq!(json!(got), case["out"], "{case}");
    }
}

type Got = Arc<Mutex<Vec<(String, String, Vec<u8>)>>>;

/// A push service: the last part of the path is the status it answers.
async fn service() -> (String, Got) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (base, got) = (
        format!("http://{}", listener.local_addr().unwrap()),
        Got::default(),
    );
    let kept = got.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut all = Vec::new();
            let (head, body) = loop {
                let mut part = [0; 4096];
                let size = stream.read(&mut part).await.unwrap();
                all.extend(&part[..size]);
                let Some(end) = all.windows(4).position(|four| four == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&all[..end]).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "));
                if all.len() >= end + 4 + length.unwrap().parse::<usize>().unwrap() {
                    break (head, all[end + 4..].to_vec());
                }
            };
            let path = head.split(' ').nth(1).unwrap().to_owned();
            let status = path.rsplit('/').next().unwrap().to_owned();
            kept.lock().unwrap().push((path, head, body));
            let answer = format!(
                "HTTP/1.1 {status} x\r\nLocation: /201\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (base, got)
}

fn text(value: &Value) -> Option<PushText> {
    let said = |name: &str| Some(value.get(name)?.as_str()?.to_owned());
    match value {
        Value::Null => None,
        Value::String(text) => Some(PushText::Plain(text.clone())),
        _ => Some(PushText::Pair {
            vi: said("vi")?,
            en: said("en")?,
        }),
    }
}

/// `ENO_SHARED_LIB_43_DB="$(fleetdb shared-lib-43)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn notices_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_43_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_43_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/push.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-43-push.jsonl");
    let (base, got) = service().await;
    let (public_key, secret) = site();
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("NEXT_PUBLIC_VAPID_PUBLIC_KEY", &public_key),
        ("VAPID_PRIVATE_KEY", &secret),
    ];
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&base]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let browser = Browser {
        key: key("theirs"),
        auth: hash("auth")[..16].to_vec(),
    };
    let (theirs, auth) = (public(&browser.key), base64::encode_url(&browser.auth));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for line in full.as_deref().unwrap_or(kept).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        for table in [
            "Listing",
            "Conversation",
            "Notification",
            "PushSubscription",
            "Seller",
            "Profile",
        ] {
            sqlx::query(AssertSqlSafe(format!(r#"DELETE FROM "{table}""#)))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        for (table, rows) in case["seed"].as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let mut row = row.as_object().unwrap().clone();
                if row.contains_key("updatedAt") {
                    row.insert("updatedAt".to_owned(), json!(DbTime::now()));
                }
                if let Some(path) = row.get("endpoint").and_then(Value::as_str) {
                    let endpoint = format!("{base}{path}");
                    let bad = row["p256dh"] == "bad";
                    row.extend([
                        ("endpoint".to_owned(), json!(endpoint)),
                        (
                            "p256dh".to_owned(),
                            json!(if bad { "bad" } else { &theirs }),
                        ),
                        ("auth".to_owned(), json!(auth)),
                    ]);
                }
                let columns: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
                );
                let row = Value::Object(row).to_string();
                sqlx::query(AssertSqlSafe(sql))
                    .bind(row)
                    .execute(&mut admin)
                    .await
                    .unwrap();
            }
        }
        let (input, d) = (&case["input"], &case["d"]);
        let said = |name: &str| input[name].as_str().map(str::to_owned);
        let notice = PushInput {
            title: text(&input["title"]).unwrap(),
            body: text(&input["body"]),
            url: said("url"),
            tag: said("tag"),
            badge: input["badge"].as_i64(),
            silent: input["silent"].as_bool(),
            ring: input["ring"].as_bool(),
        };
        let delivery = PushDelivery {
            urgency: urgency(&d["urgency"]),
            ttl_sec: seconds(&d["ttlSec"]),
            topic: d["topic"].as_str().map(str::to_owned),
            skip_badge: d["skipBadge"] == true,
        };
        let me = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
        // The apps get the text without the number for the icon.
        let told = payload_for(&cx, me, notice.clone()).await;
        assert_eq!(json!(told), case["told"], "{input}");
        let sent = send_push_to_profile(&cx, me, notice, &delivery)
            .await
            .unwrap();
        assert_eq!(json!(sent), case["sent"], "{input} {d}");
        let left: Vec<String> =
            sqlx::query_scalar(r#"SELECT id FROM "PushSubscription" ORDER BY id COLLATE "C""#)
                .fetch_all(&mut admin)
                .await
                .unwrap();
        assert_eq!(json!(left), case["left"]);
        let mut got = std::mem::take(&mut *got.lock().unwrap());
        got.sort();
        let got = got.iter().map(|(path, head, sealed)| {
            let line = |name: &str| head.lines().find_map(|l| l.strip_prefix(name));
            assert_eq!((line("content-encoding: "), line("content-type: ")), (Some("aes128gcm"), Some("application/octet-stream")));
            let body: Value = serde_json::from_slice(&browser.open(sealed)).unwrap();
            json!([path, body, { "ttl": line("ttl: "), "urgency": line("urgency: "), "topic": line("topic: ") }])
        });
        assert_eq!(
            json!(got.collect::<Vec<_>>()),
            case["pushed"],
            "{input} {d}"
        );
    }
}

/// `api/internal/push` refuses a field it does not know.
#[test]
fn a_push_is_said_to_next_in_the_words_of_typescript() {
    let bare = PushInput {
        title: PushText::Plain("a".to_owned()),
        body: None,
        url: None,
        tag: None,
        badge: None,
        silent: None,
        ring: None,
    };
    assert_eq!(as_said(&bare), json!({ "title": "a" }));
    assert_eq!(as_ordered(&PushDelivery::default()), json!({}));
    let full = PushInput {
        title: PushText::Pair {
            vi: "a".to_owned(),
            en: "b".to_owned(),
        },
        body: Some(PushText::Plain("c".to_owned())),
        url: Some("/x".to_owned()),
        tag: Some("t".to_owned()),
        badge: Some(0),
        silent: Some(false),
        ring: Some(true),
    };
    let expected = json!({ "title": { "vi": "a", "en": "b" }, "body": "c", "url": "/x", "tag": "t", "badge": 0, "silent": false, "ring": true });
    assert_eq!(as_said(&full), expected);
    let delivery = PushDelivery {
        urgency: Some(Urgency::VeryLow),
        ttl_sec: Some(0),
        topic: Some("t".to_owned()),
        skip_badge: true,
    };
    let expected = json!({ "urgency": "very-low", "ttlSec": 0, "topic": "t", "skipBadge": true });
    assert_eq!(as_ordered(&delivery), expected);
}

/// `api/internal/push` refuses longer ones, and a refused push reaches nobody.
#[test]
fn a_long_text_is_cut_to_what_next_takes() {
    let long = PushInput {
        title: PushText::Plain("ạ".repeat(201)),
        body: Some(PushText::Pair {
            vi: "x".repeat(501),
            en: "x".repeat(500),
        }),
        url: None,
        tag: None,
        badge: None,
        silent: None,
        ring: None,
    };
    let body = "x".repeat(500);
    let expected = json!({ "title": "ạ".repeat(200), "body": { "vi": body, "en": body } });
    assert_eq!(as_said(&long), expected);
}

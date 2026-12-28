//! `oracle/db2.ts` sent the same notices with the TypeScript. What the browser reads here is opened as RFC 8291 says, by code of the test.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use aws_lc_rs::encoding::{AsBigEndian, EcPrivateKeyBin};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey as Signer};
use eno_bridge::Bridge;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// A browser that asked for notices.
struct Browser {
    key: PrivateKey,
    public: Vec<u8>,
    auth: [u8; 16],
}

impl Browser {
    fn new() -> Self {
        let key = PrivateKey::generate(&ECDH_P256).unwrap();
        let public = key.compute_public_key().unwrap().as_ref().to_vec();
        let mut auth = [0; 16];
        rand::fill(&mut auth).unwrap();
        Self { key, public, auth }
    }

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
        let info = [b"WebPush: info\0", &self.public[..], theirs].concat();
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

/// Keys of the site: the public and the secret one, as the settings hold them.
fn keys() -> (String, String) {
    let key = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
    let secret: EcPrivateKeyBin<'_> = key.private_key().as_be_bytes().unwrap();
    (
        base64::encode_url(key.public_key().as_ref()),
        base64::encode_url(secret.as_ref()),
    )
}

/// `SHARED_LIB_3_SEALED`: a file for `oracle/open.ts`, which opens the text with the package behind `web-push` and checks the signature.
#[test]
fn only_the_browser_can_read_it() {
    let mut out = Vec::new();
    let (public, secret) = keys();
    let sender = Sender::new(&public, &secret, "mailto:support@eno.vn").unwrap();
    let url = Url::parse("https://fcm.googleapis.com:443/fcm/send/x?y").unwrap();
    let signed = sender.authorization(&url, 1_790_000_000_999).unwrap();
    let (token, key) = signed
        .strip_prefix("vapid t=")
        .unwrap()
        .split_once(", k=")
        .unwrap();
    assert_eq!(key, public);
    let (text, signature) = token.rsplit_once('.').unwrap();
    let signature = base64::decode_lenient(signature);
    let signer = Signer::new(&ECDSA_P256_SHA256_FIXED, base64::decode_lenient(key));
    signer.verify(text.as_bytes(), &signature).unwrap();
    let claims = base64::decode_lenient(text.split_once('.').unwrap().1);
    let claims: Value = serde_json::from_slice(&claims).unwrap();
    assert_eq!(
        claims,
        json!({ "aud": "https://fcm.googleapis.com", "exp": 1_790_043_200, "sub": "mailto:support@eno.vn" })
    );

    for size in [1, 15, 100, RECORD - OVERHEAD, RECORD - OVERHEAD + 1, 9000] {
        let browser = Browser::new();
        let text: Vec<u8> = (0..size).map(|at| (at % 251) as u8).collect();
        let (theirs, auth) = (
            base64::encode_url(&browser.public),
            base64::encode_url(&browser.auth),
        );
        let ours = PrivateKey::generate(&ECDH_P256).unwrap();
        let sealed = seal(&text, &theirs, &auth, &ours, &[7; 16]).unwrap();
        assert_eq!(browser.open(&sealed), text);
        let key: EcPrivateKeyBin<'_> = browser.key.as_be_bytes().unwrap();
        out.push(json!({ "key": base64::encode_url(key.as_ref()), "public": theirs, "auth": auth, "sealed": base64::encode_url(&sealed), "text": base64::encode_url(&text) }));
    }
    if let Ok(file) = std::env::var("SHARED_LIB_3_SEALED") {
        std::fs::write(
            file,
            json!({ "token": token, "k": key, "sealed": out }).to_string(),
        )
        .unwrap();
    }
}

#[test]
fn what_web_push_refuses() {
    let (public, secret) = keys();
    for (public, secret, subject) in [
        ("", secret.as_str(), "mailto:a@example.test"),
        (public.as_str(), "x", "mailto:a@example.test"),
        (&public, &secret, "http://example.test"),
        (&public, &secret, "support"),
    ] {
        assert!(Sender::new(public, secret, subject).is_none());
    }
    let sender = Sender::new(&public, &secret, "https://eno.vn").unwrap();
    let browser = Browser::new();
    let (key, auth) = (
        base64::encode_url(&browser.public),
        base64::encode_url(&browser.auth),
    );
    let topic = |topic: &str| PushDelivery {
        topic: Some(topic.to_owned()),
        ..PushDelivery::default()
    };
    let call = |key: &str, auth: &str, d: &PushDelivery| {
        sender
            .call("https://a.example/x", key, auth, "{}", d)
            .is_some()
    };
    assert!(call(&key, &auth, &topic("abc_-9")) && call(&key, &auth, &topic("")));
    assert!(!call(&key, &auth, &topic("a b")) && !call(&key, &auth, &topic(&"a".repeat(33))));
    assert!(!call(&key[..80], &auth, &topic("")) && !call(&key, "abc", &topic("")));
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

/// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn notices_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/push.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-3-push.jsonl");
    let (base, got) = service().await;
    let (public, secret) = keys();
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("NEXT_PUBLIC_VAPID_PUBLIC_KEY", &public),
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
    let browser = Browser::new();
    let (theirs, auth) = (
        base64::encode_url(&browser.public),
        base64::encode_url(&browser.auth),
    );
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
                    row.extend([
                        ("endpoint".to_owned(), json!(endpoint)),
                        ("p256dh".to_owned(), json!(theirs)),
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
            urgency: d["urgency"].as_str().map(|u| {
                if u == "high" {
                    Urgency::High
                } else {
                    Urgency::VeryLow
                }
            }),
            ttl_sec: d["ttlSec"].as_u64().map(|s| u32::try_from(s).unwrap()),
            topic: d["topic"].as_str().map(str::to_owned),
            skip_badge: d["skipBadge"] == true,
        };
        let me = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
        let sent = send_push_to_profile(&cx, me, notice, &delivery)
            .await
            .unwrap();
        assert_eq!(json!(sent), case["sent"], "{input} {d}");
        let left: Vec<String> =
            sqlx::query_scalar(r#"SELECT id FROM "PushSubscription" ORDER BY id"#)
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

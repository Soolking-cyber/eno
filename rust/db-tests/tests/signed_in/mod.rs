//! Stand-ins for the auth server and Next, the whole server on a real connection with the service's own login, and rows of two people, for the
//! tests of what a signed-in person reads and writes. The tokens are signed.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use aws_lc_rs::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};
use eno_db::{Db, DbConfig};
use js_compat::base64::{decode_lenient, encode_url};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Executor, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

pub const ALPHA: &str = "00000000-0000-4000-8000-0000000000b1";
pub const BETA: &str = "00000000-0000-4000-8000-0000000000b2";
/// The other side of their threads, and somebody both have blocked.
pub const OTHER: &str = "00000000-0000-4000-8000-0000000000b3";
pub const BLOCKED: &str = "00000000-0000-4000-8000-0000000000b4";
pub const STAFF: &str = "00000000-0000-4000-8000-0000000000b5";
/// Has one of eno's own desks, whose listings are not shown here.
pub const DESK: &str = "00000000-0000-4000-8000-0000000000b7";
/// Signs in for the first time.
pub const NEW: &str = "00000000-0000-4000-8000-0000000000b6";

/// Who is signed in, by token; and what was asked.
#[derive(Default)]
pub struct SignIns {
    pub people: Mutex<HashMap<String, String>>,
    pub down: AtomicBool,
    pub shown_to_next: AtomicUsize,
    pub asked_who: AtomicUsize,
    /// What Next was handed for somebody's devices.
    pub pushed: Mutex<Vec<Value>>,
    /// The pages Next was asked to refresh.
    pub refreshed: Mutex<Vec<Value>>,
    /// How often Next was asked to take the notes about listings.
    pub noted: AtomicUsize,
    /// The files a link was made to.
    pub signed: Mutex<Vec<String>>,
}

pub struct Stand {
    pub base: String,
    pub key: EcdsaKeyPair,
    pub known: Arc<SignIns>,
}

pub fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.expect("clock").as_secs()
}

pub fn new_key() -> EcdsaKeyPair {
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new());
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key.expect("key").as_ref())
        .expect("key")
}

impl Stand {
    pub async fn start() -> Self {
        let key = new_key();
        let point = key.public_key().as_ref();
        let (x, y) = (encode_url(&point[1..33]), encode_url(&point[33..]));
        let jwks = json!({ "keys": [{ "kid": "k1", "kty": "EC", "crv": "P-256", "alg": "ES256", "x": x, "y": y }] });
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let known = Arc::new(SignIns::default());
        let shared = known.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(stand_in(stream, shared.clone(), jwks.clone()));
            }
        });
        Self { base, key, known }
    }

    pub fn signed(&self, key: &EcdsaKeyPair, person: &str, left: i64) -> String {
        static SESSION: AtomicU16 = AtomicU16::new(1);
        let session = SESSION.fetch_add(1, Ordering::Relaxed);
        let ends = now().saturating_add_signed(left);
        let claims = json!({ "sub": person, "exp": ends, "session_id": session_id(person, session),
            "email": email(person), "app_metadata": {}, "user_metadata": {}, "aal": "aal1", "amr": [{ "method": "otp", "timestamp": now() }] });
        let part = |value: &Value| encode_url(value.to_string().as_bytes());
        let text = format!(
            "{}.{}",
            part(&json!({ "alg": "ES256", "kid": "k1", "typ": "JWT" })),
            part(&claims)
        );
        let signature = key.sign(&SystemRandom::new(), text.as_bytes());
        format!("{text}.{}", encode_url(signature.expect("sign").as_ref()))
    }

    /// A new session of this person.
    pub fn sign_in(&self, person: &str) -> String {
        let token = self.signed(&self.key, person, 3600);
        let mut people = self.known.people.lock().expect("lock");
        people.insert(token.clone(), person.to_owned());
        token
    }

    pub fn sign_out(&self, token: &str) {
        self.known.people.lock().expect("lock").remove(token);
    }
}

/// `seed` writes the first 200 of each person into the auth server's table.
pub fn session_id(person: &str, number: u16) -> String {
    let mark = &person[person.len() - 2..];
    format!("00000000-0000-4000-90{mark}-{number:012}")
}

pub fn email(person: &str) -> String {
    format!("{}@own.example.test", &person[person.len() - 2..])
}

/// The session of a browser as Next reads it: the pieces in their order, then base64.
pub fn cookie_of(head: &str) -> String {
    let lines = head.lines().filter_map(|line| line.split_once(": "));
    let cookies = lines.filter(|(name, _)| name.eq_ignore_ascii_case("cookie"));
    let cookies = cookies.flat_map(|(_, value)| value.split("; "));
    let mut pieces: Vec<(&str, &str)> = cookies
        .filter_map(|cookie| cookie.split_once('='))
        .filter(|(name, _)| name.starts_with("sb-127-auth-token"))
        .collect();
    pieces.sort_unstable();
    let whole: String = pieces.into_iter().map(|(_, piece)| piece).collect();
    let session = decode_lenient(whole.strip_prefix("base64-").unwrap_or_default());
    String::from_utf8_lossy(&session).into_owned()
}

/// The auth server and Next in one.
pub async fn stand_in(mut stream: TcpStream, known: Arc<SignIns>, jwks: Value) {
    let mut got = vec![0; 65536];
    let mut size = 0;
    while !got[..size].windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut got[size..]).await {
            Ok(0) | Err(_) => return,
            Ok(more) => size += more,
        }
    }
    let mut got = String::from_utf8_lossy(&got[..size]).into_owned();
    let told = ["push", "chat"].map(|door| format!("POST /api/internal/{door} "));
    if told.iter().any(|told| got.starts_with(told)) {
        while !got.ends_with('}') {
            got.push(char::from(stream.read_u8().await.expect("body")));
        }
        let body = got.split("\r\n\r\n").nth(1).expect("body");
        let body = serde_json::from_str(body).expect("json");
        known.pushed.lock().expect("lock").push(body);
    }
    if got.starts_with("POST /api/internal/purge ") {
        while !got.ends_with('}') {
            got.push(char::from(stream.read_u8().await.expect("body")));
        }
        let body = got.split("\r\n\r\n").nth(1).expect("body");
        let body = serde_json::from_str(body).expect("json");
        known.refreshed.lock().expect("lock").push(body);
    }
    let path = got.split(' ').nth(1).unwrap_or_default();
    let whose = |text: &str| {
        let people = known.people.lock().expect("lock");
        let found = people.iter().find(|(token, _)| text.contains(*token));
        found.map(|(_, person)| person.clone())
    };
    let (status, body) = if path.ends_with("/jwks.json") {
        (200, jwks)
    } else if path.ends_with("/user") {
        known.asked_who.fetch_add(1, Ordering::Relaxed);
        if known.down.load(Ordering::Relaxed) {
            (503, json!({}))
        } else if let Some(id) = whose(&got) {
            let user = json!({ "id": id, "email": email(&id), "phone": "", "app_metadata": {}, "user_metadata": {}, "aud": "authenticated", "created_at": "2026-01-01T00:00:00Z" });
            (200, user)
        } else {
            (
                403,
                json!({ "code": 403, "error_code": "session_not_found", "msg": "x" }),
            )
        }
    } else if let Some(file) = path.strip_prefix("/storage/v1/object/sign/") {
        // The storage server, which signs whatever it is asked to.
        known.signed.lock().expect("lock").push(file.to_owned());
        (
            200,
            json!({ "signedURL": format!("/object/sign/{file}?token=t") }),
        )
    } else if path == "/api/internal/listing-notes" {
        known.noted.fetch_add(1, Ordering::Relaxed);
        (200, json!({ "ok": true }))
    } else if ["/api/internal/push", "/api/internal/chat"].contains(&path) {
        (200, json!({ "ok": true }))
    } else {
        known.shown_to_next.fetch_add(1, Ordering::Relaxed);
        let id = whose(&got).or_else(|| whose(&cookie_of(&got)));
        if id.as_deref() == Some(NEW) {
            // As Next does for an account without a row.
            let mail = email(NEW);
            run([format!(
                r#"INSERT INTO "Profile" (id, email, "displayName", "updatedAt") VALUES ('{NEW}', '{mail}', 'Newcomer', now())"#
            )])
            .await;
        }
        (200, json!({ "userId": id }))
    };
    let body = body.to_string();
    let answer = format!(
        "HTTP/1.1 {status} x\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
}

pub fn server(stand: &Stand) -> axum::Router {
    server_with(stand, &[])
}

/// With settings of the test's own.
pub fn server_with(stand: &Stand, more: &[(&str, &str)]) -> axum::Router {
    let base = stand.base.clone();
    let own = |name: &str| more.iter().find(|(known, _)| *known == name);
    let env = move |name: &str| match name {
        name if own(name).is_some() => own(name).map(|(_, value)| (*value).to_owned()),
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some("ugc-safety,ios-hide-visa".to_owned()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "NEXT_PUBLIC_SUPABASE_URL" | "ENO_NEXT_URL" => Some(base.clone()),
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => Some("key".to_owned()),
        "ENO_INTERNAL_SECRET" => Some("i".repeat(64)),
        "ADMIN_EMAILS" => Some(email(STAFF)),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(email(DESK)),
        "NODE_ENV" => Some("production".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        "ENO_RS_PRIVATE_FILES_KEY" => Some("private files".to_owned()),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(&env).expect("settings"));
    let db = Db::open(&DbConfig::new(&crate::common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(&env).expect("pilot");
    eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app")
}

/// One connection that stays open, as nginx keeps some to the service.
pub struct Line(pub TcpStream);

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: String,
}

impl Answer {
    pub fn header(&self, name: &str) -> Vec<String> {
        let lines = self.head.lines().filter_map(|line| line.split_once(": "));
        lines
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.to_owned())
            .collect()
    }
}

/// How a session comes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By<'a> {
    Nobody,
    App(&'a str),
    Browser(&'a str),
    /// A browser that comes back after the token has ended.
    Ended(&'a str),
    /// The cookie cut in three.
    Pieces(&'a str),
}

pub fn session_header(by: By<'_>) -> String {
    let until = |token: &str, ends: u64| {
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": ends, "token_type": "bearer" });
        format!("base64-{}", encode_url(session.to_string().as_bytes()))
    };
    let whole = |token: &str| until(token, now() + 3600);
    match by {
        By::Nobody => String::new(),
        By::App(token) => format!("Authorization: Bearer {token}\r\n"),
        By::Browser(token) => format!("Cookie: lang=vi; sb-127-auth-token={}\r\n", whole(token)),
        By::Ended(token) => {
            format!("Cookie: sb-127-auth-token={}\r\n", until(token, now() - 60))
        }
        By::Pieces(token) => {
            let whole = whole(token);
            let third = whole.len() / 3;
            let (a, b, c) = (
                &whole[..third],
                &whole[third..2 * third],
                &whole[2 * third..],
            );
            format!(
                "Cookie: sb-127-auth-token.1={b}; sb-127-auth-token.0={a}\r\nCookie: sb-127-auth-token.2={c}\r\n"
            )
        }
    }
}

impl Line {
    pub async fn send(&mut self, method: &str, path: &str, by: By<'_>) {
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: eno.vn\r\nX-Eno-Edge: edge\r\nCF-Connecting-IP: 203.0.113.9\r\n{}\r\n",
            session_header(by)
        );
        self.0.write_all(head.as_bytes()).await.expect("send");
    }

    /// A JSON body, and headers of the caller's.
    pub async fn send_body(
        &mut self,
        method: &str,
        path: &str,
        by: By<'_>,
        more: &str,
        body: &str,
    ) {
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: eno.vn\r\nX-Eno-Edge: edge\r\nCF-Connecting-IP: 203.0.113.9\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{more}{}\r\n{body}",
            body.len(),
            session_header(by)
        );
        self.0.write_all(head.as_bytes()).await.expect("send");
    }

    pub async fn answer(&mut self, body: bool) -> Answer {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(self.0.read_u8().await.expect("head"));
        }
        let head = String::from_utf8(head).expect("text");
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok());
        let mut answer = Answer {
            status: status.expect("status"),
            head,
            body: String::new(),
        };
        let length = answer.header("content-length");
        let length: usize = length.first().map_or(0, |n| n.parse().expect("length"));
        if body {
            let mut bytes = vec![0; length];
            self.0.read_exact(&mut bytes).await.expect("body");
            answer.body = String::from_utf8(bytes).expect("text");
        }
        answer
    }

    pub async fn get(&mut self, path: &str, by: By<'_>) -> Answer {
        self.send("GET", path, by).await;
        self.answer(true).await
    }
}

/// The rows of one person: all with the same mark.
pub fn rows_of(id: &str, mark: &str) -> Vec<String> {
    let shop = format!("own-{mark}");
    let mail = email(id);
    let waiting = if id == ALPHA { 2 } else { 4 };
    vec![
        format!(
            r#"INSERT INTO "Profile" (id, email, "displayName", "avatarUrl", phone, "accountType", "businessName", "lastSeenAt", "updatedAt")
               VALUES ('{id}', '{mail}', '{mark} name', 'https://x/{mark}.webp', '{mark}-phone', 'business', '{mark} firm', now(), now())"#
        ),
        format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId", bio, phone, "legalName", "idNumber", "responseRate", "responseMetricAt")
               VALUES ('{shop}', '{mark} shop', '{id}', '{mark} bio', '{mark}-shop-phone', '{mark} legal', '{mark}-secret-number', 90, now())"#
        ),
        format!(r#"INSERT INTO "Handle" (handle, "sellerId") VALUES ('{shop}-shop', '{shop}')"#),
        format!(r#"INSERT INTO "Handle" (handle, "profileId") VALUES ('{shop}-me', '{id}')"#),
        listing(&format!("{mark}-mine"), mark, &shop, "active"),
        listing(&format!("{mark}-sold"), mark, &shop, "sold"),
        listing(&format!("{mark}-saved"), mark, "own-other", "active"),
        format!(
            r#"INSERT INTO "SavedListing" ("profileId", "listingId") VALUES ('{id}', 'own-{mark}-saved'), ('{id}', 'own-never-shown')"#
        ),
        format!(
            r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, url) VALUES ('own-{mark}', '{id}', 'system', '{mark} bell', '{mark}', '/x')"#
        ),
        // A thread as the buyer, one as the seller, one with somebody who is blocked, and one with a desk that is not shown here.
        format!(
            r#"INSERT INTO "Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageText", "buyerUnread", "sellerUnread") VALUES
               ('own-{mark}-buys', 'own-{mark}-saved', '{id}', 'own-other', '{OTHER}', '{mark} buys', {waiting}, 5),
               ('own-{mark}-sells', 'own-{mark}-mine', '{OTHER}', '{shop}', '{id}', '{mark} sells', 7, 1),
               ('own-{mark}-blocked', NULL, '{BLOCKED}', '{shop}', '{id}', 'never shown', 0, 100),
               ('own-{mark}-never-shown', 'own-never-shown', '{id}', 'own-desk', '{DESK}', 'never shown', 100, 0)"#
        ),
        format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerStatus", "offerAmount") VALUES
               ('own-{mark}-m', 'own-{mark}-sells', '{OTHER}', '{mark} offer never shown', 'offer', 'accepted', 5)"#
        ),
        format!(
            r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{id}', '{BLOCKED}')"#
        ),
        format!(
            r#"INSERT INTO "Review" (id, "sellerId", author, rating, text, "authorProfileId", "conversationId") VALUES ('own-{mark}', '{shop}', 'x', 5, 'x', '{OTHER}', 'own-{mark}-sells')"#
        ),
        format!(
            r#"INSERT INTO "Report" (id, "targetProfileId", "reporterProfileId", reason, detail, severity, status) VALUES
               ('own-{mark}-open', '{id}', '{OTHER}', 'spam', '{mark} detail', 'minor', 'open'), ('own-{mark}-done', '{id}', '{OTHER}', 'spam', 'x', 'moderate', 'confirmed')"#
        ),
        format!(
            r#"INSERT INTO "TrustEvent" (id, "subjectProfileId", type, delta, reason, "reportId") VALUES ('own-{mark}', '{id}', 'report_confirmed', -10, 'x', 'own-{mark}-done')"#
        ),
        format!(
            r#"INSERT INTO "EnforcementAction" (id, "profileId", state, reason, "adminNote", "decidedBy") VALUES ('own-{mark}', '{id}', 'throttled', 'spam', '{mark} notice', 'staff-never-shown')"#
        ),
        format!(r#"UPDATE "Profile" SET "enforcementState" = 'throttled' WHERE id = '{id}'"#),
        format!(
            r#"INSERT INTO identity_verifications (id, "profileId", tier, method, status, "decidedAt", "subjectHash", "fullName") VALUES ('own-{mark}', '{id}', 'enhanced', 'document', 'verified', now(), md5('{mark}'), '{mark}-secret-name')"#
        ),
        format!(
            r#"INSERT INTO "TeacherDraft" ("profileId", data, step, gen) VALUES ('{id}', '{{"fullName": "{mark}-secret-draft"}}', 'about', gen_random_uuid())"#
        ),
        format!(
            "INSERT INTO visa_applications (id, user_id, encrypted_payload) VALUES (gen_random_uuid(), '{id}', '{mark}-secret-visa')"
        ),
    ]
}

pub fn listing(id: &str, mark: &str, shop: &str, status: &str) -> String {
    format!(
        r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, images, "categoryId", "subcategorySlug",
             "listingType", "sellerId", verified, status, "soldAt", "updatedAt")
           VALUES ('own-{id}', '{mark} thing', '{mark} words', 5, 'VND', '₫', 'used', 'x', 'Hồ Chí Minh', '[]',
             (SELECT id FROM "Category" WHERE slug = 'electronics'), 'phones-tablets', 'sell', '{shop}', true, '{status}',
             CASE WHEN '{status}' = 'sold' THEN now() END, now())"#
    )
}

pub const CLEAR: [&str; 16] = [
    r#"DELETE FROM "Report" WHERE "reporterProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "TrustEvent" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "EnforcementAction" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM identity_verifications WHERE id LIKE 'own-%'"#,
    "DELETE FROM visa_applications WHERE user_id::text LIKE '00000000-0000-4000-8000-0000000000b_'",
    "DELETE FROM auth.users WHERE id::text LIKE '00000000-0000-4000-8000-0000000000b_'",
    r#"DELETE FROM "TeacherDraft" WHERE "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "ForumUserBlock" WHERE "blockedProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "Review" WHERE "sellerId" LIKE 'own-%'"#,
    r#"DELETE FROM "Notification" WHERE "recipientId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "SavedListing" WHERE "listingId" LIKE 'own-%'"#,
    r#"DELETE FROM "Conversation" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Listing" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Handle" WHERE handle LIKE 'own-%'"#,
    r#"DELETE FROM "Seller" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Profile" WHERE email LIKE '%@own.example.test'"#,
];

pub async fn run(statements: impl IntoIterator<Item = String>) {
    let mut db = crate::common::owner().await;
    for sql in statements {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

pub async fn seed() {
    run(CLEAR.map(str::to_owned)).await;
    let mut rows = vec![
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
           SELECT 'l1-electronics', 'electronics', 'electronics', 'electronics', 'i', 'c' WHERE NOT EXISTS (SELECT 1 FROM "Category" WHERE slug = 'electronics')"#.to_owned(),
    ];
    for (id, name) in [
        (OTHER, "Other person"),
        (BLOCKED, "never shown"),
        (STAFF, "Staff"),
        (DESK, "never shown"),
    ] {
        let mail = email(id);
        rows.push(format!(
            r#"INSERT INTO "Profile" (id, email, "displayName", "lastSeenAt", "updatedAt") VALUES ('{id}', '{mail}', '{name}', now(), now())"#
        ));
    }
    rows.push(format!(
        r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES ('own-other', 'Other shop', '{OTHER}'), ('own-desk', 'never shown', '{DESK}')"#
    ));
    rows.push(listing("never-shown", "never shown", "own-desk", "active"));
    for id in [ALPHA, BETA, OTHER, BLOCKED, STAFF, DESK, NEW] {
        let mark = &id[id.len() - 2..];
        rows.push(format!("INSERT INTO auth.users (id) VALUES ('{id}')"));
        rows.push(format!(
            "INSERT INTO auth.sessions (id, user_id)
             SELECT ('00000000-0000-4000-90{mark}-' || lpad(n::text, 12, '0'))::uuid, '{id}' FROM generate_series(1, 200) n"
        ));
    }
    rows.extend(rows_of(ALPHA, "alphamark"));
    rows.extend(rows_of(BETA, "betamark"));
    run(rows).await;
}

pub struct Test {
    pub owner: PgConnection,
    pub stand: Stand,
    pub address: std::net::SocketAddr,
    /// The rows its tests may touch, as text.
    pub touched: &'static str,
}

impl Test {
    pub async fn new(touched: &'static str) -> Self {
        seed().await;
        let owner = crate::common::owner().await;
        let stand = Stand::start().await;
        let app = server(&stand);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self {
            owner,
            stand,
            address,
            touched,
        }
    }

    pub async fn rows(&mut self) -> Vec<String> {
        let rows = sqlx::query_scalar(self.touched)
            .fetch_all(&mut self.owner)
            .await;
        rows.expect("rows")
    }

    /// Those that begin so.
    pub async fn rows_of(&mut self, kind: &str) -> Vec<String> {
        let mut rows = self.rows().await;
        rows.retain(|row| row.starts_with(kind));
        rows
    }

    pub async fn sql(&mut self, sql: &str) {
        let done = self.owner.execute(AssertSqlSafe(sql.to_owned())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }

    pub async fn line(&self) -> Line {
        Line(TcpStream::connect(self.address).await.expect("connect"))
    }

    /// On a connection of its own.
    pub async fn ask(
        &self,
        method: &str,
        path: &str,
        by: By<'_>,
        more: &str,
        body: &str,
    ) -> Answer {
        let mut line = self.line().await;
        line.send_body(method, path, by, more, body).await;
        line.answer(true).await
    }

    pub async fn post(&self, path: &str, token: &str, body: Value) -> Answer {
        let body = body.to_string();
        self.ask("POST", path, By::App(token), "", &body).await
    }

    /// What Next was told since the last time: whose devices, or which message.
    pub async fn handed_over(&self) -> Vec<Value> {
        // It goes out after the answer.
        tokio::time::sleep(Duration::from_millis(400)).await;
        std::mem::take(&mut *self.stand.known.pushed.lock().expect("lock"))
    }
}

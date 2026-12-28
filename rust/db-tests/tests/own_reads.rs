//! What a signed-in person reads about themselves, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server on a real connection. The auth server and Next are stand-ins that know who is
//! signed in; the tokens are signed.
//!
//! Every string of a person carries that person's mark, so an answer with a mark of somebody else is a mix-up.

mod common;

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
use sqlx::{AssertSqlSafe, Executor};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const ALPHA: &str = "00000000-0000-4000-8000-0000000000b1";
const BETA: &str = "00000000-0000-4000-8000-0000000000b2";
/// The other side of their threads, and somebody both have blocked.
const OTHER: &str = "00000000-0000-4000-8000-0000000000b3";
const BLOCKED: &str = "00000000-0000-4000-8000-0000000000b4";
const STAFF: &str = "00000000-0000-4000-8000-0000000000b5";
/// Has one of eno's own desks, whose listings are not shown here.
const DESK: &str = "00000000-0000-4000-8000-0000000000b7";
/// Signs in for the first time.
const NEW: &str = "00000000-0000-4000-8000-0000000000b6";
const PATHS: [&str; 7] = [
    "/api/me",
    "/api/dashboard?view=summary",
    "/api/dashboard",
    "/api/notifications",
    "/api/conversations",
    "/api/conversations/unread",
    "/api/saved-listings",
];

/// Who is signed in, by token; and what was asked.
#[derive(Default)]
struct SignIns {
    people: Mutex<HashMap<String, String>>,
    down: AtomicBool,
    shown_to_next: AtomicUsize,
    asked_who: AtomicUsize,
}

struct Stand {
    base: String,
    key: EcdsaKeyPair,
    known: Arc<SignIns>,
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.expect("clock").as_secs()
}

fn new_key() -> EcdsaKeyPair {
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new());
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key.expect("key").as_ref())
        .expect("key")
}

impl Stand {
    async fn start() -> Self {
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

    fn signed(&self, key: &EcdsaKeyPair, person: &str, left: i64) -> String {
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
    fn sign_in(&self, person: &str) -> String {
        let token = self.signed(&self.key, person, 3600);
        let mut people = self.known.people.lock().expect("lock");
        people.insert(token.clone(), person.to_owned());
        token
    }

    fn sign_out(&self, token: &str) {
        self.known.people.lock().expect("lock").remove(token);
    }
}

/// `seed` writes the first 200 of each person into the auth server's table.
fn session_id(person: &str, number: u16) -> String {
    let mark = &person[person.len() - 2..];
    format!("00000000-0000-4000-90{mark}-{number:012}")
}

fn email(person: &str) -> String {
    format!("{}@own.example.test", &person[person.len() - 2..])
}

/// The session of a browser as Next reads it: the pieces in their order, then base64.
fn cookie_of(head: &str) -> String {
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
async fn stand_in(mut stream: TcpStream, known: Arc<SignIns>, jwks: Value) {
    let mut got = vec![0; 65536];
    let mut size = 0;
    while !got[..size].windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut got[size..]).await {
            Ok(0) | Err(_) => return,
            Ok(more) => size += more,
        }
    }
    let got = String::from_utf8_lossy(&got[..size]).into_owned();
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

fn server(stand: &Stand) -> axum::Router {
    let base = stand.base.clone();
    let env = move |name: &str| match name {
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some("ugc-safety".to_owned()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "NEXT_PUBLIC_SUPABASE_URL" | "ENO_NEXT_URL" => Some(base.clone()),
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => Some("key".to_owned()),
        "ENO_INTERNAL_SECRET" => Some("i".repeat(64)),
        "ADMIN_EMAILS" => Some(email(STAFF)),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(email(DESK)),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(&env).expect("settings"));
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(&env).expect("pilot");
    eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app")
}

/// One connection that stays open, as nginx keeps some to the service.
struct Line(TcpStream);

#[derive(Clone, Debug, PartialEq)]
struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Vec<String> {
        let lines = self.head.lines().filter_map(|line| line.split_once(": "));
        lines
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.to_owned())
            .collect()
    }
}

/// How a session comes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By<'a> {
    Nobody,
    App(&'a str),
    Browser(&'a str),
    /// The cookie cut in three.
    Pieces(&'a str),
}

fn session_header(by: By<'_>) -> String {
    let whole = |token: &str| {
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": now() + 3600, "token_type": "bearer" });
        format!("base64-{}", encode_url(session.to_string().as_bytes()))
    };
    match by {
        By::Nobody => String::new(),
        By::App(token) => format!("Authorization: Bearer {token}\r\n"),
        By::Browser(token) => format!("Cookie: lang=vi; sb-127-auth-token={}\r\n", whole(token)),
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
    async fn send(&mut self, method: &str, path: &str, by: By<'_>) {
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: eno.vn\r\nX-Eno-Edge: edge\r\nCF-Connecting-IP: 203.0.113.9\r\n{}\r\n",
            session_header(by)
        );
        self.0.write_all(head.as_bytes()).await.expect("send");
    }

    async fn answer(&mut self, body: bool) -> Answer {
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

    async fn get(&mut self, path: &str, by: By<'_>) -> Answer {
        self.send("GET", path, by).await;
        self.answer(true).await
    }
}

/// The rows of one person: all with the same mark.
fn rows_of(id: &str, mark: &str) -> Vec<String> {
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

fn listing(id: &str, mark: &str, shop: &str, status: &str) -> String {
    format!(
        r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, images, "categoryId", "subcategorySlug",
             "listingType", "sellerId", verified, status, "soldAt", "updatedAt")
           VALUES ('own-{id}', '{mark} thing', '{mark} words', 5, 'VND', '₫', 'used', 'x', 'Hồ Chí Minh', '[]',
             (SELECT id FROM "Category" WHERE slug = 'electronics'), 'phones-tablets', 'sell', '{shop}', true, '{status}',
             CASE WHEN '{status}' = 'sold' THEN now() END, now())"#
    )
}

const CLEAR: [&str; 16] = [
    r#"DELETE FROM "Report" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "TrustEvent" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "EnforcementAction" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM identity_verifications WHERE id LIKE 'own-%'"#,
    "DELETE FROM visa_applications WHERE user_id::text LIKE '00000000-0000-4000-8000-0000000000b_'",
    "DELETE FROM auth.users WHERE id::text LIKE '00000000-0000-4000-8000-0000000000b_'",
    r#"DELETE FROM "TeacherDraft" WHERE "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "ForumUserBlock" WHERE "blockedProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
    r#"DELETE FROM "Review" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Notification" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "SavedListing" WHERE "listingId" LIKE 'own-%'"#,
    r#"DELETE FROM "Conversation" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Listing" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Handle" WHERE handle LIKE 'own-%'"#,
    r#"DELETE FROM "Seller" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Profile" WHERE email LIKE '%@own.example.test'"#,
];

async fn run(statements: impl IntoIterator<Item = String>) {
    let mut db = common::owner().await;
    for sql in statements {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

async fn seed() {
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

/// What is private to everybody, the person included.
const NEVER: [&str; 3] = ["-secret-", "never shown", "never-shown"];

/// Both people's answers to all addresses.
async fn all(line: &mut Line, alpha: &str, beta: &str) -> Vec<Answer> {
    let mut all = Vec::new();
    for path in PATHS {
        for by in [By::App(alpha), By::Browser(beta)] {
            let mut answer = line.get(path, by).await;
            answer.head.clear();
            all.push(answer);
        }
    }
    all
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_person_reads_their_own_and_nobody_elses() {
    seed().await;
    let stand = Stand::start().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let service = server(&stand);
    tokio::spawn(async move { axum::serve(listener, service).await });
    let connect = async || Line(TcpStream::connect(address).await.expect("connect"));

    let mut line = connect().await;
    let (alpha, beta) = (stand.sign_in(ALPHA), stand.sign_in(BETA));
    let guests = guests(&mut line).await;
    everybody_on_one_line(&mut line, &alpha, &beta, &guests).await;
    many_at_once(&connect, &alpha, &beta).await;
    refused(&stand, &mut line, &guests).await;
    a_session_ends(&stand, &mut line, &guests).await;
    what_is_answered(&stand, &mut line, &alpha).await;
    one_question_for_many(&stand, &mut line).await;
    each_right_is_needed(&mut line, &alpha, &beta).await;
    what_the_login_itself_may_ask().await;
    run(CLEAR.map(str::to_owned)).await;
}

/// What nobody gets, address by address.
async fn guests(line: &mut Line) -> Vec<Answer> {
    let refusal = (401, r#"{"error":"auth_required"}"#);
    let expected = [
        (200, r#"{"user":null}"#),
        (401, r#"{"dashboard":null}"#),
        (401, r#"{"dashboard":null}"#),
        refusal,
        refusal,
        (200, r#"{"unread":0}"#),
        refusal,
    ];
    let mut guests = Vec::new();
    for (path, (status, body)) in PATHS.into_iter().zip(expected) {
        let answer = line.get(path, By::Nobody).await;
        assert_eq!(
            (answer.status, answer.body.as_str()),
            (status, body),
            "{path}"
        );
        kept_by_nobody(path, &answer);
        guests.push(answer);
    }
    guests
}

/// No cache on the way may keep it, and nothing lets a browser ask "is it still the same".
fn kept_by_nobody(path: &str, answer: &Answer) {
    assert_eq!(
        answer.header("cache-control"),
        ["private, no-store"],
        "{path}"
    );
    for name in [
        "etag",
        "last-modified",
        "expires",
        "age",
        "cdn-cache-control",
    ] {
        assert!(answer.header(name).is_empty(), "{path}: {name}");
    }
}

/// Nothing of the answer of a guest; the own mark where the answer has words; never the other's.
fn is_of(path: &str, answer: &Answer, mine: &str, other: &str) {
    assert_eq!(answer.status, 200, "{path}: {}", answer.body);
    kept_by_nobody(path, answer);
    let words = !path.ends_with("/unread");
    assert!(
        !words || answer.body.contains(mine),
        "{path}: {}",
        answer.body
    );
    assert!(!answer.body.contains(other), "{path}: {}", answer.body);
    for never in NEVER {
        assert!(
            !answer.body.contains(never),
            "{path} shows {never}: {}",
            answer.body
        );
    }
    if path.ends_with("/unread") {
        let waiting = if mine == "alphamark" { 3 } else { 5 };
        assert_eq!(answer.body, format!(r#"{{"unread":{waiting}}}"#));
    }
}

async fn everybody_on_one_line(line: &mut Line, alpha: &str, beta: &str, guests: &[Answer]) {
    for (path, guest) in PATHS.into_iter().zip(guests) {
        let mut seen: [Option<String>; 2] = [None, None];
        for (by, who) in [
            (By::App(alpha), 0),
            (By::Browser(beta), 1),
            (By::Nobody, 2),
            (By::Browser(alpha), 0),
            (By::Pieces(beta), 1),
            (By::Nobody, 2),
            (By::Pieces(alpha), 0),
            (By::App(beta), 1),
        ] {
            let answer = line.get(path, by).await;
            match who {
                0 => is_of(path, &answer, "alphamark", "betamark"),
                1 => is_of(path, &answer, "betamark", "alphamark"),
                _ => assert_eq!(answer.body, guest.body, "{path}"),
            }
            if let Some(before) = seen.get_mut(who) {
                let before = before.get_or_insert_with(|| answer.body.clone());
                assert_eq!(*before, answer.body, "{path} by {by:?}");
            }
        }
    }
    // All asked before the first answer is read: they come back in the order of the questions.
    for path in PATHS {
        for by in [By::App(alpha), By::App(beta), By::Nobody] {
            line.send("GET", path, by).await;
        }
    }
    for (path, guest) in PATHS.into_iter().zip(guests) {
        is_of(path, &line.answer(true).await, "alphamark", "betamark");
        is_of(path, &line.answer(true).await, "betamark", "alphamark");
        assert_eq!(line.answer(true).await.body, guest.body, "{path}");
    }
}

async fn many_at_once(connect: &impl AsyncFn() -> Line, alpha: &str, beta: &str) {
    let mut running = tokio::task::JoinSet::new();
    for n in 0..6_usize {
        let mut line = connect().await;
        let (alpha, beta) = (alpha.to_owned(), beta.to_owned());
        running.spawn(async move {
            for turn in 0..PATHS.len() * 4 {
                let path = PATHS[(n + turn) % PATHS.len()];
                if (n + turn / 2) % 2 == 0 {
                    let answer = line.get(path, By::Browser(&alpha)).await;
                    is_of(path, &answer, "alphamark", "betamark");
                } else {
                    let answer = line.get(path, By::App(&beta)).await;
                    is_of(path, &answer, "betamark", "alphamark");
                }
            }
        });
    }
    while let Some(done) = running.join_next().await {
        done.expect("one of the visitors");
    }
}

/// Every session that is none gets what a guest gets.
async fn refused(stand: &Stand, line: &mut Line, guests: &[Answer]) {
    let ended = stand.signed(&stand.key, ALPHA, -10);
    let foreign = stand.signed(&new_key(), ALPHA, 3600);
    let unknown = stand.signed(&stand.key, ALPHA, 3600);
    let good = stand.sign_in(ALPHA);
    let (text, signature) = good.rsplit_once('.').expect("parts");
    let (head, _) = text.split_once('.').expect("parts");
    let claims = json!({ "sub": BETA, "exp": now() + 3600 });
    let changed = format!(
        "{head}.{}.{signature}",
        encode_url(claims.to_string().as_bytes())
    );
    let unsigned = json!({ "alg": "none" }).to_string();
    let unsigned = format!(
        "{}.{}.",
        encode_url(unsigned.as_bytes()),
        encode_url(claims.to_string().as_bytes())
    );
    for (token, why) in [
        (ended.as_str(), "it has run out"),
        (&foreign, "signed by somebody else"),
        (&unknown, "signed out"),
        (&changed, "another person in a signed token"),
        (&unsigned, "not signed"),
        ("abc", "no token"),
    ] {
        for (path, guest) in PATHS.into_iter().zip(guests) {
            for by in [By::App(token), By::Pieces(token)] {
                // A browser's session that has run out is Next's to refresh, and this Next knows nobody by it.
                let answer = line.get(path, by).await;
                assert_eq!(
                    (answer.status, &answer.body),
                    (guest.status, &guest.body),
                    "{path}: {why}, {by:?}"
                );
                kept_by_nobody(path, &answer);
            }
        }
    }
}

/// The account's own pages ask the auth server each time; the others remember its yes for a while.
const REMEMBERS: [&str; 4] = [
    "/api/notifications",
    "/api/conversations",
    "/api/conversations/unread",
    "/api/saved-listings",
];

/// Signed in, shown to Next, answered; then the session ends. Once this service has heard of it every request is a guest's, and the other
/// person's session goes on.
async fn a_session_ends(stand: &Stand, line: &mut Line, guests: &[Answer]) {
    let staying = stand.sign_in(BETA);
    for by_app in [true, false] {
        for (path, guest) in PATHS.into_iter().zip(guests) {
            let token = stand.sign_in(ALPHA);
            let by = if by_app {
                By::App(token.as_str())
            } else {
                By::Browser(token.as_str())
            };
            is_of(path, &line.get(path, by).await, "alphamark", "betamark");
            stand.sign_out(&token);
            if REMEMBERS.contains(&path) {
                is_of(path, &line.get(path, by).await, "alphamark", "betamark");
                assert_eq!(line.get("/api/me", by).await.body, guests[0].body);
            }
            let answer = line.get(path, by).await;
            assert_eq!(
                (answer.status, &answer.body),
                (guest.status, &guest.body),
                "{path} {by:?}"
            );
            is_of(
                path,
                &line.get(path, By::App(&staying)).await,
                "betamark",
                "alphamark",
            );
        }
    }
}

async fn what_is_answered(stand: &Stand, line: &mut Line, alpha: &str) {
    for path in PATHS {
        line.send("HEAD", path, By::App(alpha)).await;
        let head = line.answer(false).await;
        assert_eq!((head.status, head.body.as_str()), (200, ""), "HEAD {path}");
        kept_by_nobody(path, &head);
    }
    // What writes at these addresses is not here.
    for (method, path) in [("DELETE", PATHS[3]), ("POST", PATHS[4]), ("POST", PATHS[6])] {
        line.send(method, path, By::App(alpha)).await;
        let answer = line.answer(true).await;
        assert!(
            [403, 405].contains(&answer.status),
            "{method} {path}: {}",
            answer.status
        );
    }
    let at = |path: &str| PATHS.iter().position(|known| *known == path).expect("path");
    let me: Value = json_of(&line.get(PATHS[at("/api/me")], By::App(alpha)).await);
    assert_eq!(me["user"]["phone"], "alphamark-phone");
    // Left out, not refused, when it cannot be read.
    let shop = me["user"]["shopUrl"].as_str().unwrap_or_default();
    assert!(shop.contains("own-alphamark-shop"), "{me}");
    let full = json_of(&line.get("/api/dashboard", By::App(alpha)).await);
    let full = &full["dashboard"];
    assert_eq!(full["enforcement"]["state"], "throttled");
    assert_eq!(
        full["enforcement"]["openReports"][0]["id"],
        "own-alphamark-open"
    );
    assert_eq!(
        (&full["hasVisa"], &full["hasTeacher"]),
        (&json!(true), &json!(false))
    );
    // A failure leaves these two out and logs it.
    for part in ["teacherDraft", "trustProgress"] {
        assert!(full[part].is_object(), "{part}: {}", full[part]);
    }
    let inbox = json_of(&line.get("/api/conversations", By::App(alpha)).await);
    let threads = inbox["conversations"].as_array().expect("threads");
    let mut ids: Vec<&str> = threads.iter().filter_map(|t| t["id"].as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["own-alphamark-buys", "own-alphamark-sells"]);
    let saved = line.get("/api/saved-listings", By::App(alpha)).await;
    assert!(saved.body.contains("own-alphamark-saved"), "{}", saved.body);

    // An operator is one by the auth server's word.
    let staff = stand.sign_in(STAFF);
    let summary = json_of(&line.get(PATHS[1], By::Browser(&staff)).await);
    assert_eq!(summary["dashboard"]["isAdmin"], json!(true));

    // Nobody may be signed out because the auth server is away: the account's own page says 503, the reads by the token's word go on.
    stand.known.down.store(true, Ordering::Relaxed);
    let away = line.get("/api/dashboard", By::App(alpha)).await;
    assert_eq!(away.status, 503, "{}", away.body);
    let bell = line.get("/api/notifications", By::App(alpha)).await;
    is_of("/api/notifications", &bell, "alphamark", "betamark");
    stand.known.down.store(false, Ordering::Relaxed);

    // Somebody's first visit: Next makes the account, and the same request answers with it.
    let new = stand.sign_in(NEW);
    let me = json_of(&line.get("/api/me", By::App(&new)).await);
    assert_eq!(
        (&me["user"]["id"], &me["user"]["displayName"]),
        (&json!(NEW), &json!("Newcomer"))
    );

    // This login writes nothing: that somebody was here is told to Next, which writes it.
    run([format!(
        r#"UPDATE "Profile" SET "lastSeenAt" = now() - interval '1 hour' WHERE id = '{BETA}'"#
    )])
    .await;
    let beta = stand.sign_in(BETA);
    let shown = || stand.known.shown_to_next.load(Ordering::Relaxed);
    let before = shown();
    for _ in 0..3 {
        line.get("/api/me", By::App(&beta)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(shown(), before + 1, "once in five minutes");
    let mut owner = common::owner().await;
    let still: bool = sqlx::query_scalar(AssertSqlSafe(format!(
        r#"SELECT "lastSeenAt" < now() - interval '50 minutes' FROM "Profile" WHERE id = '{BETA}'"#
    )))
    .fetch_one(&mut owner)
    .await
    .expect("seen");
    assert!(still, "written here");
}

/// A page asks several of these at once and again and again: the auth server hears of the session once.
async fn one_question_for_many(stand: &Stand, line: &mut Line) {
    for by_app in [true, false] {
        let token = stand.sign_in(ALPHA);
        let by = if by_app {
            By::App(token.as_str())
        } else {
            By::Browser(token.as_str())
        };
        let asked = || stand.known.asked_who.load(Ordering::Relaxed);
        let before = asked();
        for _ in 0..5 {
            for path in REMEMBERS {
                is_of(path, &line.get(path, by).await, "alphamark", "betamark");
            }
        }
        assert_eq!(asked(), before + 1);
    }
}

/// The functions asked past the service, with its own login.
async fn what_the_login_itself_may_ask() {
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let account = async |who: &str, session: Option<String>| -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM public.own_account($1::text::uuid, $2::text::uuid)",
        )
        .bind(who.to_owned())
        .bind(session)
        .fetch_one(&db)
        .await
        .expect("account")
    };
    assert_eq!(account(ALPHA, Some(session_id(ALPHA, 1))).await, 1);
    // Another person's session, one that is not there, none.
    for session in [
        Some(session_id(BETA, 1)),
        Some(session_id(ALPHA, 999)),
        None,
    ] {
        assert_eq!(account(ALPHA, session.clone()).await, 0, "{session:?}");
    }
    for (closed, why) in [
        ("SELECT count(*) FROM auth.sessions", "the sessions"),
        (r#"SELECT count(phone) FROM "Profile""#, "the numbers"),
        (r#"SELECT count(data) FROM "TeacherDraft""#, "the drafts"),
        ("SELECT public.draft_veil('1')", "a helper"),
    ] {
        let refused = sqlx::query(closed).execute(&db).await.expect_err(why);
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("42501"), "{why}");
    }
    // Nobody's words come out with a draft.
    let draft: String =
        sqlx::query_scalar("SELECT answers FROM public.own_teacher_draft($1::text::uuid)")
            .bind(ALPHA)
            .fetch_one(&db)
            .await
            .expect("draft");
    assert_eq!(draft, r#"{"fullName": "xxxxxxxxx-xxxxxx-xxxxx"}"#);
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).unwrap_or_else(|_| panic!("{answer:?}"))
}

/// Without any one right that only these reads need, an answer is another one: none was given for nothing.
async fn each_right_is_needed(line: &mut Line, alpha: &str, beta: &str) {
    let mut owner = common::owner().await;
    let whole = all(line, alpha, beta).await;
    assert_eq!(
        whole,
        all(line, alpha, beta).await,
        "the answers do not hold still"
    );
    let mut rights: Vec<String> = [
        "own_account(uuid, uuid)",
        "trust_basis_of(uuid)",
        "own_shop(uuid)",
        "own_notices(uuid, text[])",
        "own_unread_notices(uuid, text[])",
        "own_inbox(uuid, text[], text[], boolean, text[])",
        "own_unread_messages(uuid, text[], text[], text[], boolean)",
        "people_blocked_by(uuid)",
        "people_with_address(uuid[], text[])",
        "own_threads_with(uuid, uuid[])",
        "own_saved_listings(uuid, text[], text[], text[], bigint)",
        "own_teacher_draft(uuid)",
        "has_teacher_profile(uuid)",
        "has_visa_application(uuid)",
        "own_standing_action(uuid, text[])",
        "reports_to_answer(uuid)",
        "trust_ledger_of(uuid)",
        "charged_reports_of(uuid)",
        "accepted_offers_of(text, timestamp)",
        "sales_of(text, timestamp)",
        "reviews_of_sales(text)",
        "threads_begun_with(text, timestamp)",
        "standing_of(uuid[])",
        "identity_decisions_of(uuid[])",
    ]
    .map(|name| format!("EXECUTE ON FUNCTION public.{name}"))
    .into();
    for (table, columns) in [
        ("Seller", "responseMetricAt bannerUrl bannerMobileUrl"),
        ("Handle", "handle sellerId profileId"),
    ] {
        let columns = columns.split(' ');
        rights.extend(columns.map(|column| format!(r#"SELECT ("{column}") ON "{table}""#)));
    }
    for right in rights {
        let taken = format!("REVOKE {right} FROM eno_rust");
        owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
        let without = all(line, alpha, beta).await;
        let back = format!("GRANT {right} TO eno_rust");
        owner.execute(AssertSqlSafe(back)).await.expect("grant");
        assert_ne!(whole, without, "{right} is not needed");
    }
    assert_eq!(
        whole,
        all(line, alpha, beta).await,
        "the rights did not come back"
    );
}

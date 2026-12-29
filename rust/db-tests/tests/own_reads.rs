//! What a signed-in person reads about themselves, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server on a real connection. The auth server and Next are stand-ins that know who is
//! signed in; the tokens are signed.
//!
//! Every string of a person carries that person's mark, so an answer with a mark of somebody else is a mix-up.

mod common;
mod signed_in;

use std::{sync::atomic::Ordering, time::Duration};

use eno_db::{Db, DbConfig};
use js_compat::base64::encode_url;
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Executor};
use tokio::net::{TcpListener, TcpStream};

const PATHS: [&str; 7] = [
    "/api/me",
    "/api/dashboard?view=summary",
    "/api/dashboard",
    "/api/notifications",
    "/api/conversations",
    "/api/conversations/unread",
    "/api/saved-listings",
];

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
    // Without a body it begins no chat (own_threads.rs has the rest).
    line.send("POST", "/api/conversations", By::App(alpha))
        .await;
    let answer = line.answer(true).await;
    assert!([400, 403].contains(&answer.status), "{}", answer.status);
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

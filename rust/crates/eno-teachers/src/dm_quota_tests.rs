//! What the TypeScript answered (`oracle/pure.ts`, `oracle/db.ts`) against `dm_quota.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::dm_quota::teachers_2_db::{Tables, recording, tables, uid};
use axum::body::to_bytes;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::timeout;

fn ms(value: &Value) -> DbTime {
    DbTime::from_millis(value.as_i64().unwrap()).unwrap()
}

fn secret(env: &Value) -> PoolSecret {
    let env = env.as_object().unwrap().iter();
    PoolSecret::new(&Config::new(env.map(|(name, value)| {
        (name.clone(), value.as_str().unwrap().to_owned())
    })))
}

fn pepper() -> PoolSecret {
    secret(&json!({ "IDENTITY_HASH_PEPPER": "test-pepper" }))
}

fn flat(s: &Standing) -> Value {
    json!([
        s.info.tier,
        s.used,
        s.remaining,
        s.reset_at,
        s.reason,
        s.has_thread(),
        s.thread_id
    ])
}

fn rung(t: &TierInfo) -> Value {
    json!([
        t.tier,
        t.limit,
        t.next,
        t.next_limit,
        t.needs_phone,
        t.pooled
    ])
}

fn rung_of(v: &Value) -> TierInfo {
    TierInfo {
        tier: serde_json::from_value(v[0].clone()).unwrap(),
        limit: v[1].as_i64().unwrap(),
        next: serde_json::from_value(v[2].clone()).unwrap(),
        next_limit: v[3].as_i64(),
        needs_phone: v[4].as_bool().unwrap(),
        pooled: v[5].as_bool().unwrap(),
    }
}

fn reason(v: &Value) -> Option<DmReason> {
    match v.as_str()? {
        "limit" => Some(DmReason::Limit),
        "pool" => Some(DmReason::Pool),
        "phone" => Some(DmReason::Phone),
        _ => Some(DmReason::Revoked),
    }
}

#[tokio::test]
async fn days_keys_and_refusals_as_the_typescript_has_them() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-2-quota.jsonl");
    let mut seen = [0; 4];
    for case in recording("quota", fixture) {
        if let Some(key) = case["key"].as_str() {
            let day = case["day"].as_str().unwrap();
            let got = pool_key_for(&secret(&case["env"]), case["ip"].as_str(), day);
            assert_eq!(got, key, "{case}");
            seen[0] += 1;
        } else if case.get("window").is_some() {
            let got = vn_day_window(ms(&case["window"]));
            let want = DayWindow {
                day: case["day"].as_str().unwrap().to_owned(),
                start: ms(&case["start"]),
                reset_at: ms(&case["reset"]),
            };
            assert_eq!(got, want, "{case}");
            seen[1] += 1;
        } else if let Some(s) = case.get("standing") {
            let got = revoked_standing(ms(&case["revoked"]));
            let want = json!([
                s["tier"],
                s["used"],
                s["remaining"],
                s["resetAt"],
                s["reason"],
                s["hasThread"],
                null
            ]);
            assert_eq!(flat(&got), want);
            seen[2] += 1;
        } else if let Some(s) = case.get("refusal") {
            let standing = Standing {
                info: rung_of(&json!([
                    s["tier"],
                    s["limit"],
                    s["next"],
                    s["nextLimit"],
                    false,
                    false
                ])),
                used: s["used"].as_i64().unwrap(),
                remaining: s["remaining"].as_i64().unwrap(),
                reset_at: ms(&case["reset"]),
                reason: reason(&s["reason"]),
                thread_id: None,
            };
            let answer = teacher_dm_refusal(&standing, ms(&case["now"]));
            assert_eq!(json!(answer.status().as_u16()), case["status"]);
            let header = |name| answer.headers().get(name).map(|v| v.to_str().unwrap());
            // The recording sorts them by name; how the content type is spelled is Next's and tested in eno-guard.
            assert_eq!(header("cache-control"), case["headers"][0].as_str());
            assert_eq!(header("retry-after"), case["headers"][2].as_str());
            let body = to_bytes(answer.into_body(), 9999).await.unwrap();
            assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
            seen[3] += 1;
        }
    }
    assert!(
        seen[0] > 80 && seen[1] > 40 && seen[2] > 0 && seen[3] > 30,
        "{seen:?}"
    );
}

#[test]
fn a_secret_never_reaches_a_log() {
    assert_eq!(format!("{:?}", pepper()), "PoolSecret");
}

fn ladder() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-2-ladder.json"
    ))
    .unwrap()
}

fn status(name: &Value) -> VerificationStatus {
    match name.as_str().unwrap() {
        "unverified" => VerificationStatus::Unverified,
        "pending" => VerificationStatus::Pending,
        "verified" => VerificationStatus::Verified,
        "rejected" => VerificationStatus::Rejected,
        "expired" => VerificationStatus::Expired,
        _ => VerificationStatus::Revoked,
    }
}

/// Every rung whose shop is not looked at, with the phone switch off and on.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rungs_without_a_shop() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["ladder"]).await;
    let mut seen = 0;
    for (case, otp) in rungs(&recorded) {
        let what = case[1].as_str().unwrap();
        if case[2] == "verified" && what.contains(", ") {
            continue;
        }
        let person: Uuid = serde_json::from_value(case[0].clone()).unwrap();
        for (phone_otp, want) in [(false, &case[3]), (true, otp)] {
            let got = tier_with(&t.db, person, status(&case[2]), phone_otp).await;
            assert_eq!(rung(&got.unwrap()), *want, "{what} {phone_otp}");
        }
        seen += 1;
    }
    assert!(seen > 75, "{seen}");
}

fn rungs(recorded: &Value) -> impl Iterator<Item = (&Value, &Value)> {
    let cases = recorded["rungs"].as_array().unwrap();
    cases.iter().zip(recorded["otp"].as_array().unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_rung_from_the_rows() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["ladder"]).await;
    let now = ms(&recorded["now"]);
    for (case, otp) in rungs(&recorded) {
        let person: Uuid = serde_json::from_value(case[0].clone()).unwrap();
        let got = teacher_dm_tier(&t.db, person, now).await.unwrap();
        assert_eq!(rung(&got), case[3], "{case}");
        let got = tier_with(&t.db, person, status(&case[2]), true).await;
        assert_eq!(rung(&got.unwrap()), *otp, "{case} with the phone switch");
    }

    fill_standing(&mut t, &recorded).await;
    for case in recorded["stands"].as_array().unwrap() {
        let keys = pepper();
        let got = teacher_dm_standing(
            &t.db,
            &keys,
            uid(case[0].as_i64().unwrap()),
            case[1].as_str(),
            case[2].as_str(),
            now,
        );
        assert_eq!(flat(&got.await.unwrap()), case[4], "{case}");
    }
    t.fill(&recorded["empty"], &recorded["opening"]).await;
    for case in recorded["opens"].as_array().unwrap() {
        let got = open_teacher_thread(&t.db, &pepper(), wish(case)).await;
        assert_eq!(outcome(&got.unwrap()), case[4], "{case}");
    }
    let left = recorded["LEFT"].clone();
    let conversations = t.rows(&left["conversations"]).await;
    assert_eq!(conversations, recorded["opened"]["conversations"]);
}

async fn fill_standing(t: &mut Tables, recorded: &Value) {
    t.fill(&recorded["empty"], &recorded["standing"]).await;
    let day = vn_day_window(ms(&recorded["now"])).day;
    for pool in recorded["poolRows"].as_array().unwrap() {
        if !pool[1].is_null() {
            let key = pool_key_for(&pepper(), pool[0].as_str(), &day);
            t.db.kv().set(&key, &pool[1], None).await.unwrap();
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn standings_from_equal_rows() {
    let recorded = ladder();
    let mut t = tables().await;
    fill_standing(&mut t, &recorded).await;
    let mut seen = 0;
    for case in recorded["stands"].as_array().unwrap() {
        let tier = rung_of(&case[3]);
        let keys = pepper();
        let got = standing_with(
            &t.db,
            &keys,
            uid(case[0].as_i64().unwrap()),
            case[1].as_str(),
            case[2].as_str(),
            ms(&recorded["now"]),
            async { Ok(tier) },
        );
        assert_eq!(flat(&got.await.unwrap()), case[4], "{case}");
        seen += 1;
    }
    assert!(seen > 90, "{seen}");
}

fn wish(case: &Value) -> OpenThread {
    let buyer = case[0].as_i64().unwrap();
    OpenThread {
        profile: uid(buyer),
        listing_id: case[1].as_str().unwrap().to_owned(),
        seller_id: "seller".to_owned(),
        seller_profile: (buyer == 2).then(|| uid(12)),
        ip: case[2].as_str().map(str::to_owned),
    }
}

fn outcome(opened: &Opened) -> Value {
    match opened {
        Opened::Existing(_) => json!(["existing"]),
        Opened::Created(_) => json!(["created"]),
        Opened::Refused(s) => {
            json!(["refused", s.info.tier, s.used, s.remaining, s.reason])
        }
    }
}

fn tier_named(name: &str) -> TierInfo {
    match name {
        "identity" => rung_of(&json!([
            "identity",
            10,
            "switch_to_business",
            30,
            false,
            false
        ])),
        "revoked" => REVOKED,
        _ => rung_of(&json!([
            "unverified",
            3,
            "verify_identity",
            10,
            false,
            true
        ])),
    }
}

async fn open(t: &Tables, case: &Value, tier: &str) -> Result<Opened, DbError> {
    let tier = tier_named(tier);
    open_with(&t.db, &pepper(), wish(case), tier, DbTime::now).await
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn threads_open_as_in_the_typescript() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["opening"]).await;
    let mut first = None;
    for case in recorded["opens"].as_array().unwrap() {
        let got = open(&t, case, case[3].as_str().unwrap()).await.unwrap();
        assert_eq!(outcome(&got), case[4], "{case}");
        match (got, &first) {
            (Opened::Created(id), None) => first = Some(id),
            // The second case asks for the first one's thread.
            (Opened::Existing(id), Some(made)) if case[1] == "l1" => assert_eq!(id, *made),
            _ => {}
        }
    }
    for what in ["conversations", "pools"] {
        let left = t.rows(&recorded["LEFT"][what]).await;
        assert_eq!(left, recorded["opened"][what], "{what}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn many_taps_at_once_never_pass_a_limit() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["opening"]).await;
    let taps = |buyer: i64, listings: &[&str], ip: &str| -> Vec<Value> {
        let cases = listings.iter().map(|l| json!([buyer, l, ip]));
        cases.collect()
    };
    async fn all(t: &Tables, cases: &[Value]) -> Vec<Opened> {
        let cases: Vec<_> = cases.iter().map(|case| open(t, case, "")).collect();
        let done = futures_util::future::join_all(cases).await;
        done.into_iter().map(Result::unwrap).collect()
    }
    let made = |opened: &[Opened]| {
        let made = opened.iter().filter(|o| matches!(o, Opened::Created(_)));
        made.count()
    };
    let five = all(&t, &taps(1, &["l1", "l2", "l3", "l4", "l5"], "a")).await;
    assert_eq!(made(&five), 3);
    // Two accounts more on that connection: three places are left in its pool.
    let mut both = taps(2, &["l1", "l2", "l3"], "a");
    both.extend(taps(3, &["l1", "l2", "l3"], "a"));
    assert_eq!(made(&all(&t, &both).await), 3);
    let double = all(&t, &taps(4, &["l1", "l1"], "b")).await;
    assert_eq!(made(&double), 1);
    let id = |o: &Opened| match o {
        Opened::Created(id) | Opened::Existing(id) => id.clone(),
        Opened::Refused(_) => String::new(),
    };
    assert_eq!(id(&double[0]), id(&double[1]));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn what_changes_while_an_open_waits() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["opening"]).await;

    // Revoked after the rung was read (account 6 has the row).
    let got = open(&t, &json!([6, "l1", "a"]), "").await.unwrap();
    assert_eq!(
        outcome(&got),
        json!(["refused", "revoked", 0, 0, "revoked"])
    );
    // Even then a thread that is there is given back.
    t.run(&format!(r#"INSERT INTO "Conversation" ("id", "listingId", "buyerProfileId", "sellerId") VALUES ('old', 'l1', '{}', 'seller')"#, uid(6))).await;
    let got = open(&t, &json!([6, "l1", "a"]), "revoked").await.unwrap();
    assert_eq!(got, Opened::Existing("old".to_owned()));

    // The day is read under the lock, never before it.
    let locked = Arc::new(AtomicBool::new(false));
    sqlx::query("SELECT pg_advisory_lock(hashtext('teacher-dm:' || $1::text))")
        .bind(uid(1))
        .execute(&mut t.admin)
        .await
        .unwrap();
    let clock = {
        let free = Arc::clone(&locked);
        let days = [
            ms(&json!(1_791_910_799_999_i64)),
            ms(&json!(1_791_910_800_000_i64)),
        ];
        move || days[usize::from(free.load(Ordering::SeqCst))]
    };
    let (db, keys) = (t.db.clone(), pepper());
    let wish = wish(&json!([1, "l1", "a"]));
    let waiting =
        tokio::spawn(async move { open_with(&db, &keys, wish, tier_named(""), clock).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished());
    locked.store(true, Ordering::SeqCst);
    t.run("SELECT pg_advisory_unlock_all()").await;
    assert!(matches!(
        waiting.await.unwrap().unwrap(),
        Opened::Created(_)
    ));
    let tomorrow = pool_key_for(&pepper(), Some("a"), "2026-10-14");
    assert_eq!(t.db.kv().get::<i64>(&tomorrow).await.unwrap(), Some(1));

    // The pool's lock comes from the same words in both apps.
    let key = pool_key_for(&pepper(), Some("a"), &vn_day_window(DbTime::now()).day);
    sqlx::query("SELECT pg_advisory_lock(hashtext($1))")
        .bind(&key)
        .execute(&mut t.admin)
        .await
        .unwrap();
    let case = json!([2, "l1", "a"]);
    let waiting = timeout(Duration::from_millis(300), open(&t, &case, "")).await;
    assert!(waiting.is_err());
    // An unpooled account does not ask for it.
    let case = json!([5, "l1", "a"]);
    let free = timeout(Duration::from_secs(5), open(&t, &case, "identity"));
    assert!(matches!(free.await.unwrap().unwrap(), Opened::Created(_)));
    t.run("SELECT pg_advisory_unlock_all()").await;
}

/// A thread made without the lock.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_unique_key_decides_between_two_makers() {
    let recorded = ladder();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["opening"]).await;
    t.run("BEGIN").await;
    t.run(&format!(r#"INSERT INTO "Conversation" ("id", "listingId", "buyerProfileId", "sellerId") VALUES ('won', 'l1', '{}', 'seller')"#, uid(1))).await;
    let (db, keys, case) = (t.db.clone(), pepper(), json!([1, "l1", "a"]));
    let waiting = tokio::spawn(async move {
        open_with(&db, &keys, wish(&case), tier_named(""), DbTime::now).await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    t.run("COMMIT").await;
    assert_eq!(
        waiting.await.unwrap().unwrap(),
        Opened::Existing("won".to_owned())
    );
    let key = pool_key_for(&pepper(), Some("a"), &vn_day_window(DbTime::now()).day);
    assert_eq!(t.db.kv().get::<i64>(&key).await.unwrap(), None);

    // Refused, and nobody made it: the error itself.
    t.run("CREATE FUNCTION no_thread() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE unique_violation; END $$").await;
    t.run(r#"CREATE TRIGGER no_thread BEFORE INSERT ON "Conversation" FOR EACH ROW EXECUTE FUNCTION no_thread()"#).await;
    let got = open(&t, &json!([2, "l1", "a"]), "").await;
    t.run(r#"DROP TRIGGER no_thread ON "Conversation""#).await;
    t.run("DROP FUNCTION no_thread()").await;
    assert_eq!(got.unwrap_err().kind(), DbErrorKind::UniqueViolation);
}

fn guard(repeat_of: Option<&str>) -> TeacherGuard {
    TeacherGuard {
        buyer: uid(1),
        teacher: uid(2),
        repeat_of: repeat_of.map(str::to_owned),
    }
}

/// `send_to_teacher_guarded` around a transaction that writes one message.
async fn send(
    db: &Db,
    convo: &str,
    guard: Option<TeacherGuard>,
    write: Option<&'static str>,
) -> Result<(), GuardRefusal> {
    let thread = TeacherThread {
        conversation_id: convo.to_owned(),
        guard,
    };
    let sent = send_to_teacher_guarded(thread, |thread| {
        db.transaction(move |tx| {
            Box::pin(async move {
                thread.hold(tx).await?;
                if let Some(text) = write {
                    let sql = r#"INSERT INTO "Message" ("id", "conversationId", "senderProfileId", "body", "createdAt") VALUES ($1, $2, $3, $4, clock_timestamp() AT TIME ZONE 'UTC')"#;
                    sqlx::query(sql)
                        .bind(cuid())
                        .bind(&thread.conversation_id)
                        .bind(uid(1))
                        .bind(text)
                        .execute(&mut **tx)
                        .await
                        .map_err(DbError::from)?;
                }
                Ok(())
            })
        })
    });
    sent.await.unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_messages_until_an_answer() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-2-talk.json"
    ))
    .unwrap();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["talk"]).await;
    let word = |got: Result<(), GuardRefusal>| match got {
        Ok(()) => Value::Null,
        Err(GuardRefusal::Cap) => json!("cap"),
        Err(GuardRefusal::Repeat) => json!("repeat"),
    };
    for case in recorded["said"].as_array().unwrap() {
        let convo = case[0].as_str().unwrap();
        let teacher: Option<Uuid> = serde_json::from_value(case[1].clone()).unwrap();
        let mut openers = Vec::new();
        for text in [Some("hi"), Some(""), Some("hello"), None] {
            let got = opener_against(&t.db, convo, uid(1), teacher, text);
            let got = got.await.unwrap();
            openers.push([got.empty, got.repeat]);
        }
        assert_eq!(json!(openers), case[2], "{case}");
        let may = may_write_to_teacher(&t.db, convo, uid(1), teacher).await;
        assert_eq!(json!(may.unwrap()), case[3], "{case}");
        if teacher.is_some() {
            let mut guards = Vec::new();
            for text in [None, Some("hi"), Some("")] {
                guards.push(word(send(&t.db, convo, Some(guard(text)), None).await));
            }
            assert_eq!(json!(guards), case[4], "{case}");
        }
    }

    // Many at once into an empty thread: two land. A double tap of an opener: one.
    let shared = t.db.clone();
    let ten = |convo: &'static str, repeat_of: Option<&'static str>, n: usize| {
        let db = shared.clone();
        async move {
            let sends = (0..n).map(|_| send(&db, convo, Some(guard(repeat_of)), Some("hey")));
            futures_util::future::join_all(sends).await
        }
    };
    t.run(r#"DELETE FROM "Message""#).await;
    let sent = ten("m1", None, 10).await;
    assert_eq!(sent.iter().filter(|s| s.is_ok()).count(), 2);
    assert_eq!(
        sent.iter()
            .filter(|s| **s == Err(GuardRefusal::Cap))
            .count(),
        8
    );
    let mut tapped = ten("m2", Some("hey"), 2).await;
    tapped.sort_by_key(Result::is_err);
    assert_eq!(tapped, [Ok(()), Err(GuardRefusal::Repeat)]);
    // Without a teacher behind it there is no rule, and none is asked.
    for _ in 0..4 {
        assert_eq!(send(&t.db, "m3", None, Some("hey")).await, Ok(()));
    }

    // The words of the lock are the TypeScript's.
    t.run("SELECT pg_advisory_lock(hashtext('teacher-unanswered:m4'))")
        .await;
    let waiting = send(&t.db, "m4", Some(guard(None)), None);
    assert!(timeout(Duration::from_millis(300), waiting).await.is_err());
    t.run("SELECT pg_advisory_unlock_all()").await;
}

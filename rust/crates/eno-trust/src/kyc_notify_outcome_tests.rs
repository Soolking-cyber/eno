//! What the TypeScript said on equal rows (`oracle/db.ts`) against `kyc_notify_outcome.rs` and `kyc_queue_where.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Mutex;

use eno_db::{DbConfig, RoleCheck, sqlx::AssertSqlSafe};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::kyc_queue_where::KYC_QUEUE_WHERE;

#[derive(Deserialize)]
struct Recorded {
    fill: Vec<String>,
    each: Vec<(String, Value)>,
    cases: Vec<Value>,
    queue: Vec<String>,
}

/// Answers for the mark as the TypeScript's did, and writes down the rest.
#[derive(Default)]
struct Recorder {
    /// `shown`, a reason, or `None` for a read that failed.
    state: Option<String>,
    /// The push never comes back.
    hangs: bool,
    asked: Mutex<Option<Value>>,
    pushed: Mutex<Option<(Uuid, PushInput)>>,
    mailed: Mutex<Option<MailMessage>>,
}

fn state(word: &str) -> MarkState {
    let reason = match word {
        "shown" => None,
        "unverified" => Some(MarkReason::Unverified),
        "pending" => Some(MarkReason::Pending),
        "expired" => Some(MarkReason::Expired),
        "revoked" => Some(MarkReason::Revoked),
        "no_name" => Some(MarkReason::NoName),
        "name_mismatch" => Some(MarkReason::NameMismatch),
        "no_profile" => Some(MarkReason::NoProfile),
        "hidden" => Some(MarkReason::Hidden),
        other => panic!("{other}"),
    };
    MarkState {
        shown: reason.is_none(),
        reason,
    }
}

impl Others for Recorder {
    async fn mark(&self, t: &MarkInput, now: DbTime) -> Result<MarkState, DbError> {
        assert!((DbTime::now().millis() - now.millis()).abs() < 5000);
        let withdrawn = t.identity_mark_withdrawn_at.map(|at| json!(at));
        *self.asked.lock().unwrap() = Some(json!([
            t.profile_id,
            t.full_name,
            t.identity_mark_on,
            withdrawn
        ]));
        match &self.state {
            Some(word) => Ok(state(word)),
            None => Err(sqlx::Error::PoolTimedOut.into()),
        }
    }

    async fn push(&self, profile: Uuid, push: PushInput) {
        *self.pushed.lock().unwrap() = Some((profile, push));
        if self.hangs {
            std::future::pending::<()>().await;
        }
    }

    async fn mail(&self, mail: &MailMessage) -> bool {
        *self.mailed.lock().unwrap() = Some(mail.clone());
        false
    }
}

fn plain(text: Option<PushText>) -> Option<String> {
    text.map(|text| match text {
        PushText::Plain(text) => text,
        PushText::Pair { .. } => panic!("two languages"),
    })
}

fn push_json(push: PushInput) -> Value {
    assert_eq!((push.badge, push.silent, push.ring), (None, None, None));
    json!({ "title": plain(Some(push.title)), "body": plain(push.body), "url": push.url, "tag": push.tag })
}

fn mail_json(mail: MailMessage) -> Value {
    assert!(mail.headers.is_empty() && mail.attachments.is_empty() && mail.from_name.is_none());
    let hash = Sha256::digest((mail.html + &mail.text.unwrap()).as_bytes());
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    json!({ "keys": ["to", "subject", "html", "text"], "to": mail.to, "subject": mail.subject, "sha": hex })
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn detail(ask: &Value) -> OutcomeDetail {
    OutcomeDetail {
        reason: text(&ask["reason"]),
        note: text(&ask["note"]),
        tier: if ask["tier"] == "A" { Tier::A } else { Tier::B },
    }
}

type Bell = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
    Option<String>,
);

/// `ADMIN_IDENTITY_1_DB="$(fleetdb area-admin-identity-1)"`: a throwaway database with the site's tables. It is emptied.
/// `ADMIN_IDENTITY_1_NOTICE` names the full recording, unpacked.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn says_what_the_typescript_says() {
    let url = std::env::var("ADMIN_IDENTITY_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let recorded = std::env::var("ADMIN_IDENTITY_1_NOTICE").map_or_else(
        |_| include_str!("../tests/fixtures/area-admin-identity-1-notice.json").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let recorded: Recorded = serde_json::from_str(&recorded).unwrap();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in recorded.fill {
        let sql = sqlx::query(AssertSqlSafe(sql));
        sql.execute(&mut admin).await.unwrap();
    }
    for (sql, rows) in recorded.each {
        let sql = sqlx::query(AssertSqlSafe(sql)).bind(rows.to_string());
        sql.execute(&mut admin).await.unwrap();
    }

    for case in &recorded.cases {
        let (ask, mark) = (&case["ask"], &case["mark"]);
        let profile: Uuid = ask["id"].as_str().unwrap().parse().unwrap();
        let outcome = match ask["outcome"].as_str().unwrap() {
            "approved" => IdentityOutcome::Approved,
            "rejected" => IdentityOutcome::Rejected,
            other => panic!("{other}"),
        };
        let others = Recorder {
            state: text(&mark[1]),
            ..Recorder::default()
        };
        let before = DbTime::now();
        let letters = ring(
            &others,
            &db,
            ask["app"].as_str(),
            profile,
            outcome,
            &detail(ask),
        )
        .await
        .unwrap();
        let bells: Vec<Bell> = sqlx::query_as(
            r#"SELECT type, title, body, "actorName", url, read, "conversationId", "listingId" FROM "Notification"
               WHERE "recipientId" = $1 AND length(id) = 25 AND "createdAt" BETWEEN $2 AND $3"#,
        )
        .bind(profile)
        .bind(before)
        .bind(DbTime::now())
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert!(bells.len() < 2, "{ask}");
        assert_eq!(json!(bells.first()), case["bell"], "{ask}");
        // The bell is there before anything is sent.
        assert!(others.pushed.lock().unwrap().is_none());
        deliver(&others, letters, PUSH_LIMIT).await;

        let asked = others.asked.into_inner().unwrap();
        assert_eq!(json!(asked), mark[0], "{ask}");
        let (to, push) = others.pushed.into_inner().unwrap().unwrap();
        assert_eq!((to, push_json(push)), (profile, case["push"].clone()));
        let mail = others.mailed.into_inner().unwrap().map(mail_json);
        assert_eq!(json!(mail), case["mail"], "{ask}");
    }
    println!("{} cases", recorded.cases.len());

    let queue = format!("SELECT id FROM identity_verifications WHERE {KYC_QUEUE_WHERE}");
    let mut queue: Vec<String> = sqlx::query_scalar(AssertSqlSafe(queue))
        .fetch_all(&db)
        .await
        .unwrap();
    queue.sort();
    assert!(!queue.is_empty());
    assert_eq!(queue, recorded.queue);

    // The first read fails as it did there, with a table missing: nothing at all is said.
    let bells = r#"SELECT count(*) FROM "Notification""#;
    let before: i64 = sqlx::query_scalar(bells)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    for (from, to) in [("TeacherProfile", "Gone"), ("Gone", "TeacherProfile")] {
        if from == "Gone" {
            let others = Recorder::default();
            let ask = &recorded.cases[0]["ask"];
            let profile = ask["id"].as_str().unwrap().parse().unwrap();
            let approved = IdentityOutcome::Approved;
            let letters = ring(&others, &db, None, profile, approved, &detail(ask)).await;
            assert!(letters.is_none() && others.asked.into_inner().unwrap().is_none());
        }
        let rename = format!(r#"ALTER TABLE "{from}" RENAME TO "{to}""#);
        sqlx::query(AssertSqlSafe(rename))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let after: i64 = sqlx::query_scalar(bells)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(after, before);
}

#[tokio::test]
async fn says_nothing_when_the_reader_cannot_be_read() {
    let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let db = Db::open(&nowhere).unwrap();
    let others = Recorder::default();
    let ask = json!({ "reason": null, "note": null, "tier": "B" });
    let approved = IdentityOutcome::Approved;
    let letters = ring(
        &others,
        &db,
        None,
        Uuid::from_u128(1),
        approved,
        &detail(&ask),
    )
    .await;
    assert!(letters.is_none());
    assert!(others.asked.into_inner().unwrap().is_none());
}

#[tokio::test]
async fn a_push_that_hangs_does_not_cost_the_email() {
    let others = Recorder {
        hangs: true,
        ..Recorder::default()
    };
    let letters = Letters {
        profile: Uuid::from_u128(1),
        outcome: IdentityOutcome::Rejected,
        push: PushInput {
            title: PushText::Plain("t".to_owned()),
            body: None,
            url: None,
            tag: None,
            badge: None,
            silent: None,
            ring: None,
        },
        mail: Some(MailMessage::default()),
    };
    deliver(&others, letters, Duration::from_millis(20)).await;
    assert!(others.pushed.into_inner().unwrap().is_some());
    assert!(others.mailed.into_inner().unwrap().is_some());
}

/// Every reason, also the two that no row of the recording has.
#[test]
fn a_reason_of_the_identity_says_nothing_about_the_mark() {
    use TeacherMarkLine::{Can, NotYet, Now};
    for (word, line) in [
        ("shown", Some(Now)),
        ("hidden", Some(Can)),
        ("no_name", Some(NotYet)),
        ("name_mismatch", Some(NotYet)),
        ("unverified", None),
        ("pending", None),
        ("expired", None),
        ("revoked", None),
        ("no_profile", None),
    ] {
        assert_eq!(teacher_mark_line(&state(word)), line, "{word}");
    }
}

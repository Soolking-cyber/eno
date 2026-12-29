//! Every expected value was written by the TypeScript (`oracle/pure.ts`, `oracle/db.ts`, `oracle/glyphs.ts` of gap-lib-4).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use eno_db::{DbConfig, RoleCheck};
use js_compat::json::{mend_surrogates, stringify};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection};

use super::*;

/// The fixture, or the full recording in the folder `GAP_LIB_4_FULL`.
fn recording(name: &str, fixture: &str) -> String {
    std::env::var("GAP_LIB_4_FULL").map_or_else(
        |_| fixture.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    )
}

fn lists() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/gap-lib-4-lists.json")).unwrap()
}

/// `[kind, json, 1 | 0 | text]`: 1 when the text comes out as it went in, 0 for null.
fn check_cards<'a>(lines: impl Iterator<Item = &'a str>) -> (usize, usize) {
    let (mut read, mut refused) = (0, 0);
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let (kind, stored) = (case[0].as_str().unwrap(), case[1].as_str());
        let got = parse_message_meta(kind, stored).map(|card| stringify(&card).unwrap());
        let expected = match &case[2] {
            Value::String(text) => Some(mend_surrogates(text).into_owned()),
            Value::Number(n) if n.as_i64() == Some(1) => stored.map(str::to_owned),
            _ => None,
        };
        // Half an emoji is U+FFFD in Rust (decision 21): compared as what both mean.
        let same = |text: Option<String>| text.map(|text| js_compat::json::parse(&text).unwrap());
        if stored.is_some_and(|text| text.contains("\\ud83d")) {
            assert_eq!(same(got.clone()), same(expected), "{line}");
        } else {
            assert_eq!(got, expected, "{line}");
        }
        if got.is_some() {
            read += 1;
        } else {
            refused += 1;
        }
    }
    (read, refused)
}

#[test]
fn cards_are_read_as_in_typescript() {
    let (read, refused) =
        check_cards(include_str!("../tests/fixtures/gap-lib-4-meta.jsonl").lines());
    assert!(read > 130 && refused > 130, "{read} {refused}");
}

fn uid(v: &Value) -> Uuid {
    v.as_str().unwrap().parse().unwrap()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn time(v: &Value) -> Option<DbTime> {
    let ms = js_compat::date::parse(v.as_str()?).unwrap();
    #[allow(clippy::cast_possible_truncation)]
    DbTime::from_millis(ms as i64)
}

fn check_rows<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    let mut count = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let row = &case["row"];
        let quoted = &row["replyTo"];
        let message = MessageRow {
            id: text(&row["id"]).unwrap(),
            sender_profile_id: uid(&row["senderProfileId"]),
            body: text(&row["body"]).unwrap(),
            created_at: time(&row["createdAt"]).unwrap(),
            kind: text(&row["kind"]).unwrap(),
            offer_amount: row["offerAmount"].as_f64(),
            offer_status: text(&row["offerStatus"]),
            meta_json: text(&row["metaJson"]),
            deleted_at: time(&row["deletedAt"]),
            reactions: row["reactions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| ReactionRow {
                    emoji: text(&r["emoji"]).unwrap(),
                    profile_id: uid(&r["profileId"]),
                })
                .collect(),
            reply_to: quoted.is_object().then(|| QuotedRow {
                id: text(&quoted["id"]).unwrap(),
                body: text(&quoted["body"]).unwrap(),
                sender_profile_id: uid(&quoted["senderProfileId"]),
                deleted_at: time(&quoted["deletedAt"]),
            }),
        };
        let got = stringify(&serialize_message(&message, uid(&case["viewer"]))).unwrap();
        assert_eq!(got, case["out"].as_str().unwrap(), "{line}");
        count += 1;
    }
    count
}

#[test]
fn messages_come_out_as_in_typescript() {
    assert!(check_rows(include_str!("../tests/fixtures/gap-lib-4-serialize.jsonl").lines()) > 60);
}

#[test]
#[ignore = "needs GAP_LIB_4_FULL, the folder with the unpacked recordings"]
fn the_full_recording() {
    let full = recording("pure", "");
    let cards: Vec<String> = full
        .lines()
        .filter_map(|line| {
            let line = line.strip_prefix("{\"m\":")?;
            line.strip_suffix('}').map(str::to_owned)
        })
        .collect();
    let (read, refused) = check_cards(cards.iter().map(String::as_str));
    let rows = check_rows(full.lines().filter(|line| line.starts_with("{\"row\"")));
    assert!(
        read > 3_600 && refused > 7_000 && rows > 300,
        "{read} {refused} {rows}"
    );
}

/// A million amounts each way, as one number for all their answers.
#[test]
fn a_fee_is_whole_cents_as_zod_counts_them() {
    let sum = |last: u32, amount: fn(f64) -> f64| {
        let (mut yes, mut h) = (0_u32, 0_u32);
        for i in 0..=last {
            let fits = u32::from(is_fee(amount(f64::from(i))));
            yes += fits;
            h = h.wrapping_mul(31).wrapping_add(fits);
        }
        json!({ "yes": yes, "h": h })
    };
    let got = [
        sum(1_000_100, |i| i / 100.0),
        sum(1_000_100, |i| i * 0.01),
        sum(1_000_100, |i| i / 1000.0),
        sum(200_000, |i| i * 0.07),
    ];
    assert_eq!(json!(got), lists()["fees"]);
}

#[test]
fn kinds_and_names_as_in_typescript() {
    let lists = lists();
    let cards: Vec<&str> = lists["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| kind.as_str().unwrap())
        .collect();
    let mut plain = Vec::new();
    for kind in lists["kinds"].as_array().unwrap() {
        let kind = kind.as_str().unwrap();
        assert_eq!(is_card_kind(kind), cards.contains(&kind), "{kind}");
        if !cards.contains(&kind) {
            plain.push(kind);
        }
    }
    assert!(!is_card_kind("toString") && !is_card_kind(""));
    assert_eq!(PLAIN.map(PlainKind::as_str).to_vec(), plain);
    for case in lists["names"].as_array().unwrap() {
        let name = case[0].as_str().unwrap();
        assert_eq!(
            Some(is_visa_payload_field_name(name)),
            case[1].as_bool(),
            "{name}"
        );
    }
}

/// In the order of `MESSAGE_KINDS`.
const PLAIN: [PlainKind; 11] = [
    PlainKind::Text,
    PlainKind::Offer,
    PlainKind::TripHelp,
    PlainKind::TripAi,
    PlainKind::Call,
    PlainKind::CallRequest,
    PlainKind::DealConfirmed,
    PlainKind::DealWithdrawn,
    PlainKind::DealRequested,
    PlainKind::PartnerWelcome,
    PlainKind::PartnerBuy,
];

/// Recorded with the Bun of the live image, on Linux: all 47 reactions and some odd signs, each with each.
#[test]
fn equal_counts_stand_in_the_order_of_the_live_image() {
    let order: Value =
        serde_json::from_str(include_str!("../tests/fixtures/gap-lib-4-order.json")).unwrap();
    let all: Vec<&str> = order["all"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sign| sign.as_str().unwrap())
        .collect();
    assert_eq!(all.len(), 64);
    let me = Uuid::nil();
    let row = |emoji: &str| ReactionRow {
        emoji: emoji.to_owned(),
        profile_id: me,
    };
    for (a, line) in all.iter().zip(order["text"].as_array().unwrap()) {
        for (b, sign) in all.iter().zip(line.as_str().unwrap().chars()) {
            if a == b {
                continue;
            }
            let folded = fold_reactions(&[row(a), row(b)], me);
            let first = if sign == '>' { b } else { a };
            assert_eq!(folded[0].emoji, *first, "{a} {sign} {b}");
        }
    }
}

// ---- The writers, on a database.

struct Link {
    home: Result<Option<String>, VisaError>,
    paid: Result<bool, VisaError>,
}

impl VisaLink for Link {
    fn conversation_id_for<'a>(
        &'a self,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, VisaError>> {
        Box::pin(async { self.home.clone() })
    }

    fn is_paid<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<bool, VisaError>> {
        Box::pin(async { self.paid.clone() })
    }
}

fn url() -> String {
    let url = std::env::var("GAP_LIB_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

fn word<T: DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn visa_meta(kind: &str, m: &Value) -> VisaMeta {
    let v = u8::try_from(m["v"].as_u64().unwrap()).unwrap();
    let application_id = text(&m["applicationId"]).unwrap();
    match kind {
        "visa_step" => VisaMeta::Step(VisaStepMeta {
            v,
            step: word(&m["step"]),
            application_id,
            state: word(&m["state"]),
            needs_review: m.get("needsReview").map(word),
        }),
        "visa_checkout" => VisaMeta::Checkout(VisaCheckoutMeta {
            v,
            application_id,
            amount_usd: m["amountUsd"].as_f64().unwrap(),
            status: word(&m["status"]),
        }),
        "visa_result" => VisaMeta::Result(VisaResultMeta {
            v,
            application_id,
            document_id: text(&m["documentId"]).unwrap(),
            reference: text(&m["reference"]),
        }),
        _ => VisaMeta::Picker(VisaPickerMeta {
            v,
            application_id,
            state: word(&m["state"]),
            selected_listing_id: text(&m["selectedListingId"]),
        }),
    }
}

fn trip_meta(kind: &str, m: &Value) -> TripMeta {
    let v = word(&m["v"]);
    let case = || TripCaseMeta {
        v,
        request_id: text(&m["requestId"]).unwrap(),
    };
    match kind {
        "trip_quote" => TripMeta::Quote(case()),
        "trip_request" => TripMeta::Request(case()),
        "trip_status" => TripMeta::Status(TripStatusMeta {
            v,
            request_id: case().request_id,
            status: text(&m["status"]).unwrap(),
        }),
        _ => TripMeta::Step(TripStepMeta {
            v,
            step: word(&m["step"]),
            state: word(&m["state"]),
            itinerary_id: text(&m["itineraryId"]),
        }),
    }
}

/// What a call answers, with what it wants pushed.
type Answer = Result<(String, Notice), SendError>;

fn message(sent: &SerializedMessage) -> String {
    stringify(sent).unwrap()
}

async fn call(db: &Db, case: &Value) -> Answer {
    let c = &case["convo"];
    let convo = ConvoForSend {
        id: text(&c["id"]).unwrap(),
        buyer_profile_id: uid(&c["buyerProfileId"]),
        seller_profile_id: c["sellerProfileId"].as_str().map(|id| id.parse().unwrap()),
        listing_id: text(&c["listingId"]),
        visa_application_id: c["visaApplicationId"]
            .as_str()
            .map(|id| id.parse().unwrap()),
    };
    let sender = uid(&case["sender"]);
    let body = case["text"].as_str().unwrap();
    let kind = case["kind"].as_str().unwrap_or("text");
    let id = case["id"].as_str().unwrap_or_default();
    let preview = case["preview"].as_str().unwrap_or_default();
    let unknown = || VisaError("visa_conversation_lookup_failed".to_owned());
    let link = Link {
        home: match case["home"].as_str() {
            Some("throw") => Err(unknown()),
            home => Ok(home.map(str::to_owned)),
        },
        paid: case["paid"].as_bool().ok_or_else(unknown),
    };
    let state = &case["state"];
    match case["call"].as_str().unwrap() {
        "send" => {
            let opts = SendOpts {
                kind: PLAIN.into_iter().find(|k| k.as_str() == kind).unwrap(),
                offer_amount: case["amount"].as_f64(),
                reply_to_id: text(&case["reply"]),
                session: None,
            };
            let writes: Vec<String> = case.get("before").map(word).unwrap_or_default();
            let (sent, notice) = send::<SendError, _>(
                db,
                TxOptions::default(),
                &convo,
                sender,
                body,
                opts,
                move |tx| {
                    Box::pin(async move {
                        for sql in writes {
                            sqlx::query(AssertSqlSafe(sql))
                                .execute(&mut **tx)
                                .await
                                .map_err(DbError::from)?;
                        }
                        Ok(())
                    })
                },
            )
            .await?;
            Ok((message(&sent), notice))
        }
        "tx" => {
            let body = body.to_owned();
            let sent = db
                .transaction(move |tx| {
                    Box::pin(async move { insert_text_message(tx, &convo, sender, &body).await })
                })
                .await?;
            Ok((message(&sent), None))
        }
        "act" => {
            let action = if case["action"] == "accept" {
                OfferAction::Accept
            } else {
                OfferAction::Decline
            };
            let (done, notice) = answer(db, &convo, sender, id, action).await?;
            Ok((done.to_string(), notice))
        }
        "visa" => {
            let meta = visa_meta(kind, &case["meta"]);
            let sent = insert_visa_card(db, &link, &convo, sender, meta, preview).await?;
            Ok((message(&sent), None))
        }
        "trip" => {
            let meta = trip_meta(kind, &case["meta"]);
            let sent = insert_trip_card(db, &convo, sender, meta, preview).await?;
            Ok((message(&sent), None))
        }
        "thread" => {
            #[allow(clippy::cast_possible_truncation)]
            let take = case["amount"].as_f64().unwrap() as i32;
            let owner = &mut PgConnection::connect(&url()).await.map_err(DbError::from)?;
            // The session of the sender has the sender's own id here.
            let known =
                "INSERT INTO auth.sessions(id, user_id) SELECT $1, $1 ON CONFLICT DO NOTHING";
            let known = sqlx::query(known).bind(sender).execute(owner);
            known.await.map_err(DbError::from)?;
            let rows = own_messages(db, "c1", sender, Some(sender), take).await?;
            let seen: Vec<_> = rows.iter().map(|m| serialize_message(m, sender)).collect();
            Ok((stringify(&seen).unwrap(), None))
        }
        "step" => {
            let card = set_visa_step_state(db, "c1", id, word(state)).await?;
            Ok((stringify(&card).unwrap(), None))
        }
        "picker" => {
            let chosen = case["selected"].as_str();
            let card = set_visa_picker_state(db, "c1", id, word(state), chosen).await?;
            Ok((stringify(&card).unwrap(), None))
        }
        _ => {
            let stamp = if state == "paid" {
                CheckoutStamp::Paid
            } else {
                CheckoutStamp::Failed
            };
            let done = set_visa_checkout_status(db, &link, "c1", id, stamp).await?;
            Ok((done.to_string(), None))
        }
    }
}

async fn run(admin: &mut PgConnection, list: &Value) {
    for sql in list.as_array().into_iter().flatten() {
        sqlx::query(AssertSqlSafe(sql.as_str().unwrap().to_owned()))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

async fn number(admin: &mut PgConnection, sql: &str) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(admin)
        .await
        .unwrap()
}

/// The answer in the words of the recording: a new id and its time are checked against the row and then named.
async fn named(admin: &mut PgConnection, answer: &Answer) -> String {
    let text = match answer {
        Err(SendError::Refused(refusal)) => return format!(r#"{{"error":"{}"}}"#, refusal.code()),
        Err(SendError::Visa(error)) => return format!(r#"{{"error":"{}"}}"#, error.0),
        Err(SendError::Db(_)) => return r#"{"error":"database"}"#.to_owned(),
        Ok((text, _)) => text,
    };
    let value: Value = serde_json::from_str(text).unwrap();
    let (Some(id), Some(at)) = (value["id"].as_str(), value["createdAt"].as_str()) else {
        return format!(r#"{{"ok":{text}}}"#);
    };
    let stored: DbTime = sqlx::query_scalar(r#"SELECT "createdAt" FROM "Message" WHERE "id" = $1"#)
        .bind(id)
        .fetch_one(admin)
        .await
        .unwrap();
    assert_eq!(stored.to_string(), at);
    let text = text.replacen(id, "NEW", 1).replacen(at, "now", 1);
    format!(r#"{{"ok":{text}}}"#)
}

fn pushed(notice: Notice) -> Value {
    let Some((to, push)) = notice else {
        return Value::Null;
    };
    let plain = |text: PushText| match text {
        PushText::Plain(text) => text,
        PushText::Pair { .. } => panic!("one language"),
    };
    assert_eq!((push.badge, push.silent, push.ring), (None, None, None));
    json!([{
        "to": to, "title": plain(push.title), "body": push.body.map(plain), "url": push.url, "tag": push.tag,
    }])
}

/// Whether a case asks `vnd.rs`.
fn about_offers(case: &Value) -> bool {
    case["kind"] == "offer" || case["call"] == "act"
}

/// A NUL that a person sent: the ordinary answer for bad input (decision 27). What it is then, if this is one.
fn nul_answer(case: &Value, unknown_quote: Option<&(Value, Value)>) -> Option<(Value, Value)> {
    let has_nul = |name: &str| case[name].as_str().is_some_and(|text| text.contains('\0'));
    let same_rows = |answer: &str| Some((json!(answer), case["left"].clone()));
    if has_nul("text") {
        same_rows(r#"{"error":"message_body_nul"}"#)
    } else if has_nul("id") {
        same_rows(r#"{"ok":false}"#)
    } else if has_nul("reply") {
        // As a quote that is not there.
        Some(unknown_quote.unwrap().clone())
    } else {
        None
    }
}

async fn replay(offers: bool) -> usize {
    let recorded = recording("db", include_str!("../tests/fixtures/gap-lib-4-db.jsonl"));
    let (head, lines) = recorded.split_once('\n').unwrap();
    let head: Value = serde_json::from_str(head).unwrap();
    let short: Vec<(String, String)> = word(&head["short"]);
    let mut admin = PgConnection::connect(&url()).await.unwrap();
    let mut holder = PgConnection::connect(&url()).await.unwrap();
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    // One replay at a time: they empty the same tables.
    let turn = "SELECT pg_advisory_lock(4711)::text";
    sqlx::query(turn).execute(&mut admin).await.unwrap();
    run(&mut admin, &head["base"]).await;
    let mut count = 0;
    let mut unknown_quote = None;
    for line in lines.lines() {
        // The last made short was made of others, so they go back in the opposite order.
        let line = short
            .iter()
            .rev()
            .fold(line.to_owned(), |line, (token, text)| {
                line.replace(token.as_str(), text)
            });
        // Half an emoji is U+FFFD in Rust (decision 24).
        let case: Value = serde_json::from_str(&mend_surrogates(&line)).unwrap();
        if about_offers(&case) != offers {
            continue;
        }
        let name = case["name"].as_str().unwrap();
        if name == r#"quote "nope""# {
            unknown_quote = Some((case["answer"].clone(), case["left"].clone()));
        }
        let (expected, rows) = nul_answer(&case, unknown_quote.as_ref())
            .unwrap_or_else(|| (case["answer"].clone(), case["left"].clone()));
        run(&mut admin, &head["wipe"]).await;
        run(&mut admin, &case["sql"]).await;
        let answer = if case["hold"].is_array() {
            sqlx::query("BEGIN").execute(&mut holder).await.unwrap();
            run(&mut holder, &case["hold"]).await;
            let (own, held) = (db.clone(), case.clone());
            let waiting = tokio::spawn(async move { call(&own, &held).await });
            let waits = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query NOT LIKE '%4711%'";
            for tries in 0.. {
                if number(&mut admin, waits).await > 0 {
                    break;
                }
                assert!(tries < 500, "never waited: {name}");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            sqlx::query("COMMIT").execute(&mut holder).await.unwrap();
            waiting.await.unwrap()
        } else {
            call(&db, &case).await
        };
        run(&mut admin, &case["undo"]).await;
        assert_eq!(
            named(&mut admin, &answer).await,
            expected.as_str().unwrap(),
            "{name}: {answer:?}"
        );
        let push = answer.map_or(Value::Null, |(_, notice)| pushed(notice));
        assert_eq!(push, case["pushes"], "{name}");
        let left: String = sqlx::query_scalar(AssertSqlSafe(text(&head["state"]).unwrap()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        assert_eq!(left, rows, "{name}");
        count += 1;
    }
    count
}

/// `GAP_LIB_4_DB="$(fleetdb gap-lib-4)"`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_and_rows_of_typescript() {
    assert!(replay(false).await > 40);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_offers_of_typescript() {
    assert!(replay(true).await > 10);
}

/// Several people answer different offers of one thread at once, again and again: one is accepted, with one line and one bell.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_accepted_offer_in_a_thread() {
    let mut admin = PgConnection::connect(&url()).await.unwrap();
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(4711)::text")
        .execute(&mut admin)
        .await
        .unwrap();
    let recorded = include_str!("../tests/fixtures/gap-lib-4-db.jsonl");
    let head: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
    run(&mut admin, &head["base"]).await;
    let [buyer, seller]: [Uuid; 2] =
        [1, 2].map(|n| Uuid::from_u128(0x0000_4000_8000_0000_0000_0000 + n));
    let convo = ConvoForSend {
        id: "c1".to_owned(),
        buyer_profile_id: buyer,
        seller_profile_id: Some(seller),
        listing_id: None,
        visa_application_id: None,
    };
    for _ in 0..15 {
        run(&mut admin, &head["wipe"]).await;
        run(
            &mut admin,
            &json!([
                format!(r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId") VALUES ('c1', '{buyer}', 's', '{seller}')"#),
                format!(r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerAmount", "offerStatus")
                           SELECT 'x' || n, 'c1', '{seller}', '', 'offer', n, 'pending' FROM generate_series(1, 3) n"#),
            ]),
        )
        .await;
        let mut taps = tokio::task::JoinSet::new();
        for n in 0..6 {
            let (db, convo) = (db.clone(), convo.clone());
            taps.spawn(async move {
                let id = format!("x{}", n % 3 + 1);
                answer(&db, &convo, buyer, &id, OfferAction::Accept)
                    .await
                    .unwrap()
                    .0
            });
        }
        let done = taps
            .join_all()
            .await
            .into_iter()
            .filter(|done| *done)
            .count();
        let counts = r#"SELECT (SELECT count(*) FROM "Message" WHERE "offerStatus" = 'accepted') * 100
                             + (SELECT count(*) FROM "Message" WHERE kind = 'text') * 10 + (SELECT count(*) FROM "Notification")"#;
        assert_eq!((done, number(&mut admin, counts).await), (1, 111));
    }
}

/// Four offers at once, then two at once with an answer to the one before: one stays open.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_open_offer_in_a_thread() {
    let mut admin = PgConnection::connect(&url()).await.unwrap();
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(4711)::text")
        .execute(&mut admin)
        .await
        .unwrap();
    let recorded = include_str!("../tests/fixtures/gap-lib-4-db.jsonl");
    let head: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
    run(&mut admin, &head["base"]).await;
    let [buyer, seller]: [Uuid; 2] =
        [1, 2].map(|n| Uuid::from_u128(0x0000_4000_8000_0000_0000_0000 + n));
    let convo = ConvoForSend {
        id: "c1".to_owned(),
        buyer_profile_id: buyer,
        seller_profile_id: Some(seller),
        listing_id: None,
        visa_application_id: None,
    };
    let offer = |by: Uuid, amount: f64| {
        let (db, convo) = (db.clone(), convo.clone());
        async move {
            let opts = SendOpts {
                kind: PlainKind::Offer,
                offer_amount: Some(amount),
                ..SendOpts::default()
            };
            send::<SendError, _>(&db, TxOptions::default(), &convo, by, "", opts, |_| {
                Box::pin(async { Ok(()) })
            })
            .await
            .unwrap()
            .0
        }
    };
    let open =
        r#"SELECT count(*) FROM "Message" WHERE kind = 'offer' AND "offerStatus" = 'pending'"#;
    for round in 0..20 {
        run(&mut admin, &head["wipe"]).await;
        run(
            &mut admin,
            &json!([format!(r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId") VALUES ('c1', '{buyer}', 's', '{seller}')"#)]),
        )
        .await;
        tokio::join!(
            offer(buyer, 1.0),
            offer(seller, 2.0),
            offer(buyer, 3.0),
            offer(seller, 4.0)
        );
        assert_eq!(number(&mut admin, open).await, 1, "round {round}");

        let first = offer(buyer, 5.0).await;
        let action = if round % 2 == 0 {
            OfferAction::Accept
        } else {
            OfferAction::Decline
        };
        let (_, answered, _) = tokio::join!(
            offer(buyer, 6.0),
            answer(&db, &convo, seller, &first.id, action),
            offer(seller, 7.0)
        );
        answered.unwrap();
        assert_eq!(number(&mut admin, open).await, 1, "round {round}, answered");
    }
}

/// A caller who leaves does not stop the send, and a stand-in for the push shows that the public door leads to the same place.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_public_door_sends() {
    let mut admin = PgConnection::connect(&url()).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(4711)::text")
        .execute(&mut admin)
        .await
        .unwrap();
    let recorded = include_str!("../tests/fixtures/gap-lib-4-db.jsonl");
    let head: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
    for part in ["base", "wipe"] {
        run(&mut admin, &head[part]).await;
    }
    let [buyer, seller]: [Uuid; 2] =
        [1, 2].map(|n| Uuid::from_u128(0x0000_4000_8000_0000_0000_0000 + n));
    run(
        &mut admin,
        &json!([format!(r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId") VALUES ('c1', '{buyer}', 's', '{seller}')"#)]),
    )
    .await;
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(32)).unwrap(),
        storage: None,
        config: std::sync::Arc::default(),
    };
    let convo = ConvoForSend {
        id: "c1".to_owned(),
        buyer_profile_id: buyer,
        seller_profile_id: Some(seller),
        listing_id: None,
        visa_application_id: None,
    };
    let sent = insert_message(&cx, &convo, buyer, "hi", SendOpts::default())
        .await
        .unwrap();
    assert_eq!((sent.body.as_str(), sent.mine), ("hi", true));
    // The body of `before` answers with the caller's own error, and nothing is left of the message.
    #[derive(Debug)]
    enum Own {
        Cap,
        Other,
    }
    impl From<SendError> for Own {
        fn from(_: SendError) -> Self {
            Self::Other
        }
    }
    impl From<DbError> for Own {
        fn from(_: DbError) -> Self {
            Self::Other
        }
    }
    let refused = insert_message_with::<Own, _>(
        &cx,
        TxOptions::default(),
        &convo,
        buyer,
        "no",
        SendOpts::default(),
        |_| Box::pin(async { Err(Own::Cap) }),
    )
    .await;
    assert!(matches!(refused, Err(Own::Cap)), "{refused:?}");
    assert!(
        !act_on_offer(&cx, &convo, seller, &sent.id, OfferAction::Accept)
            .await
            .unwrap()
    );
    // A NUL is the ordinary answer for bad input, never an error of the database (decision 27).
    for action in [OfferAction::Accept, OfferAction::Decline] {
        let id = format!("{}\0", sent.id);
        assert!(
            !act_on_offer(&cx, &convo, seller, &id, action)
                .await
                .unwrap()
        );
    }
    let nul = insert_message(&cx, &convo, buyer, "a\0b", SendOpts::default()).await;
    assert!(
        matches!(nul, Err(SendError::Refused(SendRefusal::BodyNul))),
        "{nul:?}"
    );
    let quoting = SendOpts {
        reply_to_id: Some(format!("{}\0", sent.id)),
        ..SendOpts::default()
    };
    let unquoted = insert_message(&cx, &convo, buyer, "quoting", quoting)
        .await
        .unwrap();
    assert!(unquoted.reply_to.is_none());
    // Dropped right after its first step.
    let mut left = Box::pin(insert_message(
        &cx,
        &convo,
        seller,
        "gone",
        SendOpts::default(),
    ));
    assert!(futures_poll(&mut left).await);
    drop(left);
    assert!(cx.db.shutdown(Duration::from_secs(5)).await);
    let bodies = r#"SELECT count(*) FROM "Message" WHERE body IN ('hi', 'gone')"#;
    assert_eq!(number(&mut admin, bodies).await, 2);
    assert_eq!(
        number(&mut admin, r#"SELECT count(*) FROM "Message""#).await,
        3
    );
}

/// Polls once; true while there is no answer.
async fn futures_poll<F: Future + Unpin>(future: &mut F) -> bool {
    tokio::time::timeout(Duration::ZERO, future).await.is_err()
}

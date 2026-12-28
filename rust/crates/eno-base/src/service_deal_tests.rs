//! `service_deal.rs` against what `oracle/deals.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

const NOW: i64 = 1_794_384_000_000;
const DAY: i64 = DAY_MS;

fn at(millis: &Value) -> Option<DbTime> {
    millis.as_i64().map(|ms| DbTime::from_millis(ms).unwrap())
}

fn said(answer: Result<Noop, ServiceDealDenyReason>) -> Value {
    match answer {
        Ok(Noop(noop)) => json!(noop),
        Err(reason) => json!(reason.as_str()),
    }
}

fn plainly(answer: Result<(), ServiceDealDenyReason>) -> Value {
    json!(answer.map_or_else(ServiceDealDenyReason::as_str, |()| "ok"))
}

#[test]
fn the_scope_of_a_thread_is_the_typescripts() {
    let mut compared = 0;
    for line in include_str!("../tests/fixtures/shared-lib-52-threads.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let listing = case["listing"].is_object().then(|| DealListing {
            listing_type: case["listing"]["listingType"].as_str(),
            category_slug: case["listing"]["categorySlug"].as_str(),
            compliance_status: case["listing"]["complianceStatus"].as_str(),
            verified: case["listing"]["verified"].as_bool(),
            verification_notes: case["listing"]["verificationNotes"].as_str(),
            affiliate_url: case["listing"]["affiliateUrl"].as_str(),
        });
        let scope = DealScope {
            listing,
            thread_kind: case["threadKind"].as_str(),
            eno_desk: case["enoDesk"].as_bool().unwrap(),
        };
        assert_eq!(json!(deal_in_scope(&scope)), case["out"], "{line}");
        compared += 1;
    }
    assert!(compared >= 260, "{compared}");
}

#[test]
fn every_rule_answers_as_the_typescript() {
    let now = DbTime::from_millis(NOW).unwrap();
    let mut compared = 0;
    for line in include_str!("../tests/fixtures/shared-lib-52-deals.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let text = |name: &str| case[name].as_str();
        let yes = |name: &str| case[name].as_bool().unwrap();
        let row = case["deal"].is_object().then(|| DealRow {
            listing_id: "l".into(),
            seller_id: case["deal"]["seller"].as_str().unwrap().into(),
            seller_profile_id: "S".into(),
            buyer_profile_id: case["deal"]["buyer"].as_str().unwrap().into(),
            kind: "rental".into(),
            confirmed_at: at(&case["deal"]["confirmed"]),
            revoked_at: at(&case["deal"]["revoked"]),
            declined_at: at(&case["deal"]["declined"]),
            confirm_count: case["deal"]["count"].as_i64().unwrap(),
            review_id: case["deal"]["review"].as_str().map(str::to_owned),
            updated_at: None,
        });
        let deal = row.as_ref();
        let has = yes("has");
        let kind = text("kind").map(|k| DealKind::parse(k).unwrap());
        let messages = MessageCounts {
            buyer: case["messages"][0].as_i64().unwrap(),
            seller: case["messages"][1].as_i64().unwrap(),
        };
        let buyer = BuyerAccount {
            created_at: DbTime::from_millis(NOW - case["age"].as_i64().unwrap()).unwrap(),
            phone_verified: yes("phone"),
            suspended: yes("suspended"),
        };
        let confirm = can_confirm_deal(&ConfirmContext {
            actor_profile_id: text("actor"),
            thread_seller_profile_id: text("threadSeller"),
            buyer_profile_id: text("buyer").unwrap(),
            seller_owner_id: text("owner"),
            kind,
            blocked: yes("blocked"),
            deal,
            thread_has_review: has,
            messages,
            buyer,
            confirms_last_24h: case["last24h"].as_i64().unwrap(),
            now,
        });
        let request = can_request_deal(&RequestContext {
            actor_profile_id: text("actor"),
            buyer_profile_id: text("buyer").unwrap(),
            thread_seller_profile_id: text("threadSeller"),
            seller_owner_id: text("owner"),
            kind,
            blocked: yes("blocked"),
            deal,
            thread_has_review: has,
            messages,
            buyer,
            now,
        });
        let withdraw = can_withdraw_deal(&WithdrawContext {
            actor_profile_id: text("actor"),
            thread_seller_profile_id: text("threadSeller"),
            seller_owner_id: text("owner"),
            blocked: yes("blocked"),
            deal,
            thread_has_review: has,
            now,
        });
        let review = may_review_service_deal(
            deal,
            text("viewer"),
            text("shop").unwrap(),
            text("compliance"),
            now,
        );
        let got = json!({
            "requested": deal_requested(deal),
            "state": deal_state(deal, has).as_str(),
            "left": confirms_left(deal),
            "until": withdraw_until(deal, has, now).map(DbTime::millis),
            "confirm": said(confirm),
            "request": said(request),
            "withdraw": plainly(withdraw),
            "review": plainly(review),
        });
        assert_eq!(got, case["out"], "{line}");
        compared += 1;
    }
    assert!(compared >= 135, "{compared}");
}

#[test]
fn words_lines_and_answers_are_the_typescripts() {
    let recorded: Value =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-52-lines.json")).unwrap();
    assert_eq!(
        json!({
            "MIN_BUYER_MESSAGES": MIN_BUYER_MESSAGES,
            "MIN_SELLER_MESSAGES": MIN_SELLER_MESSAGES,
            "MIN_BUYER_ACCOUNT_DAYS": MIN_BUYER_ACCOUNT_DAYS,
            "MAX_CONFIRMS_PER_THREAD": MAX_CONFIRMS_PER_THREAD,
            "DAILY_CONFIRMS_PER_SELLER": DAILY_CONFIRMS_PER_SELLER,
            "REVIEW_WINDOW_DAYS": REVIEW_WINDOW_DAYS,
            "WITHDRAW_WINDOW_MINUTES": WITHDRAW_WINDOW_MINUTES,
            "DECLINE_FLAG_THRESHOLD": DECLINE_FLAG_THRESHOLD,
            "DECLINE_FLAG_WINDOW_DAYS": DECLINE_FLAG_WINDOW_DAYS,
        }),
        recorded["constants"]
    );
    assert_eq!(json!(DealKind::ALL), recorded["kinds"]);
    assert_eq!(DEAL_WITHDRAWN_LINE, recorded["withdrawn"]);
    let lines = DealKind::ALL.map(|k| {
        json!({
            "kind": k.as_str(),
            "confirmed": deal_confirmed_line(k),
            "requested": deal_requested_line(k),
            "basis": review_basis_for_deal(k).map(ReviewBasis::as_str),
        })
    });
    assert_eq!(json!(lines), recorded["lines"]);
    for case in recorded["localized"].as_array().unwrap() {
        let text = case[0].as_str().unwrap();
        for (lang, expected) in [("vi", &case[1]), ("en", &case[2]), ("VI", &case[3])] {
            assert_eq!(localize_deal_line(text, lang == "vi"), *expected, "{case}");
        }
    }
    let cutoff = undo_cutoff(DbTime::from_millis(NOW).unwrap()).millis();
    assert_eq!(json!([NOW, cutoff]), recorded["cutoff"]);
    for case in recorded["words"].as_array().unwrap() {
        let word = case[0].as_str();
        assert_eq!(is_deal_line_kind(word), case[1], "{case}");
        assert_eq!(word.and_then(DealKind::parse).is_some(), case[2], "{case}");
        assert_eq!(json!(review_basis(word)), case[3], "{case}");
        assert!(!api_verified(false, word));
        assert_eq!(api_verified(true, word), case[3].is_null(), "{case}");
    }
    for case in recorded["payloads"].as_array().unwrap() {
        let payload = serde_json::from_str(case[0].as_str().unwrap()).unwrap();
        assert_eq!(api_reviews_payload(payload).to_string(), case[1], "{case}");
    }
    for case in recorded["flags"].as_array().unwrap() {
        assert_eq!(declines_warrant_flag(case[0].as_i64().unwrap()), case[1]);
    }
}

/// At every instant within the 30 days exactly one of the two is open.
#[test]
fn undo_and_review_never_overlap() {
    let now = DbTime::from_millis(NOW).unwrap();
    for ago in [0, 1, 599_999, 600_000, 600_001, DAY, 30 * DAY] {
        let row = DealRow {
            listing_id: "l".into(),
            seller_id: "shop".into(),
            seller_profile_id: "S".into(),
            buyer_profile_id: "B".into(),
            kind: "lesson".into(),
            confirmed_at: DbTime::from_millis(NOW - ago),
            revoked_at: None,
            declined_at: None,
            confirm_count: 1,
            review_id: None,
            updated_at: None,
        };
        let undo = withdraw_until(Some(&row), false, now).is_some();
        let review = may_review_service_deal(Some(&row), Some("B"), "shop", None, now).is_ok();
        assert_ne!(undo, review, "{ago}");
    }
}

#[test]
fn a_reason_is_the_same_word_in_json() {
    use ServiceDealDenyReason as R;
    for reason in [
        R::NotSeller,
        R::BuyerIsSeller,
        R::NotReviewable,
        R::Blocked,
        R::AlreadyReviewed,
        R::DealDeclined,
        R::ConfirmBudgetSpent,
        R::TooFewMessages,
        R::NotYetConfirmable,
        R::ConfirmCap,
        R::NotConfirmed,
        R::WithdrawWindowClosed,
        R::NotTheBuyer,
        R::DealWithdrawn,
        R::ReviewNotOpen,
        R::ReviewWindowClosed,
        R::ListingUnavailable,
        R::AlreadyConfirmed,
    ] {
        assert_eq!(json!(reason), reason.as_str());
    }
}

/// The driver's two "not there yet" errors; a missing function (42883) is not one of them.
#[test]
fn other_failures_are_not_a_missing_table() {
    assert!(!is_missing_relation(&DbError::from(
        sqlx::Error::RowNotFound
    )));
}

/// Postgres itself says it, as in a database that a migration has not reached.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_missing_table_or_column_is_one() {
    let url = std::env::var("SHARED_LIB_52_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = eno_db::DbConfig::new(&url).unwrap();
    let db = eno_db::Db::connect(&config.role_check(eno_db::RoleCheck::Off))
        .await
        .unwrap();
    for (sql, missing) in [
        (r#"SELECT 1 FROM "NoSuchTable""#, true),
        (r#"SELECT "noSuchColumn" FROM "DealConfirmation""#, true),
        ("SELECT no_such_function()", false),
        (r#"SELECT "id"::int / 0 FROM (SELECT 1 AS "id") one"#, false),
    ] {
        let error = sqlx::query(sql).fetch_all(&db).await.unwrap_err();
        let error = DbError::from(error);
        assert_eq!(is_missing_relation(&error), missing, "{sql}: {error}");
    }
}

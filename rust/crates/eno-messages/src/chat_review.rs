//! `src/lib/chat-review.ts`: a buyer who talked with a seller here may rate how the seller dealt with them, without any sale. Such a review
//! has the basis `chat`. ⛔ It never counts for trust, nor for the stars.
//!
//! One review a conversation, and it is final. So the rule refuses wherever a sale, an accepted offer or a deal could still give the thread
//! a review of a verified buyer. The card in the thread and the route that writes ask the same question with the same facts.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    trade_loop::{SaleFacts, buyer_history_entry},
    trust_math::DAY_MS,
};
use eno_db::DbTime;
use serde::{Deserialize, Serialize};

/// 2026-12-09 00:00 in Vietnam: the day the published rules allow it.
const IN_FORCE_MS: i64 = 1_796_749_200_000;
/// How old the seller's first reply must be.
const SELLER_REPLY_AGE_MS: i64 = 3 * DAY_MS;
// `SERVICE_DEAL` of `lib/service-deal.ts`: its Rust file does not say these yet. The bar is the same one on purpose.
const MIN_BUYER_MESSAGES: i64 = 2;
const MIN_BUYER_ACCOUNT_MS: i64 = 7 * DAY_MS;

/// `starReviewsWhere`: the reviews behind the stars and their number, all but those from a chat. A bare `<> 'chat'` would lose the rows
/// without a basis.
pub const STAR_REVIEWS_SQL: &str = r#"("basis" IS NULL OR "basis" <> 'chat')"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatReviewDeny {
    NotTheBuyer,
    NotReviewable,
    Blocked,
    AlreadyReviewed,
    OtherPath,
    TooFewMessages,
    TooSoon,
    NotYetReviewable,
    NotInForce,
}

/// The thread's listing as it stands now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewedListing {
    pub compliance_status: Option<String>,
    pub verified: Option<bool>,
    pub verification_notes: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewingBuyer {
    pub created_at: DbTime,
    pub phone_verified: bool,
    pub suspended: bool,
}

#[derive(Clone, Debug)]
pub struct ChatReviewContext {
    /// Who asks.
    pub actor_profile_id: String,
    pub buyer_profile_id: Option<String>,
    pub seller_profile_id: Option<String>,
    /// Only `listing` is a talk with a seller.
    pub thread_kind: String,
    pub eno_desk: bool,
    pub listing: Option<ReviewedListing>,
    pub seller_first_reply_at: Option<DbTime>,
    /// Texts and offers of the buyer, without the recalled ones.
    pub buyer_messages: i64,
    pub buyer: ReviewingBuyer,
    pub blocked: bool,
    pub thread_has_review: bool,
    /// Any row, also a withdrawn or a declined one.
    pub has_deal_row: bool,
    pub sale: Option<SaleFacts>,
    pub accepted_offer: bool,
    /// The buyer has rated this seller from a chat before, in any thread. ⛔ One for each pair: a review needs nothing from the seller, so
    /// one buyer could else write to ten listings and rate ten times.
    pub seller_chat_reviewed: bool,
    pub now: DbTime,
}

/// The sale names this buyer, or this buyer has said "No, I did not buy it".
#[must_use]
pub fn sale_closes_chat(sale: Option<&SaleFacts>, actor: &str) -> bool {
    sale.is_some_and(|sale| {
        sale.sold_to_profile_id.as_deref() == Some(actor)
            || buyer_history_entry(sale.sale_buyer_history.as_deref(), actor)
                .is_some_and(|entry| entry.declined_at.is_some())
    })
}

/// JavaScript's "there is a value".
fn named(id: Option<&str>) -> Option<&str> {
    id.filter(|id| !id.is_empty())
}

/// # Errors
/// The first reason that holds, in the order of the TypeScript.
pub fn may_review_chat(c: &ChatReviewContext) -> Result<(), ChatReviewDeny> {
    let actor = c.actor_profile_id.as_str();
    let age = |then: DbTime| c.now.millis() - then.millis();
    if c.now.millis() < IN_FORCE_MS {
        return Err(ChatReviewDeny::NotInForce);
    }
    if named(c.buyer_profile_id.as_deref()) != Some(actor) {
        return Err(ChatReviewDeny::NotTheBuyer);
    }
    let has_seller = named(c.seller_profile_id.as_deref()).is_some_and(|seller| seller != actor);
    let shown = c.listing.as_ref().is_some_and(|listing| {
        listing.compliance_status.as_deref() != Some("taken_down")
            && listing.verified != Some(false)
            && listing.verification_notes.as_deref() != Some("licence:held")
    });
    if c.thread_kind != "listing" || c.eno_desk || !has_seller || !shown {
        return Err(ChatReviewDeny::NotReviewable);
    }
    if c.blocked {
        return Err(ChatReviewDeny::Blocked);
    }
    if c.thread_has_review || c.seller_chat_reviewed {
        return Err(ChatReviewDeny::AlreadyReviewed);
    }
    if c.has_deal_row || c.accepted_offer || sale_closes_chat(c.sale.as_ref(), actor) {
        return Err(ChatReviewDeny::OtherPath);
    }
    let Some(first_reply) = c
        .seller_first_reply_at
        .filter(|_| c.buyer_messages >= MIN_BUYER_MESSAGES)
    else {
        return Err(ChatReviewDeny::TooFewMessages);
    };
    if age(first_reply) < SELLER_REPLY_AGE_MS {
        return Err(ChatReviewDeny::TooSoon);
    }
    let known = c.buyer.phone_verified || age(c.buyer.created_at) >= MIN_BUYER_ACCOUNT_MS;
    if c.buyer.suspended || !known {
        return Err(ChatReviewDeny::NotYetReviewable);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashMap;

    use serde_json::Value;

    use super::*;

    fn context(c: &Value) -> ChatReviewContext {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let flag = |name: &str| c[name].as_bool().unwrap();
        let now = c["now"].as_i64().unwrap();
        let time = |v: &Value| DbTime::from_millis(now + v.as_i64()?);
        let some = |name: &str| Some(&c[name]).filter(|v| !v.is_null());
        ChatReviewContext {
            actor_profile_id: text(&c["actorProfileId"]).unwrap(),
            buyer_profile_id: text(&c["buyerProfileId"]),
            seller_profile_id: text(&c["sellerProfileId"]),
            thread_kind: text(&c["threadKind"]).unwrap(),
            eno_desk: flag("enoDesk"),
            listing: some("listing").map(|l| ReviewedListing {
                compliance_status: text(&l["complianceStatus"]),
                verified: l["verified"].as_bool(),
                verification_notes: text(&l["verificationNotes"]),
            }),
            seller_first_reply_at: time(&c["sellerFirstReplyAt"]),
            buyer_messages: c["buyerMessages"].as_i64().unwrap(),
            buyer: ReviewingBuyer {
                created_at: time(&c["buyer"]["createdAt"]).unwrap(),
                phone_verified: c["buyer"]["phoneVerified"].as_bool().unwrap(),
                suspended: c["buyer"]["suspended"].as_bool().unwrap(),
            },
            blocked: flag("blocked"),
            thread_has_review: flag("threadHasReview"),
            has_deal_row: flag("hasDealRow"),
            sale: some("sale").map(|s| SaleFacts {
                sold_to_profile_id: text(&s["soldToProfileId"]),
                sale_buyer_history: text(&s["saleBuyerHistory"]),
                ..SaleFacts::default()
            }),
            accepted_offer: flag("acceptedOffer"),
            seller_chat_reviewed: flag("sellerChatReviewed"),
            now: DbTime::from_millis(now).unwrap(),
        }
    }

    /// `oracle/pure.ts`; `SHARED_LIB_7` names a folder with the unpacked `oracle/full/review.jsonl.gz`.
    #[test]
    fn reasons_as_in_typescript() {
        let cases = std::env::var("SHARED_LIB_7").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib-7-review.jsonl").to_owned(),
            |folder| std::fs::read_to_string(format!("{folder}/review.jsonl")).unwrap(),
        );
        let mut seen: HashMap<String, u32> = HashMap::new();
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let c = context(&case[0]);
            let got = match may_review_chat(&c) {
                Ok(()) => "ok".to_owned(),
                Err(reason) => serde_json::to_value(reason)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned(),
            };
            assert_eq!(got, case[1], "{line}");
            let closes = sale_closes_chat(c.sale.as_ref(), &c.actor_profile_id);
            assert_eq!(closes, case[2], "{line}");
            *seen.entry(got).or_default() += 1;
        }
        assert_eq!(seen.len(), 10, "{seen:?}");
    }
}

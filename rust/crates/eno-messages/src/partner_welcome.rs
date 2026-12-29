//! `src/lib/partner-welcome.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! The first answer of a partner shop. After a customer's message is saved, the shop posts one fixed line that asks for a phone number, if
//! it was silent for two weeks. The caller spawns it after its response: it delays no message and its errors only go to the log.

#![warn(unused, clippy::all, clippy::todo)]

use std::{future::Future, time::Duration};

use eno_base::log::{ErrorInfo, log_error};
use eno_base::partner_welcome_line::{PARTNER_BUY_WELCOME_LINE, PARTNER_WELCOME_LINE};
use eno_base::rental_check_desk_ids::RENTAL_DESK_SELLER_IDS;
use eno_base::support_thread::{FOREIGN_SUPPORT_SELLER_ID, SUPPORT_SELLER_ID};
use eno_base::taxonomy::VISA_SUBCATEGORY_SLUG;
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbError, DbTime};
use eno_listings::partner_buy::partner_buy_url;
use eno_trust::user_blocks::is_blocked_between;
use serde_json::Map;
use uuid::Uuid;

use crate::messages::{ConvoForSend, PlainKind, SendError, SendOpts, insert_message};
use crate::partner_inbox::is_partner_inbox_seller;

/// A customer who comes back after so many days without a word from the shop gets the line again.
pub const PARTNER_WELCOME_QUIET_DAYS: i64 = 14;
const DAY_MS: i64 = 86_400_000;
/// Two messages at one moment both see a silent shop: the first to claim the thread answers.
const CLAIM: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Welcome {
    Sent,
    Skipped,
}

/// A thread with its shop. No `Debug`: it says who writes to whom.
#[derive(sqlx::FromRow)]
struct Thread {
    buyer: Uuid,
    /// The shop's side as it was when the thread began.
    shop: Option<Uuid>,
    seller_id: String,
    listing_id: Option<String>,
    visa: bool,
    listing_type: Option<String>,
    subcategory: Option<String>,
    /// The shop's account today.
    owner: Option<Uuid>,
    official: bool,
    handle: Option<String>,
}

impl Thread {
    async fn read(db: &Db, id: &str) -> Result<Option<Self>, DbError> {
        Ok(sqlx::query_as(
            r#"SELECT c."buyerProfileId" AS buyer, c."sellerProfileId" AS shop, c."sellerId" AS seller_id, c."listingId" AS listing_id,
                      c."visaApplicationId" IS NOT NULL AS visa, l."listingType" AS listing_type, l."subcategorySlug" AS subcategory,
                      s."ownerId" AS owner, s."officialPartner" AS official, h.handle
               FROM "Conversation" c
               JOIN "Seller" s ON s.id = c."sellerId"
               LEFT JOIN "Listing" l ON l.id = c."listingId"
               LEFT JOIN "Handle" h ON h."sellerId" = s.id
               WHERE c.id = $1"#,
        )
        .bind(id)
        .fetch_optional(db)
        .await?)
    }

    /// The account that answers, if the shop is one of eno's partners and the thread one it may open. ⛔ Never a desk of eno, a teacher, or
    /// anything about visas: eno does not write the first word of a visa sale, whoever sells it.
    fn answered_by(&self) -> Option<Uuid> {
        let shop = self.shop.filter(|shop| *shop != self.buyer)?;
        let seller = self.seller_id.as_str();
        let desk = [SUPPORT_SELLER_ID, FOREIGN_SUPPORT_SELLER_ID].contains(&seller)
            || RENTAL_DESK_SELLER_IDS.contains(&seller);
        let never = desk
            || self.visa
            || self.listing_type.as_deref() == Some(TEACHER_LISTING_TYPE)
            || self.subcategory.as_deref() == Some(VISA_SUBCATEGORY_SLUG);
        let owner = self.owner.map(|owner| owner.to_string());
        let handle = self.handle.as_deref();
        let partner = is_partner_inbox_seller(seller, owner.as_deref(), self.official, handle);
        (!never && partner && self.owner == Some(shop)).then_some(shop)
    }
}

/// Whether the shop's side wrote anything, an earlier welcome too.
async fn spoke_since(db: &Db, id: &str, buyer: Uuid, since: DbTime) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" <> $2 AND "createdAt" >= $3)"#,
    )
    .bind(id)
    .bind(buyer)
    .bind(since)
    .fetch_one(db)
    .await?)
}

/// The two steps that can fail on their own; a test has them fail.
trait Steps: Sync {
    fn buy_url(
        &self,
        listing: Option<&str>,
    ) -> impl Future<Output = Result<Option<String>, Error>> + Send;
    fn insert(
        &self,
        convo: &ConvoForSend,
        shop: Uuid,
        line: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

struct Site<'a>(&'a Cx, &'a EditionScope);

impl Steps for Site<'_> {
    async fn buy_url(&self, listing: Option<&str>) -> Result<Option<String>, Error> {
        partner_buy_url(&self.0.db, self.1, listing).await
    }

    async fn insert(&self, convo: &ConvoForSend, shop: Uuid, line: &str) -> Result<(), Error> {
        let opts = SendOpts {
            kind: PlainKind::PartnerWelcome,
            offer_amount: None,
            reply_to_id: None,
            session: None,
        };
        match insert_message(self.0, convo, shop, line, opts).await {
            Ok(_) => Ok(()),
            Err(SendError::Db(error)) => Err(error.into()),
            Err(error) => Err(Error::Other(format!("{error:?}"))),
        }
    }
}

fn log(error: &Error, op: &str, conversation_id: &str) {
    let info = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", op), ("conversationId", conversation_id)];
    let context = context.map(|(name, value)| (name.to_owned(), value.into()));
    log_error(info, Map::from_iter(context));
}

/// Posts the shop's welcome into a thread a customer just wrote in, if there is one to post.
pub async fn maybe_send_partner_welcome(
    ctx: &Cx,
    scope: &EditionScope,
    conversation_id: &str,
    now: DbTime,
) -> Welcome {
    welcome(ctx, &Site(ctx, scope), conversation_id, now).await
}

async fn welcome(ctx: &Cx, steps: &impl Steps, id: &str, now: DbTime) -> Welcome {
    match try_welcome(ctx, steps, id, now).await {
        Ok(sent) => sent,
        Err(error) => {
            log(&error, "partnerWelcome", id);
            Welcome::Skipped
        }
    }
}

async fn try_welcome(
    ctx: &Cx,
    steps: &impl Steps,
    id: &str,
    now: DbTime,
) -> Result<Welcome, Error> {
    let db = &ctx.db;
    let Some(thread) = Thread::read(db, id).await? else {
        return Ok(Welcome::Skipped);
    };
    let Some(shop) = thread.answered_by() else {
        return Ok(Welcome::Skipped);
    };
    if is_blocked_between(ctx, Some(thread.buyer), Some(shop)).await? {
        return Ok(Welcome::Skipped);
    }
    let since = DbTime::from_millis(now.millis() - PARTNER_WELCOME_QUIET_DAYS * DAY_MS)
        .ok_or_else(|| Error::Other("no such time".to_owned()))?;
    if spoke_since(db, id, thread.buyer, since).await? {
        return Ok(Welcome::Skipped);
    }
    let claim = format!("partner-welcome:{id}");
    if !db.kv().set_if_absent(&claim, &1, Some(CLAIM)).await? {
        return Ok(Welcome::Skipped);
    }
    // Without its link the listing gets the plain line, never none.
    let buy = steps.buy_url(thread.listing_id.as_deref()).await;
    let buy = buy.unwrap_or_else(|error| {
        log(&error, "partnerWelcome.buyUrl", id);
        None
    });
    let line = if buy.is_some() {
        PARTNER_BUY_WELCOME_LINE
    } else {
        PARTNER_WELCOME_LINE
    };
    let convo = ConvoForSend {
        id: id.to_owned(),
        buyer_profile_id: thread.buyer,
        seller_profile_id: Some(shop),
        listing_id: thread.listing_id,
        visa_application_id: None,
    };
    if let Err(error) = steps.insert(&convo, shop, line).await {
        // The customer's next message tries again.
        if let Err(error) = db.kv().delete(&claim).await {
            log(&error.into(), "partnerWelcome.release", id);
        }
        return Err(error);
    }
    Ok(Welcome::Sent)
}

#[cfg(test)]
#[path = "partner_welcome_tests.rs"]
mod tests;

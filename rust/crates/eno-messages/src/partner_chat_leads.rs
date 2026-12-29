//! `src/lib/partner-chat-leads.ts`; unit `area:partner-inbox#1`, note `area-partner-inbox-1.md`.
//!
//! Who wrote to a partner shop, for Reach, the tool in which eno's team follows up. One lead for the first message of a person in a chat
//! and one for each return after 30 days of quiet. ⛔ Never the text of a message and no link into the chat: `/privacy` lists what leaves
//! here, and a new field changes that page first.
//!
//! ⛔ Reach deletes what it holds of everybody [`gone_buyers`] names. A read that fails must stay an error, and the login must see every
//! row of `Profile`: a row hidden from it reads as a deleted account.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use axum::http::{HeaderMap, header};
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbError, DbTime};
use eno_guard::Secret;
use eno_trust::{listing_photo_verdict::sha256, user_blocks::blocked_conversation_ids};
use indexmap::IndexSet;
use js_compat::text::{is_space, utf16_len};
use serde::Serialize;
use uuid::Uuid;

use crate::partner_inbox::{ENO_OWN_STORE, InboxSeller, partner_inbox_sellers};

/// The most leads in one answer, and what a caller gets who names no number.
pub const MAX_PAGE: f64 = 200.0;

/// Somebody who writes again after more than this many days of quiet in the same chat is a new enquiry.
pub const QUIET_DAYS: i32 = 30;

/// 2026-11-15T00:00:00+07:00. No enquiry before it ever leaves, whatever the settings say. ⛔ Moving it earlier is the owner's call.
pub const NOTICE_FROM: i64 = 1_794_675_600_000;

/// eno's own people, who try a chat out. For Postgres, which reads it without regard to case.
const STAFF_EMAIL: &str = r"@eno\.(vn|forum)$";

const SHORTEST_TOKEN: usize = 32;

/// What Reach's server must send. Digests are compared, so that not even the length shows in the time it takes.
#[derive(Clone, Debug)]
pub struct ReachToken(Secret);

impl ReachToken {
    /// None for a setting that is missing or too short: the route is off then.
    #[must_use]
    pub fn from_config(config: &Config, name: &str) -> Option<Self> {
        let token = config.get(name)?;
        if utf16_len(token) < SHORTEST_TOKEN {
            return None;
        }
        Secret::new(&sha256(token.as_bytes())).map(Self)
    }

    #[must_use]
    pub fn sent_in(&self, headers: &HeaderMap) -> bool {
        let sent = bearer(headers);
        !sent.is_empty() && self.0.is(sha256(sent.as_bytes()).as_bytes())
    }
}

/// `Authorization` without one leading `Bearer`, which may be missing. Read as `Headers` reads it: a byte is a character, and several
/// headers are one text.
fn bearer(headers: &HeaderMap) -> String {
    let sent = headers.get_all(header::AUTHORIZATION).iter();
    let sent: Vec<String> = sent
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    let sent = sent.join(", ");
    let after_scheme = sent
        .split_at_checked(6)
        .filter(|(scheme, rest)| {
            scheme.eq_ignore_ascii_case("bearer") && rest.starts_with(is_space)
        })
        .map(|(_, rest)| rest.trim_start_matches(is_space).to_owned());
    after_scheme.unwrap_or(sent)
}

/// The site's address, for links in an answer.
#[must_use]
pub fn origin(config: &Config) -> &str {
    let origin = config
        .get("NEXT_PUBLIC_APP_URL")
        .unwrap_or("https://eno.vn");
    origin.strip_suffix('/').unwrap_or(origin)
}

// None of these has `Debug`: they name people.

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadShop {
    /// Empty for a shop without one.
    pub handle: String,
    pub seller_id: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct LeadBuyer {
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub locale: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct LeadListing {
    pub id: String,
    pub title: String,
    pub url: String,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerLead {
    /// The chat's id for its first enquiry, `<chat>:<message>` for a return.
    pub conversation_id: String,
    pub first_at: String,
    pub shop: LeadShop,
    pub buyer: LeadBuyer,
    pub listing: Option<LeadListing>,
}

/// Where the next page starts.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadsCursor {
    pub after: String,
    pub after_id: String,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct LeadsPage {
    pub leads: Vec<PartnerLead>,
    pub next: Option<LeadsCursor>,
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPair {
    pub buyer_id: Uuid,
    pub seller_id: String,
}

#[derive(sqlx::FromRow)]
struct LeadRow {
    id: String,
    first_at: String,
    seller_id: String,
    listing_id: Option<String>,
    title: Option<String>,
    buyer_id: String,
    display_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    locale: Option<String>,
}

/// The quiet time is measured over all messages of a chat before the page is cut out of it: else a lead's key would depend on the page.
/// Blocks count as they stand now, and those of the shop's owner come in as chats, `$5`.
const LEADS: &str = r#"
    WITH msgs AS (
      SELECT c.id AS chat_id, m.id AS msg_id, m."createdAt" AS at,
             lag(m."createdAt") OVER (PARTITION BY c.id ORDER BY m."createdAt", m.id) AS prev
        FROM "Conversation" c
        JOIN "Message" m ON m."conversationId" = c.id AND m."senderProfileId" = c."buyerProfileId"
       WHERE c."sellerId" = ANY($1::text[])
    ), starts AS (
      SELECT chat_id, msg_id, at AS first_at, row_number() OVER (PARTITION BY chat_id ORDER BY at, msg_id) AS n
        FROM msgs WHERE prev IS NULL OR at - prev > make_interval(days => $2::int)
    ), f AS (
      SELECT CASE WHEN n = 1 THEN chat_id ELSE chat_id || ':' || msg_id END AS id, chat_id, first_at FROM starts
    )
    SELECT f.id, to_char(f.first_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS first_at, c."sellerId" AS seller_id,
           c."listingId" AS listing_id, l.title, p.id::text AS buyer_id, p."displayName" AS display_name, p.email, p.phone, p.locale
      FROM f
      JOIN "Conversation" c ON c.id = f.chat_id
      JOIN "Profile" p ON p.id = c."buyerProfileId"
      LEFT JOIN "Listing" l ON l.id = c."listingId"
     WHERE (f.first_at, f.id) > ($3::timestamp, $4::text)
       AND NOT (c.id = ANY($5::text[]))
       AND NOT EXISTS (SELECT 1 FROM "SellerBlock" sb
                        WHERE sb."blockerProfileId" = c."buyerProfileId" AND sb."sellerId" = c."sellerId")
       AND NOT EXISTS (SELECT 1 FROM "ForumUserBlock" ub
                        WHERE ub."blockerProfileId" = c."buyerProfileId" AND ub."blockedProfileId" = c."sellerProfileId")
       AND NOT (p.id = ANY($6::uuid[]))
       AND (p.email IS NULL OR p.email !~* $7::text)
     ORDER BY f.first_at, f.id
     LIMIT $8"#;

/// The partner shops without eno's own, which earns no commission.
async fn shops(db: &Db) -> Result<Vec<InboxSeller>, DbError> {
    let mut shops = partner_inbox_sellers(db).await?;
    shops.retain(|shop| shop.handle.as_deref() != Some(ENO_OWN_STORE));
    Ok(shops)
}

fn owner_of(shop: &InboxSeller) -> Result<Option<Uuid>, DbError> {
    let owner = shop.owner_id.as_deref().map(Uuid::parse_str).transpose();
    owner.map_err(|error| DbError::from(sqlx::Error::Decode(error.into())))
}

fn ids_of(shops: &[InboxSeller]) -> Vec<&str> {
    shops.iter().map(|shop| shop.id.as_str()).collect()
}

/// `Math.max(1, Math.min(200, Math.floor(limit) || 200))`
fn page_size(limit: f64) -> f64 {
    let limit = limit.floor();
    if limit.is_nan() || limit == 0.0 {
        MAX_PAGE
    } else {
        limit.clamp(1.0, MAX_PAGE)
    }
}

/// The enquiries after this moment and key, oldest first.
///
/// # Errors
/// Those of the database: never a page with a lead missing.
pub async fn partner_leads_after(
    ctx: &Cx,
    after: DbTime,
    after_id: &str,
    limit: f64,
) -> Result<LeadsPage, DbError> {
    let shops = shops(&ctx.db).await?;
    if shops.is_empty() {
        return Ok(LeadsPage::default());
    }
    let (mut owners, mut hidden) = (Vec::new(), Vec::new());
    for shop in &shops {
        if let Some(owner) = owner_of(shop)? {
            owners.push(owner);
            hidden.extend(blocked_conversation_ids(ctx, owner).await?);
        }
    }
    // From 1 to 200.
    let take = page_size(limit) as usize;
    let rows: Vec<LeadRow> = sqlx::query_as(LEADS)
        .bind(ids_of(&shops))
        .bind(QUIET_DAYS)
        .bind(after)
        .bind(after_id)
        .bind(hidden)
        .bind(owners)
        .bind(STAFF_EMAIL)
        .bind(take as i64)
        .fetch_all(&ctx.db)
        .await?;
    let next = rows.last().filter(|_| rows.len() == take);
    let next = next.map(|last| LeadsCursor {
        after: last.first_at.clone(),
        after_id: last.id.clone(),
    });
    let origin = origin(&ctx.config);
    let leads = rows.into_iter().filter_map(|row| {
        // The statement asked for the chats of these shops only.
        let shop = shops.iter().find(|shop| shop.id == row.seller_id)?;
        Some(lead(row, shop, origin))
    });
    Ok(LeadsPage {
        leads: leads.collect(),
        next,
    })
}

fn lead(row: LeadRow, shop: &InboxSeller, origin: &str) -> PartnerLead {
    let title = row.title.unwrap_or_default();
    PartnerLead {
        conversation_id: row.id,
        first_at: row.first_at,
        shop: LeadShop {
            handle: shop.handle.clone().unwrap_or_default(),
            seller_id: shop.id.clone(),
            name: shop.name.clone(),
        },
        buyer: LeadBuyer {
            id: row.buyer_id,
            name: row.display_name,
            email: row.email,
            phone: row.phone,
            locale: row.locale,
        },
        listing: row.listing_id.map(|id| LeadListing {
            url: format!("{origin}/listings/{id}"),
            title,
            id,
        }),
    }
}

/// The account ids among these texts, each once. What is no id is left out: it is neither gone nor alive.
fn asked_ids(ids: &[String]) -> IndexSet<Uuid> {
    // Of the forms `Uuid` reads only the one with hyphens and nothing around it has this length.
    let ids = ids.iter().filter(|id| id.len() == 36);
    ids.filter_map(|id| Uuid::parse_str(id).ok()).collect()
}

fn listed(ids: &IndexSet<Uuid>) -> Vec<Uuid> {
    ids.iter().copied().collect()
}

/// Which of these accounts were deleted, in the order they were asked for.
///
/// # Errors
/// Those of the database. ⛔ Never take an empty list for them: see the top of this file.
pub async fn gone_buyers(db: &Db, ids: &[String]) -> Result<Vec<Uuid>, DbError> {
    let mut asked = asked_ids(ids);
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    let alive: Vec<Uuid> =
        sqlx::query_scalar(r#"SELECT id FROM "Profile" WHERE id = ANY($1) ORDER BY id"#)
            .bind(listed(&asked))
            .fetch_all(db)
            .await?;
    let alive: HashSet<Uuid> = alive.into_iter().collect();
    asked.retain(|id| !alive.contains(id));
    Ok(listed(&asked))
}

/// Which of these people blocked a partner shop or its owner, or were blocked by the owner: the team does not go after them.
///
/// # Errors
/// Those of the database: never a list with a block missing.
pub async fn blocked_pairs(db: &Db, ids: &[String]) -> Result<Vec<BlockedPair>, DbError> {
    let asked = listed(&asked_ids(ids));
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    let shops = shops(db).await?;
    if shops.is_empty() {
        return Ok(Vec::new());
    }
    let mut owned = Vec::new();
    for shop in &shops {
        if let Some(owner) = owner_of(shop)? {
            owned.push((owner, shop.id.as_str()));
        }
    }
    let owners: Vec<Uuid> = owned.iter().map(|(owner, _)| *owner).collect();
    let of_shops = sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT "blockerProfileId", "sellerId" FROM "SellerBlock"
           WHERE "blockerProfileId" = ANY($1) AND "sellerId" = ANY($2) ORDER BY "blockerProfileId", "sellerId""#,
    )
    .bind(&asked)
    .bind(ids_of(&shops))
    .fetch_all(db);
    let of_people = sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT "blockerProfileId", "blockedProfileId" FROM "ForumUserBlock"
           WHERE ("blockerProfileId" = ANY($1) AND "blockedProfileId" = ANY($2))
              OR ("blockerProfileId" = ANY($2) AND "blockedProfileId" = ANY($1))
           ORDER BY "blockerProfileId", "blockedProfileId""#,
    )
    .bind(&asked)
    .bind(&owners)
    .fetch_all(db);
    let (of_shops, of_people) = tokio::try_join!(of_shops, of_people)?;

    let mut pairs: IndexSet<BlockedPair> = of_shops
        .into_iter()
        .map(|(buyer_id, seller_id)| BlockedPair {
            buyer_id,
            seller_id,
        })
        .collect();
    for (blocker, blocked) in of_people {
        // Between two owners of shops the one who blocked is taken for the buyer.
        let (buyer_id, owner) = if owners.contains(&blocked) {
            (blocker, blocked)
        } else {
            (blocked, blocker)
        };
        let theirs = owned.iter().filter(|(of, _)| *of == owner);
        pairs.extend(theirs.map(|(_, shop)| BlockedPair {
            buyer_id,
            seller_id: (*shop).to_owned(),
        }));
    }
    Ok(pairs.into_iter().collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn config(name: &str, value: &str) -> Config {
        Config::new([(name.to_owned(), value.to_owned())])
    }

    #[test]
    fn a_short_token_switches_the_route_off_and_none_is_printed() {
        let token = |value: &str| ReachToken::from_config(&config("T", value), "T");
        assert!(token("").is_none());
        assert!(token(&"x".repeat(31)).is_none());
        // 16 characters of two units each.
        assert!(token(&"\u{1f600}".repeat(16)).is_some());
        let long = token(&"x".repeat(32)).unwrap();
        assert_eq!(format!("{long:?}"), "ReachToken(Secret)");
        assert!(ReachToken::from_config(&config("T", &"x".repeat(32)), "OTHER").is_none());
    }

    #[test]
    fn the_scheme_is_taken_away_once_and_may_be_missing() {
        for (sent, token) in [
            (&["Bearer a"][..], "a"),
            (&["bearer  \t a"], "a"),
            (&["Bearer Bearer a"], "Bearer a"),
            (&["a"], "a"),
            (&["Bearer"], "Bearer"),
            (&["Bearera"], "Bearera"),
            (&["Bearer a", "Bearer b"], "a, Bearer b"),
            (&[], ""),
        ] {
            let mut headers = HeaderMap::new();
            for value in sent {
                headers.append(header::AUTHORIZATION, HeaderValue::from_static(value));
            }
            assert_eq!(bearer(&headers), token, "{sent:?}");
        }
        // A byte is a character: here a space that does not break, and é.
        let value = HeaderValue::from_bytes(b"Bearer\xa0\xe9").unwrap();
        let headers = HeaderMap::from_iter([(header::AUTHORIZATION, value)]);
        assert_eq!(bearer(&headers), "\u{e9}");
    }

    #[test]
    fn only_account_ids_with_hyphens_are_asked_for_and_each_once() {
        let id = "00000000-0000-4000-8000-00000000000a";
        let ids = [
            "nope",
            id,
            "00000000-0000-4000-8000-00000000000A",
            "0000000000004000800000000000000a",
            "{00000000-0000-4000-8000-00000000000a}",
            "00000000-0000-4000-8000-00000000000a ",
            "00000000-0000-4000-8000-00000000000g",
            "00000000000-04000-8000-0000-0000000a",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ];
        let asked = asked_ids(&ids.map(str::to_owned));
        let asked: Vec<String> = asked.iter().map(Uuid::to_string).collect();
        assert_eq!(asked, [id, "ffffffff-ffff-ffff-ffff-ffffffffffff"]);
    }
}

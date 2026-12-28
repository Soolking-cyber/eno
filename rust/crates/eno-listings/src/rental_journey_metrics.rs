//! `src/lib/rental-journey-metrics.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! Weekly counts of rental contacts in Ho Chi Minh City by district and kind of home. ⛔ Aggregates only: no id, name or message text
//! leaves this module, and nothing is written. A viewing has no record, so it is reported as not recorded, never as 0.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{BTreeSet, HashMap};

use eno_base::outcome_contract::{
    ConversationStatus, ConversationVerdict, MessageEvent, SellerReply, classify_conversation,
    pair_key, summarise_conversations,
};
use eno_db::sqlx;
use eno_db::{Db, DbError, DbTime};
use indexmap::IndexMap;
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::outcome_cohorts::week_key;
use crate::rent_index::{apartment_band, apartment_type, bedroom_count};

pub const JOURNEY_METRICS_VERSION: &str = "1.1.0";
const MAX_ROWS: i64 = 50_000;
const UNAVAILABLE_STATUSES: [&str; 3] = ["expired", "stale", "sold"];

#[derive(Clone, Debug)]
pub struct JourneyConv {
    pub conversation_id: String,
    pub buyer_id: String,
    pub listing_id: String,
    pub seller_id: String,
    pub district: Option<String>,
    pub kind: String,
    pub listing_status: String,
    pub messages: Vec<MessageEvent>,
    pub replies: Vec<SellerReply>,
    pub confirmed_booking: bool,
    /// None when sessions are not captured at all.
    pub contact_sessions: Option<u64>,
}

/// The searches of one week, district and size that found nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Empty {
    pub week: String,
    pub district: String,
    pub kind: String,
    pub n: u64,
}

/// The order of the fields is the order of the answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyCell {
    pub week: String,
    pub district: String,
    pub kind: String,
    pub contacts: u64,
    pub qualified: u64,
    pub pending: u64,
    pub expired: u64,
    pub answered: u64,
    pub confirmed_bookings: u64,
    pub unavailable_offers: u64,
    pub duplicate_contacts: Option<u64>,
    pub empty_results: Option<u64>,
    pub median_response_hours: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyOther {
    pub week: String,
    pub merged_cells: usize,
    pub contacts: u64,
    pub qualified: u64,
    pub pending: u64,
    pub expired: u64,
    pub answered: u64,
    /// Always null.
    pub median_response_hours: (),
    pub confirmed_bookings: u64,
    pub unavailable_offers: u64,
    pub duplicate_contacts: Option<u64>,
    pub empty_results: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Viewings {
    pub recorded: bool,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyReport {
    pub version: &'static str,
    pub cells: Vec<JourneyCell>,
    /// Always null since 1.1.0.
    pub other: (),
    pub other_by_week: Vec<JourneyOther>,
    pub withheld_weeks: Vec<String>,
    pub floor: u64,
    pub viewings: Viewings,
    pub notes: Vec<&'static str>,
}

/// A week, district and kind while it is counted.
#[derive(Default)]
struct Acc {
    week: String,
    district: String,
    kind: String,
    contacts: u64,
    qualified: u64,
    pending: u64,
    expired: u64,
    answered: u64,
    response_ms: Vec<i64>,
    confirmed_bookings: u64,
    unavailable_offers: u64,
    duplicate_contacts: u64,
    empty_results: u64,
}

fn cell<'a>(
    cells: &'a mut IndexMap<String, Acc>,
    week: &str,
    district: &str,
    kind: &str,
) -> &'a mut Acc {
    cells
        .entry(format!("{week}|{district}|{kind}"))
        .or_insert_with(|| Acc {
            week: week.to_owned(),
            district: district.to_owned(),
            kind: kind.to_owned(),
            ..Acc::default()
        })
}

fn median(values: &[i64]) -> Option<f64> {
    let mut sorted: Vec<f64> = values.iter().map(|&v| v as f64).collect();
    sorted.sort_by(f64::total_cmp);
    let m = sorted.len() / 2;
    let upper = *sorted.get(m)?;
    if sorted.len() % 2 == 1 {
        return Some(upper);
    }
    Some((sorted.get(m.checked_sub(1)?)? + upper) / 2.0)
}

fn anchor_of(c: &JourneyConv) -> i64 {
    c.messages
        .iter()
        .filter_map(|m| m.delivered_at)
        .min()
        .unwrap_or(i64::MAX)
}

pub fn summarise_journey(
    c: &[JourneyConv],
    empties: Option<&[Empty]>,
    now: i64,
    floor: u64,
    captured: bool,
) -> JourneyReport {
    summarise_journey_with(week_key, c, empties, now, floor, captured)
}

/// [`summarise_journey`] with the calendar given: the tests have one of their own.
pub fn summarise_journey_with(
    week_of: impl Fn(i64) -> String,
    convs: &[JourneyConv],
    empties: Option<&[Empty]>,
    now: i64,
    floor: u64,
    captured: bool,
) -> JourneyReport {
    // One thread for each buyer and listing: the earliest first contact is the original.
    let mut by_pair: IndexMap<String, Vec<&JourneyConv>> = IndexMap::new();
    for c in convs {
        by_pair
            .entry(pair_key(&c.buyer_id, &c.listing_id))
            .or_default()
            .push(c);
    }
    let mut cells: IndexMap<String, Acc> = IndexMap::new();
    for group in by_pair.values() {
        let mut ordered = group.clone();
        ordered.sort_by_key(|c| anchor_of(c));
        let Some(original) = ordered.first() else {
            continue;
        };
        let verdicts: Vec<ConversationVerdict> = ordered
            .iter()
            .map(|c| classify_conversation(&c.messages, &c.replies, None, now))
            .collect();
        let sum = summarise_conversations(&verdicts);
        let Some(v) = sum
            .qualified
            .first()
            .or_else(|| sum.pending.first())
            .or_else(|| sum.expired.first())
        else {
            continue;
        };
        if v.anchor_at.is_none() {
            continue;
        }
        let Some(anchor) = verdicts.iter().filter_map(|x| x.anchor_at).min() else {
            continue;
        };
        let district = original.district.as_deref().unwrap_or("unknown");
        let a = cell(&mut cells, &week_of(anchor), district, &original.kind);
        a.contacts += 1;
        match v.status {
            ConversationStatus::Qualified => a.qualified += 1,
            ConversationStatus::Pending => a.pending += 1,
            _ => a.expired += 1,
        }
        let first_reply = original
            .replies
            .iter()
            .filter(|r| !r.automated && r.kind.as_deref() != Some("system") && r.at >= anchor)
            .map(|r| r.at)
            .min();
        if let Some(at) = first_reply {
            a.answered += 1;
            a.response_ms.push(at - anchor);
        }
        if original.confirmed_booking {
            a.confirmed_bookings += 1;
        }
        if UNAVAILABLE_STATUSES.contains(&original.listing_status.as_str())
            && v.status != ConversationStatus::Qualified
        {
            a.unavailable_offers += 1;
        }
        if captured {
            let sessions: u64 = group.iter().map(|c| c.contact_sessions.unwrap_or(0)).sum();
            let threads = group.len() as u64;
            a.duplicate_contacts += (threads - 1) + sessions.saturating_sub(threads);
        }
    }
    for e in empties.unwrap_or_default() {
        let district = Some(e.district.as_str()).filter(|d| !d.is_empty());
        let kind = Some(e.kind.as_str()).filter(|k| !k.is_empty());
        cell(
            &mut cells,
            &e.week,
            district.unwrap_or("unknown"),
            kind.unwrap_or("any"),
        )
        .empty_results += e.n;
    }

    let locale = LocaleOrder::new(Collation::Default);
    let by_locale = |a: &str, b: &str| match &locale {
        Some(locale) => locale.compare(a, b),
        None => compare_utf16(a, b),
    };
    let by_name = |a: &Acc, b: &Acc| {
        by_locale(&a.week, &b.week)
            .then_with(|| by_locale(&a.district, &b.district))
            .then_with(|| by_locale(&a.kind, &b.kind))
    };
    let mut all: Vec<Acc> = cells.into_values().collect();
    all.sort_by(&by_name);

    // Suppression, for each week by itself: a window-wide bucket could be subtracted across two windows. Small cells are folded
    // together, with the smallest published ones of the week until there are two of them and `floor` contacts, else withheld.
    let weeks: BTreeSet<Vec<u16>> = all
        .iter()
        .map(|a| a.week.encode_utf16().collect())
        .collect();
    let mut by_week: HashMap<String, Vec<Acc>> = HashMap::new();
    for a in all {
        by_week.entry(a.week.clone()).or_default().push(a);
    }
    let mut published: Vec<Acc> = Vec::new();
    let mut other_by_week = Vec::new();
    let mut withheld_weeks = Vec::new();
    for week in weeks {
        let week = String::from_utf16_lossy(&week);
        let (mut keep, mut folded): (Vec<Acc>, Vec<Acc>) = by_week
            .remove(&week)
            .unwrap_or_default()
            .into_iter()
            .partition(|a| a.contacts >= floor);
        keep.sort_by(|a, b| {
            a.contacts
                .cmp(&b.contacts)
                .then_with(|| by_locale(&a.district, &b.district))
                .then_with(|| by_locale(&a.kind, &b.kind))
        });
        let mut keep = keep.into_iter();
        let mut contacts: u64 = folded.iter().map(|a| a.contacts).sum();
        while !folded.is_empty() && (folded.len() < 2 || contacts < floor) {
            let Some(next) = keep.next() else { break };
            contacts += next.contacts;
            folded.push(next);
        }
        published.extend(keep);
        if folded.is_empty() {
            continue;
        }
        if folded.len() < 2 || contacts < floor {
            withheld_weeks.push(week);
            continue;
        }
        let sum = |f: fn(&Acc) -> u64| folded.iter().map(f).sum::<u64>();
        other_by_week.push(JourneyOther {
            week,
            merged_cells: folded.len(),
            contacts,
            qualified: sum(|a| a.qualified),
            pending: sum(|a| a.pending),
            expired: sum(|a| a.expired),
            answered: sum(|a| a.answered),
            median_response_hours: (),
            confirmed_bookings: sum(|a| a.confirmed_bookings),
            unavailable_offers: sum(|a| a.unavailable_offers),
            duplicate_contacts: captured.then(|| sum(|a| a.duplicate_contacts)),
            empty_results: empties.map(|_| sum(|a| a.empty_results)),
        });
    }
    published.sort_by(&by_name);

    let mut notes = vec![
        "A contact counts once per buyer-listing pair, in the week of the first delivered message; a later reply or duplicate is credited to that original week.",
        "Qualified = a substantive seller reply or a confirmed qualification inside 7 days (outcome contract v1). Pending is not a miss.",
    ];
    if !withheld_weeks.is_empty() {
        notes.push("Some cells are below the floor and too few to be combined safely: they are withheld for the weeks in withheldWeeks, not shown as zero.");
    }
    notes.push(if captured {
        "Duplicate contacts: extra threads or extra consented sessions on one pair; ignored."
    } else {
        "Duplicate contacts and empty results are null: tab-sessions are not captured on this deployment."
    });
    let finish = |a: Acc| JourneyCell {
        median_response_hours: median(&a.response_ms)
            .map(|m| js_compat::number::round(m / 3_600_000.0 * 10.0) / 10.0),
        week: a.week,
        district: a.district,
        kind: a.kind,
        contacts: a.contacts,
        qualified: a.qualified,
        pending: a.pending,
        expired: a.expired,
        answered: a.answered,
        confirmed_bookings: a.confirmed_bookings,
        unavailable_offers: a.unavailable_offers,
        duplicate_contacts: captured.then_some(a.duplicate_contacts),
        empty_results: empties.map(|_| a.empty_results),
    };
    JourneyReport {
        version: JOURNEY_METRICS_VERSION,
        cells: published.into_iter().map(finish).collect(),
        other: (),
        other_by_week,
        withheld_weeks,
        floor,
        viewings: Viewings {
            recorded: false,
            reason: "eno.vn keeps no record of a viewing: only the seller confirmation of a rental (confirmedBookings) exists.",
        },
        notes,
    }
}

/// Kind of home of a listing, in the words of the rent check.
pub fn journey_kind_of(subcategory: Option<&str>, attributes: Option<&str>) -> String {
    match subcategory {
        Some("house-rental") => "house",
        Some("room-rental") => "room",
        _ => apartment_band(
            bedroom_count(attributes),
            apartment_type(attributes).as_deref(),
        )
        .map_or("apartment", |band| band.as_str()),
    }
    .to_owned()
}

#[derive(sqlx::FromRow)]
struct ConvRow {
    id: String,
    #[sqlx(rename = "listingId")]
    listing_id: String,
    #[sqlx(rename = "buyerProfileId")]
    buyer_profile_id: Uuid,
    #[sqlx(rename = "sellerId")]
    seller_id: String,
    #[sqlx(rename = "sellerProfileId")]
    seller_profile_id: Option<Uuid>,
    #[sqlx(rename = "ownerId")]
    owner_id: Option<Uuid>,
    district: Option<String>,
    #[sqlx(rename = "subcategorySlug")]
    subcategory_slug: Option<String>,
    attributes: Option<String>,
    status: String,
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    id: String,
    #[sqlx(rename = "conversationId")]
    conversation_id: String,
    #[sqlx(rename = "senderProfileId")]
    sender_profile_id: Uuid,
    body: String,
    kind: String,
    #[sqlx(rename = "createdAt")]
    created_at: DbTime,
}

#[derive(Debug)]
pub struct JourneyInput {
    pub convs: Vec<JourneyConv>,
    /// None where the table of the searches cannot be read.
    pub empties: Option<Vec<Empty>>,
    pub sessions_captured: bool,
}

fn moment(ms: i64) -> Result<DbTime, DbError> {
    DbTime::from_millis(ms)
        .ok_or_else(|| DbError::from(sqlx::Error::Protocol("a time out of range".to_owned())))
}

/// The rental threads of Ho Chi Minh City begun in `[from, to_exclusive)`.
///
/// A failure of the bookings, the sessions or the empty searches is not an error: they are then unknown, as in TypeScript.
pub async fn load_journey_input(
    db: &Db,
    from: i64,
    to_exclusive: i64,
    week_of: impl Fn(i64) -> String,
    district_of: impl Fn(Option<&str>) -> Option<String>,
) -> Result<JourneyInput, DbError> {
    let (from, to) = (moment(from)?, moment(to_exclusive)?);
    let rows: Vec<ConvRow> = sqlx::query_as(
        r#"SELECT c.id, c."listingId", c."buyerProfileId", c."sellerId", c."sellerProfileId", s."ownerId", l.district, l."subcategorySlug", l.attributes, l.status
             FROM "Conversation" c
             JOIN "Listing" l ON l.id = c."listingId"
             JOIN "Category" cat ON cat.id = l."categoryId"
             JOIN "Seller" s ON s.id = c."sellerId"
            WHERE cat.slug = 'rentals' AND (l.city ILIKE '%Ho Chi Minh%' OR l.location ILIKE '%Ho Chi Minh%')
              AND c."createdAt" >= $1 AND c."createdAt" < $2
            ORDER BY c."createdAt", c.id LIMIT $3"#,
    )
    .bind(from)
    .bind(to)
    .bind(MAX_ROWS)
    .fetch_all(db)
    .await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();

    let mut by_conv: HashMap<String, Vec<MessageRow>> = HashMap::new();
    let mut booked: Vec<String> = Vec::new();
    let mut sessions: HashMap<String, u64> = HashMap::new();
    let mut sessions_captured = true;
    if !ids.is_empty() {
        let messages: Vec<MessageRow> = sqlx::query_as(
            r#"SELECT id, "conversationId", "senderProfileId", body, kind, "createdAt" FROM "Message" WHERE "conversationId" = ANY($1::text[]) AND "deletedAt" IS NULL ORDER BY "createdAt", id LIMIT $2"#,
        )
        .bind(&ids)
        .bind(MAX_ROWS)
        .fetch_all(db)
        .await?;
        for m in messages {
            by_conv
                .entry(m.conversation_id.clone())
                .or_default()
                .push(m);
        }
        booked = sqlx::query_scalar(
            r#"SELECT "conversationId" FROM "DealConfirmation" WHERE "conversationId" = ANY($1::text[]) AND kind = 'rental' AND "confirmedAt" IS NOT NULL AND "revokedAt" IS NULL"#,
        )
        .bind(&ids)
        .fetch_all(db)
        .await
        .unwrap_or_default();
        let counted: Result<Vec<(String, i32)>, _> = sqlx::query_as(
            "SELECT conversation_id, count(DISTINCT session_id)::int AS n FROM outcome_action WHERE kind = 'contact' AND conversation_id = ANY($1::text[]) GROUP BY conversation_id",
        )
        .bind(&ids)
        .fetch_all(db)
        .await;
        match counted {
            Ok(counted) => sessions.extend(
                counted
                    .into_iter()
                    .map(|(id, n)| (id, u64::try_from(n).unwrap_or(0))),
            ),
            Err(_) => sessions_captured = false,
        }
    }

    let convs = rows
        .into_iter()
        .map(|r| {
            let all = by_conv.remove(&r.id).unwrap_or_default();
            let buyer_id = r.buyer_profile_id.to_string();
            let seller_owner = r.seller_profile_id.or(r.owner_id);
            let seller = r
                .owner_id
                .map_or_else(|| r.seller_id.clone(), |id| id.to_string());
            let event = |message_id: String, conversation_id, delivered_at| MessageEvent {
                flags: Default::default(),
                message_id,
                conversation_id,
                buyer_id: buyer_id.clone(),
                seller_id: seller.clone(),
                listing_id: r.listing_id.clone(),
                delivered_at,
                listing_state: None,
            };
            let mut messages: Vec<MessageEvent> = all
                .iter()
                .filter(|m| m.sender_profile_id == r.buyer_profile_id)
                .map(|m| {
                    event(
                        m.id.clone(),
                        Some(r.id.clone()),
                        Some(m.created_at.millis()),
                    )
                })
                .collect();
            if messages.is_empty() {
                messages.push(event(format!("none:{}", r.id), None, None));
            }
            let replies = all
                .iter()
                .filter(|m| Some(m.sender_profile_id) == seller_owner)
                .map(|m| SellerReply {
                    at: m.created_at.millis(),
                    body: Some(m.body.clone()),
                    kind: Some(m.kind.clone()),
                    automated: false,
                })
                .collect();
            JourneyConv {
                district: district_of(r.district.as_deref()),
                kind: journey_kind_of(r.subcategory_slug.as_deref(), r.attributes.as_deref()),
                confirmed_booking: booked.contains(&r.id),
                contact_sessions: sessions_captured
                    .then(|| sessions.get(&r.id).copied().unwrap_or(0)),
                conversation_id: r.id,
                buyer_id,
                listing_id: r.listing_id,
                seller_id: r.seller_id,
                listing_status: r.status,
                messages,
                replies,
            }
        })
        .collect();

    let found: Result<Vec<(OffsetDateTime, String, String)>, _> = sqlx::query_as(
        "SELECT at, district, band FROM rental_journey_event WHERE kind = 'empty_result' AND at >= $1 AND at < $2 LIMIT $3",
    )
    .bind(from.as_utc())
    .bind(to.as_utc())
    .bind(MAX_ROWS)
    .fetch_all(db)
    .await;
    let empties = found.ok().map(|found| {
        let mut counts: IndexMap<String, u64> = IndexMap::new();
        for (at, district, band) in found {
            let week = week_of(DbTime::from(at).millis());
            *counts
                .entry(format!("{week}|{district}|{band}"))
                .or_default() += 1;
        }
        counts
            .into_iter()
            .map(|(key, n)| {
                // Split again, as TypeScript does: a `|` in a district moves the rest along.
                let mut parts = key.split('|').map(str::to_owned);
                Empty {
                    week: parts.next().unwrap_or_default(),
                    district: parts.next().unwrap_or_default(),
                    kind: parts.next().unwrap_or_default(),
                    n,
                }
            })
            .collect()
    });
    Ok(JourneyInput {
        convs,
        empties,
        sessions_captured,
    })
}

#[cfg(test)]
#[path = "rental_journey_metrics_tests.rs"]
mod tests;

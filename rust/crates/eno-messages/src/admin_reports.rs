//! `src/lib/admin-reports.ts`; unit `area:admin-ai-review#1`, note `area-admin-ai-review-1.md`.
//!
//! What an admin sees beside a report: who filed it, the thread to read, and whom or what it is about. A few queries for a whole page of
//! reports, never one for each.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use eno_db::sqlx::{self, FromRow};
use eno_db::{Db, DbError, float15};
use js_compat::json;
use serde::Serialize;
use uuid::Uuid;

/// The columns of a report these readers need.
#[derive(Clone, Debug, Default)]
pub struct RawReport {
    pub id: String,
    pub reporter_profile_id: Option<Uuid>,
    pub listing_id: Option<String>,
    pub conversation_id: Option<String>,
    pub target_seller_id: Option<String>,
    pub target_profile_id: Option<Uuid>,
}

/// Who filed a report, with what an admin weighs it by.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reporter {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub trust_score: i32,
    pub strikes: i32,
    /// The storefront of this person, if there is one.
    pub seller_id: Option<String>,
}

/// It names a person.
impl std::fmt::Debug for Reporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reporter").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ReportContext {
    pub reporter_by_id: HashMap<Uuid, Reporter>,
    /// By report. No entry: there is no thread to show.
    pub convo_by_report_id: HashMap<String, String>,
}

/// JavaScript's truth of a text column.
fn filled(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

fn distinct<T: Eq + Hash>(values: impl Iterator<Item = T>) -> Vec<T> {
    values.collect::<HashSet<T>>().into_iter().collect()
}

fn texts<'a>(
    reports: impl IntoIterator<Item = &'a RawReport>,
    of: impl Fn(&'a RawReport) -> Option<&'a String>,
) -> Vec<&'a str> {
    distinct(reports.into_iter().filter_map(|report| filled(of(report))))
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReporterRow {
    id: Uuid,
    display_name: Option<String>,
    email: Option<String>,
    trust_score: i32,
    false_report_strikes: i32,
}

/// `reportContext`: who filed each report, and the thread to link.
///
/// # Errors
/// When the database fails.
pub async fn report_context(db: &Db, reports: &[RawReport]) -> Result<ReportContext, DbError> {
    let ids = distinct(reports.iter().filter_map(|r| r.reporter_profile_id));
    let (profiles, sellers) = if ids.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        let profiles = sqlx::query_as::<_, ReporterRow>(
            r#"SELECT id, "displayName", email, "trustScore", "falseReportStrikes" FROM "Profile" WHERE id = ANY($1)"#,
        )
        .bind(&ids)
        .fetch_all(db);
        // One person owns one storefront at most.
        let sellers = sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT "ownerId", id FROM "Seller" WHERE "ownerId" = ANY($1)"#,
        )
        .bind(&ids)
        .fetch_all(db);
        tokio::try_join!(profiles, sellers)?
    };
    let mut seller_of: HashMap<Uuid, String> = sellers.into_iter().collect();
    let reporter_by_id = profiles.into_iter().map(|row| {
        let name = filled(row.display_name.as_ref()).or(filled(row.email.as_ref()));
        let reporter = Reporter {
            id: row.id,
            name: name.unwrap_or("Unknown").to_owned(),
            email: row.email,
            trust_score: row.trust_score,
            strikes: row.false_report_strikes,
            seller_id: seller_of.remove(&row.id),
        };
        (row.id, reporter)
    });
    Ok(ReportContext {
        reporter_by_id: reporter_by_id.collect(),
        convo_by_report_id: linked_conversations(db, reports).await?,
    })
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ThreadRow {
    id: String,
    buyer_profile_id: Uuid,
    listing_id: Option<String>,
    seller_id: String,
}

/// The half of [`report_context`] about threads. A report from a chat names its thread, which is not checked to exist. For another one it is
/// the reporter's own thread on the listing, or else with the reported shop.
///
/// # Errors
/// When the database fails.
pub async fn linked_conversations(
    db: &Db,
    reports: &[RawReport],
) -> Result<HashMap<String, String>, DbError> {
    let mut linked = HashMap::new();
    let mut open: Vec<(&RawReport, Uuid)> = Vec::new();
    for report in reports {
        let about = filled(report.listing_id.as_ref()).or(filled(report.target_seller_id.as_ref()));
        if let Some(thread) = filled(report.conversation_id.as_ref()) {
            linked.insert(report.id.clone(), thread.to_owned());
        } else if let (Some(reporter), Some(_)) = (report.reporter_profile_id, about) {
            open.push((report, reporter));
        }
    }
    if open.is_empty() {
        return Ok(linked);
    }
    let asked = || open.iter().map(|(report, _)| *report);
    // TypeScript names no order, and the last thread with a shop wins: here that is always the one with the highest id.
    let threads: Vec<ThreadRow> = sqlx::query_as(
        r#"SELECT id, "buyerProfileId", "listingId", "sellerId" FROM "Conversation"
             WHERE "buyerProfileId" = ANY($1) AND ("listingId" = ANY($2) OR "sellerId" = ANY($3)) ORDER BY id"#,
    )
    .bind(distinct(open.iter().map(|(_, reporter)| *reporter)))
    .bind(texts(asked(), |report| report.listing_id.as_ref()))
    .bind(texts(asked(), |report| report.target_seller_id.as_ref()))
    .fetch_all(db)
    .await?;
    let (mut by_listing, mut by_seller) = (HashMap::new(), HashMap::new());
    for thread in &threads {
        let buyer = thread.buyer_profile_id;
        if let Some(listing) = &thread.listing_id {
            by_listing.insert((buyer, listing.as_str()), &thread.id);
        }
        by_seller.insert((buyer, thread.seller_id.as_str()), &thread.id);
    }
    for (report, buyer) in open {
        let on_listing =
            filled(report.listing_id.as_ref()).and_then(|l| by_listing.get(&(buyer, l)));
        let with_shop =
            || filled(report.target_seller_id.as_ref()).and_then(|s| by_seller.get(&(buyer, s)));
        if let Some(thread) = on_listing.or_else(with_shop) {
            linked.insert(report.id.clone(), (*thread).clone());
        }
    }
    Ok(linked)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    Listing,
    Account,
    Chat,
    /// A report on a review or a help post: no person and no shop. Made by the page, never by [`target_context`].
    Content,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TargetListing {
    pub id: String,
    pub title: String,
    pub price: f64,
    pub currency: String,
    pub image: Option<String>,
    pub category: String,
    pub location: String,
}

/// The reported party, as an admin sees it before a penalty.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub kind: TargetKind,
    pub name: String,
    pub trust_score: Option<i32>,
    pub trust_tier: Option<String>,
    pub seller_id: Option<String>,
    /// Who can be written to. None: a guest, who cannot be reached.
    pub profile_id: Option<Uuid>,
    pub is_guest: bool,
    pub listing: Option<TargetListing>,
}

/// It names a person.
impl std::fmt::Debug for TargetInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TargetInfo")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// The first picture. A first element that is no text is none; no writer makes one.
fn first_image(images: &str) -> Option<String> {
    let first = json::parse(images).ok()?.get(0)?.as_str()?.to_owned();
    Some(first).filter(|image| !image.is_empty())
}

/// `reportTargetKey`: whom or what a report is about, to count the reports on one target.
#[must_use]
pub fn report_target_key(r: &RawReport) -> String {
    if let Some(profile) = r.target_profile_id {
        return profile.to_string();
    }
    filled(r.target_seller_id.as_ref())
        .or(filled(r.listing_id.as_ref()))
        .unwrap_or(&r.id)
        .to_owned()
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SellerRow {
    seller_id: String,
    seller_name: String,
    owner_id: Option<Uuid>,
    trust_score: i32,
    trust_tier: String,
}

#[derive(FromRow)]
struct ListingRow {
    id: String,
    title: String,
    price: f64,
    currency: String,
    images: String,
    location: String,
    category: String,
    #[sqlx(flatten)]
    seller: SellerRow,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ProfileRow {
    id: Uuid,
    display_name: Option<String>,
    email: Option<String>,
    trust_score: i32,
    trust_tier: String,
}

async fn listings(db: &Db, ids: Vec<&str>) -> Result<HashMap<String, ListingRow>, DbError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<ListingRow> = sqlx::query_as(
        r#"SELECT l.id, l.title, l.price, l.currency, l.images, l.location, c.name AS category, s.id AS "sellerId", s.name AS "sellerName",
               s."ownerId", s."trustScore", s."trustTier"
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

async fn sellers(db: &Db, ids: Vec<&str>) -> Result<HashMap<String, SellerRow>, DbError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<SellerRow> = sqlx::query_as(
        r#"SELECT id AS "sellerId", name AS "sellerName", "ownerId", "trustScore", "trustTier" FROM "Seller" WHERE id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let rows = rows.into_iter().map(|row| (row.seller_id.clone(), row));
    Ok(rows.collect())
}

async fn profiles(db: &Db, ids: Vec<Uuid>) -> Result<HashMap<Uuid, ProfileRow>, DbError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<ProfileRow> = sqlx::query_as(
        r#"SELECT id, "displayName", email, "trustScore", "trustTier" FROM "Profile" WHERE id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

/// A shop, or what is said where its row is gone.
fn shop(kind: TargetKind, row: Option<&SellerRow>, unknown: &str) -> TargetInfo {
    let name = row.and_then(|row| filled(Some(&row.seller_name)));
    let owner = row.and_then(|row| row.owner_id);
    TargetInfo {
        kind,
        name: name.unwrap_or(unknown).to_owned(),
        trust_score: row.map(|row| row.trust_score),
        trust_tier: row.map(|row| row.trust_tier.clone()),
        seller_id: row.map(|row| row.seller_id.clone()),
        profile_id: owner,
        is_guest: owner.is_none(),
        listing: None,
    }
}

/// `targetContext`: the reported party of every report, by report. A listing comes before the shop, the shop before the person.
///
/// # Errors
/// When the database fails.
pub async fn target_context(
    db: &Db,
    reports: &[RawReport],
) -> Result<HashMap<String, TargetInfo>, DbError> {
    let people = distinct(reports.iter().filter_map(|r| r.target_profile_id));
    let (listings, sellers, profiles) = tokio::try_join!(
        listings(db, texts(reports, |r| r.listing_id.as_ref())),
        sellers(db, texts(reports, |r| r.target_seller_id.as_ref())),
        profiles(db, people),
    )?;
    let target = |report: &RawReport| {
        let kind = match filled(report.conversation_id.as_ref()) {
            Some(_) => TargetKind::Chat,
            None => TargetKind::Account,
        };
        if let Some(id) = filled(report.listing_id.as_ref()) {
            let row = listings.get(id);
            let seller = row.map(|row| &row.seller);
            return TargetInfo {
                listing: row.map(|row| TargetListing {
                    id: row.id.clone(),
                    title: row.title.clone(),
                    price: float15(row.price),
                    currency: row.currency.clone(),
                    image: first_image(&row.images),
                    category: row.category.clone(),
                    location: row.location.clone(),
                }),
                ..shop(TargetKind::Listing, seller, "Unknown seller")
            };
        }
        if let Some(id) = filled(report.target_seller_id.as_ref()) {
            return TargetInfo {
                seller_id: Some(id.to_owned()),
                ..shop(kind, sellers.get(id), "Unknown storefront")
            };
        }
        let Some(id) = report.target_profile_id else {
            return shop(TargetKind::Account, None, "Unknown");
        };
        let row = profiles.get(&id);
        let name =
            row.and_then(|row| filled(row.display_name.as_ref()).or(filled(row.email.as_ref())));
        TargetInfo {
            kind,
            name: name.unwrap_or("Unknown user").to_owned(),
            trust_score: row.map(|row| row.trust_score),
            trust_tier: row.map(|row| row.trust_tier.clone()),
            seller_id: None,
            profile_id: Some(id),
            is_guest: false,
            listing: None,
        }
    };
    let targets = reports.iter().map(|r| (r.id.clone(), target(r)));
    Ok(targets.collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "admin_reports_tests.rs"]
mod tests;

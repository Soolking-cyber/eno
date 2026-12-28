//! `src/lib/listing-analytics.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! Views and leads of a shop's listings by day, for `GET /api/v1/analytics/listings` and the MCP tool. A job stores the running totals once a
//! day; the figures here are the differences between two stored days.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::pagination::{build_page, parse_page};
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use js_compat::date::{parse, to_iso_string};
use js_compat::url::Query;
use serde::Deserialize;
use serde::Serialize;

const DAY_MS: i64 = 86_400_000;
const MAX_RANGE_DAYS: i64 = 92;
const DEFAULT_RANGE_DAYS: i64 = 30;
/// The first day JavaScript can name, counted from 1970.
const FIRST_DAY: i64 = -100_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyFigures {
    pub day: String,
    pub views: i64,
    pub leads: i64,
}

/// One listing. `views_total` and `leads_total` are today's totals; a day nothing was stored for is not in `daily`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsListingRow {
    pub id: String,
    pub external_id: Option<String>,
    pub title: String,
    pub status: String,
    pub views_total: i64,
    pub leads_total: i64,
    pub daily: Vec<DailyFigures>,
}

/// `from` lies behind `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidRange;

impl InvalidRange {
    pub const CODE: &'static str = "invalid_input";
    pub const MESSAGE: &'static str = "`from` must be on or before `to`.";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsRange {
    pub from: String,
    pub to: String,
}

/// The answer, its keys in this order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsReply {
    pub range: AnalyticsRange,
    pub listings: Vec<AnalyticsListingRow>,
    pub next_cursor: Option<String>,
}

/// As the visitor wrote them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnalyticsOpts {
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<String>,
    pub cursor: Option<String>,
}

/// Days since 1970. What cannot be read counts as not given.
///
/// A deliberate difference: a NUL or a `(` that is never closed hides the added time from Bun, so it still reads `2026-01-05 (` and
/// `Jan 5 2026 (`. Here they count as not given.
fn parse_day(text: Option<&str>) -> Option<i64> {
    let text = text.filter(|text| !text.is_empty())?;
    let ms = parse(&format!("{text}T00:00:00Z")).ok()?;
    // Whole days, and at most 100 million of them.
    (!ms.is_nan()).then(|| (ms as i64).div_euclid(DAY_MS))
}

/// The first ten characters of the moment, also for a year of more digits.
fn iso_day(day: i64) -> String {
    let iso = to_iso_string((day * DAY_MS) as f64).unwrap_or_default();
    iso.get(..10).unwrap_or_default().to_owned()
}

/// The first and the last day, at most 93 of them.
fn range(o: &AnalyticsOpts, today: i64) -> Result<(i64, i64), InvalidRange> {
    let to = parse_day(o.to.as_deref()).unwrap_or(today);
    let from =
        parse_day(o.from.as_deref()).unwrap_or_else(|| (to - DEFAULT_RANGE_DAYS).max(FIRST_DAY));
    if from > to {
        return Err(InvalidRange);
    }
    Ok((from.max(to - MAX_RANGE_DAYS), to))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ListingRow {
    id: String,
    title: String,
    status: String,
    views: i32,
    contact_count: i32,
    external_id: Option<String>,
}

/// The running totals at the end of a day.
#[derive(Clone, Copy, Debug)]
struct Snapshot {
    day: i64,
    views: i64,
    leads: i64,
}

/// `stored`: one listing's days, the oldest first. The first of all has nothing before it, so its figures are 0.
fn daily(stored: &[Snapshot], from: i64) -> Vec<DailyFigures> {
    let mut before: Option<Snapshot> = None;
    let mut out = Vec::new();
    for now in stored {
        if now.day >= from {
            let gained = |total: fn(&Snapshot) -> i64| {
                before.map_or(0, |before| (total(now) - total(&before)).max(0))
            };
            out.push(DailyFigures {
                day: iso_day(now.day),
                views: gained(|s| s.views),
                leads: gained(|s| s.leads),
            });
        }
        before = Some(*now);
    }
    out
}

/// # Errors
/// Inside: the visitor's range is no range. Outside: the database.
pub async fn get_listing_analytics(
    db: &Db,
    seller: &str,
    o: AnalyticsOpts,
) -> Result<Result<AnalyticsReply, InvalidRange>, DbError> {
    let today = DbTime::now().millis().div_euclid(DAY_MS);
    analytics_on(db, seller, &o, today).await
}

async fn analytics_on(
    db: &Db,
    seller: &str,
    o: &AnalyticsOpts,
    today: i64,
) -> Result<Result<AnalyticsReply, InvalidRange>, DbError> {
    let (from, to) = match range(o, today) {
        Ok(range) => range,
        Err(invalid) => return Ok(Err(invalid)),
    };
    let mut query = Query::default();
    if let Some(limit) = &o.limit {
        query.set("limit", limit);
    }
    if let Some(cursor) = &o.cursor {
        query.set("cursor", cursor);
    }
    let page = parse_page(&query);

    let mut listings = QueryBuilder::<Postgres>::new(
        r#"SELECT id, title, status, views, "contactCount", "externalId" FROM "Listing" WHERE "sellerId" = "#,
    );
    listings.push_bind(seller);
    listings.push(" AND status <> ").push_bind(LISTING_REMOVED);
    if let Some(cursor) = &page.cursor {
        listings
            .push(r#" AND id <= (SELECT id FROM "Listing" WHERE id = "#)
            .push_bind(cursor)
            .push(")");
    }
    listings
        .push(" ORDER BY id DESC LIMIT ")
        .push_bind(page.take());
    if page.cursor.is_some() {
        // As Prisma pages: the first row is taken for the cursor's own.
        listings.push(" OFFSET 1");
    }
    let rows: Vec<ListingRow> = listings.build_query_as().fetch_all(db).await?;
    let (rows, next_cursor) = build_page(rows, page.limit, |row| &row.id);

    let mut stored: HashMap<String, Vec<Snapshot>> = HashMap::new();
    if !rows.is_empty() {
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        let days = sqlx::query_as::<_, (String, i32, i32, i32)>(
            r#"SELECT "listingId", day - DATE '1970-01-01', views, leads FROM "ListingDailyStat"
               WHERE "listingId" = ANY($1) AND day BETWEEN DATE '1970-01-01' + $2::int AND DATE '1970-01-01' + $3::int
               ORDER BY "listingId", day"#,
        )
        .bind(&ids)
        .bind(from - 1)
        .bind(to)
        .fetch_all(db)
        .await?;
        for (listing, day, views, leads) in days {
            stored.entry(listing).or_default().push(Snapshot {
                day: day.into(),
                views: views.into(),
                leads: leads.into(),
            });
        }
    }

    let listings = rows.into_iter().map(|row| AnalyticsListingRow {
        daily: daily(stored.get(&row.id).map_or(&[], Vec::as_slice), from),
        id: row.id,
        external_id: row.external_id,
        title: row.title,
        status: row.status,
        views_total: row.views.into(),
        leads_total: row.contact_count.into(),
    });
    Ok(Ok(AnalyticsReply {
        range: AnalyticsRange {
            from: iso_day(from),
            to: iso_day(to),
        },
        listings: listings.collect(),
        next_cursor,
    }))
}

/// Stores today's totals of every public listing, over those of an earlier run today. Answers how many.
///
/// ⛔ A failure must reach the job: swallowed, a missing day looks like a day without visitors.
///
/// # Errors
/// The database.
pub async fn rollup_listing_daily_stats(db: &Db) -> Result<u64, DbError> {
    let done = sqlx::query(
        r#"INSERT INTO "ListingDailyStat" ("id", "listingId", "day", "views", "leads", "createdAt")
           SELECT gen_random_uuid()::text, "id", CURRENT_DATE, "views", "contactCount", now()
           FROM "Listing" WHERE "verified" = true AND "status" = 'active'
           ON CONFLICT ("listingId", "day") DO UPDATE SET "views" = EXCLUDED."views", "leads" = EXCLUDED."leads""#,
    )
    .execute(db.one_write())
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
#[path = "listing_analytics_tests.rs"]
mod tests;

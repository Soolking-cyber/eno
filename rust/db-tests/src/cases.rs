//! The benchmark's cases. `scripts/db-gate/bench/prisma-worker.ts` has the same ones in Prisma.

use eno_db::{BoxFuture, Db, DbError, DbTime, Window, cuid, sqlx, sqlx::types::Uuid};
use eno_geo::{Area, Backend, Stored, Unavailable};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::rows::{Card, Listing};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    /// Sellers and the category every public read leaves out (`scopedListingWhere`).
    pub desk: Vec<String>,
    pub teachers: String,
    pub listing: Vec<String>,
    pub cards: Vec<Vec<String>>,
    pub seller: Vec<String>,
    pub category: Vec<(String, String, f64, f64)>,
    pub outline: Vec<String>,
    pub districts: Vec<Vec<String>>,
    pub wards: Vec<Vec<String>>,
    pub keep: Vec<(String, Option<String>)>,
    pub limiter: Vec<String>,
    pub write: Vec<(String, f64, f64)>,
}

fn json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Runs one case and hands its rows back, unconverted work included in the caller's clock.
pub async fn run(db: &Db, p: &Params, case: &str, k: usize) -> Result<Rows, DbError> {
    Ok(match case {
        "listing" => Rows::Listing(
            sqlx::query_file_as!(
                Listing,
                "sql/listing.sql",
                p.listing[k % p.listing.len()],
                &p.desk
            )
            .fetch_optional(db)
            .await?
            .map(Box::new),
        ),
        "cards" => Rows::Cards(
            sqlx::query_file_as!(
                Card,
                "sql/cards.sql",
                &p.cards[k % p.cards.len()],
                &p.desk,
                p.teachers
            )
            .fetch_all(db)
            .await?,
        ),
        "cards-split" => Rows::Count(split_cards(db, p, &p.cards[k % p.cards.len()]).await?),
        "seller" => Rows::Cards(
            sqlx::query_file_as!(
                Card,
                "sql/seller_listings.sql",
                p.seller[k % p.seller.len()],
                &p.desk,
                p.teachers
            )
            .fetch_all(db)
            .await?,
        ),
        "category" => {
            let (category, kind, low, high) = &p.category[k % p.category.len()];
            Rows::Cards(
                sqlx::query_file_as!(
                    Card,
                    "sql/category.sql",
                    category,
                    kind,
                    low,
                    high,
                    &p.desk,
                    p.teachers
                )
                .fetch_all(db)
                .await?,
            )
        }
        "trip" => {
            let one = sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
                .fetch_one(db)
                .await?;
            Rows::Json(json!(one))
        }
        // The plan and the server's time only: the macros cannot switch statement keeping off.
        "category-unnamed" => {
            let (category, kind, low, high) = &p.category[k % p.category.len()];
            let rows = sqlx::query(include_str!("../sql/category.sql"))
                .persistent(false)
                .bind(category)
                .bind(kind)
                .bind(low)
                .bind(high)
                .bind(&p.desk)
                .bind(&p.teachers)
                .fetch_all(db)
                .await?;
            Rows::Count(rows.len())
        }
        // The routes' own functions, reading the outline as JSON included.
        "outline" => {
            let row = db.outline(&p.outline[k % p.outline.len()]).await;
            Rows::Outlines(row.map_err(gone)?.into_iter().map(drawn).collect())
        }
        "districts" => outlines(db, &p.districts[k % p.districts.len()]).await?,
        "wards" => {
            let rows = db.outlines(&p.wards[k % p.wards.len()]).await;
            Rows::Circles(
                rows.map_err(gone)?
                    .iter()
                    .filter_map(Stored::area)
                    .collect(),
            )
        }
        "wards-rows" => outlines(db, &p.wards[k % p.wards.len()]).await?,
        "keep" => {
            let (key, outline) = p.keep[k % p.keep.len()].clone();
            db.keep(&key, outline).await.map_err(gone)?;
            Rows::Json(json!({ "ok": true }))
        }
        "limiter" => {
            let r = db
                .rate_limit(
                    "bench-rs",
                    &p.limiter[k % p.limiter.len()],
                    1_000_000,
                    Window::minutes(10),
                )
                .await;
            Rows::Json(json!({ "success": r.success, "limit": r.limit }))
        }
        "write" => {
            let (id, old, new) = p.write[k % p.write.len()].clone();
            let (from, to) = if (k / p.write.len()).is_multiple_of(2) {
                (old, new)
            } else {
                (new, old)
            };
            change_price(db, id, from, to).await?;
            Rows::Json(json!({ "ok": true }))
        }
        other => Rows::Json(json!({ "unknown": other })),
    })
}

/// The reason is in the log of the crate, which nobody reads here.
fn gone(_: Unavailable) -> DbError {
    sqlx::Error::RowNotFound.into()
}

/// With the outline as it goes into an answer.
fn drawn(row: Stored) -> (Stored, String) {
    let json = row.json();
    (row, json)
}

async fn outlines(db: &Db, keys: &[String]) -> Result<Rows, DbError> {
    let rows = db.outlines(keys).await.map_err(gone)?;
    Ok(Rows::Outlines(rows.into_iter().map(drawn).collect()))
}

pub enum Rows {
    Outlines(Vec<(Stored, String)>),
    Circles(Vec<Area>),
    Listing(Option<Box<Listing>>),
    Cards(Vec<Card>),
    Count(usize),
    Json(Value),
}

impl Rows {
    pub fn json(&self) -> Value {
        match self {
            Self::Listing(row) => json(row),
            Self::Cards(rows) => json(rows),
            Self::Count(n) => json!(n),
            Self::Outlines(rows) => {
                let row = |(r, outline): &(Stored, String)| {
                    let outline: Value = serde_json::from_str(outline).unwrap_or(Value::Null);
                    json!({ "key": r.key, "geojson": outline, "found": r.found })
                };
                rows.iter().map(row).collect()
            }
            Self::Circles(areas) => json(areas),
            Self::Json(value) => value.clone(),
        }
    }
}

/// An edit of the price as `updateListingCore` stores it: the history row and the listing, or neither.
async fn change_price(db: &Db, id: String, old: f64, new: f64) -> Result<(), DbError> {
    db.transaction(move |tx| -> BoxFuture<'_, Result<(), DbError>> {
        Box::pin(async move {
            let now = DbTime::now();
            sqlx::query!(
                r#"INSERT INTO "PriceChange" (id, "listingId", "oldPrice", "newPrice", "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
                cuid(), id, old, new, now as DbTime
            )
            .execute(&mut **tx)
            .await?;
            let updated = sqlx::query!(
                r#"UPDATE "Listing" SET price = $2, "previousPrice" = $3, "priceDropAt" = $4, "updatedAt" = $4
                    WHERE id = $1 AND status <> 'removed'"#,
                id, new, old, now as DbTime
            )
            .execute(&mut **tx)
            .await?
            .rows_affected();
            if updated == 0 {
                return Err(sqlx::Error::RowNotFound.into());
            }
            Ok(())
        })
    })
    .await
}

/// The cards with Prisma's own four statements, one per table, to see what the single join is worth.
async fn split_cards(db: &Db, p: &Params, ids: &[String]) -> Result<usize, DbError> {
    let rows = sqlx::query_file!("sql/split_listings.sql", ids, &p.desk, p.teachers)
        .fetch_all(db)
        .await?;
    let mut categories: Vec<String> = rows.iter().map(|r| r.category_id.clone()).collect();
    categories.sort_unstable();
    categories.dedup();
    let categories = sqlx::query_file!("sql/split_categories.sql", &categories)
        .fetch_all(db)
        .await?;
    let mut sellers: Vec<String> = rows.iter().map(|r| r.seller_id.clone()).collect();
    sellers.sort_unstable();
    sellers.dedup();
    let sellers = sqlx::query_file!("sql/split_sellers.sql", &sellers)
        .fetch_all(db)
        .await?;
    let owners: Vec<Uuid> = sellers.iter().filter_map(|s| s.owner_id).collect();
    let owners = sqlx::query_file!("sql/split_owners.sql", &owners)
        .fetch_all(db)
        .await?;
    Ok(rows.len() + categories.len() + sellers.len() + owners.len())
}

//! `src/lib/core/trending-rail.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! The rails of the home page: the best rows of the catalogue, from which `diversify_rail` chooses a few that differ. Two reads, a narrow one
//! of many rows and a whole one of the few that were chosen: a whole row carries its description and its search text.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_base::eno_run_sellers::ENO_RUN_SELLER_IDS;
use eno_base::listing_where::{
    Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test, push_order,
};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime};
use serde_json::Value;

use crate::categories::scope_of;
use crate::feed_diversity::{
    Diversifiable, RailOptions, RailRow, crowding_sellers, diversify_rail,
};
use crate::rail_listing::rail_listing;
use crate::serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, safe_parse, serialize_listing};

const LIMIT: usize = 16;
/// The home page draws only these, for its first paint. [`LIMIT`] stays for the job that checks the photos.
pub const HOME_TRENDING_TAKE: i64 = 12;
/// Trending chooses from this many.
const POOL: usize = 96;
/// With fewer live rows the rail would repeat the feed card for card, so it hides.
const MIN_POOL: i64 = 24;
/// Two cards a seat, as [`RailOptions::new`].
const PER_SEAT: usize = 2;

const fn highest(column: OrderColumn) -> ListingOrder {
    ListingOrder {
        column,
        descending: true,
    }
}

pub const TRENDING_ORDER: [ListingOrder; 3] = [
    highest(OrderColumn::RankScore),
    highest(OrderColumn::Views),
    highest(OrderColumn::Id),
];

fn text(value: &str) -> Scalar {
    Scalar::Text(value.to_owned())
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

/// `inAppOnly`: only what is dealt on eno.
fn in_app_only(r#where: ListingWhere) -> ListingWhere {
    let sellers = ENO_RUN_SELLER_IDS.iter().map(|id| text(id)).collect();
    ListingWhere::And(vec![
        r#where,
        ListingWhere::Or(vec![
            is(Column::AffiliateUrl, Test::Null),
            is(Column::AffiliateUrl, Test::Equals(text(""))),
        ]),
        is(Column::SellerId, Test::NotIn(sellers)),
    ])
}

/// `scopedListingWhere`: the rows of the other site's desks and the teachers stay out. Twice is the same as once.
async fn scoped(
    scope: &EditionScope,
    memo: &RequestMemo,
    r#where: ListingWhere,
) -> Result<ListingWhere, Error> {
    let scope = scope.scoped_listing(Some(memo), false).await;
    Ok(scope
        .map_err(|error| Error::Other(error.to_string()))?
        .and_onto(r#where))
}

/// What choosing needs of a row.
struct Pick {
    id: String,
    seller_id: String,
    subcategory_slug: Option<String>,
    cover: Option<String>,
    brand_slug: Option<String>,
    model: Option<String>,
}

type Narrow = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

impl From<Narrow> for Pick {
    fn from((id, seller_id, subcategory_slug, images, brand_slug, model): Narrow) -> Self {
        let cover =
            safe_parse(Some(&images)).and_then(|images| images.get(0)?.as_str().map(str::to_owned));
        Self {
            id,
            seller_id,
            subcategory_slug,
            cover,
            brand_slug,
            model,
        }
    }
}

impl Diversifiable for Pick {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.subcategory_slug.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        None
    }
    fn condition(&self) -> Option<&str> {
        None
    }
    fn category_slug(&self) -> Option<&str> {
        None
    }
}

impl RailRow for Pick {
    fn cover(&self) -> Option<&str> {
        self.cover.as_deref()
    }
    fn brand_slug(&self) -> Option<&str> {
        self.brand_slug.as_deref()
    }
    fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
}

async fn narrow(
    db: &Db,
    r#where: &ListingWhere,
    order_by: &[ListingOrder],
    pool: usize,
) -> Result<Vec<Pick>, DbError> {
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT l.id, l."sellerId", l."subcategorySlug", l.images, l."brandSlug", l.model FROM "Listing" l WHERE "#,
    );
    r#where.push_sql(&mut sql, "l");
    push_order(&mut sql, "l", order_by);
    sql.push(" LIMIT ")
        .push_bind(i64::try_from(pool).unwrap_or(i64::MAX));
    let rows: Vec<Narrow> = sql.build_query_as().fetch_all(db).await?;
    Ok(rows.into_iter().map(Pick::from).collect())
}

/// The rail's choice: `take` ids out of the best `pool`, in the order of the rail. `scoped` is what the edition's scope made of a filter, or
/// narrower. `exclude_ids`: what the page shows already; it leaves the pool BEFORE the rail chooses, else the rail comes out short.
///
/// # Errors
/// The database's.
pub async fn pick_rail_ids(
    cx: &Cx,
    scoped: &ListingWhere,
    order_by: &[ListingOrder],
    pool: usize,
    take: usize,
    exclude_ids: Option<&[String]>,
) -> Result<Vec<String>, Error> {
    let exclude: HashSet<&str> = exclude_ids
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    let mut candidates = narrow(&cx.db, scoped, order_by, pool).await?;
    // ⛔ One seller may not be the whole pool. Only a full pool has more rows behind it.
    let full = candidates.len() == pool;
    let mut have: HashSet<String> = HashSet::new();
    if full {
        have.extend(candidates.iter().map(|row| row.id.clone()));
    }
    candidates.retain(|row| !exclude.contains(row.id.as_str()));
    let crowding = if full {
        crowding_sellers(&candidates, take, PER_SEAT)
    } else {
        Vec::new()
    };
    let fill_capped = !crowding.is_empty();
    if fill_capped {
        let others = crowding.iter().map(|id| text(id)).collect();
        let others = ListingWhere::And(vec![
            scoped.clone(),
            is(Column::SellerId, Test::NotIn(others)),
        ]);
        let more = narrow(&cx.db, &others, order_by, pool).await?;
        candidates.extend(
            more.into_iter()
                .filter(|row| !have.contains(&row.id) && !exclude.contains(row.id.as_str())),
        );
    }
    let options = RailOptions {
        fill_capped,
        per_seat: Some(PER_SEAT),
        ..RailOptions::new(take)
    };
    let picked = diversify_rail(candidates, options);
    Ok(picked.into_iter().map(|row| row.id).collect())
}

/// The cards of a rail in the order it chose, as a JSON array of listings without their descriptions.
///
/// # Errors
/// The database's; when the desks of the other site cannot be found; a listing whose pictures are no list.
pub async fn diverse_rail_listings(
    cx: &Cx,
    r#where: &ListingWhere,
    order_by: &[ListingOrder],
    pool: usize,
    take: usize,
    exclude_ids: Option<&[String]>,
) -> Result<Value, Error> {
    let r#where = scoped(&scope_of(cx)?, &RequestMemo::new(), r#where.clone()).await?;
    cards(cx, r#where, order_by, pool, take, exclude_ids).await
}

async fn cards(
    cx: &Cx,
    scoped: ListingWhere,
    order_by: &[ListingOrder],
    pool: usize,
    take: usize,
    exclude_ids: Option<&[String]>,
) -> Result<Value, Error> {
    let picked = pick_rail_ids(cx, &scoped, order_by, pool, take, exclude_ids).await?;
    if picked.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    // The filter once more: a row may have left since it was chosen.
    let ids = picked.iter().map(|id| text(id)).collect();
    let chosen = ListingWhere::And(vec![scoped, is(Column::Id, Test::In(ids))]);
    let mut sql = QueryBuilder::<Postgres>::new(format!(
        "SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} WHERE "
    ));
    chosen.push_sql(&mut sql, "l");
    let rows: Vec<ListingRow> = sql
        .build_query_as()
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
    let mut rows: HashMap<String, ListingRow> =
        rows.into_iter().map(|row| (row.id.clone(), row)).collect();
    let now = DbTime::now();
    let card = |row: ListingRow| {
        let listing = serialize_listing(&row, now)
            .map_err(|_| Error::Other("a listing whose pictures are no list".to_owned()))?;
        Ok(serde_json::to_value(rail_listing(listing))?)
    };
    let cards = picked
        .iter()
        .filter_map(|id| rows.remove(id))
        .map(card)
        .collect::<Result<_, Error>>()?;
    Ok(Value::Array(cards))
}

/// "Trending now" for everybody: at most 16 public listings that are dealt on eno, and none at all while fewer than 24 are live.
///
/// # Errors
/// As [`diverse_rail_listings`].
pub async fn trending_rail_listings(
    cx: &Cx,
    exclude_ids: Option<&[String]>,
) -> Result<Value, Error> {
    let live = ListingWhere::And(vec![
        is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        is(Column::Status, Test::Equals(text("active"))),
    ]);
    let base = in_app_only(scoped(&scope_of(cx)?, &RequestMemo::new(), live).await?);
    // ⚠️ Is there a 24th row? A count of all of them took ~128 ms, and any other order sorts the catalogue first.
    let mut sql = QueryBuilder::<Postgres>::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
    base.push_sql(&mut sql, "l");
    sql.push(r#" ORDER BY l."rankScore" DESC LIMIT 1 OFFSET "#)
        .push_bind(MIN_POOL - 1);
    let last_needed: Option<String> = sql
        .build_query_scalar()
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
    if last_needed.is_none() {
        return Ok(Value::Array(Vec::new()));
    }
    cards(cx, base, &TRENDING_ORDER, POOL, LIMIT, exclude_ids).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "trending_rail_tests.rs"]
mod tests;

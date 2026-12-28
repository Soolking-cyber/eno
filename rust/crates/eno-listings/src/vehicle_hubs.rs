//! `src/lib/vehicle-hubs.ts`; unit `shared:lib#64`, note `shared-lib-64.md`.
//!
//! What the pages about renting a car or a motorbike in Ho Chi Minh City say: all live offers counted, and the best 24 as cards.
#![warn(unused, clippy::all, clippy::todo)]

use eno_ai::translate::localize_listing_titles;
use eno_base::thin_import::is_import;
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::sqlx::{FromRow, Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime, float15};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::c_category_category_data::push_scope;
use crate::serialize::{CARD_COLUMNS, CardRow, LISTING_FROM, serialize_listing_card};
use crate::vehicle_hub_stats::{
    Cohort, DistrictCount, HubRow, ModelLine, ModelRow, RentalPeriod, Shop, ShopLine, Source,
    attributes_of, bike_cohorts, car_cohorts, district_counts, model_lines, shop_lines,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VehicleHubKind {
    Car,
    Motorbike,
}

impl VehicleHubKind {
    const fn subcategory(self) -> &'static str {
        match self {
            Self::Car => "car-rental",
            Self::Motorbike => "motorbike-rental",
        }
    }
}

pub const HUB_GRID_SIZE: i64 = 24;
/// `districtCounts`: as good as all of them.
const DISTRICTS: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VehicleHubData {
    pub kind: VehicleHubKind,
    pub total: usize,
    pub cohorts: Vec<Cohort>,
    pub counts: IndexMap<&'static str, usize>,
    pub districts: Vec<DistrictCount>,
    pub sources: Vec<Source>,
    pub shops: Vec<ShopLine>,
    pub models: Vec<ModelLine>,
    pub linked: usize,
    pub last_change: Option<DbTime>,
    /// Cards as JSON, with their English titles.
    pub listings: Vec<Value>,
}

#[derive(Debug)]
pub enum HubError {
    Scope(ScopeError),
    Db(DbError),
    /// A card with pictures that are no list.
    Card(String),
}

impl std::fmt::Display for HubError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
            Self::Card(error) => write!(f, "a card of a vehicle hub: {error}"),
        }
    }
}

impl std::error::Error for HubError {}

impl From<ScopeError> for HubError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<eno_db::sqlx::Error> for HubError {
    fn from(error: eno_db::sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Read {
    id: String,
    price: f64,
    price_unit: String,
    attributes: Option<String>,
    title: String,
    district: Option<String>,
    updated_at: DbTime,
    external_id: Option<String>,
    affiliate_url: Option<String>,
    seller_id: String,
    seller_name: String,
    official_partner: bool,
    handle: Option<String>,
}

const READ_COLUMNS: &str = r#"l.id, l.price, l."priceUnit", l.attributes, l.title, l.district, l."updatedAt", l."externalId",
 l."affiliateUrl", s.id AS "sellerId", s.name AS "sellerName", s."officialPartner", h.handle"#;
const READ_FROM: &str = r#""Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
 LEFT JOIN "Handle" h ON h."sellerId" = s.id"#;
const COUNT_FROM: &str = r#""Listing" l JOIN "Category" c ON c.id = l."categoryId""#;

/// `hubWhere`, in the edition's scope.
fn select(
    columns: &str,
    from: &str,
    subcategory: &'static str,
    scope: &ListingScope,
) -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(format!(
        r#"SELECT {columns} FROM {from} WHERE l.verified AND l.status = 'active' AND c.slug = 'rentals'
 AND (l.city LIKE '%Hồ Chí Minh%' OR l.city ILIKE '%Ho Chi Minh%') AND l."subcategorySlug" = "#
    ));
    q.push_bind(subcategory);
    push_scope(&mut q, scope);
    q
}

async fn read(
    db: &Db,
    scope: &ListingScope,
    subcategory: &'static str,
) -> Result<Vec<Vehicle>, HubError> {
    let mut q = select(READ_COLUMNS, READ_FROM, subcategory, scope);
    q.push(" ORDER BY l.id");
    let rows: Vec<Read> = q.build_query_as().fetch_all(db).await?;
    Ok(rows.into_iter().map(Vehicle::from).collect())
}

struct Vehicle {
    row: HubRow,
    shop: Shop,
    imported: bool,
    linked: bool,
    updated_at: DbTime,
}

impl From<Read> for Vehicle {
    fn from(read: Read) -> Self {
        let row = HubRow {
            id: read.id,
            price: float15(read.price),
            price_unit: read.price_unit,
            attributes: attributes_of(read.attributes.as_deref()),
            title: read.title,
            district: read.district,
        };
        let href = match read.handle {
            Some(handle) => format!("/{handle}"),
            None => format!("/sellers/{}", read.seller_id),
        };
        Self {
            row: row.trusted(read.official_partner, read.attributes.as_deref()),
            imported: is_import(read.external_id.as_deref()),
            linked: read.affiliate_url.is_some_and(|url| !url.is_empty()),
            updated_at: read.updated_at,
            shop: Shop {
                name: read.seller_name,
                href,
                partner: read.official_partner,
            },
        }
    }
}

async fn cards(
    db: &Db,
    scope: &ListingScope,
    subcategory: &'static str,
) -> Result<Vec<CardRow>, HubError> {
    let mut q = select(CARD_COLUMNS, LISTING_FROM, subcategory, scope);
    q.push(r#" ORDER BY l."rankScore" DESC, l.id DESC LIMIT "#);
    q.push_bind(HUB_GRID_SIZE);
    Ok(q.build_query_as().fetch_all(db).await?)
}

/// # Errors
/// When the edition's scope cannot be resolved, the database fails, or a card cannot be read.
pub async fn load_vehicle_hub(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    kind: VehicleHubKind,
    now: DbTime,
) -> Result<VehicleHubData, HubError> {
    let scope = scope.scoped_listing(memo, false).await?;
    let ebikes = async {
        match kind {
            VehicleHubKind::Motorbike => read(db, &scope, "ebike-rental").await,
            VehicleHubKind::Car => Ok(Vec::new()),
        }
    };
    let (vehicles, raw, ebikes) = tokio::try_join!(
        read(db, &scope, kind.subcategory()),
        cards(db, &scope, kind.subcategory()),
        ebikes
    )?;
    let card = |row: &CardRow| {
        let card = serialize_listing_card(row, now).map_err(|e| HubError::Card(e.to_string()))?;
        serde_json::to_value(card).map_err(|e| HubError::Card(e.to_string()))
    };
    let raw = raw.iter().map(card).collect::<Result<Vec<_>, _>>()?;
    let listings = localize_listing_titles(db, raw, None).await;
    Ok(hub(kind, &vehicles, &ebikes, listings))
}

fn hub(
    kind: VehicleHubKind,
    vehicles: &[Vehicle],
    ebikes: &[Vehicle],
    listings: Vec<Value>,
) -> VehicleHubData {
    let rows: Vec<HubRow> = vehicles.iter().map(|v| v.row.clone()).collect();
    let mut sources: IndexMap<&str, Source> = IndexMap::new();
    for Vehicle { shop, linked, .. } in vehicles {
        let source = sources.entry(&shop.name).or_insert_with(|| Source {
            name: shop.name.clone(),
            count: 0,
            linked_count: 0,
        });
        source.count += 1;
        source.linked_count += usize::from(*linked);
    }
    let mut sources: Vec<Source> = sources.into_values().collect();
    sources.sort_by_key(|source| std::cmp::Reverse(source.count));

    let count = |takes: &dyn Fn(&HubRow) -> bool| rows.iter().filter(|r| takes(r)).count();
    let seats = |seats: &str| count(&|r| r.seats() == Some(seats));
    let gear = |gear: &str| count(&|r| r.transmission() == Some(gear));
    let counts = match kind {
        VehicleHubKind::Car => IndexMap::from([
            ("seats-4-5", seats("4") + seats("5")),
            ("seats-4", seats("4")),
            ("seats-5", seats("5")),
            ("seats-7", seats("7")),
            ("seats-9plus", seats("9plus")),
            ("vinfast", count(&HubRow::is_vinfast)),
        ]),
        VehicleHubKind::Motorbike => IndexMap::from([
            ("daily", count(&|r| r.day_price().is_some())),
            (
                "monthly",
                count(&|r| r.period() == Some(RentalPeriod::Monthly)),
            ),
            ("automatic", gear("automatic")),
            ("manual", gear("manual")),
        ]),
    };
    let models = match kind {
        VehicleHubKind::Car => Vec::new(),
        VehicleHubKind::Motorbike => model_lines(vehicles.iter().chain(ebikes).map(|v| ModelRow {
            row: &v.row,
            partner: v.shop.partner,
            imported: v.imported,
        })),
    };
    VehicleHubData {
        kind,
        total: rows.len(),
        cohorts: match kind {
            VehicleHubKind::Car => car_cohorts(&rows),
            VehicleHubKind::Motorbike => bike_cohorts(&rows),
        },
        counts,
        districts: district_counts(&rows, DISTRICTS),
        linked: sources.iter().map(|source| source.linked_count).sum(),
        sources,
        shops: shop_lines(vehicles.iter().map(|v| (&v.row, &v.shop))),
        models,
        last_change: vehicles.iter().map(|v| v.updated_at).max(),
        listings,
    }
}

/// How many are live now, for the sitemap.
///
/// # Errors
/// When the edition's scope cannot be resolved, or the database fails.
pub async fn vehicle_hub_live_count(
    db: &Db,
    scope: &EditionScope,
    kind: VehicleHubKind,
) -> Result<i64, HubError> {
    let scope = scope.scoped_listing(None, false).await?;
    let mut q = select("count(*)", COUNT_FROM, kind.subcategory(), &scope);
    Ok(q.build_query_scalar().fetch_one(db).await?)
}

/// `VEHICLE_HUB_KIND_BY_SLUG`
#[must_use]
pub fn vehicle_hub_kind_by_slug(slug: &str) -> Option<VehicleHubKind> {
    match slug {
        "car-rental-ho-chi-minh-city" | "thue-xe-tu-lai-tphcm" => Some(VehicleHubKind::Car),
        "motorbike-rental-ho-chi-minh-city" | "thue-xe-may-tphcm" => {
            Some(VehicleHubKind::Motorbike)
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "vehicle_hub_tests.rs"]
mod page_tests;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_base::edition::EditionConfig;
    use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::json;

    use super::*;
    use crate::live_brands::LiveBrands;

    /// `oracle/db2.ts` wrote the same rows. `{"$ago": seconds}` is a moment before `start`.
    async fn seed(admin: &mut PgConnection, rows: &Value, start: i64) {
        for table in ["Listing", "Handle", "Seller", "Profile", "Category"] {
            let sql = format!(r#"DELETE FROM "{table}""#);
            sqlx::query(AssertSqlSafe(sql))
                .execute(&mut *admin)
                .await
                .unwrap();
        }
        for (table, rows) in rows.as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let mut row = row.as_object().unwrap().clone();
                for value in row.values_mut() {
                    if let Some(ago) = value.get("$ago").and_then(Value::as_f64) {
                        *value = json!(DbTime::from_millis(start - (ago * 1000.0) as i64));
                    }
                }
                let columns: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
                );
                let row = Value::Object(row).to_string();
                sqlx::query(AssertSqlSafe(sql))
                    .bind(row)
                    .execute(&mut *admin)
                    .await
                    .unwrap();
            }
        }
    }

    fn lines(name: &str, kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_3_FULL").ok();
        let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
        let text = full.as_deref().unwrap_or(kept);
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
    async fn database() -> (Db, PgConnection) {
        let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        (
            Db::open(&config).unwrap(),
            PgConnection::connect(&url).await.unwrap(),
        )
    }

    /// Every number a float.
    fn plain(value: &Value) -> Value {
        match value {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(items) => items.iter().map(plain).collect(),
            Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), plain(v))).collect(),
            other => other.clone(),
        }
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_pages_and_brands_as_typescript() {
        let (db, mut admin) = database().await;
        let env = |name: &str| match name {
            "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
            "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
            _ => None,
        };
        let edition = EditionConfig::from_env(env).unwrap();
        let cases = lines(
            "hubs",
            include_str!("../tests/fixtures/shared-lib-3-hubs.jsonl"),
        );
        assert!(cases.len() > 9);
        for case in cases {
            let now = DbTime::from_millis(DbTime::now().millis() / 1000 * 1000).unwrap();
            seed(&mut admin, &case["seed"], now.millis()).await;
            let scope = EditionScope::new(db.clone(), &edition);
            let kind = if case["kind"] == "car" {
                VehicleHubKind::Car
            } else {
                VehicleHubKind::Motorbike
            };
            let hub = load_vehicle_hub(&db, &scope, None, kind, now)
                .await
                .map_or_else(
                    |_| json!("error"),
                    |hub| {
                        let mut said = json!(hub);
                        said["lastChange"] = json!(
                            hub.last_change
                                .map(|at| (now.millis() - at.millis()) / 1000)
                        );
                        let ids = hub.listings.iter().map(|card| card["id"].clone());
                        said["listings"] = ids.collect();
                        said
                    },
                );
            assert_eq!(plain(&hub), plain(&case["hub"]), "{}", case["seed"]);
            let live = vehicle_hub_live_count(&db, &scope, kind).await;
            assert_eq!(live.map_or(json!("error"), |n| json!(n)), case["live"]);
            let brands = LiveBrands::new(db.clone(), scope).live_brand_counts().await;
            assert_eq!(
                brands.map_or(json!("error"), |brands| json!(*brands)),
                case["brands"]
            );
        }
    }
}

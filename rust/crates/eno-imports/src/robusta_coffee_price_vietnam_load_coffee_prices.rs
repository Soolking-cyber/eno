//! `src/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices.ts`; unit `shared:app/[lang]/robusta-coffee-price-vietnam#1`, note `shared-app_lang_robusta-coffee-price-vietnam-1.md`.
//!
//! eno Trading's wholesale green-coffee lots priced per kilogram in đồng, each with its daily series from the `PriceChange`
//! audit. The TypeScript reads once per request with React's `cache`; here the caller loads once and passes the value on.

use std::collections::HashMap;

use crate::coffee_prices::{
    BAG_KG, CoffeeKind, DayPrice, ENO_TRADING_SELLER_ID, HISTORY_DAYS, PriceChange, coffee_kind,
    daily_series,
};
use eno_core::edition_scope::{ListingScope, ScopeError};
use eno_db::{Db, DbError, DbTime, float15};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoffeeLot {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub seller_name: String,
    pub kind: CoffeeKind,
    /// Đồng per kilogram, as listed.
    pub price: f64,
    pub per_bag: f64,
    pub per_tonne: f64,
    pub series: Vec<DayPrice>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoffeePriceList {
    pub lots: Vec<CoffeeLot>,
    /// The newest moment any lot's price was set: its last change, else its creation.
    pub priced_at: DbTime,
    /// The newest recorded price change of any lot.
    pub last_change_at: Option<DbTime>,
    /// When this list was read.
    pub read_at: DbTime,
}

/// The landing page's predicate (`/wholesale-green-coffee-vietnam`), one seller, kilogram prices, then the listing scope.
/// The id is the last sort key, so that equal prices have one order.
const LOTS: &str = r#"
SELECT l.id, l.title, l."titleVi", l.price, l.currency, l."createdAt", s.name
FROM "Listing" l
JOIN "Category" c ON c.id = l."categoryId"
JOIN "Seller" s ON s.id = l."sellerId"
WHERE l.verified = true AND l.status = 'active' AND c.slug = 'food-drink'
  AND l."subcategorySlug" = 'coffee-tea' AND l."listingType" = 'wholesale'
  AND l."sellerId" = $1 AND l."priceUnit" = 'VND/kg' AND l.price > 0
  AND ($2::text[] IS NULL OR l."sellerId" = ANY($2))
  AND ($3::text[] IS NULL OR l."sellerId" <> ALL($3))
  AND ($4::text IS NULL OR l."categoryId" <> $4)
ORDER BY l.price ASC, l.id ASC
LIMIT 60
"#;

/// Every change, not only the window's: the newest one dates the list even when it is older than the window.
const CHANGES: &str = r#"
SELECT "listingId", "oldPrice", "newPrice", "createdAt"
FROM "PriceChange"
WHERE "listingId" = ANY($1)
ORDER BY "createdAt" ASC, id ASC
"#;

/// `id, title, titleVi, price, currency, createdAt, seller name`.
type LotRow = (String, String, Option<String>, f64, String, DbTime, String);
/// `listingId, oldPrice, newPrice, createdAt`.
type ChangeRow = (String, f64, f64, DbTime);

enum Failure {
    Scope(ScopeError),
    Db(DbError),
    /// Where JavaScript throws a `RangeError`.
    Date,
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// `None` when the list could not be read, which is logged; a list with no lots is another answer.
///
/// `scope` is what `EditionScope::scoped_listing` answered, teachers excluded. It comes as a `Result` because a scope
/// that cannot be resolved is a failed read too.
pub async fn load_coffee_prices(
    db: &Db,
    scope: Result<ListingScope, ScopeError>,
    now: DbTime,
) -> Option<CoffeePriceList> {
    read(db, scope, now)
        .await
        .inspect_err(|failure| {
            let error: &dyn std::fmt::Debug = match failure {
                Failure::Scope(error) => error,
                Failure::Db(error) => error,
                Failure::Date => &"a date out of range",
            };
            tracing::error!(?error, "[coffee-prices] read failed");
        })
        .ok()
}

async fn read(
    db: &Db,
    scope: Result<ListingScope, ScopeError>,
    now: DbTime,
) -> Result<CoffeePriceList, Failure> {
    let scope = scope.map_err(Failure::Scope)?;
    let seller = scope.seller.as_ref();
    let rows: Vec<LotRow> = sqlx::query_as(LOTS)
        .bind(ENO_TRADING_SELLER_ID)
        .bind(seller.and_then(|s| s.r#in.as_deref()))
        .bind(seller.and_then(|s| s.not_in.as_deref()))
        .bind(scope.category_not.as_deref())
        .fetch_all(db)
        .await?;
    let changes: Vec<ChangeRow> = if rows.is_empty() {
        Vec::new()
    } else {
        let ids: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
        sqlx::query_as(CHANGES).bind(ids).fetch_all(db).await?
    };
    assemble(rows, changes, now).ok_or(Failure::Date)
}

/// The list from the rows of the two reads, each in its query's order.
fn assemble(rows: Vec<LotRow>, changes: Vec<ChangeRow>, now: DbTime) -> Option<CoffeePriceList> {
    let mut by_listing: HashMap<String, Vec<PriceChange>> = HashMap::new();
    for (listing, old_price, new_price, created_at) in changes {
        by_listing.entry(listing).or_default().push(PriceChange {
            old_price: float15(old_price),
            new_price: float15(new_price),
            created_at_ms: created_at.millis() as f64,
        });
    }

    let now_ms = now.millis() as f64;
    let mut priced_at = 0.0_f64;
    let mut last_change = 0.0_f64;
    let mut lots = Vec::new();
    for (id, title, title_vi, price, currency, created_at, seller_name) in rows {
        if !matches!(currency.as_str(), "" | "₫" | "VND") {
            continue;
        }
        let price = float15(price);
        let created_at_ms = created_at.millis() as f64;
        let changes = by_listing.remove(&id).unwrap_or_default();
        let changed = changes.last().map(|change| change.created_at_ms);
        if let Some(changed) = changed {
            last_change = last_change.max(changed);
        }
        priced_at = priced_at.max(changed.unwrap_or(created_at_ms));
        lots.push(CoffeeLot {
            kind: coffee_kind(&title),
            per_bag: price * BAG_KG as f64,
            per_tonne: price * 1000.0,
            series: daily_series(&changes, price, created_at_ms, now_ms, HISTORY_DAYS)?,
            id,
            title,
            title_vi,
            seller_name,
            price,
        });
    }

    // Zero counts as absent, as in JavaScript.
    let instant = |ms: f64| DbTime::from_millis(ms as i64);
    Some(CoffeePriceList {
        lots,
        priced_at: if priced_at == 0.0 {
            now
        } else {
            instant(priced_at)?
        },
        last_change_at: if last_change == 0.0 {
            None
        } else {
            Some(instant(last_change)?)
        },
        read_at: now,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use eno_core::edition_scope::{DeskResolutionError, SellerFilter};
    use eno_db::{DbConfig, RoleCheck};
    use js_compat::json::stringify;
    use serde::Deserialize;
    use sqlx::{Connection, PgConnection};

    use super::*;

    fn time(ms: i64) -> DbTime {
        DbTime::from_millis(ms).unwrap()
    }

    type Change = (f64, f64, i64);
    type Row = (
        String,
        String,
        Option<String>,
        f64,
        String,
        i64,
        String,
        Vec<Change>,
    );

    /// Each line (`oracle/pure.ts`) is `[now, rows, the TypeScript's JSON]`.
    #[test]
    fn assembles_as_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/robusta-coffee-prices.jsonl").lines() {
            let (now, input, expected): (i64, Vec<Row>, String) =
                serde_json::from_str(line).unwrap();
            let mut rows = Vec::new();
            let mut changes = Vec::new();
            for (id, title, title_vi, price, currency, created, seller, of_row) in input {
                for (old, new, at) in of_row {
                    changes.push((id.clone(), old, new, time(at)));
                }
                rows.push((id, title, title_vi, price, currency, time(created), seller));
            }
            // The second query orders by time across all lots.
            changes.sort_by_key(|change| change.3);
            let got = assemble(rows, changes, time(now)).unwrap();
            assert_eq!(stringify(&got).unwrap(), expected, "{line}");
            seen += 1;
        }
        eprintln!("{seen} cases");
        assert!(seen > 50);
    }

    /// `[in, notIn, teachers id]` of a listing scope.
    type Scope = (Option<Vec<String>>, Option<Vec<String>>, Option<String>);

    #[derive(Deserialize)]
    struct Case {
        name: String,
        now: i64,
        sql: Vec<usize>,
        after: Vec<String>,
        /// Null where the TypeScript could not resolve it.
        scope: Option<Scope>,
        out: String,
    }

    async fn run(admin: &mut PgConnection, sql: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(admin)
            .await
            .unwrap();
    }

    /// `oracle/db.ts` ran the TypeScript on these rows; `robusta-coffee-db-sql.json` holds the statements.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn reads_as_typescript() {
        let url = std::env::var("ENO_COFFEE_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();

        let statements: Vec<String> =
            serde_json::from_str(include_str!("../tests/fixtures/robusta-coffee-db-sql.json"))
                .unwrap();
        let cases = include_str!("../tests/fixtures/robusta-coffee-db.jsonl");
        let mut seen = 0;
        for line in cases.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            for &at in &case.sql {
                run(&mut admin, &statements[at]).await;
            }
            let scope = match case.scope {
                Some((r#in, not_in, category_not)) => Ok(ListingScope {
                    seller: (r#in.is_some() || not_in.is_some())
                        .then_some(SellerFilter { r#in, not_in }),
                    category_not,
                }),
                None => Err(ScopeError::Desk(DeskResolutionError {
                    detail: "no desk seller could be resolved".to_owned(),
                    action: "",
                })),
            };
            let got = load_coffee_prices(&db, scope, time(case.now)).await;
            for sql in &case.after {
                run(&mut admin, sql).await;
            }
            assert_eq!(stringify(&got).unwrap(), case.out, "{}", case.name);
            seen += 1;
        }
        eprintln!("{seen} cases");
        assert_eq!(seen, 22);

        // Equal prices have one order here (the id), whichever row was written first. TypeScript leaves it to Postgres.
        let one = cases
            .lines()
            .map(|line| serde_json::from_str::<Case>(line).unwrap())
            .find(|case| case.name == "one")
            .unwrap();
        for &at in &one.sql {
            run(&mut admin, &statements[at]).await;
        }
        run(
            &mut admin,
            r#"INSERT INTO "Listing" SELECT (jsonb_populate_record(l, '{"id":"0"}')).* FROM "Listing" l"#,
        )
        .await;
        let scope = ListingScope {
            seller: None,
            category_not: None,
        };
        let got = load_coffee_prices(&db, Ok(scope), time(one.now)).await;
        let ids: Vec<String> = got.unwrap().lots.into_iter().map(|lot| lot.id).collect();
        assert_eq!(ids, ["0", "a"]);
    }
}

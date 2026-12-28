//! `src/app/[lang]/iphone-18-vietnam/lowest-prices.ts`; unit `shared:app/[lang]/iphone-18-vietnam#1`, note `shared-app_lang_iphone-18-vietnam-1.md`.
//!
//! Others also import `IPHONE_17_MODELS`, `IPHONE_18_MODELS`.
//!
//! Only what the sitemap needs is ported: the model lists and the two predicates that date the price pages. `lowestPrices`,
//! `lowestNewPrices` and `cheapestPerModel` are called by pages alone, which stay in TypeScript (decision 9).
//!
//! Both predicates are one parenthesised condition over the table `"Listing"`, which the caller must select from under that
//! name. Neither holds the edition's scope: the caller adds `scopedListingWhere`, as TypeScript does.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::eno_run_partners::eno_run_partner_sql;
use eno_db::DbTime;
use eno_db::sqlx::Postgres;
use eno_db::sqlx::QueryBuilder;

use crate::new_apple::{NEW_APPLE_IPHONE_MODELS, push_new_apple_offer_where};

pub const IPHONE_18_MODELS: [&str; 2] = ["iPhone 18 Pro", "iPhone 18 Pro Max"];

pub const IPHONE_17_MODELS: [&str; 4] = [
    "iPhone 17",
    "iPhone 17 Pro",
    "iPhone 17 Pro Max",
    "iPhone Air",
];

pub const IPHONE_DUO_MODEL: &str = "iPhone Duo";

/// `usedPriceWhere`: second-hand rows of the shops (ownerless, or one that eno runs). Binds: the models.
pub fn push_used_price_where(q: &mut QueryBuilder<Postgres>, models: &[&str]) {
    q.push(r#"("Listing"."status" = 'active' AND "Listing"."verified" = TRUE AND "Listing"."listingType" = 'sell' AND "Listing"."brandSlug" = 'apple' AND "Listing"."model" = ANY("#);
    q.push_bind(
        models
            .iter()
            .map(|m| (*m).to_owned())
            .collect::<Vec<String>>(),
    );
    q.push(r#") AND "Listing"."subcategorySlug" = 'phones-tablets' AND "Listing"."currency" = '₫' AND EXISTS (SELECT 1 FROM "Seller" s WHERE s."id" = "Listing"."sellerId" AND (s."ownerId" IS NULL OR "#);
    q.push(eno_run_partner_sql("s."));
    // `conditionWhere('used')`: a stated condition with neither word for new in it.
    q.push(r#")) AND "Listing"."condition" IS NOT NULL AND NOT ("Listing"."condition" ILIKE '%new%' OR "Listing"."condition" ILIKE '%mới%'))"#);
}

/// `newPriceWhere`: the three shops' new rows on the phones shelf. A model that is not a new iPhone is left out; with none
/// left, nothing matches. `now` is the clock that `newAppleOfferWhere` reads.
pub fn push_new_price_where(q: &mut QueryBuilder<Postgres>, models: &[&str], now: DbTime) {
    let models: Vec<&str> = models
        .iter()
        .copied()
        .filter(|m| NEW_APPLE_IPHONE_MODELS.contains(m))
        .collect();
    q.push("(");
    push_new_apple_offer_where(q, &models, now);
    q.push(r#" AND "Listing"."subcategorySlug" = 'phones-tablets')"#);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_db::sqlx::{self, Connection, PgConnection};
    use serde_json::Value;

    /// Written by `oracle/where.ts`: the clock and the lists, the listings, then for each of two sets of sellers the ids that
    /// Prisma matched with the TypeScript's predicates.
    fn lines() -> Vec<Value> {
        include_str!("../tests/fixtures/shared-iphone-18-where.jsonl")
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn texts(v: &Value) -> Vec<&str> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect()
    }

    #[test]
    fn model_lists_are_the_typescripts() {
        let head = &lines()[0];
        assert_eq!(texts(&head["models18"]), IPHONE_18_MODELS);
        assert_eq!(texts(&head["models17"]), IPHONE_17_MODELS);
        assert_eq!(texts(&head["newModels"]), NEW_APPLE_IPHONE_MODELS);
        assert_eq!(head["duo"], IPHONE_DUO_MODEL);
    }

    async fn run(db: &mut PgConnection, sql: &str) {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(db)
            .await
            .unwrap();
    }

    async fn ids(db: &mut PgConnection, push: impl FnOnce(&mut QueryBuilder<Postgres>)) -> String {
        let mut q = QueryBuilder::new(r#"SELECT "Listing"."id" FROM "Listing" WHERE "#);
        push(&mut q);
        q.push(r#" ORDER BY "Listing"."id""#);
        let ids: Vec<String> = q.build_query_scalar().fetch_all(db).await.unwrap();
        ids.join(" ")
    }

    /// `IPHONE_PRICES_DB="$(fleetdb shared-app_lang_iphone-18-vietnam-1)"`: a throwaway database with the site's tables,
    /// which are emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_rows_as_typescript() {
        let url = std::env::var("IPHONE_PRICES_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let mut db = PgConnection::connect(&url).await.unwrap();
        let lines = lines();
        let now = DbTime::from_millis(lines[0]["now"].as_i64().unwrap()).unwrap();
        let listings: Vec<&Vec<Value>> = lines.iter().filter_map(|l| l["l"].as_array()).collect();
        let (mut asked, mut matched) = (0, 0);
        let mut sellers: Vec<String> = Vec::new();

        for line in &lines {
            if let Some(world) = line["world"].as_array() {
                sellers.clear();
                for table in ["Listing", "Seller", "Profile", "Category"] {
                    run(&mut db, &format!(r#"DELETE FROM "{table}""#)).await;
                }
                run(&mut db, r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('cat', 'c', 'c', 'electronics', 'i', 'c')"#).await;
                for s in world {
                    let (id, owner) = (s[0].as_str().unwrap(), s[1].as_str());
                    sqlx::query(r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") SELECT $1::uuid, $1, now() WHERE $1 IS NOT NULL ON CONFLICT DO NOTHING"#)
                        .bind(owner)
                        .execute(&mut db)
                        .await
                        .unwrap();
                    sqlx::query(r#"INSERT INTO "Seller" (id, "ownerId", name, "officialPartner") VALUES ($1, $2::uuid, $1, $3)"#)
                        .bind(id)
                        .bind(owner)
                        .bind(s[2].as_bool().unwrap())
                        .execute(&mut db)
                        .await
                        .unwrap();
                    sellers.push(id.to_owned());
                }
                for l in &listings {
                    let seller = &sellers[usize::try_from(l[1].as_u64().unwrap()).unwrap()];
                    sqlx::query(r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt", status, verified, "listingType", "brandSlug", model, "subcategorySlug", currency, condition, "externalId") VALUES ($1, 't', 'd', 1, 'x', 'x', '[]', 'cat', $2, now(), $3, $4, $5, $6, $7, $8, $9, $10, $11)"#)
                        .bind(l[0].as_str())
                        .bind(seller)
                        .bind(l[2].as_str())
                        .bind(l[3].as_bool())
                        .bind(l[4].as_str())
                        .bind(l[5].as_str())
                        .bind(l[6].as_str())
                        .bind(l[7].as_str())
                        .bind(l[8].as_str())
                        .bind(l[9].as_str())
                        .bind(l[10].as_str())
                        .execute(&mut db)
                        .await
                        .unwrap();
                    if let Some(age) = l[11].as_i64() {
                        sqlx::query(r#"INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt") VALUES ($1, 'u', $2)"#)
                            .bind(l[0].as_str())
                            .bind(DbTime::from_millis(now.millis() - age).unwrap())
                            .execute(&mut db)
                            .await
                            .unwrap();
                    }
                }
            } else if line["models"].is_array() {
                let models = texts(&line["models"]);
                let used = ids(&mut db, |q| push_used_price_where(q, &models)).await;
                assert_eq!(line["used"], used, "used {models:?} {sellers:?}");
                let new = ids(&mut db, |q| push_new_price_where(q, &models, now)).await;
                assert_eq!(line["new"], new, "new {models:?} {sellers:?}");
                // As the sitemap joins them.
                let either = ids(&mut db, |q| {
                    q.push("(");
                    push_used_price_where(q, &models);
                    q.push(" OR ");
                    push_new_price_where(q, &models, now);
                    q.push(")");
                })
                .await;
                assert_eq!(line["either"], either, "either {models:?} {sellers:?}");
                asked += 1;
                matched += usize::from(!used.is_empty()) + usize::from(!new.is_empty());
            }
        }
        assert_eq!((listings.len(), asked), (408, 24));
        assert!(matched > 20);
    }
}

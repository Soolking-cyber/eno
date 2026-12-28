//! `src/lib/partner-purchase-link.ts`; unit `shared:lib#37`, note `shared-lib-37.md`.
//!
//! The purchase links of the shops eno runs, kept for staff in `"PartnerPurchaseLink"` while the public `"Listing"."affiliateUrl"` stays
//! empty. ⛔ A link from here goes to staff only: never into a page, a feed or an answer another person can read.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError};

const CHUNK: usize = 500;

/// `upsertPurchaseLinks`: writes each (listing, link) and answers how many rows changed; an equal link is left as it was. Each 500 are saved
/// on their own, so an error in a later chunk keeps the earlier ones.
///
/// # Errors
/// Those of the database, also for a listing named twice in one chunk.
pub async fn upsert_purchase_links(db: &Db, links: &[(String, String)]) -> Result<u64, DbError> {
    let mut written = 0;
    for chunk in links.chunks(CHUNK) {
        let (ids, urls): (Vec<&str>, Vec<&str>) = chunk
            .iter()
            .map(|(id, url)| (id.as_str(), url.as_str()))
            .unzip();
        written += sqlx::query(
            r#"INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt")
               SELECT v.id, v.url, (now() AT TIME ZONE 'UTC') FROM unnest($1::text[], $2::text[]) AS v(id, url)
               ON CONFLICT ("listingId") DO UPDATE SET url = EXCLUDED.url, "updatedAt" = EXCLUDED."updatedAt"
               WHERE "PartnerPurchaseLink".url IS DISTINCT FROM EXCLUDED.url"#,
        )
        .bind(ids)
        .bind(urls)
        .execute(db.one_write())
        .await?
        .rows_affected();
    }
    Ok(written)
}

/// `movePublicLinksToStaff`: empties the public links of a shop and keeps each for staff, unless staff have a newer one. One statement, so
/// that no link written meanwhile is lost. A live listing's `updatedAt` moves, a hidden one's does not. `only`: ids and links, of equal
/// length; nothing else moves then, and with empty lists nothing at all. The caller renews the pages of the ids in the answer.
///
/// # Errors
/// Those of the database.
pub async fn move_public_links_to_staff(
    db: &Db,
    seller_id: &str,
    only: Option<(&[String], &[String])>,
) -> Result<Vec<String>, DbError> {
    let moved = sqlx::query_scalar(
        r#"WITH old AS (
             SELECT id, "affiliateUrl" AS url FROM "Listing"
             WHERE "sellerId" = $1 AND "affiliateUrl" IS NOT NULL
               AND ($2::text[] IS NULL OR (id, "affiliateUrl") IN (SELECT * FROM unnest($2::text[], $3::text[])))
             FOR UPDATE
           ), staff AS (
             INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt")
             SELECT old.id, old.url, (now() AT TIME ZONE 'UTC') FROM old
             ON CONFLICT ("listingId") DO NOTHING
           )
           UPDATE "Listing" l SET "affiliateUrl" = NULL,
             "updatedAt" = CASE WHEN l.status IN ('active', 'sold') THEN (now() AT TIME ZONE 'UTC') ELSE l."updatedAt" END
           FROM old WHERE l.id = old.id RETURNING l.id"#,
    )
    .bind(seller_id)
    .bind(only.map(|(ids, _)| ids))
    .bind(only.map(|(_, urls)| urls))
    .fetch_all(db.one_write())
    .await?;
    Ok(moved)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::{Value, json};
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    fn long_list(name: &str, count: usize) -> Vec<(String, String)> {
        let link = |i: usize| (format!("n{i:04}"), format!("https://go.example.test/{i}"));
        let mut list: Vec<_> = (0..count - 1).map(link).collect();
        list.push(match name {
            "all" | "1100" | "1000" => link(count - 1),
            "last chunk names one twice" => link(1001),
            "twice in different chunks" => ("n0000".to_owned(), "b".to_owned()),
            "twice, the same link" => link(0),
            other => panic!("{other}"),
        });
        list
    }

    /// Recorded by `oracle/db.ts`: a call on the same rows, its answer, and the links and listings left.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn writes_as_typescript_on_the_same_rows() {
        let url = std::env::var("SHARED_LIB_37_DB").unwrap();
        assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let mut sql = PgConnection::connect(&url).await.unwrap();
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-37-links.json"))
                .unwrap();
        let text = |v: &Value| AssertSqlSafe(v.as_str().unwrap().to_owned());
        let mut threw = 0;
        for case in recorded["ops"].as_array().unwrap() {
            for statement in recorded["setup"].as_array().unwrap() {
                sqlx::query(text(statement))
                    .execute(&mut sql)
                    .await
                    .unwrap();
            }
            for fill in recorded["fill"].as_array().unwrap() {
                let mut rows = recorded["world"][0][fill[0].as_str().unwrap()].clone();
                if case["full"] == true && fill[0] == "listings" {
                    let more = (0..1101).map(|i| {
                        json!({ "id": format!("n{i:04}"), "seller": "s3", "status": "active", "url": null })
                    });
                    rows.as_array_mut().unwrap().extend(more);
                }
                let query = sqlx::query(text(&fill[1])).bind(rows.to_string());
                query.execute(&mut sql).await.unwrap();
            }
            sqlx::query("SET session_replication_role = origin")
                .execute(&mut sql)
                .await
                .unwrap();
            let args = &case["args"];
            let out = match case["op"].as_str().unwrap() {
                "move" => {
                    let only: Option<(Vec<String>, Vec<String>)> =
                        serde_json::from_value(args[1].clone()).unwrap();
                    let only = only.as_ref().map(|(i, u)| (i.as_slice(), u.as_slice()));
                    let seller = args[0].as_str().unwrap();
                    let moved = move_public_links_to_staff(&db, seller, only).await;
                    moved.map(|mut ids| {
                        ids.sort();
                        json!(ids)
                    })
                }
                op => {
                    let links: Vec<(String, String)> = if op == "upsert" {
                        serde_json::from_value(args.clone()).unwrap()
                    } else {
                        let count = usize::try_from(args[1].as_u64().unwrap()).unwrap();
                        long_list(args[0].as_str().unwrap(), count)
                    };
                    upsert_purchase_links(&db, &links).await.map(|n| json!(n))
                }
            };
            threw += usize::from(out.is_err());
            assert_eq!(out.unwrap_or(json!("throws")), case["out"], "{case}");
            let left: String = sqlx::query_scalar(text(&recorded["state"]))
                .fetch_one(&mut sql)
                .await
                .unwrap();
            assert_eq!(json!(left), case["left"], "{case}");
        }
        assert!(threw >= 4, "{threw}");
    }
}

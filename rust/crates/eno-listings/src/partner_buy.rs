//! `src/lib/partner-buy.ts`; unit `shared:lib#36`, note `shared-lib-36.md`.
//!
//! The "Buy now" link of a listing: the partner link that staff keep for it. Only for a live listing of a shop eno runs itself, and only a
//! link that pays a commission. Who may see it is up to the caller.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::affiliate_commission::is_commission_link;
use eno_base::eno_run_partners::is_eno_run_partner;
use eno_core::cx::Error;
use eno_core::edition_scope::{EditionScope, ListingScope, ScopeError};
use eno_db::{Db, DbError};

#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct PartnerBuyRow {
    pub status: String,
    pub verified: bool,
    pub seller_id: String,
    pub owner_id: Option<String>,
    pub official_partner: bool,
    pub url: Option<String>,
}

/// The link as it is stored, not normalised.
pub fn partner_buy_url_of(row: Option<&PartnerBuyRow>) -> Option<String> {
    let row = row.filter(|row| row.verified && row.status == "active")?;
    let ours = is_eno_run_partner(
        Some(&row.seller_id),
        row.owner_id.as_deref(),
        Some(row.official_partner),
    );
    if !ours {
        return None;
    }
    row.url
        .clone()
        .filter(|url| url.starts_with("https://") && is_commission_link(Some(url)))
}

/// On sale in the shop of an official partner, and yet no link to give: it has none, or eno has begun to run the shop and this program or the function of the
/// database does not know that yet. Only Next can tell.
pub fn lacks_its_link(row: &PartnerBuyRow) -> bool {
    let on_sale = row.verified && row.status == "active" && row.official_partner;
    on_sale && partner_buy_url_of(Some(row)).is_none()
}

macro_rules! row_sql {
    ($url:literal) => {
        concat!(
            r#"SELECT l.status, l.verified, l."sellerId" AS seller_id, s."ownerId"::text AS owner_id,
                  s."officialPartner" AS official_partner, "#,
            $url,
            r#" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = $1
             AND ($2::text[] IS NULL OR l."sellerId" = ANY($2))
             AND ($3::text[] IS NULL OR l."sellerId" <> ALL($3))
             AND ($4::text IS NULL OR l."categoryId" <> $4)"#
        )
    };
}

/// `PARTNER_BUY_SELECT` with the scope: a listing this edition does not carry is not there.
async fn read_row(
    db: &Db,
    scope: &ListingScope,
    listing_id: &str,
    with_link: bool,
) -> Result<Option<PartnerBuyRow>, DbError> {
    let seller = scope.seller.as_ref();
    let row = sqlx::query_as(if with_link {
        // Of the table of links the login reads this alone: a paid one, of a listing on sale (scripts/rust-login-buys.sql).
        row_sql!("public.shop_buy_link(l.id) AS url")
    } else {
        row_sql!("NULL::text AS url")
    })
    .bind(listing_id)
    .bind(seller.and_then(|seller| seller.r#in.as_deref()))
    .bind(seller.and_then(|seller| seller.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// The listing's row, where this edition carries it.
pub async fn partner_buy_row(
    db: &Db,
    scope: &EditionScope,
    listing_id: &str,
) -> Result<Option<PartnerBuyRow>, Error> {
    scoped_row(db, scope, listing_id, true).await
}

async fn scoped_row(
    db: &Db,
    scope: &EditionScope,
    listing_id: &str,
    with_link: bool,
) -> Result<Option<PartnerBuyRow>, Error> {
    let scope = scope
        .scoped_listing(None, false)
        .await
        .map_err(|error| match error {
            ScopeError::Db(error) => match std::sync::Arc::try_unwrap(error) {
                Ok(error) => Error::Db(error),
                Err(error) => Error::Other(error.to_string()),
            },
            ScopeError::Desk(error) => Error::Other(error.to_string()),
        })?;
    Ok(read_row(db, &scope, listing_id, with_link).await?)
}

/// The listing's "Buy now" link, for a caller that has decided who may see it.
pub async fn partner_buy_url(
    db: &Db,
    scope: &EditionScope,
    listing_id: Option<&str>,
) -> Result<Option<String>, Error> {
    let Some(id) = listing_id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let row = partner_buy_row(db, scope, id).await?;
    Ok(partner_buy_url_of(row.as_ref()))
}

/// The same with the partner link as it came from the thread: this login may not read the table of links.
pub async fn partner_buy_url_from(
    db: &Db,
    scope: &EditionScope,
    listing_id: &str,
    url: Option<String>,
) -> Result<Option<String>, Error> {
    if url.is_none() {
        return Ok(None);
    }
    let row = scoped_row(db, scope, listing_id, false).await?;
    let row = row.map(|row| PartnerBuyRow { url, ..row });
    Ok(partner_buy_url_of(row.as_ref()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_core::edition_scope::SellerFilter;
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::Value;
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    use super::*;

    /// `oracle/db.ts` recorded it.
    fn recorded() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-36.json")).unwrap()
    }

    fn row(v: &Value) -> Option<PartnerBuyRow> {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        (!v.is_null()).then(|| PartnerBuyRow {
            status: text(&v["status"]).unwrap(),
            verified: v["verified"].as_bool().unwrap(),
            seller_id: text(&v["sellerId"]).unwrap(),
            owner_id: text(&v["seller"]["ownerId"]),
            official_partner: v["seller"]["officialPartner"].as_bool().unwrap(),
            url: text(&v["purchaseLink"]["url"]),
        })
    }

    /// With the link only where the function of the database gives one: a paid one, of a listing on sale in a shop that eno runs.
    fn told(v: &Value) -> Option<PartnerBuyRow> {
        row(v).map(|row| PartnerBuyRow {
            url: partner_buy_url_of(Some(&row)),
            ..row
        })
    }

    #[test]
    fn next_is_asked_where_one_of_the_two_does_not_know_the_shop() {
        let link = |url: &str| Some(url.to_owned());
        let paid = "https://go.isclix.com/x";
        let known = PartnerBuyRow {
            status: "active".to_owned(),
            verified: true,
            seller_id: "cmt78nvif0000gpq48kvzmxjw".to_owned(),
            owner_id: link("a7dcc001-3521-4732-a07b-fda02d50b3b6"),
            official_partner: true,
            url: link(paid),
        };
        let with = |change: fn(&mut PartnerBuyRow)| {
            let mut row = known.clone();
            change(&mut row);
            lacks_its_link(&row)
        };
        assert!(!lacks_its_link(&known));
        assert!(with(|row| row.url = None));
        // The database knows a shop that this program does not.
        assert!(with(
            |row| row.seller_id = "cm00000000000000000000new".to_owned()
        ));
        for other in [
            with(|row| row.status = "sold".to_owned()),
            with(|row| row.verified = false),
            with(|row| row.official_partner = false),
        ] {
            assert!(!other);
        }
    }

    #[test]
    fn only_a_commission_link_of_a_shop_eno_runs() {
        let recorded = recorded();
        let (pure, partner) = (&recorded["pure"], &recorded["partner"]);
        for list in [pure, partner] {
            for case in list.as_array().unwrap() {
                let url = partner_buy_url_of(row(&case["row"]).as_ref());
                assert_eq!(url.as_deref(), case["url"].as_str(), "{case}");
            }
        }
    }

    /// Refused before either of the two is asked.
    #[test]
    fn a_listing_that_is_not_live_has_no_link() {
        assert_eq!(partner_buy_url_of(None), None);
        let live = row(&recorded()["pure"][0]["row"]).unwrap();
        let sold = PartnerBuyRow {
            status: "sold".to_owned(),
            ..live.clone()
        };
        let unverified = PartnerBuyRow {
            verified: false,
            ..live
        };
        assert_eq!(partner_buy_url_of(Some(&sold)), None);
        assert_eq!(partner_buy_url_of(Some(&unverified)), None);
    }

    /// `SHARED_LIB_36_DB="$(fleetdb shared-lib-36)"`: a throwaway database with the site's tables. It is emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn reads_the_row_prisma_reads() {
        let url = std::env::var("SHARED_LIB_36_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let recorded = recorded();
        for sql in recorded["setup"].as_array().unwrap() {
            let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
            sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
        }
        for step in recorded["fill"].as_array().unwrap() {
            let rows = &recorded["rows"][step[0].as_str().unwrap()];
            sqlx::query(AssertSqlSafe(step[1].as_str().unwrap().to_owned()))
                .bind(rows.to_string())
                .execute(&mut admin)
                .await
                .unwrap();
        }
        // What TypeScript made of the desk's address and the teachers' category.
        let filter = |allowed: Option<&[&str]>, hidden: &[&str]| {
            let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
            Some(SellerFilter {
                r#in: allowed.map(owned),
                not_in: Some(owned(hidden)),
            })
        };
        let scope = ListingScope {
            seller: filter(None, &["desk"]),
            category_not: Some("t".to_owned()),
        };
        let mut found = 0;
        for case in recorded["partner"].as_array().unwrap() {
            let Some(id) = case["id"].as_str() else {
                continue;
            };
            let read = read_row(&db, &scope, id, true).await.unwrap();
            found += usize::from(read.is_some());
            assert_eq!(read, told(&case["row"]), "{case}");
        }
        assert!(found > 10);

        // `oracle/allowed.ts`: TypeScript with MARKETPLACE_ALLOWED_OWNER_EMAILS set, a list a line.
        let lists = include_str!("../tests/fixtures/shared-lib-36-allowed.jsonl");
        for line in lists.lines() {
            let list: Value = serde_json::from_str(line).unwrap();
            let ids = |key: &str| serde_json::from_value(list["scope"][key].clone()).unwrap();
            let scope = ListingScope {
                seller: Some(SellerFilter {
                    r#in: ids("in"),
                    not_in: ids("notIn"),
                }),
                category_not: list["teachers"].as_str().map(str::to_owned),
            };
            assert!(scope.seller.as_ref().unwrap().r#in.is_some());
            let mut found = 0;
            for case in list["cases"].as_array().unwrap() {
                let id = case["id"].as_str().unwrap();
                let read = read_row(&db, &scope, id, true).await.unwrap();
                found += usize::from(read.is_some());
                assert_eq!(read, told(&case["row"]), "{} {id}", list["allowed"]);
            }
            assert!(found > 0);
        }
        assert_eq!(lists.lines().count(), 4);

        let everything = ListingScope {
            seller: None,
            category_not: None,
        };
        let only = |allowed: &[&str], hidden: &[&str]| ListingScope {
            seller: filter(Some(allowed), hidden),
            category_not: None,
        };
        for (scope, id, there) in [
            (&everything, "teacher", true),
            (&everything, "desk", true),
            (&only(&["other"], &[]), "other", true),
            (&only(&["other"], &[]), "desk", false),
            (&only(&["other"], &["other"]), "other", false),
            (&only(&[], &[]), "other", false),
        ] {
            let read = read_row(&db, scope, id, true).await.unwrap();
            assert_eq!(read.is_some(), there, "{id}");
        }
    }
}

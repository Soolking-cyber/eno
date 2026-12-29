//! What a night does to the goods of the shops eno runs, each step a function of the database (scripts/rust-login-timers-2.sql): the login of the
//! service changes no listing itself. The statements of TypeScript they stand for are in `affiliate_price_refresh.rs` and `new_apple_night.rs`.
//!
//! A rehearsal reads the shops as a night does and only notes the steps; then it takes them all in one transaction that is rolled back.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use eno_db::sqlx::{self, PgExecutor};
use eno_db::{Db, DbError, DbTime, Tx, TxOptions};
use eno_listings::restock_screen::{RestockDecision, decide_restock};
use serde::Serialize;

use crate::affiliate_price_refresh::{PriceChange, Stock};

const CHUNK: usize = 500;

/// One step. It answers with the number of rows it wrote.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// The new goods whose link nobody confirmed since then.
    Unconfirmed(DbTime),
    Sold(Vec<String>),
    Back(Vec<String>),
    Refused(Vec<String>),
    Priced(Vec<String>, Vec<f64>),
    /// The shop, and the goods whose page was read.
    Confirmed(String, Vec<String>),
    Links(Vec<String>, Vec<String>),
    /// The shop.
    ToStaff(String),
}

async fn take(ex: impl PgExecutor<'_>, step: &Step) -> Result<u64, DbError> {
    let query = match step {
        Step::Unconfirmed(before) => {
            sqlx::query_scalar("SELECT sell_unconfirmed_goods($1)").bind(before)
        }
        Step::Sold(ids) => sqlx::query_scalar("SELECT shop_goods_sold($1)").bind(ids),
        Step::Back(ids) => sqlx::query_scalar("SELECT shop_goods_back($1)").bind(ids),
        Step::Refused(ids) => sqlx::query_scalar("SELECT shop_goods_refused($1)").bind(ids),
        Step::Priced(ids, prices) => sqlx::query_scalar("SELECT shop_goods_priced($1, $2)")
            .bind(ids)
            .bind(prices),
        Step::Confirmed(shop, ids) => sqlx::query_scalar("SELECT shop_links_confirmed($1, $2)")
            .bind(shop)
            .bind(ids),
        Step::Links(ids, urls) => sqlx::query_scalar("SELECT save_shop_links($1, $2)")
            .bind(ids)
            .bind(urls),
        Step::ToStaff(shop) => {
            sqlx::query_scalar("SELECT count(*) FROM shop_links_to_staff($1)").bind(shop)
        }
    };
    let rows: i64 = query.fetch_one(ex).await?;
    Ok(rows.unsigned_abs())
}

/// The goods of the shops as a night sees and changes them.
pub(crate) struct Goods {
    db: Db,
    /// Of a rehearsal.
    noted: Option<Mutex<Vec<Step>>>,
}

impl Goods {
    pub(crate) fn of(db: &Db) -> Self {
        Self {
            db: db.clone(),
            noted: None,
        }
    }

    pub(crate) fn rehearsed(db: &Db) -> Self {
        Self {
            noted: Some(Mutex::default()),
            ..Self::of(db)
        }
    }

    pub(crate) fn is_rehearsal(&self) -> bool {
        self.noted.is_some()
    }

    /// `rows`: how many the step names, which is what a rehearsal answers.
    async fn step(&self, step: Step, rows: usize) -> Result<u64, DbError> {
        if let Some(noted) = &self.noted {
            let mut noted = noted.lock().unwrap_or_else(PoisonError::into_inner);
            noted.push(step);
            return Ok(rows as u64);
        }
        take(self.db.one_write(), &step).await
    }

    /// The new goods whose link nobody confirmed since then, now sold, and how many of them the write found.
    pub(crate) async fn sell_unconfirmed(
        &self,
        before: DbTime,
    ) -> Result<(Vec<String>, u64), DbError> {
        let stale: Vec<String> = sqlx::query_scalar("SELECT unconfirmed_goods($1)")
            .bind(before)
            .fetch_all(&self.db)
            .await?;
        if stale.is_empty() {
            return Ok((stale, 0));
        }
        let sold = self.step(Step::Unconfirmed(before), stale.len()).await?;
        Ok((stale, sold))
    }

    pub(crate) async fn stock(
        &self,
        retire: &[String],
        restore: &[String],
    ) -> Result<Stock, DbError> {
        let mut stock = Stock::default();
        for ids in retire.chunks(CHUNK) {
            stock.retired += self.step(Step::Sold(ids.to_vec()), ids.len()).await?;
        }
        for ids in restore.chunks(CHUNK) {
            stock.restored += self.step(Step::Back(ids.to_vec()), ids.len()).await?;
        }
        Ok(stock)
    }

    /// Prices alone: the public link of these shops stays empty.
    pub(crate) async fn prices(&self, changes: &[PriceChange]) -> Result<u64, DbError> {
        let mut written = 0;
        for chunk in changes.chunks(CHUNK) {
            let ids = chunk.iter().map(|change| change.id.clone()).collect();
            let prices = chunk.iter().map(|change| change.to).collect();
            written += self.step(Step::Priced(ids, prices), chunk.len()).await?;
        }
        Ok(written)
    }

    /// `screen_restock` of `eno_listings::restock_screen`, with its one write among these steps.
    pub(crate) async fn screen(
        &self,
        ids: &[String],
        shop: &str,
    ) -> Result<(RestockDecision, u64), DbError> {
        let decision = decide_restock(&self.db, ids, Some(shop)).await?;
        let refused: Vec<String> = decision.hide.iter().map(|flag| flag.id.clone()).collect();
        let mut hidden = 0;
        for ids in refused.chunks(CHUNK) {
            hidden += self.step(Step::Refused(ids.to_vec()), ids.len()).await?;
        }
        Ok((decision, hidden))
    }

    pub(crate) async fn confirm(&self, shop: &str, ids: &[String]) -> Result<u64, DbError> {
        let step = Step::Confirmed(shop.to_owned(), ids.to_vec());
        self.step(step, ids.len()).await
    }

    pub(crate) async fn save_links(&self, links: &[(String, String)]) -> Result<u64, DbError> {
        let mut written = 0;
        for chunk in links.chunks(CHUNK) {
            let (ids, urls) = chunk.iter().cloned().unzip();
            written += self.step(Step::Links(ids, urls), chunk.len()).await?;
        }
        Ok(written)
    }

    /// The listings whose public link was taken off. A rehearsal finds them without taking it.
    pub(crate) async fn links_to_staff(&self, shop: &str) -> Result<Vec<String>, DbError> {
        if self.is_rehearsal() {
            let public = sqlx::query_scalar(
                r#"SELECT id FROM "Listing" WHERE "sellerId" = $1 AND "affiliateUrl" IS NOT NULL"#,
            );
            let public: Vec<String> = public.bind(shop).fetch_all(&self.db).await?;
            self.step(Step::ToStaff(shop.to_owned()), public.len())
                .await?;
            return Ok(public);
        }
        let moved = sqlx::query_scalar("SELECT shop_links_to_staff($1)").bind(shop);
        Ok(moved.fetch_all(self.db.one_write()).await?)
    }

    /// Takes the noted steps as one, and leaves nothing of them.
    pub(crate) async fn rehearse(self) -> Result<Rehearsal, DbError> {
        let noted = self.noted.unwrap_or_default();
        let steps = noted.into_inner().unwrap_or_else(PoisonError::into_inner);
        let limit = TxOptions::limit(Duration::from_secs(60));
        self.db
            .rehearse(limit, move |tx| {
                Box::pin(async move {
                    let mut said = Rehearsal {
                        before: digest(tx).await?,
                        ..Rehearsal::default()
                    };
                    for step in &steps {
                        let rows = take(&mut **tx, step).await?;
                        *match step {
                            Step::Unconfirmed(_) | Step::Sold(_) => &mut said.sold,
                            Step::Back(_) => &mut said.back,
                            Step::Refused(_) => &mut said.hidden,
                            Step::Priced(..) => &mut said.priced,
                            Step::Confirmed(..) => &mut said.confirmed,
                            Step::Links(..) => &mut said.links,
                            Step::ToStaff(_) => &mut said.to_staff,
                        } += rows;
                    }
                    said.after = digest(tx).await?;
                    Ok(said)
                })
            })
            .await
    }
}

/// The rows each kind of step would write, with one word for all these goods before and after them.
#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rehearsal {
    pub sold: u64,
    pub back: u64,
    pub hidden: u64,
    pub priced: u64,
    pub confirmed: u64,
    pub links: u64,
    pub to_staff: u64,
    pub before: String,
    pub after: String,
}

async fn digest(tx: &mut Tx<'_>) -> Result<String, DbError> {
    let digest = sqlx::query_scalar("SELECT shop_goods_digest()");
    Ok(digest.fetch_one(&mut **tx).await?)
}

#[cfg(test)]
#[path = "shop_goods_tests.rs"]
pub(crate) mod tests;

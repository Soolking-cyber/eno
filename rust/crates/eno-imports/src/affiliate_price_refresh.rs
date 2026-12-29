//! `src/lib/affiliate-price-refresh.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx, sqlx::AssertSqlSafe};
use eno_fetch::{Bounds, Call, Reply};
use eno_trust::licence_stamp::licence_cleared_sql;
use indexmap::{IndexMap, IndexSet};
use js_compat::url::encode_component;
use js_compat::{text, value};
use serde_json::Value;

use crate::accesstrade_restore::{FeedItem, NameUrl};

/// Which shop a campaign's goods belong to, by the name of its storefront.
const MERCHANT_NAMES: [(&str, &str); 4] = [
    ("cellphones_cps", "CellphoneS"),
    ("dienthoaivui", "Điện Thoại Vui"),
    ("hoanghamobile", "Hoàng Hà Mobile"),
    ("shopdunk_web", "ShopDunk"),
];

/// The campaign itself where no shop is known.
#[must_use]
pub fn merchant_name_for(c: &str) -> &str {
    MERCHANT_NAMES
        .iter()
        .find(|(campaign, _)| *campaign == c)
        .map_or(c, |(_, name)| name)
}

#[must_use]
pub fn campaigns_from_env(raw: Option<&str>) -> Vec<String> {
    let names = raw.unwrap_or_default().split(',').map(text::trim);
    let once: IndexSet<&str> = names.filter(|name| !name.is_empty()).collect();
    once.into_iter().map(str::to_owned).collect()
}

/// The link with its campaign: the feed leaves it out, and such a link earns nothing. None for a link of another form.
#[must_use]
pub fn repair_aff_link(aff_link: Option<&str>, campaign_id: &str) -> Option<String> {
    const MARK: &str = "/deep_link/";
    let link = aff_link.filter(|link| !link.is_empty())?;
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut without = None;
    for (at, _) in link.match_indices(MARK) {
        let publisher = at + MARK.len();
        let rest = link.get(publisher..)?;
        let count = digits(rest);
        let after = rest.get(count..)?;
        if count == 0 {
            continue;
        }
        if after.strip_prefix('/').is_some_and(|id| digits(id) > 0) {
            return Some(link.to_owned());
        }
        if after.starts_with('?') {
            without = without.or(Some(publisher + count));
        }
    }
    let (before, query) = link.split_at_checked(without?)?;
    Some(format!("{before}/{campaign_id}{query}"))
}

/// What the shop asks today. None: the row names no price above zero.
#[must_use]
pub fn feed_price(p: &Value) -> Option<f64> {
    let number = |name: &str| value::to_number(p.get(name));
    let discounted = number("status_discount") == 1.0 && number("discount") > 0.0;
    let price = number(if discounted { "discount" } else { "price" });
    (price.is_finite() && price > 0.0).then_some(price)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExistingListing {
    pub id: String,
    pub external_id: Option<String>,
    pub price: f64,
    pub affiliate_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceChange {
    pub id: String,
    pub external_id: String,
    pub from: f64,
    pub to: f64,
    /// None: the link stays as it is.
    pub affiliate_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PriceDiff {
    pub changes: Vec<PriceChange>,
    pub unchanged: usize,
    pub missing_from_feed: usize,
    /// Not in the feed at all, not even without a price.
    pub missing_ids: Vec<String>,
    pub present_ids: Vec<String>,
}

#[must_use]
pub fn diff_prices(
    existing: &[ExistingListing],
    feed: &IndexMap<String, FeedItem>,
    seen_ids: Option<&IndexSet<String>>,
) -> PriceDiff {
    let mut out = PriceDiff::default();
    for l in existing {
        let Some(external_id) = l.external_id.as_deref().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(row) = feed.get(external_id) else {
            out.missing_from_feed += 1;
            if seen_ids.is_some_and(|seen| !seen.contains(external_id)) {
                out.missing_ids.push(l.id.clone());
            }
            continue;
        };
        out.present_ids.push(l.id.clone());
        let link_moved = row.affiliate_url.is_some() && row.affiliate_url != l.affiliate_url;
        #[allow(clippy::float_cmp)]
        let price_moved = row.price != l.price;
        if !price_moved && !link_moved {
            out.unchanged += 1;
            continue;
        }
        out.changes.push(PriceChange {
            id: l.id.clone(),
            external_id: external_id.to_owned(),
            from: l.price,
            to: row.price,
            affiliate_url: row.affiliate_url.clone().filter(|_| link_moved),
        });
    }
    out
}

/// How many rows changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Stock {
    pub retired: u64,
    pub restored: u64,
}

const CHUNK: usize = 500;

/// Gone from the shop: sold. Back in it: on sale again, unless it was marked sold by hand or waits for the licence check.
pub async fn apply_stock_reconcile(
    db: &Db,
    retire: &[String],
    restore: &[String],
) -> Result<Stock, DbError> {
    let mut stock = Stock::default();
    for ids in retire.chunks(CHUNK) {
        let done = sqlx::query(
            r#"UPDATE "Listing" SET status = 'sold', "updatedAt" = $2 WHERE id = ANY($1) AND status = 'active'"#,
        )
        .bind(ids)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        stock.retired += done.rows_affected();
    }
    if restore.is_empty() {
        return Ok(stock);
    }
    let cleared = licence_cleared_sql("")
        .map_err(|error| DbError::from(sqlx::Error::Protocol(error.to_string())))?;
    let back = format!(
        r#"UPDATE "Listing" SET status = 'active', "updatedAt" = $2
            WHERE id = ANY($1) AND status = 'sold' AND "soldChannel" IS NULL AND "soldAt" IS NULL AND {cleared}"#
    );
    for ids in restore.chunks(CHUNK) {
        // Fixed text: nothing from outside stands in it.
        let done = sqlx::query(AssertSqlSafe(back.as_str()))
            .bind(ids)
            .bind(DbTime::now())
            .execute(db.one_write())
            .await?;
        stock.restored += done.rows_affected();
    }
    Ok(stock)
}

/// How many rows were written.
pub async fn apply_price_changes(db: &Db, changes: &[PriceChange]) -> Result<u64, DbError> {
    let mut written = 0;
    for chunk in changes.chunks(CHUNK) {
        let ids: Vec<&str> = chunk.iter().map(|change| change.id.as_str()).collect();
        let prices: Vec<f64> = chunk.iter().map(|change| change.to).collect();
        let links: Vec<Option<&str>> = chunk
            .iter()
            .map(|change| change.affiliate_url.as_deref())
            .collect();
        let done = sqlx::query(
            r#"UPDATE "Listing" AS l SET price = v.price, "affiliateUrl" = COALESCE(v.aff, l."affiliateUrl"), "updatedAt" = $4
                 FROM unnest($1::text[], $2::double precision[], $3::text[]) AS v(id, price, aff)
                WHERE l.id = v.id AND l.status IN ('active', 'sold')"#,
        )
        .bind(ids)
        .bind(prices)
        .bind(links)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        written += done.rows_affected();
    }
    Ok(written)
}

const API: &str = "https://api.accesstrade.vn/v1";
const ONE_CALL_MS: i64 = 45_000;
/// New: the TypeScript reads an answer of any size. Two hundred rows are far below it.
const MOST_BYTES: usize = 32 * 1024 * 1024;

/// The feed's API with a key.
pub struct AccessTrade<'a> {
    cx: &'a Cx,
    key: &'a str,
    /// In milliseconds of the clock. After it no call begins.
    deadline: Option<i64>,
    api: String,
    /// The length of a second between two tries; a test has a shorter one.
    second_ms: f64,
}

impl<'a> AccessTrade<'a> {
    #[must_use]
    pub fn new(cx: &'a Cx, key: &'a str, deadline: Option<i64>) -> Self {
        Self {
            cx,
            key,
            deadline,
            api: API.to_owned(),
            second_ms: 1000.0,
        }
    }

    /// Eight more tries while the answer is "too many calls".
    pub async fn get(&self, path_and_query: &str) -> Result<Reply, Error> {
        let mut attempt = 0_u32;
        loop {
            let now = || DbTime::now().millis();
            let left = self.deadline.map_or(ONE_CALL_MS, |deadline| {
                ONE_CALL_MS.min(deadline.saturating_sub(now()))
            });
            let time = u64::try_from(left).unwrap_or(0);
            if time == 0 {
                let path = path_and_query.split('?').next().unwrap_or_default();
                let out = format!("AccessTrade: out of time before /v1{path}");
                return Err(Error::Other(out));
            }
            let call = Call::get(format!("{}{path_and_query}", self.api))
                .secret("authorization", format!("Token {}", self.key));
            let bounds = Bounds::new(Duration::from_millis(time), MOST_BYTES);
            let reply = self.cx.fetch.send(call, bounds).await?;
            attempt += 1;
            if reply.status() != 429 || attempt > 8 {
                return Ok(reply);
            }
            let status = Error::Other(format!("HTTP {}", reply.status()));
            let body = reply.json().await.unwrap_or(Value::Null);
            let asked = value::to_number(body.get("retry_after"));
            let asked = if asked.is_finite() { asked } else { 2.0 };
            let wait = (asked.max(1.0) * f64::from(attempt)).min(20.0) * self.second_ms;
            if let Some(deadline) = self.deadline
                && now() as f64 + wait >= deadline as f64
            {
                return Err(status);
            }
            tokio::time::sleep(Duration::from_secs_f64(wait / 1000.0)).await;
        }
    }

    async fn json(&self, path_and_query: &str, what: &str) -> Result<Value, Error> {
        let failed = |status: &dyn std::fmt::Display| Error::Other(format!("{what}: {status}"));
        let reply = match self.get(path_and_query).await {
            // Out of time after "too many calls".
            Err(Error::Other(status)) if status == "HTTP 429" => return Err(failed(&status)),
            reply => reply?,
        };
        if !reply.ok() {
            return Err(failed(&format_args!("HTTP {}", reply.status())));
        }
        Ok(reply.json().await?)
    }

    /// The number of a campaign that has approved us.
    pub async fn campaign_id_for(&self, campaign: &str) -> Result<Option<String>, Error> {
        let answer = self
            .json("/campaigns?approval=successful&limit=50", "campaigns")
            .await?;
        let campaigns = answer.get("data").and_then(Value::as_array);
        let ours = campaigns
            .into_iter()
            .flatten()
            .find(|c| c.get("merchant").and_then(Value::as_str) == Some(campaign));
        let id = ours.and_then(|c| c.get("id")).filter(|id| !id.is_null());
        Ok(id.map(|id| value::to_text(Some(id))))
    }

    /// The whole feed of a campaign. The first row of an id counts; a price is taken where any row has one.
    pub async fn fetch_feed_prices(
        &self,
        campaign: &str,
        campaign_id: &str,
    ) -> Result<FeedPrices, Error> {
        const PAGE: usize = 200;
        const MAX_PAGES: usize = 500;
        let mut out = FeedPrices::default();
        let mut total = f64::INFINITY;
        let mut ended_early = false;
        for page in 1..=MAX_PAGES {
            if out.seen as f64 >= total {
                break;
            }
            let path = format!(
                "/datafeeds?campaign={}&limit={PAGE}&page={page}",
                encode_component(campaign)
            );
            let answer = self.json(&path, &format!("datafeeds page {page}")).await?;
            if page == 1
                && let Some(said) = answer.get("total").and_then(Value::as_f64)
            {
                total = said;
            }
            let rows = answer.get("data").and_then(Value::as_array);
            let Some(rows) = rows.filter(|rows| !rows.is_empty()) else {
                ended_early = (out.seen as f64) < total;
                break;
            };
            for row in rows {
                out.take(row, campaign_id);
            }
        }
        out.complete = total.is_finite() && out.seen as f64 >= total && !ended_early;
        out.total = if total.is_finite() {
            total
        } else {
            out.seen as f64
        };
        Ok(out)
    }
}

/// A read of a feed.
#[derive(Clone, Debug, Default)]
pub struct FeedPrices {
    pub prices: IndexMap<String, FeedItem>,
    /// Ids that are in the feed, always without a price.
    pub unpriced: IndexMap<String, NameUrl>,
    pub seen_ids: IndexSet<String>,
    pub seen: usize,
    /// Every row the feed says it has was read. Only then is a missing one gone.
    pub complete: bool,
    pub total: f64,
    pub dropped: usize,
}

impl FeedPrices {
    fn take(&mut self, row: &Value, campaign_id: &str) {
        self.seen += 1;
        let field = |name: &str| row.get(name).filter(|v| value::truthy(Some(v)));
        let id = field("sku").or_else(|| field("product_id"));
        let id = id.map(|id| value::to_text(Some(id))).unwrap_or_default();
        let id = text::utf16_truncate(&id, 190);
        // `String(x ?? '')`
        let text_of = |name: &str| match row.get(name) {
            None | Some(Value::Null) => String::new(),
            some => value::to_text(some),
        };
        if !id.is_empty() {
            self.seen_ids.insert(id.clone());
        }
        let Some(price) = feed_price(row).filter(|_| !id.is_empty()) else {
            self.dropped += 1;
            if !id.is_empty() && !self.prices.contains_key(&id) {
                let named = NameUrl {
                    name: text_of("name"),
                    url: text_of("url"),
                };
                self.unpriced.insert(id, named);
            }
            return;
        };
        self.unpriced.shift_remove(&id);
        self.prices.entry(id).or_insert_with(|| FeedItem {
            price,
            affiliate_url: repair_aff_link(
                row.get("aff_link").and_then(Value::as_str),
                campaign_id,
            ),
            name: text_of("name"),
            url: text_of("url"),
        });
    }
}

#[cfg(test)]
#[path = "affiliate_price_refresh_tests.rs"]
pub(crate) mod tests;

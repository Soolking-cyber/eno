//! `src/lib/new-apple-night.ts`; unit `shared:lib#32`, note `shared-lib-32.md`.
//!
//! The night of the new Apple rows (`externalId` "new:…") of three pinned shops: price and stock of each from its own product page. It never
//! makes a row, and moves one only between `active` and `sold`.
//!
//! Where it differs from TypeScript: rows left out for want of time do not count as readable. TypeScript divides the unreadable ones by all active
//! rows, so a shop whose pages all hang, and use up the time on the first of them, passed as a good night.
//!
//! The half for eno.forum, which only refreshed pages, is not here (decision 1).
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_base::eno_run_partners::is_eno_run_partner;
use eno_bridge::Purge;
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, FromRow};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use eno_listings::new_apple::{
    NEW_APPLE_PREFIX, NEW_APPLE_SHOPS, NEW_APPLE_STALE_MS, NewAppleShop, line_of_model,
};
use eno_listings::restock_screen::{RestockDecision, restock_report};
use js_compat::number;
use serde::Serialize;
use serde_json::{Value, json};

use crate::affiliate_price_refresh::{PriceChange, Stock};
use crate::new_apple_read::{PageRead, page_url_of_tracking_link, read_product};
use crate::new_apple_text::{plausible_move, plausible_new_price};
use crate::new_goods::{Goods, Rehearsal};

const PACE: Duration = Duration::from_millis(1500);
/// For each shop, so that one whose pages hang takes nothing from the next.
const SHOP_BUDGET_MS: i64 = 6 * 60_000;
/// A shop's reader is broken when more than this part of the active rows it asked for, and at least so many, cannot be read.
const UNKNOWN_RED_FRACTION: f64 = 0.25;
const UNKNOWN_RED_MIN: usize = 3;
const RETIRE_CAP_FRACTION: f64 = 0.34;
const RETIRE_CAP_FLOOR: usize = 3;

/// The pages that quote these rows.
pub const NEW_APPLE_PAGES: [&str; 8] = [
    "/iphone-18-vietnam",
    "/iphone-18-pro-vietnam",
    "/iphone-18-pro-max-vietnam",
    "/iphone-duo-vietnam",
    "/best-place-to-buy-iphone-vietnam",
    "/chinh-hang-vs-xach-tay-vietnam",
    "/iphone-chinh-hang-va-xach-tay",
    "/mua-iphone-o-dau-uy-tin",
];

#[derive(Clone, Debug, PartialEq)]
pub enum RowVerdict {
    Price { to: f64, restore: bool },
    Restore,
    Retire,
    None,
    Unknown { why: String },
}

/// What the page of a row means for it.
#[must_use]
pub fn verdict_for(price: f64, status: &str, model: Option<&str>, page: &PageRead) -> RowVerdict {
    let next = match page {
        PageRead::Gone { .. } | PageRead::Out { .. } if status == "active" => {
            return RowVerdict::Retire;
        }
        PageRead::Gone { .. } | PageRead::Out { .. } => return RowVerdict::None,
        PageRead::Unknown { why } => return RowVerdict::Unknown { why: why.clone() },
        PageRead::In { price, .. } => *price,
    };
    let text = number::to_string;
    if !line_of_model(model).is_some_and(|line| plausible_new_price(&line, next)) {
        let model = model.unwrap_or("null");
        let why = format!("price {} not plausible for {model}", text(next));
        return RowVerdict::Unknown { why };
    }
    if !plausible_move(price, next) {
        let why = format!("price {} → {} moved too far", text(price), text(next));
        return RowVerdict::Unknown { why };
    }
    let restore = status == "sold";
    #[allow(clippy::float_cmp)]
    if next != price {
        RowVerdict::Price { to: next, restore }
    } else if restore {
        RowVerdict::Restore
    } else {
        RowVerdict::None
    }
}

/// How many rows a shop may lose in one night.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub fn retire_cap(active: usize) -> usize {
    RETIRE_CAP_FLOOR.max((active as f64 * RETIRE_CAP_FRACTION).floor() as usize)
}

/// What the night asks of the shops and of other files, so that a test can answer.
trait World: Sync {
    fn now_ms(&self) -> i64;
    /// Between two pages. An error when the service stops: nothing of this shop is written then.
    fn pause(&self) -> BoxFuture<'_, Result<(), Error>>;
    fn read<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        url: &'a str,
        sku: &'a str,
        model: &'a str,
    ) -> BoxFuture<'a, PageRead>;
    /// The rows nobody confirmed since then, and how many of them were sold.
    fn sell_unconfirmed(
        &self,
        before: DbTime,
    ) -> BoxFuture<'_, Result<(Vec<String>, u64), DbError>>;
    fn write_prices<'a>(
        &'a self,
        changes: &'a [PriceChange],
    ) -> BoxFuture<'a, Result<u64, DbError>>;
    fn move_stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>>;
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        shop: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>>;
    /// Stamps the staff links of the confirmed rows: pages quote a row only while its link is fresh. The listing itself is not touched, so its
    /// date in the sitemap stays honest.
    fn confirm<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<u64, DbError>>;
    /// An error once the tries of a job are used up.
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, Result<(), Error>>;
    fn warn(&self, text: String);
}

struct Live<'a> {
    cx: &'a Cx,
    goods: &'a Goods,
}

impl World for Live<'_> {
    fn now_ms(&self) -> i64 {
        DbTime::now().millis()
    }
    fn pause(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async {
            tokio::select! {
                () = self.cx.db.stopping() => Err(Error::Other("the service is stopping".to_owned())),
                () = tokio::time::sleep(PACE) => Ok(()),
            }
        })
    }
    fn read<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        url: &'a str,
        sku: &'a str,
        model: &'a str,
    ) -> BoxFuture<'a, PageRead> {
        Box::pin(read_product(&self.cx.fetch, shop, url, sku, model))
    }
    fn sell_unconfirmed(
        &self,
        before: DbTime,
    ) -> BoxFuture<'_, Result<(Vec<String>, u64), DbError>> {
        Box::pin(self.goods.sell_unconfirmed(before))
    }
    fn write_prices<'a>(
        &'a self,
        changes: &'a [PriceChange],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(self.goods.prices(changes))
    }
    fn move_stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>> {
        Box::pin(self.goods.stock(retire, restore))
    }
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        shop: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>> {
        Box::pin(self.goods.screen(ids, shop))
    }
    fn confirm<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(self.goods.confirm(shop.seller_id, ids))
    }
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move {
            if self.goods.is_rehearsal() {
                return Ok(());
            }
            Ok(self.cx.bridge.refresh_or_fail(pages).await?)
        })
    }
    fn warn(&self, text: String) {
        tracing::warn!("{text}");
    }
}

fn pages_of<'a>(ids: impl IntoIterator<Item = &'a String>) -> Purge {
    let mut pages = Purge::default();
    for id in ids {
        pages.listing(id);
    }
    if !pages.is_empty() {
        for page in NEW_APPLE_PAGES {
            pages.path(page);
        }
    }
    pages
}

/// The other nights of the partner shops call this too, for the case that this one is off or fails: an active row whose link nobody has
/// confirmed for seven days is sold. It reads no page. Answers `{"staleNewApple": <rows>}`.
///
/// # Errors
/// The database, or a refresh of the pages that failed; the rows are sold then.
pub async fn sell_stale_new_apple(cx: &Cx, now: DbTime) -> Result<Value, Error> {
    let goods = &Goods::of(&cx.db);
    sell_stale(&Live { cx, goods }, now).await
}

fn stale_before(now: DbTime) -> DbTime {
    // None only outside the years a date can hold; `now` itself then never comes.
    DbTime::from_millis(now.millis() - NEW_APPLE_STALE_MS).unwrap_or(now)
}

async fn sell_stale(world: &impl World, now: DbTime) -> Result<Value, Error> {
    let (stale, sold) = world.sell_unconfirmed(stale_before(now)).await?;
    if !stale.is_empty() {
        world.warn(format!(
            "new-apple: {sold} active rows unconfirmed for 7 days went to sold (backstop) — is eno-cron-new-apple.timer on?"
        ));
        world.refresh(pages_of(&stale)).await?;
    }
    Ok(json!({ "staleNewApple": sold }))
}

#[derive(Debug, FromRow)]
struct Row {
    id: String,
    #[sqlx(rename = "externalId")]
    external_id: String,
    price: f64,
    status: String,
    model: Option<String>,
    url: Option<String>,
    /// None without a link.
    #[sqlx(rename = "confirmed")]
    confirmed_at: Option<DbTime>,
}

/// The least recently confirmed first: a night that runs out of time leaves out others than the last one did.
async fn rows_of(db: &Db, shop: &NewAppleShop) -> Result<Vec<Row>, DbError> {
    // edition-lint-allow: a job's read of its own rows of a pinned shop, never rendered.
    Ok(sqlx::query_as(
        r#"SELECT l.id, l."externalId", l.price, l.status, l.model, p.url, p.confirmed
             FROM "Listing" l LEFT JOIN new_goods_links($1) p ON p.listing = l.id
            WHERE l."sellerId" = $1 AND l."externalId" LIKE $2 AND l.status IN ('active', 'sold')
            ORDER BY p.confirmed ASC NULLS LAST, l.id ASC"#,
    )
    .bind(shop.seller_id)
    .bind(format!("{NEW_APPLE_PREFIX}%"))
    .fetch_all(db)
    .await?)
}

async fn is_ours(db: &Db, shop: &NewAppleShop) -> Result<bool, DbError> {
    let seller: Option<(Option<uuid::Uuid>, bool)> =
        sqlx::query_as(r#"SELECT "ownerId", "officialPartner" FROM "Seller" WHERE id = $1"#)
            .bind(shop.seller_id)
            .fetch_optional(db)
            .await?;
    Ok(seller.is_some_and(|(owner, official)| {
        let owner = owner.map(|owner| owner.to_string());
        is_eno_run_partner(Some(shop.seller_id), owner.as_deref(), Some(official))
    }))
}

/// The body of the job's answer: `{"ok": …, "results": […]}`, one result for each shop. The route answers 502 when `ok` is false: a shop
/// that is not ours, a reader that is broken, more rows gone than a night may take, or rows that nobody confirmed for a week.
///
/// One shop after the other, without a transaction: after an error the shops before it stay written. The route runs this inside
/// [`Db::run_to_end`].
///
/// # Errors
/// The database, or the service stops. Also when Next did not refresh the pages of a shop, but only after the other shops are done: what was
/// written does not change again, so no later night would refresh them.
pub async fn new_apple_night(cx: &Cx, now: DbTime) -> Result<Value, Error> {
    let goods = &Goods::of(&cx.db);
    night(&cx.db, &Live { cx, goods }, now).await
}

/// What a night now would say and write. The shops' pages are read as in a night, and nothing stays.
#[derive(Debug, Serialize)]
pub struct NightRehearsal {
    #[serde(flatten)]
    pub(crate) goods: Rehearsal,
    pub(crate) night: Value,
}

/// # Errors
/// Those of [`new_apple_night`].
pub async fn rehearse_new_apple(cx: &Cx, now: DbTime) -> Result<NightRehearsal, Error> {
    let goods = Goods::rehearsed(&cx.db);
    let night = night(&cx.db, &Live { cx, goods: &goods }, now).await?;
    let goods = goods.rehearse().await?;
    Ok(NightRehearsal { goods, night })
}

async fn night(db: &Db, world: &impl World, now: DbTime) -> Result<Value, Error> {
    let mut results = Vec::new();
    let mut ok = true;
    let mut old_pages = None;
    for shop in &NEW_APPLE_SHOPS {
        if is_ours(db, shop).await? {
            let (fine, result, pages) = night_of(db, world, shop, now).await?;
            ok &= fine;
            results.push(result);
            if !pages.is_empty()
                && let Err(error) = world.refresh(pages).await
            {
                tracing::error!(shop = shop.campaign, %error, "new-apple: written, but the pages stay old until they expire");
                old_pages = old_pages.or(Some(error));
            }
        } else {
            ok = false;
            results.push(json!({ "shop": shop.campaign, "error": "not_eno_run" }));
        }
    }
    if let Some(error) = old_pages {
        return Err(error);
    }
    Ok(json!({ "ok": ok, "results": results }))
}

/// What the pages said, by row.
#[derive(Default)]
struct Read {
    changes: Vec<PriceChange>,
    retire: Vec<String>,
    restore: Vec<String>,
    confirmed: Vec<String>,
    /// Out of time: no fault of the reader.
    skipped: Vec<String>,
    unknown: Vec<(String, String)>,
}

async fn read_rows(world: &impl World, shop: &NewAppleShop, rows: &[Row]) -> Result<Read, Error> {
    let deadline = world.now_ms() + SHOP_BUDGET_MS;
    let mut read = Read::default();
    for row in rows {
        let id = || row.id.clone();
        if world.now_ms() > deadline {
            read.skipped.push(id());
            continue;
        }
        let url = page_url_of_tracking_link(row.url.as_deref());
        let sku = row.external_id.strip_prefix(NEW_APPLE_PREFIX);
        let sku = sku.filter(|sku| !sku.is_empty());
        let model = row.model.as_deref().filter(|model| !model.is_empty());
        let (Some(url), Some(sku), Some(model)) = (url, sku, model) else {
            let why = "no page url / sku / model".to_owned();
            read.unknown.push((id(), why));
            continue;
        };
        world.pause().await?;
        let page = world.read(shop, &url, sku, model).await;
        match verdict_for(row.price, &row.status, Some(model), &page) {
            RowVerdict::Unknown { why } => read.unknown.push((id(), why)),
            RowVerdict::Retire => read.retire.push(id()),
            RowVerdict::Restore => {
                read.restore.push(id());
                read.confirmed.push(id());
            }
            RowVerdict::None if row.status == "active" => read.confirmed.push(id()),
            RowVerdict::None => {}
            RowVerdict::Price { to, restore } => {
                read.changes.push(PriceChange {
                    id: id(),
                    external_id: row.external_id.clone(),
                    from: row.price,
                    to,
                    affiliate_url: None,
                });
                read.confirmed.push(id());
                if restore {
                    read.restore.push(id());
                }
            }
        }
    }
    Ok(read)
}

/// The rows of one shop: whether all is well, the shop's result, and the pages to refresh.
async fn night_of(
    db: &Db,
    world: &impl World,
    shop: &NewAppleShop,
    now: DbTime,
) -> Result<(bool, Value, Purge), Error> {
    let rows = rows_of(db, shop).await?;
    let read = read_rows(world, shop, &rows).await?;

    // Over the active rows alone. A sold row whose page now leads to its successor is unknown every night.
    let active: HashSet<&str> = rows
        .iter()
        .filter(|row| row.status == "active")
        .map(|row| row.id.as_str())
        .collect();
    let is_active = |id: &String| active.contains(id.as_str());
    let unknown_active = read.unknown.iter().filter(|(id, _)| is_active(id)).count();
    let asked = active.len() - read.skipped.iter().filter(|id| is_active(id)).count();
    #[allow(clippy::cast_precision_loss)]
    let many = unknown_active as f64 > asked as f64 * UNKNOWN_RED_FRACTION;
    let unknown_red = unknown_active >= UNKNOWN_RED_MIN && many;

    // A week without evidence is not "in stock", whatever tonight's reader could do.
    let seen: HashSet<&String> = read.confirmed.iter().chain(&read.skipped).collect();
    let limit = stale_before(now);
    let stale: Vec<String> = rows
        .iter()
        .filter(|row| is_active(&row.id) && !seen.contains(&row.id))
        .filter(|row| row.confirmed_at.is_none_or(|at| at < limit))
        .map(|row| row.id.clone())
        .collect();
    let retire_red = read.retire.len() > retire_cap(active.len());

    // A reader that cannot be trusted writes nothing; too many sold at once holds the sales alone.
    let trusted = !unknown_red;
    let hold_sales = retire_red || unknown_red;
    // Prices first: a row comes back with the price of today.
    let mut priced = 0;
    if trusted && !read.changes.is_empty() {
        priced = world.write_prices(&read.changes).await?;
    }
    let mut retired = 0;
    if !hold_sales && !read.retire.is_empty() {
        retired = world.move_stock(&read.retire, &[]).await?.retired;
    }
    let mut screened = None;
    let mut restored = 0;
    if trusted && !read.restore.is_empty() {
        let (decision, hidden) = world.screen(&read.restore, shop.name).await?;
        if !decision.restock.is_empty() {
            restored = world.move_stock(&[], &decision.restock).await?.restored;
        }
        screened = Some((decision, hidden));
    }
    let mut stamped = 0;
    if trusted && !read.confirmed.is_empty() {
        stamped = world.confirm(shop, &read.confirmed).await?;
    }
    let mut stale_sold = 0;
    if !stale.is_empty() {
        stale_sold = world.move_stock(&stale, &[]).await?.retired;
        world.warn(format!(
            "new-apple: {} {} active rows unconfirmed for 7 days went to sold",
            shop.campaign,
            stale.len()
        ));
    }
    if hold_sales && !read.retire.is_empty() {
        world.warn(format!(
            "new-apple: {} would sell {} of {} active rows (cap {}, {} unknown) — none sold; check the page reader",
            shop.campaign,
            read.retire.len(),
            active.len(),
            retire_cap(active.len()),
            read.unknown.len()
        ));
    }
    if unknown_red {
        let whys: Vec<&str> = read.unknown.iter().take(3).map(|u| u.1.as_str()).collect();
        world.warn(format!(
            "new-apple: {} {unknown_active} of {} active rows UNKNOWN — e.g. {}",
            shop.campaign,
            active.len(),
            whys.join(" · ")
        ));
    }

    // Also the pages of prices that were not written, as the TypeScript does.
    let priced_rows = read.changes.iter().map(|change| &change.id);
    let sold = read.retire.iter().filter(|_| retired > 0);
    let back = screened.iter().flat_map(|(decision, _)| &decision.restock);
    let old = stale.iter().filter(|_| stale_sold > 0);
    let pages = pages_of(priced_rows.chain(sold).chain(back).chain(old));

    let sample = read.unknown.iter().take(5);
    let sample: Vec<Value> = sample
        .map(|(id, why)| json!({ "id": id, "why": why }))
        .collect();
    let mut result = json!({
        "shop": shop.campaign,
        "rows": rows.len(),
        "active": active.len(),
        "priced": priced,
        "retired": retired,
        "retireHeld": if hold_sales { read.retire.len() } else { 0 },
        "restored": restored,
        "stamped": stamped,
        "staleSold": stale_sold,
        "trusted": trusted,
        "budgetSkipped": read.skipped.len(),
        "unknown": read.unknown.len(),
        "unknownSample": sample,
    });
    if let (Some((decision, hidden)), Some(result)) = (&screened, result.as_object_mut()) {
        result.extend(restock_report(decision, *hidden));
    }
    Ok((stale.is_empty() && !hold_sales, result, pages))
}

#[cfg(test)]
#[path = "new_apple_night_tests.rs"]
mod tests;

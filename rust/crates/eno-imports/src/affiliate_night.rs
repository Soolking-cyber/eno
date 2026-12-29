//! `src/lib/affiliate-night.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
//!
//! What the shops ask and have tonight, brought to our listings of their goods: prices, sold out, back in stock. What a read does not name
//! goes off sale only after a complete read, above two floors and under one cap a night. What the shop itself calls sold out, or no longer
//! used, has no cap: the next night brings it back, and the answer says when it was much.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use eno_base::eno_run_partners::{eno_run_partner_sql, is_eno_run_partner};
use eno_base::retired_imports::{CampaignSource, ImportableCampaign, importable_campaign};
use eno_bridge::{Pattern, Purge};
use eno_core::accesstrade_removal::CAMPAIGN_SELLER_IDS;
use eno_core::cx::{Cx, Error};
use eno_db::{BoxFuture, DbError, DbTime, sqlx};
use eno_listings::new_apple::NOT_NEW_APPLE_SQL;
use eno_listings::restock_screen::{RestockDecision, restock_report};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::utf16_truncate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::accesstrade_crawl_feed::fetch_crawl_prices;
use crate::accesstrade_restore::{FeedItem, NameUrl, keep_used_rows};
use crate::affiliate_price_refresh::{
    AccessTrade, ExistingListing, FeedPrices, PriceChange, Stock, campaigns_from_env, diff_prices,
    merchant_name_for,
};
use crate::new_apple_night::{NightRehearsal, sell_stale_new_apple};
use crate::shop_goods::Goods;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NightSource {
    /// The datafeeds of AccessTrade.
    #[serde(rename = "feed")]
    Feed,
    /// The shops' own pages.
    #[serde(rename = "crawl")]
    Crawl,
}

/// What the job's route answers.
#[derive(Clone, Debug, PartialEq)]
pub struct NightAnswer {
    /// 502 makes the job count as failed; what could be written is written.
    pub status: StatusCode,
    pub body: Value,
}

impl IntoResponse for NightAnswer {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}

/// A read of a shop, from either source.
#[derive(Clone, Debug, Default)]
pub(crate) struct NightFeed {
    pub(crate) prices: IndexMap<String, FeedItem>,
    pub(crate) unpriced: IndexMap<String, NameUrl>,
    pub(crate) seen_ids: IndexSet<String>,
    pub(crate) seen: usize,
    pub(crate) complete: bool,
    pub(crate) dropped: usize,
    /// Only a read of the pages has the rest.
    pub(crate) crawl: Option<CrawlExtra>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CrawlExtra {
    pub(crate) new_skus: IndexSet<String>,
    pub(crate) sold_out_skus: IndexSet<String>,
    pub(crate) sold_out_distrusted: usize,
    pub(crate) read: Value,
}

impl From<FeedPrices> for NightFeed {
    fn from(feed: FeedPrices) -> Self {
        Self {
            prices: feed.prices,
            unpriced: feed.unpriced,
            seen_ids: feed.seen_ids,
            seen: feed.seen,
            complete: feed.complete,
            dropped: feed.dropped,
            crawl: None,
        }
    }
}

/// Everything the night asks of others; a test answers itself.
pub(crate) trait Sources: Send + Sync {
    fn sell_stale(&self) -> BoxFuture<'_, Result<Value, Error>>;
    fn campaign_id<'a>(
        &'a self,
        campaign: &'a str,
        key: &'a str,
        deadline: i64,
    ) -> BoxFuture<'a, Result<Option<String>, Error>>;
    fn feed<'a>(
        &'a self,
        campaign: &'a str,
        key: &'a str,
        campaign_id: &'a str,
        deadline: i64,
    ) -> BoxFuture<'a, Result<NightFeed, Error>>;
    fn crawl<'a>(
        &'a self,
        campaign: &'a str,
        campaign_id: &'a str,
        deadline: i64,
        shown: &'a [String],
    ) -> BoxFuture<'a, Result<NightFeed, Error>>;
    /// Takes what the shop does not call used out of the prices, and names it.
    fn keep_used(&self, feed: &mut NightFeed) -> IndexSet<String>;
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        merchant: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>>;
    fn links_to_staff<'a>(&'a self, seller: &'a str)
    -> BoxFuture<'a, Result<Vec<String>, DbError>>;
    fn save_links<'a>(
        &'a self,
        links: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<u64, DbError>>;
    fn stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>>;
    fn prices<'a>(&'a self, changes: &'a [PriceChange]) -> BoxFuture<'a, Result<u64, DbError>>;
    /// Whether a shop that nobody owns may be written too. The site's login changes only the goods of the shops eno runs.
    fn unowned_shops(&self) -> bool;
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, ()>;
}

struct Live<'c> {
    cx: &'c Cx,
    goods: &'c Goods,
}

impl Sources for Live<'_> {
    fn sell_stale(&self) -> BoxFuture<'_, Result<Value, Error>> {
        Box::pin(sell_stale_new_apple(self.cx, self.goods, DbTime::now()))
    }
    fn campaign_id<'a>(
        &'a self,
        campaign: &'a str,
        key: &'a str,
        deadline: i64,
    ) -> BoxFuture<'a, Result<Option<String>, Error>> {
        Box::pin(async move {
            let shop = AccessTrade::new(self.cx, key, Some(deadline));
            shop.campaign_id_for(campaign).await
        })
    }
    fn feed<'a>(
        &'a self,
        campaign: &'a str,
        key: &'a str,
        campaign_id: &'a str,
        deadline: i64,
    ) -> BoxFuture<'a, Result<NightFeed, Error>> {
        Box::pin(async move {
            let shop = AccessTrade::new(self.cx, key, Some(deadline));
            let feed = shop.fetch_feed_prices(campaign, campaign_id).await?;
            Ok(feed.into())
        })
    }
    fn crawl<'a>(
        &'a self,
        campaign: &'a str,
        campaign_id: &'a str,
        deadline: i64,
        shown: &'a [String],
    ) -> BoxFuture<'a, Result<NightFeed, Error>> {
        Box::pin(async move {
            let feed = fetch_crawl_prices(self.cx, campaign, campaign_id, Some(deadline), shown)
                .await
                .map_err(|error| Error::Other(error.to_string()))?;
            let price = |(id, p): (String, crate::accesstrade_crawl_feed::FeedPrice)| {
                let item = FeedItem {
                    price: p.price,
                    affiliate_url: p.affiliate_url,
                    name: p.name,
                    url: p.url,
                };
                (id, item)
            };
            let named = |(id, p): (String, crate::accesstrade_crawl_feed::Unpriced)| {
                let named = NameUrl {
                    name: p.name,
                    url: p.url,
                };
                (id, named)
            };
            Ok(NightFeed {
                prices: feed.prices.into_iter().map(price).collect(),
                unpriced: feed.unpriced.into_iter().map(named).collect(),
                seen_ids: feed.seen_ids,
                seen: feed.seen,
                complete: feed.complete,
                dropped: feed.dropped,
                crawl: Some(CrawlExtra {
                    new_skus: feed.new_skus,
                    sold_out_skus: feed.sold_out_skus,
                    sold_out_distrusted: feed.sold_out_distrusted,
                    read: feed.read,
                }),
            })
        })
    }
    fn keep_used(&self, feed: &mut NightFeed) -> IndexSet<String> {
        keep_used_rows(&mut feed.prices, &feed.unpriced)
    }
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        merchant: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>> {
        Box::pin(self.goods.screen(ids, merchant))
    }
    fn links_to_staff<'a>(
        &'a self,
        seller: &'a str,
    ) -> BoxFuture<'a, Result<Vec<String>, DbError>> {
        Box::pin(self.goods.links_to_staff(seller))
    }
    fn save_links<'a>(
        &'a self,
        links: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(self.goods.save_links(links))
    }
    fn stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>> {
        Box::pin(self.goods.stock(retire, restore))
    }
    fn prices<'a>(&'a self, changes: &'a [PriceChange]) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(self.goods.prices(changes))
    }
    fn unowned_shops(&self) -> bool {
        false
    }
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, ()> {
        Box::pin(async {
            if !self.goods.is_rehearsal() {
                self.cx.bridge.refresh(&self.cx.db, pages).await;
            }
        })
    }
}

const MINUTE_MS: i64 = 60_000;
const REVALIDATE_LOOKBACK_MS: i64 = 48 * 60 * MINUTE_MS;
const REVALIDATE_CAP: usize = 3000;
const FEED_BUDGET_MIN: i64 = 12;
const CRAWL_BUDGET_MIN: i64 = 40;
/// Below this many matches a read decides nothing about what is gone…
const MIN_ROWS_TO_RECONCILE: usize = 20;
/// …nor below this share of what is on sale.
const MIN_FEED_FRACTION: f64 = 0.5;
/// So much may go to sold in a night.
const MAX_RETIRE_FRACTION: f64 = 0.1;
const MAX_RETIRE_FLOOR: usize = 25;
const SAMPLE: usize = 5;

pub async fn affiliate_night(ctx: &Cx, source: NightSource) -> NightAnswer {
    let goods = &Goods::of(&ctx.db);
    night(ctx, &Live { cx: ctx, goods }, source).await
}

/// What a night now would say and write. The shops are read as in a night, and nothing stays.
///
/// # Errors
/// The transaction that takes the steps back. What fails before it is in the night's own answer.
pub async fn rehearse_affiliate_night(
    ctx: &Cx,
    source: NightSource,
) -> Result<NightRehearsal, Error> {
    let goods = Goods::rehearsed(&ctx.db);
    let others = Live {
        cx: ctx,
        goods: &goods,
    };
    let night = night(ctx, &others, source).await.body;
    let goods = goods.rehearse().await?;
    Ok(NightRehearsal { goods, night })
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn error_line(campaign: &str, error: &str) -> Value {
    json!({ "campaign": campaign, "error": error })
}

pub(crate) async fn night(ctx: &Cx, others: &dyn Sources, source: NightSource) -> NightAnswer {
    let crawl = source == NightSource::Crawl;
    let key = ctx.config.get("ACCESSTRADE_KEY");
    let now = || DbTime::now().millis();
    let minutes = if crawl {
        CRAWL_BUDGET_MIN
    } else {
        FEED_BUDGET_MIN
    };
    let deadline = now() + minutes * MINUTE_MS;
    let mut results: Vec<Value> = Vec::new();
    if key.is_some() {
        let stale = others.sell_stale().await.unwrap_or_else(|error| {
            let why = utf16_truncate(&error.to_string(), 120);
            json!({ "staleNewApple": "failed", "error": why })
        });
        if stale.get("staleNewApple").and_then(Value::as_f64) != Some(0.0) {
            results.push(stale);
        }
    }
    let campaigns = campaigns_from_env(ctx.config.get(if crawl {
        "ACCESSTRADE_CRAWL_CAMPAIGNS"
    } else {
        "ACCESSTRADE_CAMPAIGNS"
    }));
    if campaigns.is_empty() {
        tracing::warn!(
            ?source,
            "affiliate night: no campaign is set, none was read"
        );
        return NightAnswer {
            status: StatusCode::OK,
            body: json!({ "ok": true, "results": results, "skipped": "no_campaigns" }),
        };
    }
    let (mut failed, mut blocked) = (0, 0);
    for (i, campaign) in campaigns.iter().enumerate() {
        let left = i64::try_from(campaigns.len() - i).unwrap_or(1);
        let share = if crawl {
            deadline
        } else {
            let start = now();
            start + (deadline - start).max(0) / left
        };
        let spec = importable_campaign(Some(campaign));
        let pages = spec.is_some_and(|spec| spec.source == Some(CampaignSource::Crawl));
        if pages != crawl {
            failed += 1;
            results.push(error_line(campaign, "wrong_source"));
            continue;
        }
        let mut shop = Shop {
            ctx,
            others,
            crawl,
            campaign,
            spec,
            key,
            deadline: share,
            seller: None,
            retired: Vec::new(),
            moved: Vec::new(),
            blocked: 0,
        };
        let done = shop.run().await;
        blocked += shop.blocked;
        match done {
            Ok(Done::Line(line)) => results.push(Value::Object(line)),
            Ok(Done::Refused(error)) => {
                failed += 1;
                results.push(error_line(campaign, error));
            }
            Err(error) => {
                failed += 1;
                tracing::error!(%campaign, %error, "affiliate night: the rest of this shop is not written tonight");
                let why = utf16_truncate(&error.to_string(), 200);
                results.push(error_line(campaign, &why));
                if let Some(seller) = &shop.seller {
                    let also = [shop.retired.as_slice(), &shop.moved].concat();
                    if let Err(error) = flush_recent(ctx, others, seller, also).await {
                        tracing::error!(%campaign, %error, "affiliate night: refresh after a failure");
                    }
                }
            }
        }
    }
    if failed > 0 || blocked > 0 {
        return NightAnswer {
            status: StatusCode::BAD_GATEWAY,
            body: json!({ "ok": false, "failed": failed, "blocked": blocked, "results": results }),
        };
    }
    NightAnswer {
        status: StatusCode::OK,
        body: json!({ "ok": true, "results": results }),
    }
}

/// Refreshes the pages of `also` and of everything of the shop written in two days: what an earlier night failed to refresh comes again.
async fn flush_recent(
    ctx: &Cx,
    others: &dyn Sources,
    seller: &str,
    also: Vec<String>,
) -> Result<Map<String, Value>, DbError> {
    let recent: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "Listing" WHERE "sellerId" = $1 AND "externalId" IS NOT NULL AND "updatedAt" >= $2 ORDER BY id"#,
    )
    .bind(seller)
    .bind(DbTime::from_millis(DbTime::now().millis() - REVALIDATE_LOOKBACK_MS))
    .fetch_all(&ctx.db)
    .await?;
    let ids: IndexSet<String> = also.into_iter().chain(recent).collect();
    let mut pages = Purge::default();
    let said = if ids.len() > REVALIDATE_CAP {
        pages.pattern(Pattern::Listings);
        json!({ "revalidated": "whole-route", "wanted": ids.len() })
    } else {
        ids.iter().for_each(|id| pages.listing(id));
        json!({ "revalidated": ids.len() })
    };
    others.refresh(pages).await;
    Ok(object(said))
}

enum Done {
    Line(Map<String, Value>),
    Refused(&'static str),
}

/// One of our listings of the shop's goods.
#[derive(Clone, sqlx::FromRow)]
struct Held {
    id: String,
    external_id: String,
    price: f64,
    affiliate_url: Option<String>,
    status: String,
    condition: Option<String>,
}

impl Held {
    fn active(&self) -> bool {
        self.status == "active"
    }
}

struct Shop<'a> {
    ctx: &'a Cx,
    others: &'a dyn Sources,
    crawl: bool,
    campaign: &'a str,
    spec: Option<&'static ImportableCampaign>,
    key: Option<&'a str>,
    deadline: i64,
    /// From here on what a failure must still refresh.
    seller: Option<String>,
    retired: Vec<String>,
    moved: Vec<String>,
    blocked: usize,
}

impl Shop<'_> {
    async fn run(&mut self) -> Result<Done, Error> {
        let (ctx, others, campaign) = (self.ctx, self.others, self.campaign);
        let Some((seller, owner, partner)) = self.storefront().await? else {
            return Ok(Done::Refused("no_storefront"));
        };
        self.seller = Some(seller.clone());
        let owner = owner.map(|owner| owner.to_string());
        let eno_run = is_eno_run_partner(Some(&seller), owner.as_deref(), Some(partner));
        if self.spec.is_some_and(|spec| spec.chat_only) && !eno_run {
            return Ok(Done::Refused("chat_only_not_eno_run"));
        }
        let Some(key) = self.key else {
            let mut line = object(json!({ "campaign": campaign, "skipped": "no_key" }));
            line.extend(flush_recent(ctx, others, &seller, Vec::new()).await?);
            return Ok(Done::Line(line));
        };
        let campaign_id = if self.crawl {
            self.spec.and_then(|spec| spec.campaign_id.clone())
        } else {
            others.campaign_id(campaign, key, self.deadline).await?
        };
        let Some(campaign_id) = campaign_id.filter(|id| !id.is_empty()) else {
            return Ok(Done::Refused("not_an_approved_campaign"));
        };
        if !eno_run && !others.unowned_shops() {
            return Ok(Done::Refused("not_eno_run"));
        }
        let mut feed = if self.crawl {
            let shown = self.shown(&seller).await?;
            let read = others.crawl(campaign, &campaign_id, self.deadline, &shown);
            read.await?
        } else {
            let read = others.feed(campaign, key, &campaign_id, self.deadline);
            read.await?
        };
        let used_only = self.spec.is_some_and(|spec| spec.used_only);
        let crawl = feed.crawl.take();
        let not_used = match &crawl {
            Some(crawl) => crawl.new_skus.clone(),
            None if used_only => others.keep_used(&mut feed),
            None => IndexSet::new(),
        };
        let crawl_read = crawl.is_some();
        let crawl = crawl.unwrap_or_default();

        if eno_run {
            self.moved = others.links_to_staff(&seller).await?;
            if !self.moved.is_empty() {
                flush_recent(ctx, others, &seller, self.moved.clone()).await?;
            }
        }
        let held = self.held(&seller, eno_run).await?;

        // What the shop does not call used any more goes first, however much it is; too much of it is said aloud.
        let off_shelf = |l: &Held| {
            not_used.contains(&l.external_id)
                || (used_only && l.condition.as_deref() != Some("used"))
        };
        let ids = |test: &dyn Fn(&Held) -> bool| -> Vec<String> {
            let on_sale = held.iter().filter(|l| l.active() && test(l));
            on_sale.map(|l| l.id.clone()).collect()
        };
        let now_new = ids(&off_shelf);
        let active_all = held.iter().filter(|l| l.active()).count();
        let cap = retire_cap(active_all);
        let now_new_alarm = now_new.len() > cap;
        let sold_not_used = others.stock(&now_new, &[]).await?.retired;
        self.retired.clone_from(&now_new);
        let sample: Vec<&String> = not_used.iter().take(SAMPLE).collect();
        if now_new_alarm {
            self.blocked += 1;
            tracing::warn!(%campaign, rows = now_new.len(), budget = cap, ?sample, "affiliate night: many rows the shop no longer calls used went to sold");
        }

        let shown_sold_out =
            |l: &Held| !off_shelf(l) && crawl.sold_out_skus.contains(&l.external_id);
        let gone_out = ids(&shown_sold_out);
        let sold_out = others.stock(&gone_out, &[]).await?.retired;
        self.retired.extend_from_slice(&gone_out);
        let sold_out_alarm = gone_out.len() > cap.saturating_sub(count(sold_not_used))
            || (!gone_out.is_empty() && gone_out.len() + now_new.len() == active_all);
        if sold_out_alarm || crawl.sold_out_distrusted > 0 {
            self.blocked += 1;
            tracing::warn!(%campaign, rows = gone_out.len(), budget = cap, distrusted = crawl.sold_out_distrusted, "affiliate night: sold out");
        }

        let existing = held.iter().filter(|l| !off_shelf(l) && !shown_sold_out(l));
        let by_id: HashMap<&str, &Held> = existing.clone().map(|l| (l.id.as_str(), l)).collect();
        let status = |id: &String| by_id.get(id.as_str()).map(|l| l.status.as_str());
        let existing: Vec<ExistingListing> = existing
            .map(|l| ExistingListing {
                id: l.id.clone(),
                external_id: Some(l.external_id.clone()),
                price: l.price,
                affiliate_url: l.affiliate_url.clone(),
            })
            .collect();
        let diff = diff_prices(&existing, &feed.prices, Some(&feed.seen_ids));
        let mut changes = diff.changes;
        changes.retain(|change| matches!(status(&change.id), Some("active" | "sold")));
        let mut staff_links = 0;
        let mut line = Map::new();
        let changed = if eno_run {
            let links = changes.iter();
            let links: Vec<(String, String)> = links
                .filter_map(|c| Some((c.id.clone(), c.affiliate_url.clone()?)))
                .collect();
            // The pages of such a shop show no link, so only a price is a change of them.
            changes.retain(moved_price);
            changes.iter_mut().for_each(|c| c.affiliate_url = None);
            let written = others.prices(&changes).await?;
            staff_links = others.save_links(&links).await?;
            written
        } else {
            others.prices(&changes).await?
        };

        let active_held = by_id.values().filter(|l| l.active()).count();
        let of_status = |ids: &[String], wanted: &str| -> Vec<String> {
            let some = ids.iter().filter(|id| status(id) == Some(wanted));
            some.cloned().collect()
        };
        let matched_active = of_status(&diff.present_ids, "active").len();
        let retire_candidates = of_status(&diff.missing_ids, "active");
        let retire_cap = cap
            .saturating_sub(count(sold_not_used))
            .saturating_sub(count(sold_out));
        let capped_out = retire_candidates.len() > retire_cap;
        let floors_hold = feed.complete
            && matched_active >= MIN_ROWS_TO_RECONCILE
            && matched_active as f64 >= active_held as f64 * MIN_FEED_FRACTION;
        let may_retire = floors_hold && !capped_out;

        let restore_candidates = of_status(&diff.present_ids, "sold");
        let mut screen = None;
        let mut screen_error = false;
        if !restore_candidates.is_empty() {
            let merchant = merchant_name_for(campaign);
            match others.screen(&restore_candidates, merchant).await {
                Ok(decision) => screen = Some(decision),
                Err(error) => {
                    screen_error = true;
                    tracing::error!(%campaign, %error, "affiliate night: the restock screen failed, nothing is restored tonight");
                }
            }
        }
        // The shop's own pages are trusted enough to take a long list down night by night.
        let drain: Vec<String> = if self.crawl && !may_retire && capped_out && floors_hold {
            retire_candidates.iter().take(retire_cap).cloned().collect()
        } else {
            Vec::new()
        };
        let restore = screen.as_ref().map(|(decision, _)| &decision.restock);
        let gone = if may_retire {
            &retire_candidates
        } else {
            &drain
        };
        let stock = others
            .stock(gone, restore.map_or(&[], Vec::as_slice))
            .await?;
        if !may_retire {
            tracing::warn!(%campaign, complete = feed.complete, matched_active, active_held, candidates = retire_candidates.len(), cap = retire_cap, "affiliate night: nothing missing is retired");
        }
        if self.crawl && (!feed.complete || (!may_retire && !retire_candidates.is_empty())) {
            self.blocked += 1;
        }

        let mut touched: Vec<String> = changes.into_iter().map(|c| c.id).collect();
        if let Some((decision, _)) = &screen {
            touched.extend(decision.hide.iter().map(|flag| flag.id.clone()));
        }
        for more in [&now_new, &gone_out, &self.moved, &drain] {
            touched.extend_from_slice(more);
        }
        let flushed = flush_recent(ctx, others, &seller, touched).await?;

        let mut put = |name: &str, value: Value| {
            line.insert(name.to_owned(), value);
        };
        put("campaign", json!(campaign));
        if crawl_read {
            put("crawl", crawl.read);
        }
        put("feedRows", json!(feed.seen));
        put("feedDropped", json!(feed.dropped));
        put("feedNotUsed", json!(not_used.len()));
        put("soldNotUsed", json!(sold_not_used));
        put("nowNewAlarm", json!(now_new_alarm));
        put("soldOut", json!(sold_out));
        if sold_out_alarm {
            put("soldOutAlarm", json!(true));
        }
        if crawl.sold_out_distrusted > 0 {
            put("soldOutDistrusted", json!(crawl.sold_out_distrusted));
        }
        if now_new_alarm {
            put("notUsedSample", json!(sample));
        }
        put("listings", json!(existing.len()));
        if self.crawl {
            let ours: HashSet<&str> = held.iter().map(|l| l.external_id.as_str()).collect();
            let others = feed
                .prices
                .keys()
                .filter(|sku| !ours.contains(sku.as_str()));
            let not_held: Vec<&String> = others.collect();
            if !not_held.is_empty() {
                put("notHeld", json!(not_held.len()));
                let sample: Vec<_> = not_held.into_iter().take(SAMPLE).collect();
                put("notHeldSample", json!(sample));
            }
        }
        put("changed", json!(changed));
        if eno_run {
            put("enoRun", json!(true));
            put("staffLinks", json!(staff_links));
        }
        put("unchanged", json!(diff.unchanged));
        put("missingFromFeed", json!(diff.missing_from_feed));
        put("stock", json!(stock));
        put("mayRetire", json!(may_retire));
        put("cappedOut", json!(capped_out));
        if !drain.is_empty() {
            put("drained", json!(drain.len()));
        }
        put("matchedActive", json!(matched_active));
        put("activeHeld", json!(active_held));
        put("retireCandidates", json!(retire_candidates.len()));
        put("retireCap", json!(retire_cap));
        if let Some((decision, hidden)) = &screen {
            line.extend(restock_report(decision, *hidden));
        } else if screen_error {
            let failed = json!({ "failed": true, "candidates": restore_candidates.len() });
            put("restockScreen", failed);
        }
        line.extend(flushed);
        Ok(Done::Line(line))
    }

    /// The shop's page with us: nobody's, or one eno itself runs.
    async fn storefront(&self) -> Result<Option<(String, Option<Uuid>, bool)>, DbError> {
        let mut pinned = CAMPAIGN_SELLER_IDS.iter();
        let pinned = pinned.find(|(campaign, _)| *campaign == self.campaign);
        let (column, wanted) = match pinned {
            Some((_, id)) => ("id", *id),
            None => ("name", merchant_name_for(self.campaign)),
        };
        let ours = eno_run_partner_sql("");
        let sql = format!(
            r#"SELECT id, "ownerId", "officialPartner" FROM "Seller" WHERE {column} = $1 AND ("ownerId" IS NULL OR {ours}) ORDER BY id LIMIT 1"#
        );
        // Only fixed names and the pinned pairs are put in.
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(wanted)
            .fetch_optional(&self.ctx.db)
            .await?)
    }

    async fn shown(&self, seller: &str) -> Result<Vec<String>, DbError> {
        let sql = format!(
            r#"SELECT "externalId" FROM "Listing" WHERE "sellerId" = $1 AND status = 'active' AND "externalId" IS NOT NULL AND {NOT_NEW_APPLE_SQL} ORDER BY id"#
        );
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(seller)
            .fetch_all(&self.ctx.db)
            .await?)
    }

    /// The link of a shop eno runs is the staff's one.
    async fn held(&self, seller: &str, eno_run: bool) -> Result<Vec<Held>, DbError> {
        let sql = format!(
            r#"SELECT l.id, l."externalId" AS external_id, l.price, CASE WHEN $2 THEN p.url ELSE l."affiliateUrl" END AS affiliate_url,
                      l.status, l.condition
                 FROM "Listing" l LEFT JOIN shop_links($1) p ON p.listing = l.id
                WHERE l."sellerId" = $1 AND l."externalId" IS NOT NULL AND {NOT_NEW_APPLE_SQL} ORDER BY l.id"#
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(seller)
            .bind(eno_run)
            .fetch_all(&self.ctx.db)
            .await?)
    }
}

#[allow(clippy::float_cmp)]
fn moved_price(change: &PriceChange) -> bool {
    change.from != change.to
}

fn count(rows: u64) -> usize {
    usize::try_from(rows).unwrap_or(usize::MAX)
}

fn retire_cap(active: usize) -> usize {
    MAX_RETIRE_FLOOR.max((active as f64 * MAX_RETIRE_FRACTION).floor() as usize)
}

#[cfg(test)]
#[path = "affiliate_night_tests.rs"]
mod tests;

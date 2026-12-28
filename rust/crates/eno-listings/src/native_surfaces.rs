//! `src/lib/native-surfaces.ts`; unit `shared:lib#32`, note `shared-lib-32.md`.
//!
//! What the system surfaces of the iPhone app show: the tiles of the Home Screen widget here, the photo of a chat notification in
//! `eno_trust::native_push`, because the push below this crate needs it. No seller, no contact, no person is on a tile.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eno_base::edition::EditionConfig;
use eno_base::feed_text::cut_text;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::price_unit::{display_price_unit, price_unit_suffix};
use eno_base::vnd::{self, CompactPair, MoneyLocale};
use eno_core::cx::Cx;
use eno_core::edition_scope::EditionScope;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError};
use futures_util::future::BoxFuture;
use js_compat::number;
use js_compat::text::{is_space, trim};
use serde::Serialize;
use serde_json::{Map, json};
use tokio::sync::watch;
use tokio::time::{Instant, timeout};

pub use eno_trust::native_push::{
    APP_ORIGIN, PhotoWidth, app_image_url, chat_push_photo, first_photo, image_origins,
    push_not_on_app_surfaces,
};

use crate::schema_feed::public_feed_scope;

/// The money texts of `src/lib/vnd.ts`.
trait Money {
    fn full(&self, price: f64, currency: &str, lang: MoneyLocale) -> String {
        vnd::format_money_full(price, currency, lang)
    }
    fn compact(&self, price: f64, lang: MoneyLocale) -> String {
        vnd::compact_vnd(price, if lang == MoneyLocale::Vi { "vi" } else { "en" })
    }
    fn step(&self, price: f64) -> f64 {
        vnd::compact_vnd_step(price)
    }
    fn compact_above(&self, pair: &CompactPair<'_>) -> f64 {
        vnd::card_compact_above(pair)
    }
}

struct Vnd;
impl Money for Vnd {}

#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct WidgetRow {
    pub id: String,
    pub title: String,
    #[sqlx(rename = "titleVi")]
    pub title_vi: Option<String>,
    pub images: String,
    pub price: f64,
    pub currency: String,
    #[sqlx(rename = "priceUnit")]
    pub price_unit: Option<String>,
    #[sqlx(rename = "listingType")]
    pub listing_type: Option<String>,
    #[sqlx(rename = "sellerId")]
    pub seller_id: Option<String>,
}

/// The price as a card writes it, in plain words: "12.8M đ", "8.5M đ/mo", "8,5 triệu / tháng", "Free", "Negotiable".
#[must_use]
pub fn card_price_text(row: &WidgetRow, lang: MoneyLocale) -> String {
    price_text(row, lang, &Vnd)
}

fn price_text(row: &WidgetRow, lang: MoneyLocale, money: &impl Money) -> String {
    let vi = lang == MoneyLocale::Vi;
    if row.price == 0.0 {
        let words = match row.listing_type.as_deref() {
            Some("job") => ("Negotiable", "Thỏa thuận"),
            Some("teacher") => ("Rate on request", "Thù lao: liên hệ"),
            _ => ("Free", "Miễn phí"),
        };
        return if vi { words.1 } else { words.0 }.to_owned();
    }
    let price_unit = row.price_unit.as_deref().unwrap_or_default();
    let price_unit = display_price_unit(price_unit, row.seller_id.as_deref());
    let pair = CompactPair {
        price: row.price,
        prev_price: None,
        price_unit: Some(price_unit),
    };
    let amount = if row.currency == "₫" && row.price >= money.compact_above(&pair) {
        let step = money.step(row.price);
        if row.price % step == 0.0 {
            money.compact(row.price, lang)
        } else {
            let near = number::round(row.price / step) * step;
            format!("≈ {}", money.compact(near, lang))
        }
    } else {
        money.full(row.price, &row.currency, lang)
    };
    let Some(unit) = price_unit_suffix(Some(price_unit)) else {
        return amount;
    };
    match (vi, unit) {
        (true, "month") => format!("{amount} / tháng"),
        (true, "week") => format!("{amount} / tuần"),
        (true, "day") => format!("{amount} / ngày"),
        (true, "hour") => format!("{amount} / giờ"),
        (false, "month") => format!("{amount}/mo"),
        (false, "week") => format!("{amount}/wk"),
        (false, "day") => format!("{amount}/day"),
        (false, "hour") => format!("{amount}/hr"),
        _ => format!("{amount} / {unit}"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WidgetItem {
    pub id: String,
    pub title: String,
    pub price: String,
    pub image: String,
}

/// The tiles in both languages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WidgetFeed {
    pub en: Vec<WidgetItem>,
    pub vi: Vec<WidgetItem>,
}

/// What the largest widget draws (2 × 3), and two more for a photo that does not load.
pub const WIDGET_ITEMS: usize = 8;
const WIDGET_READ: i64 = 40;

/// The tiles of these rows, in their order. `photo` reads a stored list of photos; a row without a usable one has no tile.
#[must_use]
pub fn widget_items(rows: &[WidgetRow], photo: impl Fn(&str) -> Option<String>) -> WidgetFeed {
    items_with(rows, photo, card_price_text)
}

fn items_with(
    rows: &[WidgetRow],
    photo: impl Fn(&str) -> Option<String>,
    price: impl Fn(&WidgetRow, MoneyLocale) -> String,
) -> WidgetFeed {
    let mut feed = WidgetFeed::default();
    let shown = rows
        .iter()
        .filter_map(|row| Some((row, photo(&row.images)?)))
        .take(WIDGET_ITEMS);
    for (row, image) in shown {
        let title_vi = row.title_vi.as_deref().filter(|t| !trim(t).is_empty());
        let item = |title: &str, lang| WidgetItem {
            id: row.id.clone(),
            title: tile_title(title),
            price: price(row, lang),
            image: image.clone(),
        };
        feed.en.push(item(&row.title, MoneyLocale::En));
        let title = title_vi.unwrap_or(&row.title);
        feed.vi.push(item(title, MoneyLocale::Vi));
    }
    feed
}

/// On one line, at most 90 UTF-16 units.
fn tile_title(title: &str) -> String {
    let words = title.split(is_space).filter(|word| !word.is_empty());
    cut_text(&words.collect::<Vec<_>>().join(" "), 90.0)
}

/// The newest listings that the site shows to everyone: the set of `/feed.xml`, without what no surface of the app shows.
async fn read_widget_feed(cx: &Cx) -> Result<WidgetFeed, DbError> {
    // Not from `Config`, which drops an empty value: an empty list of hidden desks refuses, it does not show them.
    let edition = EditionConfig::from_env(|name| std::env::var(name).ok())
        .map_err(|error| DbError::from(sqlx::Error::Configuration(error.into())))?;
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let public = public_feed_scope(&cx.db, &scope).await?;
    let rows = newest(&cx.db, |sql| public.push_where(sql)).await?;
    let origins = image_origins(&cx.config);
    Ok(widget_items(&rows, |images| {
        first_photo(images, PhotoWidth::Tile, &origins)
    }))
}

/// `public` writes one condition over `"Listing" l`.
async fn newest(
    db: &Db,
    public: impl FnOnce(&mut QueryBuilder<Postgres>),
) -> Result<Vec<WidgetRow>, DbError> {
    let mut sql = QueryBuilder::new(
        r#"SELECT l.id, l.title, l."titleVi", l.images, l.price, l.currency, l."priceUnit", l."listingType", l."sellerId"
             FROM "Listing" l WHERE "#,
    );
    public(&mut sql);
    push_not_on_app_surfaces(&mut sql);
    sql.push(r#" ORDER BY l."postedAt" DESC, l.id DESC LIMIT "#)
        .push_bind(WIDGET_READ);
    Ok(sql.build_query_as().fetch_all(db).await?)
}

/// Tiles as new as this are served without a question.
const TTL: Duration = Duration::from_secs(600);
/// Older ones never: they may show what was taken down since.
const MAX_STALE: Duration = Duration::from_secs(1800);
/// After a failed read.
const RETRY: Duration = Duration::from_secs(60);
const READ_LIMIT: Duration = Duration::from_secs(30);

type Feed = Arc<WidgetFeed>;

/// The one feed of the process, however many phones ask.
#[derive(Default)]
struct Memory(Mutex<State>);

#[derive(Default)]
struct State {
    held: Option<(Feed, Instant)>,
    /// The read under way, which all callers share. `None` in it until the read has ended.
    building: Option<watch::Receiver<Option<Option<Feed>>>>,
    failed_at: Option<Instant>,
}

static MEMORY: LazyLock<Arc<Memory>> = LazyLock::new(Arc::default);

/// `None` while there is no feed: the first read failed, or the last good one is over 30 minutes old. Never an error.
pub async fn widget_feed(cx: &Cx) -> Option<Arc<WidgetFeed>> {
    let owned = cx.clone();
    let read = async move { read_widget_feed(&owned).await };
    let start = |work| {
        // The work ends itself; this limit is only above its own.
        let limit = READ_LIMIT + Duration::from_secs(5);
        cx.db.spawn_tracked("widget feed", limit, work);
    };
    MEMORY.feed(read, start).await
}

impl Memory {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `read` runs only when a new feed is due and no other read is under way. `start` runs it as a task of its own, so that a phone that
    /// hangs up does not end it.
    async fn feed(
        self: &Arc<Self>,
        read: impl Future<Output = Result<WidgetFeed, DbError>> + Send + 'static,
        start: impl FnOnce(BoxFuture<'static, ()>),
    ) -> Option<Feed> {
        let mut building = {
            let now = Instant::now();
            let mut state = self.state();
            let age = |at: Instant| now.saturating_duration_since(at);
            if let Some((feed, at)) = &state.held
                && age(*at) < TTL
            {
                return Some(Arc::clone(feed));
            }
            // A read that broke down has closed its channel.
            let running = state.building.take().filter(|b| b.has_changed().is_ok());
            let rested = state.failed_at.is_none_or(|at| age(at) >= RETRY);
            state.building = match running {
                None if rested => {
                    let (ended, building) = watch::channel(None);
                    start(Box::pin(Arc::clone(self).build(read, ended)));
                    Some(building)
                }
                running => running,
            };
            if let Some((feed, at)) = &state.held
                && age(*at) < MAX_STALE
            {
                return Some(Arc::clone(feed));
            }
            state.building.clone()?
        };
        let ended = building.wait_for(Option::is_some).await.ok()?;
        ended.clone().flatten()
    }

    async fn build(
        self: Arc<Self>,
        read: impl Future<Output = Result<WidgetFeed, DbError>> + Send + 'static,
        ended: watch::Sender<Option<Option<Feed>>>,
    ) {
        let feed = match timeout(READ_LIMIT, read).await {
            Ok(Ok(feed)) => Ok(Arc::new(feed)),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err("widget feed read timed out".to_owned()),
        };
        let mut state = self.state();
        match &feed {
            Ok(feed) => state.held = Some((Arc::clone(feed), Instant::now())),
            Err(message) => {
                state.failed_at = Some(Instant::now());
                let info = ErrorInfo {
                    name: None,
                    message: message.clone(),
                    stack: None,
                };
                let op = json!("native-surfaces.widgetFeed");
                log_error(info, Map::from_iter([("op".to_owned(), op)]));
            }
        }
        state.building = None;
        ended.send_replace(Some(feed.ok()));
    }
}

#[cfg(test)]
#[path = "native_surfaces_tests.rs"]
mod tests;

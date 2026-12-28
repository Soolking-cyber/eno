//! `src/lib/syndicate.ts`; unit `shared:lib#56`, note `shared-lib-56.md`.
//!
//! A newly published listing goes to our Telegram channel and Facebook Page. Each channel is there only with its
//! settings, and neither failure stops the other. ⛔ The only way in is [`syndicate_listing_if_public`]: nothing posts a
//! listing without the check that it is public here and now.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    error::Error as StdError,
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eno_base::{
    edition::Edition,
    price_unit::price_unit_suffix,
    vnd::{MoneyLocale, format_money_full},
};
use eno_db::{Db, DbError, Window};
use eno_fetch::{Bounds, Call, Failure, Fetch};
use js_compat::date::to_iso_string;
use serde::Serialize;

use crate::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
};

pub const SYNDICATION_DAILY_CAP: i32 = 40;

const TELEGRAM_API: &str = "https://api.telegram.org";
const GRAPH_API: &str = "https://graph.facebook.com/v21.0";

/// One post, never asked twice (decision 50). Longer than `eno_fetch` waits for a
/// connection, so [`Failure::Timeout`] means that the service has the question. Of a refusal only the start of the body
/// is read, for the log.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(20), 8 * 1024);

/// `formatMoneyFull(price, currency, 'vi')`.
type Money = fn(f64, &str) -> String;

fn money_vi(price: f64, currency: &str) -> String {
    format_money_full(price, currency, MoneyLocale::Vi)
}

/// What posting needs. Cheap to clone.
#[derive(Clone, Debug)]
pub struct SyndicateCx {
    db: Db,
    scope: EditionScope,
    out: Outlets,
}

impl SyndicateCx {
    /// `cx.fetch` is the client for the internet. The settings are read here, once.
    #[must_use]
    pub fn new(cx: &Cx, scope: EditionScope) -> Self {
        Self {
            db: cx.db.clone(),
            scope,
            out: Outlets {
                fetch: cx.fetch.clone(),
                config: SyndicateConfig::new(&cx.config),
                telegram_api: TELEGRAM_API.to_owned(),
                graph_api: GRAPH_API.to_owned(),
                money: money_vi,
            },
        }
    }
}

/// The channels and where they are.
#[derive(Clone, Debug)]
struct Outlets {
    fetch: Fetch,
    config: SyndicateConfig,
    telegram_api: String,
    graph_api: String,
    money: Money,
}

/// What the publish path knows of the listing as it was created.
#[derive(Clone, Debug)]
pub struct SyndicationInput {
    pub id: String,
    pub title: String,
    pub price: f64,
    pub currency: String,
    pub listing_type: Option<String>,
    pub price_unit: Option<String>,
    pub location: String,
    pub district: Option<String>,
    pub image: Option<String>,
    pub category_name: String,
}

/// The money line of a caption, in the Vietnamese format. ⛔ A job's line is a salary, never a sale price; a rent, a
/// service and a wanted ad carry their period.
#[must_use]
pub fn price_line(
    price: f64,
    currency: &str,
    listing_type: Option<&str>,
    price_unit: Option<&str>,
) -> String {
    price_line_with(money_vi, price, currency, listing_type, price_unit)
}

fn price_line_with(
    money: Money,
    price: f64,
    currency: &str,
    listing_type: Option<&str>,
    price_unit: Option<&str>,
) -> String {
    let vi = |unit: &str| match unit {
        "month" => "tháng".to_owned(),
        "hour" => "giờ".to_owned(),
        "week" => "tuần".to_owned(),
        "day" => "ngày".to_owned(),
        other => other.to_owned(),
    };
    match listing_type {
        Some("rent" | "service" | "wanted") => match price_unit_suffix(price_unit) {
            Some(unit) => format!("{} / {}", money(price, currency), vi(unit)),
            None => money(price, currency),
        },
        // `!(price > 0)`
        Some("job") if price.is_nan() || price <= 0.0 => "Lương: thỏa thuận".to_owned(),
        Some("job") => {
            let unit = price_unit_suffix(price_unit).unwrap_or("month");
            format!("Lương: {} / {}", money(price, currency), vi(unit))
        }
        _ => money(price, currency),
    }
}

/// The settings of the channels. A channel is `None` unless both of its values are set.
#[derive(Clone)]
pub struct SyndicateConfig {
    /// Bot token and chat. The token goes into the address, so it is held as text; `Debug` does not print it.
    pub telegram: Option<(String, String)>,
    /// Page id and Page token.
    pub facebook: Option<(String, String)>,
    pub app_url: String,
    /// What the daily cap counts: the Page, else the chat, else the edition.
    pub dest: String,
}

impl SyndicateConfig {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let pair = |a: &str, b: &str| Some((config.get(a)?.to_owned(), config.get(b)?.to_owned()));
        Self {
            telegram: pair("TELEGRAM_BOT_TOKEN", "TELEGRAM_CHAT_ID"),
            facebook: pair("FB_PAGE_ID", "FB_PAGE_TOKEN"),
            app_url: config
                .get("NEXT_PUBLIC_APP_URL")
                .unwrap_or("https://eno.vn")
                .to_owned(),
            dest: config
                .get("FB_PAGE_ID")
                .or_else(|| config.get("TELEGRAM_CHAT_ID"))
                // The server does not start as another edition.
                .unwrap_or(Edition::Marketplace.as_str())
                .to_owned(),
        }
    }
}

/// No key.
impl fmt::Debug for SyndicateConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyndicateConfig")
            .field("telegram", &self.telegram.is_some())
            .field("facebook", &self.facebook.is_some())
            .finish_non_exhaustive()
    }
}

/// `syndicateListingIfPublic`: posts the listing only if the row is verified and active, its seller is shown here and is
/// not the services desk, and the day's allowance has room. Any doubt means no post. Never fails. The caller runs it
/// after its answer to the visitor, once moderation has settled.
pub async fn syndicate_listing_if_public(cx: &SyndicateCx, l: SyndicationInput) {
    match may_post(cx, &l.id).await {
        Ok(true) => syndicate_listing(cx, &l).await,
        Ok(false) => {}
        Err(error) => {
            tracing::error!(id = %l.id, %error, "[syndicate:gate] not posting");
        }
    }
}

async fn may_post(cx: &SyndicateCx, id: &str) -> Result<bool, Box<dyn StdError + Send + Sync>> {
    let row = sqlx::query_as::<_, (bool, String, String)>(
        r#"SELECT verified, status, "sellerId" FROM "Listing" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some((true, status, seller)) = row else {
        return Ok(false);
    };
    if status != "active"
        || cx.scope.is_seller_hidden_here(None, Some(&seller)).await?
        || cx.scope.is_services_desk_listing(Some(&seller)).await?
    {
        return Ok(false);
    }
    // `new Date().toISOString().slice(0, 10)`
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    #[allow(clippy::cast_precision_loss)]
    let day = to_iso_string(now as f64).ok_or("the clock is out of range")?;
    let key = format!("{}:{}", cx.out.config.dest, day.get(..10).unwrap_or(&day));
    let quota = cx
        .db
        .rate_limit_strict("syndicate", &key, SYNDICATION_DAILY_CAP, Window::days(1))
        .await;
    Ok(quota.success)
}

/// Both channels at once. The daily job shares only `facebook`, so only a post there, or one that may be there, is
/// recorded for it.
async fn syndicate_listing(cx: &SyndicateCx, l: &SyndicationInput) {
    let text = cx.out.caption(l);
    futures_util::future::join(cx.out.post_telegram(l, &text), async {
        if cx.out.post_facebook(l, &text).await {
            claim_for_daily(&cx.db, &l.id).await;
        }
    })
    .await;
}

/// The row that keeps the daily job from posting the listing to the Page again. A failure costs one double post at most.
async fn claim_for_daily(db: &Db, id: &str) {
    let written = sqlx::query(
        "INSERT INTO social_posts (listing_id, channel, status) VALUES ($1, 'facebook', 'posted') \
         ON CONFLICT (listing_id, channel) DO NOTHING",
    )
    .bind(id)
    .execute(db.one_write())
    .await;
    if let Err(error) = written {
        tracing::error!(error = %DbError::from(error), "[syndicate:claim]");
    }
}

#[derive(Serialize)]
struct Photo<'a> {
    chat_id: &'a str,
    photo: &'a str,
    caption: &'a str,
}

#[derive(Serialize)]
struct Message<'a> {
    chat_id: &'a str,
    text: &'a str,
}

/// `l.image ? …`: an empty one is none.
fn image(l: &SyndicationInput) -> Option<&str> {
    l.image.as_deref().filter(|image| !image.is_empty())
}

impl Outlets {
    fn listing_url(&self, id: &str) -> String {
        format!("{}/listings/{id}", self.config.app_url)
    }

    fn caption(&self, l: &SyndicationInput) -> String {
        let place = l
            .district
            .as_deref()
            .filter(|district| !district.is_empty())
            .unwrap_or(&l.location);
        let mut line = price_line_with(
            self.money,
            l.price,
            &l.currency,
            l.listing_type.as_deref(),
            l.price_unit.as_deref(),
        );
        if !place.is_empty() {
            line = format!("{line} · {place}");
        }
        format!("{}\n{line}\n{}", l.title, self.listing_url(&l.id))
    }

    async fn post_telegram(&self, l: &SyndicationInput, text: &str) {
        let Some((token, chat_id)) = &self.config.telegram else {
            return;
        };
        let api = format!("{}/bot{token}", self.telegram_api);
        let call = match image(l) {
            Some(photo) => Call::post(format!("{api}/sendPhoto")).json(&Photo {
                chat_id,
                photo,
                caption: text,
            }),
            None => Call::post(format!("{api}/sendMessage")).json(&Message { chat_id, text }),
        };
        self.send("telegram", call).await;
    }

    /// True when the Page took the post or may have taken it.
    async fn post_facebook(&self, l: &SyndicationInput, text: &str) -> bool {
        let Some((page, token)) = &self.config.facebook else {
            return false;
        };
        let base = format!("{}/{page}", self.graph_api);
        let call = match image(l) {
            Some(url) => Call::post(format!("{base}/photos")).form(&[
                ("url", url),
                ("caption", text),
                ("access_token", token),
            ]),
            None => Call::post(format!("{base}/feed")).form(&[
                ("message", text),
                ("link", &self.listing_url(&l.id)),
                ("access_token", token),
            ]),
        };
        self.send("facebook", call).await
    }

    /// A refusal can repeat the token it did not like.
    fn without_tokens(&self, text: String) -> String {
        let telegram = self.config.telegram.as_ref().map(|(token, _)| token);
        let facebook = self.config.facebook.as_ref().map(|(_, token)| token);
        let tokens = telegram.into_iter().chain(facebook);
        tokens.fold(text, |text, token| text.replace(token, "[token]"))
    }

    /// True for a 2xx, and when no answer came in time: the post may be out, and a second one is worse than none.
    /// ⛔ Neither the address nor the body sent is logged: both hold a token.
    async fn send(&self, channel: &'static str, call: Call) -> bool {
        match self.fetch.send(call, BOUNDS).await {
            Ok(reply) if reply.ok() => true,
            Ok(reply) => {
                let status = reply.status();
                let body = self.without_tokens(reply.first_text().await.unwrap_or_default());
                tracing::error!(channel, status, body, "[syndicate] the post was refused");
                false
            }
            Err(error) => {
                tracing::error!(channel, %error, "[syndicate] the post failed");
                error == Failure::Timeout
            }
        }
    }
}

#[cfg(test)]
#[path = "syndicate_tests.rs"]
mod tests;

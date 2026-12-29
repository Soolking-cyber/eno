//! `src/lib/mcp/ad-tools.ts`; unit `shared:lib/mcp#1`, note `shared-lib_mcp-1.md`.
//!
//! The five tools of the paid ads on the signed-in shop server. The money path is [`eno_ads::book`], the same one `POST /api/v1/ads`
//! takes. An unpaid call of a paid tool answers the x402 `PaymentRequired` as [`ToolFailure::PaymentRequired`].
//!
//! What `tools/list` prints is `rust/contract/mcp-ad-tools.json`, written from the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock};

use eno_ads::answer::{self, PENDING_MESSAGE, PaymentRefusal, ad_view, book_failure_message};
use eno_ads::book::{
    self, AD_CREATIVE_MAX_HOURS, AdStats as ShopAd, BookRequest, BookResult, Refusal, Via, book_ad,
    check_ad_listing,
};
use eno_ads::creative_gate::{CREATIVE_ADS_NOT_OPEN, creative_ads_allowed};
use eno_ads::creative_review::{AdReviewer, ReviewOutcome, ReviewStatus, ReviewView};
use eno_ads::offer::{AdKind, AdOffer, Transport, ad_offer, ad_payment_required};
use eno_ads::review_jev::OfferUrls;
use eno_ads::stats::AdStats;
use eno_ads::x402_config::{
    AD_MAX_HOURS, X402Config, ad_hours, ad_price_atomic_for, usdc_text, x402_config,
};
use eno_ads::x402_wire::{MCP_META_PAYMENT, MCP_META_RESPONSE};
use eno_ai::import_photo_check;
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_oauth::protected_resource::Site;
use eno_trust::{ai_moderation, media};
use js_compat::{json as js_json, text};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::mcp_tool_types::{
    McpTool, ToolAnnotations, ToolAnswer, ToolDef, ToolError, ToolFailure, ToolScope,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdToolName {
    GetAdOffer,
    PromoteListing,
    CreateAd,
    GetAdStats,
    ListAds,
}

impl AdToolName {
    pub const ALL: [Self; 5] = [
        Self::GetAdOffer,
        Self::PromoteListing,
        Self::CreateAd,
        Self::GetAdStats,
        Self::ListAds,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GetAdOffer => "get_ad_offer",
            Self::PromoteListing => "promote_listing",
            Self::CreateAd => "create_ad",
            Self::GetAdStats => "get_ad_stats",
            Self::ListAds => "list_ads",
        }
    }

    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.as_str() == name)
    }

    #[must_use]
    pub fn scope(self) -> ToolScope {
        match self {
            Self::GetAdOffer => ToolScope::ListingsRead,
            Self::PromoteListing => ToolScope::ListingsWrite,
            Self::CreateAd => ToolScope::AdsWrite,
            Self::GetAdStats | Self::ListAds => ToolScope::AnalyticsRead,
        }
    }
}

/// What the ad tools run on, made once for the service.
pub struct AdCtx<P> {
    pub cx: Cx,
    pub urls: OfferUrls,
    /// The same one `POST /api/v1/ads` reviews with.
    pub reviewer: Arc<AdReviewer<P>>,
    /// ⛔ The same one the event route counts into: the live figures include what is not stored yet.
    pub stats: Arc<AdStats>,
}

impl<P> std::fmt::Debug for AdCtx<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AdCtx")
    }
}

#[derive(Clone, Debug)]
pub struct ToolDescriptor(pub Value);

/// Empty only if the contract file is broken, which the tests would show.
static DESCRIPTORS: LazyLock<Vec<ToolDescriptor>> = LazyLock::new(|| {
    let file: Value =
        js_json::parse(include_str!("../../../contract/mcp-ad-tools.json")).unwrap_or_default();
    let rows = file.as_array().into_iter().flatten();
    rows.cloned().map(ToolDescriptor).collect()
});

/// The five rows of `tools/list`, in order.
#[must_use]
pub fn ad_tool_descriptors() -> &'static [ToolDescriptor] {
    &DESCRIPTORS
}

static TOOLS: LazyLock<Vec<McpTool>> = LazyLock::new(|| {
    AdToolName::ALL
        .into_iter()
        .zip(ad_tool_descriptors())
        .map(|(name, ToolDescriptor(row))| {
            let hint = |key: &str| row["annotations"][key].as_bool().unwrap_or_default();
            McpTool {
                def: ToolDef {
                    name: name.as_str(),
                    title: row["title"].as_str().unwrap_or_default(),
                    description: row["description"].as_str().unwrap_or_default(),
                    scope: name.scope(),
                    annotations: ToolAnnotations {
                        read_only_hint: hint("readOnlyHint"),
                        destructive_hint: hint("destructiveHint"),
                        idempotent_hint: hint("idempotentHint"),
                        open_world_hint: hint("openWorldHint"),
                    },
                    retired: &[],
                },
                input: row["inputSchema"].clone(),
                output: row["outputSchema"].clone(),
            }
        })
        .collect()
});

/// `AD_TOOLS`, as the server looks a tool up.
#[must_use]
pub fn ad_tools() -> &'static [McpTool] {
    &TOOLS
}

#[derive(Clone, Debug)]
pub struct ToolAuth<'a> {
    pub key_id: &'a str,
    /// Empty for a connection without a shop.
    pub seller_id: &'a str,
    pub profile_id: &'a str,
}

/// `args` as [`parse_ad_args`] gave them; `meta` is the request's `params._meta` when it is an object.
///
/// A payment is booked to its end even when the caller hangs up ([`book_ad`]), and so is a review.
///
/// # Errors
/// What the agent is told, or what goes to the log.
pub async fn call_ad_tool<P>(
    cx: &AdCtx<P>,
    name: AdToolName,
    auth: ToolAuth<'_>,
    args: Value,
    meta: Option<&Map<String, Value>>,
) -> Result<ToolAnswer, ToolFailure>
where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + Sync + 'static,
{
    match name {
        AdToolName::GetAdOffer => get_ad_offer(cx, &auth, &args).await,
        AdToolName::PromoteListing => promote_listing(cx, &auth, &args, meta).await,
        AdToolName::CreateAd => create_ad(cx, &auth, &args, meta).await,
        AdToolName::GetAdStats => get_ad_stats(cx, &auth, &args).await,
        AdToolName::ListAds => list_ads(cx, &auth).await,
    }
}

fn internal(error: impl std::fmt::Display) -> ToolFailure {
    ToolFailure::Internal(Error::Other(error.to_string()))
}

fn refuse(code: &'static str, message: impl Into<std::borrow::Cow<'static, str>>) -> ToolFailure {
    ToolFailure::Tool(ToolError::new(code, message))
}

fn refused(refusal: Refusal) -> ToolFailure {
    refuse(refusal.code, refusal.message)
}

fn value_of(of: impl Serialize) -> Result<Value, ToolFailure> {
    serde_json::to_value(of).map_err(|error| ToolFailure::Internal(error.into()))
}

fn config_of<P>(cx: &AdCtx<P>) -> Result<Option<X402Config>, ToolFailure> {
    let env = |name: &str| cx.cx.config.get(name).map(str::to_owned);
    x402_config(&env).map_err(|_| internal("X402_FACILITATOR_URL is not an address"))
}

/// The hours of a call, or the refusal that names the longest.
fn hours_of(args: &Value, most: u32) -> Result<u32, ToolFailure> {
    ad_hours(args.get("hours"))
        .filter(|hours| *hours <= most)
        .ok_or_else(|| {
            refuse(
                "invalid_input",
                format!("hours must be a whole number from 1 to {most}."),
            )
        })
}

/// A whole number is written as JavaScript writes it, `99000` and not `99000.0`.
fn number(n: f64) -> Value {
    js_json::stringify(&n)
        .ok()
        .and_then(|text| js_json::parse(&text).ok())
        .unwrap_or(Value::Null)
}

/// What [`offer_answer`] reads of an [`AdOffer`].
struct OfferParts {
    available: bool,
    price: Value,
    price_vnd_reference: f64,
    duration_days: f64,
    placements: Value,
    creative_ads: Value,
    audience: Value,
}

impl OfferParts {
    fn of(offer: AdOffer) -> Result<Self, ToolFailure> {
        Ok(Self {
            available: offer.available,
            price: value_of(&offer.price)?,
            price_vnd_reference: offer.price_vnd_reference,
            duration_days: offer.duration_days,
            placements: value_of(&offer.placements)?,
            creative_ads: value_of(&offer.creative_ads)?,
            audience: value_of(&offer.audience)?,
        })
    }
}

fn offer_answer(
    offer: &OfferParts,
    cfg: Option<&X402Config>,
    hours: u32,
    listing: Value,
) -> Result<Value, ToolFailure> {
    let price = |hours: u32| match cfg {
        Some(cfg) => usdc_text(&ad_price_atomic_for(cfg, hours))
            .map(Value::String)
            .map_err(|_| internal("the price is not a whole number")),
        None => Ok(Value::Null),
    };
    let creative = &offer.creative_ads;
    let restrictions = &creative["restrictions"];
    let column = |rows: &Value, key: &str| -> Vec<Value> {
        let rows = rows.as_array().into_iter().flatten();
        rows.map(|row| row[key].clone()).collect()
    };
    let mut refused_classes = column(&restrictions["refused"], "text");
    refused_classes.extend(column(&restrictions["claims_refused"], "text"));
    Ok(json!({
        "available": offer.available,
        "price_usdc": offer.price["usdc"],
        "price_usdc_per_hour": price(1)?,
        "price_usdc_for_hours": price(hours)?,
        "min_hours": 1,
        "max_hours": AD_MAX_HOURS,
        "price_vnd_reference": number(offer.price_vnd_reference),
        "network": offer.price["network"],
        "duration_days": number(offer.duration_days),
        "placements": column(&offer.placements, "text"),
        "public_listings": offer.audience["public_listings"],
        "running_ads": offer.audience["running_ads"],
        "creative_ads": {
            "status": creative["status"],
            "note": creative["note"],
            "placement": creative["placement"]["text"],
            "max_hours": creative["placement"]["max_hours"],
            "refused": refused_classes,
            "permit_classes_allowed": column(&restrictions["permit_classes_allowed"], "class"),
            "policy_url": creative["policy_url"],
        },
        "listing": listing,
    }))
}

async fn get_ad_offer<P>(
    cx: &AdCtx<P>,
    auth: &ToolAuth<'_>,
    args: &Value,
) -> Result<ToolAnswer, ToolFailure> {
    let hours = hours_of(args, AD_MAX_HOURS)?;
    let cfg = config_of(cx)?;
    let offer = ad_offer(&cx.cx, cfg.as_ref(), DbTime::now())
        .await
        .map_err(|error| internal(format!("the ad offer could not be read: {error:?}")))?;
    let mut listing = Value::Null;
    if let Some(id) = args["listingId"].as_str().filter(|id| !id.is_empty()) {
        let checked = check_ad_listing(&cx.cx, id, auth.seller_id)
            .await
            .map_err(internal)?;
        let reason = checked.as_ref().err().map(|refusal| &refusal.message);
        listing = json!({ "id": id, "eligible": checked.is_ok(), "reason": reason });
    }
    let offer = OfferParts::of(offer)?;
    offer_answer(&offer, cfg.as_ref(), hours, listing).map(ToolAnswer::Plain)
}

/// `params._meta["x402/payment"]`. ⛔ A JSON `null` is a payment that was sent: it goes to the booking, not to a new request.
fn payment_of(meta: Option<&Map<String, Value>>) -> Option<&Value> {
    meta?.get(MCP_META_PAYMENT)
}

fn payment_required<P>(
    cx: &AdCtx<P>,
    cfg: &X402Config,
    error: &str,
    hours: u32,
    kind: AdKind,
) -> ToolFailure {
    let asked = ad_payment_required(&cx.urls, cfg, Transport::Mcp, Some(error), hours, kind);
    value_of(asked).map_or_else(|failure| failure, ToolFailure::PaymentRequired)
}

/// A value of the database that the output schema does not list must not fail a client that checks it: it reads as `unknown`.
fn known<'a>(status: &'a str, listed: &[&str]) -> &'a str {
    if listed.contains(&status) {
        status
    } else {
        "unknown"
    }
}

const LIVE_STATUSES: [&str; 4] = ["active", "pending", "unknown", "review"];
const ANY_STATUS: [&str; 5] = ["active", "pending", "unknown", "review", "failed"];

fn ad_out(ad: &book::AdRow) -> Result<Value, ToolFailure> {
    let mut view: answer::AdView = ad_view(ad);
    view.status = known(&view.status, &ANY_STATUS).to_owned();
    value_of(view)
}

/// What came of a paid call, or the payment to ask again for.
enum Booked {
    Answer(ToolAnswer),
    Failed(ToolFailure),
    /// The message of a new payment request.
    PayAgain(String),
}

/// `review` is `create_ad`'s and stands first in its answer.
fn booked(out: BookResult, review: Option<&Value>) -> Booked {
    let answer = |ad: &book::AdRow, message: Value| -> Result<Value, ToolFailure> {
        let mut answer = Map::new();
        if let Some(review) = review {
            answer.insert("review".to_owned(), review.clone());
        }
        answer.insert("ad".to_owned(), ad_out(ad)?);
        answer.insert("message".to_owned(), message);
        Ok(Value::Object(answer))
    };
    let given = match out {
        BookResult::Booked { ad, settlement, .. } => answer(&ad, Value::Null).and_then(|answer| {
            let mut meta = Map::new();
            meta.insert(MCP_META_RESPONSE.to_owned(), value_of(settlement)?);
            Ok(ToolAnswer::WithMeta(answer, meta))
        }),
        BookResult::Pending { ad } => answer(&ad, PENDING_MESSAGE.into()).map(ToolAnswer::Plain),
        BookResult::PaymentInvalid { reason } => {
            return Booked::PayAgain(book_failure_message(PaymentRefusal::Invalid(&reason)));
        }
        BookResult::PaymentFailed { reason, .. } => {
            return Booked::PayAgain(book_failure_message(PaymentRefusal::Failed(&reason)));
        }
        BookResult::Refused(refusal) => Err(refused(refusal)),
        BookResult::Unavailable { message } => Err(refuse("payment_unavailable", message)),
    };
    given.map_or_else(Booked::Failed, Booked::Answer)
}

/// The configuration, or the refusal while nothing is on sale.
fn on_sale<P>(cx: &AdCtx<P>) -> Result<X402Config, ToolFailure> {
    config_of(cx)?.ok_or_else(|| refuse("ads_unavailable", "Ads are not on sale right now."))
}

async fn promote_listing<P>(
    cx: &AdCtx<P>,
    auth: &ToolAuth<'_>,
    args: &Value,
    meta: Option<&Map<String, Value>>,
) -> Result<ToolAnswer, ToolFailure> {
    let cfg = on_sale(cx)?;
    let listing_id = text::trim(args["listingId"].as_str().unwrap_or_default());
    let hours = hours_of(args, AD_MAX_HOURS)?;
    let Some(payment) = payment_of(meta) else {
        // The listing is checked before money is asked for, so nobody signs for an ad that would be refused.
        check_ad_listing(&cx.cx, listing_id, auth.seller_id)
            .await
            .map_err(internal)?
            .map_err(refused)?;
        let asked = "Payment required to buy this ad";
        return Err(payment_required(cx, &cfg, asked, hours, AdKind::Listing));
    };
    let request = BookRequest {
        cfg: cfg.clone(),
        key_id: auth.key_id.to_owned(),
        seller_id: auth.seller_id.to_owned(),
        profile_id: None,
        listing_id: Some(listing_id.to_owned()),
        creative_id: None,
        raw_payload: payment.clone(),
        via: Via::Mcp,
        hours: Some(hours),
    };
    match booked(book_ad(&cx.cx, request).await.map_err(internal)?, None) {
        Booked::Answer(answer) => Ok(answer),
        Booked::Failed(failure) => Err(failure),
        Booked::PayAgain(said) => Err(payment_required(cx, &cfg, &said, hours, AdKind::Listing)),
    }
}

/// The review as `create_ad` states it: whatever is not approved or removed reads `refused`.
fn review_out(mut view: ReviewView) -> Result<Value, ToolFailure> {
    if !matches!(view.status, ReviewStatus::Approved | ReviewStatus::Removed) {
        view.status = ReviewStatus::Refused;
    }
    value_of(view)
}

/// What `create_ad` says when the review did not approve. `site_origin` is that of `OAUTH_ISSUER`.
fn not_approved(outcome: ReviewOutcome, site_origin: &str) -> Result<ToolAnswer, ToolFailure> {
    match outcome {
        ReviewOutcome::Refused { view, .. } => {
            let reasons: Vec<&str> = view.reasons.iter().map(|reason| reason.en).collect();
            let message = format!(
                "Not approved, so nothing to pay: {} See {site_origin}/advertising-policy",
                reasons.join(" ")
            );
            let review = review_out(view)?;
            let answer = json!({ "review": review, "ad": null, "message": message });
            Ok(ToolAnswer::Plain(answer))
        }
        ReviewOutcome::Limited(_) => Err(refuse(
            "review_limit",
            "This shop has asked for too many ad reviews today. Try again tomorrow.",
        )),
        ReviewOutcome::Approved { .. } | ReviewOutcome::Unavailable(_) => Err(refuse(
            "review_unavailable",
            "The review could not run just now; nothing can be paid for. Try again in a few minutes.",
        )),
    }
}

async fn create_ad<P>(
    cx: &AdCtx<P>,
    auth: &ToolAuth<'_>,
    args: &Value,
    meta: Option<&Map<String, Value>>,
) -> Result<ToolAnswer, ToolFailure>
where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + Sync + 'static,
{
    let cfg = on_sale(cx)?;
    let hours = hours_of(args, AD_CREATIVE_MAX_HOURS)?;
    if auth.seller_id.is_empty() {
        return Err(refuse(
            "shop_required",
            "Ads are bought by a shop: connect with a shop account.",
        ));
    }
    // ⛔ The private test: an admin's only, before any review (no model call) and before any payment request.
    if !creative_ads_allowed(&cx.cx, Some(auth.profile_id)).await? {
        return Err(refused(CREATIVE_ADS_NOT_OPEN));
    }
    // The same fields again (the paid call) find the stored verdict: one review, never a second bill.
    let reviewer = Arc::clone(&cx.reviewer);
    let (seller, creative) = (auth.seller_id.to_owned(), args["creative"].clone());
    let outcome = cx
        .cx
        .db
        .run_to_end(async move {
            reviewer
                .review_creative(&seller, &creative, DbTime::now())
                .await
        })
        .await?;
    let (creative_id, view) = match outcome {
        ReviewOutcome::Approved { creative, view } => (creative.id, view),
        other => return not_approved(other, &Site::from_config(&cx.cx.config).origin),
    };
    let review = review_out(view)?;
    let Some(payment) = payment_of(meta) else {
        let asked =
            format!("Payment required to run approved ad creative {creative_id} for {hours} hours");
        return Err(payment_required(cx, &cfg, &asked, hours, AdKind::Creative));
    };
    let request = BookRequest {
        cfg: cfg.clone(),
        key_id: auth.key_id.to_owned(),
        seller_id: auth.seller_id.to_owned(),
        profile_id: Some(auth.profile_id.to_owned()),
        listing_id: None,
        creative_id: Some(creative_id),
        raw_payload: payment.clone(),
        via: Via::Mcp,
        hours: Some(hours),
    };
    match booked(
        book_ad(&cx.cx, request).await.map_err(internal)?,
        Some(&review),
    ) {
        Booked::Answer(answer) => Ok(answer),
        Booked::Failed(failure) => Err(failure),
        Booked::PayAgain(said) => Err(payment_required(cx, &cfg, &said, hours, AdKind::Creative)),
    }
}

/// The figures as they are, the status but for the enum.
fn figures_out(figures: Option<Value>) -> Result<ToolAnswer, ToolFailure> {
    let mut figures = figures.ok_or_else(|| refuse("not_found", "Ad not found in this shop."))?;
    if let Some(status) = figures["status"].as_str() {
        let status = known(status, &ANY_STATUS).to_owned();
        figures["status"] = Value::String(status);
    }
    Ok(ToolAnswer::Plain(figures))
}

async fn get_ad_stats<P>(
    cx: &AdCtx<P>,
    auth: &ToolAuth<'_>,
    args: &Value,
) -> Result<ToolAnswer, ToolFailure> {
    let id = text::trim(args["ad_id"].as_str().unwrap_or_default());
    let figures = cx
        .stats
        .shop_ad_figures(id, auth.seller_id, DbTime::now())
        .await
        .map_err(internal)?;
    figures_out(figures.map(value_of).transpose()?)
}

fn ads_out(ads: Vec<ShopAd>) -> Result<ToolAnswer, ToolFailure> {
    let rows = ads
        .into_iter()
        .map(|mut ad| {
            ad.status = known(&ad.status, &LIVE_STATUSES).to_owned();
            value_of(ad)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ToolAnswer::Plain(json!({ "ads": rows })))
}

/// ⛔ A pure read: no x402 configuration, so nothing is settled by a tool that promises only to read.
async fn list_ads<P>(cx: &AdCtx<P>, auth: &ToolAuth<'_>) -> Result<ToolAnswer, ToolFailure> {
    if auth.seller_id.is_empty() {
        return ads_out(Vec::new());
    }
    ads_out(book::shop_ads(&cx.cx, auth.seller_id, 50, None).await?)
}

/// What zod calls a value it did not expect.
fn kind_of(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite) => "number",
        Some(Value::Number(_)) => "Infinity",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

#[derive(Clone, Copy)]
enum Field {
    Text,
    Number,
}

/// The fields of one object, in the schema's order, and nothing else.
struct Parsed<'a> {
    from: &'a Map<String, Value>,
    into: Map<String, Value>,
    issues: &'a mut Vec<String>,
    under: &'static str,
}

impl Parsed<'_> {
    fn field(&mut self, name: &str, field: Field, required: bool) {
        let value = self.from.get(name);
        let expected = match field {
            Field::Text => "string",
            Field::Number => "number",
        };
        match value {
            None if !required => {}
            Some(value) if kind_of(Some(value)) == expected => {
                self.into.insert(name.to_owned(), value.clone());
            }
            _ => self
                .issues
                .push(issue(&format!("{}{name}", self.under), expected, value)),
        }
    }
}

fn issue(path: &str, expected: &str, got: Option<&Value>) -> String {
    let got = kind_of(got);
    format!("{path}: Invalid input: expected {expected}, received {got}")
}

const CREATIVE_FIELDS: [&str; 8] = [
    "advertiserName",
    "legalName",
    "taxCode",
    "headline",
    "body",
    "imageUrl",
    "clickUrl",
    "permitRef",
];

/// The input schema's parse: unknown keys are dropped, also inside `creative`. `raw` is the arguments after their names were brought up
/// to date; the route passes `{}` for absent or `null` ones.
///
/// # Errors
/// Everything that is wrong, as the route words it: `path: message` joined by `; `.
pub fn parse_ad_args(name: AdToolName, raw: &Value) -> Result<Value, String> {
    let Some(from) = raw.as_object() else {
        return Err(issue("(root)", "object", Some(raw)));
    };
    let mut issues = Vec::new();
    let mut top = Parsed {
        from,
        into: Map::new(),
        issues: &mut issues,
        under: "",
    };
    match name {
        AdToolName::GetAdOffer => {
            top.field("listingId", Field::Text, false);
            top.field("hours", Field::Number, false);
        }
        AdToolName::PromoteListing => {
            top.field("listingId", Field::Text, true);
            top.field("hours", Field::Number, false);
        }
        AdToolName::CreateAd => {
            match from.get("creative") {
                Some(Value::Object(creative)) => {
                    let mut inner = Parsed {
                        from: creative,
                        into: Map::new(),
                        issues: &mut *top.issues,
                        under: "creative.",
                    };
                    for field in CREATIVE_FIELDS {
                        inner.field(field, Field::Text, false);
                    }
                    let inner = Value::Object(inner.into);
                    top.into.insert("creative".to_owned(), inner);
                }
                other => top.issues.push(issue("creative", "object", other)),
            }
            top.field("hours", Field::Number, false);
        }
        AdToolName::GetAdStats => top.field("ad_id", Field::Text, true),
        AdToolName::ListAds => {}
    }
    let parsed = Value::Object(top.into);
    if issues.is_empty() {
        Ok(parsed)
    } else {
        Err(issues.join("; "))
    }
}

#[cfg(test)]
#[path = "mcp_ad_tools_tests.rs"]
mod tests;

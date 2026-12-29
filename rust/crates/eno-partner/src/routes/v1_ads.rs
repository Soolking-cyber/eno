//! `src/app/api/v1/ads/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! Buying an ad over x402, and the shop's ads with their figures. Three things can be bought: a listing of the shop shown first
//! (`listingId`), an ad of its own (`creative`), and one that was approved before (`creativeId`).
//!
//! For a listing the price comes first and the caller second: without `PAYMENT-SIGNATURE` anybody gets the 402 that states it, which is
//! what the clients of x402 expect. ⛔ For an ad of its own it is the other way round: its review costs eno a call to a model, so nobody
//! gets one without a credential, and a refused ad never gets a price.
#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt::Display, sync::Arc};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ads::{
    answer::{PENDING_MESSAGE, PaymentRefusal, ad_view, book_failure_message},
    book::{
        AD_CREATIVE_MAX_HOURS, AdCreativeRef, AdError, BookRequest, BookResult, Refusal,
        Settlement, Via, book_ad, check_ad_creative, shop_ads,
    },
    creative_gate::{CREATIVE_ADS_NOT_OPEN, creative_ads_allowed},
    creative_review::{AdReviewer, ReviewOutcome, ReviewView},
    offer::{AdKind, HEADER_CREATIVE_ID, Transport, ad_payment_required},
    review_jev::OfferUrls,
    x402_config::{AD_MAX_HOURS, BadFacilitatorUrl, X402Config, ad_hours, x402_config},
    x402_wire::{
        HEADER_REQUIRED, HEADER_RESPONSE, HEADER_SIGNATURE, PaymentRequired, decode_header,
        encode_header,
    },
};
use eno_ai::import_photo_check;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbErrorKind, DbTime, RateLimit, Window};
use eno_guard::{BodyFault, ClientIp, JSON_BODY_CAP, Json, bare_500, exports, read_bytes};
use eno_oauth::{
    auth::{ApiAuth, resolve_api_key},
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_trust::{ai_moderation, media};
use js_compat::{
    json::{only_javascript_reads, parse_bytes},
    text::trim,
};
use serde::Serialize;
use serde_json::{Value, json};

/// Of one address in a minute.
const BUYS_PER_IP: i32 = 30;
/// Of a shop's ads.
const SHOWN: i64 = 50;
const NOT_ON_SALE: &str = "Ads are not on sale right now.";

/// What the purchase asks of the rest; the tests stand in for it.
pub(super) trait Desk: Clone + Send + Sync + 'static {
    /// The body of the 402.
    fn price(&self, cfg: &X402Config, tag: &Tag<'_>) -> PaymentRequired;
    fn review(
        &self,
        shop: &str,
        creative: &Value,
    ) -> impl Future<Output = Result<ReviewOutcome, Error>> + Send;
    fn check(
        &self,
        cx: &Cx,
        creative: &str,
        shop: &str,
    ) -> impl Future<Output = Result<Result<AdCreativeRef, Refusal>, AdError>> + Send;
    fn book(
        &self,
        cx: &Cx,
        request: BookRequest,
    ) -> impl Future<Output = Result<BookResult, AdError>> + Send;
}

/// What a 402 states.
#[derive(Clone, Copy)]
pub(super) struct Tag<'a> {
    /// Why it is stated.
    pub error: &'a str,
    pub hours: u32,
    /// The approved ad of the shop's own; None for a listing.
    pub creative: Option<&'a str>,
}

struct Live<P> {
    urls: OfferUrls,
    reviewer: Arc<AdReviewer<P>>,
}

impl<P> Clone for Live<P> {
    fn clone(&self) -> Self {
        Self {
            urls: self.urls.clone(),
            reviewer: Arc::clone(&self.reviewer),
        }
    }
}

impl<P> Desk for Live<P>
where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + 'static,
{
    fn price(&self, cfg: &X402Config, tag: &Tag<'_>) -> PaymentRequired {
        let kind = match tag.creative {
            Some(_) => AdKind::Creative,
            None => AdKind::Listing,
        };
        ad_payment_required(
            &self.urls,
            cfg,
            Transport::Http,
            Some(tag.error),
            tag.hours,
            kind,
        )
    }

    async fn review(&self, shop: &str, creative: &Value) -> Result<ReviewOutcome, Error> {
        self.reviewer
            .review_creative(shop, creative, DbTime::now())
            .await
    }

    async fn check(
        &self,
        cx: &Cx,
        creative: &str,
        shop: &str,
    ) -> Result<Result<AdCreativeRef, Refusal>, AdError> {
        check_ad_creative(cx, creative, shop).await
    }

    async fn book(&self, cx: &Cx, request: BookRequest) -> Result<BookResult, AdError> {
        book_ad(cx, request).await
    }
}

/// `reviewer` is the service's one, made with the photo process (package P1); the MCP server has the same.
pub fn routes<P>(urls: OfferUrls, reviewer: Arc<AdReviewer<P>>) -> Router<Cx>
where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + 'static,
{
    group(Live { urls, reviewer })
}

pub(super) fn group(desk: impl Desk) -> Router<Cx> {
    let post = async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, r: Request| {
        buy(cx, api, ip, r, desk).await
    };
    Router::new().route("/api/v1/ads", exports().get(list).post(post).done())
}

/// None: not configured, so nothing is for sale.
pub(super) fn for_sale(cx: &Cx) -> Result<Option<X402Config>, BadFacilitatorUrl> {
    x402_config(&|name: &str| cx.config.get(name).map(str::to_owned))
}

/// ⚠️ A GET that writes: it first looks up on the chain what became of the shop's open payments, five at most.
async fn list(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("analytics:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let cfg = match for_sale(&cx) {
        Ok(cfg) => cfg,
        Err(error) => return or_500(Err(error), "v1.ads.get"),
    };
    let db = cx.db.clone();
    let ads = db.run_to_end(async move {
        let ads = shop_ads(&cx, &auth.seller_id, SHOWN, cfg.as_ref()).await?;
        Ok::<_, DbError>(ads)
    });
    let answer = ads
        .await
        .map(|ads| reply.ok(&json!({ "ads": ads }), Some(&rate), StatusCode::OK));
    or_500(answer, "v1.ads.get")
}

/// What the body says. One that is no JSON says nothing: whoever looks for the price gets that of a week.
#[derive(Default)]
struct Wanted {
    listing: String,
    creative_id: String,
    /// ⚠️ `null` is one that was sent.
    creative: Option<Value>,
    hours: Option<Value>,
}

impl Wanted {
    fn of(body: Value) -> Self {
        let Value::Object(mut body) = body else {
            return Self::default();
        };
        let id = |name: &str| {
            let id = body.get(name).and_then(Value::as_str);
            trim(id.unwrap_or_default()).to_owned()
        };
        Self {
            listing: id("listingId"),
            creative_id: id("creativeId"),
            creative: body.remove("creative"),
            hours: body.remove("hours"),
        }
    }

    fn things(&self) -> usize {
        let named = [
            !self.listing.is_empty(),
            !self.creative_id.is_empty(),
            self.creative.is_some(),
        ];
        named.into_iter().filter(|named| *named).count()
    }
}

async fn buy(
    State(cx): State<Cx>,
    api: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    desk: impl Desk,
) -> Response {
    let reply = &api.reply;
    let cfg = match for_sale(&cx) {
        Ok(Some(cfg)) => cfg,
        Ok(None) => {
            let status = StatusCode::SERVICE_UNAVAILABLE;
            return reply.error(status, "ads_unavailable", NOT_ON_SALE, None);
        }
        Err(error) => return or_500(Err(error), "ads.buy"),
    };
    let counted = cx
        .db
        .rate_limit("ads-buy", &ip.0, BUYS_PER_IP, Window::minutes(1))
        .await;
    if !counted.success {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let message = "Too many requests; try again in a minute.";
        return reply.error(status, "rate_limited", message, Some(&counted));
    }
    let bad = |message: &str, rate: Option<&RateLimit>| {
        reply.error(StatusCode::BAD_REQUEST, "invalid_input", message, rate)
    };
    let headers = request.headers().clone();
    // Before any credential, because `hours` makes the price.
    let body = match read_bytes(request, JSON_BODY_CAP).await {
        Ok(body) => parse_bytes(&body),
        Err(BodyFault::TooLarge) => {
            let status = StatusCode::PAYLOAD_TOO_LARGE;
            let message = "Request body too large.";
            return reply.error(status, "payload_too_large", message, None);
        }
        Err(_) => Ok(Value::Null),
    };
    let wanted = match body {
        Ok(body) => Wanted::of(body),
        // JavaScript would have read it, so it may ask for more than a week (DECISIONS-2 22).
        Err(error) if only_javascript_reads(&error) => {
            return bad("The JSON body cannot be read.", None);
        }
        Err(_) => Wanted::default(),
    };
    if wanted.things() > 1 {
        return bad("Send one of listingId, creative or creativeId.", None);
    }
    let own = wanted.creative.is_some() || !wanted.creative_id.is_empty();
    let hours = match (own, &wanted.hours) {
        (true, None) => Some(AD_CREATIVE_MAX_HOURS),
        (_, hours) => ad_hours(hours.as_ref()),
    };
    let most = if own {
        AD_CREATIVE_MAX_HOURS
    } else {
        AD_MAX_HOURS
    };
    let Some(hours) = hours.filter(|hours| *hours <= most) else {
        let what = if own { " for a creative ad" } else { "" };
        let message = format!("hours must be a whole number from 1 to {most}{what}.");
        return bad(&message, None);
    };
    let signature = signature(&headers);
    let price = |error: &str| {
        let tag = Tag {
            error,
            hours,
            creative: None,
        };
        price_tag(&desk.price(&cfg, &tag), None, None)
    };
    if !own && signature.is_none() {
        return price("PAYMENT-SIGNATURE header is required");
    }

    let scope = if own { "ads:write" } else { "listings:write" };
    let asked = resolve_api_key(&api.grants, &headers, &ip, Some(scope), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let mut purchase = Purchase {
        reply: reply.clone(),
        cfg,
        auth,
        rate,
        hours,
        creative: None,
        cx,
        desk,
    };
    if own {
        let db = purchase.cx.db.clone();
        let done = db.run_to_end(async move {
            let done = purchase.own_ad(wanted, signature).await;
            Ok(done.unwrap_or_else(|error| purchase.failed(&error)))
        });
        // Only when the work itself broke.
        return done.await.unwrap_or_else(|error: DbError| {
            tracing::error!(%error, op = "ads.buy", "an ad could not be bought");
            bare_500()
        });
    }
    if wanted.listing.is_empty() {
        return bad("listingId is required.", Some(&purchase.rate));
    }
    let Some(payment) = decode_header(signature.as_deref()) else {
        return purchase.price("invalid_payload", None);
    };
    let done = purchase.book(Some(wanted.listing), payment).await;
    done.unwrap_or_else(|error| purchase.failed(&error))
}

/// As `Headers.get` gives it: several joined, each byte one character. None for an empty one.
fn signature(headers: &HeaderMap) -> Option<String> {
    let values = headers.get_all(HEADER_SIGNATURE).iter();
    let values: Vec<String> = values
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    Some(values.join(", ")).filter(|signature| !signature.is_empty())
}

/// The 402. ⛔ Nothing of the partner API is on it, a request id neither: it is the answer of x402, and its header is its body.
fn price_tag(
    price: &PaymentRequired,
    settlement: Option<&Settlement>,
    creative: Option<&str>,
) -> Response {
    let made = || {
        let mut headers = HeaderMap::new();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        put(&mut headers, HEADER_REQUIRED, &encode_header(price)?)?;
        if let Some(settlement) = settlement {
            put(&mut headers, HEADER_RESPONSE, &encode_header(settlement)?)?;
        }
        if let Some(creative) = creative {
            put(&mut headers, HEADER_CREATIVE_ID, creative)?;
        }
        Ok::<_, Unwritable>((StatusCode::PAYMENT_REQUIRED, headers, Json(price)).into_response())
    };
    or_500(made(), "ads.buy")
}

type Unwritable = Box<dyn std::error::Error + Send + Sync>;

fn put(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), Unwritable> {
    let name = HeaderName::from_bytes(name.as_bytes())?;
    headers.insert(name, HeaderValue::try_from(value)?);
    Ok(())
}

/// A purchase by a caller who is known.
struct Purchase<D> {
    cx: Cx,
    desk: D,
    reply: PartnerReply,
    cfg: X402Config,
    auth: ApiAuth,
    rate: RateLimit,
    hours: u32,
    /// The approved ad of the shop's own.
    creative: Option<String>,
}

enum Fault {
    Ad(AdError),
    Other(Error),
}

impl From<AdError> for Fault {
    fn from(error: AdError) -> Self {
        Self::Ad(error)
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

impl From<DbError> for Fault {
    fn from(error: DbError) -> Self {
        Self::Ad(error.into())
    }
}

impl Fault {
    /// The tables or the columns of ads are not there yet.
    fn before_the_tables(&self) -> bool {
        let error = match self {
            Self::Ad(AdError::Db(error)) | Self::Other(Error::Db(error)) => error,
            _ => return false,
        };
        error.kind() == DbErrorKind::SchemaMismatch
    }
}

impl Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ad(error) => error.fmt(f),
            Self::Other(error) => error.fmt(f),
        }
    }
}

impl<D: Desk> Purchase<D> {
    fn price(&self, error: &str, settlement: Option<&Settlement>) -> Response {
        let tag = Tag {
            error,
            hours: self.hours,
            creative: self.creative.as_deref(),
        };
        price_tag(&self.desk.price(&self.cfg, &tag), settlement, tag.creative)
    }

    fn refused(&self, refusal: &Refusal) -> Response {
        let status = StatusCode::from_u16(refusal.status);
        let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let rate = Some(&self.rate);
        self.reply
            .error(status, refusal.code, &refusal.message, rate)
    }

    /// An ad of the shop's own: reviewed, or approved before, and only then priced. The paid repeat of a request is reviewed again, which
    /// gives the stored verdict.
    async fn own_ad(
        &mut self,
        wanted: Wanted,
        signature: Option<String>,
    ) -> Result<Response, Fault> {
        let person = self.auth.profile_id.to_string();
        // ⛔ Before any review, which costs money, and before any price.
        if !creative_ads_allowed(&self.cx, Some(&person)).await? {
            return Ok(self.refused(&CREATIVE_ADS_NOT_OPEN));
        }
        let shop = &self.auth.seller_id;
        let id = match &wanted.creative {
            Some(creative) => match self.desk.review(shop, creative).await? {
                ReviewOutcome::Approved { creative, .. } => creative.id,
                ReviewOutcome::Refused { view, .. } => {
                    let status = StatusCode::UNPROCESSABLE_ENTITY;
                    let message =
                        "The ad did not pass the review; nothing was charged. See review.reasons.";
                    return Ok(self.reviewed(status, "ad_refused", message, &view));
                }
                ReviewOutcome::Limited(view) => {
                    let status = StatusCode::TOO_MANY_REQUESTS;
                    let message = "This shop has asked for too many ad reviews today.";
                    return Ok(self.reviewed(status, "review_limit", message, &view));
                }
                ReviewOutcome::Unavailable(view) => {
                    let status = StatusCode::SERVICE_UNAVAILABLE;
                    let message = "The review could not run just now; nothing can be paid for. Try again in a few minutes.";
                    return Ok(self.reviewed(status, "review_unavailable", message, &view));
                }
            },
            None => {
                let id = wanted.creative_id;
                if let Err(refusal) = self.desk.check(&self.cx, &id, shop).await? {
                    return Ok(self.refused(&refusal));
                }
                id
            }
        };
        let hours = self.hours;
        let due = format!("Payment required to run approved ad creative {id} for {hours} hours");
        self.creative = Some(id);
        let Some(signature) = signature else {
            return Ok(self.price(&due, None));
        };
        let Some(payment) = decode_header(Some(&signature)) else {
            return Ok(self.price("invalid_payload", None));
        };
        self.book(None, payment).await
    }

    /// The review with its refusal, and never a price.
    fn reviewed(
        &self,
        status: StatusCode,
        code: &str,
        message: &str,
        review: &ReviewView,
    ) -> Response {
        #[derive(Serialize)]
        struct Answer<'a> {
            error: Value,
            review: &'a ReviewView,
        }
        let mut answer = self.reply.error(status, code, message, Some(&self.rate));
        let body = Json(Answer {
            error: json!({ "code": code, "message": message }),
            review,
        });
        *answer.body_mut() = body.into_response().into_body();
        let headers = answer.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        answer
    }

    /// The listing, or [`Purchase::creative`]. A caller who leaves does not stop it: the money may have moved.
    async fn book(&self, listing: Option<String>, payment: Value) -> Result<Response, Fault> {
        let auth = &self.auth;
        let request = BookRequest {
            cfg: self.cfg.clone(),
            key_id: auth.key_id.clone(),
            seller_id: auth.seller_id.clone(),
            // Asked for only where an ad of the shop's own is booked.
            profile_id: self.creative.is_some().then(|| auth.profile_id.to_string()),
            listing_id: listing,
            creative_id: self.creative.clone(),
            raw_payload: payment,
            via: Via::Http,
            hours: Some(self.hours),
        };
        let rate = Some(&self.rate);
        Ok(match self.desk.book(&self.cx, request).await? {
            BookResult::Booked {
                ad,
                settlement,
                replay,
            } => {
                let status = if replay {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                };
                let ad = json!({ "ad": ad_view(&ad) });
                let mut answer = self.reply.ok(&ad, rate, status);
                let paid = encode_header(&settlement).map_err(Error::from)?;
                let paid = put(answer.headers_mut(), HEADER_RESPONSE, &paid);
                paid.map_err(|error| Error::Other(error.to_string()))?;
                answer
            }
            BookResult::Pending { ad } => {
                let ad = json!({ "ad": ad_view(&ad), "message": PENDING_MESSAGE });
                self.reply.ok(&ad, rate, StatusCode::ACCEPTED)
            }
            BookResult::PaymentInvalid { reason } => {
                let error = book_failure_message(PaymentRefusal::Invalid(&reason));
                self.price(&error, None)
            }
            BookResult::PaymentFailed { reason, settlement } => {
                let error = book_failure_message(PaymentRefusal::Failed(&reason));
                self.price(&error, settlement.as_ref())
            }
            BookResult::Refused(refusal) => self.refused(&refusal),
            BookResult::Unavailable { message } => {
                let status = StatusCode::SERVICE_UNAVAILABLE;
                self.reply
                    .error(status, "payment_unavailable", message, rate)
            }
        })
    }

    fn failed(&self, fault: &Fault) -> Response {
        let rate = Some(&self.rate);
        if fault.before_the_tables() {
            let status = StatusCode::SERVICE_UNAVAILABLE;
            return self
                .reply
                .error(status, "ads_unavailable", NOT_ON_SALE, rate);
        }
        tracing::error!(error = %fault, op = "ads.buy", "an ad could not be bought");
        let message = "Something went wrong. If you were charged, repeat the same request with the same payment: it is matched, never charged twice.";
        let status = StatusCode::INTERNAL_SERVER_ERROR;
        self.reply.error(status, "internal", message, rate)
    }
}

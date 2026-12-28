//! `src/app/api/listings/feed-answer.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! The whole answer to one feed request: the builder's payload, then, for a search that found nothing, its likely spelling, then
//! fewer of its words. `GET /api/listings` sends it.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::district_query::infer_district_from_query;
use eno_base::fold::fold;
use eno_base::word_drop::{droppable_words, is_device, model_query, word_drop_candidates};
use eno_core::edition_scope::RequestMemo;
use eno_db::DbTime;
use eno_listings::live_brands::LiveBrands;
use eno_listings::semantic_rank::{Engine, VertexEngine};
use eno_listings::spell_correct::{VocabCache, correct_query};
use js_compat::number;
use js_compat::text::trim;
use js_compat::url::Query;
use serde::Serialize;

pub use eno_listings::listing_counters::{ListingCounter, bump_listing_counter, drop_listing_save};
pub use eno_listings::publish_funnel::{
    publish_outcome, record_publish_outcome, record_publish_outcomes,
};

use crate::listings_feed_payload::{
    FeedBody, FeedCard, FeedError, FeedPage, FeedPayload, FeedPayloads, PayloadOptions,
};

/// The feed's builder, and the two memories a correction reads. The server keeps one.
pub struct FeedAnswers<E: Engine = VertexEngine> {
    payloads: FeedPayloads<E>,
    live: LiveBrands,
    vocab: VocabCache,
}

impl<E: Engine> FeedAnswers<E> {
    #[must_use]
    pub fn new(payloads: FeedPayloads<E>) -> Self {
        let listings = payloads.feeds().listings();
        let live = LiveBrands::new(listings.db.clone(), listings.edition.clone());
        Self {
            payloads,
            live,
            vocab: VocabCache::default(),
        }
    }

    #[must_use]
    pub fn payloads(&self) -> &FeedPayloads<E> {
        &self.payloads
    }
}

/// `{ body, cacheControl, histogram }`.
#[derive(Clone, Debug)]
pub struct FeedAnswer {
    payload: FeedBody,
    /// The shorter or corrected query whose listings these are.
    pub corrected_query: Option<String>,
    pub cache_control: &'static str,
    pub histogram: bool,
}

/// The body as it is sent: a feed says last whether it was corrected, the histogram says nothing.
#[derive(Serialize)]
#[serde(untagged)]
pub enum AnswerBody<'a> {
    Histogram(&'a FeedBody),
    Feed {
        #[serde(flatten)]
        page: &'a FeedPage,
        #[serde(rename = "correctedQuery")]
        corrected_query: Option<&'a str>,
    },
}

impl FeedAnswer {
    #[must_use]
    pub fn body(&self) -> AnswerBody<'_> {
        match &self.payload {
            FeedBody::Feed(page) => AnswerBody::Feed {
                page,
                corrected_query: self.corrected_query.as_deref(),
            },
            histogram @ FeedBody::Histogram(_) => AnswerBody::Histogram(histogram),
        }
    }

    #[must_use]
    pub fn total(&self) -> i64 {
        self.payload.total()
    }
}

/// `answerFeed`. `memo` is the request's.
///
/// # Errors
/// The first build failed, or the corrected one. A failed word drop keeps the zero.
pub async fn answer_feed<E: Engine>(
    answers: &FeedAnswers<E>,
    memo: &RequestMemo,
    p: &Query,
    no_ai: bool,
) -> Result<FeedAnswer, FeedError> {
    let options = PayloadOptions {
        no_ai,
        ads: true,
        no_commission: false,
    };
    let payloads = &answers.payloads;
    let mut payload = payloads.build_feed_payload(memo, p, options).await?;
    let histogram = matches!(payload.body, FeedBody::Histogram(_));
    let mut corrected_query = None;

    // Only a search that asks for it (`spell=1`), finds nothing and names no district.
    let raw = p.get("q").map(trim).filter(|q| !q.is_empty());
    let asked = raw.filter(|raw| {
        !histogram && p.get("spell") == Some("1") && infer_district_from_query(Some(raw)).is_none()
    });
    if let Some(raw) = asked
        && payload.body.total() == 0
    {
        let listings = payloads.feeds().listings();
        let fixed = correct_query(&listings.db, &answers.live, &answers.vocab, raw).await;
        if let Some(fixed) = fixed.filter(|fixed| !fixed.is_empty() && *fixed != fold(raw)) {
            let mut corrected = p.clone();
            corrected.set("q", &fixed);
            let retry = payloads
                .build_feed_payload(memo, &corrected, options)
                .await?;
            if retry.body.total() > 0 {
                payload = retry;
                corrected_query = Some(fixed);
            }
        }
    }
    if let Some(raw) = asked
        && payload.body.total() == 0
        && corrected_query.is_none()
    {
        match drop_words(answers, memo, p, options, raw).await {
            Ok(Some((retry, shorter))) => {
                payload = retry;
                corrected_query = Some(shorter);
            }
            Ok(None) => {}
            // The net never turns an answered search into a 500.
            Err(error) => tracing::error!(%error, "[listings] word drop"),
        }
    }
    Ok(FeedAnswer {
        payload: payload.body,
        corrected_query,
        cache_control: payload.cache_control,
        histogram,
    })
}

/// The first shorter query that finds something, with what it found.
async fn drop_words<E: Engine>(
    answers: &FeedAnswers<E>,
    memo: &RequestMemo,
    p: &Query,
    options: PayloadOptions,
    raw: &str,
) -> Result<Option<(FeedPayload, String)>, FeedError> {
    // The device the words name has one chance: dropping words one by one would serve the same wrong phones unchecked.
    if let Some(model) = model_query(raw) {
        let device = Some(model.device.as_str());
        let found = answer_for(answers, memo, p, options, &model.q, device).await?;
        return Ok(found.map(|payload| (payload, model.q.clone())));
    }
    let (words, droppable) = droppable_words(raw);
    if droppable.iter().filter(|d| **d).count() < 2 {
        return Ok(None);
    }
    let feeds = answers.payloads.feeds();
    let mut counts = Vec::with_capacity(words.len());
    for (i, may_drop) in droppable.iter().enumerate() {
        if !may_drop {
            counts.push(0);
            continue;
        }
        let alone: Vec<&str> = words
            .iter()
            .enumerate()
            .filter(|(j, _)| *j == i || !droppable.get(*j).copied().unwrap_or(false))
            .map(|(_, word)| word.as_str())
            .collect();
        let alone = alone.join(" ");
        let count = feeds.count_for_query(Some(memo), p, &alone, DbTime::now());
        counts.push(count.await?);
    }
    for shorter in word_drop_candidates(&words, &droppable, &counts) {
        if let Some(payload) = answer_for(answers, memo, p, options, &shorter, None).await? {
            return Ok(Some((payload, shorter)));
        }
    }
    Ok(None)
}

/// The listings for a shorter query, if it finds any that answer it.
async fn answer_for<E: Engine>(
    answers: &FeedAnswers<E>,
    memo: &RequestMemo,
    p: &Query,
    options: PayloadOptions,
    shorter: &str,
    device: Option<&str>,
) -> Result<Option<FeedPayload>, FeedError> {
    // A shorter query that now names a district would serve a place nobody asked for.
    if infer_district_from_query(Some(shorter)).is_some() {
        return Ok(None);
    }
    let payloads = &answers.payloads;
    let mut asked = p.clone();
    asked.set("q", shorter);
    let retry = payloads.build_feed_payload(memo, &asked, options).await?;
    if retry.body.total() == 0 {
        return Ok(None);
    }
    let Some(device) = device.filter(|d| !d.is_empty()) else {
        return Ok(Some(retry));
    };
    // Read from the first page in the default order, whatever page, size or order is asked: every page of a search is one decision.
    let offset = asked.get("offset").map_or(0.0, number::from_text);
    let elsewhere = offset > 0.0
        || asked.get("sort").unwrap_or("newest") != "newest"
        || asked.get("limit") != Some("12");
    let first = if elsewhere {
        let mut top = asked.clone();
        for (name, value) in [
            ("offset", "0"),
            ("limit", "12"),
            ("sort", "newest"),
            ("facets", "0"),
        ] {
            top.set(name, value);
        }
        Some(payloads.build_feed_payload(memo, &top, options).await?)
    } else {
        None
    };
    let any = names_the_device(device, &first.as_ref().unwrap_or(&retry).body);
    Ok(any.then_some(retry))
}

/// Whether one of the listings is that device by its title.
fn names_the_device(device: &str, body: &FeedBody) -> bool {
    let FeedBody::Feed(page) = body else {
        return false;
    };
    page.listings.iter().any(|card| match card {
        FeedCard::Listing(card) => is_device(
            device,
            Some((Some(card.title.as_str()), card.title_vi.as_deref())),
        ),
        FeedCard::Ad(card) => is_device(
            device,
            Some((card["title"].as_str(), card["titleVi"].as_str())),
        ),
    })
}

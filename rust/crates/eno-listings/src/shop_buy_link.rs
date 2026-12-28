//! `src/lib/shop-buy-link.ts`; unit `area:buy#1`, note `area-buy-1.md`.
//!
//! The counted shop link: every public "Buy at <shop>" points at `/api/buy/<listing id>`, which counts the tap and sends the shopper on.
//! The tracked address itself is never in a page, a card or a cached answer.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::url::{Query, encode_component};
use url::Url;

/// Where the button stood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuyPlace {
    Listing,
    Price,
    Guide,
    Chat,
}

impl BuyPlace {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Listing => "listing",
            Self::Price => "price",
            Self::Guide => "guide",
            Self::Chat => "chat",
        }
    }
}

/// Anything but one of the four words, exactly, is the listing's own page.
#[must_use]
pub fn buy_place_of(v: Option<&str>) -> BuyPlace {
    match v {
        Some("price") => BuyPlace::Price,
        Some("guide") => BuyPlace::Guide,
        Some("chat") => BuyPlace::Chat,
        _ => BuyPlace::Listing,
    }
}

#[must_use]
pub fn buy_path(listing_id: &str, from: BuyPlace) -> String {
    let id = encode_component(listing_id);
    format!("/api/buy/{id}?from={}", from.as_str())
}

/// The tracked link with AccessTrade's own sub-ids, so that an order in its report names the listing and the place that earned it. ⛔ Never
/// an account, a chat or anything about the visitor. The whole query is written anew, as `searchParams.set` does.
///
/// # Errors
/// A text that is no absolute URL.
pub fn with_sub_ids(
    tracked_url: &str,
    listing_id: &str,
    from: BuyPlace,
) -> Result<String, url::ParseError> {
    let mut url = Url::parse(tracked_url)?;
    // Not `Query::parse`: a second `?` belongs to the first name.
    let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let mut query = Query::from(pairs);
    query.set("sub1", listing_id);
    query.set("sub2", from.as_str());
    url.set_query(Some(&query.to_string()));
    Ok(url.into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `oracle/pure.ts` recorded it, a case a line: `[function, arguments…, answer]`. `SHOP_BUY_LINK_FULL`: the full recording.
    #[test]
    fn as_typescript_does() {
        let full = std::env::var("SHOP_BUY_LINK_FULL").map(|p| std::fs::read_to_string(p).unwrap());
        let recorded = full
            .as_deref()
            .unwrap_or(include_str!("../tests/fixtures/area-buy-1-links.jsonl"));
        let (mut cases, mut wrong) = (0, Vec::new());
        for line in recorded.lines() {
            let case: Vec<Value> = serde_json::from_str(line).unwrap();
            let text = |i: usize| case[i].as_str();
            let place = |i: usize| buy_place_of(text(i));
            let got = match text(0).unwrap() {
                "place" => Some(place(1).as_str().to_owned()),
                "path" => Some(buy_path(text(1).unwrap(), place(2))),
                _ => with_sub_ids(text(1).unwrap(), text(2).unwrap(), place(3)).ok(),
            };
            cases += 1;
            if got.as_deref() != case.last().unwrap().as_str() {
                wrong.push(format!("{line} => {got:?}"));
            }
        }
        assert!(cases > 100, "{cases}");
        let first = &wrong[..wrong.len().min(10)];
        assert!(wrong.is_empty(), "{} wrong: {first:#?}", wrong.len());
    }
}

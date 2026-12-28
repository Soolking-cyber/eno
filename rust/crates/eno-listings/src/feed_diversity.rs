//! `src/lib/feed-diversity.ts`; unit `shared:lib#17`, note `shared-lib-17.md`.
//!
//! The order of the default feed and the choice of the short rails. Lists and seller ids come from `contract/feed.json`.
//!
//! Others also import `GOODS_CATEGORY_SLUGS`, `GOODS_SEAT_ROWS`, `HOME_FEED_SEATS`, `SHARED_SEAT_SELLERS`, `SHARED_SEAT_SUBCATEGORIES`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use eno_base::image_hash_url::{hamming_hex, hash_from_url};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::{is_space, to_lower_case};
use serde::Deserialize;

pub const DEFAULT_FEED_SORT: &str = "newest";

pub const FEED_DIVERSITY_WINDOW: i64 = 60;

/// At least `min` goods cards within the first `within`; /legal/ranking states these numbers in words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct GoodsSeat {
    pub within: usize,
    pub min: usize,
}

pub const GOODS_SEATS: [GoodsSeat; 2] = [
    GoodsSeat { within: 4, min: 2 },
    GoodsSeat { within: 12, min: 4 },
];

/// The largest minimum: how many goods rows the window must offer for every seat to be fillable.
pub const GOODS_SEAT_ROWS: usize = 4;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    shared_seat_subcategories: Vec<String>,
    shared_seat_sellers: IndexMap<String, Vec<String>>,
    goods_category_slugs: Vec<String>,
    neutral_params: Vec<String>,
    all_is_unfiltered: Vec<String>,
    #[cfg(test)]
    window: i64,
    #[cfg(test)]
    default_sort: String,
    #[cfg(test)]
    goods_seats: Vec<GoodsSeat>,
}

#[derive(Deserialize)]
struct File {
    diversity: Tables,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str::<File>(include_str!("../../../contract/feed.json"))
        .map(|file| file.diversity)
}

/// The file is compiled in and a test reads it, so the empty lists are never served.
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "feed.json: diversity");
        Tables::default()
    })
});

/// Subcategories whose rows share one seat.
pub static SHARED_SEAT_SUBCATEGORIES: LazyLock<&'static [String]> =
    LazyLock::new(|| &TABLES.shared_seat_subcategories);

/// Seller sets that share one seat, by the seat's name.
pub static SHARED_SEAT_SELLERS: LazyLock<&'static IndexMap<String, Vec<String>>> =
    LazyLock::new(|| &TABLES.shared_seat_sellers);

/// The categories of things: what "second-hand goods" means to the goods seats.
pub static GOODS_CATEGORY_SLUGS: LazyLock<&'static [String]> =
    LazyLock::new(|| &TABLES.goods_category_slugs);

static SELLER_SEAT: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    let seats = TABLES.shared_seat_sellers.iter();
    seats
        .flat_map(|(key, ids)| {
            ids.iter()
                .map(move |id| (id.as_str(), format!("__catalogue__{key}")))
        })
        .collect()
});

/// The seat rules a caller asks for; off unless asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeatOptions {
    pub shared_seats: bool,
    pub goods_seats: bool,
}

/// The home render's seat rules.
pub const HOME_FEED_SEATS: SeatOptions = SeatOptions {
    shared_seats: true,
    goods_seats: true,
};

/// A row the seat rules can deal.
pub trait Diversifiable {
    fn id(&self) -> &str;
    fn seller_id(&self) -> Option<&str>;
    fn subcategory_slug(&self) -> Option<&str>;
    fn listing_type(&self) -> Option<&str>;
    fn condition(&self) -> Option<&str>;
    /// `category?.slug`.
    fn category_slug(&self) -> Option<&str>;
}

/// What a rail row needs beyond a seat.
pub trait RailRow: Diversifiable {
    /// `images?.[0]`.
    fn cover(&self) -> Option<&str>;
    fn brand_slug(&self) -> Option<&str>;
    fn model(&self) -> Option<&str>;
}

/// Whether a feed filtered to `subcategory` (and `category`) collapses the shared seats.
#[must_use]
pub fn shared_seats_for(subcategory: Option<&str>, category: Option<&str>) -> bool {
    subcategory.is_none_or(str::is_empty) && category != Some("jobs")
}

/// The seat a row competes for: its seller's, or its catalogue's when the shared-seat rule is on.
pub fn seat_key<T: Diversifiable + ?Sized>(row: &T, opts: SeatOptions) -> String {
    if opts.shared_seats {
        if let Some(sub) = row.subcategory_slug().filter(|sub| !sub.is_empty())
            && TABLES.shared_seat_subcategories.iter().any(|s| s == sub)
        {
            return format!("__catalogue__{sub}");
        }
        // No shared seller id is empty, so `""` needs no case of its own.
        if let Some(shared) = row.seller_id().and_then(|id| SELLER_SEAT.get(id)) {
            return shared.clone();
        }
    }
    row.seller_id()
        .map_or_else(|| format!("__no-seller__{}", row.id()), str::to_owned)
}

/// The rows at `order`, each index once.
fn permuted<T>(rows: Vec<T>, order: &[usize]) -> Vec<T> {
    let mut slots: Vec<Option<T>> = rows.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|&at| slots.get_mut(at).and_then(Option::take))
        .collect()
}

/// The seller round-robin, as the order of the indices.
fn deal_order<T: Diversifiable>(rows: &[T], opts: SeatOptions) -> Vec<usize> {
    let as_they_are = || (0..rows.len()).collect();
    if rows.len() < 3 {
        return as_they_are();
    }
    let mut seats: IndexMap<String, Vec<usize>> = IndexMap::new();
    for (at, row) in rows.iter().enumerate() {
        seats.entry(seat_key(row, opts)).or_default().push(at);
    }
    if seats.len() < 2 {
        return as_they_are();
    }
    let deepest = seats.values().map(Vec::len).max().unwrap_or(0);
    (0..deepest)
        .flat_map(|round| seats.values().filter_map(move |seat| seat.get(round)))
        .copied()
        .collect()
}

/// `diversifyBySeller`: interleaved by seat, then (the home feed only) the goods seats reserved.
pub fn diversify_by_seller<T: Diversifiable>(rows: Vec<T>, opts: SeatOptions) -> Vec<T> {
    let order = deal_order(&rows, opts);
    let dealt = permuted(rows, &order);
    if opts.goods_seats {
        reserve_goods_seats(dealt)
    } else {
        dealt
    }
}

/// `splitRepeatedCovers`: `(distinct, repeats)`. `images` is the JSON text column of a row.
pub fn split_repeated_covers<T>(
    rows: Vec<T>,
    images: impl Fn(&T) -> Option<&str>,
) -> (Vec<T>, Vec<T>) {
    split_covers_with(rows, images, hash_from_url)
}

/// `^\s*\[\s*"([^"]+)"`, group 1.
fn first_image(images: &str) -> Option<&str> {
    let list = images.trim_start_matches(is_space).strip_prefix('[')?;
    let quoted = list.trim_start_matches(is_space).strip_prefix('"')?;
    let (first, _) = quoted.split_once('"')?;
    (!first.is_empty()).then_some(first)
}

fn split_covers_with<T>(
    rows: Vec<T>,
    images: impl Fn(&T) -> Option<&str>,
    hash: impl Fn(&str) -> Option<String>,
) -> (Vec<T>, Vec<T>) {
    let mut seen = HashSet::new();
    let (mut distinct, mut repeats) = (Vec::new(), Vec::new());
    for row in rows {
        let shot = images(&row).and_then(first_image).and_then(&hash);
        if shot.is_none_or(|shot| seen.insert(shot)) {
            distinct.push(row);
        } else {
            repeats.push(row);
        }
    }
    (distinct, repeats)
}

/// Whether the seller round-robin applies to a sort: only the default blend.
#[must_use]
pub fn diversity_applies_to(sort: &str) -> bool {
    sort == DEFAULT_FEED_SORT
}

/// A second-hand goods row, for the seats: used, for sale, in a category of things.
pub fn is_second_hand_goods<T: Diversifiable + ?Sized>(row: &T) -> bool {
    row.listing_type() == Some("sell")
        && row.condition() == Some("used")
        && row
            .category_slug()
            .is_some_and(|slug| TABLES.goods_category_slugs.iter().any(|s| s == slug))
}

/// How many of the first `k` cards must be goods: a minimum claims a seat only at its latest deadline.
fn goods_due_by(k: usize) -> usize {
    GOODS_SEATS
        .iter()
        .map(|seat| seat.min.saturating_sub(seat.within.saturating_sub(k)))
        .max()
        .unwrap_or(0)
}

/// `reserveGoodsSeats`: a permutation of an already-dealt head with the goods minimums met where the rows allow.
pub fn reserve_goods_seats<T: Diversifiable>(rows: Vec<T>) -> Vec<T> {
    let order = goods_order(&rows);
    permuted(rows, &order)
}

fn goods_order<T: Diversifiable>(rows: &[T]) -> Vec<usize> {
    let horizon = GOODS_SEATS.iter().map(|s| s.within).max().unwrap_or(0);
    let seller = |row: &T| {
        row.seller_id()
            .map_or_else(|| format!("__no-seller__{}", row.id()), str::to_owned)
    };
    let goods: Vec<bool> = rows.iter().map(is_second_hand_goods).collect();
    let mut placed = vec![false; rows.len()];
    let mut goods_sellers = HashSet::new();
    let mut order = Vec::with_capacity(rows.len());
    let mut goods_placed = 0;
    let free = |placed: &[bool], at: usize| placed.get(at) == Some(&false);
    for position in 0..horizon.min(rows.len()) {
        let owed = goods_placed < goods_due_by(position + 1);
        let offered = |at: &usize| free(&placed, *at) && goods.get(*at) == Some(&true);
        let pick = if owed {
            let new_shop = |at: &usize| {
                offered(at)
                    && rows
                        .get(*at)
                        .is_some_and(|row| !goods_sellers.contains(&seller(row)))
            };
            (0..rows.len())
                .find(new_shop)
                .or_else(|| (0..rows.len()).find(offered))
        } else {
            None
        };
        let Some(at) = pick.or_else(|| (0..rows.len()).find(|&at| free(&placed, at))) else {
            break;
        };
        if let (Some(flag), Some(row)) = (placed.get_mut(at), rows.get(at)) {
            *flag = true;
            order.push(at);
            if goods.get(at) == Some(&true) {
                goods_placed += 1;
                goods_sellers.insert(seller(row));
            }
        }
    }
    order.extend((0..rows.len()).filter(|&at| free(&placed, at)));
    order
}

/// Whether an `/api/listings` request is the home page's default feed. `params` are the decoded pairs, repeats included.
#[must_use]
pub fn goods_seats_for(params: &[(String, String)]) -> bool {
    params.iter().all(|(key, value)| {
        if key == "sort" {
            return value.is_empty() || value == DEFAULT_FEED_SORT;
        }
        value.is_empty()
            || TABLES.neutral_params.contains(key)
            || (value == "all" && TABLES.all_is_unfiltered.contains(key))
    })
}

/// One from each group in turn; groups keep their order and empty ones are skipped.
pub fn merge_round_robin<T>(groups: Vec<Vec<T>>) -> Vec<T> {
    let depth = groups.iter().map(Vec::len).max().unwrap_or(0);
    let mut groups: Vec<_> = groups.into_iter().map(Vec::into_iter).collect();
    let mut out = Vec::new();
    for _ in 0..depth {
        out.extend(groups.iter_mut().filter_map(Iterator::next));
    }
    out
}

/// Whose model a kept row repeats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelScope {
    /// Two shops' same phone are two offers.
    #[default]
    Seller,
    Global,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailOptions {
    pub take: usize,
    /// The floor the rules may not dig under.
    pub min: usize,
    /// `None` is `Infinity`.
    pub per_seat: Option<usize>,
    pub model_scope: ModelScope,
    pub shared_seats: bool,
    pub interleave: bool,
    /// Rows the per-seat cap alone turned away come back after the distinct ones.
    pub fill_capped: bool,
}

impl RailOptions {
    /// The TypeScript's defaults.
    #[must_use]
    pub fn new(take: usize) -> Self {
        Self {
            take,
            min: 0,
            per_seat: Some(2),
            model_scope: ModelScope::Seller,
            shared_seats: true,
            interleave: true,
            fill_capped: false,
        }
    }
}

/// `diversifyRail`: a short rail that shows different things. It may drop rows.
pub fn diversify_rail<T: RailRow>(rows: Vec<T>, options: RailOptions) -> Vec<T> {
    rail_with(rows, options, hash_from_url, hamming_hex)
}

fn rail_with<T: RailRow>(
    rows: Vec<T>,
    options: RailOptions,
    hash: impl Fn(&str) -> Option<String>,
    distance: impl Fn(&str, &str) -> u32,
) -> Vec<T> {
    let seats = SeatOptions {
        shared_seats: options.shared_seats,
        goods_seats: false,
    };
    let ordered = if options.interleave {
        diversify_by_seller(rows, seats)
    } else {
        rows
    };
    let keys: Vec<String> = ordered.iter().map(|row| seat_key(row, seats)).collect();
    let distinct_seats = keys.iter().collect::<HashSet<_>>().len();
    let cap = options.per_seat.filter(|_| distinct_seats >= 3);

    let mut covers: Vec<String> = Vec::new();
    let mut models: HashSet<String> = HashSet::new();
    let mut per_seat: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<usize> = Vec::new();
    let mut capped: Vec<usize> = Vec::new();
    // The cover and model rules, one copy for both passes: `None` is a repeat of a kept row.
    let distinct = |row: &T, covers: &[String], models: &HashSet<String>| {
        let cover = row.cover().filter(|c| !c.is_empty()).and_then(&hash);
        if let Some(cover) = &cover
            && covers.iter().any(|kept| distance(kept, cover) <= 6)
        {
            return None;
        }
        let model = row.model().filter(|m| !m.is_empty()).map(|model| {
            let scope = match options.model_scope {
                ModelScope::Seller => format!("{}|", row.seller_id().unwrap_or_else(|| row.id())),
                ModelScope::Global => String::new(),
            };
            let brand = row.brand_slug().unwrap_or_default();
            format!("{scope}{brand}|{}", to_lower_case(model))
        });
        if model.as_ref().is_some_and(|m| models.contains(m)) {
            return None;
        }
        Some((cover, model))
    };
    for (at, (row, seat)) in ordered.iter().zip(&keys).enumerate() {
        if out.len() >= options.take {
            break;
        }
        let Some((cover, model)) = distinct(row, &covers, &models) else {
            continue;
        };
        let count = per_seat.entry(seat).or_default();
        if cap.is_some_and(|cap| *count >= cap) {
            capped.push(at);
            continue;
        }
        *count += 1;
        out.push(at);
        covers.extend(cover);
        models.extend(model);
    }
    if options.fill_capped {
        for at in capped {
            if out.len() >= options.take {
                break;
            }
            let row = ordered.get(at);
            let Some((cover, model)) = row.and_then(|row| distinct(row, &covers, &models)) else {
                continue;
            };
            out.push(at);
            covers.extend(cover);
            models.extend(model);
        }
    }
    let floor = options.min.min(options.take);
    if out.len() < floor {
        let kept: HashSet<usize> = out.iter().copied().collect();
        let skipped = (0..ordered.len()).filter(|at| !kept.contains(at));
        out.extend(skipped.take(floor - out.len()));
    }
    permuted(ordered, &out)
}

/// `crowdingSellers`: the sellers a top-up read leaves out when the pool cannot fill `take` at `per_seat` a seat.
/// `per_seat` is 2 where the TypeScript names none, and must be the rail's own.
pub fn crowding_sellers<T: Diversifiable>(rows: &[T], take: usize, per_seat: usize) -> Vec<String> {
    let shared = SeatOptions {
        shared_seats: true,
        goods_seats: false,
    };
    let mut seats: IndexMap<String, (usize, IndexSet<&str>)> = IndexMap::new();
    for row in rows {
        let (count, sellers) = seats.entry(seat_key(row, shared)).or_default();
        *count += 1;
        if let Some(id) = row.seller_id().filter(|id| !id.is_empty()) {
            sellers.insert(id);
        }
    }
    let fillable: usize = seats.values().map(|(n, _)| (*n).min(per_seat)).sum();
    if fillable >= take {
        return Vec::new();
    }
    seats
        .into_values()
        .filter(|(n, _)| *n > per_seat)
        .flat_map(|(_, sellers)| sellers)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "feed_diversity_tests.rs"]
mod tests;

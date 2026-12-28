//! `src/lib/rent-index.ts`; unit `shared:lib#45`, note `shared-lib-45.md`.
//!
//! Others also import `APARTMENT_BANDS`, `BAND_CSV_TYPE`, `CSV_COLUMNS`.
//!
//! The median asking rent by district and property type. Pure: rows in, statistics out. Every rule is also published on the page.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use eno_base::{
    district_canonical::text_matches,
    image_hash_url::hash_from_url,
    price_unit::{MONTHLY_BARE_VND_SELLERS, MONTHLY_UNIT},
};
use indexmap::{IndexMap, IndexSet};
use js_compat::{date, json, number, order::compare_utf16, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const IMPORT_SOURCE_NAME: [(&str, &str); 5] = [
    ("bds-vn-import-seller-0001", "Batdongsan.com.vn"),
    ("cmub0wead0000zrq418bqq27m", "Rever.vn"),
    ("nhatot-import-seller-0001", "Nhatot.com"),
    ("muaban-net-import-seller-0001", "Muaban.net"),
    ("honeycomb-import-seller-0001", "Honeycomb House"),
];

pub const MAX_AREA_M2: i64 = 2_000;
pub const MAX_MONTHLY_VND: i64 = 500_000_000;
pub const MAX_VND_PER_M2: i64 = 2_000_000;
pub const MIN_AREA_M2: i64 = 5;
/// Below this many rows a cell shows its count and no figure.
pub const MIN_CELL_N: i64 = 10;
pub const MIN_MONTHLY_VND: i64 = 1_000_000;
pub const MIN_VND_PER_M2: i64 = 10_000;
/// Part of the cache key: an old snapshot is never served under new rules.
pub const RENT_INDEX_RULES_VERSION: i64 = 5;

const ROUND_VND: f64 = 1_000.0;
const DISPLAY_STEP_VND: f64 = 100_000.0;
const CROSS_POST_HAMMING: u32 = 10;
const CROSS_POST_MIN_SHARED: usize = 2;
const UMBRELLA: &str = "thu-duc";
const UMBRELLA_PARTS: [&str; 2] = ["d2", "d9"];

/// The figures of one cell; a figure is absent below [`MIN_CELL_N`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub n: f64,
    pub median: Option<f64>,
    pub p25: Option<f64>,
    pub p75: Option<f64>,
    pub n_area: f64,
    pub median_per_m2: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceShare {
    pub source: RentSource,
    pub n: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentIndex {
    pub rules_version: f64,
    pub computed_at: String,
    pub read: f64,
    pub used: f64,
    /// Keys in the order of [`EXCLUSION_REASONS`].
    pub excluded: IndexMap<String, f64>,
    /// Keys: [`RentType::as_str`].
    pub city_wide: IndexMap<String, Stats>,
    /// Keys: [`ApartmentBand::as_str`].
    pub city_bands: IndexMap<String, Stats>,
    pub districts: Vec<DistrictRow>,
    pub unassigned: f64,
    pub sources: Vec<RentSource>,
    /// Absent on a snapshot taken before this existed.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source_shares: Option<Vec<SourceShare>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistrictRow {
    pub slug: String,
    pub name: String,
    pub name_en: String,
    pub part_of: Option<String>,
    pub total: f64,
    pub cells: IndexMap<String, Stats>,
    pub bands: IndexMap<String, Stats>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentRow {
    pub id: String,
    pub price: f64,
    pub price_unit: Option<String>,
    pub currency: Option<String>,
    pub listing_type: Option<String>,
    pub subcategory_slug: Option<String>,
    pub district: Option<String>,
    pub area_m2: Option<f64>,
    pub seller_id: String,
    pub attributes: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RentType {
    Apartment,
    House,
    Room,
}

impl RentType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Apartment => "apartment",
            Self::House => "house",
            Self::Room => "room",
        }
    }
}

pub const RENT_TYPES: [RentType; 3] = [RentType::Apartment, RentType::House, RentType::Room];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApartmentBand {
    Studio,
    Br1,
    Br2,
    Br3plus,
}

impl ApartmentBand {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Br1 => "br1",
            Self::Br2 => "br2",
            Self::Br3plus => "br3plus",
        }
    }

    /// `BAND_CSV_TYPE[band]`.
    pub const fn csv_type(self) -> &'static str {
        match self {
            Self::Studio => "apartment_studio",
            Self::Br1 => "apartment_1br",
            Self::Br2 => "apartment_2br",
            Self::Br3plus => "apartment_3plus_br",
        }
    }
}

pub const APARTMENT_BANDS: [ApartmentBand; 4] = [
    ApartmentBand::Studio,
    ApartmentBand::Br1,
    ApartmentBand::Br2,
    ApartmentBand::Br3plus,
];

pub const BAND_CSV_TYPE: [(ApartmentBand, &str); 4] = [
    (ApartmentBand::Studio, ApartmentBand::Studio.csv_type()),
    (ApartmentBand::Br1, ApartmentBand::Br1.csv_type()),
    (ApartmentBand::Br2, ApartmentBand::Br2.csv_type()),
    (ApartmentBand::Br3plus, ApartmentBand::Br3plus.csv_type()),
];

/// The download lists the numbered bands first.
const CSV_BAND_ORDER: [ApartmentBand; 4] = [
    ApartmentBand::Br1,
    ApartmentBand::Br2,
    ApartmentBand::Br3plus,
    ApartmentBand::Studio,
];

pub const CSV_COLUMNS: [&str; 13] = [
    "snapshot_utc",
    "scope",
    "district_slug",
    "district_name",
    "part_of",
    "type",
    "n",
    "median_vnd_month",
    "p25_vnd_month",
    "p75_vnd_month",
    "n_with_area",
    "median_vnd_per_m2_month",
    "rules_version",
];

pub const EXCLUSION_REASONS: [&str; 8] = [
    "notResidential",
    "notForRent",
    "currency",
    "unit",
    "belowBand",
    "aboveBand",
    "commercial",
    "crossPosted",
];

#[derive(Clone, Copy)]
enum Exclusion {
    NotResidential,
    NotForRent,
    Currency,
    Unit,
    BelowBand,
    AboveBand,
    Commercial,
    CrossPosted,
}

type Excluded = [f64; 8];

/// Declared in the order the sources are listed: imports, partners, members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RentSource {
    Import { name: String },
    Partner { name: String },
    Members,
}

impl RentSource {
    fn rank(&self) -> (u8, &str) {
        match self {
            Self::Import { name } => (0, name),
            Self::Partner { name } => (1, name),
            Self::Members => (2, ""),
        }
    }

    fn order(&self, other: &Self) -> std::cmp::Ordering {
        let (a, b) = (self.rank(), other.rank());
        a.0.cmp(&b.0).then_with(|| compare_utf16(a.1, b.1))
    }
}

pub fn is_import_source(id: &str) -> bool {
    import_source_name(id).is_some()
}

pub fn import_source_name(id: &str) -> Option<&'static str> {
    IMPORT_SOURCE_NAME
        .iter()
        .find(|(seller, _)| *seller == id)
        .map(|(_, name)| *name)
}

/// An import's own name wins over a partner entry for the same seller.
fn source_of(id: &str, partners: &HashMap<String, String>) -> RentSource {
    match (import_source_name(id), partners.get(id)) {
        (Some(name), _) => RentSource::Import {
            name: name.to_owned(),
        },
        (None, Some(name)) => RentSource::Partner { name: name.clone() },
        (None, None) => RentSource::Members,
    }
}

/// One share for each source among the ids, in the order first seen; `n` is the number of ids.
fn counted<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    partners: &HashMap<String, String>,
) -> Vec<SourceShare> {
    let mut counts: IndexMap<(u8, String), SourceShare> = IndexMap::new();
    for id in ids {
        let source = source_of(id, partners);
        let (rank, name) = source.rank();
        let key = (rank, name.to_owned());
        counts
            .entry(key)
            .or_insert(SourceShare { source, n: 0.0 })
            .n += 1.0;
    }
    counts.into_values().collect()
}

pub fn rent_sources<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    partners: &HashMap<String, String>,
) -> Vec<RentSource> {
    let mut sources: Vec<RentSource> = counted(ids, partners)
        .into_iter()
        .map(|share| share.source)
        .collect();
    sources.sort_by(RentSource::order);
    sources
}

/// One id for each counted row; largest first.
pub fn source_shares<'a>(
    seller_ids: impl IntoIterator<Item = &'a str>,
    partners: &HashMap<String, String>,
) -> Vec<SourceShare> {
    let mut shares = counted(seller_ids, partners);
    shares.sort_by(|a, b| b.n.total_cmp(&a.n).then_with(|| a.source.order(&b.source)));
    shares
}

#[derive(Clone, Debug, PartialEq)]
pub enum SharePct {
    Pct(u32),
    Under1,
    Over99,
}

/// The share as printed: never 0 or 100 for a part that is neither none nor all.
pub fn share_percent(n: f64, total: f64) -> Option<SharePct> {
    if total.is_nan() || total <= 0.0 || n.is_nan() || n < 0.0 || n > total {
        return None;
    }
    let pct = number::round((100.0 * n) / total);
    if n > 0.0 && pct < 1.0 {
        return Some(SharePct::Under1);
    }
    if n < total && pct > 99.0 {
        return Some(SharePct::Over99);
    }
    // 0 to 100 here; NaN (two infinities) has no share.
    (!pct.is_nan()).then_some(SharePct::Pct(pct as u32))
}

pub fn is_monthly_rent(unit: Option<&str>, seller_id: &str) -> bool {
    unit == Some(MONTHLY_UNIT)
        || (unit == Some("VND") && MONTHLY_BARE_VND_SELLERS.contains(&seller_id))
}

fn type_of(subcategory: Option<&str>) -> Option<RentType> {
    match subcategory? {
        "apartment-rental" => Some(RentType::Apartment),
        "house-rental" => Some(RentType::House),
        "room-rental" => Some(RentType::Room),
        _ => None,
    }
}

pub fn apartment_band(bedrooms: Option<f64>, apt_type: Option<&str>) -> Option<ApartmentBand> {
    let studio_type = matches!(apt_type, Some("studio" | "duplex"));
    if bedrooms == Some(0.0) || (bedrooms == Some(1.0) && studio_type) {
        return Some(ApartmentBand::Studio);
    }
    let bedrooms = bedrooms.filter(|count| *count >= 1.0 || count.is_nan())?;
    Some(if bedrooms == 1.0 {
        ApartmentBand::Br1
    } else if bedrooms == 2.0 {
        ApartmentBand::Br2
    } else {
        ApartmentBand::Br3plus
    })
}

/// The member `key` of the attributes text, when that is JSON holding an object with it.
fn attribute(attrs: Option<&str>, key: &str) -> Option<Value> {
    let mut parsed = json::parse(attrs.filter(|a| !a.is_empty())?).ok()?;
    parsed.as_object_mut()?.swap_remove(key)
}

pub fn bedroom_count(attrs: Option<&str>) -> Option<f64> {
    let count = match attribute(attrs, "bedrooms")? {
        Value::String(raw) => {
            let digits = text::trim(&raw);
            let plain =
                (1..=2).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
            if !plain {
                return None;
            }
            digits.parse::<f64>().ok()?
        }
        Value::Number(raw) => raw.as_f64()?,
        _ => return None,
    };
    (count.is_finite() && count.fract() == 0.0 && count >= 0.0).then_some(count)
}

pub fn apartment_type(attrs: Option<&str>) -> Option<String> {
    match attribute(attrs, "aptType")? {
        Value::String(kind) => Some(kind),
        _ => None,
    }
}

fn round_vnd(n: f64) -> f64 {
    number::round(n / ROUND_VND) * ROUND_VND
}

/// The reader-facing rounding: cards, tables, structured data. The download keeps thousands.
pub fn round_for_display(n: f64) -> f64 {
    number::round(n / DISPLAY_STEP_VND) * DISPLAY_STEP_VND
}

/// Linear interpolation between order statistics; NaN for no values.
pub fn quantile(sorted: &[f64], p: f64) -> f64 {
    let Some(last) = sorted.len().checked_sub(1) else {
        return f64::NAN;
    };
    let h = last as f64 * p;
    let lo = h.floor();
    let hi = (lo + 1.0).min(last as f64);
    // An index outside the list reads `undefined` in JavaScript, which makes the sum NaN.
    let at = |i: f64| {
        (i >= 0.0)
            .then(|| sorted.get(i as usize).copied())
            .flatten()
            .unwrap_or(f64::NAN)
    };
    at(lo) + (h - lo) * (at(hi) - at(lo))
}

/// One entry of `DISTRICTS` (components/marketplace/listings-explorer.constants.ts).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct District {
    slug: String,
    name: String,
    name_en: String,
    #[serde(rename = "match", default)]
    spellings: Vec<String>,
}

impl District {
    fn named_in(&self, district: &str) -> bool {
        self.spellings.iter().any(|m| text_matches(district, m))
    }
}

/// The entries that name a place, in the order of the list. A test holds that the file reads.
static CURATED: LazyLock<Vec<District>> = LazyLock::new(|| {
    let all: Vec<District> =
        serde_json::from_str(include_str!("../../../contract/listings-districts.json"))
            .unwrap_or_default();
    all.into_iter()
        .filter(|d| d.slug != "all" && !d.spellings.is_empty())
        .collect()
});

/// The district of a listing's `district` text; none when it names two places.
pub fn assign_district(d: Option<&str>) -> Option<&'static str> {
    let district = d.filter(|d| !d.is_empty())?;
    let mut hits = CURATED
        .iter()
        .filter(|d| d.slug != UMBRELLA && d.named_in(district));
    let first = hits.next();
    if hits.next().is_some() {
        return None;
    }
    let umbrella = CURATED
        .iter()
        .find(|d| d.slug == UMBRELLA)
        .filter(|d| d.named_in(district));
    match first {
        Some(hit) => (umbrella.is_none() || UMBRELLA_PARTS.contains(&hit.slug.as_str()))
            .then_some(hit.slug.as_str()),
        None => umbrella.map(|d| d.slug.as_str()),
    }
}

/// The distinct photographs of one listing, by the hash in each address.
fn distinct_shots(urls: &[String]) -> Vec<u64> {
    let mut shots: Vec<u64> = Vec::new();
    for url in urls {
        let Some(shot) = hash_from_url(url).and_then(|hex| u64::from_str_radix(&hex, 16).ok())
        else {
            continue;
        };
        if !shots.iter().any(|&seen| near(seen, shot)) {
            shots.push(shot);
        }
    }
    shots
}

fn near(a: u64, b: u64) -> bool {
    (a ^ b).count_ones() <= CROSS_POST_HAMMING
}

/// Shots of `a` that find their own, unused match in `b`.
fn matched_shots(a: &[u64], b: &[u64]) -> usize {
    let mut used = vec![false; b.len()];
    let mut n = 0;
    for &shot in a {
        let free = b
            .iter()
            .zip(used.iter_mut())
            .find(|(other, used)| !**used && near(shot, **other));
        if let Some((_, used)) = free {
            *used = true;
            n += 1;
        }
    }
    n
}

fn same_unit_by_photos(a: &[u64], b: &[u64]) -> bool {
    let shared = matched_shots(a, b).min(matched_shots(b, a));
    shared >= CROSS_POST_MIN_SHARED && shared * 2 > a.len().min(b.len())
}

struct Used<'a> {
    id: &'a str,
    kind: RentType,
    band: Option<ApartmentBand>,
    price: f64,
    per_m2: Option<f64>,
    district: Option<&'static str>,
    seller_id: &'a str,
}

/// The first rule a row fails, or the row as it is counted.
fn classify_row(r: &RentRow) -> Result<Used<'_>, Exclusion> {
    let kind = type_of(r.subcategory_slug.as_deref()).ok_or(Exclusion::NotResidential)?;
    if r.listing_type.as_deref() != Some("rent") {
        return Err(Exclusion::NotForRent);
    }
    if r.currency.as_deref() != Some("₫") {
        return Err(Exclusion::Currency);
    }
    if !is_monthly_rent(r.price_unit.as_deref(), &r.seller_id) {
        return Err(Exclusion::Unit);
    }
    let bedrooms = bedroom_count(r.attributes.as_deref());
    if kind == RentType::House && bedrooms.is_none() {
        return Err(Exclusion::Commercial);
    }
    let price = r.price;
    if !price.is_finite() || price < MIN_MONTHLY_VND as f64 {
        return Err(Exclusion::BelowBand);
    }
    if price > MAX_MONTHLY_VND as f64 {
        return Err(Exclusion::AboveBand);
    }
    let per_m2 = r
        .area_m2
        .filter(|a| a.is_finite() && (MIN_AREA_M2 as f64..=MAX_AREA_M2 as f64).contains(a))
        .map(|area| price / area)
        .filter(|v| (MIN_VND_PER_M2 as f64..=MAX_VND_PER_M2 as f64).contains(v));
    let band = (kind == RentType::Apartment)
        .then(|| apartment_band(bedrooms, apartment_type(r.attributes.as_deref()).as_deref()))
        .flatten();
    Ok(Used {
        id: &r.id,
        kind,
        band,
        price,
        per_m2,
        district: assign_district(r.district.as_deref()),
        seller_id: &r.seller_id,
    })
}

fn classify<'a>(rows: &'a [RentRow], excluded: &mut Excluded) -> Vec<Used<'a>> {
    let mut kept = Vec::new();
    for r in rows {
        match classify_row(r) {
            Ok(used) => kept.push(used),
            Err(reason) => excluded[reason as usize] += 1.0,
        }
    }
    kept
}

/// Places in `kept` of the rows that could be one flat posted by two sellers: same kind, district and exact price.
fn candidate_groups(kept: &[Used<'_>]) -> Vec<Vec<usize>> {
    let mut groups: IndexMap<(RentType, &str, u64), Vec<usize>> = IndexMap::new();
    for (i, r) in kept.iter().enumerate() {
        if let Some(district) = r.district {
            groups
                .entry((r.kind, district, r.price.to_bits()))
                .or_default()
                .push(i);
        }
    }
    groups
        .into_values()
        .filter(|group| {
            let mut sellers = group
                .iter()
                .filter_map(|&i| kept.get(i))
                .map(|r| r.seller_id);
            let first = sellers.next();
            sellers.any(|seller| Some(seller) != first)
        })
        .collect()
}

/// The rows whose photographs the caller has to load: only these can be judged cross-posted.
pub fn dedupe_candidate_ids(rows: &[RentRow]) -> Vec<String> {
    let kept = classify(rows, &mut Excluded::default());
    let ids: HashSet<&str> = candidate_groups(&kept)
        .iter()
        .flatten()
        .filter_map(|&i| kept.get(i))
        .map(|r| r.id)
        .collect();
    kept.iter()
        .filter(|r| ids.contains(r.id))
        .map(|r| r.id.to_owned())
        .collect()
}

fn stats(rows: &[&Used<'_>]) -> Stats {
    let mut prices: Vec<f64> = rows.iter().map(|r| r.price).collect();
    prices.sort_by(f64::total_cmp);
    let mut per_m2: Vec<f64> = rows.iter().filter_map(|r| r.per_m2).collect();
    per_m2.sort_by(f64::total_cmp);
    let min = MIN_CELL_N as usize;
    let at = |values: &[f64], p: f64| (values.len() >= min).then(|| round_vnd(quantile(values, p)));
    Stats {
        n: prices.len() as f64,
        median: at(&prices, 0.5),
        p25: at(&prices, 0.25),
        p75: at(&prices, 0.75),
        n_area: per_m2.len() as f64,
        median_per_m2: at(&per_m2, 0.5),
    }
}

fn by_type(rows: &[&Used<'_>]) -> IndexMap<String, Stats> {
    RENT_TYPES
        .iter()
        .map(|&kind| {
            let mine: Vec<&Used<'_>> = rows.iter().copied().filter(|r| r.kind == kind).collect();
            (kind.as_str().to_owned(), stats(&mine))
        })
        .collect()
}

fn by_band(rows: &[&Used<'_>]) -> IndexMap<String, Stats> {
    APARTMENT_BANDS
        .iter()
        .map(|&band| {
            let mine: Vec<&Used<'_>> = rows
                .iter()
                .copied()
                .filter(|r| r.kind == RentType::Apartment && r.band == Some(band))
                .collect();
            (band.as_str().to_owned(), stats(&mine))
        })
        .collect()
}

struct Survivor<'a> {
    seller_id: &'a str,
    shots: Vec<u64>,
    absorbed: IndexSet<&'a str>,
}

/// The index of the live rentals. `rows` must come ordered by id: of two cross-posts the first is kept. `photos` are the addresses of
/// each candidate's pictures, `partners` the sellers that are agencies, `now_ms` the time of the snapshot.
pub fn compute_rent_index(
    rows: &[RentRow],
    photos: &HashMap<String, Vec<String>>,
    now_ms: f64,
    partners: &HashMap<String, String>,
) -> RentIndex {
    let mut excluded = Excluded::default();
    let kept = classify(rows, &mut excluded);

    let mut dropped: HashSet<&str> = HashSet::new();
    for group in candidate_groups(&kept) {
        let mut survivors: Vec<Survivor<'_>> = Vec::new();
        for r in group.iter().filter_map(|&i| kept.get(i)) {
            let shots = photos
                .get(r.id)
                .map(|urls| distinct_shots(urls))
                .unwrap_or_default();
            let twin = (shots.len() >= CROSS_POST_MIN_SHARED)
                .then(|| {
                    survivors.iter_mut().find(|s| {
                        s.seller_id != r.seller_id
                            && !s.absorbed.contains(r.seller_id)
                            && same_unit_by_photos(&shots, &s.shots)
                    })
                })
                .flatten();
            if let Some(twin) = twin {
                twin.absorbed.insert(r.seller_id);
                dropped.insert(r.id);
                continue;
            }
            survivors.push(Survivor {
                seller_id: r.seller_id,
                shots,
                absorbed: IndexSet::new(),
            });
        }
    }
    excluded[Exclusion::CrossPosted as usize] = dropped.len() as f64;
    let used: Vec<&Used<'_>> = kept.iter().filter(|r| !dropped.contains(r.id)).collect();

    let mut districts = Vec::new();
    for d in CURATED.iter() {
        let slug = d.slug.as_str();
        let mine: Vec<&Used<'_>> = used
            .iter()
            .copied()
            .filter(|r| {
                r.district.is_some_and(|at| {
                    at == slug || (slug == UMBRELLA && UMBRELLA_PARTS.contains(&at))
                })
            })
            .collect();
        if mine.is_empty() {
            continue;
        }
        districts.push(DistrictRow {
            slug: d.slug.clone(),
            name: d.name.clone(),
            name_en: d.name_en.clone(),
            part_of: UMBRELLA_PARTS.contains(&slug).then(|| UMBRELLA.to_owned()),
            total: mine.len() as f64,
            cells: by_type(&mine),
            bands: by_band(&mine),
        });
    }

    RentIndex {
        rules_version: RENT_INDEX_RULES_VERSION as f64,
        // JavaScript throws for a time outside its range; no caller passes one.
        computed_at: date::to_iso_string(now_ms).unwrap_or_default(),
        read: rows.len() as f64,
        used: used.len() as f64,
        excluded: EXCLUSION_REASONS
            .iter()
            .zip(excluded)
            .map(|(reason, n)| ((*reason).to_owned(), n))
            .collect(),
        city_wide: by_type(&used),
        city_bands: by_band(&used),
        districts,
        unassigned: used.iter().filter(|r| r.district.is_none()).count() as f64,
        sources: rent_sources(used.iter().map(|r| r.seller_id), partners),
        source_shares: Some(source_shares(used.iter().map(|r| r.seller_id), partners)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CsvValue<'a> {
    Null,
    Text(&'a str),
    Num(f64),
}

/// One CSV field. Text that a spreadsheet would run as a formula gets a leading quote mark.
pub fn csv_field(v: CsvValue<'_>) -> String {
    let s = match v {
        CsvValue::Null => return String::new(),
        CsvValue::Text(t) if t.starts_with(['=', '+', '-', '@', '\t', '\r']) => format!("'{t}"),
        CsvValue::Text(t) => t.to_owned(),
        CsvValue::Num(n) => number::to_string(n),
    };
    if s.contains(['"', ',', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn rent_index_csv(i: &RentIndex) -> String {
    let mut lines = vec![CSV_COLUMNS.join(",")];
    let mut block = |scope: &str,
                     slug: &str,
                     name: &str,
                     part_of: Option<&str>,
                     cells: &IndexMap<String, Stats>,
                     bands: &IndexMap<String, Stats>| {
        let types = RENT_TYPES
            .iter()
            .map(|t| (t.as_str(), cells.get(t.as_str())));
        let banded = CSV_BAND_ORDER
            .iter()
            .map(|b| (b.csv_type(), bands.get(b.as_str())));
        for (kind, stats) in types.chain(banded) {
            // A computed index has every cell.
            let Some(s) = stats else { continue };
            let figure = |v: Option<f64>| v.map_or(CsvValue::Null, CsvValue::Num);
            let fields = [
                CsvValue::Text(&i.computed_at),
                CsvValue::Text(scope),
                CsvValue::Text(slug),
                CsvValue::Text(name),
                part_of.map_or(CsvValue::Null, CsvValue::Text),
                CsvValue::Text(kind),
                CsvValue::Num(s.n),
                figure(s.median),
                figure(s.p25),
                figure(s.p75),
                CsvValue::Num(s.n_area),
                figure(s.median_per_m2),
                CsvValue::Num(i.rules_version),
            ];
            lines.push(fields.map(csv_field).join(","));
        }
    };
    block(
        "city",
        "all",
        "Ho Chi Minh City",
        None,
        &i.city_wide,
        &i.city_bands,
    );
    for d in &i.districts {
        block(
            "district",
            &d.slug,
            &d.name_en,
            d.part_of.as_deref(),
            &d.cells,
            &d.bands,
        );
    }
    lines.join("\r\n") + "\r\n"
}

#[cfg(test)]
#[path = "rent_index_tests.rs"]
mod tests;

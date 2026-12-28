//! `src/lib/infographics.ts`; unit `area:page-og#1`, note `area-page-og-1.md`.
//!
//! What a data page says about its chart, and the figures the chart is drawn from. The pictures are drawn in TypeScript
//! (`app/og/charts`), so `CHART_COLORS` stays there. Marketplace only.

use std::cmp::Ordering;
use std::collections::HashSet;

use eno_base::data_licence::{DATA_LICENCE_URL, LICENCE_HTML};
use eno_db::DbTime;
use eno_imports::coffee_prices::{CoffeeKind, DayPrice, has_movement, is_defect_lot};
use eno_imports::robusta_coffee_price_vietnam_load_coffee_prices::CoffeeLot;
use eno_listings::rent_index::{MIN_CELL_N, RentIndex, round_for_display};
use js_compat::date;
use js_compat::intl::{Locale, Zone, fields_in, format_number, long_date, short_date};
use js_compat::number;
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use js_compat::text::{is_space, trim, trim_end, utf16_len, utf16_slice, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};

use crate::guide_cards::EXPORTED;

const SITE_NAME: &str = "eno.vn";

/// The share-card shape every chart is drawn in.
pub const CHART_WIDTH: u32 = 1200;
pub const CHART_HEIGHT: u32 = 630;

/// How many districts the bars show.
pub const RENT_CHART_ROWS: usize = 14;
/// Fewer districts than this with a published median is no comparison.
const RENT_CHART_MIN_ROWS: usize = 3;
const LEGEND_NAME_MAX: usize = 40;
/// The most lots one picture draws.
pub const COFFEE_CHART_LOTS: usize = 10;
/// A line-end number's height: two numbers never sit closer than this.
pub const LABEL_STEP: f64 = 17.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartName {
    Rent,
    Coffee,
}

impl ChartName {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rent => "hcmc-rent-index",
            Self::Coffee => "robusta-coffee-price-vietnam",
        }
    }
}

/// Only English and Vietnamese are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartLang {
    En,
    Vi,
}

impl ChartLang {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }

    const fn locale(self) -> Locale {
        match self {
            Self::En => Locale::En,
            Self::Vi => Locale::Vi,
        }
    }
}

pub fn chart_lang(lang: &str) -> ChartLang {
    if lang == "vi" {
        ChartLang::Vi
    } else {
        ChartLang::En
    }
}

pub fn chart_path(name: ChartName, lang: ChartLang) -> String {
    let suffix = match lang {
        ChartLang::En => "",
        ChartLang::Vi => ".vi",
    };
    format!("/og/charts/{}{suffix}.png", name.as_str())
}

/// The route's file segment back to a chart, or `None` (a 404).
pub fn parse_chart_file(file: &str) -> Option<(ChartName, ChartLang)> {
    let stem = file.strip_suffix(".png")?;
    let (stem, lang) = match stem.strip_suffix(".vi") {
        Some(stem) => (stem, ChartLang::Vi),
        None => (stem, ChartLang::En),
    };
    let name = [ChartName::Rent, ChartName::Coffee]
        .into_iter()
        .find(|name| name.as_str() == stem)?;
    Some((name, lang))
}

/// `formatInteger`.
fn integer(n: f64, lang: ChartLang) -> String {
    format_number(number::round(n), lang.locale(), 0, 3)
}

/// `formatMoneyFull(n, '₫', locale)`.
fn money(n: f64, lang: ChartLang) -> String {
    format!("{} đ", integer(n, lang))
}

const INVALID_DATE: &str = "Invalid Date";

/// The instant a date text names, NaN for one that names none.
fn instant(iso: &str) -> f64 {
    date::parse(iso).unwrap_or(f64::NAN)
}

/// `{ day: 'numeric', month: 'long', year: 'numeric' }` in Ho Chi Minh City.
fn full_day(ms: f64, lang: ChartLang) -> String {
    long_date(ms, lang.locale(), Zone::Vietnam).unwrap_or_else(|| INVALID_DATE.to_owned())
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BarRow {
    pub label: String,
    pub median: f64,
    pub p25: f64,
    pub p75: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reference {
    pub value: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarChart {
    pub kind: &'static str,
    pub eyebrow: String,
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<BarRow>,
    /// The scale's right end: the widest upper quartile shown.
    pub max: f64,
    /// City-wide median.
    pub reference: Option<Reference>,
    pub source: String,
    pub alt: String,
    /// The snapshot the picture shows.
    pub as_of: String,
}

/// Median monthly asking rent for apartments by district.
pub fn rent_chart(index: &RentIndex, lang: ChartLang) -> Option<BarChart> {
    // (district, n, median, p25, p75)
    let mut shown: Vec<_> = index
        .districts
        .iter()
        .filter_map(|d| {
            let s = d.cells.get("apartment")?;
            (s.n >= MIN_CELL_N as f64).then_some((d, s.n, s.median?, s.p25?, s.p75?))
        })
        .collect();
    shown.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
    shown.truncate(RENT_CHART_ROWS);
    let collator = LocaleOrder::new(Collation::Default);
    shown.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                collator.as_ref().map_or_else(
                    || a.0.slug.cmp(&b.0.slug),
                    |c| c.compare(&a.0.slug, &b.0.slug),
                )
            })
    });
    if shown.len() < RENT_CHART_MIN_ROWS {
        return None;
    }
    let rows: Vec<BarRow> = shown
        .iter()
        .map(|&(d, _, median, p25, p75)| {
            let median = round_for_display(median);
            BarRow {
                label: match lang {
                    ChartLang::Vi => d.name.clone(),
                    ChartLang::En => d.name_en.clone(),
                },
                median,
                p25: round_for_display(p25),
                p75: round_for_display(p75),
                text: money(median, lang),
            }
        })
        .collect();
    let max = rows.iter().fold(f64::NEG_INFINITY, |m, r| m.max(r.p75));
    let city = index
        .city_wide
        .get("apartment")
        .and_then(|s| s.median)
        .map(|median| {
            let value = round_for_display(median);
            (value, money(value, lang))
        });
    // A district inside an umbrella row that is also shown is counted once, in the umbrella.
    let slugs: HashSet<&str> = shown.iter().map(|r| r.0.slug.as_str()).collect();
    let listings = shown.iter().fold(0.0, |total, &(d, n, ..)| {
        let inside = d
            .part_of
            .as_deref()
            .is_some_and(|p| !p.is_empty() && slugs.contains(p));
        total + if inside { 0.0 } else { n }
    });
    let date = full_day(instant(&index.computed_at), lang);
    let count = shown.len();
    let listings = integer(listings, lang);
    let as_of = index.computed_at.clone();
    let reference = |words: &str| {
        city.map(|(value, text)| Reference {
            value,
            text: format!("{words} {text}"),
        })
    };
    Some(match lang {
        ChartLang::Vi => BarChart {
            kind: "bars",
            eyebrow: "Chỉ số giá thuê TP.HCM".to_owned(),
            title: "Giá thuê căn hộ theo quận".to_owned(),
            subtitle: format!(
                "Ngày {date}. Giá chào thuê trung vị mỗi tháng; dải nhạt là nửa giữa các tin đăng. {count} quận có nhiều tin nhất ({listings} tin)."
            ),
            rows,
            max,
            reference: reference("Toàn thành phố"),
            source: format!("Nguồn: {SITE_NAME}/hcmc-rent-index"),
            alt: format!(
                "Biểu đồ: giá chào thuê căn hộ trung vị mỗi tháng tại {count} quận của TP.HCM, {date}, theo {SITE_NAME}."
            ),
            as_of,
        },
        ChartLang::En => BarChart {
            kind: "bars",
            eyebrow: "HCMC Rent Index".to_owned(),
            title: "Apartment rents by district, Ho Chi Minh City".to_owned(),
            subtitle: format!(
                "{date}. Median monthly asking rent; the pale band is the middle half of listings. The {count} districts with the most listings ({listings})."
            ),
            rows,
            max,
            reference: reference("City-wide"),
            source: format!("Source: {SITE_NAME}/hcmc-rent-index"),
            alt: format!(
                "Chart: median monthly asking rent for apartments in {count} Ho Chi Minh City districts, {date}, from {SITE_NAME}."
            ),
            as_of,
        },
    })
}

/// The lots the page charts: graded, and whose price moved.
pub fn chart_lots<'a>(lots: impl IntoIterator<Item = &'a CoffeeLot>) -> Vec<&'a CoffeeLot> {
    lots.into_iter()
        .filter(|l| !is_defect_lot(&l.title) && has_movement(&l.series))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LineSeries {
    pub n: f64,
    pub points: Vec<DayPrice>,
    pub legend: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineChart {
    pub kind: &'static str,
    /// Lots that moved beyond the [`COFFEE_CHART_LOTS`] drawn.
    pub more: Option<String>,
    pub eyebrow: String,
    pub title: String,
    pub subtitle: String,
    pub series: Vec<LineSeries>,
    pub days: Vec<String>,
    pub lo: f64,
    pub hi: f64,
    pub lo_text: String,
    pub hi_text: String,
    pub first_day: String,
    pub last_day: String,
    pub source: String,
    pub alt: String,
    pub as_of: String,
}

/// `[...s].filter(keep).join('').replace(/\s+/g, ' ').trim()`.
fn tidy(s: &str, keep: &impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars().filter(|c| keep(*c)) {
        if !is_space(c) {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = is_space(c);
    }
    trim(&out).to_owned()
}

fn clip(t: &str) -> String {
    if utf16_len(t) > LEGEND_NAME_MAX {
        format!("{}…", trim_end(&utf16_truncate(t, LEGEND_NAME_MAX - 1)))
    } else {
        t.to_owned()
    }
}

/// A lot's name in the legend: the grade before " - ", with the end of its title where two lots share a grade.
fn legend_name(title: &str, head: &str, shared: bool, keep: &impl Fn(char) -> bool) -> String {
    if !shared {
        return clip(head);
    }
    let full = tidy(title, keep);
    if full == head {
        return clip(head);
    }
    let end = utf16_slice(&full, -((LEGEND_NAME_MAX - 18) as isize), None);
    // `.replace(/^\S*\s/, '')`
    let tail = end.split_once(is_space).map_or(end.as_str(), |(_, t)| t);
    format!("{}… {tail}", trim_end(&utf16_truncate(head, 16)))
}

/// One line per commercial lot whose price changed. `None` when nothing moved. `keep` drops any character the renderer's face
/// lacks from a lot title.
pub fn coffee_chart(
    lots: &[CoffeeLot],
    priced_at: DbTime,
    lang: ChartLang,
    keep: impl Fn(char) -> bool,
) -> Option<LineChart> {
    let all = chart_lots(lots.iter().filter(|l| l.kind == CoffeeKind::Commercial));
    let moving = all.get(..all.len().min(COFFEE_CHART_LOTS))?;
    if moving.is_empty() {
        return None;
    }
    let extra = all.len() - moving.len();
    let points = || moving.iter().flat_map(|l| l.series.iter());
    let mut days: Vec<String> = points().map(|p| p.day.clone()).collect();
    days.sort_by(|a, b| compare_utf16(a, b));
    days.dedup();
    let lo = points().fold(f64::INFINITY, |m, p| m.min(p.price));
    let hi = points().fold(f64::NEG_INFINITY, |m, p| m.max(p.price));
    let title_of = |l: &&CoffeeLot| match (&l.title_vi, lang) {
        (Some(vi), ChartLang::Vi) if !vi.is_empty() => vi.clone(),
        _ => l.title.clone(),
    };
    let head_of = |title: &str| {
        let head = tidy(title.split(" - ").next().unwrap_or(title), &keep);
        if utf16_len(&head) >= 8 {
            head
        } else {
            tidy(title, &keep)
        }
    };
    let titles: Vec<String> = moving.iter().map(title_of).collect();
    let heads: Vec<String> = titles.iter().map(|t| head_of(t)).collect();
    let series = moving
        .iter()
        .zip(titles.iter().zip(&heads))
        .enumerate()
        .map(|(i, (lot, (title, head)))| {
            let shared = heads.iter().filter(|h| *h == head).count() != 1;
            let name = legend_name(title, head, shared, &keep);
            // A lot that moved has at least two points.
            let price = lot.series.last().map_or(f64::NAN, |p| p.price);
            let n = i + 1;
            LineSeries {
                n: n as f64,
                points: lot.series.clone(),
                legend: format!("{n}  {name}: {}", money(price, lang)),
            }
        })
        .collect();
    let day_label = |day: Option<&String>| {
        let ms = day.map_or(f64::NAN, |d| instant(&format!("{d}T12:00:00Z")));
        short_date(ms, lang.locale(), Zone::Vietnam).unwrap_or_else(|| INVALID_DATE.to_owned())
    };
    let first_day = day_label(days.first());
    let last_day = day_label(days.last());
    let as_of = priced_at.to_string();
    let date = full_day(instant(&as_of), lang);
    let (lo_text, hi_text) = (money(lo, lang), money(hi, lang));
    let drawn = moving.len();
    let of_all = |words: &str| {
        if extra > 0 {
            format!("{drawn} {words} {}", all.len())
        } else {
            drawn.to_string()
        }
    };
    Some(match lang {
        ChartLang::Vi => LineChart {
            kind: "lines",
            more: (extra > 0).then(|| format!("+{extra} lô khác trên {SITE_NAME}")),
            eyebrow: "eno Trading · Robusta nhân xanh".to_owned(),
            title: "Giá chào bán cà phê Robusta nhân xanh bán sỉ".to_owned(),
            subtitle: format!(
                "Giá mỗi kg niêm yết trên {SITE_NAME}, mỗi đường là một lô đã đổi giá. Giá người bán đưa ra, không phải giá thị trường."
            ),
            source: format!("Nguồn: {SITE_NAME}/vi/robusta-coffee-price-vietnam"),
            alt: format!(
                "Biểu đồ: giá chào bán mỗi kg của {} lô cà phê Robusta nhân xanh bán sỉ niêm yết trên {SITE_NAME}, {first_day} – {last_day}, cập nhật {date}.",
                of_all("trong số")
            ),
            series,
            days,
            lo,
            hi,
            lo_text,
            hi_text,
            first_day,
            last_day,
            as_of,
        },
        ChartLang::En => LineChart {
            kind: "lines",
            more: (extra > 0).then(|| {
                let s = if extra == 1 { "" } else { "s" };
                format!("+{extra} more lot{s} on {SITE_NAME}")
            }),
            eyebrow: "eno Trading · Green Robusta".to_owned(),
            title: "Wholesale green Robusta asking prices".to_owned(),
            subtitle: format!(
                "Price per kg as listed on {SITE_NAME}, one line per lot whose price changed. A seller's asking prices, not a market benchmark."
            ),
            source: format!("Source: {SITE_NAME}/robusta-coffee-price-vietnam"),
            alt: format!(
                "Chart: asking price per kg of {} wholesale green Robusta lots listed on {SITE_NAME}, {first_day} – {last_day}, updated {date}.",
                of_all("of")
            ),
            series,
            days,
            lo,
            hi,
            lo_text,
            hi_text,
            first_day,
            last_day,
            as_of,
        },
    })
}

/// Where one line's number goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Label {
    pub n: f64,
    pub x: f64,
    pub top: f64,
}

/// Numbers that would collide form a group, stacked [`LABEL_STEP`] apart and centred on their lines' mean.
struct Group {
    /// `(n, x, want)`
    items: Vec<(f64, f64, f64)>,
    top: f64,
}

fn place(items: Vec<(f64, f64, f64)>, plot_h: f64) -> Group {
    let count = items.len() as f64;
    let mean = items.iter().fold(0.0, |t, e| t + e.2) / count;
    let top = (mean - (count - 1.0) * LABEL_STEP / 2.0)
        .max(0.0)
        .min((plot_h - count * LABEL_STEP).max(0.0));
    Group { items, top }
}

/// Each line's number as near its line's end as it can be with no two overlapping.
pub fn end_labels(
    series: &[LineSeries],
    x: impl Fn(&str) -> f64,
    y: impl Fn(f64) -> f64,
    plot_h: f64,
) -> Vec<Label> {
    // A series with no point has no end (TypeScript throws; a charted lot always has two).
    let mut ends: Vec<(f64, f64, f64)> = series
        .iter()
        .filter_map(|s| {
            let e = s.points.last()?;
            Some((s.n, x(&e.day), y(e.price) - LABEL_STEP / 2.0))
        })
        .collect();
    ends.sort_by(|a, b| {
        (a.2, a.0)
            .partial_cmp(&(b.2, b.0))
            .unwrap_or(Ordering::Equal)
    });
    let mut groups: Vec<Group> = ends.into_iter().map(|e| place(vec![e], plot_h)).collect();
    while let Some(i) = groups
        .windows(2)
        .position(|w| matches!(w, [a, b] if a.top + a.items.len() as f64 * LABEL_STEP > b.top))
    {
        let below = groups.remove(i + 1);
        if let Some(group) = groups.get_mut(i) {
            let mut items = std::mem::take(&mut group.items);
            items.extend(below.items);
            *group = place(items, plot_h);
        }
    }
    groups
        .iter()
        .flat_map(|g| {
            g.items.iter().enumerate().map(|(k, &(n, x, _))| Label {
                n,
                x,
                top: number::round(g.top + k as f64 * LABEL_STEP),
            })
        })
        .collect()
}

/// What `chartImageObject` takes.
#[derive(Clone, Copy, Debug)]
pub struct ImageObjectOpts<'a> {
    pub origin: &'a str,
    pub name: ChartName,
    pub lang: ChartLang,
    pub title: &'a str,
    pub alt: &'a str,
    pub as_of: &'a str,
    pub usage_info: Option<&'a str>,
}

/// The chart as schema.org describes an image.
pub fn chart_image_object(opts: &ImageObjectOpts<'_>) -> Value {
    let content_url = format!("{}{}", opts.origin, chart_path(opts.name, opts.lang));
    let year = fields_in(instant(opts.as_of), Zone::Utc)
        .map_or_else(|| "NaN".to_owned(), |f| f.year.to_string());
    let mut image = json!({
        "@type": "ImageObject",
        "@id": format!("{content_url}#image"),
        "contentUrl": content_url,
        "name": opts.title,
        "caption": opts.alt,
        "encodingFormat": "image/png",
        "width": CHART_WIDTH,
        "height": CHART_HEIGHT,
        "inLanguage": opts.lang.as_str(),
        "dateModified": opts.as_of,
        "creator": { "@id": format!("{}/#organization", opts.origin) },
        "creditText": SITE_NAME,
        "copyrightNotice": format!("© {year} {}", EXPORTED.operator_name_en),
    });
    if let (Some(usage), Some(fields)) = (
        opts.usage_info.filter(|u| !u.is_empty()),
        image.as_object_mut(),
    ) {
        fields.insert("license".to_owned(), json!(DATA_LICENCE_URL));
        fields.insert("usageInfo".to_owned(), json!(usage));
        fields.insert("acquireLicensePage".to_owned(), json!(usage));
    }
    image
}

/// The page's `og:image` / `twitter:image` for its chart.
pub fn chart_share_image(name: ChartName, lang: ChartLang, alt: &str) -> Value {
    json!({ "url": chart_path(name, lang), "width": CHART_WIDTH, "height": CHART_HEIGHT, "alt": alt })
}

/// The embed the cite box offers: the English picture and a credit line whose one link is the brand.
pub fn chart_embed_snippet(origin: &str, name: ChartName, page_url: &str, alt: &str) -> String {
    format!(
        "<img src=\"{origin}{}\" alt=\"{}\" width=\"{CHART_WIDTH}\" height=\"{CHART_HEIGHT}\" loading=\"lazy\">\n<p>Source: <a href=\"{page_url}\">{SITE_NAME}</a>, {LICENCE_HTML}</p>",
        chart_path(name, ChartLang::En),
        alt.replace('"', "&quot;")
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "infographics_tests.rs"]
mod tests;

//! `src/lib/honeycomb-listing.ts`; unit `shared:lib#20`, note `shared-lib-20.md`.
//!
//! Only what server code reaches (note, section 8). The importer itself (row mapping, ward check, stage file as a whole,
//! command line, polite fetcher) stays TypeScript.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use eno_base::fold::fold;
use js_compat::intl::{Locale, format_number};
use js_compat::text::{is_space, trim, utf16_len};
use js_compat::{number, text};
use regress::{Match, Regex};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

/// Pinned by id: a seller's name is not unique and a user may set it.
pub const SELLER_ID: &str = "honeycomb-import-seller-0001";
pub const EXTERNAL_ID_PREFIX: &str = "honeycomb:";
/// Monthly rent in US dollars, both ends included.
pub const USD_MONTHLY_BAND: (f64, f64) = (150.0, 60_000.0);
/// The same after conversion to dong.
pub const VND_BAND: (f64, f64) = (1_000_000.0, 2_000_000_000.0);

/// A pattern of the TypeScript, read by the same rules (`regress`). The tests compile every one; `None` would match nothing.
macro_rules! pattern {
    ($name:ident, $source:expr) => {
        pattern!($name, $source, "");
    };
    ($name:ident, $source:expr, $flags:expr) => {
        static $name: LazyLock<Option<Regex>> =
            LazyLock::new(|| Regex::with_flags($source, $flags).ok());
    };
}

pattern!(ENTITY, r"&(#x[0-9a-f]+|#\d+|[a-z0-9]+);", "i");
pattern!(LOC, r"<loc>([^<]+)</loc>");
pattern!(LASTMOD, r"<lastmod>([^<]+)</lastmod>");
pattern!(
    PROPERTY_SITEMAP,
    r"^https://honeycomb\.com\.vn/wp-sitemap-posts-estate_property-\d+\.xml$"
);
pattern!(
    TARGET,
    r"^https://honeycomb\.com\.vn/property/[a-z0-9%-]+/$"
);
pattern!(
    IMAGE,
    r#"^https://honeycomb\.com\.vn/wp-content/uploads/\d{4}/\d{2}/[^/?#"'\s]+\.(jpe?g|png|webp)$"#,
    "i"
);
pattern!(THUMB_SIZE, r"-\d{2,4}x\d{2,4}(\.(?:jpe?g|png|webp))$", "i");
pattern!(
    DETAIL,
    r#"<div class="listing_detail[^"]*"[^>]*>\s*<strong>([^<]{1,60}?):?\s*</strong>([\s\S]*?)</div>"#
);
pattern!(COUNT, r"^\s*(\d{1,2})\s*$");
pattern!(AREA, r"(\d[\d.,]*)\s*(?:m2|m²|sqm|sq\.?\s?m)?", "i");
pattern!(THOUSANDS_EN, r"^\d{1,3}(,\d{3})+(\.\d+)?$");
pattern!(THOUSANDS_VI, r"^\d{1,3}(\.\d{3})+(,\d+)?$");
pattern!(
    BACKGROUND,
    r#"background-image:\s*url\(\s*['"]?([^'")\s]+)['"]?\s*\)"#
);
pattern!(
    HEADER_STRIP,
    r#"<div class="[^"]*\bimage_gallery\b[^"]*"[^>]*style="([^"]*)""#
);
pattern!(DIGITS, r"^\d+$");
pattern!(BODY_ID, r#"<body[^>]*class="[^"]*\bpostid-(\d+)\b"#);
pattern!(
    SHORTLINK_REL_FIRST,
    r#"rel=["']?shortlink["']?[^>]*href=['"][^'"]*[?&]p=(\d+)"#
);
pattern!(
    SHORTLINK_HREF_FIRST,
    r#"href=['"][^'"]*[?&]p=(\d+)['"][^>]*rel=['"]?shortlink"#
);
pattern!(CATEGORIES, r#"<div id="prop_categs"[^>]*>([\s\S]*?)</div>"#);
pattern!(
    CATEGORY_LINK,
    r#"href="https://honeycomb\.com\.vn/properties/([a-z0-9-]+)/?""#
);
pattern!(
    TITLE,
    r#"<h1[^>]*class="[^"]*entry-title[^"]*"[^>]*>([\s\S]*?)</h1>"#
);
pattern!(
    PRICE_LABEL,
    r#"<span class="price_label[^"]*">([\s\S]*?)</span>"#
);
pattern!(POST_ID, r"^\d{1,12}$");
pattern!(SLUG, r"^[a-z0-9-]{1,80}$");
pattern!(DISTRICT_NUMBER, r"^(?:district|quan|q)?\s*(\d{1,2})$");
pattern!(DISTRICT_PREFIX, r"^(?:district|quan|huyen|tp|thanh pho)\s+");
pattern!(DISTRICT_SUFFIX, r"\s+(?:district|city)$");
pattern!(DISTRICT_PART, r"\bDistrict\b|\bQuận\b|\bCity\b", "i");
pattern!(LEADING_THE, r"^the\s+");

fn find<'t>(re: &LazyLock<Option<Regex>>, s: &'t str) -> Option<(&'t str, Match)> {
    re.as_ref()?.find(s).map(|m| (s, m))
}

fn matches(re: &LazyLock<Option<Regex>>, s: &str) -> bool {
    find(re, s).is_some()
}

/// Capture `i` of a match, empty when it took no part.
fn group<'t>(s: &'t str, m: &Match, i: usize) -> &'t str {
    m.group(i).and_then(|r| s.get(r)).unwrap_or_default()
}

fn first<'t>(re: &LazyLock<Option<Regex>>, s: &'t str) -> Option<&'t str> {
    find(re, s).map(|(s, m)| group(s, &m, 1))
}

/// Capture 1 of every match, as a `g` loop reads them.
fn all<'t>(re: &'static LazyLock<Option<Regex>>, s: &'t str) -> Vec<&'t str> {
    re.as_ref()
        .into_iter()
        .flat_map(|re| re.find_iter(s))
        .map(|m| group(s, &m, 1))
        .collect()
}

/// `s.replace(re, with)` for a pattern that can match only once (anchored).
fn replace_once(re: &LazyLock<Option<Regex>>, s: &str, with: &str) -> String {
    let mut out = s.to_owned();
    if let Some((_, m)) = find(re, s) {
        out.replace_range(m.range(), with);
    }
    out
}

fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        // A plain space in the TypeScript's table, not U+00A0.
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "rsquo" => '’',
        "lsquo" => '‘',
        "rdquo" => '”',
        "ldquo" => '“',
        "sup2" => '²',
        _ => return None,
    })
}

/// The code point of `#123` or `#x1F`, when it is one `String.fromCodePoint` is given.
fn numeric_entity(body: &str) -> Option<u32> {
    let digits = body.strip_prefix('#')?;
    let (digits, radix) = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (digits, 10),
    };
    // The pattern lets through digits only, so the one failure is a number too large, which is out of range anyway.
    u32::from_str_radix(digits, radix)
        .ok()
        .filter(|c| (1..=0x10_ffff).contains(c))
}

/// One pass. Built in UTF-16, so that two entities holding the halves of a pair make one character as they do in JavaScript; a half
/// alone becomes U+FFFD.
fn decode_entities(s: &str) -> String {
    let Some(re) = ENTITY.as_ref() else {
        return s.to_owned();
    };
    let mut out: Vec<u16> = Vec::with_capacity(s.len());
    let mut copied = 0;
    for m in re.find_iter(s) {
        out.extend(s.get(copied..m.start()).unwrap_or_default().encode_utf16());
        copied = m.end();
        let body = group(s, &m, 1);
        let mut units = [0; 2];
        if body.starts_with('#') {
            match numeric_entity(body) {
                Some(code) => match char::from_u32(code) {
                    Some(c) => out.extend_from_slice(c.encode_utf16(&mut units)),
                    // A surrogate: the only code points in range that are not characters.
                    None => out.extend(u16::try_from(code)),
                },
                None => out.extend(s.get(m.range()).unwrap_or_default().encode_utf16()),
            }
        } else {
            match named_entity(&text::to_lower_case(body)) {
                Some(c) => out.extend_from_slice(c.encode_utf16(&mut units)),
                None => out.extend(s.get(m.range()).unwrap_or_default().encode_utf16()),
            }
        }
    }
    out.extend(s.get(copied..).unwrap_or_default().encode_utf16());
    String::from_utf16_lossy(&out)
}

/// `s.replace(/<[^>]*>/g, ' ')`, in one pass.
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((before, tag)) = rest.find('<').and_then(|open| rest.split_at_checked(open)) {
        let Some((_, after)) = tag.split_once('>') else {
            break;
        };
        out.push_str(before);
        out.push(' ');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The text of an HTML fragment. Tags are stripped again after decoding, so an encoded `<script>` does not come out as one.
fn text_of(html: &str) -> String {
    strip_tags(&decode_entities(&strip_tags(html)))
        .split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoneycombRecord {
    pub url: String,
    pub post_id: String,
    pub code: Option<String>,
    pub source_title: String,
    pub category_slugs: Vec<String>,
    pub price_text: Option<String>,
    pub price_label: String,
    pub bedrooms: Option<f64>,
    pub bathrooms: Option<f64>,
    pub district_raw: Option<String>,
    pub address: Option<String>,
    pub project: Option<String>,
    pub area_m2: Option<f64>,
    pub images: Vec<String>,
}

/// One parsed page as staged, with its sitemap `lastmod`. Write it with `js_compat::json` (3.0 prints as 3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StagedHoneycomb {
    #[serde(flatten)]
    pub record: HoneycombRecord,
    pub lastmod: Option<String>,
}

/// Why a page is not a listing that can be identified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageDrop {
    #[serde(rename = "noId")]
    NoId,
    #[serde(rename = "idMismatch")]
    IdMismatch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitemapEntry {
    pub url: String,
    pub lastmod: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DropReason {
    #[serde(rename = "badTarget")]
    BadTarget,
    #[serde(rename = "category")]
    Category,
    #[serde(rename = "noPrice")]
    NoPrice,
    #[serde(rename = "notUsd")]
    NotUsd,
    #[serde(rename = "perM2")]
    PerM2,
    #[serde(rename = "notMonthly")]
    NotMonthly,
    #[serde(rename = "usdBand")]
    UsdBand,
    #[serde(rename = "vndBand")]
    VndBand,
    #[serde(rename = "city")]
    City,
    #[serde(rename = "cityFilter")]
    CityFilter,
    #[serde(rename = "tooFewImages")]
    TooFewImages,
    #[serde(rename = "houseNumber")]
    HouseNumber,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct District {
    pub vi: String,
    pub en: String,
}

/// Folded English spelling, the district as live rentals store it, the English form.
const NAMED_DISTRICTS: [(&str, &str, &str); 12] = [
    ("binh thanh", "Quận Bình Thạnh", "Binh Thanh District"),
    ("phu nhuan", "Quận Phú Nhuận", "Phu Nhuan District"),
    ("tan binh", "Quận Tân Bình", "Tan Binh District"),
    ("go vap", "Quận Gò Vấp", "Go Vap District"),
    ("tan phu", "Quận Tân Phú", "Tan Phu District"),
    ("binh tan", "Quận Bình Tân", "Binh Tan District"),
    ("thu duc", "TP. Thủ Đức", "Thu Duc City"),
    ("nha be", "Huyện Nhà Bè", "Nha Be District"),
    ("binh chanh", "Huyện Bình Chánh", "Binh Chanh District"),
    ("hoc mon", "Huyện Hóc Môn", "Hoc Mon District"),
    ("cu chi", "Huyện Củ Chi", "Cu Chi District"),
    ("can gio", "Huyện Cần Giờ", "Can Gio District"),
];

/// Runs of anything but `a-z`, `0-9` and the extra characters become one space.
fn space_out(s: &str, keep_space: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || (keep_space && c == ' ') {
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
        } else {
            gap = true;
        }
    }
    if gap {
        out.push(' ');
    }
    out
}

fn district_from(s: &str) -> Option<District> {
    if s.is_empty() {
        return None;
    }
    let spaced = space_out(&fold(s), true);
    let f = spaced
        .split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(digits) = first(&DISTRICT_NUMBER, &f) {
        let n = number::from_text(digits);
        return (1.0..=12.0).contains(&n).then(|| {
            let n = number::to_string(n);
            District {
                vi: format!("Quận {n}"),
                en: format!("District {n}"),
            }
        });
    }
    let name = replace_once(
        &DISTRICT_SUFFIX,
        &replace_once(&DISTRICT_PREFIX, &f, ""),
        "",
    );
    NAMED_DISTRICTS
        .iter()
        .find(|(key, ..)| *key == name)
        .map(|&(_, vi, en)| District {
            vi: vi.to_owned(),
            en: en.to_owned(),
        })
}

/// The pre-2025 district of an HCMC address: the details panel first, else the address part that names one.
#[must_use]
pub fn district_of(raw: Option<&str>, address: Option<&str>) -> Option<District> {
    raw.and_then(district_from).or_else(|| {
        address
            .unwrap_or_default()
            .split(',')
            .filter(|part| matches(&DISTRICT_PART, part))
            .find_map(district_from)
    })
}

/// A converted rent, rounded to 10,000 dong.
#[must_use]
pub fn usd_to_vnd(usd: f64, vnd_per_usd: f64) -> f64 {
    number::round((usd * vnd_per_usd) / 10_000.0) * 10_000.0
}

/// "The Estella Heights" and "Estella Heights" are one tower; so are "Diamond Island - …" and "Diamond Island".
#[must_use]
pub fn building_name_key(name: &str) -> String {
    let head = name.split_once(" - ").map_or(name, |(head, _)| head);
    let bare = replace_once(&LEADING_THE, &fold(head), "");
    trim(&space_out(&bare, false)).to_owned()
}

/// The line of a description that carries the source price.
#[must_use]
pub fn rent_line(usd: f64) -> String {
    format!("Rent: US${}/month", format_number(usd, Locale::En, 0, 2))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CityKey {
    Hcmc,
    Hanoi,
    Danang,
}

#[derive(Deserialize)]
struct Province {
    code: String,
    name: String,
}

#[derive(Deserialize)]
struct Geo {
    provinces: Vec<Province>,
}

/// Province code to Vietnamese name, from the area filter's own dataset.
static PROVINCES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str::<Geo>(include_str!("../../../contract/geo.json"))
        .into_iter()
        .flat_map(|geo| geo.provinces)
        .map(|p| (p.code, p.name))
        .collect()
});

/// `Listing.city`: the Vietnamese province name, also used in the Vietnamese copy. The TypeScript refuses to start without the
/// province; here the test of this file holds that and the answer would be empty.
#[must_use]
pub fn city_name(k: CityKey) -> &'static str {
    let code = match k {
        CityKey::Hcmc => "79",
        CityKey::Hanoi => "01",
        CityKey::Danang => "48",
    };
    PROVINCES.get(code).map_or("", String::as_str)
}

#[must_use]
pub fn city_name_en(k: CityKey) -> &'static str {
    match k {
        CityKey::Hcmc => "Ho Chi Minh City",
        CityKey::Hanoi => "Hanoi",
        CityKey::Danang => "Da Nang",
    }
}

/// The site refused in a way that must not be worked around.
#[derive(Clone, Debug)]
pub struct Infeasible(pub String);

/// The outbound link of a listing becomes a live link, so host and path are pinned.
#[must_use]
pub fn allowed_target(u: &str) -> bool {
    matches(&TARGET, u)
}

const IMAGE_ROOT: &str = "https://honeycomb.com.vn/wp-content/uploads/";

/// The fixed part is compared byte by byte first: without `u`, `regress` takes `ſ` (U+017F) for an `s` and JavaScript does not. No
/// letter of the endings has such a double.
fn allowed_image(u: &str) -> bool {
    u.get(..IMAGE_ROOT.len())
        .is_some_and(|root| root.eq_ignore_ascii_case(IMAGE_ROOT))
        && matches(&IMAGE, u)
}

/// The full-size upload behind a `WordPress` thumbnail.
fn original_image_url(u: &str) -> String {
    match find(&THUMB_SIZE, u) {
        Some((_, m)) => {
            let mut out = u.to_owned();
            let extension = group(u, &m, 1).to_owned();
            out.replace_range(m.range(), &extension);
            out
        }
        None => u.to_owned(),
    }
}

/// The only signal that retires a row.
#[must_use]
pub fn is_gone_status(s: u16) -> bool {
    s == 404 || s == 410
}

#[must_use]
pub fn is_property_sitemap(u: &str) -> bool {
    matches(&PROPERTY_SITEMAP, u)
}

/// The `<url>` entries of a urlset.
#[must_use]
pub fn parse_urlset(xml: &str) -> Vec<SitemapEntry> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some((block, after)) = rest
        .split_once("<url>")
        .and_then(|(_, open)| open.split_once("</url>"))
    {
        rest = after;
        if let Some(loc) = first(&LOC, block) {
            out.push(SitemapEntry {
                url: decode_entities(trim(loc)),
                lastmod: first(&LASTMOD, block).map(|l| trim(l).to_owned()),
            });
        }
    }
    out
}

/// Label to inner HTML of every details row; the first of a label wins.
fn detail_fields(html: &str) -> HashMap<String, &str> {
    let mut out = HashMap::new();
    let Some(re) = DETAIL.as_ref() else {
        return out;
    };
    let mut at = 0;
    while let Some(m) = re.find_from(html, at).next() {
        let raw = group(html, &m, 1);
        // JavaScript counts the label's 60 in UTF-16 units, this engine in characters.
        if utf16_len(raw) > 60 {
            at = m.start() + 1;
            continue;
        }
        at = m.end();
        let label = text_of(raw);
        let label = text::to_lower_case(trim(label.strip_suffix(':').unwrap_or(&label)));
        if !label.is_empty() {
            out.entry(label).or_insert_with(|| group(html, &m, 2));
        }
    }
    out
}

/// A positive count or nothing: "0" is a field the agent left blank, not a studio.
fn positive_count(s: &str) -> Option<f64> {
    first(&COUNT, s).map(number::from_text).filter(|n| *n > 0.0)
}

/// Floor area from free text. Only groups of three are thousands, in either language's separator.
fn parse_area_m2(s: &str) -> Option<f64> {
    let found = first(&AREA, s)?;
    let t = found.strip_suffix(['.', ',']).unwrap_or(found);
    let plain = if matches(&THOUSANDS_EN, t) {
        t.replace(',', "")
    } else if matches(&THOUSANDS_VI, t) {
        t.replace('.', "").replacen(',', ".", 1)
    } else {
        t.replacen(',', ".", 1)
    };
    let n = number::from_text(&plain);
    (n.is_finite() && n > 0.0 && n < 100_000.0).then_some(n)
}

fn backgrounds(block: &str) -> impl Iterator<Item = String> {
    all(&BACKGROUND, block).into_iter().map(decode_entities)
}

/// The lightbox carousel's photos, else the header strip's.
fn gallery_images(html: &str) -> Vec<String> {
    // Only between the two markers: past the end marker are the thumbnails of other listings.
    let lightbox = html.find("id=\"owl-demo\"").and_then(|start| {
        let from = html.get(start..)?;
        from.get(..from.find("lighbox-image-close")?)
    });
    let mut urls: Vec<String> = lightbox.into_iter().flat_map(backgrounds).collect();
    if urls.is_empty() {
        urls = all(&HEADER_STRIP, html)
            .into_iter()
            .flat_map(backgrounds)
            .collect();
    }
    let mut seen = HashSet::new();
    urls.iter()
        .map(|u| original_image_url(u))
        .filter(|u| allowed_image(u) && seen.insert(u.clone()))
        .collect()
}

/// One detail page. The post id of the details panel, of `<body>` and of the shortlink must agree.
///
/// # Errors
/// [`PageDrop`] when the page names no post id or two of them.
pub fn parse_honeycomb_page(html: &str, url: &str) -> Result<HoneycombRecord, PageDrop> {
    let fields = detail_fields(html);
    let val = |k: &str| fields.get(k).map(|v| text_of(v)).filter(|v| !v.is_empty());

    let panel = val("property id");
    let short = first(&SHORTLINK_REL_FIRST, html).or_else(|| first(&SHORTLINK_HREF_FIRST, html));
    let mut ids = [
        panel.as_deref().filter(|p| matches(&DIGITS, p)),
        first(&BODY_ID, html),
        short,
    ]
    .into_iter()
    .flatten();
    let post_id = ids.next().ok_or(PageDrop::NoId)?;
    if ids.any(|id| id != post_id) {
        return Err(PageDrop::IdMismatch);
    }

    let category_slugs = first(&CATEGORIES, html)
        .into_iter()
        .flat_map(|block| all(&CATEGORY_LINK, block))
        .map(str::to_owned)
        .collect();
    let price_html = fields.get("price").copied();
    let price_label = all(&PRICE_LABEL, price_html.unwrap_or_default())
        .into_iter()
        .map(text_of)
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let area_text = val("property size")
        .or_else(|| val("size"))
        .or_else(|| val("area"))
        .or_else(|| val("property area"));
    Ok(HoneycombRecord {
        url: url.to_owned(),
        post_id: post_id.to_owned(),
        code: val("code"),
        source_title: text_of(first(&TITLE, html).unwrap_or_default()),
        category_slugs,
        price_text: price_html.map(text_of),
        price_label,
        bedrooms: val("bedrooms").as_deref().and_then(positive_count),
        bathrooms: val("bathrooms").as_deref().and_then(positive_count),
        district_raw: val("district"),
        address: val("address"),
        project: val("project"),
        area_m2: area_text.as_deref().and_then(parse_area_m2),
        images: gallery_images(html),
    })
}

/// The field allow-list of a staged record: every field rebuilt, type-checked and host-pinned. `None` when the url or the post id
/// does not survive.
#[must_use]
pub fn stage_record(raw: &Value) -> Option<StagedHoneycomb> {
    let string = |k: &str| raw.get(k).and_then(Value::as_str);
    let opt_str =
        |k: &str, max: usize| string(k).filter(|s| utf16_len(s) <= max).map(str::to_owned);
    let opt_count = |k: &str| {
        raw.get(k)
            .and_then(Value::as_f64)
            .filter(|n| n.fract() == 0.0 && *n > 0.0 && *n < 100.0)
    };
    let list = |k: &str| {
        raw.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    };
    let url = string("url").filter(|u| allowed_target(u))?;
    let post_id = string("postId").filter(|p| matches(&POST_ID, p))?;
    let mut seen = HashSet::new();
    Some(StagedHoneycomb {
        record: HoneycombRecord {
            url: url.to_owned(),
            post_id: post_id.to_owned(),
            code: opt_str("code", 40),
            source_title: opt_str("sourceTitle", 300).unwrap_or_default(),
            category_slugs: list("categorySlugs")
                .filter(|s| matches(&SLUG, s))
                .take(10)
                .map(str::to_owned)
                .collect(),
            price_text: opt_str("priceText", 100),
            price_label: opt_str("priceLabel", 100).unwrap_or_default(),
            bedrooms: opt_count("bedrooms"),
            bathrooms: opt_count("bathrooms"),
            district_raw: opt_str("districtRaw", 80),
            address: opt_str("address", 300),
            project: opt_str("project", 120),
            area_m2: raw
                .get("areaM2")
                .and_then(Value::as_f64)
                .filter(|n| *n > 0.0 && *n < 100_000.0),
            images: list("images")
                .filter(|u| allowed_image(u) && seen.insert(*u))
                .take(40)
                .map(str::to_owned)
                .collect(),
        },
        lastmod: opt_str("lastmod", 40),
    })
}

/// A response as the importer sees it.
#[derive(Clone, Debug)]
pub struct Got {
    pub status: u16,
    pub final_url: String,
    pub body: Vec<u8>,
    pub content_type: String,
    pub refused_redirect: Option<String>,
    pub litespeed_cache: Option<String>,
}

#[cfg(test)]
#[path = "honeycomb_listing_tests.rs"]
mod tests;

//! `src/lib/haga-partner.ts`; unit `area:cron-haga-sync#1`, note `area-cron-haga-sync-1.md`.
//!
//! HAGA SMARTECH: what a used device and a group of repair services become as listings. Pure: the reading is
//! [`crate::haga_read`], the writing [`crate::haga_sync`]. Lengths are UTF-16 units, as TypeScript counts them.
//! ⚠️ Where TypeScript cuts a title through a pair of units, the half left over is U+FFFD here.
//!
//! Others also import `SERVICE_GROUPS`.

#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::LazyLock;

use eno_base::fold::build_search_text;
use eno_base::guides_registry::Lang;
use eno_base::publish_guard::PublishBlockCode;
use eno_base::publish_guard::assert_clean_texts;
use eno_base::taxonomy::{MoneyInput, listing_money_for};
use eno_base::vnd::MoneyLocale;
use eno_base::vnd::format_money_full;
use js_compat::intl::{Locale, Zone, long_date, padded_date};
use js_compat::number;
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use js_compat::text::{to_lower_case, trim, trim_end, utf16_len, utf16_truncate};
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};

use crate::haga_read::HagaPage;
use crate::honeycomb_listing::{CityKey, city_name};

/// The kind of a repair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Screen,
    Housing,
    Camera,
    Board,
    Charging,
    Battery,
    Parts,
    Care,
}

impl Kind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Housing => "housing",
            Self::Camera => "camera",
            Self::Board => "board",
            Self::Charging => "charging",
            Self::Battery => "battery",
            Self::Parts => "parts",
            Self::Care => "care",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HagaSeller {
    pub id: String,
    pub owner_id: Option<String>,
    pub owner_email: Option<String>,
    pub official_partner: bool,
    pub trust_score: f64,
}

#[derive(Clone, Debug)]
pub struct HagaServicePart {
    pub part: f64,
    pub of: f64,
    pub key: String,
    pub title: Value,
    pub items: Vec<ServiceItem>,
    pub plan: HagaPlan,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    service_groups: Vec<HagaServiceGroup>,
}

/// Empty only if the file is broken, which the tests rule out.
static GROUPS: LazyLock<Vec<HagaServiceGroup>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contract/haga-partner.json"))
        .map(|c| c.service_groups)
        .unwrap_or_default()
});

/// `SERVICE_GROUPS`, in its order: a title is `{"en":..,"vi":..}`.
#[must_use]
pub fn service_groups() -> &'static [HagaServiceGroup] {
    &GROUPS
}

pub const HAGA_HANDLE: &str = "hagasmartech";
pub const HAGA_NAME: &str = "HAGA Smartech";
pub const HAGA_SITE: &str = "https://hagasmartech.com";
/// `HAGA.read.en`
pub const HAGA_IMPORT_DAY_EN: &str = "25 November 2026";
const HAGA_IMPORT_DAY_VI: &str = "25/11/2026";
/// Live listings say "Thủ Đức" for the old District 2.
const DISTRICT: &str = "Thủ Đức";
const LOCATION: &str = "An Khánh (Thảo Điền)";

pub const HAGA_EXTERNAL_PREFIX: &str = "hagasmartech:";

const TITLE_MAX: usize = 140;
const DESCRIPTION_MAX: usize = 5000;

#[derive(Clone, Debug, Deserialize)]
pub struct HagaServiceGroup {
    pub key: String,
    pub device: Value,
    pub kinds: Vec<Kind>,
    pub title: Value,
    pub intro: Value,
}

#[derive(Clone, Debug)]
pub struct ServiceItem {
    pub record: HagaRecord,
    pub title_en: String,
    pub title_vi: String,
    pub price: f64,
    pub terms_en: Option<String>,
    pub terms_vi: Option<String>,
}

pub type ServiceGroup = HagaServiceGroup;

/// The day prices were read, as each language prints it.
#[derive(Clone, Debug)]
pub struct HagaRead {
    pub en: String,
    pub vi: String,
}

/// That day for a moment in milliseconds, in Ho Chi Minh City's calendar. Empty for a moment that is no date, where
/// TypeScript throws; the only caller passes the clock.
#[must_use]
pub fn haga_read_on(at_ms: f64) -> HagaRead {
    HagaRead {
        en: long_date(at_ms, Locale::En, Zone::Vietnam).unwrap_or_default(),
        vi: padded_date(at_ms, Zone::Vietnam).unwrap_or_default(),
    }
}

/// `HAGA.read`: the day of the import.
#[must_use]
pub fn default_read() -> HagaRead {
    HagaRead {
        en: HAGA_IMPORT_DAY_EN.to_owned(),
        vi: HAGA_IMPORT_DAY_VI.to_owned(),
    }
}

#[derive(Clone, Debug)]
pub struct HagaRecord {
    pub slug: String,
    pub url: String,
    /// `'used'` or `'service'`
    pub kind: &'static str,
    pub list_name: String,
    pub list_prices: Vec<f64>,
    pub vi: Option<HagaPage>,
    pub en: Option<HagaPage>,
}

#[derive(Clone, Debug)]
pub struct HagaRow {
    pub external_id: String,
    pub title: String,
    pub title_vi: String,
    pub description: String,
    pub description_vi: String,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub negotiable: bool,
    pub listing_type: String,
    pub condition: Option<String>,
    pub category_slug: String,
    pub subcategory_slug: String,
    pub city: String,
    pub district: String,
    pub location: String,
    pub search_text: String,
}

#[derive(Clone, Debug)]
pub struct HagaPlan {
    pub row: HagaRow,
    pub images: Vec<String>,
    pub source_url: String,
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub reason: &'static str,
    pub detail: String,
}

fn refuse(reason: &'static str, detail: impl Into<String>) -> Refusal {
    Refusal {
        reason,
        detail: detail.into(),
    }
}

// ─── patterns ────────────────────────────────────────────────────────────────────────────────────

/// Every pattern of this file is a constant, so none fails to compile; a test holds them to it.
fn regex(pattern: &str, flags: &str) -> Option<regress::Regex> {
    regress::Regex::with_flags(pattern, flags).ok()
}

type Pattern = LazyLock<Option<regress::Regex>>;

fn test(re: &Pattern, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(text).is_some())
}

/// The groups of the first match, `None` for a group that took no part.
fn captures<'a>(re: &Pattern, text: &'a str) -> Option<Vec<Option<&'a str>>> {
    let found = re.as_ref()?.find(text)?;
    Some(
        found
            .groups()
            .skip(1)
            .map(|g| g.map(|r| &text[r]))
            .collect(),
    )
}

fn group<'a>(found: &[Option<&'a str>], at: usize) -> Option<&'a str> {
    found.get(at).copied().flatten()
}

/// A line that names a way to reach HAGA outside eno.
static CONTACT_LINE: Pattern = LazyLock::new(|| {
    regex(
        r"(?<!\d)(?:\+?84|0)\d{1,3}[\s.]?\d{3,4}[\s.]?\d{3,4}(?!\d)|zalo|https?:|www\.|\.com\b|\.vn\b|\S+@\S+\.\w+|hotline|whatsapp|facebook|fanpage|messenger",
        "i",
    )
});
/// HAGA's closing marketing block.
static MARKETING_HEAD: Pattern = LazyLock::new(|| {
    regex(
        r"^(why (choose|customers).*haga|tại sao (lại )?chọn haga|vì sao chọn haga)",
        "i",
    )
});
/// HAGA's pointers to its own pages.
static POLICY_POINTER: Pattern = LazyLock::new(|| {
    regex(
        r"^(?:-\s*)?(?:xin vui lòng xem thêm chính sách|for more information,? please read warranty|xem thêm:|see also:)",
        "i",
    )
});
static HEADING_MARKS: Pattern = LazyLock::new(|| regex(r"^#+\s*", ""));
static NO_IMAGE: Pattern = LazyLock::new(|| regex("NoImage", "i"));

// ─── text ────────────────────────────────────────────────────────────────────────────────────────

/// `dong`: the full amount in đồng.
fn dong(n: f64, lang: Lang) -> String {
    let locale = if lang == Lang::Vi {
        MoneyLocale::Vi
    } else {
        MoneyLocale::En
    };
    format_money_full(n, "₫", locale)
}

/// HAGA's text for one language: its own lines, the marketing block and every contact line cut.
fn haga_text(intro: Option<&str>, description: Option<&str>) -> Vec<String> {
    let joined = format!("{}\n{}", intro.unwrap_or(""), description.unwrap_or(""));
    let mut lines: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for raw in joined.split('\n') {
        let line = trim(raw);
        if line.is_empty() {
            continue;
        }
        let marks = HEADING_MARKS.as_ref().and_then(|re| re.find(line));
        if test(&MARKETING_HEAD, &line[marks.map_or(0, |m| m.end())..]) {
            break;
        }
        if test(&CONTACT_LINE, line) || test(&POLICY_POINTER, line) {
            continue;
        }
        if seen.insert(line) {
            lines.push(line.to_owned());
        }
    }
    lines
}

/// A "- " item joins the line before it with one newline; every other line is its own paragraph.
fn join_body(lines: &[String]) -> String {
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            if !line.starts_with("- ") {
                out.push('\n');
            }
        }
        out.push_str(line);
    }
    out
}

/// Cuts whole lines from the end until the text fits, down to two lines.
fn fit(compose: impl Fn(&[String]) -> String, lines: &[String]) -> Option<String> {
    let mut len = lines.len();
    let mut text = compose(lines);
    while utf16_len(&text) > DESCRIPTION_MAX && len > 2 {
        len -= 1;
        text = compose(&lines[..len]);
    }
    (utf16_len(&text) <= DESCRIPTION_MAX).then_some(text)
}

/// One line of title: whitespace folded, a dangling separator at the end cut.
fn clean(title: &str) -> String {
    let words: Vec<&str> = title
        .split(js_compat::text::is_space)
        .filter(|w| !w.is_empty())
        .collect();
    let folded = words.join(" ");
    let cut = folded.trim_end_matches(['|', '–', '—', '-']);
    let text = if cut.len() < folded.len() {
        trim_end(cut)
    } else {
        cut
    };
    utf16_truncate(text, TITLE_MAX).to_string()
}

fn checked(texts: [&str; 4]) -> Result<(), Refusal> {
    assert_clean_texts(&texts.map(Some)).map_err(|blocked| {
        let reason = if blocked.code == PublishBlockCode::BannedWords {
            "bannedWords"
        } else {
            "contactInText"
        };
        // The message of the TypeScript error is its code.
        let code = blocked.code.as_str();
        refuse(reason, format!("{code}: {code}"))
    })
}

fn used_subcategory(en: &HagaPage) -> &'static str {
    let place = format!(
        "{} {}",
        en.crumbs.join(" "),
        en.title.as_deref().unwrap_or("")
    );
    let place = to_lower_case(&place);
    let any = |words: &[&str]| words.iter().any(|w| place.contains(w));
    if any(&["iphone", "ipad", "galaxy", "samsung"]) && !any(&["macbook", "laptop"]) {
        "phones-tablets"
    } else {
        "laptops-pcs"
    }
}

/// A used device's dated price block, the one part of its text the nightly sync moves.
#[must_use]
pub fn haga_used_price_block(price: f64, read: &HagaRead, lang: Lang) -> String {
    let amount = dong(price, lang);
    match lang {
        Lang::En => format!(
            "# Price\n- {amount}, as HAGA publishes it (read {}).",
            read.en
        ),
        Lang::Vi => format!(
            "# Giá\n- {amount}, theo giá HAGA công bố (cập nhật {}).",
            read.vi
        ),
    }
}

/// What HAGA calls a unit that is not plainly "used".
struct UnitState {
    en: &'static str,
    vi: &'static str,
    search: &'static str,
}

const ACTIVE_ONLINE: UnitState = UnitState {
    en: r#"HAGA sells this unit as "Active Online": activated, never used."#,
    vi: r#"HAGA bán máy này dạng "Active Online": máy đã kích hoạt, chưa qua sử dụng."#,
    search: "active online kích hoạt",
};
const REFURBISHED: UnitState = UnitState {
    en: "HAGA sells this unit as refurbished.",
    vi: "HAGA bán máy này dạng hàng tân trang (refurbished).",
    search: "refurbished tân trang",
};

static ACTIVE_ONLINE_WORDS: Pattern = LazyLock::new(|| regex(r"active[\s-]*online", ""));

fn title_of(page: Option<&HagaPage>) -> &str {
    page.and_then(|p| p.title.as_deref()).unwrap_or("")
}

fn unit_state(r: &HagaRecord) -> Option<&'static UnitState> {
    let place = format!(
        "{} {} {}",
        r.slug,
        title_of(r.en.as_ref()),
        title_of(r.vi.as_ref())
    );
    let place = to_lower_case(&place);
    if test(&ACTIVE_ONLINE_WORDS, &place) {
        Some(&ACTIVE_ONLINE)
    } else if place.contains("refurbish") || place.contains("tân trang") {
        Some(&REFURBISHED)
    } else {
        None
    }
}

/// Both pages, each with a title.
fn pages(r: &HagaRecord) -> Option<(&HagaPage, &str, &HagaPage, &str)> {
    let (vi, en) = (r.vi.as_ref()?, r.en.as_ref()?);
    let title_vi = vi.title.as_deref().filter(|t| !t.is_empty())?;
    let title_en = en.title.as_deref().filter(|t| !t.is_empty())?;
    Some((vi, title_vi, en, title_en))
}

/// `!vi.price || vi.price <= 0`
fn published(price: Option<f64>) -> Option<f64> {
    price.filter(|p| *p > 0.0)
}

fn price_text(price: Option<f64>) -> String {
    price.map_or_else(|| "null".to_owned(), number::to_string)
}

fn usable_image(image: Option<&str>) -> Option<&str> {
    image.filter(|i| !i.is_empty() && !test(&NO_IMAGE, i))
}

struct Money {
    currency: &'static str,
    price_unit: String,
}

fn money(category: &str, subcategory: Option<&str>, listing_type: &str) -> Money {
    let money = listing_money_for(MoneyInput {
        category_slug: category,
        subcategory_slug: subcategory,
        listing_type: Some(listing_type),
        price_basis: None,
        rental_period: None,
    });
    Money {
        currency: money.currency,
        price_unit: money.price_unit,
    }
}

fn search_text(parts: &[&str]) -> String {
    let parts: Vec<Option<&str>> = parts.iter().copied().map(Some).collect();
    build_search_text(&parts)
}

/// A used device as its listing, or why not. `read`: the day its price was read.
pub fn map_haga_used(r: &HagaRecord, read: &HagaRead) -> Result<HagaPlan, Refusal> {
    let Some((vi, vi_title, en, en_title)) = pages(r) else {
        return Err(refuse(
            "missingPage",
            "the Vietnamese or English page did not parse",
        ));
    };
    let Some(price) = published(vi.price) else {
        return Err(refuse("noPrice", "no published price"));
    };
    if en.price != Some(price) {
        let detail = format!(
            "vi {} ≠ en {}",
            number::to_string(price),
            price_text(en.price)
        );
        return Err(refuse("priceConflict", detail));
    }
    let Some(image) = usable_image(vi.image.as_deref()) else {
        return Err(refuse("noPhoto", "no product image"));
    };
    let title = clean(en_title);
    let title_vi = clean(vi_title);
    let en_lines = haga_text(en.intro.as_deref(), en.description.as_deref());
    let vi_lines = haga_text(vi.intro.as_deref(), vi.description.as_deref());
    let state = unit_state(r);
    let compose = |lines: &[String], lang: Lang| {
        let mut parts = vec![join_body(lines)];
        if let Some(state) = state {
            let sentence = if lang == Lang::En { state.en } else { state.vi };
            parts.push(sentence.to_owned());
        }
        parts.push(haga_used_price_block(price, read, lang));
        if lang == Lang::En {
            parts.push("The photo is the manufacturer's image of this model, not the unit itself: ask HAGA for photos of the device, its battery health and what comes with it.".to_owned());
            parts.push(format!("Sold by {HAGA_NAME} in {LOCATION}, Ho Chi Minh City. Message HAGA here on eno to check it is in stock, see it in the shop or arrange delivery."));
        } else {
            parts.push("Ảnh là ảnh mẫu của hãng cho dòng máy này, không phải ảnh chiếc máy thật: hãy nhắn HAGA để xem ảnh máy, tình trạng pin và phụ kiện đi kèm.".to_owned());
            parts.push(format!("Bán bởi {HAGA_NAME} tại {LOCATION}, TP.HCM. Nhắn tin cho HAGA ngay trên eno để hỏi còn hàng, xem máy tại cửa hàng hoặc giao tận nơi."));
        }
        parts.join("\n\n")
    };
    let description = fit(|lines| compose(lines, Lang::En), &en_lines);
    let description_vi = fit(|lines| compose(lines, Lang::Vi), &vi_lines);
    let (Some(description), Some(description_vi)) = (description, description_vi) else {
        return Err(refuse("descriptionTooLong", "over 5,000 characters"));
    };
    checked([&title, &title_vi, &description, &description_vi])?;
    let money = money("electronics", None, "sell");
    let mut search = vec![
        title.as_str(),
        title_vi.as_str(),
        LOCATION,
        DISTRICT,
        "Thao Dien",
        HAGA_NAME,
        "used cũ đã qua sử dụng second hand like new",
    ];
    search.extend(state.map(|s| s.search));
    let search_text = search_text(&search);
    let slug = r.slug.strip_suffix(".html").unwrap_or(&r.slug);
    Ok(HagaPlan {
        source_url: r.url.clone(),
        images: vec![image.to_owned()],
        row: HagaRow {
            external_id: format!("{HAGA_EXTERNAL_PREFIX}{slug}"),
            title,
            title_vi,
            description,
            description_vi,
            price,
            price_unit: money.price_unit,
            currency: money.currency.to_owned(),
            negotiable: false,
            listing_type: "sell".to_owned(),
            condition: Some("used".to_owned()),
            category_slug: "electronics".to_owned(),
            subcategory_slug: used_subcategory(en).to_owned(),
            city: city_name(CityKey::Hcmc).to_owned(),
            district: DISTRICT.to_owned(),
            location: LOCATION.to_owned(),
            search_text,
        },
    })
}

// ─── the repair services, grouped ────────────────────────────────────────────────────────────────

/// The device from HAGA's own breadcrumb, never the title.
fn service_device(r: &HagaRecord) -> Option<&'static str> {
    let crumbs =
        r.vi.as_ref()
            .map(|p| p.crumbs.join(" "))
            .unwrap_or_default();
    let c = to_lower_case(&crumbs);
    [
        ("macbook", "macbook"),
        ("samsung", "samsung"),
        ("iphone", "iphone"),
        ("ipad", "ipad"),
        ("apple watch", "watch"),
        ("laptop", "laptop"),
    ]
    .into_iter()
    .find(|(word, _)| c.contains(word))
    .map(|(_, device)| device)
}

/// In their order: the first that matches names the kind.
const KIND_WORDS: [(&str, Kind); 10] = [
    ("water|liquid|software|install", Kind::Care),
    ("camera", Kind::Camera),
    ("battery", Kind::Battery),
    ("keyboard|trackpad", Kind::Parts),
    (
        r"chip|\bic\b|mainboard|logic board|motherboard|face ?id|nand|baseband|wi-?fi|network",
        Kind::Board,
    ),
    (
        "housing|back glass|rear glass|back cover|casing|frame",
        Kind::Housing,
    ),
    (
        "screen|display|front glass|touch|lcd|oled|glass|bezel",
        Kind::Screen,
    ),
    (
        "speaker|micro|vibrat|taptic|button|sensor|earpiece|proximity|fan|hinge|sim",
        Kind::Parts,
    ),
    ("charg|port|lightning|usb|flex|cable", Kind::Charging),
    ("power|board|hard", Kind::Board),
];

static KINDS: LazyLock<Vec<(Option<regress::Regex>, Kind)>> = LazyLock::new(|| {
    KIND_WORDS
        .iter()
        .map(|(words, kind)| (regex(words, ""), *kind))
        .collect()
});

/// The kind of repair, from HAGA's English title.
fn service_kind(title_en: &str) -> Kind {
    let t = to_lower_case(title_en);
    KINDS
        .iter()
        .find(|(re, _)| re.as_ref().is_some_and(|re| re.find(&t).is_some()))
        .map_or(Kind::Parts, |(_, kind)| *kind)
}

static WARRANTY_FIRST: Pattern = LazyLock::new(|| {
    regex(
        r"^(\d+(?:\s*[–-]\s*\d+)?)[- ](month|week|day|year)s? warranty\b\s*(.*)$",
        "i",
    )
});
static NO_WARRANTY_EN: Pattern = LazyLock::new(|| regex(r"^no warranty\b", "i"));
static NO_WARRANTY_VI: Pattern = LazyLock::new(|| regex(r"^không bảo hành\b", "i"));
static WARRANTY_EN: Pattern = LazyLock::new(|| regex(r"^warranty\s*:?\s*(.+)$", "i"));
static WARRANTY_VI: Pattern = LazyLock::new(|| regex(r"^bảo hành\s*:?\s*(.+)$", "i"));
static TIME_EN: Pattern = LazyLock::new(|| regex(r"^estimated? time\s*:\s*(.+)$", "i"));
static TIME_VI: Pattern = LazyLock::new(|| regex(r"^thời gian[^:]*:\s*(.+)$", "i"));
static MONTHS: Pattern = LazyLock::new(|| regex(r"(\d)\s*(months?|tháng)", "i"));
static NONE_WORD: Pattern = LazyLock::new(|| regex(r"^(no|none|không)$", "i"));

/// `.replace(/(\d)\s*(months?|tháng)/i, '$1 $2')`
fn space_months(s: &str) -> String {
    let found = MONTHS.as_ref().and_then(|re| re.find(s));
    let parts = found.and_then(|m| Some((m.range(), m.group(1)?, m.group(2)?)));
    match parts {
        Some((whole, digit, unit)) => format!(
            "{}{} {}{}",
            &s[..whole.start],
            &s[digit],
            &s[unit],
            &s[whole.end..]
        ),
        None => s.to_owned(),
    }
}

/// The warranty and the time of one repair, from HAGA's intro.
fn item_terms(intro: Option<&str>, lang: Lang) -> Option<String> {
    let en = lang == Lang::En;
    let (mut warranty, mut time): (Option<String>, Option<String>) = (None, None);
    for raw in intro.unwrap_or("").split('\n') {
        let l = trim(raw);
        if warranty.is_none() {
            if en && let Some(n) = captures(&WARRANTY_FIRST, l) {
                let count = group(&n, 0).unwrap_or("");
                let unit = to_lower_case(group(&n, 1).unwrap_or(""));
                let s = if count == "1" { "" } else { "s" };
                let rest = group(&n, 2).filter(|r| !r.is_empty());
                let rest = rest.map(|r| format!(" {r}")).unwrap_or_default();
                warranty = Some(format!("{count} {unit}{s}{rest}"));
                continue;
            }
            let none = if en { &NO_WARRANTY_EN } else { &NO_WARRANTY_VI };
            if test(none, l) {
                warranty = Some(if en { "no" } else { "không" }.to_owned());
                continue;
            }
            let w = captures(if en { &WARRANTY_EN } else { &WARRANTY_VI }, l);
            warranty = w
                .and_then(|w| group(&w, 0).map(|w| space_months(trim(w))))
                .filter(|w| !w.is_empty());
        }
        if time.is_none() {
            let t = captures(if en { &TIME_EN } else { &TIME_VI }, l);
            time = t
                .and_then(|t| group(&t, 0).map(|t| trim(t).to_owned()))
                .filter(|t| !t.is_empty());
        }
    }
    let warranty = warranty.map(|w| {
        if test(&NONE_WORD, &w) {
            if en {
                "no warranty"
            } else {
                "không bảo hành"
            }
            .to_owned()
        } else {
            format!("{} {w}", if en { "warranty" } else { "bảo hành" })
        }
    });
    let parts: Vec<String> = warranty.into_iter().chain(time).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

static IPHONE: Pattern = LazyLock::new(|| {
    regex(
        r"(?:iphone|\bip)\s*(\d{1,2}|x[rs]?)\b(\s*(?:pro\s*max|pro|plus|max|mini|e)\b)?",
        "",
    )
});

/// Where an iPhone model sits in the table; `None` for anything else.
fn iphone_rank(title: &str) -> Option<f64> {
    let lower = to_lower_case(title);
    let m = captures(&IPHONE, &lower)?;
    let model = group(&m, 0)?;
    let generation = match model {
        "x" => 10.0,
        "xr" => 10.1,
        "xs" => 10.2,
        _ => number::from_text(model),
    };
    let variant: String = group(&m, 1)
        .unwrap_or("")
        .chars()
        .filter(|c| !js_compat::text::is_space(*c))
        .collect();
    let extra = match variant.as_str() {
        "e" => 0.005,
        "mini" => 0.01,
        "plus" => 0.02,
        "pro" => 0.03,
        "max" | "promax" => 0.04,
        _ => 0.0,
    };
    Some(generation + extra)
}

/// Every service grouped, with the records that could not be placed and why, as `(slug, reason)`.
#[must_use]
#[allow(clippy::type_complexity)]
pub fn group_haga_services(
    rs: &[HagaRecord],
) -> (
    Vec<(&'static ServiceGroup, Vec<ServiceItem>)>,
    Vec<(String, String)>,
) {
    let groups = service_groups();
    let mut by_group: Vec<Vec<ServiceItem>> = groups.iter().map(|_| Vec::new()).collect();
    let mut refused: Vec<(String, String)> = Vec::new();
    for r in rs.iter().filter(|r| r.kind == "service") {
        let mut no = |reason: String| refused.push((r.slug.clone(), reason));
        let Some((vi, vi_title, en, en_title)) = pages(r) else {
            no("missingPage".to_owned());
            continue;
        };
        let Some(price) = published(vi.price) else {
            no("noPrice".to_owned());
            continue;
        };
        if en.price != Some(price) {
            no(format!(
                "priceConflict vi {} ≠ en {}",
                number::to_string(price),
                price_text(en.price)
            ));
            continue;
        }
        let Some(device) = service_device(r) else {
            no("noDevice".to_owned());
            continue;
        };
        let kind = service_kind(en_title);
        let found = groups
            .iter()
            .position(|g| g.device.as_str() == Some(device) && g.kinds.contains(&kind));
        let Some(list) = found.and_then(|at| by_group.get_mut(at)) else {
            no(format!("noGroup {device}/{}", kind.as_str()));
            continue;
        };
        let item = ServiceItem {
            record: r.clone(),
            title_en: clean(en_title),
            title_vi: clean(vi_title),
            price,
            terms_en: item_terms(en.intro.as_deref(), Lang::En),
            terms_vi: item_terms(vi.intro.as_deref(), Lang::Vi),
        };
        // HAGA lists some repairs twice: one line each in the table.
        let lower = to_lower_case(&item.title_vi);
        let dupe = list
            .iter()
            .find(|x| x.price == item.price && to_lower_case(&x.title_vi) == lower);
        if let Some(dupe) = dupe {
            no(format!("duplicate of {}", dupe.record.slug));
            continue;
        }
        list.push(item);
    }
    let order = LocaleOrder::new(Collation::Default);
    let compare = |a: &str, b: &str| {
        order
            .as_ref()
            .map_or_else(|| compare_utf16(a, b), |o| o.compare(a, b))
    };
    let groups = groups
        .iter()
        .zip(by_group)
        .filter(|(_, items)| !items.is_empty())
        .map(|(group, items)| {
            let mut ranked: Vec<(f64, ServiceItem)> = items
                .into_iter()
                .map(|i| (iphone_rank(&i.title_en).unwrap_or(f64::INFINITY), i))
                .collect();
            ranked.sort_by(|(ra, a), (rb, b)| {
                ra.total_cmp(rb)
                    .then_with(|| compare(&a.title_en, &b.title_en))
                    .then_with(|| a.price.partial_cmp(&b.price).unwrap_or(Ordering::Equal))
            });
            (group, ranked.into_iter().map(|(_, i)| i).collect())
        })
        .collect();
    (groups, refused)
}

/// A repair group's dated sentence, which the nightly sync reads the group's last price day from.
fn service_read_line(read: &HagaRead, lang: Lang) -> String {
    match lang {
        Lang::En => format!(
            "Prices as HAGA publishes them (read {}). HAGA checks the device first, free, and confirms the price before any work.",
            read.en
        ),
        Lang::Vi => format!(
            "Giá theo bảng giá HAGA công bố (cập nhật {}). HAGA kiểm tra máy miễn phí và báo giá trước khi sửa.",
            read.vi
        ),
    }
}

/// `title.en` or `intro.vi` of a group.
fn text_of(value: &Value, lang: Lang) -> &str {
    let key = if lang == Lang::En { "en" } else { "vi" };
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn table_line(i: &ServiceItem, lang: Lang) -> String {
    let (title, terms) = match lang {
        Lang::En => (&i.title_en, &i.terms_en),
        Lang::Vi => (&i.title_vi, &i.terms_vi),
    };
    let terms = terms.as_deref().filter(|t| !t.is_empty());
    let terms = terms.map(|t| format!(" ({t})")).unwrap_or_default();
    format!("- {title}: {}{terms}", dong(i.price, lang))
}

/// The prose before the table, on purpose. Never trimmed: over the limit the group is held.
fn table_text(
    g: &ServiceGroup,
    items: &[ServiceItem],
    read: &HagaRead,
    lang: Lang,
) -> Option<String> {
    let (contact, head) = match lang {
        Lang::En => (
            format!(
                "{HAGA_NAME}, {LOCATION}, Ho Chi Minh City: English-speaking staff, pickup and delivery in the city. Message HAGA here on eno with your model to book a repair."
            ),
            "# Prices by model\n",
        ),
        Lang::Vi => (
            format!(
                "{HAGA_NAME}, {LOCATION}, TP.HCM: nhân viên nói tiếng Anh, nhận và giao máy tận nơi trong thành phố. Nhắn tin cho HAGA ngay trên eno, kèm đời máy, để đặt lịch sửa."
            ),
            "# Giá theo từng đời máy\n",
        ),
    };
    let lines: Vec<String> = items.iter().map(|i| table_line(i, lang)).collect();
    let text = [
        text_of(&g.intro, lang).to_owned(),
        service_read_line(read, lang),
        contact,
        format!("{head}{}", lines.join("\n")),
    ]
    .join("\n\n");
    (utf16_len(&text) <= DESCRIPTION_MAX).then_some(text)
}

/// One grouped service listing. `read`: the day its prices were read.
pub fn map_haga_service_group(
    g: &ServiceGroup,
    items: &[ServiceItem],
    read: &HagaRead,
) -> Result<HagaPlan, Refusal> {
    let Some(price) = items.iter().map(|i| i.price).reduce(f64::min) else {
        return Err(refuse("empty", g.key.clone()));
    };
    let description = table_text(g, items, read, Lang::En);
    let description_vi = table_text(g, items, read, Lang::Vi);
    let (Some(description), Some(description_vi)) = (description, description_vi) else {
        let detail = format!("{}: over 5,000 characters", g.key);
        return Err(refuse("descriptionTooLong", detail));
    };
    let title = clean(text_of(&g.title, Lang::En));
    let title_vi = clean(text_of(&g.title, Lang::Vi));
    checked([&title, &title_vi, &description, &description_vi])?;
    // The group's own HAGA images, distinct, at most four, in table order.
    let mut seen = HashSet::new();
    let images: Vec<String> = items
        .iter()
        .filter_map(|i| usable_image(i.record.vi.as_ref()?.image.as_deref()))
        .filter(|image| seen.insert(*image))
        .take(4)
        .map(str::to_owned)
        .collect();
    if images.is_empty() {
        return Err(refuse("noPhoto", g.key.clone()));
    }
    let money = money("services", Some("repair"), "service");
    let mut search = vec![
        title.as_str(),
        title_vi.as_str(),
        LOCATION,
        DISTRICT,
        "Thao Dien",
        HAGA_NAME,
        "repair sửa chữa thay",
    ];
    search.extend(items.iter().map(|i| i.title_en.as_str()));
    search.extend(items.iter().map(|i| i.title_vi.as_str()));
    let search_text = search_text(&search);
    Ok(HagaPlan {
        // HAGA's repair list, where these prices were read.
        source_url: format!("{HAGA_SITE}/dich-vu-sua-chua/"),
        images,
        row: HagaRow {
            external_id: format!("{HAGA_EXTERNAL_PREFIX}service-{}", g.key),
            title,
            title_vi,
            description,
            description_vi,
            price,
            price_unit: money.price_unit,
            currency: money.currency.to_owned(),
            negotiable: false,
            listing_type: "service".to_owned(),
            condition: None,
            category_slug: "services".to_owned(),
            subcategory_slug: "repair".to_owned(),
            city: city_name(CityKey::Hcmc).to_owned(),
            district: DISTRICT.to_owned(),
            location: LOCATION.to_owned(),
            search_text,
        },
    })
}

const MODEL_WORDS: &str = "oem|original|genuine|full|front|back|rear|main|screen|display|lcd|oled|panel|glass|touch|battery|keyboard|trackpad|fan|housing|casing|c-side|camera|charging|port|power|ic|chip|board|speaker|vibration|taptic|button|sensor|face ?id|ssd|hdd|water|cleaning|software|repair|replacement|bezel";

/// A title that opens with the repair names no model.
static OPENS_WITH_REPAIR: Pattern = LazyLock::new(|| regex(&format!(r"^(?:{MODEL_WORDS})\b"), "i"));
static MODEL_END: Pattern = LazyLock::new(|| regex(&format!(r"\s(?:apple|{MODEL_WORDS})\b"), "i"));

/// A repair's model: the words before the repair; `None` when nothing precedes it.
fn service_model(title_en: &str) -> Option<String> {
    let t = clean(title_en);
    if test(&OPENS_WITH_REPAIR, &t) {
        return None;
    }
    let cut = MODEL_END.as_ref()?.find(&t)?.start();
    let m = trim(&t[..cut]);
    (utf16_len(m) >= 3).then(|| m.to_owned())
}

/// A repair group as listings: one while its table fits, else split into parts by model range, in table order. Part 1
/// keeps the group's own key. `min_parts`: never fewer than the group already has.
pub fn map_haga_service_parts(
    group: &HagaServiceGroup,
    items: &[ServiceItem],
    read: &HagaRead,
    min_parts: f64,
) -> Result<Vec<HagaServicePart>, Refusal> {
    let whole = map_haga_service_group(group, items, read);
    let fits = match &whole {
        Ok(plan) if min_parts <= 1.0 => {
            return Ok(vec![HagaServicePart {
                part: 1.0,
                of: 1.0,
                key: group.key.clone(),
                title: group.title.clone(),
                items: items.to_vec(),
                plan: plan.clone(),
            }]);
        }
        Ok(_) => true,
        Err(refusal) if refusal.reason != "descriptionTooLong" => return Err(refusal.clone()),
        Err(_) => false,
    };
    let ok = |chunk: &[ServiceItem]| map_haga_service_group(group, chunk, read).is_ok();
    // Greedy, in table order: each part takes as many lines as fit.
    let mut chunks: Vec<Vec<ServiceItem>> = Vec::new();
    for item in if fits { &[][..] } else { items } {
        if let Some(last) = chunks.last_mut() {
            last.push(item.clone());
            if ok(last) {
                continue;
            }
            last.pop();
        }
        if !ok(std::slice::from_ref(item)) {
            let detail = format!("{}: one line does not fit", group.key);
            return Err(refuse("descriptionTooLong", detail));
        }
        chunks.push(vec![item.clone()]);
    }
    if fits {
        chunks.push(items.to_vec());
    }
    // Evened out, one part more until it fits. Should none fit, the greedy parts stand.
    let len = items.len();
    let even_of = |n: usize| -> Vec<Vec<ServiceItem>> {
        let (size, extra) = (len / n, len % n);
        (0..n)
            .map(|i| {
                let from = i * size + i.min(extra);
                items[from..from + size + usize::from(i < extra)].to_vec()
            })
            .collect()
    };
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let first = (chunks.len() as f64).max(min_parts).min(len as f64) as usize;
    for n in first.max(1)..=len {
        let even = even_of(n);
        if even.iter().all(|c| ok(c)) {
            chunks = even;
            break;
        }
    }
    let of = chunks.len();
    let mut parts = Vec::with_capacity(of);
    for (i, chunk) in chunks.into_iter().enumerate() {
        let part = i + 1;
        let key = if part == 1 {
            group.key.clone()
        } else {
            format!("{}-{part}", group.key)
        };
        let model = |item: Option<&ServiceItem>| item.and_then(|x| service_model(&x.title_en));
        let range = model(chunk.first())
            .zip(model(chunk.last()))
            .map(|(a, b)| if a == b { a } else { format!("{a} – {b}") });
        let (en, vi) = (
            text_of(&group.title, Lang::En),
            text_of(&group.title, Lang::Vi),
        );
        let named = range
            .map(|range| (format!("{en} ({range})"), format!("{vi} ({range})")))
            .filter(|(en, vi)| utf16_len(en) <= TITLE_MAX && utf16_len(vi) <= TITLE_MAX);
        let (en, vi) = named.unwrap_or_else(|| {
            (
                format!("{en} (part {part} of {of})"),
                format!("{vi} (phần {part}/{of})"),
            )
        });
        let title = json!({ "en": en, "vi": vi });
        let titled = HagaServiceGroup {
            key: key.clone(),
            title: title.clone(),
            ..group.clone()
        };
        let plan = map_haga_service_group(&titled, &chunk, read)?;
        #[allow(clippy::cast_precision_loss)]
        parts.push(HagaServicePart {
            part: part as f64,
            of: of as f64,
            key,
            title,
            items: chunk,
            plan,
        });
    }
    Ok(parts)
}

/// Why the storefront may not take these listings, or `None`: it must be HAGA's own, eno-held, official.
#[must_use]
pub fn haga_seller_refusal(s: Option<&HagaSeller>) -> Option<String> {
    let h = HAGA_HANDLE;
    let Some(seller) = s else {
        return Some(format!(
            "no /{h} storefront — register it first (scripts/register-partner-seller.mjs {h} --apply)"
        ));
    };
    if seller.owner_id.as_deref().is_none_or(str::is_empty) {
        return Some(format!("/{h} has no owner account"));
    }
    let ours = format!("support+{h}@eno.vn");
    if seller.owner_email.as_deref() != Some(ours.as_str()) {
        let owner = seller.owner_email.as_deref().unwrap_or("?");
        return Some(format!("/{h} is owned by {owner}, not eno's {ours}"));
    }
    if !seller.official_partner {
        return Some(format!(
            "/{h} is not an official partner — scripts/set-official-partner.mjs {h} --apply"
        ));
    }
    None
}

#[cfg(test)]
#[path = "haga_partner_tests.rs"]
mod tests;

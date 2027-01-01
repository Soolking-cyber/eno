//! `src/app/api/ai/concierge/route.ts`; unit `area:ai#1`, note `area-ai-1.md`.
//!
//! The shopping chat of "AI mode": what the buyer wants (one model call, else keywords and two price patterns), then listings from
//! Vertex AI Search or from the live table, which relaxes rung by rung until something is there.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Ordering,
    sync::{Arc, LazyLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::{Ai, CallOpts, GenRequest},
    gemini::GeminiClients,
    translate::{BatchOpts, Translator},
};
use eno_base::{
    electronics_specs::extract_specs,
    fold::fold,
    gemini_model::{GEMINI_MODEL, quick_thinking},
    guides_registry::Lang,
    i18n_placeholders::safe_template,
    languages::{is_language, language_name},
    search_match::WORD_BOUNDARY,
    taxonomy::{TAXONOMY, is_postable_category},
};
use eno_core::{
    brand::match_brand,
    cx::Cx,
    edition_scope::{EditionScope, ListingScope, RequestMemo},
    vertex_search::{SearchFilters, Vertex, VertexCfg, vertex_configured},
};
use eno_db::{Db, DbTime, Window};
use eno_guard::{Json, bare_500, error_text, exports};
use eno_listings::serialize::{LISTING_FROM, ListingRow, RAIL_COLUMNS, serialize_listing};
use eno_trust::ai_guard::ai_guard;
use js_compat::{
    text::{to_lower_case, trim, trim_start, utf16_len, utf16_slice, utf16_truncate},
    value::truthy,
};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use tokio::sync::{OnceCell, oneshot};

use super::ai_rephrase::{Door, finished, json_body, profile_id, string_or_empty};

const PATH: &str = "/api/ai/concierge";
/// Per turn and for the whole transcript, in UTF-16 units: the history is the client's own.
const TURN_MAX: usize = 1000;
const TRANSCRIPT_MAX: isize = 4000;
/// The spec keys that are a number somebody typed. Only these drive the spec rungs and the Vertex bypass.
const NUMERIC_SPECS: [&str; 8] = [
    "ram",
    "storage",
    "caseSize",
    "screenSize",
    "laptopSize",
    "refreshRate",
    "wattage",
    "capacity",
];
/// A slow translator never holds the reply.
const TRANSLATE_WAIT: Duration = Duration::from_secs(4);

/// Folded English and Vietnamese fillers, and the price words that `sort` holds.
const STOP: [&str; 49] = [
    "under",
    "over",
    "near",
    "around",
    "below",
    "above",
    "about",
    "less",
    "than",
    "cheap",
    "good",
    "best",
    "find",
    "want",
    "need",
    "looking",
    "please",
    "the",
    "for",
    "with",
    "and",
    "any",
    "some",
    "that",
    "this",
    "million",
    "thousand",
    "budget",
    "price",
    "show",
    "something",
    "cheapest",
    "expensive",
    "most",
    "lowest",
    "highest",
    "priciest",
    "premium",
    "luxury",
    "affordable",
    "dearest",
    "top",
    "duoi",
    "tren",
    "quanh",
    "khoang",
    "trieu",
    "nghin",
    "ngan",
];

const CHAT_EN: &str = r#"Hey! I'm eno AI — tell me what you're hunting for and I'll dig it up. Try "a Honda scooter under 15M in Da Nang", "a Huawei watch", or "a room near Thao Dien"."#;
const CHAT_VI: &str = r#"Chào bạn! Mình là eno AI — cứ nói bạn đang tìm gì là mình lo. Ví dụ: "xe máy Honda dưới 15 triệu ở Đà Nẵng", "đồng hồ Huawei", hay "phòng cho thuê gần Thảo Điền"."#;
const RELAXED_EN: &str = r#"No exact match for "{q}" right now — here are the closest ones live:"#;
const RELAXED_VI: &str = r#"Chưa có đúng "{q}" — đây là những món gần nhất đang bán:"#;
const GOOD_EN: &str = "Here are some good matches:";
const GOOD_VI: &str = "Đây là vài lựa chọn phù hợp:";
const NONE_EN: &str = r#"Nothing matching "{q}" is live right now — new listings land all the time, so try different wording or check back soon."#;
const NONE_VI: &str = r#"Hiện chưa có "{q}" nào đang bán — tin mới lên liên tục, bạn thử mô tả khác hoặc quay lại sau nhé."#;

/// Every subcategory slug of the postable categories, once each, in the taxonomy's order.
static SUBCATS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut all: Vec<&'static str> = Vec::new();
    let postable = TAXONOMY
        .iter()
        .filter(|c| is_postable_category(Some(&c.slug)));
    for sub in postable.flat_map(|c| &c.subcategories) {
        if !all.contains(&sub.slug.as_str()) {
            all.push(&sub.slug);
        }
    }
    all
});

struct Patterns {
    chat: regress::Regex,
    cheap: regress::Regex,
    dear: regress::Regex,
    cap: regress::Regex,
    min: regress::Regex,
}

const UNITS: &str = "(t[yỷ]|b|tri[eệ]u|tr|million|mil|m|ngh[ìi]n|ng[aà]n|ng|k)?";

/// The patterns are fixed and a test compiles them, so they are always there.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let re = |p: &str| {
        regress::Regex::with_flags(p, "i")
            .inspect_err(|error| tracing::error!(%error, "[ai/concierge] a pattern cannot be read"))
            .ok()
    };
    let price = |words: &str| re(&format!(r"(?:{words})\s*([\d.,]+)\s*{UNITS}"));
    Some(Patterns {
        chat: re(
            r"^(hi+|hey+|hello+|yo|sup|good (morning|afternoon|evening)|how are you\??|who are you\??|what can you do\??|help|thanks?( you)?( so much)?|thank you|ok(ay)?|xin ch[aà]o|ch[aà]o( b[aạ]n)?|c[aả]m [ơo]n( b[aạ]n)?( nhi[eề]u)?|b[aạ]n l[aà] ai\??)[.!?\s]*$",
        )?,
        cheap: re(r"\b(cheap|cheapest|lowest|budget|affordable|least expensive)\b")?,
        dear: re(r"\b(most expensive|expensive|priciest|highest|premium|luxury|dearest)\b")?,
        cap: price("under|below|less than|max(?:imum)?|up to|within|d[ưu][ơờớoò]?i|<=?")?,
        min: price("over|above|more than|at least|from|tr[eê]n|>=?")?,
    })
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    PriceAsc,
    PriceDesc,
}

#[derive(Debug, PartialEq)]
struct Msg {
    user: bool,
    content: String,
}

/// What the buyer's last message asks for. A turn that is only talk has nothing but `chat` and, from the model, `reply`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Understood {
    chat: bool,
    reply: Option<String>,
    query: String,
    /// The word as said; the catalogue resolves it.
    brand: Option<String>,
    sort: Option<Sort>,
    min_price: Option<f64>,
    max_price: Option<f64>,
    category: Option<String>,
    subcategory: Option<String>,
}

/// The first six words worth searching for.
fn keywords(query: &str) -> Vec<String> {
    let worth =
        |t: &&str| utf16_len(t) >= 3 && !t.bytes().all(|b| b.is_ascii_digit()) && !STOP.contains(t);
    let folded = fold(query);
    let words = folded.split(' ').filter(worth).take(6);
    words.map(str::to_owned).collect()
}

/// VND from a number and its unit: "5tr" is 5,000,000, "500k" 500,000, "1 ty" 1,000,000,000.
fn to_vnd(number: f64, unit: &str) -> f64 {
    let unit = to_lower_case(unit);
    let starts = |heads: &[&str]| heads.iter().any(|h| unit.starts_with(h));
    let times = if starts(&["ty", "tỷ", "b"]) {
        1e9
    } else if starts(&["tri", "tr", "m", "mil"]) {
        1e6
    } else if starts(&["ng", "k"]) {
        1e3
    } else {
        1.0
    };
    (number * times).round()
}

/// `number` is digits, dots and commas. With a unit the first comma is a decimal point; without one, dots and commas are thousands.
fn amount(number: &str, unit: Option<&str>) -> Option<f64> {
    let Some(unit) = unit.filter(|u| !u.is_empty()) else {
        let digits: String = number.chars().filter(char::is_ascii_digit).collect();
        return digits.parse::<f64>().ok().filter(|n| n.is_finite());
    };
    // `parseFloat`: the longest start that is a number.
    let number = number.replacen(',', ".", 1);
    let mut dot = false;
    let end = number
        .find(|c: char| {
            let second = c == '.' && dot;
            dot |= c == '.';
            second || !(c.is_ascii_digit() || c == '.')
        })
        .unwrap_or(number.len());
    let read = number[..end].parse::<f64>().ok();
    read.filter(|n| n.is_finite()).map(|n| to_vnd(n, unit))
}

/// The keyword reading: what the route knows without a model.
fn heuristic_understand(text: &str) -> Understood {
    let Some(p) = PATTERNS.as_ref() else {
        return Understood::default();
    };
    // `regress` takes the long s, the Kelvin sign and the dotless i for `s`, `k` and `i`; JavaScript without `u` does not. No pattern
    // asks for them, so a character that nothing matches stands in for them.
    let safe = |t: &str| t.replace(['\u{17f}', '\u{212a}', '\u{131}'], "\u{fffd}");
    if p.chat.find(&safe(trim(text))).is_some() {
        return Understood {
            chat: true,
            ..Understood::default()
        };
    }
    let seen = safe(text);
    let sort = if p.cheap.find(&seen).is_some() {
        Some(Sort::PriceAsc)
    } else if p.dear.find(&seen).is_some() {
        Some(Sort::PriceDesc)
    } else {
        None
    };
    let price = |pattern: &regress::Regex| {
        let found = pattern.find(&seen)?;
        let unit = found.group(2).map(|r| &seen[r]);
        amount(&seen[found.group(1)?], unit)
    };
    let mut query = keywords(text).join(" ");
    if query.is_empty() {
        query = utf16_truncate(trim(text), 160);
    }
    Understood {
        query,
        sort,
        min_price: price(&p.min),
        max_price: price(&p.cap),
        ..Understood::default()
    }
}

/// The model's JSON as the search it asks for. `None` where the route throws, and then the keyword reading stands.
fn read_understood(text: &str, fallback: &Understood, cats: &[String]) -> Option<Understood> {
    let mut text = trim(text);
    if text
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("```json"))
    {
        text = trim_start(&text[7..]);
    }
    let text = text.strip_suffix("```").unwrap_or(text);
    let j = js_compat::json::parse(text).ok()?;
    if j.is_null() {
        return None;
    }
    let said = |key: &str| j.get(key).and_then(Value::as_str);
    let filled = |key: &str, max: usize| {
        let text = said(key).map(trim).filter(|t| !t.is_empty());
        text.map(|t| utf16_truncate(t, max))
    };
    let reply = filled("reply", 500);
    if said("intent") == Some("chat") {
        return Some(Understood {
            chat: true,
            reply,
            ..Understood::default()
        });
    }
    let mut query = utf16_truncate(trim(&string_or_empty(j.get("query"))?), 160);
    if query.is_empty() {
        query.clone_from(&fallback.query);
    }
    let number = |key: &str| {
        let n = j.get(key).and_then(Value::as_f64).filter(|n| *n > 0.0);
        n.map(f64::round)
    };
    Some(Understood {
        chat: false,
        reply,
        query,
        brand: filled("brand", 40),
        sort: match said("sort") {
            Some("price_asc") => Some(Sort::PriceAsc),
            Some("price_desc") => Some(Sort::PriceDesc),
            _ => None,
        },
        max_price: number("maxPriceVnd").or(fallback.max_price),
        min_price: number("minPriceVnd").or(fallback.min_price),
        category: said("categorySlug")
            .filter(|s| cats.iter().any(|c| c == s))
            .map(str::to_owned),
        subcategory: said("subcategorySlug")
            .filter(|s| SUBCATS.contains(s))
            .map(str::to_owned),
    })
}

/// The last eight turns, keeping the end.
fn transcript(messages: &[Msg]) -> String {
    let from = messages.len().saturating_sub(8);
    let line = |m: &Msg| {
        let who = if m.user { "Buyer" } else { "Assistant" };
        format!("{who}: {}", m.content)
    };
    let lines: Vec<String> = messages[from..].iter().map(line).collect();
    utf16_slice(&lines.join("\n"), -TRANSCRIPT_MAX, None)
}

/// Byte for byte the template of the route.
fn prompt(reply_in: &str, cats: &[String], transcript: &str) -> String {
    let categories = cats.join(", ");
    let subcategories = SUBCATS.join(", ");
    format!(
        r#"You are "eno AI", the friendly shopping assistant of eno.vn — Vietnam's marketplace for the international community. A buyer is chatting with you. Decide what their LAST message needs and answer in {reply_in}.

intent:
- "chat" — greeting, small talk, thanks, questions about you or the site, or anything that is NOT a product request. Write a warm, short reply (1-2 sentences, at most 1 emoji). If they seem lost, give ONE concrete example of what they can ask.
- "search" — they want to find something (including follow-ups like "cheaper", "the red one", "what about a watch"). Write a SHORT natural lead-in reply (under 12 words, e.g. "Here's what I found for a Huawei watch —"), and extract:
  - query: ONE concise standalone product query, resolving references from the conversation. A NEW topic replaces the old. No filler/price words.
  - brand: the brand name if one is mentioned or implied (e.g. "huawei"), else null.
  - sort: "price_asc" (cheapest/lowest) | "price_desc" (most expensive/priciest) | null.
  - maxPriceVnd / minPriceVnd: budget in VND ("5 trieu"/"5tr"/"5 million"=5000000, "500k"=500000, "1 ty"=1000000000); "under/duoi X"→max, "over/tren X"→min, else null.
  - categorySlug: the single best match from [{categories}], or null. This is only a HINT — when unsure use null.
  - subcategorySlug: the single best match from [{subcategories}], or null. THIS IS THE ONE THAT
    MATTERS FOR DEVICES. "cheap iphone" means the PHONE (phones-tablets), not the 1,239 iPhone cases
    that also mention iPhone; "case for iphone" means phone-cases. If they name a device, pick the
    device's subcategory; if they name an accessory, pick the accessory's. When unsure use null.

Return ONLY JSON: {{"intent":"chat"|"search","reply":"...","query":"...","brand":"..."|null,"sort":"price_asc"|"price_desc"|null,"maxPriceVnd":number|null,"minPriceVnd":number|null,"categorySlug":"..."|null,"subcategorySlug":"..."|null}}

Conversation:
{transcript}"#
    )
}

fn request_of(prompt: String) -> GenRequest {
    let (thinking, most) = quick_thinking(GEMINI_MODEL, 220);
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.4));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), json!(most));
    config.insert("responseMimeType".into(), "application/json".into());
    GenRequest {
        model: GEMINI_MODEL.to_owned(),
        contents: Value::String(prompt),
        config,
    }
}

/// What the database is asked for, besides the words.
#[derive(Debug, Default)]
struct Filters {
    min_price: Option<f64>,
    max_price: Option<f64>,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    sort: Option<Sort>,
    /// Numeric specs of the query, in the order they were found.
    specs: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Clause {
    /// The word at a word start of `searchText`.
    Word(String),
    /// `attributes` holds this spec.
    Spec(&'static str, String),
    /// One of these words.
    AnyWord(Vec<String>),
}

/// One query of the ladder, on top of what every rung asks.
#[derive(Debug, PartialEq)]
struct Rung {
    subcategory: bool,
    category: bool,
    all: Vec<Clause>,
    any: Vec<String>,
    exact: bool,
}

/// `(\d+)(gb|tb|mm|hz|w|mah|inch)`, the whole token: the number in the spec's unit (TB as GB).
fn fused(token: &str) -> Option<f64> {
    let split = token.find(|c: char| !c.is_ascii_digit())?;
    let (digits, unit) = token.split_at(split);
    let unit = unit.to_ascii_lowercase();
    let known = ["gb", "tb", "mm", "hz", "w", "mah", "inch"].contains(&unit.as_str());
    let n: f64 = digits.parse().ok().filter(|_| known)?;
    Some(if unit == "tb" { n * 1024.0 } else { n })
}

fn is_size_unit(token: &str) -> bool {
    matches!(
        token,
        "gb" | "tb" | "mm" | "hz" | "w" | "mah" | "inch" | "inches"
    )
}

/// The word that the spec filter already asks for: its unit, or its name.
fn is_redundant_unit(token: &str, specs: &[(&str, String)]) -> bool {
    let carried = |unit_of: bool| {
        specs.iter().any(|(key, _)| {
            let words: &[&str] = match (*key, unit_of) {
                ("ram" | "storage", true) => &["gb", "tb"],
                ("caseSize", _) => &["mm"],
                ("screenSize" | "laptopSize", _) => &["inch", "inches"],
                ("refreshRate", _) => &["hz"],
                ("wattage", _) => &["w"],
                ("capacity", _) => &["mah"],
                ("ram", false) => &["ram"],
                ("storage", false) => &[
                    "ssd", "hdd", "rom", "storage", "bo", "bộ", "nho", "nhớ", "trong", "dung",
                    "luong", "lượng",
                ],
                _ => &[],
            };
            words.contains(&token)
        })
    };
    (is_size_unit(token) && carried(true)) || carried(false)
}

fn strip_spec_words(words: Vec<String>, specs: &[(&str, String)]) -> Vec<String> {
    if specs.is_empty() {
        return words;
    }
    // The capacity of this token is one that was read from the query.
    let carried =
        |token: &str| fused(token).is_some_and(|n| specs.iter().any(|(_, v)| v.parse() == Ok(n)));
    let kept = |i: usize, t: &String| {
        let next = words.get(i + 1).map_or("", String::as_str);
        let number_before_unit = t.bytes().all(|b| b.is_ascii_digit())
            && is_size_unit(next)
            && carried(&format!("{t}{next}"));
        !is_redundant_unit(t, specs) && !carried(t) && !number_before_unit
    };
    let kept = words.iter().enumerate().filter(|(i, t)| kept(*i, t));
    kept.map(|(_, t)| t.clone()).collect()
}

/// The ladder. The brand and the budget are what the buyer said and stay on every rung; the category is a guess and goes first, then
/// the words from the end. Only the full set of words, with the specs asked for, is an exact answer.
fn build_rungs(query: &str, f: &Filters) -> Vec<Rung> {
    let in_brand = |t: &String| f.brand.as_ref().is_some_and(|b| b.contains(t.as_str()));
    let mut tokens = strip_spec_words(keywords(query), &f.specs);
    tokens.retain(|t| !in_brand(t));
    let sub = f.subcategory.is_some();
    let cat = f.category.is_some();
    let words =
        |n: usize| -> Vec<Clause> { tokens.iter().take(n).cloned().map(Clause::Word).collect() };
    let spec: Vec<Clause> = f
        .specs
        .iter()
        .map(|(k, v)| Clause::Spec(k, v.clone()))
        .collect();
    // The same asks as literal title text: the token that gave each value, never any token for any spec.
    let spec_text: Vec<Clause> = f
        .specs
        .iter()
        .filter_map(|(_, value)| {
            let gave = |t: &String| fused(t).is_some_and(|n| value.parse() == Ok(n));
            let found: Vec<String> = keywords(query).into_iter().filter(gave).collect();
            (!found.is_empty()).then_some(Clause::AnyWord(found))
        })
        .collect();
    let rung = |subcategory: bool, category: bool, all: Vec<Clause>, exact: bool| Rung {
        subcategory: subcategory && sub,
        category: category && cat,
        all,
        any: Vec::new(),
        exact,
    };
    // Once a spec was asked for, a rung without it is no exact answer.
    let exact_text = spec.is_empty();
    let n = tokens.len();
    let mut rungs = Vec::new();
    let both = |a: Vec<Clause>, b: &[Clause]| [a, b.to_vec()].concat();
    if !spec.is_empty() && n > 0 && sub {
        rungs.push(rung(true, false, both(words(n), &spec), true));
    }
    if !spec.is_empty() && n > 0 {
        rungs.push(rung(false, false, both(words(n), &spec), true));
    }
    let spec_only = (!spec.is_empty() && sub).then(|| rung(true, false, spec.clone(), n == 0));
    let literal = if spec_text.is_empty() {
        Vec::new()
    } else {
        vec![
            rung(true, false, both(words(n), &spec_text), false),
            rung(false, false, both(words(n), &spec_text), false),
        ]
    };
    if n > 0 {
        rungs.extend(literal);
        rungs.extend(spec_only);
    } else {
        rungs.extend(spec_only);
        rungs.extend(literal);
    }
    if n > 0 && sub {
        rungs.push(rung(true, false, words(n), exact_text));
    }
    if sub && n == 0 {
        rungs.push(rung(true, false, Vec::new(), exact_text));
    }
    if n > 0 && cat {
        rungs.push(rung(false, true, words(n), exact_text));
    }
    if n > 0 {
        rungs.push(rung(false, false, words(n), exact_text));
    }
    for n in (1..n).rev() {
        rungs.push(rung(false, false, words(n), false));
    }
    if f.brand.is_some() {
        rungs.push(rung(false, true, Vec::new(), n == 0 && exact_text));
    }
    if n > 1 {
        rungs.push(Rung {
            any: tokens.clone(),
            ..rung(false, false, Vec::new(), false)
        });
    }
    if rungs.is_empty() {
        rungs.push(rung(false, true, Vec::new(), exact_text));
    }
    rungs
}

/// The text of a failure whose answer is Next's bare 500.
#[derive(Debug)]
struct Thrown(String);

fn thrown(error: impl std::fmt::Debug) -> Thrown {
    Thrown(format!("{error:?}"))
}

/// What a turn asks of the rest of the service; the tests stand in for it.
trait World: Sync {
    type Row: Send + Sync;

    /// `getGemini()`
    fn ai(&self) -> Option<&Ai>;
    fn vertex_configured(&self) -> bool;
    /// A strict daily limit that everybody shares.
    fn budget(&self, name: &'static str, limit: i32) -> impl Future<Output = bool> + Send;
    /// Every category slug, as stored.
    fn categories(&self) -> impl Future<Output = Result<Vec<String>, Thrown>> + Send;
    /// `matchBrand(raw, 1)`
    fn brand(&self, raw: &str) -> impl Future<Output = Result<Option<String>, Thrown>> + Send;
    /// `conciergeSearch`: the summary and the ids.
    fn vertex(
        &self,
        query: &str,
        filters: &SearchFilters,
    ) -> impl Future<Output = Result<Option<(String, Vec<String>)>, Thrown>> + Send;
    /// The rows of these ids that are live and may be shown, in any order.
    fn found(&self, ids: &[String]) -> impl Future<Output = Result<Vec<Self::Row>, Thrown>> + Send;
    fn rung(
        &self,
        rung: &Rung,
        filters: &Filters,
        take: u32,
    ) -> impl Future<Output = Result<Vec<Self::Row>, Thrown>> + Send;
    fn id(row: &Self::Row) -> &str;
    fn price(row: &Self::Row) -> f64;
    /// `serializeListing`
    fn show(&self, row: &Self::Row) -> Result<Value, Thrown>;
    /// The English text in `target`, or itself when the translator fails or takes too long.
    fn translate(
        &self,
        text: String,
        target: &str,
        skip_write: bool,
    ) -> impl Future<Output = String> + Send;
}

/// The reader's language: `vi` and `en` are written here, the others are translated on the way out.
struct Reader {
    vietnamese: bool,
    ui: String,
}

impl Reader {
    /// A fixed reply. `{q}` is filled in after the translation, so the translator never sees the buyer's words.
    async fn canned(&self, world: &impl World, en: &str, vi: &str, q: Option<&str>) -> String {
        let fill = |t: &str| match q {
            Some(q) => t.replace("{q}", q),
            None => t.to_owned(),
        };
        match self.ui.as_str() {
            "vi" => fill(vi),
            "en" => fill(en),
            other => {
                let out = world.translate(en.to_owned(), other, false).await;
                let out = if out.is_empty() { en } else { &out };
                fill(&safe_template(Some(out), en))
            }
        }
    }

    /// A search provider's own answer, in English. Nothing that quotes a buyer is written to the shared cache.
    async fn localize(&self, world: &impl World, text: String) -> String {
        if text.is_empty() || self.ui == "en" {
            return text;
        }
        let out = world.translate(text.clone(), &self.ui, true).await;
        if out.is_empty() { text } else { out }
    }
}

/// `body.messages`: the turns worth keeping, the last twelve, each cut. `None` where the route throws.
fn messages_of(value: Option<&Value>) -> Option<Vec<Msg>> {
    let items = match value {
        Some(Value::Array(items)) => items.as_slice(),
        other if !truthy(other) => &[],
        _ => return None,
    };
    let turn = |m: &Value| {
        let user = match m.get("role").and_then(Value::as_str) {
            Some("user") => true,
            Some("assistant") => false,
            _ => return None,
        };
        let content = m.get("content").and_then(Value::as_str)?;
        Some(Msg {
            user,
            content: utf16_truncate(content, TURN_MAX),
        })
    };
    let mut turns: Vec<Msg> = items.iter().filter_map(turn).collect();
    turns.drain(..turns.len().saturating_sub(12));
    Some(turns)
}

async fn understand(
    world: &impl World,
    last: &str,
    messages: &[Msg],
    cats: &[String],
    reply_in: &str,
    use_ai: bool,
) -> Understood {
    let fallback = heuristic_understand(last);
    // Talk costs nothing. `ai: false` is the person's "Not now" to Google AI: nothing leaves.
    if fallback.chat || !use_ai {
        return fallback;
    }
    let Some(ai) = world.ai() else {
        return fallback;
    };
    if !world.budget("ai-concierge-gemini", 5000).await {
        return fallback;
    }
    let request = request_of(prompt(reply_in, cats, &transcript(messages)));
    let read = match ai.generate_content(&request, &CallOpts::default()).await {
        Ok(out) => read_understood(&out.text, &fallback, cats)
            .ok_or_else(|| "an answer that cannot be read".to_owned()),
        Err(error) => Err(format!("{error:?}")),
    };
    read.unwrap_or_else(|error| {
        tracing::error!(error, "[ai/concierge] understand");
        fallback
    })
}

/// The ladder's rows: the first rung that has any, and whether it was a relaxed one.
async fn fallback_search<W: World>(
    world: &W,
    query: &str,
    take: u32,
    filters: &Filters,
) -> Result<(Vec<W::Row>, bool), Thrown> {
    for rung in build_rungs(query, filters) {
        let rows = world.rung(&rung, filters, take).await?;
        if !rows.is_empty() {
            return Ok((rows, !rung.exact));
        }
    }
    Ok((Vec::new(), false))
}

/// One turn after the gate: the answer of the route, or `None` for its 400.
/// What a turn needs of its body.
struct Asked {
    reader: Reader,
    reply_in: &'static str,
    use_ai: bool,
    messages: Vec<Msg>,
}

fn asked(body: &Value) -> Result<Asked, Thrown> {
    if body.is_null() {
        return Err(Thrown("the body is null".to_owned()));
    }
    let said = body.get("lang");
    let vietnamese = said.and_then(Value::as_str) == Some("vi");
    let lang = if vietnamese { "vi" } else { "en" };
    let language = said.and_then(is_language);
    let ui = match (language, said.and_then(Value::as_str)) {
        (Some(_), Some(code)) => code,
        _ => lang,
    };
    Ok(Asked {
        reader: Reader {
            vietnamese,
            ui: ui.to_owned(),
        },
        reply_in: match language {
            Some(language) => language_name(language),
            None if vietnamese => "Vietnamese",
            None => "English",
        },
        // Only the literal `false` switches the models off.
        use_ai: body.get("ai") != Some(&Value::Bool(false)),
        messages: messages_of(body.get("messages"))
            .ok_or_else(|| Thrown("messages is no list".to_owned()))?,
    })
}

async fn turn<W: World>(world: &W, asked: Asked) -> Result<Option<Value>, Thrown> {
    let Asked {
        reader,
        reply_in,
        use_ai,
        messages,
    } = asked;
    let vietnamese = reader.vietnamese;
    let Some(last) = messages.iter().rev().find(|m| m.user) else {
        return Ok(None);
    };

    let mut cats = world.categories().await?;
    cats.retain(|slug| is_postable_category(Some(slug)));
    let u = understand(world, &last.content, &messages, &cats, reply_in, use_ai).await;

    if u.chat {
        // The model's reply is in the reader's language already.
        let reply = match u.reply {
            Some(reply) => reply,
            None => reader.canned(world, CHAT_EN, CHAT_VI, None).await,
        };
        return Ok(Some(
            json!({ "reply": reply, "listings": [], "source": "chat" }),
        ));
    }

    let mut brand = None;
    if let Some(said) = &u.brand {
        brand = world.brand(said).await?.filter(|b| !b.is_empty());
    }
    if brand.is_none()
        && let Some(first) = keywords(&u.query).first()
    {
        brand = world.brand(first).await?.filter(|b| !b.is_empty());
    }

    // A wider set when sorting or filtering by price, then eight of it.
    let priced = |p: Option<f64>| p.is_some_and(|p| p != 0.0);
    let take = if u.sort.is_some() || priced(u.min_price) || priced(u.max_price) {
        24
    } else {
        8
    };

    let specs: Vec<(&'static str, String)> = match &u.subcategory {
        Some(sub) => extract_specs(Some(sub), &u.query)
            .into_iter()
            .map(|(key, value)| (key.as_str(), value))
            .filter(|(key, _)| NUMERIC_SPECS.contains(key))
            .collect(),
        None => Vec::new(),
    };

    // ⛔ Neither a price sort nor a spec goes to Vertex: it cannot order by price or filter on attributes.
    let mut vertex = None;
    if use_ai
        && world.vertex_configured()
        && u.sort.is_none()
        && specs.is_empty()
        && world.budget("ai-concierge-vertex", 20000).await
    {
        let filters = SearchFilters {
            category_slug: u.category.clone(),
            min_price_vnd: u.min_price,
            max_price_vnd: u.max_price,
            take: Some(take),
            lang: if vietnamese { Lang::Vi } else { Lang::En },
        };
        let found = world.vertex(&u.query, &filters).await;
        let found = found.unwrap_or_else(|Thrown(error)| {
            tracing::error!(error, "[ai/concierge] vertex");
            None
        });
        vertex = found.filter(|(_, ids)| !ids.is_empty());
    }

    // What the index says is checked against the live table, in the index's order.
    let rows: Vec<W::Row>;
    let mut answer = String::new();
    let mut from_vertex = false;
    let mut shown = Vec::new();
    let mut found = Vec::new();
    if let Some((summary, ids)) = vertex {
        found = world.found(&ids).await?;
        shown = ids
            .iter()
            .filter_map(|id| found.iter().position(|r| W::id(r) == id))
            .collect();
        if !shown.is_empty() {
            from_vertex = true;
            answer = summary;
        }
    }
    let mut relaxed = false;
    let mut picked: Vec<&W::Row> = shown.iter().map(|&i| &found[i]).collect();
    if !from_vertex {
        let filters = Filters {
            min_price: u.min_price,
            max_price: u.max_price,
            category: u.category.clone(),
            subcategory: u.subcategory.clone(),
            brand: brand.clone(),
            sort: u.sort,
            specs,
        };
        (rows, relaxed) = fallback_search(world, &u.query, take, &filters).await?;
        picked = rows.iter().collect();
    }

    // Vertex cannot be asked to order by price; the database's rows are in order already.
    if let Some(sort) = u.sort {
        picked.sort_by(|a, b| {
            let (a, b) = match sort {
                Sort::PriceAsc => (a, b),
                Sort::PriceDesc => (b, a),
            };
            W::price(a)
                .partial_cmp(&W::price(b))
                .unwrap_or(Ordering::Equal)
        });
    }
    picked.truncate(8);
    let listings = picked
        .iter()
        .map(|row| world.show(row))
        .collect::<Result<Vec<_>, _>>()?;

    let reply = if !listings.is_empty() {
        if relaxed {
            let q = Some(u.query.as_str());
            reader.canned(world, RELAXED_EN, RELAXED_VI, q).await
        } else if !answer.is_empty() {
            reader.localize(world, answer).await
        } else if let Some(lead) = u.reply {
            lead
        } else {
            reader.canned(world, GOOD_EN, GOOD_VI, None).await
        }
    } else {
        // Name what was searched, so the buyer knows it was understood.
        let mut what: Vec<String> = brand.iter().cloned().collect();
        let mut words = keywords(&u.query);
        words.retain(|t| !brand.as_ref().is_some_and(|b| b.contains(t.as_str())));
        what.append(&mut words);
        let mut what = what.join(" ");
        if what.is_empty() {
            what.clone_from(&u.query);
        }
        reader.canned(world, NONE_EN, NONE_VI, Some(&what)).await
    };
    let source = if from_vertex { "vertex" } else { "fallback" };
    Ok(Some(
        json!({ "reply": reply, "listings": listings, "source": source }),
    ))
}

async fn answer(
    world: &impl World,
    gate: impl Future<Output = Result<(), Box<Response>>>,
    request: Request,
) -> Response {
    if let Err(refused) = gate.await {
        return *refused;
    }
    let done = match json_body(request, asked).await {
        Ok(Ok(asked)) => turn(world, asked).await,
        Ok(Err(thrown)) => Err(thrown),
        Err(refused) => return *refused,
    };
    match done {
        Ok(Some(reply)) => Json(reply).into_response(),
        Ok(None) => error_text(axum::http::StatusCode::BAD_REQUEST, "bad_request"),
        Err(Thrown(error)) => {
            tracing::error!(error, "[ai/concierge]");
            bare_500()
        }
    }
}

fn push_like(q: &mut QueryBuilder<Postgres>, column: &str, pattern: String) {
    q.push(column).push(" LIKE ").push_bind(pattern);
}

/// The word at the start of `searchText` or after a boundary. `%` and `_` stay wildcards, as Prisma leaves them.
fn push_word(q: &mut QueryBuilder<Postgres>, word: &str) {
    q.push("(");
    push_like(q, r#"l."searchText""#, format!("{word}%"));
    for boundary in WORD_BOUNDARY {
        q.push(" OR ");
        push_like(q, r#"l."searchText""#, format!("%{boundary}{word}%"));
    }
    q.push(")");
}

fn push_any_word(q: &mut QueryBuilder<Postgres>, words: &[String]) {
    q.push("(");
    for (i, word) in words.iter().enumerate() {
        if i > 0 {
            q.push(" OR ");
        }
        push_word(q, word);
    }
    q.push(")");
}

/// Live listings of this edition, no teacher.
fn push_live(q: &mut QueryBuilder<Postgres>, scope: &ListingScope) {
    q.push("l.verified = true AND l.status = 'active'");
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.r#in {
            q.push(r#" AND l."sellerId" = ANY("#)
                .push_bind(ids.clone())
                .push(")");
        }
        if let Some(ids) = &seller.not_in {
            q.push(r#" AND l."sellerId" <> ALL("#)
                .push_bind(ids.clone())
                .push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        q.push(r#" AND l."categoryId" <> "#)
            .push_bind(category.clone());
    }
}

/// Without the photo of a shop's owner: the include of the route asks for the account type alone, and the service's login may not read more.
fn select() -> QueryBuilder<Postgres> {
    QueryBuilder::new(format!("SELECT {RAIL_COLUMNS} FROM {LISTING_FROM} WHERE "))
}

async fn rung_rows(
    db: &Db,
    scope: &ListingScope,
    rung: &Rung,
    f: &Filters,
    take: u32,
) -> Result<Vec<ListingRow>, eno_db::DbError> {
    let mut q = select();
    push_live(&mut q, scope);
    // A bound of 0 is no bound.
    if let Some(min) = f.min_price.filter(|p| *p != 0.0) {
        q.push(" AND l.price >= ").push_bind(min);
    }
    if let Some(max) = f.max_price.filter(|p| *p != 0.0) {
        q.push(" AND l.price <= ").push_bind(max);
    }
    if let Some(brand) = &f.brand {
        q.push(r#" AND l."brandSlug" = "#).push_bind(brand.clone());
    }
    if let Some(sub) = f.subcategory.as_ref().filter(|_| rung.subcategory) {
        q.push(r#" AND l."subcategorySlug" = "#)
            .push_bind(sub.clone());
    }
    if let Some(category) = f.category.as_ref().filter(|_| rung.category) {
        q.push(" AND c.slug = ").push_bind(category.clone());
    }
    for clause in &rung.all {
        q.push(" AND ");
        match clause {
            Clause::Word(word) => push_word(&mut q, word),
            Clause::Spec(key, value) => {
                let held = format!("%\"{key}\":\"{value}\"%");
                push_like(&mut q, "l.attributes", held);
            }
            Clause::AnyWord(words) => push_any_word(&mut q, words),
        }
    }
    if !rung.any.is_empty() {
        q.push(" AND ");
        push_any_word(&mut q, &rung.any);
    }
    // ⛔ A price sort is the database's, over everything that matches.
    q.push(match f.sort {
        Some(Sort::PriceDesc) => " ORDER BY l.price DESC, l.id DESC LIMIT ",
        Some(Sort::PriceAsc) => " ORDER BY l.price ASC, l.id DESC LIMIT ",
        None => r#" ORDER BY l."rankScore" DESC, l.id DESC LIMIT "#,
    });
    q.push_bind(i64::from(take));
    Ok(q.build_query_as().fetch_all(db).await?)
}

async fn rows_of_ids(
    db: &Db,
    scope: &ListingScope,
    ids: &[String],
) -> Result<Vec<ListingRow>, eno_db::DbError> {
    let mut q = select();
    push_live(&mut q, scope);
    q.push(" AND l.id = ANY(").push_bind(ids.to_vec()).push(")");
    Ok(q.build_query_as().fetch_all(db).await?)
}

/// What the route keeps for the life of the process.
struct Kept {
    door: Door,
    edition: EditionScope,
    translator: Translator,
}

/// The real [`World`] of one request.
struct Site {
    cx: Cx,
    kept: Arc<Kept>,
    scope: OnceCell<ListingScope>,
}

impl Site {
    async fn scope(&self) -> Result<&ListingScope, Thrown> {
        let read = async {
            self.kept
                .edition
                .scoped_listing(Some(&RequestMemo::new()), false)
                .await
                .map_err(thrown)
        };
        self.scope.get_or_try_init(|| read).await
    }
}

impl World for Site {
    type Row = ListingRow;

    fn ai(&self) -> Option<&Ai> {
        self.kept.door.ai()
    }

    fn vertex_configured(&self) -> bool {
        vertex_configured(&VertexCfg::new(&self.cx.config))
    }

    async fn budget(&self, name: &'static str, limit: i32) -> bool {
        let counted = self
            .cx
            .db
            .rate_limit_strict(name, "global", limit, Window::days(1));
        counted.await.success
    }

    async fn categories(&self) -> Result<Vec<String>, Thrown> {
        sqlx::query_scalar::<_, String>(r#"SELECT slug FROM "Category""#)
            .fetch_all(&self.cx.db)
            .await
            .map_err(thrown)
    }

    async fn brand(&self, raw: &str) -> Result<Option<String>, Thrown> {
        match_brand(&self.cx.db, raw, 1).await.map_err(thrown)
    }

    async fn vertex(
        &self,
        query: &str,
        filters: &SearchFilters,
    ) -> Result<Option<(String, Vec<String>)>, Thrown> {
        Vertex::of(&self.cx)
            .concierge_search(query, filters)
            .await
            .map_err(thrown)
    }

    async fn found(&self, ids: &[String]) -> Result<Vec<ListingRow>, Thrown> {
        let scope = self.scope().await?;
        rows_of_ids(&self.cx.db, scope, ids).await.map_err(thrown)
    }

    async fn rung(
        &self,
        rung: &Rung,
        filters: &Filters,
        take: u32,
    ) -> Result<Vec<ListingRow>, Thrown> {
        let scope = self.scope().await?;
        rung_rows(&self.cx.db, scope, rung, filters, take)
            .await
            .map_err(thrown)
    }

    fn id(row: &ListingRow) -> &str {
        &row.id
    }

    fn price(row: &ListingRow) -> f64 {
        row.price
    }

    fn show(&self, row: &ListingRow) -> Result<Value, Thrown> {
        shown(row, DbTime::now())
    }

    async fn translate(&self, text: String, target: &str, skip_write: bool) -> String {
        let translator = self.kept.translator.clone();
        let (send, wait) = oneshot::channel();
        let (texts, target) = (vec![text.clone()], target.to_owned());
        // ⚠️ Not cancelled when the reader stops waiting: the line still reaches the cache.
        let work = async move {
            let opts = BatchOpts {
                skip_write,
                source: Some("concierge"),
                ..BatchOpts::default()
            };
            let out = translator
                .translate_batch(&texts, &target, opts, None)
                .await;
            let _ = send.send(out);
        };
        let limit = Duration::from_secs(60);
        self.cx
            .db
            .spawn_tracked("concierge translation", limit, work);
        match tokio::time::timeout(TRANSLATE_WAIT, wait).await {
            Ok(Ok(Ok(out))) => out.into_iter().next().unwrap_or(text),
            _ => text,
        }
    }
}

fn shown(row: &ListingRow, now: DbTime) -> Result<Value, Thrown> {
    let listing = serialize_listing(row, now).map_err(thrown)?;
    serde_json::to_value(listing).map_err(thrown)
}

/// All three are the process's; [`Cx`] has no place for them. `edition` comes from the real environment and not from `Config`, which
/// drops empty values: an empty `HIDDEN_DESK_OWNER_EMAILS` refuses, it does not fall back to the desk lists. `translator` is the one
/// the other routes use, so that all of them know when Azure or Gemini is benched; it asks Vertex or nobody (`getGeminiVertex`).
pub fn routes(
    edition: EditionScope,
    clients: Arc<GeminiClients>,
    translator: Translator,
) -> Router<Cx> {
    let kept = Arc::new(Kept {
        door: Door::new(clients),
        edition,
        translator,
    });
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = kept.door.caller(&cx, &request);
        let site = Site {
            cx,
            kept: kept.clone(),
            scope: OnceCell::new(),
        };
        // It goes past the shared daily ceilings: it has two breakers of its own and degrades instead of refusing.
        let gate = async {
            let me = profile_id(caller.as_ref()).await;
            ai_guard(&site.cx.db, me.as_deref(), "concierge", 10, true).await
        };
        let response = answer(&site, gate, request).await;
        finished(caller.as_ref(), response)
    };
    Router::new().route(PATH, exports().post(post).done())
}

#[cfg(test)]
#[path = "ai_concierge_tests.rs"]
mod tests;

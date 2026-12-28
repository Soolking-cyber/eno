//! `src/lib/secondhand-shop-rules.ts`; unit `shared:lib#49`, note `shared-lib-49.md`.
//!
//! Each partner shop's own "is it still for sale?" rules. A rule is called only for an HTTP 200 and answers unknown whenever its page is not
//! the product it expects. The caller caps the page and runs these off the async threads.

use js_compat::number::{from_text, round};
use js_compat::text::{nfc, trim, utf16_len, utf16_slice, utf16_truncate};
use js_compat::value::{to_number, to_text, truthy};
use regress::Regex;
use serde_json::{Map, Value};

use crate::secondhand_page::{
    Availability, PageRead, Verdict, available, cleaned, compiled, decode_entities, field, find,
    find_i, group, input_value, name_of, norm_url, offer_facts, pattern, product_nodes, same_page,
    tail, text_or_empty, unavailable, unknown, vnd_amount, vnd_text,
};

/// Where the TypeScript throws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleError(pub &'static str);

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for RuleError {}

type Rule = fn(&PageRead) -> Result<Verdict, RuleError>;
type FollowUp = fn(&PageRead, &PageRead) -> Result<Verdict, RuleError>;

/// The shops whose pages need their own reading (`SHOP_PAGE_RULES`); every other shop gets the generic reader.
pub fn shop_page_rule(domain: &str) -> Option<Rule> {
    let rule: Rule = match domain {
        "minhtuanmobile.com" => minhtuan,
        "mayanh24h.com" => mayanh24h,
        "24hstore.vn" => h24,
        "bachlongstore.vn" => bachlong,
        "laptoptrunghau.com" => laptoptrunghau,
        "dienthoaigiakho.vn" => dienthoaigiakho,
        "didongviet.vn" => didongviet,
        _ => return None,
    };
    Some(rule)
}

/// A rule's second look, for the shops whose rules can hand back a `follow_up` URL (`SHOP_FOLLOW_UPS`).
pub fn shop_follow_up(domain: &str) -> Option<FollowUp> {
    let follow: FollowUp = match domain {
        "dienthoaigiakho.vn" => dienthoaigiakho_data,
        _ => return None,
    };
    Some(follow)
}

fn gone(reason: &str, name: Option<String>) -> Result<Verdict, RuleError> {
    Ok(unavailable(reason, name.as_deref()))
}

fn on_sale(reason: &str, price: Option<f64>, name: Option<String>) -> Result<Verdict, RuleError> {
    Ok(available(reason, price, name.as_deref(), None))
}

fn unsure(reason: &str) -> Result<Verdict, RuleError> {
    Ok(unknown(reason))
}

/// `a.price` as a condition: there and not 0.
fn some_price(p: Option<f64>) -> Option<f64> {
    p.filter(|p| *p != 0.0 && !p.is_nan())
}

pattern!(
    MT_FORM,
    r#"<form\b[^>]*\bclass\s*=\s*["']pdinfo_faddcart product-detail-wrapper-item\b[^"']*["'][^>]*>"#,
    "i"
);
pattern!(MT_STOPSELL, r"\bprodetail__price--stopsell\b", "i");
pattern!(
    MT_BUTTON,
    r#"<button\b[^>]*\bclass\s*=\s*["'][^"']*\bbtn-pdetail-muangay\b[^>]*>"#,
    "i"
);
pattern!(DISABLED, r"\bdisabled\b", "i");
pattern!(
    MT_MODAL,
    r#"<div\b[^>]*\bclass\s*=\s*["']prodetail-faction prodetail-faction--modal\b"#,
    "i"
);
pattern!(
    MT_ADD_TO_CART,
    r#"<div\b[^>]*\bclass\s*=\s*["']prodetail-faction prodetail-faction--addtocart\b(?![^"']*modal-redirect)"#,
    "i"
);
pattern!(
    MT_CURRENT,
    r#"var\s+prodetail_current\s*=\s*(["'])([^"']+)\1"#,
    ""
);
pattern!(
    MT_STATUS,
    r#"(?:^|[\s,{])status\s*:\s*(["'])([^"']*)\1"#,
    ""
);

/// `s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')`.
fn escape_pattern(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Minh Tuấn Mobile: the desktop main form decides.
fn minhtuan(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    if !same_page(read) {
        return unsure("redirected");
    }
    let nodes = product_nodes(html);
    let Some(node) = nodes.first() else {
        return unsure("no-product-node");
    };
    let Some(start) = find_i(&MT_FORM, html) else {
        return unsure("main-block-missing");
    };
    let after = html.get(start.end()..).unwrap_or_default();
    let Some(length) = after.find("product-detail-right-sticky") else {
        return unsure("main-block-missing");
    };
    let end = start.end() + length;
    if utf16_len(html.get(start.start()..end).unwrap_or_default()) > 60_000 {
        return unsure("main-block-missing");
    }
    let b = after.get(..length).unwrap_or_default();
    let name = name_of(Some(node))?;
    if find_i(&MT_STOPSELL, b).is_some() {
        return gone("shop-sold", name);
    }
    let button = find_i(&MT_BUTTON, b).and_then(|m| b.get(m.range()));
    let enabled = button.is_some_and(|tag| find_i(&DISABLED, tag).is_none());
    if find_i(&MT_MODAL, b).is_some() && !enabled {
        return gone("buy-disabled", name);
    }
    let add_to_cart = find_i(&MT_ADD_TO_CART, b).is_some();
    let facts = offer_facts(node)?;
    if facts.availability == Availability::Out {
        return if add_to_cart && enabled {
            unsure("signals-disagree")
        } else {
            gone("jsonld-out-of-stock", name)
        };
    }
    if add_to_cart
        && enabled
        && facts.availability == Availability::In
        && some_price(facts.price).is_some()
    {
        // The server-selected variant's `proprice` status ('1' = in stock), where the page carries it.
        let current = find(&MT_CURRENT, html).and_then(|m| group(&m, 2, html));
        let body = match current {
            Some(cur) => {
                let source = format!(
                    r#"proprice\.set\(\s*(["']){}\1\s*,\s*\{{([\s\S]*?)\}}\s*\)\s*;"#,
                    escape_pattern(cur)
                );
                let re = Regex::new(&source)
                    .map_err(|_| RuleError("the variant pattern does not compile"))?;
                re.find(html).and_then(|m| group(&m, 2, html))
            }
            None => None,
        };
        let status = body
            .filter(|b| !b.is_empty())
            .and_then(|b| find(&MT_STATUS, b).and_then(|m| group(&m, 2, b)));
        if status.is_some_and(|s| s != "1") {
            return unsure("signals-disagree");
        }
        return on_sale("buy-control", facts.one_price, name);
    }
    unsure("no-clear-state")
}

pattern!(
    MA_NOT_FOUND,
    r"<title>\s*(?:Trang bạn yêu cầu không tồn tại!|không tìm thấy sản phẩm nào!)\s*<\/title>",
    "i"
);
pattern!(MA_BLOCK, r#"<div id=["']product["']>"#, "");
pattern!(
    MA_INFO,
    r"window\.info\s*=\s*(\{[\s\S]*?\})\s*;\s*window\.products\s*=",
    ""
);
pattern!(
    MA_PID,
    r#"<input type=["']hidden["'] name=["']product_id["'] value=["'](\d+)["']"#,
    ""
);
pattern!(
    MA_LABEL,
    r"Tình trạng:\s*<span[^>]*>\s*([^<]+?)\s*<\/span>",
    ""
);

/// Máy Ảnh 24h: the `window.info` blob and the main product's "Tình trạng" label must agree.
fn mayanh24h(read: &PageRead) -> Result<Verdict, RuleError> {
    let h = nfc(&read.html);
    let h = h.as_str();
    if find_i(&MA_NOT_FOUND, h).is_some() {
        return gone("shop-not-found", None);
    }
    let (Some(d), Some(m)) = (find(&MA_BLOCK, h), find(&MA_INFO, h)) else {
        return unsure("not-a-product-page");
    };
    let Ok(info) = js_compat::json::parse(group(&m, 1, h).unwrap_or_default()) else {
        return unsure("info-unparsable");
    };
    let block = h.get(d.start()..).unwrap_or_default();
    let near = utf16_slice(block, 0, Some(600));
    let pid = find(&MA_PID, &near).and_then(|m| group(&m, 1, &near));
    let bare = |u: &str| {
        let n = norm_url(u);
        n.strip_suffix(".html").map(str::to_owned).unwrap_or(n)
    };
    if pid != Some(to_text(info.get("id")).as_str())
        || bare(&text_or_empty(info.get("href"))) != bare(&read.url)
        || !same_page(read)
    {
        return unsure("identity-mismatch");
    }
    let label = find(&MA_LABEL, block)
        .and_then(|m| group(&m, 1, block))
        .map(trim);
    let status = to_text(info.get("stock_status_id"));
    let name = cleaned(&text_or_empty(info.get("name")))?;
    match (label, status.as_str()) {
        (Some("Hết hàng"), "3") => gone("shop-sold", name),
        (Some("Đặt hàng"), "2") => gone("shop-preorder", name),
        (Some("Còn hàng"), "1") => {
            let special = vnd_amount(info.get("org_special"));
            let regular = vnd_amount(info.get("org_price"));
            if special > 0.0 {
                return on_sale("stock-label", Some(round(special)), name);
            }
            // A special price there but unreadable: on sale, and the regular price is never written in its place.
            let written = match info.get("org_special") {
                None | Some(Value::Null) => false,
                Some(Value::String(s)) => !s.is_empty(),
                Some(_) => true,
            };
            if written && special != 0.0 {
                return on_sale("stock-label", None, name);
            }
            // `no-price` (which retires) only on a price read as zero.
            if regular.is_nan() {
                return unsure("price-unreadable");
            }
            if regular > 0.0 {
                on_sale("stock-label", Some(round(regular)), name)
            } else {
                gone("no-price", name)
            }
        }
        _ => unsure("stock-label-unclear"),
    }
}

pattern!(
    H24_HOME,
    r"^https?:\/\/(?:www\.)?24hstore\.vn\/?(?:[?#].*)?$",
    "i"
);
pattern!(H24_PRODUCT_URL, r"-p(\d+)(?:[/?#]|$)", "");
pattern!(
    H24_CANONICAL,
    r#"<link\b[^>]*\brel\s*=\s*["']canonical["'][^>]*\bhref\s*=\s*["']([^"']+)["']"#,
    "i"
);
pattern!(H24_CANONICAL_ID, r"-p(\d+)\/?$", "");

/// 24hStore: `#is_stocking` and the warehouse blob, never the JSON-LD.
fn h24(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    let product_url = find(&H24_PRODUCT_URL, &read.url);
    if find_i(&H24_HOME, &read.final_url).is_some() && product_url.is_some() {
        return gone("shop-not-found", None);
    }
    let requested = product_url.and_then(|m| group(&m, 1, &read.url));
    let canonical = find_i(&H24_CANONICAL, html)
        .and_then(|m| group(&m, 1, html))
        .and_then(|href| find(&H24_CANONICAL_ID, href).and_then(|m| group(&m, 1, href)));
    if requested.is_none() || canonical != requested {
        return unsure("identity-mismatch");
    }
    let name = name_of(product_nodes(html).first())?;
    let stocking = input_value(html, "is_stocking");
    if stocking.as_deref() == Some("0") {
        return gone("shop-sold", name);
    }
    if stocking.as_deref() != Some("1") {
        return unsure("no-stock-flag");
    }
    let inventory = inventory24h(html)?;
    if inventory.variants == 0 || inventory.parse_errors > 0 {
        return unsure("inventory-unreadable");
    }
    if inventory.sellable > 0.0 {
        let buy_now = vnd_text(input_value(html, "data_priceGg"));
        let trade_in = vnd_text(input_value(html, "data_price"));
        if buy_now > 1000.0 {
            return on_sale("warehouse-stock", Some(round(buy_now)), name);
        }
        // The trade-in price is never written in the buy-now price's place.
        if buy_now == 0.0 && trade_in == 0.0 {
            return gone("no-price", name);
        }
        return if trade_in > 1000.0 {
            on_sale("warehouse-stock", None, name)
        } else {
            unsure("price-unreadable")
        };
    }
    if inventory.lpi == 0.0 {
        gone("zero-stock", name)
    } else {
        unsure("stock-unclear")
    }
}

/// What the per-variant warehouse blob holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inventory {
    pub variants: usize,
    pub parse_errors: usize,
    pub sellable: f64,
    pub lpi: f64,
}

pattern!(
    H24_BLOB,
    r#"\bid\s*=\s*["']products_sub["'][^>]*?\bvalue\s*=\s*(?:'([^']*)'|"([^"]*)")"#,
    "i"
);
pattern!(H24_RESPONSE, r#"response\s*:\s*"((?:\\.|[^"\\])*)""#, "g");
/// Warehouses that sell: a store floor or the online warehouse.
const SELLABLE_24H: &str = r"^(?:\d+\.\s*)?KHO-ONL$|-\d+\.K?TB$";
pattern!(H24_SELLABLE, SELLABLE_24H, "");

/// `Number(x.QUANTITY) || 0`.
fn quantity(row: &Value) -> Result<f64, RuleError> {
    let n = to_number(field(row, "QUANTITY")?);
    Ok(if n.is_nan() { 0.0 } else { n })
}

/// `inventory24h`.
pub fn inventory24h(html: &str) -> Result<Inventory, RuleError> {
    let mut out = Inventory::default();
    let Some(m) = find_i(&H24_BLOB, html) else {
        return Ok(out);
    };
    let blob = decode_entities(
        group(&m, 1, html)
            .or_else(|| group(&m, 2, html))
            .unwrap_or_default(),
    );
    let sellable = compiled(&H24_SELLABLE)?;
    for r in compiled(&H24_RESPONSE)?.find_iter(&blob) {
        out.variants += 1;
        let text = group(&r, 1, &blob)
            .unwrap_or_default()
            .replace("\\\"", "\"");
        match js_compat::json::parse(&text) {
            Ok(Value::Array(rows)) => {
                for x in &rows {
                    let note = text_or_empty(field(x, "NOTE")?);
                    if sellable.find(trim(&note)).is_some() {
                        out.sellable += quantity(x)?;
                    }
                }
            }
            Ok(j) => match j.get("LoadProductInfo") {
                Some(Value::Array(rows)) => {
                    for x in rows {
                        out.lpi += quantity(x)?;
                    }
                }
                _ => out.parse_errors += 1,
            },
            Err(_) => out.parse_errors += 1,
        }
    }
    Ok(out)
}

pattern!(BL_PRODUCT, r#"id=["']proDetail["']"#, "");
pattern!(BL_NOT_FOUND, r#"class=["']mess_notfound["']"#, "");
pattern!(BL_PRO_ID, r"var\s+pro_id\s*=\s*(\d+)\s*;", "");
pattern!(BL_VAR_PRICE, r"var\s+price\s*=\s*(\d+)\s*;", "");
pattern!(
    BL_EXT_PRICE,
    r#"id=["']ext_price["'][^>]*>\s*([^<]*?)\s*<\/div>"#,
    ""
);
pattern!(
    BL_NAME,
    r#"<h1[^>]*class=["']bk-product-name["'][^>]*>([\s\S]*?)<\/h1>"#,
    ""
);
pattern!(TAGS, r"<[^>]+>", "g");
pattern!(BL_PREORDER, r"đặt\s*trước|pre-?order", "iu");
pattern!(BL_STOCK, r#"var\s+stock\s*=\s*["']?1["']?\s*;"#, "");

/// Bạch Long Store: the buy control with a price; its stock flag is "1" on every page.
fn bachlong(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    let product = find(&BL_PRODUCT, html).is_some();
    if find(&BL_NOT_FOUND, html).is_some() && !product {
        return gone("shop-not-found", None);
    }
    if !same_page(read) {
        return unsure("redirected");
    }
    let pid = find(&BL_PRO_ID, html);
    let (true, Some(pid)) = (product, pid) else {
        return unsure("not-a-product-page");
    };
    let id = group(&pid, 1, html).unwrap_or_default();
    let near = utf16_slice(html.get(pid.start()..).unwrap_or_default(), 0, Some(20_000));
    let var_price = find(&BL_VAR_PRICE, &near)
        .and_then(|m| group(&m, 1, &near))
        .map(from_text);
    let shown_price = find(&BL_EXT_PRICE, html).and_then(|m| group(&m, 1, html));
    let inner = find(&BL_NAME, html)
        .and_then(|m| group(&m, 1, html))
        .unwrap_or_default();
    let untagged = compiled(&TAGS)?.replace_all(inner, "");
    let name = Some(trim(&nfc(&untagged)).to_owned()).filter(|n| !n.is_empty());
    if name
        .as_deref()
        .is_some_and(|n| find(&BL_PREORDER, n).is_some())
    {
        return gone("shop-preorder", name);
    }
    let no_digit = shown_price.is_some_and(|s| !s.bytes().any(|b| b.is_ascii_digit()));
    if no_digit && var_price == Some(0.0) {
        return gone("no-price", name);
    }
    let price = var_price.unwrap_or(0.0);
    let shown = shown_price.map_or(f64::NAN, |s| {
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        from_text(&digits)
    });
    #[expect(clippy::float_cmp, reason = "`===` of the two prices the page shows")]
    let agree = price > 0.0 && shown == price;
    if agree
        && find(&BL_STOCK, &near).is_some()
        && html.contains(&format!("vnTCart.do_AddCart({id},"))
    {
        return on_sale("buy-control", Some(price), name);
    }
    unsure("no-clear-state")
}

pattern!(
    LT_REDIRECT,
    r#"^\s*<script[^>]*>\s*window\.location(?:\.href)?\s*=\s*["']https?:\/\/(?:www\.)?laptoptrunghau\.com\/404\.html?["']"#,
    "i"
);
pattern!(LT_EMPTY_TITLE, r"<title>\s*<\/title>", "i");
pattern!(
    LT_HOME_CANONICAL,
    r#"<link\s+rel=["']canonical["']\s+href=["']https?:\/\/(?:www\.)?laptoptrunghau\.com\/\.htm["']"#,
    "i"
);
pattern!(LT_404_PATH, r"\/404\.html?$", "i");
pattern!(LT_H1, r#"<h1\s+class=["']product-name["']\s*>"#, "i");
pattern!(LT_AFTER, r#"<div\s+class=["']nxMargin product["']"#, "i");
pattern!(
    LT_FORM,
    r#"<form\b[^>]*\bname=["']frmOrder["'][^>]*>([\s\S]*?)<\/form>"#,
    "i"
);
pattern!(
    LT_PRICE,
    r#"<input\b(?=[^>]*\bname=["']price["'])[^>]*\bvalue=["'](\d+)["']"#,
    "i"
);
pattern!(
    LT_BUY,
    r#"<input\b(?=[^>]*\bname=["'](?:bottomBuy|bottomaddcart)["'])(?![^>]*\bdisabled\b)[^>]*>"#,
    "i"
);

/// `new URL(read.finalUrl || read.url).pathname`.
fn pathname(read: &PageRead) -> Result<String, RuleError> {
    url::Url::parse(read.landed())
        .map(|u| u.path().to_owned())
        .map_err(|_| RuleError("an address that is no URL"))
}

/// Laptop Trung Hậu: a sold unit is unpublished into a shell.
fn laptoptrunghau(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    let nodes = product_nodes(html);
    let shell = find_i(&LT_REDIRECT, &utf16_slice(html, 0, Some(512))).is_some()
        || (find_i(&LT_EMPTY_TITLE, html).is_some() && find_i(&LT_HOME_CANONICAL, html).is_some());
    if shell && nodes.is_empty() {
        return gone("shop-not-found", None);
    }
    if find_i(&LT_404_PATH, &pathname(read)?).is_some() {
        return gone("shop-not-found", None);
    }
    let Some(node) = nodes.first() else {
        return unsure("no-product-node");
    };
    if !same_page(read) {
        return unsure("redirected");
    }
    let facts = offer_facts(node)?;
    let block = find_i(&LT_H1, html).map_or("", |m| {
        let from = html.get(m.start()..).unwrap_or_default();
        match find_i(&LT_AFTER, from) {
            Some(cut) => from.get(..cut.start()).unwrap_or_default(),
            None => from,
        }
    });
    let form = find_i(&LT_FORM, block)
        .and_then(|m| group(&m, 1, block))
        .unwrap_or_default();
    let hidden = find_i(&LT_PRICE, form)
        .and_then(|m| group(&m, 1, form))
        .map_or(f64::NAN, from_text);
    let buy = find_i(&LT_BUY, form).is_some();
    #[expect(
        clippy::float_cmp,
        reason = "`===` of the hidden price and the offer's"
    )]
    let priced = some_price(facts.price).is_some_and(|p| p == hidden);
    if facts.availability == Availability::In && priced && buy {
        return on_sale("buy-control", facts.price, name_of(Some(node))?);
    }
    unsure("no-clear-state")
}

pattern!(
    GK_NEXT_DATA,
    r#"<script\b[^>]*\bid=["']__NEXT_DATA__["'][^>]*>([\s\S]*?)<\/script>"#,
    ""
);
pattern!(GK_BUILD_ID, r"^[\w-]+$", "");
pattern!(GK_ID, r"-(\d{9,})$", "");

/// `pathname.replace(/^\/+|\/+$/g, '')`.
fn slug_of(read: &PageRead) -> Result<String, RuleError> {
    Ok(pathname(read)?.trim_matches('/').to_owned())
}

/// The product's record in `pageProps.fallback`, and its variants on sale.
struct Record<'a> {
    det: Option<&'a Value>,
    live: Vec<&'a Value>,
}

fn record<'a>(fallback: Option<&'a Value>, slug: &str) -> Result<Record<'a>, RuleError> {
    let entry = |key: String| {
        fallback
            .and_then(|f| f.as_object())
            .and_then(|f| f.get(&key))
    };
    let det = entry(format!(r#"@"{slug}","detail","#));
    let opts = match det.filter(|d| truthy(Some(d))) {
        Some(d) => entry(format!(r#"@"{}","options","#, to_text(d.get("id")))),
        None => None,
    };
    let rows: &[Value] = match opts {
        None | Some(Value::Null) => &[],
        Some(Value::Array(rows)) => rows,
        Some(_) => return Err(RuleError("variants that are no list")),
    };
    let mut live = Vec::new();
    for o in rows {
        let stock = to_number(field(o, "stock")?);
        if stock > 0.0
            && o.get("deletedAt").is_none_or(Value::is_null)
            && o.get("disabledOrdering") != Some(&Value::Bool(true))
        {
            live.push(o);
        }
    }
    Ok(Record { det, live })
}

/// `det?.key === flag`.
fn says(det: Option<&Value>, key: &str, flag: bool) -> bool {
    det.and_then(|d| d.get(key)) == Some(&Value::Bool(flag))
}

fn sale_price(o: &Value) -> f64 {
    to_number(o.get("salePrice"))
}

/// The one price the variants on sale agree on (else `fallback` when none carries one), never the cheapest of several.
fn agreed(live: &[&Value], fallback: Option<f64>) -> Option<f64> {
    let mut prices: Vec<f64> = live
        .iter()
        .map(|o| round(sale_price(o)))
        .filter(|n| *n > 0.0)
        .collect();
    prices.sort_by(f64::total_cmp);
    prices.dedup();
    match prices.as_slice() {
        [] => fallback,
        [only] => Some(*only),
        _ => None,
    }
}

/// Điện Thoại Giá Kho: the Product node pinned by sku, and `__NEXT_DATA__` must agree.
fn dienthoaigiakho(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    let text = find(&GK_NEXT_DATA, html)
        .and_then(|m| group(&m, 1, html))
        .unwrap_or("null");
    let Ok(nd) = js_compat::json::parse(text) else {
        return unsure("next-data-unparsable");
    };
    if !truthy(Some(&nd)) {
        return unsure("no-next-data");
    }
    let slug = slug_of(read)?;
    if nd.get("isFallback") == Some(&Value::Bool(true)) {
        // The page's own data route decides a shell; `buildId` comes from the shell, so it is the build that served it.
        let build = nd
            .get("buildId")
            .and_then(Value::as_str)
            .filter(|b| find(&GK_BUILD_ID, b).is_some());
        return Ok(match build {
            Some(build) if !slug.is_empty() && same_page(read) => Verdict::Unknown {
                reason: "fallback-shell".to_owned(),
                blocked: false,
                follow_up: Some(format!(
                    "https://dienthoaigiakho.vn/_next/data/{build}/{slug}.json"
                )),
            },
            _ => unknown("fallback-shell"),
        });
    }
    if !same_page(read) {
        return unsure("redirected");
    }
    let id = find(&GK_ID, &slug).and_then(|m| group(&m, 1, &slug));
    let products: Vec<Map<String, Value>> = product_nodes(html)
        .into_iter()
        .filter(|n| id.is_some_and(|id| to_text(n.get("sku")) == id))
        .collect();
    let [product] = products.as_slice() else {
        return unsure("product-node-unpinned");
    };
    let fallback = nd
        .get("props")
        .and_then(|p| p.get("pageProps"))
        .and_then(|p| p.get("fallback"));
    let Record { det, live } = record(fallback, &slug)?;
    let offer = match product.get("offers") {
        Some(Value::Array(items)) => items.first(),
        other => other,
    };
    let availability = tail(offer.and_then(|o| o.get("availability")));
    let name = name_of(Some(product))?;
    if availability == "Discontinued" && says(det, "publish", false) {
        return gone("shop-sold", name);
    }
    if availability == "PreOrder" && says(det, "outOfStock", true) && live.is_empty() {
        return gone("shop-preorder", name);
    }
    let price = to_number(offer.and_then(|o| o.get("price")));
    if availability == "InStock"
        && says(det, "publish", true)
        && says(det, "outOfStock", false)
        && !live.is_empty()
        && price > 0.0
    {
        return on_sale("stock", agreed(&live, Some(round(price))), name);
    }
    unsure("signals-disagree")
}

/// The data route of a fallback shell: the same record test, priced only where the variants agree.
fn dienthoaigiakho_data(page: &PageRead, data: &PageRead) -> Result<Verdict, RuleError> {
    if let Some(error) = data.error.as_deref().filter(|e| !e.is_empty()) {
        return unsure(&format!("data-fetch-error: {}", utf16_truncate(error, 60)));
    }
    if data.status == 404 {
        return if trim(&data.html) == r#"{"notFound":true}"# {
            gone("shop-not-found", None)
        } else {
            unsure("stale-build")
        };
    }
    if data.status != 200 {
        return unsure(&format!("data-http-{}", data.status));
    }
    let Ok(j) = js_compat::json::parse(&data.html) else {
        return unsure("data-unparsable");
    };
    let props = field(&j, "pageProps")?;
    if props
        .and_then(|p| p.get("pageType"))
        .and_then(Value::as_f64)
        != Some(1.0)
    {
        return unsure("data-not-a-product");
    }
    let slug = slug_of(page)?;
    let Record { det, live } = record(props.and_then(|p| p.get("fallback")), &slug)?;
    let name = det
        .and_then(|d| d.get("name"))
        .and_then(Value::as_str)
        .map_or(Ok(None), cleaned)?;
    if says(det, "publish", false) {
        return gone("shop-sold", name);
    }
    if says(det, "outOfStock", true) && live.is_empty() {
        return gone("shop-preorder", name);
    }
    let priced = live.iter().any(|o| sale_price(o) > 0.0);
    if says(det, "publish", true) && says(det, "outOfStock", false) && priced {
        return on_sale("stock-data", agreed(&live, None), name);
    }
    unsure("signals-disagree")
}

pattern!(
    DD_ERROR_SHELL,
    r#"<html[^>]*\sid=["']__next_error__["']"#,
    "i"
);
pattern!(DD_BUY_NOW, r">\s*MUA NGAY\s*<", "");

/// Di Động Việt: its JSON-LD is honest once pinned to the page's final URL.
fn didongviet(read: &PageRead) -> Result<Verdict, RuleError> {
    let html = read.html.as_str();
    if find_i(&DD_ERROR_SHELL, html).is_some() {
        return unsure("error-shell");
    }
    let page = norm_url(read.landed());
    let nodes = product_nodes(html);
    let at = |n: &Map<String, Value>| {
        let url = n
            .get("url")
            .filter(|u| !u.is_null())
            .or_else(|| n.get("@id"));
        norm_url(&text_or_empty(url)) == page
    };
    let Some(node) = nodes.iter().find(|n| at(n)) else {
        return unsure("no-scoped-product");
    };
    let facts = offer_facts(node)?;
    let name = name_of(Some(node))?;
    let buy_now = find(&DD_BUY_NOW, html).is_some();
    if facts.availability == Availability::Out {
        return if buy_now {
            unsure("signals-disagree")
        } else {
            gone("jsonld-out-of-stock", name)
        };
    }
    if facts.availability == Availability::In && some_price(facts.price).is_some() {
        let moved = (!same_page(read)).then_some(read.final_url.as_str());
        return Ok(available(
            "jsonld-in-stock",
            facts.one_price,
            name.as_deref(),
            moved,
        ));
    }
    unsure("no-clear-state")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::secondhand_page::{
        OFF_SITE, decode_entities, input_value, is_bot_wall, name_of, norm_url, product_nodes,
        same_page, vnd_amount,
    };

    fn number(n: f64) -> Value {
        if n.is_nan() {
            json!("NaN")
        } else if n.is_infinite() {
            json!("Inf")
        } else {
            json!(n)
        }
    }

    /// Equal as JavaScript values: `1` and `1.0` are one number.
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
            }
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| same(a, b)))
            }
            (a, b) => a == b,
        }
    }

    /// The verdict as `JSON.stringify` writes the TypeScript's: an absent key is left out.
    fn verdict(v: Verdict) -> Value {
        let mut out = Map::new();
        let mut put = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                out.insert(k.to_owned(), v);
            }
        };
        match v {
            Verdict::Available {
                reason,
                price,
                name,
                moved_to,
            } => {
                put("state", Some(json!("available")));
                put("reason", Some(json!(reason)));
                put("price", price.map(|p| json!(p)));
                put("name", name.map(|n| json!(n)));
                put("movedTo", moved_to.map(|m| json!(m)));
            }
            Verdict::Unavailable { reason, name } => {
                put("state", Some(json!("unavailable")));
                put("reason", Some(json!(reason)));
                put("name", name.map(|n| json!(n)));
            }
            Verdict::Unknown {
                reason,
                blocked,
                follow_up,
            } => {
                put("state", Some(json!("unknown")));
                put("reason", Some(json!(reason)));
                put("blocked", blocked.then(|| json!(true)));
                put("followUp", follow_up.map(|f| json!(f)));
            }
        }
        Value::Object(out)
    }

    fn page(url: &str, final_url: &str, status: u16, html: &str, error: Option<&str>) -> PageRead {
        PageRead {
            url: url.to_owned(),
            status,
            final_url: final_url.to_owned(),
            html: html.to_owned(),
            error: error.map(str::to_owned),
        }
    }

    /// `None` where the port answers `Err`.
    fn answer(f: &str, a: &Value) -> Option<Value> {
        let text = a.as_str().unwrap_or_default();
        let at = |i: usize| a.get(i).and_then(Value::as_str).unwrap_or_default();
        let code = |i: usize| {
            a.get(i)
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_default()
        };
        let empty = Map::new();
        let node = a.as_object().unwrap_or(&empty);
        Some(match f {
            "norm" => json!(norm_url(text)),
            "same" => json!(same_page(&page(at(0), at(1), 200, "", None))),
            "wall" => json!(is_bot_wall(code(0), at(1))),
            "input" => json!(input_value(at(0), at(1))),
            "dec" => json!(decode_entities(text)),
            "vnd" => number(vnd_amount(a.get(0))),
            "nodes" => json!(product_nodes(text)),
            "name" => json!(name_of(Some(node)).ok()?),
            "facts" => {
                let facts = offer_facts(node).ok()?;
                let availability = match facts.availability {
                    Availability::In => "in",
                    Availability::Out => "out",
                    Availability::Other => "other",
                    Availability::None => "none",
                };
                json!([
                    availability,
                    facts.values,
                    facts.price.map(number),
                    facts.one_price.map(number)
                ])
            }
            "inv" => {
                let i = inventory24h(text).ok()?;
                json!({ "variants": i.variants, "parseErrors": i.parse_errors, "sellable": i.sellable, "lpi": i.lpi })
            }
            "rule" => {
                let rule = shop_page_rule(at(0))?;
                verdict(rule(&page(at(1), at(2), 200, at(3), None)).ok()?)
            }
            "follow" => {
                let follow = shop_follow_up("dienthoaigiakho.vn")?;
                let first = page(at(0), at(1), 200, "", None);
                let error = a.get(4).and_then(Value::as_str);
                let data = page("x", "x", code(2), at(3), error);
                verdict(follow(&first, &data).ok()?)
            }
            _ => json!("unknown case"),
        })
    }

    fn compare(recorded: &str) -> (usize, Vec<String>) {
        let (mut run, mut wrong) = (0, Vec::new());
        for line in recorded.split('\n').filter(|l| !l.is_empty()) {
            let case: Value = js_compat::json::parse(line).unwrap_or_default();
            let f = case["f"].as_str().unwrap_or_default();
            let got = answer(f, &case["a"]);
            run += 1;
            let ok = match &got {
                None => case["err"] == true,
                Some(got) => case["err"] != true && same(got, &case["r"]),
            };
            if !ok {
                let want = if case["err"] == true {
                    "a throw".to_owned()
                } else {
                    case["r"].to_string()
                };
                wrong.push(format!("{f} {} want {want} got {got:?}", case["a"]));
            }
        }
        (run, wrong)
    }

    /// What Bun answered (`w/shared-lib-49/oracle/pages.ts`). `ENO_PAGE_CASES=<file>` runs the full recording.
    #[test]
    fn answers_as_the_typescript_does() {
        let recorded = std::env::var("ENO_PAGE_CASES").map_or_else(
            |_| {
                [
                    include_str!("../tests/fixtures/shared-lib-49.jsonl"),
                    include_str!("../tests/fixtures/shared-lib-49-shops.jsonl"),
                ]
                .concat()
            },
            |path| std::fs::read_to_string(path).unwrap_or_default(),
        );
        let (run, mut wrong) = compare(&recorded);
        println!("compared {run}, different {}", wrong.len());
        let count = wrong.len();
        wrong.truncate(10);
        assert!(
            run > 300 && count == 0,
            "{run} {count} {}",
            wrong.join("\n")
        );
    }

    #[test]
    fn every_pattern_compiles_and_every_shop_has_its_rule() {
        for p in [
            &MT_FORM,
            &MT_STOPSELL,
            &MT_BUTTON,
            &DISABLED,
            &MT_MODAL,
            &MT_ADD_TO_CART,
            &MT_CURRENT,
            &MT_STATUS,
            &MA_NOT_FOUND,
            &MA_BLOCK,
            &MA_INFO,
            &MA_PID,
            &MA_LABEL,
            &H24_HOME,
            &H24_PRODUCT_URL,
            &H24_CANONICAL,
            &H24_CANONICAL_ID,
            &H24_BLOB,
            &H24_RESPONSE,
            &H24_SELLABLE,
            &BL_PRODUCT,
            &BL_NOT_FOUND,
            &BL_PRO_ID,
            &BL_VAR_PRICE,
            &BL_EXT_PRICE,
            &BL_NAME,
            &TAGS,
            &BL_PREORDER,
            &BL_STOCK,
            &LT_REDIRECT,
            &LT_EMPTY_TITLE,
            &LT_HOME_CANONICAL,
            &LT_404_PATH,
            &LT_H1,
            &LT_AFTER,
            &LT_FORM,
            &LT_PRICE,
            &LT_BUY,
            &GK_NEXT_DATA,
            &GK_BUILD_ID,
            &GK_ID,
            &DD_ERROR_SHELL,
            &DD_BUY_NOW,
        ] {
            assert!(compiled(p).is_ok(), "{:?}", p.as_ref().err());
        }
        for domain in [
            "minhtuanmobile.com",
            "mayanh24h.com",
            "24hstore.vn",
            "bachlongstore.vn",
            "laptoptrunghau.com",
            "dienthoaigiakho.vn",
            "didongviet.vn",
        ] {
            assert!(shop_page_rule(domain).is_some(), "{domain}");
        }
        assert!(shop_page_rule("zshop.vn").is_none());
        assert!(shop_follow_up("didongviet.vn").is_none());
        assert_eq!(OFF_SITE, "off-site address");
    }
}

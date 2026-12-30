//! `src/lib/core/seller.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! The edit of a shop, for its owner's dashboard, the partner API and the MCP tool. Only what is in the body changes; `null` clears a field.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::business_verification::{SellerIdentity, seller_identity_hash};
use eno_base::feed_text::cut_text;
use eno_base::listing_image::is_listing_image_url;
use eno_base::phone::{contains_phone_number, normalize_phone};
use eno_base::publish_guard::contains_contact_info;
use eno_base::tax_lookup::{TAX_FACTS_TTL_MS, TaxLookup, lookup_tax_code};
use eno_core::cx::{Cx, Error};
use eno_core::phone_unique::phone_taken_by_other;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{DbError, DbErrorKind, DbTime};
use eno_session::admin::Own;
use eno_trust::trust::record_profile_complete;
use js_compat::text::{trim, utf16_len};
use js_compat::value::{to_text, truthy};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::seller_pdp_refresh::refresh_seller_pdps;

/// Every refusal [`update_seller_core`] can answer, but for [`BAD_BODY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SellerUpdateErrorCode {
    NameTooShort,
    BadAvatar,
    BadBanner,
    BadPhone,
    PhoneTaken,
    BadIdNumber,
    BadTaxCode,
    NoPhoneInProfile,
    NoContactInName,
}

impl SellerUpdateErrorCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NameTooShort => "name_too_short",
            Self::BadAvatar => "bad_avatar",
            Self::BadBanner => "bad_banner",
            Self::BadPhone => "bad_phone",
            Self::PhoneTaken => "phone_taken",
            Self::BadIdNumber => "bad_id_number",
            Self::BadTaxCode => "bad_tax_code",
            Self::NoPhoneInProfile => "no_phone_in_profile",
            Self::NoContactInName => "no_contact_in_name",
        }
    }

    const fn status(self) -> u16 {
        match self {
            Self::PhoneTaken => 409,
            _ => 400,
        }
    }
}

/// What `PATCH /api/seller` answers to a body it cannot read. Also for a text with a NUL, which Postgres cannot store
/// (DECISIONS-2 27).
const BAD_BODY: &str = "Invalid body";

/// How long the trust points may take after the answer.
const AFTER: Duration = Duration::from_secs(15);

enum Stop {
    Refused(SellerUpdateErrorCode),
    BadBody,
    Fault(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Fault(error)
    }
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Fault(error.into())
    }
}

/// A value for a column.
#[derive(Clone, Debug, PartialEq)]
enum Cell {
    Text(Option<String>),
    Time(Option<DbTime>),
    Flag(Option<bool>),
}

/// The columns this edit writes, each once.
#[derive(Default)]
struct Changes(Vec<(&'static str, Cell)>);

impl Changes {
    fn put(&mut self, column: &'static str, cell: Cell) {
        match self.0.iter_mut().find(|(name, _)| *name == column) {
            Some((_, old)) => *old = cell,
            None => self.0.push((column, cell)),
        }
    }

    /// An empty text is stored as NULL.
    fn put_text(&mut self, column: &'static str, value: String) {
        self.put(column, Cell::Text(Some(value).filter(|v| !v.is_empty())));
    }

    /// The new text of a column. `None`: this edit leaves it alone. `Some(None)`: it clears it.
    fn text(&self, column: &str) -> Option<Option<&str>> {
        self.0.iter().find_map(|(name, cell)| match cell {
            Cell::Text(text) if *name == column => Some(text.as_deref()),
            _ => None,
        })
    }

    fn new_text(&self, column: &str) -> &str {
        self.text(column).flatten().unwrap_or_default()
    }

    /// What the column holds after the edit.
    fn after(&self, column: &str, now: Option<String>) -> Option<String> {
        match self.text(column) {
            Some(text) => text.map(str::to_owned),
            None => now,
        }
    }
}

/// A text of the body, trimmed and cut to `max` UTF-16 units. `null` is an empty one.
fn cut(value: &Value, max: f64) -> String {
    match value {
        Value::Null => String::new(),
        value => cut_text(trim(&to_text(Some(value))), max),
    }
}

/// `^\d{10}(-\d{3})?$`
fn is_tax_code(code: &str) -> bool {
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    match code.split_once('-') {
        Some((company, branch)) => digits(company, 10) && digits(branch, 3),
        None => digits(code, 10),
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TaxFacts {
    tax_code: Option<String>,
    tax_checked_at: Option<DbTime>,
    tax_registered_name: Option<String>,
    tax_active: Option<bool>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Identity {
    name: String,
    legal_name: Option<String>,
    legal_address: Option<String>,
    id_number: Option<String>,
    tax_code: Option<String>,
    verified_identity_hash: Option<String>,
}

/// The shop's columns that make a storefront complete.
type Storefront = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Edits the shop: `{ ok: true }` or `{ ok: false, code, error }`, `code` being the HTTP status. `profile_id` is its owner. Call it inside
/// `Db::run_to_end`: the write and the refresh of the pages belong together.
///
/// # Errors
/// The database's, also when the shop is gone; a body of `null`, which the routes refuse before.
pub async fn update_seller_core(
    cx: &Cx,
    seller_id: &str,
    profile_id: &str,
    body: &Value,
) -> Result<Value, Error> {
    let lookup = |code: String| async move { lookup_tax_code(&cx.fetch, &code).await };
    update_with(cx, seller_id, profile_id, body, lookup).await
}

async fn update_with<L, F>(
    cx: &Cx,
    seller_id: &str,
    profile_id: &str,
    body: &Value,
    lookup: L,
) -> Result<Value, Error>
where
    L: FnOnce(String) -> F + Send,
    F: Future<Output = Option<TaxLookup>> + Send,
{
    if body.is_null() {
        return Err(Error::Other("a shop's edit without a body".to_owned()));
    }
    let profile = Uuid::parse_str(profile_id)
        .map_err(|_| Error::Other("a shop's edit by nobody".to_owned()))?;
    match edit(cx, seller_id, profile, body, lookup).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(stop) => refused(stop),
    }
}

fn refused(stop: Stop) -> Result<Value, Error> {
    match stop {
        Stop::Refused(code) => {
            Ok(json!({ "ok": false, "code": code.status(), "error": code.as_str() }))
        }
        Stop::BadBody => Ok(json!({ "ok": false, "code": 400, "error": BAD_BODY })),
        Stop::Fault(error) => Err(error),
    }
}

/// The public words and the pictures of the body.
fn words_and_pictures(cx: &Cx, body: &Value) -> Result<Changes, Stop> {
    use SellerUpdateErrorCode as Code;
    let refuse = |code| Err(Stop::Refused(code));
    let mut data = Changes::default();

    if let Some(name) = body.get("name") {
        let name = cut(name, 120.0);
        if utf16_len(&name) < 2 {
            return refuse(Code::NameTooShort);
        }
        data.put_text("name", name);
    }
    if let Some(bio) = body.get("bio") {
        data.put_text("bio", cut(bio, 1000.0));
    }
    if let Some(location) = body.get("location") {
        data.put_text("location", cut(location, 120.0));
    }
    // ⛔ Only pictures this platform stores: the banner is shown under eno's own certificate, and a picture from elsewhere can be changed
    // after it was looked at. A shop with one banner has it on phones too, so the two need not come together.
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    for (column, code) in [
        ("avatarUrl", Code::BadAvatar),
        ("bannerUrl", Code::BadBanner),
        ("bannerMobileUrl", Code::BadBanner),
    ] {
        let Some(url) = body.get(column) else {
            continue;
        };
        let url = truthy(Some(url)).then(|| to_text(Some(url)));
        let url = url.unwrap_or_default();
        if !url.is_empty() && !is_listing_image_url(&Value::from(url.as_str()), host) {
            return refuse(code);
        }
        data.put_text(column, url);
    }
    Ok(data)
}

/// Whether the public may read it.
fn screen(data: &Changes) -> Result<(), Stop> {
    use SellerUpdateErrorCode as Code;
    let refuse = |code| Err(Stop::Refused(code));
    // The public texts carry no phone number, and the name no other contact either.
    let name = data.new_text("name");
    if contains_phone_number(name) || contains_phone_number(data.new_text("bio")) {
        return refuse(Code::NoPhoneInProfile);
    }
    if contains_contact_info(name) {
        return refuse(Code::NoContactInName);
    }
    let has_nul = |cell: &Cell| matches!(cell, Cell::Text(Some(text)) if text.contains('\0'));
    if data.0.iter().any(|(_, cell)| has_nul(cell)) {
        return Err(Stop::BadBody);
    }
    Ok(())
}

/// What belongs to the legal identity or is a phone number: Next saves it, and all that comes with it.
const OF_NEXT: [&str; 5] = ["phone", "legalName", "legalAddress", "idNumber", "taxCode"];

/// How [`save_own_shop`] ended.
#[derive(Debug, PartialEq, Eq)]
pub enum OwnShop {
    /// [`update_seller_core`]'s answer.
    Said(Value),
    /// Nothing was written: this save is Next's.
    ToNext,
    /// No shop, or a session that has ended.
    None,
    Ended,
}

/// The owner edits the public words and pictures, by their live session. The database hands back a save that would touch the approval or the
/// trust of the account (scripts/rust-login-shop.sql). Call it as [`update_seller_core`].
///
/// # Errors
/// The database's.
pub async fn save_own_shop(cx: &Cx, me: Own, body: &Value) -> Result<OwnShop, Error> {
    if OF_NEXT.iter().any(|key| body.get(key).is_some()) {
        return Ok(OwnShop::ToNext);
    }
    let read = words_and_pictures(cx, body).and_then(|data| {
        screen(&data)?;
        Ok(data)
    });
    let data = match read {
        Ok(data) => data,
        Err(stop) => return Ok(OwnShop::Said(refused(stop)?)),
    };
    let ok = OwnShop::Said(json!({ "ok": true }));
    if data.0.is_empty() {
        return Ok(ok);
    }
    let said: Map<String, Value> = data
        .0
        .iter()
        .map(|(column, _)| ((*column).to_owned(), json!(data.text(column).flatten())))
        .collect();
    let saved: Option<String> = sqlx::query_scalar("SELECT public.own_shop_save($1, $2, $3)")
        .bind(me.id)
        .bind(me.session)
        .bind(Value::Object(said))
        .fetch_one(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
    Ok(match saved.as_deref() {
        Some("saved") => ok,
        Some("next") => OwnShop::ToNext,
        Some(_) => OwnShop::None,
        None => OwnShop::Ended,
    })
}

async fn edit<L, F>(
    cx: &Cx,
    seller_id: &str,
    profile: Uuid,
    body: &Value,
    lookup: L,
) -> Result<(), Stop>
where
    L: FnOnce(String) -> F + Send,
    F: Future<Output = Option<TaxLookup>> + Send,
{
    use SellerUpdateErrorCode as Code;
    let refuse = |code| Err(Stop::Refused(code));
    let mut data = words_and_pictures(cx, body)?;
    // The number shown in a chat on request, never in public. One number belongs to one account.
    if let Some(sent) = body.get("phone") {
        let given = truthy(Some(sent));
        let phone = if given {
            normalize_phone(&to_text(Some(sent)))
        } else {
            String::new()
        };
        if given && phone.bytes().filter(u8::is_ascii_digit).count() < 9 {
            return refuse(Code::BadPhone);
        }
        if !phone.is_empty() && phone_taken_by_other(&cx.db, &phone, Some(profile)).await? {
            return refuse(Code::PhoneTaken);
        }
        data.put_text("phone", phone);
    }

    // The legal identity, kept by law. A business's name, address and tax code can be shown to buyers.
    let mut identity_touched = false;
    for (column, max) in [("legalName", 160.0), ("legalAddress", 240.0)] {
        if let Some(value) = body.get(column) {
            data.put_text(column, cut(value, max));
            identity_touched = true;
        }
    }
    if let Some(number) = body.get("idNumber") {
        let mut digits = to_text(Some(number));
        digits.retain(|c| c.is_ascii_digit());
        // 9, 10 and 12 digits are in use. Only `null` and an empty text clear it.
        let clears = number.is_null() || number == "";
        if !clears && !(9..=13).contains(&digits.len()) {
            return refuse(Code::BadIdNumber);
        }
        data.put_text("idNumber", digits);
        identity_touched = true;
    }
    if let Some(code) = body.get("taxCode") {
        let mut code = to_text(Some(code));
        code.retain(|c| c.is_ascii_digit() || c == '-');
        if !code.is_empty() && !is_tax_code(&code) {
            return refuse(Code::BadTaxCode);
        }
        data.put_text("taxCode", code.clone());
        identity_touched = true;
        put_tax_facts(cx, seller_id, code, &mut data, lookup).await?;
    }
    if identity_touched {
        data.put("identityUpdatedAt", Cell::Time(Some(DbTime::now())));
    }
    if identity_touched || data.text("name").is_some() {
        drop_moved_badge(cx, seller_id, &mut data).await?;
    }

    screen(&data)?;
    if data.0.is_empty() {
        return Ok(());
    }

    let storefront = match save(cx, seller_id, data).await {
        // The number is the one column of the table that must be unique and is written here.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            return refuse(Code::PhoneTaken);
        }
        saved => saved?,
    };
    // ⚠️ A listing's page is kept for 30 days and may print the identity.
    if identity_touched {
        refresh_seller_pdps(cx, seller_id, "seller.identity").await;
    }
    let (name, bio, location, avatar, phone) = storefront;
    let filled = |text: Option<String>| text.is_some_and(|text| !text.is_empty());
    if [name, bio, location, avatar, phone].into_iter().all(filled) {
        let db = cx.db.clone();
        cx.db
            .spawn_tracked("seller.recordProfileComplete", AFTER, async move {
                if let Err(error) = record_profile_complete(&db, profile).await {
                    tracing::error!(op = "seller.recordProfileComplete", %error);
                }
            });
    }
    Ok(())
}

/// What the tax register says of the new code. Never a gate: whatever it answers, the edit is saved, and code and facts in one statement, so
/// that no facts can stay with a code they do not describe. It is asked when the code changed, was never checked, or long ago.
async fn put_tax_facts<L, F>(
    cx: &Cx,
    seller_id: &str,
    code: String,
    data: &mut Changes,
    lookup: L,
) -> Result<(), Stop>
where
    L: FnOnce(String) -> F + Send,
    F: Future<Output = Option<TaxLookup>> + Send,
{
    let current: Option<TaxFacts> = sqlx::query_as(
        r#"SELECT "taxCode", "taxCheckedAt", "taxRegisteredName", "taxActive" FROM "Seller" WHERE id = $1"#,
    )
    .bind(seller_id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let is_fresh = |facts: &TaxFacts| {
        facts.tax_code.as_deref() == Some(&code)
            && facts.tax_checked_at.is_some_and(|checked| {
                DbTime::now().millis() - checked.millis() <= TAX_FACTS_TTL_MS
            })
    };
    let (checked_at, name, active) = match current {
        _ if code.is_empty() => (None, None, None),
        Some(facts) if is_fresh(&facts) => (
            facts.tax_checked_at,
            facts.tax_registered_name,
            facts.tax_active,
        ),
        _ => match lookup(code).await {
            Some(TaxLookup::Found {
                registered_name,
                active,
            }) => (Some(DbTime::now()), registered_name, Some(active)),
            Some(TaxLookup::NotFound) => (Some(DbTime::now()), None, Some(false)),
            // It could not be asked: the next save tries again.
            None => (None, None, None),
        },
    };
    data.put("taxCheckedAt", Cell::Time(checked_at));
    data.put("taxRegisteredName", Cell::Text(name));
    data.put("taxActive", Cell::Flag(active));
    Ok(())
}

/// ⛔ The badge goes when the edit moves the shop away from the identity that was approved. It must not come back by itself with the old
/// tax code: another shop could have taken that code in between, and both would wear the badge.
async fn drop_moved_badge(cx: &Cx, seller_id: &str, data: &mut Changes) -> Result<(), Stop> {
    let current: Option<Identity> = sqlx::query_as(
        r#"SELECT name, "legalName", "legalAddress", "idNumber", "taxCode", "verifiedIdentityHash" FROM "Seller" WHERE id = $1"#,
    )
    .bind(seller_id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some(current) = current else {
        return Ok(());
    };
    let Some(approved) = current
        .verified_identity_hash
        .filter(|hash| !hash.is_empty())
    else {
        return Ok(());
    };
    let next = SellerIdentity {
        name: data.after("name", Some(current.name)).unwrap_or_default(),
        legal_name: data.after("legalName", current.legal_name),
        legal_address: data.after("legalAddress", current.legal_address),
        id_number: data.after("idNumber", current.id_number),
        tax_code: data.after("taxCode", current.tax_code),
    };
    if seller_identity_hash(&next) != approved {
        data.put("verifiedIdentityHash", Cell::Text(None));
        data.put("verifiedAt", Cell::Time(None));
        data.put("verifiedUntil", Cell::Time(None));
        data.put("verifiedBy", Cell::Text(None));
    }
    Ok(())
}

async fn save(cx: &Cx, seller_id: &str, data: Changes) -> Result<Storefront, DbError> {
    let mut sql = QueryBuilder::<Postgres>::new(r#"UPDATE "Seller" SET "#);
    for (at, (column, cell)) in data.0.into_iter().enumerate() {
        sql.push(if at == 0 { "\"" } else { ", \"" });
        sql.push(column).push("\" = ");
        match cell {
            Cell::Text(value) => sql.push_bind(value),
            Cell::Time(value) => sql.push_bind(value),
            Cell::Flag(value) => sql.push_bind(value),
        };
    }
    sql.push(" WHERE id = ").push_bind(seller_id);
    sql.push(r#" RETURNING name, bio, location, "avatarUrl", phone"#);
    Ok(sql.build_query_as().fetch_one(cx.db.one_write()).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "seller_tests.rs"]
pub(crate) mod tests;

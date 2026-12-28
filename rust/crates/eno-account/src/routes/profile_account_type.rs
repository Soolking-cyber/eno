//! `src/app/api/profile/account-type/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! A person or a business? Asked right after the first sign-in, and again when somebody changes their mind. A business has a shop from then
//! on, its own or a guest's shop with its confirmed number; one that turns into a person keeps the shop and loses its keys and webhooks.
//!
//! ⚠️ No transaction, as in TypeScript: the profile is written first and stays written when a later step fails or refuses.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
};
use eno_base::{feed_text::cut_text, phone::normalize_phone, site_legal::tos_acceptance_stamp};
use eno_core::{
    cx::Cx,
    handle::{consolidate_seller_handle, revert_to_personal_handle},
    phone_unique::phone_taken_by_other,
};
use eno_db::{Db, DbError, DbTime, cuid};
use eno_guard::{ApiError, ClientIp, Limit, code, enforce, exports, read_json_within};
use eno_listings::seller_pdp_refresh::{refresh_seller_pdps, refresh_shop_picture_pdps};
use eno_session::admin::{Caller, Profile};
use eno_trust::{
    compliance_seller_publish_gate::{Match, SellerClaimData, claim_guest_storefront},
    first_onboarding::{OnboardingProfile, Visitor, first_onboarding_effects},
    trust::initial_seller_trust,
};
use js_compat::text::trim;
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::profile::{
    Asked, Auth, MAX_BODY, Refusal, bad, digits, for_profile, has_nul, one_row, picture,
    screen_name, text,
};

const PATH: &str = "/api/profile/account-type";

/// ⛔ Strict: a limiter that is down refuses.
const LIMIT: Limit = Limit {
    bucket: "account-type",
    max: 12,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = move |State(cx): State<Cx>, request: Request| {
        let auth = auth.clone();
        async move { for_profile(cx, &auth, PATH, request, set_account_type).await }
    };
    Router::new().route(PATH, exports().post(post).done())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountType {
    Individual,
    Business,
}

impl AccountType {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Individual => "individual",
            Self::Business => "business",
        }
    }
}

/// What the visitor chose, checked. Without `Debug`: it names a person.
struct Choice {
    account_type: AccountType,
    /// The name sent, or else the one the profile has.
    display_name: Option<String>,
    /// Always there for a business.
    business_name: Option<String>,
    phone: Option<String>,
    legal: Legal,
}

/// What the law asks of a trader. None: not sent, what the shop holds stays.
#[derive(Default)]
struct Legal {
    name: Option<String>,
    address: Option<String>,
    id_number: Option<String>,
}

impl Legal {
    fn is_empty(&self) -> bool {
        self.name.is_none() && self.address.is_none() && self.id_number.is_none()
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct OwnShop {
    id: String,
    legal_name: Option<String>,
    legal_address: Option<String>,
    id_number: Option<String>,
}

async fn set_account_type(asked: Asked) -> Result<Value, Refusal> {
    let Asked {
        cx,
        caller,
        profile,
        request,
    } = asked;
    // The limiter of `route()`, which `next dev` alone skips.
    if cx.config.get("NODE_ENV") != Some("development") {
        enforce(&cx.db, &LIMIT, &profile.id.to_string()).await?;
    }
    let headers = request.headers().clone();
    let ip = request.extensions().get::<ClientIp>().cloned();
    // An unreadable body has no fields, and so no type.
    let body = read_json_within(request, MAX_BODY).await;
    let choice = Choice::read(&body.unwrap_or_default(), &profile)?;
    let own: Option<OwnShop> = sqlx::query_as(
        r#"SELECT id, "legalName", "legalAddress", "idNumber" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(profile.id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    choice.ask_legal(&profile, own.as_ref())?;
    let legal_at = (!choice.legal.is_empty()).then(DbTime::now);
    if let Some(phone) = &choice.phone
        && phone_taken_by_other(&cx.db, phone, Some(profile.id)).await?
    {
        return Err(ApiError::new(code!("phone_taken"), StatusCode::CONFLICT).into());
    }
    if choice.has_nul() {
        return Err(unreadable());
    }
    let account_type = choice.account_type.as_str();
    let db = cx.db.clone();
    let saving = Saving {
        cx,
        caller,
        profile,
        headers,
        ip,
        choice,
        own: own.map(|shop| shop.id),
        legal_at,
    };
    // A business without a shop must not stand there because the visitor left.
    db.run_to_end(saving.run()).await?;
    Ok(json!({ "ok": true, "accountType": account_type }))
}

fn unreadable() -> Refusal {
    bad(code!("invalid_account_type")).into()
}

impl Choice {
    /// In the order of TypeScript, which decides the refusal of a body with several faults.
    fn read(body: &Value, profile: &Profile) -> Result<Self, Refusal> {
        // What JavaScript cannot make a text of counts as a body nobody can read.
        let sent = |name: &str| text(body.get(name)).ok_or_else(unreadable);
        let line = |name: &str, most: f64| -> Result<Option<String>, Refusal> {
            let line = cut_text(trim(&sent(name)?), most);
            Ok(Some(line).filter(|line| !line.is_empty()))
        };
        let stored = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let account_type = match sent("accountType")?.as_str() {
            "individual" => AccountType::Individual,
            "business" => AccountType::Business,
            _ => return Err(unreadable()),
        };
        let name = line("displayName", 80.0)?;
        let business_name = match account_type {
            AccountType::Business => line("businessName", 120.0)?,
            AccountType::Individual => None,
        };
        let phone = Some(normalize_phone(&sent("phone")?)).filter(|phone| !phone.is_empty());
        if account_type == AccountType::Business && business_name.is_none() {
            return Err(bad(code!("business_name_required")).into());
        }
        // Only what was sent: a name from before this rule must not keep its account from choosing.
        for name in [&name, &business_name].into_iter().flatten() {
            screen_name(name)?;
        }
        let legal = Legal {
            name: line("legalName", 160.0)?,
            address: line("legalAddress", 240.0)?,
            id_number: Some(digits(&sent("idNumber")?)).filter(|id| !id.is_empty()),
        };
        // The same length as in the editor of a shop.
        if legal
            .id_number
            .as_ref()
            .is_some_and(|id| !(9..=13).contains(&id.len()))
        {
            return Err(bad(code!("bad_id_number")).into());
        }
        Ok(Self {
            account_type,
            display_name: name.or_else(|| stored(&profile.display_name)),
            business_name,
            phone: phone.or_else(|| stored(&profile.phone)),
            legal,
        })
    }

    /// A person who turns into a business says who they are; what the shop already holds counts. The first choice of all is not asked.
    fn ask_legal(&self, before: &Profile, own: Option<&OwnShop>) -> Result<(), Refusal> {
        let was_person = before.account_type.as_deref() == Some("individual");
        if self.account_type != AccountType::Business || !was_person {
            return Ok(());
        }
        let missing = |sent: &Option<String>, held: Option<&Option<String>>| {
            sent.is_none() && held.and_then(Option::as_deref).is_none_or(str::is_empty)
        };
        let (legal, code) = (&self.legal, |code| Err(bad(code).into()));
        if missing(&legal.name, own.map(|shop| &shop.legal_name)) {
            return code(code!("legal_name_required"));
        }
        if missing(&legal.address, own.map(|shop| &shop.legal_address)) {
            return code(code!("legal_address_required"));
        }
        if missing(&legal.id_number, own.map(|shop| &shop.id_number)) {
            return code(code!("id_number_required"));
        }
        Ok(())
    }

    /// Postgres takes no NUL in a text. A person's legal lines are not written.
    fn has_nul(&self) -> bool {
        let legal = match self.account_type {
            AccountType::Business => [&self.legal.name, &self.legal.address],
            AccountType::Individual => [&None, &None],
        };
        let names = [&self.display_name, &self.business_name];
        let mut lines = names.into_iter().chain(legal).flatten();
        lines.any(|line| has_nul(line))
    }
}

/// Everything after the checks.
struct Saving {
    cx: Cx,
    caller: Arc<Caller>,
    /// As it was read, before the write.
    profile: Profile,
    headers: HeaderMap,
    ip: Option<ClientIp>,
    choice: Choice,
    own: Option<String>,
    /// When the legal lines were given; none were: None.
    legal_at: Option<DbTime>,
}

impl Saving {
    async fn run(self) -> Result<(), Refusal> {
        self.write_profile().await?;
        let shop = match (self.choice.account_type, &self.choice.business_name) {
            (AccountType::Business, Some(name)) => self.open_shop(name).await?,
            _ => self.close_shop().await?,
        };
        let (cx, before) = (&self.cx, &self.profile);
        let account_type = self.choice.account_type.as_str();
        let changed = before.account_type.as_deref() != Some(account_type);
        // Listing pages are kept for 30 days, and they show the seller's legal lines and picture.
        if let Some(shop) = &shop
            && (changed || self.legal_at.is_some())
        {
            refresh_seller_pdps(cx, shop, "accountType.sellerInfo").await;
        }
        if changed {
            refresh_shop_picture_pdps(cx, before.id, picture(before), "accountType.photo").await;
        }
        if before.account_type.as_deref().is_none_or(str::is_empty) {
            let visitor = Visitor {
                headers: &self.headers,
                client_ip: self.ip.as_ref().map_or("unknown", |ClientIp(ip)| ip),
                apple_linked: Box::pin(self.caller.apple_linked()),
            };
            let person = OnboardingProfile {
                id: before.id,
                email: before.email.clone(),
                phone: before.phone.clone(),
                display_name: before.display_name.clone(),
                tos_version: before.tos_version.clone(),
            };
            let phone = self.choice.phone.as_deref();
            first_onboarding_effects(cx, visitor, &person, account_type, phone).await;
        }
        Ok(())
    }

    async fn write_profile(&self) -> Result<(), DbError> {
        let choice = &self.choice;
        // updatedAt: pushed below, after the terms.
        let mut write = QueryBuilder::<Postgres>::new(r#"UPDATE "Profile" SET "accountType" = "#);
        write.push_bind(choice.account_type.as_str());
        write.push(r#", "businessName" = "#);
        write.push_bind(choice.business_name.as_deref());
        write.push(r#", "displayName" = "#);
        write.push_bind(choice.display_name.as_deref());
        // A number the profile has stays.
        let has_phone = self.profile.phone.as_deref().is_some_and(|p| !p.is_empty());
        if let Some(phone) = choice.phone.as_deref().filter(|_| !has_phone) {
            write.push(", phone = ").push_bind(phone);
        }
        // Whoever goes on here agrees to the terms: those in force, not the newest text.
        let now = DbTime::now();
        if let Some((at, version)) = tos_acceptance_stamp(self.profile.tos_version.as_deref(), now)
        {
            write.push(r#", "tosAcceptedAt" = "#).push_bind(at);
            write.push(r#", "tosVersion" = "#).push_bind(version);
        }
        write.push(r#", "updatedAt" = "#).push_bind(now);
        write.push(" WHERE id = ").push_bind(self.profile.id);
        one_row(write.build().execute(self.cx.db.one_write()).await?)
    }

    /// Sees to it that the business has a shop with this name and one public handle, and says which shop.
    async fn open_shop(&self, name: &str) -> Result<Option<String>, Refusal> {
        match &self.own {
            Some(shop) => self.write_shop(shop, name).await?,
            None => self.find_shop(name).await?,
        }
        let (db, me) = (&self.cx.db, self.profile.id);
        let shop: Option<(String, String)> =
            sqlx::query_as(r#"SELECT id, name FROM "Seller" WHERE "ownerId" = $1"#)
                .bind(me)
                .fetch_optional(db)
                .await
                .map_err(DbError::from)?;
        if let Some((id, name)) = &shop {
            consolidate_seller_handle(db, id, Some(name), Some(me)).await;
        }
        Ok(shop.map(|(id, _)| id))
    }

    async fn write_shop(&self, shop: &str, name: &str) -> Result<(), DbError> {
        let mut write = QueryBuilder::<Postgres>::new(r#"UPDATE "Seller" SET name = "#);
        write.push_bind(name);
        let legal = &self.choice.legal;
        for (column, value) in [
            (", phone = ", &self.choice.phone),
            (r#", "legalName" = "#, &legal.name),
            (r#", "legalAddress" = "#, &legal.address),
            (r#", "idNumber" = "#, &legal.id_number),
        ] {
            if let Some(value) = value {
                write.push(column).push_bind(value.as_str());
            }
        }
        if let Some(at) = self.legal_at {
            write.push(r#", "identityUpdatedAt" = "#).push_bind(at);
        }
        write.push(" WHERE id = ").push_bind(shop);
        one_row(write.build().execute(self.cx.db.one_write()).await?)
    }

    /// A guest's shop with the confirmed number of this account, or else a new one.
    async fn find_shop(&self, name: &str) -> Result<(), Refusal> {
        let phone = self.choice.phone.as_deref();
        let guest = match phone {
            Some(phone) => self.guest_shop(phone).await?,
            None => None,
        };
        if guest.is_some() {
            // ⛔ The number comes from the body and proves nothing: a shop with all its listings goes only to who confirmed the number.
            // And no empty shop instead: an account has one, so its real one could never be claimed afterwards.
            let confirmed = self.caller.verified_phone().await;
            if confirmed.is_none() || confirmed.as_deref() != phone {
                let refused = code!("verify_phone_to_claim");
                return Err(ApiError::new(refused, StatusCode::CONFLICT).into());
            }
        }
        let made = match &guest {
            Some(shop) => self.claim_shop(shop, name).await,
            None => self.create_shop(name, phone).await,
        };
        if let Err(error) = made {
            // Mostly another shop with this number. Whatever it was, the shop is made without one.
            tracing::warn!(%error, "a shop is made without its phone");
            self.create_shop(name, None).await?;
        }
        Ok(())
    }

    /// The shop with this number that nobody owns.
    async fn guest_shop(&self, phone: &str) -> Result<Option<String>, DbError> {
        Ok(
            sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE phone = $1 AND "ownerId" IS NULL"#)
                .bind(phone)
                .fetch_optional(&self.cx.db)
                .await?,
        )
    }

    async fn claim_shop(&self, shop: &str, name: &str) -> Result<(), DbError> {
        let legal = &self.choice.legal;
        let data = SellerClaimData {
            name: Some(name.to_owned()),
            legal_name: legal.name.clone(),
            legal_address: legal.address.clone(),
            id_number: legal.id_number.clone(),
            identity_updated_at: self.legal_at,
        };
        let me = self.profile.id;
        let claim = claim_guest_storefront(&self.cx, Match::Id(shop), me, data, None).await?;
        // Somebody else was faster. If that was this account in another tab, it has its shop.
        if !claim.claimed && shop_of(&self.cx.db, me).await?.is_none() {
            self.create_shop(name, None).await?;
        }
        Ok(())
    }

    async fn create_shop(&self, name: &str, phone: Option<&str>) -> Result<(), DbError> {
        let (db, me) = (&self.cx.db, self.profile.id);
        // Not the column's own default.
        let trust = initial_seller_trust(db, Some(me)).await?;
        let legal = &self.choice.legal;
        sqlx::query(
            r#"INSERT INTO "Seller" (id, name, "ownerId", phone, "legalName", "legalAddress", "idNumber", "identityUpdatedAt", "responseRate",
                 "trustScore", "trustTier", "memberSince") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 100, $9, $10, $11)"#,
        )
        .bind(cuid())
        .bind(name)
        .bind(me)
        .bind(phone)
        .bind(&legal.name)
        .bind(&legal.address)
        .bind(&legal.id_number)
        .bind(self.legal_at)
        .bind(trust.trust_score)
        .bind(&trust.trust_tier)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        Ok(())
    }

    /// The person gets a handle of their own again. ⛔ The pages for keys and webhooks are a business's, so what the owner can no longer see is
    /// switched off: at every save, because one that failed here must be made good by the next.
    async fn close_shop(&self) -> Result<Option<String>, DbError> {
        let (db, me) = (&self.cx.db, self.profile.id);
        let shop = shop_of(db, me).await?;
        let name = self.choice.display_name.as_deref();
        revert_to_personal_handle(db, me, shop.as_deref(), name).await;
        if let Some(shop) = shop.clone() {
            let now = DbTime::now();
            db.transaction(move |tx| {
                Box::pin(async move {
                    sqlx::query(
                        r#"UPDATE "ApiKey" SET "revokedAt" = $2 WHERE "sellerId" = $1 AND "revokedAt" IS NULL"#,
                    )
                    .bind(&shop)
                    .bind(now)
                    .execute(&mut **tx)
                    .await?;
                    sqlx::query(
                        r#"UPDATE "WebhookEndpoint" SET enabled = false WHERE "sellerId" = $1 AND enabled"#,
                    )
                    .bind(&shop)
                    .execute(&mut **tx)
                    .await?;
                    Ok::<_, DbError>(())
                })
            })
            .await?;
        }
        Ok(shop)
    }
}

async fn shop_of(db: &Db, me: Uuid) -> Result<Option<String>, DbError> {
    Ok(
        sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(me)
            .fetch_optional(db)
            .await?,
    )
}

#[cfg(test)]
#[path = "profile_tests.rs"]
pub(super) mod tests;

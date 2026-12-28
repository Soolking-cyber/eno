//! `src/lib/desk-operator.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! Who may work the cases of a service desk. The account that owns the desk's storefront works that desk and no other, and only the cases
//! whose conversation the desk answers; an eno admin works every case. All of it fails closed. Not for the admin console, disputes,
//! reports or enforcement: this says nothing beyond the desk's own cases.
//!
//! `email` is always the address the auth server confirmed for this session, never one read from a cookie or a token.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::Config;
use eno_core::trips_dm_thread::{get_trip_desk, trip_desk_owner_emails};
use eno_core::visa_shop::{visa_shop_owner_emails, visa_shop_seller};
use eno_db::{Db, DbError, sqlx};
use js_compat::text::{to_lower_case, trim};
use uuid::Uuid;

/// `VisaDeskScope` and `TripDeskScope`, one shape: whose cases the session may work.
#[derive(Clone, PartialEq, Eq)]
pub enum DeskScope {
    /// An admin: every case, also one that was never tied to a conversation.
    All { operator: String },
    /// A partner: the cases whose conversation this profile answers.
    Desk {
        operator: String,
        desk_profile_id: Uuid,
    },
}

/// The operator is an address: it does not reach a log.
impl std::fmt::Debug for DeskScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::All { .. } => "All",
            Self::Desk { .. } => "Desk",
        })
    }
}

impl DeskScope {
    /// The operator's address, in lower case.
    #[must_use]
    pub fn operator(&self) -> &str {
        match self {
            Self::All { operator } | Self::Desk { operator, .. } => operator,
        }
    }
}

/// `isAdminEmail` for an address in lower case.
fn is_admin(cfg: &Config, email: &str) -> bool {
    cfg.get("ADMIN_EMAILS")
        .unwrap_or_default()
        .split(',')
        .any(|admin| to_lower_case(trim(admin)) == email)
}

/// Whoever may see the desk's cases, before the desk's own profile is looked up.
enum Asks {
    Admin(String),
    Owner(String),
}

fn asks(cfg: &Config, owners: &[String], email: Option<&str>) -> Option<Asks> {
    let email = to_lower_case(email.filter(|email| !email.is_empty())?);
    if is_admin(cfg, &email) {
        Some(Asks::Admin(email))
    } else {
        // An empty list is nobody.
        owners.contains(&email).then_some(Asks::Owner(email))
    }
}

/// `getVisaDeskScope`. `None`: no session, not an operator of this desk, or a desk without a storefront.
///
/// The support account is an admin and the desk's owner at once. Out of `ADMIN_EMAILS` it would silently get the narrow scope and lose
/// every old case without a conversation.
pub async fn visa_desk_scope(db: &Db, cfg: &Config, email: Option<&str>) -> Option<DeskScope> {
    match asks(cfg, &visa_shop_owner_emails(cfg), email)? {
        Asks::Admin(operator) => Some(DeskScope::All { operator }),
        Asks::Owner(operator) => {
            let owner = visa_shop_seller(db, cfg).await?.owner_id?;
            let desk_profile_id = Uuid::parse_str(&owner).ok()?;
            Some(DeskScope::Desk {
                operator,
                desk_profile_id,
            })
        }
    }
}

/// `getTripDeskScope`, the same for the trip desk.
pub async fn trip_desk_scope(db: &Db, cfg: &Config, email: Option<&str>) -> Option<DeskScope> {
    let owners = trip_desk_owner_emails(cfg.get("TRIP_DESK_OWNER_EMAIL"));
    match asks(cfg, &owners, email)? {
        Asks::Admin(operator) => Some(DeskScope::All { operator }),
        Asks::Owner(operator) => Some(DeskScope::Desk {
            operator,
            desk_profile_id: get_trip_desk(db, &owners).await?.owner_id,
        }),
    }
}

/// `tripRequestInScope`: whether this desk answers the request. False for an unknown request and for one without a conversation; an admin
/// gets true without a look at the database.
///
/// # Errors
/// When a query fails.
pub async fn trip_request_in_scope(db: &Db, id: &str, s: &DeskScope) -> Result<bool, DbError> {
    let DeskScope::Desk {
        desk_profile_id, ..
    } = s
    else {
        return Ok(true);
    };
    // Postgres refuses a text with a NUL; no request has such an id.
    if id.is_empty() || id.contains('\0') {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TripAssistanceRequest" t JOIN "Conversation" c ON c.id = t."conversationId"
            WHERE t.id = $1 AND t."conversationId" <> '' AND c."sellerProfileId" = $2)"#,
    )
    .bind(id)
    .bind(desk_profile_id)
    .fetch_one(db)
    .await?)
}

/// `tripDeskOperatorFor`: the gate for one trip request, the operator's address or `None`.
///
/// # Errors
/// When the look at the request fails.
pub async fn trip_desk_operator_for(
    db: &Db,
    cfg: &Config,
    email: Option<&str>,
    id: &str,
) -> Result<Option<String>, DbError> {
    let Some(scope) = trip_desk_scope(db, cfg, email).await else {
        return Ok(None);
    };
    let mine = trip_request_in_scope(db, id, &scope).await?;
    Ok(mine.then(|| scope.operator().to_owned()))
}

#[cfg(test)]
#[path = "desk_operator_tests.rs"]
mod tests;

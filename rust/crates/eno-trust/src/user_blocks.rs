//! `src/lib/user-blocks.ts`; unit `shared:lib#64`, note `shared-lib-64.md`.
//!
//! Who does not want to hear from whom. A block of a person hides both from each other; a block of a shop nobody runs only hides its
//! listings. Staff can neither block nor be blocked by a person's block: support must stay reachable.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_base::app_review_gates::{Gate, Gates};
use eno_base::unsubscribe_token::derived_key;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbError, DbTime, cuid, sqlx};
use eno_session::admin::AdminEmails;
use hmac::{Hmac, Mac};
use js_compat::base64;
use sha2::Sha256;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockSurface {
    Chat,
    Storefront,
    Listing,
    Settings,
}

impl BlockSurface {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Storefront => "storefront",
            Self::Listing => "listing",
            Self::Settings => "settings",
        }
    }
}

/// Where the block was made, for the note to the admins.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockContext {
    pub surface: BlockSurface,
    pub conversation_id: Option<String>,
    pub seller_id: Option<String>,
    pub listing_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum BlockError {
    #[error("the SellerBlock table does not exist yet — run scripts/seller-blocks-ddl.mjs")]
    SellerBlocksMissing,
    #[error("block handle key is not configured")]
    HandleKeyMissing,
    #[error(transparent)]
    Db(#[from] DbError),
}

/// The switch `ugc-safety`: while it is off nothing is hidden.
#[must_use]
pub fn blocking_on(config: &Config) -> bool {
    let gates = config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    Gates::parse(gates.unwrap_or_default()).on(Gate::UgcSafety)
}

/// The two people, if the question makes sense at all.
fn pair(ctx: &Cx, a: Option<Uuid>, b: Option<Uuid>) -> Option<(Uuid, Uuid)> {
    let (a, b) = (a?, b?);
    (a != b && blocking_on(&ctx.config)).then_some((a, b))
}

pub async fn is_blocked_between(
    ctx: &Cx,
    a: Option<Uuid>,
    b: Option<Uuid>,
) -> Result<bool, DbError> {
    Ok(block_state_between(ctx, a, b).await? != BlockState::None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockState {
    None,
    Mine,
    Theirs,
}

pub async fn block_state_between(
    ctx: &Cx,
    me: Option<Uuid>,
    other: Option<Uuid>,
) -> Result<BlockState, DbError> {
    let Some((me, other)) = pair(ctx, me, other) else {
        return Ok(BlockState::None);
    };
    let blockers: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT "blockerProfileId" FROM "ForumUserBlock"
            WHERE ("blockerProfileId" = $1 AND "blockedProfileId" = $2) OR ("blockerProfileId" = $2 AND "blockedProfileId" = $1)"#,
    )
    .bind(me)
    .bind(other)
    .fetch_all(&ctx.db)
    .await?;
    if blockers.is_empty()
        || is_staff_profile(ctx, me).await?
        || is_staff_profile(ctx, other).await?
    {
        return Ok(BlockState::None);
    }
    Ok(if blockers.contains(&me) {
        BlockState::Mine
    } else {
        BlockState::Theirs
    })
}

/// In no order. Staff are left out, and staff have nobody blocked.
pub async fn profiles_blocked_by(ctx: &Cx, me: Uuid) -> Result<Vec<Uuid>, DbError> {
    if !blocking_on(&ctx.config) {
        return Ok(Vec::new());
    }
    let mut blocked: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT "blockedProfileId" FROM "ForumUserBlock" WHERE "blockerProfileId" = $1 ORDER BY "blockedProfileId""#,
    )
    .bind(me)
    .fetch_all(&ctx.db)
    .await?;
    if blocked.is_empty() {
        return Ok(blocked);
    }
    let mut people = blocked.clone();
    people.push(me);
    let people: Vec<(Uuid, Option<String>)> =
        sqlx::query_as(r#"SELECT id, email FROM "Profile" WHERE id = ANY($1)"#)
            .bind(people)
            .fetch_all(&ctx.db)
            .await?;
    let admins = AdminEmails::from_config(&ctx.config);
    let staff: HashSet<Uuid> = people
        .into_iter()
        .filter(|(_, email)| admins.contains(email.as_deref()))
        .map(|(id, _)| id)
        .collect();
    if staff.contains(&me) {
        return Ok(Vec::new());
    }
    blocked.retain(|id| !staff.contains(id));
    Ok(blocked)
}

pub async fn blocked_conversation_ids(ctx: &Cx, me: Uuid) -> Result<Vec<String>, DbError> {
    let blocked = profiles_blocked_by(ctx, me).await?;
    if blocked.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(
        r#"SELECT id FROM "Conversation" WHERE ("buyerProfileId" = $1 AND "sellerProfileId" = ANY($2))
            OR ("sellerProfileId" = $1 AND "buyerProfileId" = ANY($2)) ORDER BY id"#,
    )
    .bind(me)
    .bind(blocked)
    .fetch_all(&ctx.db)
    .await?)
}

pub async fn is_staff_profile(ctx: &Cx, id: Uuid) -> Result<bool, DbError> {
    let email: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT email FROM "Profile" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&ctx.db)
            .await?;
    Ok(AdminEmails::from_config(&ctx.config).contains(email.flatten().as_deref()))
}

const HANDLE_CHARS: usize = 22;

/// What a visitor's list of blocks names a person by, so that it never shows an account id. The key comes from the same secret as in
/// TypeScript, or a handle from one app would not be found by the other.
#[derive(Clone)]
pub struct BlockHandles(Hmac<Sha256>);

impl std::fmt::Debug for BlockHandles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockHandles")
    }
}

impl BlockHandles {
    #[must_use]
    pub fn from_config(config: &Config) -> Option<Self> {
        let secret = config
            .get("SUPABASE_SECRET_KEY")
            .or_else(|| config.get("CRON_SECRET"))?;
        derived_key(
            secret.as_bytes(),
            b"eno-user-block-v1",
            b"block-list-handle",
        )
        .map(Self)
    }

    fn of(&self, blocker: Uuid, what: &str) -> String {
        let mut mac = self.0.clone();
        mac.update(blocker.to_string().as_bytes());
        mac.update(b":");
        mac.update(what.as_bytes());
        let mut handle = base64::encode_url(&mac.finalize().into_bytes());
        handle.truncate(HANDLE_CHARS);
        handle
    }

    #[must_use]
    pub fn person(&self, blocker: Uuid, blocked: Uuid) -> String {
        self.of(blocker, &blocked.to_string())
    }

    #[must_use]
    pub fn shop(&self, blocker: Uuid, seller_id: &str) -> String {
        self.of(blocker, &format!("shop:{seller_id}"))
    }
}

#[must_use]
pub fn is_block_handle(handle: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    handle.len() == HANDLE_CHARS && handle.bytes().all(known)
}

/// In constant time.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |all, (a, b)| all | (a ^ b))
            == 0
}

/// Takes back the block a handle names. False: no such block among the newest thousand of each kind.
pub async fn unblock_by_handle(ctx: &Cx, blocker: Uuid, handle: &str) -> Result<bool, BlockError> {
    let handles = BlockHandles::from_config(&ctx.config).ok_or(BlockError::HandleKeyMissing)?;
    if !is_block_handle(handle) {
        return Ok(false);
    }
    let people: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT "blockedProfileId" FROM "ForumUserBlock" WHERE "blockerProfileId" = $1
            ORDER BY "createdAt" DESC, "blockedProfileId" LIMIT 1000"#,
    )
    .bind(blocker)
    .fetch_all(&ctx.db)
    .await
    .map_err(DbError::from)?;
    let hit = people
        .into_iter()
        .find(|id| same(&handles.person(blocker, *id), handle));
    if let Some(blocked) = hit {
        delete_person_block(&ctx.db, blocker, blocked).await?;
        return Ok(true);
    }
    let shops = blocked_shops(&ctx.db, blocker).await?;
    let hit = shops
        .into_iter()
        .find(|id| same(&handles.shop(blocker, id), handle));
    let Some(shop) = hit else {
        return Ok(false);
    };
    delete_shop_block(&ctx.db, blocker, &shop).await?;
    Ok(true)
}

/// The newest thousand. None while the table is not there.
async fn blocked_shops(db: &Db, blocker: Uuid) -> Result<Vec<String>, DbError> {
    let shops = sqlx::query_scalar(
        r#"SELECT "sellerId" FROM "SellerBlock" WHERE "blockerProfileId" = $1 ORDER BY "createdAt" DESC, "sellerId" LIMIT 1000"#,
    )
    .bind(blocker)
    .fetch_all(db)
    .await
    .map_err(DbError::from);
    match shops {
        Err(error) if is_missing_table(&error) => Ok(Vec::new()),
        other => other,
    }
}

async fn delete_shop_block(db: &Db, blocker: Uuid, seller_id: &str) -> Result<(), DbError> {
    sqlx::query(r#"DELETE FROM "SellerBlock" WHERE "blockerProfileId" = $1 AND "sellerId" = $2"#)
        .bind(blocker)
        .bind(seller_id)
        .execute(db.one_write())
        .await?;
    Ok(())
}

const NOTE_ONCE: Duration = Duration::from_secs(24 * 60 * 60);

/// Blocks a person or takes it back. A new block leaves a note for the admins, one a day for the same two people.
pub async fn set_user_block(
    ctx: &Cx,
    blocker: Uuid,
    blocked: Uuid,
    on: bool,
    context: &BlockContext,
) -> Result<(), BlockError> {
    if !on {
        return Ok(delete_person_block(&ctx.db, blocker, blocked).await?);
    }
    let new = sqlx::query(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId", "createdAt") VALUES ($1, $2, $3) ON CONFLICT DO NOTHING"#,
    )
    .bind(blocker)
    .bind(blocked)
    .bind(DbTime::now())
    .execute(ctx.db.one_write())
    .await
    .map_err(DbError::from)?;
    if new.rows_affected() == 0 {
        return Ok(());
    }
    let (message, url) = person_note(blocker, blocked, context);
    let key = format!("user-block-note:{blocker}:{blocked}");
    file_block_note(&ctx.db, &key, blocker, &message, &url).await;
    Ok(())
}

fn given(id: &Option<String>) -> Option<&str> {
    id.as_deref().filter(|id| !id.is_empty())
}

fn person_note(blocker: Uuid, blocked: Uuid, c: &BlockContext) -> (String, String) {
    let surface = c.surface.as_str();
    let place = match (
        given(&c.conversation_id),
        given(&c.listing_id),
        given(&c.seller_id),
    ) {
        (Some(conversation), ..) => format!(" in conversation {conversation}"),
        // Without a shop the TypeScript writes the word it has for "none" there.
        (None, Some(listing), _) => {
            let shop = c.seller_id.as_deref().unwrap_or("undefined");
            format!(" from listing {listing} (shop {shop})")
        }
        (None, None, Some(seller)) => format!(" from storefront {seller}"),
        (None, None, None) => String::new(),
    };
    let message = format!(
        "[user block] Profile {blocker} blocked profile {blocked} ({surface}){place}. Review the exchange and their content; a block alone is not a report. Accounts: /admin/users/{blocker} · /admin/users/{blocked}"
    );
    let url = match given(&c.conversation_id) {
        Some(conversation) => format!("/admin/conversation/{conversation}"),
        None => format!("/admin/users/{blocked}"),
    };
    (message, url)
}

fn shop_note(blocker: Uuid, seller_id: &str, c: &BlockContext) -> (String, String) {
    let surface = c.surface.as_str();
    let listing = given(&c.listing_id);
    let place = listing.map_or_else(String::new, |id| format!(" from listing {id}"));
    let message = format!(
        "[shop block] Profile {blocker} blocked shop {seller_id} ({surface}){place} — a shop no member runs (imported, partner or eno's own). Its listings are hidden from this user. Review the shop's content; a block alone is not a report. Account: /admin/users/{blocker}"
    );
    let url = match listing {
        Some(id) => format!("/listings/{id}"),
        None => format!("/sellers/{seller_id}"),
    };
    (message, url)
}

/// Never fails the block. If the store of keys is down the note is written all the same; if the note fails its key is given back.
async fn file_block_note(db: &Db, key: &str, profile: Uuid, message: &str, url: &str) {
    let claimed = match db.kv().set_if_absent(key, &1, Some(NOTE_ONCE)).await {
        Ok(false) => return,
        Ok(true) => true,
        Err(error) => {
            tracing::error!(op = "user-blocks.noteDedupe", %error, "a block note");
            false
        }
    };
    let written = sqlx::query(
        r#"INSERT INTO "Feedback" (id, kind, message, "profileId", url, status, "createdAt") VALUES ($1, 'other', $2, $3, $4, 'open', $5)"#,
    )
    .bind(cuid())
    .bind(message)
    .bind(profile)
    .bind(url)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await;
    if let Err(error) = written {
        tracing::error!(op = "user-blocks.notify", error = %DbError::from(error), "a block note");
        if claimed && let Err(error) = db.kv().delete(key).await {
            tracing::error!(op = "user-blocks.noteRelease", %error, "a block note");
        }
    }
}

/// Blocks a shop nobody of the members runs. `note`: whether the admins hear of a new one.
pub async fn set_seller_block(
    ctx: &Cx,
    blocker: Uuid,
    seller_id: &str,
    on: bool,
    context: &BlockContext,
    note: bool,
) -> Result<(), BlockError> {
    let missing = |error: DbError| {
        if is_missing_table(&error) {
            BlockError::SellerBlocksMissing
        } else {
            BlockError::Db(error)
        }
    };
    if !on {
        let done = delete_shop_block(&ctx.db, blocker, seller_id).await;
        return done.map_err(missing);
    }
    let new = sqlx::query(
        r#"INSERT INTO "SellerBlock" ("blockerProfileId", "sellerId", "createdAt") VALUES ($1, $2, $3) ON CONFLICT DO NOTHING"#,
    )
    .bind(blocker)
    .bind(seller_id)
    .bind(DbTime::now())
    .execute(ctx.db.one_write())
    .await
    .map_err(|error| missing(error.into()))?;
    if new.rows_affected() == 0 || !note {
        return Ok(());
    }
    let (message, url) = shop_note(blocker, seller_id, context);
    let key = format!("seller-block-note:{blocker}:{seller_id}");
    file_block_note(&ctx.db, &key, blocker, &message, &url).await;
    Ok(())
}

/// The person and every shop of theirs. Where the table of shops is not there yet, the person alone.
pub async fn delete_person_block(db: &Db, blocker: Uuid, blocked: Uuid) -> Result<(), DbError> {
    const PERSON: &str =
        r#"DELETE FROM "ForumUserBlock" WHERE "blockerProfileId" = $1 AND "blockedProfileId" = $2"#;
    let both: Result<(), DbError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                sqlx::query(PERSON)
                    .bind(blocker)
                    .bind(blocked)
                    .execute(&mut **tx)
                    .await?;
                sqlx::query(
                    r#"DELETE FROM "SellerBlock" WHERE "blockerProfileId" = $1 AND "sellerId" IN (SELECT id FROM "Seller" WHERE "ownerId" = $2)"#,
                )
                .bind(blocker)
                .bind(blocked)
                .execute(&mut **tx)
                .await?;
                Ok(())
            })
        })
        .await;
    match both {
        Err(error) if is_missing_table(&error) => {
            sqlx::query(PERSON)
                .bind(blocker)
                .bind(blocked)
                .execute(db.one_write())
                .await?;
            Ok(())
        }
        other => other,
    }
}

/// A shop without an owner, or of staff: only its listings can be hidden.
pub async fn is_shop_only_block(ctx: &Cx, owner_id: Option<Uuid>) -> Result<bool, DbError> {
    match owner_id {
        Some(owner) => is_staff_profile(ctx, owner).await,
        None => Ok(true),
    }
}

/// The shops whose listings `me` does not see: the blocked shops, newest first, then those bought from that a blocked person runs.
pub async fn hidden_seller_ids_for(ctx: &Cx, me: Uuid) -> Result<Vec<String>, DbError> {
    if !blocking_on(&ctx.config) {
        return Ok(Vec::new());
    }
    let people = profiles_blocked_by(ctx, me).await?;
    let mut shops = blocked_shops(&ctx.db, me).await?;
    if !people.is_empty() {
        let bought: Vec<String> = sqlx::query_scalar(
            r#"SELECT DISTINCT "sellerId" FROM "Conversation" WHERE "buyerProfileId" = $1 AND "sellerProfileId" = ANY($2) ORDER BY 1"#,
        )
        .bind(me)
        .bind(people)
        .fetch_all(&ctx.db)
        .await?;
        shops.extend(bought);
    }
    let mut seen = HashSet::new();
    shops.retain(|id| seen.insert(id.clone()));
    Ok(shops)
}

#[must_use]
pub fn is_missing_table(e: &DbError) -> bool {
    e.sqlstate().as_deref() == Some("42P01")
}

#[cfg(test)]
#[path = "user_blocks_tests.rs"]
mod tests;

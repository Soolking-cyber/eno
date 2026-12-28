//! `src/lib/core/listing-tombstone.ts`; unit `shared:lib/core#3`, note `shared-lib_core-3.md`.
//!
//! What stands in the place of every `DELETE FROM "Listing"` a person can cause. Who removed a listing and why is only in the audit log.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::listing_image::{ObjectKey, listing_object_key};
use eno_base::listing_removed::LISTING_REMOVED;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, Tx};
use js_compat::{json, text};
use serde_json::{Map, Value};
use sqlx::QueryBuilder;
#[cfg(test)]
use tests::stand_in::{append_audit, write_tombstones};

#[cfg(not(test))]
use crate::compliance_audit::append_audit;
use crate::compliance_audit::{ActorType, AuditInput, SubjectType};
#[cfg(not(test))]
use crate::storage_tombstones::write_tombstones;
use crate::storage_tombstones::{TombstoneReason, TombstoneRef};

#[derive(Clone, Debug, PartialEq)]
pub enum RemovalActor {
    Seller {
        profile_id: Option<String>,
        seller_id: String,
    },
    Moderator {
        email: String,
    },
    Admin {
        email: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalReason {
    SellerDeleted,
    ModerationRejected,
    AdminRemoved,
}

impl RemovalReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SellerDeleted => "seller_deleted",
            Self::ModerationRejected => "moderation_rejected",
            Self::AdminRemoved => "admin_removed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedRow {
    pub id: String,
    pub seller_id: String,
    pub brand_slug: Option<String>,
    pub prior_status: String,
    /// None once blanked.
    pub video: Option<String>,
    /// Only of a blanked row: our own files it named, for the caller to delete at once.
    pub scrubbed_media: Option<Vec<String>>,
}

/// What must also hold, checked by the statement that writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalGuard {
    NoOpenReport,
}

impl RemovalGuard {
    /// Follows a WHERE over `"Listing" l`.
    const fn and(self) -> &'static str {
        match self {
            Self::NoOpenReport => {
                r#" AND NOT EXISTS (SELECT 1 FROM "Report" r WHERE r."listingId" = l.id AND r.status = 'open')"#
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TombstoneOptions {
    pub actor: RemovalActor,
    pub reason: RemovalReason,
    /// A moderator's words, for the audit log.
    pub note: Option<String>,
    /// Only when a seller deletes: the partner's id may then be used for a new listing. After a moderator's removal the next import of the
    /// same goods must find the tombstone.
    pub release_external_id: bool,
    pub guard: Option<RemovalGuard>,
    /// Also blanks what describes a person ([`PERSONAL_SCRUB_SET`]) and queues their files for deletion: an erasure.
    pub scrub: Option<TombstoneReason>,
}

/// `PERSONAL_SCRUB_DATA`, for the SET of an UPDATE of `"Listing"`: a teacher's listing is their profile, so its tombstone keeps only that
/// there was one. ⚠️ A new column that can hold something about a person belongs here.
pub const PERSONAL_SCRUB_SET: &str = r#"title = '[removed]', "titleVi" = NULL, description = '', "descriptionVi" = NULL, images = '[]',
    video = NULL, "searchText" = '', "facetTokens" = NULL, attributes = NULL, model = NULL, location = '', district = NULL, lat = NULL,
    lng = NULL, "verificationMethod" = NULL, "verifiedAt" = NULL, "verifiedBy" = NULL, "verificationNotes" = NULL, "soldPlatform" = NULL,
    "soldToProfileId" = NULL, "saleBuyerHistory" = NULL, "identityMarkNotice" = NULL"#;

/// `mediaUrlsOf` with the bucket and key of each: our own files among a row's pictures and its video. `host`: `NEXT_PUBLIC_SUPABASE_URL`.
#[must_use]
pub fn media_objects_of(images: Option<&str>, video: Option<&str>, host: &str) -> Vec<ObjectKey> {
    let host = host.trim_end_matches('/');
    let images = images.filter(|images| !images.is_empty()).map(json::parse);
    let mut urls = match images {
        Some(Ok(Value::Array(items))) => items,
        _ => Vec::new(),
    };
    urls.extend(video.map(Value::from));
    urls.iter()
        .filter_map(Value::as_str)
        .filter_map(|url| listing_object_key(url, host))
        .collect()
}

#[must_use]
pub fn media_urls_of(images: Option<&str>, video: Option<&str>, host: &str) -> Vec<String> {
    let objects = media_objects_of(images, video, host).into_iter();
    objects.map(|object| object.url).collect()
}

#[derive(sqlx::FromRow)]
struct Before {
    id: String,
    status: String,
    verified: bool,
    external_id: Option<String>,
    seller_id: String,
    brand_slug: Option<String>,
    video: Option<String>,
    images: String,
}

impl TombstoneOptions {
    fn detail(&self, row: &Before) -> Value {
        let by = match self.actor {
            RemovalActor::Seller { .. } => "seller",
            RemovalActor::Moderator { .. } => "moderator",
            RemovalActor::Admin { .. } => "admin",
        };
        let mut detail = Map::new();
        let mut put = |name: &str, value: Value| detail.insert(name.to_owned(), value);
        put("by", by.into());
        put("reason", self.reason.as_str().into());
        put("priorStatus", row.status.as_str().into());
        put("priorVerified", row.verified.into());
        put("sellerId", row.seller_id.as_str().into());
        if let Some(id) = row.external_id.as_deref().filter(|id| !id.is_empty()) {
            put("externalId", id.into());
        }
        if let Some(note) = self.note.as_deref().filter(|note| !note.is_empty()) {
            put("note", text::utf16_truncate(note, 500).into());
        }
        if self.scrub.is_some() {
            put("personalDataScrubbed", true.into());
        }
        Value::Object(detail)
    }
}

/// Marks the rows removed, in the caller's transaction and with their audit rows. A row that is removed already, or that nobody has, is
/// passed over: the answer names those this call changed, and only they get what follows a removal (counts, pages, search, webhooks).
///
/// The audit rows come last: their lock is held to the end of the transaction.
pub async fn tombstone_listings_tx(
    cx: &Cx,
    tx: &mut Tx<'_>,
    ids: &[String],
    o: &TombstoneOptions,
) -> Result<Vec<RemovedRow>, Error> {
    let unique: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    if unique.is_empty() {
        return Ok(Vec::new());
    }
    let guard = o.guard.map_or("", RemovalGuard::and);
    let mut read = QueryBuilder::new(
        r#"SELECT l.id, l.status, l.verified, l."externalId" AS external_id, l."sellerId" AS seller_id, l."brandSlug" AS brand_slug,
                  l.video, l.images
           FROM "Listing" l WHERE l.status <> "#,
    );
    read.push_bind(LISTING_REMOVED).push(" AND l.id = ANY(");
    read.push_bind(unique.into_iter().collect::<Vec<_>>());
    read.push(")").push(guard).push(" ORDER BY l.id");
    let before: Vec<Before> = read
        .build_query_as()
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
    if before.is_empty() {
        return Ok(Vec::new());
    }

    let mut write = QueryBuilder::new(
        r#"UPDATE "Listing" l SET verified = false, "identityHold" = false, featured = false, "updatedAt" = "#,
    );
    write.push_bind(DbTime::now()).push(", status = ");
    write.push_bind(LISTING_REMOVED);
    if o.release_external_id {
        write.push(r#", "externalId" = NULL"#);
    }
    if o.scrub.is_some() {
        write.push(", ").push(PERSONAL_SCRUB_SET);
    }
    write.push(" WHERE l.status <> ").push_bind(LISTING_REMOVED);
    write.push(" AND l.id = ANY(");
    write.push_bind(before.iter().map(|row| row.id.as_str()).collect::<Vec<_>>());
    write.push(")").push(guard).push(" RETURNING l.id");
    let done: Vec<String> = write
        .build_query_scalar()
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
    let done: HashSet<String> = done.into_iter().collect();

    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("");
    let mut removed = Vec::new();
    let mut files = Vec::new();
    let changed: Vec<Before> = before
        .into_iter()
        .filter(|row| done.contains(&row.id))
        .collect();
    for row in &changed {
        let media = o
            .scrub
            .map(|_| media_objects_of(Some(&row.images), row.video.as_deref(), host));
        files.extend(media.iter().flatten().map(|object| TombstoneRef {
            bucket: object.bucket.to_owned(),
            path: object.key.clone(),
        }));
        removed.push(RemovedRow {
            id: row.id.clone(),
            seller_id: row.seller_id.clone(),
            brand_slug: row.brand_slug.clone(),
            prior_status: row.status.clone(),
            video: row.video.clone().filter(|_| o.scrub.is_none()),
            scrubbed_media: media.map(|media| media.into_iter().map(|object| object.url).collect()),
        });
    }
    // With the blanking, not after it: once the row is blank nothing else remembers these files.
    if let Some(reason) = o.scrub.filter(|_| !files.is_empty()) {
        let none = Value::Object(Map::new());
        write_tombstones(cx, tx, &files, &reason, DbTime::now(), &none).await?;
    }
    let (actor_type, actor_id) = match &o.actor {
        RemovalActor::Seller {
            profile_id,
            seller_id,
        } => {
            let id = profile_id.clone();
            (
                ActorType::User,
                id.unwrap_or_else(|| format!("seller:{seller_id}")),
            )
        }
        RemovalActor::Moderator { email } | RemovalActor::Admin { email } => {
            (ActorType::Admin, email.clone())
        }
    };
    for row in &changed {
        let detail = o.detail(row);
        let audit = AuditInput {
            actor_type,
            actor_id: Some(&actor_id),
            actor_ip: None,
            action: "listing.removed",
            subject_type: SubjectType::Listing,
            subject_id: &row.id,
            detail: &detail,
            legal_basis: Some(LegalBasisKey::EcommerceLaw),
        };
        append_audit(tx, audit).await?;
    }
    Ok(removed)
}

#[cfg(test)]
#[path = "listing_tombstone_tests.rs"]
pub(crate) mod tests;

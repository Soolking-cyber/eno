//! `src/lib/listing-photo-refusal.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
//!
//! For the forms: a photo that two models refused already is refused while the seller still stands in front of it. Nothing is read anew.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::listing_image::listing_object_key;
use eno_base::publish_guard::{PublishBlockCode, PublishBlocked};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, sqlx};
use futures_util::{StreamExt, stream};
use js_compat::json;
use serde_json::Value;
use uuid::Uuid;

use crate::ai_guard::PhotoCheckLane;
use crate::listing_photo_check::{ExemptInput, Refused, flyer_rule_for, photo_check_exempt};
use crate::listing_photo_desk::is_photo_desk_seller;
use crate::listing_photo_hooks::photo_rules_live;
use crate::listing_photo_verdict::{
    Source, Verdict, VerdictOptions, listing_photo_verdict, photo_overridden,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedRefusal {
    pub url: String,
    pub rule: Refused,
}

/// What is about to be saved.
#[derive(Clone, Copy, Debug, Default)]
pub struct Screened<'a> {
    pub category: &'a str,
    pub subcategory: Option<&'a str>,
    pub seller_id: &'a str,
    pub listing_id: Option<&'a str>,
    /// `Listing.images` as it is stored now.
    pub existing: Option<&'a str>,
}

/// The name of a photo of ours in the bucket of listing photos.
pub(crate) fn photo_key(config: &Config, url: &str) -> Option<String> {
    let host = config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or_default();
    listing_object_key(url, host.trim_end_matches('/'))
        .filter(|object| object.bucket == "listings")
        .map(|object| object.key)
}

const AT_ONCE: usize = 4;

/// In the order of the photos.
pub async fn confirmed_photo_refusals(
    ctx: &Cx,
    images: &[String],
    category: &str,
    listing_id: Option<&str>,
) -> Vec<ConfirmedRefusal> {
    let one = |url: &'_ String| {
        let url = url.clone();
        async move {
            let key = photo_key(&ctx.config, &url)?;
            let source = Source {
                key: Some(key.clone()),
                ..Source::default()
            };
            let options = VerdictOptions {
                cache_only: true,
                ..VerdictOptions::new(PhotoCheckLane::Pass, flyer_rule_for(category))
            };
            let Verdict::Refused {
                rule,
                confirmed: true,
                ..
            } = listing_photo_verdict(ctx, source, options).await
            else {
                return None;
            };
            if let Some(listing) = listing_id.filter(|id| !id.is_empty()) {
                // Not to know whether an admin allowed it is no reason to refuse.
                match photo_overridden(&ctx.db, listing, &key).await {
                    Ok(false) => {}
                    Ok(true) => return None,
                    Err(error) => {
                        tracing::error!(op = "listing-photo.refusal", %error, "photo check");
                        return None;
                    }
                }
            }
            Some(ConfirmedRefusal { url, rule })
        }
    };
    let found: Vec<Option<ConfirmedRefusal>> = stream::iter(images)
        .map(one)
        .buffered(AT_ONCE)
        .collect()
        .await;
    found.into_iter().flatten().collect()
}

/// Its owner, whether it is a partner, its public name, and whether an account of the app stores owns it.
type Shop = (Option<Uuid>, bool, Option<String>, bool);

/// Whether the photos of this shop are read at all. A question the database does not answer counts as no reason to leave them out.
pub async fn photo_check_exempt_for(
    ctx: &Cx,
    category: &str,
    subcategory: Option<&str>,
    seller_id: &str,
) -> bool {
    let base = ExemptInput {
        category,
        subcategory,
        seller_id,
        ..ExemptInput::default()
    };
    if photo_check_exempt(&base) {
        return true;
    }
    if seller_id.is_empty() {
        return false;
    }
    if is_photo_desk_seller(ctx, seller_id).await.unwrap_or(false) {
        return true;
    }
    let shop = sqlx::query_as::<_, Shop>(
        r#"SELECT s."ownerId", s."officialPartner", h.handle,
                  EXISTS (SELECT 1 FROM public.people_with_address(ARRAY[s."ownerId"], $2))
             FROM "Seller" s LEFT JOIN "Handle" h ON h."sellerId" = s.id WHERE s.id = $1"#,
    )
    .bind(seller_id)
    .bind(STORE_REVIEW_SEAT_EMAILS.map(str::to_owned).to_vec())
    .fetch_optional(&ctx.db)
    .await;
    let Ok(Some((owner, partner, handle, review_seat))) = shop else {
        return false;
    };
    photo_check_exempt(&ExemptInput {
        handle: handle.as_deref(),
        ownerless: owner.is_none(),
        official_partner: partner && !review_seat,
        ..base
    })
}

pub async fn owns_storefront(db: &Db, profile: Option<Uuid>, seller: &str) -> bool {
    let Some(profile) = profile.filter(|_| !seller.is_empty()) else {
        return false;
    };
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Seller" WHERE id = $1 AND "ownerId" = $2)"#)
        .bind(seller)
        .bind(profile)
        .fetch_one(db)
        .await
        .unwrap_or(false)
}

/// The photos of a listing that must go. While the rules are not live only photos new to the listing are looked at.
pub async fn photo_refusals_for(
    ctx: &Cx,
    images: &[String],
    l: &Screened<'_>,
) -> Vec<ConfirmedRefusal> {
    let new;
    let images = if photo_rules_live(&ctx.config) {
        images
    } else {
        new = new_photos(images, l.existing);
        &new
    };
    let refused = confirmed_photo_refusals(ctx, images, l.category, l.listing_id).await;
    if refused.is_empty()
        || photo_check_exempt_for(ctx, l.category, l.subcategory, l.seller_id).await
    {
        return Vec::new();
    }
    refused
}

pub async fn assert_no_refused_photos(
    ctx: &Cx,
    images: &[String],
    l: &Screened<'_>,
) -> Result<(), PublishBlocked> {
    let refused = photo_refusals_for(ctx, images, l).await;
    if refused.is_empty() {
        return Ok(());
    }
    let each = refused
        .iter()
        .map(|refusal| format!("{}:{}", refusal.rule.as_str(), refusal.url));
    Err(PublishBlocked::with(
        PublishBlockCode::PhotoNotAllowed,
        each.collect::<Vec<_>>().join(" "),
    ))
}

fn new_photos(images: &[String], existing: Option<&str>) -> Vec<String> {
    let old = existing.filter(|text| !text.is_empty()).map(json::parse);
    let old = match old {
        Some(Ok(Value::Array(items))) => items,
        _ => Vec::new(),
    };
    let had: HashSet<&str> = old.iter().filter_map(Value::as_str).collect();
    let new = |url: &&String| !had.contains(url.as_str());
    images.iter().filter(new).cloned().collect()
}

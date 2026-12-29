//! `src/lib/compliance/identity-effects.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
//!
//! What follows from a new identity status: the trust score, the enforcement built on it and the mark on a teacher's card.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::compliance_account_state::VerificationStatus;
use eno_core::cx::{Cx, Error};
use eno_core::teachers_revalidate::{district_pages_of, revalidate_teacher_pages};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::enforcement::{SyncOpts, sync_enforcement};
use crate::teachers_identity_mark_card::{
    MarkCardSync, clear_orphan_marks, count_orphan_marks, sync_mark_card,
};
use crate::trust::{Recomputed, TrustBreakdown, recompute_trust};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityEffects {
    pub trust_moved: bool,
    pub mark_changed: bool,
    pub purged: bool,
    pub failed: bool,
}

/// `IdentityMarkCardSync`, what the callers here read of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardSync {
    pub listing_id: String,
    pub districts: Vec<Option<String>>,
    pub changed: bool,
    pub hidden: bool,
}

impl From<MarkCardSync> for CardSync {
    fn from(card: MarkCardSync) -> Self {
        Self {
            listing_id: card.listing_id,
            districts: card.districts,
            changed: card.changed,
            hidden: card.hidden,
        }
    }
}

/// What a recompute moves beside the status. The site hands in [`SiteEffects`]; only a test has another. That each step is a boxed future
/// behind this trait also ends the circle of functions: enforcement → publish gate → recompute → these effects → enforcement.
pub trait IdentitySideEffects: Send + Sync {
    /// `syncIdentityMarkCard`. None: no teacher, or one without a listing.
    fn sync_card(
        &self,
        profile: Uuid,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Option<CardSync>, Error>>;
    /// `clearOrphanIdentityMarks`
    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>>;
    /// `countOrphanIdentityMarks`
    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>>;

    fn trust<'a>(
        &'a self,
        ctx: &'a Cx,
        profile: Uuid,
    ) -> BoxFuture<'a, Result<Option<Recomputed>, Error>> {
        Box::pin(async move {
            // Never uncapped: the step of an identity lands in full either way, and the rest must stay capped.
            recompute_trust(&ctx.db, profile, false).await
        })
    }

    fn enforcement<'a>(
        &'a self,
        ctx: &'a Cx,
        profile: Uuid,
        breakdown: &'a TrustBreakdown,
        persisted: i32,
    ) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            let opts = SyncOpts {
                persisted_score: Some(persisted),
                ..SyncOpts::default()
            };
            // It never fails its caller: what goes wrong in it is in its own log line, as in TypeScript.
            sync_enforcement(ctx, profile, breakdown, opts).await;
            Ok(())
        })
    }

    fn purge<'a>(
        &'a self,
        ctx: &'a Cx,
        listing: Option<&'a str>,
        districts: &'a [Option<String>],
    ) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            revalidate_teacher_pages(ctx, listing, districts).await;
            Ok(())
        })
    }
}

/// The effects as they are on the site.
pub struct SiteEffects(pub Db);

impl IdentitySideEffects for SiteEffects {
    fn sync_card(
        &self,
        profile: Uuid,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Option<CardSync>, Error>> {
        Box::pin(async move {
            Ok(sync_mark_card(&self.0, profile, now)
                .await?
                .map(CardSync::from))
        })
    }

    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        Box::pin(async { Ok(clear_orphan_marks(self.0.one_write()).await?) })
    }

    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>> {
        Box::pin(async { Ok(u64::try_from(count_orphan_marks(&self.0).await?).unwrap_or(0)) })
    }
}

type Teacher = (Option<String>, Option<String>, Option<String>);

/// Every step on its own: one that fails is written down, marks the answer and does not stop the next.
pub async fn apply_identity_effects(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    profile: Uuid,
    derived: VerificationStatus,
    now: DbTime,
) -> IdentityEffects {
    let mut out = IdentityEffects::default();
    let log = |step: &str, error: &Error| {
        tracing::error!(op = %format!("identity.effects.{step}"), %profile, derived = derived.as_str(), %error, "identity effects");
    };
    match fx.trust(ctx, profile).await {
        Ok(Some(trust)) => {
            out.trust_moved = trust.score != trust.breakdown.cached.score;
            let step = fx.enforcement(ctx, profile, &trust.breakdown, trust.score);
            if let Err(error) = step.await {
                out.failed = true;
                log("enforcement", &error);
            }
        }
        Ok(None) => {}
        Err(error) => {
            out.failed = true;
            log("trust", &error);
        }
    }
    let teacher = sqlx::query_as::<_, Teacher>(
        r#"SELECT "listingId", "currentDistrictKey", "currentDistrict" FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(&ctx.db)
    .await;
    let (listing, key, district) = match teacher {
        Ok(Some(teacher)) => teacher,
        Ok(None) => return out,
        Err(error) => {
            out.failed = true;
            log("teacher", &DbError::from(error).into());
            return out;
        }
    };
    match fx.sync_card(profile, now).await {
        Ok(synced) => out.mark_changed = synced.is_some_and(|card| card.changed),
        Err(error) => {
            out.failed = true;
            log("mark", &error);
        }
    }
    let districts = district_pages_of(Some((key.as_deref(), district.as_deref())));
    match fx.purge(ctx, listing.as_deref(), &districts).await {
        Ok(()) => out.purged = true,
        Err(error) => {
            out.failed = true;
            log("purge", &error);
        }
    }
    out
}

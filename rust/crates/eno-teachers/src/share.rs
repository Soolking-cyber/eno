//! `src/lib/teachers/share.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! A conversation about a teacher's profile, and what its school may see there: the contact details and the video, each with a switch of the
//! teacher's.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_db::{Db, DbError, DbTime, sqlx};
use uuid::Uuid;

/// What `teacherVideoState` answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoState {
    /// The profile is live and has a video that is sent on request.
    pub available: bool,
    /// The teacher's switch, also while there is nothing to see.
    pub share_on: bool,
    /// The school may see it now.
    pub shared: bool,
    /// The school has asked, and the teacher has not switched it off since.
    pub requested: bool,
    pub requested_at: Option<DbTime>,
    pub ask_again: bool,
}

/// The row of `TeacherVideoShare`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoShare {
    pub requested_at: Option<DbTime>,
    pub shared_at: Option<DbTime>,
    pub revoked_at: Option<DbTime>,
}

/// The conversation itself, as a message to it needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadConvo {
    pub id: String,
    pub buyer_profile_id: Uuid,
    pub seller_profile_id: Uuid,
    pub listing_id: String,
    pub seller_id: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TeacherThread {
    pub convo: ThreadConvo,
    pub teacher_profile_id: String,
    /// The account of the teacher.
    pub teacher_user_id: Uuid,
    pub teacher_name: String,
    /// The account of the school.
    pub recruiter_user_id: Uuid,
    /// The school may see the contact details now.
    pub shared: bool,
    /// The teacher's switch, also while the profile is hidden.
    pub share_on: bool,
    pub phone_shared: bool,
    pub profile_live: bool,
    /// ⛔ For the server alone, never in an answer. Sign this very path: a second read could find another video, not shared.
    pub private_video_path: Option<String>,
    pub has_phone: bool,
    pub video: VideoState,
}

/// It names a person and a private file: neither may reach a log.
impl fmt::Debug for TeacherThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeacherThread")
            .field("convo", &self.convo)
            .finish_non_exhaustive()
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    buyer_profile_id: Uuid,
    seller_id: String,
    listing_id: String,
    listing_live: bool,
    teacher_profile_id: String,
    teacher_user_id: Uuid,
    full_name: String,
    video_on_request: bool,
    video_path: Option<String>,
    has_phone: bool,
    /// `None`: the contact details were never shared.
    phone_shared: Option<bool>,
    contact_revoked_at: Option<DbTime>,
    requested_at: Option<DbTime>,
    shared_at: Option<DbTime>,
    revoked_at: Option<DbTime>,
}

/// `None` when there is no such conversation, or it is not one with the teacher of its listing.
///
/// # Errors
/// The database's.
pub async fn teacher_thread(
    db: &Db,
    conversation_id: &str,
) -> Result<Option<TeacherThread>, DbError> {
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT c.id, c."buyerProfileId", c."sellerId", l.id AS "listingId",
                  l.status = 'active' AND l.verified AND tp.status = 'live' AS "listingLive",
                  tp.id AS "teacherProfileId", tp."profileId" AS "teacherUserId", tp."fullName", tp."videoOnRequest", priv."videoPath",
                  coalesce(priv.phone, '') <> '' AS "hasPhone", cs."phoneShared", cs."revokedAt" AS "contactRevokedAt",
                  vs."requestedAt", vs."sharedAt", vs."revokedAt"
             FROM "Conversation" c
             JOIN "Listing" l ON l.id = c."listingId" AND l."listingType" = 'teacher'
             JOIN "TeacherProfile" tp ON tp."listingId" = l.id AND tp."profileId" = c."sellerProfileId"
             LEFT JOIN "TeacherPrivate" priv ON priv."teacherProfileId" = tp.id
             LEFT JOIN "TeacherContactShare" cs ON cs."conversationId" = c.id
             LEFT JOIN "TeacherVideoShare" vs ON vs."conversationId" = c.id
            WHERE c.id = $1"#,
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|row| thread(row, DbTime::now().millis())))
}

fn thread(row: Row, now_ms: i64) -> TeacherThread {
    let video = VideoShare {
        requested_at: row.requested_at,
        shared_at: row.shared_at,
        revoked_at: row.revoked_at,
    };
    let share_on = row.phone_shared.is_some() && row.contact_revoked_at.is_none();
    TeacherThread {
        video: teacher_video_state(
            Some(&video),
            Some(row.video_on_request),
            row.video_path.as_deref(),
            row.listing_live,
            now_ms,
        ),
        convo: ThreadConvo {
            id: row.id,
            buyer_profile_id: row.buyer_profile_id,
            seller_profile_id: row.teacher_user_id,
            listing_id: row.listing_id,
            seller_id: row.seller_id,
        },
        teacher_profile_id: row.teacher_profile_id,
        teacher_user_id: row.teacher_user_id,
        teacher_name: row.full_name,
        recruiter_user_id: row.buyer_profile_id,
        shared: row.listing_live && share_on,
        share_on,
        phone_shared: share_on && row.phone_shared == Some(true),
        profile_live: row.listing_live,
        private_video_path: row.video_path,
        has_phone: row.has_phone,
    }
}

/// How long after a request the school may ask again.
pub const ASK_AGAIN_MS: i64 = 86_400_000;

/// `path`: `TeacherPrivate.videoPath`; `live`: the profile is on the site.
#[must_use]
pub fn teacher_video_state(
    vs: Option<&VideoShare>,
    on_request: Option<bool>,
    path: Option<&str>,
    live: bool,
    now_ms: i64,
) -> VideoState {
    let share = vs.copied().unwrap_or_default();
    let available = live && on_request == Some(true) && path.is_some_and(|path| !path.is_empty());
    let share_on = share.shared_at.is_some() && share.revoked_at.is_none();
    // `None` is before every moment: never revoked.
    let asked = share.requested_at.filter(|at| Some(*at) > share.revoked_at);
    VideoState {
        available,
        share_on,
        shared: share_on && available,
        requested: asked.is_some(),
        requested_at: share.requested_at,
        ask_again: asked.is_some_and(|at| now_ms.saturating_sub(at.millis()) >= ASK_AGAIN_MS),
    }
}

#[cfg(test)]
#[path = "share_tests.rs"]
mod tests;

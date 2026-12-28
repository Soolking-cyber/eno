//! `src/lib/help-center-data.ts`; unit `gap-lib#2`, note `gap-lib-2.md`.
//!
//! The reads of the Help Center pages: answers, questions and shop reviews, related answers, and one thread with its comments.
//! `serializeForumPost` and its author (`src/lib/forum/serialize.ts`) are here as far as these reads need them: no unit of the forum is
//! ported. All plain reads with no cache. The profile of the viewer only marks their own votes and saved posts.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_base::{
    help_center::help_topic_slugs,
    service_deal::{ReviewBasis, is_missing_relation, review_basis},
    storefront_avatar::storefront_avatar_url,
};
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError, SellerFilter};
use eno_core::live_storefront_sql;
use eno_db::{Db, DbError, DbTime};
use js_compat::url::encode_component;
use serde::{Serialize, Serializer};
use uuid::Uuid;

/// The helpful answers a profile needs for the badge.
const TOP_HELPER_ANSWERS: i32 = 5;
/// The years of residence a profile needs for the badge.
const ESTABLISHED_YEARS: i64 = 2;
const ANSWERS: i64 = 120;
const QUESTIONS: i64 = 30;

/// `forumAuthorSelect`'s seller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorSeller {
    pub name: String,
    pub verified: bool,
    pub verified_seller: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorForumProfile {
    pub resident_since: Option<i32>,
    pub reputation: i32,
    pub helpful_answer_count: i32,
}

/// The author as `forumAuthorSelect` reads them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub trust_score: i32,
    pub trust_tier: String,
    pub seller: Option<AuthorSeller>,
    pub forum_profile: Option<AuthorForumProfile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Badge {
    VerifiedSeller,
    TrustedMember,
    EstablishedExpat,
    TopHelper,
}

/// `ForumAuthorDto`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorJson {
    pub id: Option<Uuid>,
    pub name: String,
    pub avatar_url: Option<String>,
    pub avatar_color: Option<String>,
    pub role: Option<String>,
    pub trust_score: Option<i32>,
    pub trust_tier: Option<String>,
    pub badge: Option<Badge>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaJson {
    pub storage_path: String,
    pub mime_type: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub alt_text: Option<String>,
    pub position: i32,
    pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Vote {
    pub value: i32,
}

/// A comment as the thread page gets it: the stored row with its author, not `serializeForumComment`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentRow {
    pub id: String,
    pub post_id: String,
    pub parent_id: Option<String>,
    pub body: String,
    pub author_name: Option<String>,
    pub author_role: Option<String>,
    pub author: Option<Author>,
    pub helpful: bool,
    pub score: i32,
    pub reply_count: i32,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub votes: Vec<Vote>,
}

/// What `serializeForumPost` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForumPostJson {
    pub id: String,
    pub community: String,
    pub kind: String,
    pub flair: String,
    pub flair_vi: String,
    pub title: String,
    pub body: String,
    pub author: AuthorJson,
    pub location: String,
    pub location_label: Option<String>,
    pub pinned: bool,
    pub official: bool,
    pub score: i32,
    pub comment_count: i32,
    pub view_count: i32,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub edited_at: Option<DbTime>,
    pub viewer_vote: i32,
    pub saved: bool,
    pub media: Vec<MediaJson>,
}

fn basis_word<S: Serializer>(basis: &Option<ReviewBasis>, to: S) -> Result<S::Ok, S::Error> {
    basis
        .map(|basis| match basis {
            ReviewBasis::Rental => "rental",
            ReviewBasis::Lesson => "lesson",
            ReviewBasis::Service => "service",
            ReviewBasis::Chat => "chat",
        })
        .serialize(to)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelpReview {
    pub id: String,
    pub seller_id: String,
    pub seller_name: String,
    pub seller_avatar_url: Option<String>,
    pub seller_avatar_color: String,
    pub seller_verified: bool,
    pub rating: i32,
    pub text: String,
    pub author: String,
    pub verified_buyer: bool,
    #[serde(serialize_with = "basis_word")]
    pub basis: Option<ReviewBasis>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HelpCenterData {
    pub answers: Vec<ForumPostJson>,
    pub questions: Vec<ForumPostJson>,
    pub reviews: Vec<HelpReview>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelpThread {
    pub post: ForumPostJson,
    pub modified_at: String,
    pub comments: Vec<CommentRow>,
}

#[derive(Clone, sqlx::FromRow)]
struct AuthorColumns {
    author_id: Option<Uuid>,
    display_name: Option<String>,
    avatar_url: Option<String>,
    avatar_color: Option<String>,
    trust_score: Option<i32>,
    trust_tier: Option<String>,
    seller_name: Option<String>,
    seller_verified: Option<bool>,
    seller_verified_seller: Option<bool>,
    forum_profile: Option<Uuid>,
    resident_since: Option<i32>,
    reputation: Option<i32>,
    helpful_answer_count: Option<i32>,
}

impl AuthorColumns {
    fn author(self) -> Option<Author> {
        let seller = match (
            self.seller_name,
            self.seller_verified,
            self.seller_verified_seller,
        ) {
            (Some(name), Some(verified), Some(verified_seller)) => Some(AuthorSeller {
                name,
                verified,
                verified_seller,
            }),
            _ => None,
        };
        let forum_profile = match (
            self.forum_profile,
            self.reputation,
            self.helpful_answer_count,
        ) {
            (Some(_), Some(reputation), Some(helpful_answer_count)) => Some(AuthorForumProfile {
                resident_since: self.resident_since,
                reputation,
                helpful_answer_count,
            }),
            _ => None,
        };
        Some(Author {
            id: self.author_id?,
            display_name: self.display_name,
            avatar_url: self.avatar_url,
            avatar_color: self.avatar_color?,
            trust_score: self.trust_score?,
            trust_tier: self.trust_tier?,
            seller,
            forum_profile,
        })
    }
}

/// `text || other`: an empty text counts as none.
fn filled(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.is_empty())
}

/// `serializeForumAuthor`.
fn author_json(
    author: Option<Author>,
    fallback_name: Option<String>,
    fallback_role: Option<String>,
    utc_year: i32,
) -> AuthorJson {
    let role = filled(fallback_role);
    let Some(author) = author else {
        return AuthorJson {
            id: None,
            name: filled(fallback_name).unwrap_or_else(|| "Former member".to_owned()),
            avatar_url: None,
            avatar_color: None,
            role,
            trust_score: None,
            trust_tier: None,
            badge: None,
        };
    };
    let seller = author.seller.as_ref();
    let profile = author.forum_profile.as_ref();
    let badge = if seller.is_some_and(|seller| seller.verified_seller || seller.verified) {
        Some(Badge::VerifiedSeller)
    } else if profile.is_some_and(|p| p.helpful_answer_count >= TOP_HELPER_ANSWERS) {
        Some(Badge::TopHelper)
    } else if matches!(author.trust_tier.as_str(), "exceptional" | "trusted") {
        Some(Badge::TrustedMember)
    } else if profile.and_then(|p| p.resident_since).is_some_and(|since| {
        since != 0 && i64::from(utc_year) - i64::from(since) >= ESTABLISHED_YEARS
    }) {
        Some(Badge::EstablishedExpat)
    } else {
        None
    };
    let name = filled(author.display_name)
        .or_else(|| filled(author.seller.map(|seller| seller.name)))
        .or_else(|| filled(fallback_name))
        .unwrap_or_else(|| "eno member".to_owned());
    AuthorJson {
        id: Some(author.id),
        name,
        avatar_url: author.avatar_url,
        avatar_color: Some(author.avatar_color),
        role,
        trust_score: Some(author.trust_score),
        trust_tier: Some(author.trust_tier),
        badge,
    }
}

/// `forumMediaUrl`.
fn media_url(base: Option<&str>, storage_path: &str) -> Option<String> {
    let base = base.filter(|base| !base.is_empty())?;
    let path: Vec<String> = storage_path.split('/').map(encode_component).collect();
    Some(format!(
        "{base}/storage/v1/object/public/forum-media/{}",
        path.join("/")
    ))
}

/// The author's columns and joins, of a row `x` that has `authorProfileId`.
macro_rules! author_columns {
    () => {
        r#"a.id AS author_id, a."displayName" AS display_name, a."avatarUrl" AS avatar_url, a."avatarColor" AS avatar_color,
           a."trustScore" AS trust_score, a."trustTier" AS trust_tier,
           s.name AS seller_name, s.verified AS seller_verified, s."verifiedSeller" AS seller_verified_seller,
           f."profileId" AS forum_profile, f."residentSince" AS resident_since, f.reputation,
           f."helpfulAnswerCount" AS helpful_answer_count"#
    };
}

macro_rules! author_joins {
    () => {
        r#"LEFT JOIN "Profile" a ON a.id = x."authorProfileId"
           LEFT JOIN "Seller" s ON s."ownerId" = a.id
           LEFT JOIN "ForumProfile" f ON f."profileId" = a.id"#
    };
}

macro_rules! post_sql {
    ($tail:literal) => {
        concat!(
            r#"SELECT x.id, x."communitySlug" AS community, x.kind, x.flair, x."flairVi" AS flair_vi, x.title, x.body,
                      x."authorName" AS author_name, x."authorRole" AS author_role, x.location,
                      x."locationLabel" AS location_label, x.pinned, x.official, x.score, x."commentCount" AS comment_count,
                      x."viewCount" AS view_count, x."createdAt" AS created_at, x."updatedAt" AS updated_at,
                      x."editedAt" AS edited_at, "#,
            author_columns!(),
            r#" FROM "ForumPost" x "#,
            author_joins!(),
            " ",
            $tail
        )
    };
}

#[derive(sqlx::FromRow)]
struct PostColumns {
    id: String,
    community: String,
    kind: String,
    flair: String,
    flair_vi: String,
    title: String,
    body: String,
    author_name: Option<String>,
    author_role: Option<String>,
    location: String,
    location_label: Option<String>,
    pinned: bool,
    official: bool,
    score: i32,
    comment_count: i32,
    view_count: i32,
    created_at: DbTime,
    updated_at: DbTime,
    edited_at: Option<DbTime>,
    #[sqlx(flatten)]
    author: AuthorColumns,
}

#[derive(sqlx::FromRow)]
struct MediaColumns {
    post_id: String,
    storage_path: String,
    mime_type: String,
    width: Option<i32>,
    height: Option<i32>,
    alt_text: Option<String>,
    position: i32,
}

/// The media, the viewer's votes and saved marks of the posts, and each post as `serializeForumPost` answers it.
async fn serialize_posts(
    db: &Db,
    rows: Vec<PostColumns>,
    viewer: Uuid,
    media_base: Option<&str>,
    utc_year: i32,
) -> Result<Vec<ForumPostJson>, DbError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let media: Vec<MediaColumns> = sqlx::query_as(
        r#"SELECT "postId" AS post_id, "storagePath" AS storage_path, "mimeType" AS mime_type, width, height,
                  "altText" AS alt_text, position
           FROM "ForumPostMedia" WHERE "postId" = ANY($1) ORDER BY "postId", position, id"#,
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let votes: Vec<(String, i32)> = sqlx::query_as(
        r#"SELECT "postId", value FROM "ForumPostVote" WHERE "postId" = ANY($1) AND "profileId" = $2"#,
    )
    .bind(&ids)
    .bind(viewer)
    .fetch_all(db)
    .await?;
    let saved: Vec<String> = sqlx::query_scalar(
        r#"SELECT "postId" FROM "ForumBookmark" WHERE "postId" = ANY($1) AND "profileId" = $2"#,
    )
    .bind(&ids)
    .bind(viewer)
    .fetch_all(db)
    .await?;

    let mut media_of: HashMap<String, Vec<MediaJson>> = HashMap::new();
    for item in media {
        media_of.entry(item.post_id).or_default().push(MediaJson {
            url: media_url(media_base, &item.storage_path),
            storage_path: item.storage_path,
            mime_type: item.mime_type,
            width: item.width,
            height: item.height,
            alt_text: item.alt_text,
            position: item.position,
        });
    }
    let votes: HashMap<String, i32> = votes.into_iter().collect();
    let saved: HashSet<String> = saved.into_iter().collect();

    Ok(rows
        .into_iter()
        .map(|row| ForumPostJson {
            viewer_vote: votes.get(&row.id).copied().unwrap_or(0),
            saved: saved.contains(&row.id),
            media: media_of.remove(&row.id).unwrap_or_default(),
            author: author_json(
                row.author.author(),
                row.author_name,
                row.author_role,
                utc_year,
            ),
            id: row.id,
            community: row.community,
            kind: row.kind,
            flair: row.flair,
            flair_vi: row.flair_vi,
            title: row.title,
            body: row.body,
            location: row.location,
            location_label: row.location_label,
            pinned: row.pinned,
            official: row.official,
            score: row.score,
            comment_count: row.comment_count,
            view_count: row.view_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
            edited_at: row.edited_at,
        })
        .collect())
}

/// The id a signed-out reader is looked up with: no profile has it.
fn viewer_or_nil(viewer: Option<Uuid>) -> Uuid {
    viewer.unwrap_or_else(Uuid::nil)
}

#[derive(sqlx::FromRow)]
struct ReviewColumns {
    id: String,
    seller_id: String,
    rating: i32,
    text: String,
    author: String,
    author_profile_id: Option<Uuid>,
    conversation_id: Option<String>,
    basis: Option<String>,
    created_at: DbTime,
    seller_name: String,
    seller_avatar_url: Option<String>,
    seller_avatar_color: String,
    verified: bool,
    verified_seller: bool,
    owned: bool,
    owner_avatar_url: Option<String>,
    owner_account_type: Option<String>,
}

macro_rules! review_sql {
    ($basis:literal) => {
        concat!(
            r#"SELECT r.id, r."sellerId" AS seller_id, r.rating, r.text, r.author, r."authorProfileId" AS author_profile_id,
                      r."conversationId" AS conversation_id, "#,
            $basis,
            r#" AS basis, r."createdAt" AS created_at, s.name AS seller_name, s."avatarUrl" AS seller_avatar_url,
                      s."avatarColor" AS seller_avatar_color, s.verified, s."verifiedSeller" AS verified_seller,
                      p.id IS NOT NULL AS owned, p."avatarUrl" AS owner_avatar_url, p."accountType" AS owner_account_type
               FROM "Review" r JOIN "Seller" s ON s.id = r."sellerId" LEFT JOIN "Profile" p ON p.id = s."ownerId"
               WHERE r.text <> '' AND "#,
            live_storefront_sql!(),
            r#" AND ($1::text[] IS NULL OR s.id = ANY($1)) AND ($2::text[] IS NULL OR s.id <> ALL($2))
               ORDER BY r."createdAt" DESC, r.id DESC LIMIT 12"#
        )
    };
}

/// ⛔ Only a missing column reads on without a change: after any other failure a confirmed rental would read "Verified buyer", so
/// those rows lose what makes them verified too.
async fn reviews(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
) -> Result<Vec<HelpReview>, ScopeError> {
    let (only, never) = scope
        .seller_scope(memo)
        .await?
        .map_or((None, None), |SellerFilter { r#in, not_in }| (r#in, not_in));
    let first = sqlx::query_as::<_, ReviewColumns>(review_sql!("r.basis"))
        .bind(&only)
        .bind(&never)
        .fetch_all(db)
        .await;
    let rows = match first {
        Ok(rows) => rows,
        Err(error) => {
            let missing = is_missing_relation(&DbError::from(error));
            let mut rows = sqlx::query_as::<_, ReviewColumns>(review_sql!("NULL::text"))
                .bind(&only)
                .bind(&never)
                .fetch_all(db)
                .await
                .map_err(DbError::from)?;
            if !missing {
                for row in &mut rows {
                    row.conversation_id = None;
                    row.author_profile_id = None;
                }
            }
            rows
        }
    };
    Ok(rows.into_iter().map(review_card).collect())
}

fn review_card(row: ReviewColumns) -> HelpReview {
    let verified_buyer = row.author_profile_id.is_some()
        && row
            .conversation_id
            .as_deref()
            .is_some_and(|c| !c.is_empty());
    let owner = row.owned.then_some((
        row.owner_avatar_url.as_deref(),
        row.owner_account_type.as_deref(),
    ));
    let avatar = storefront_avatar_url(row.seller_avatar_url.as_deref(), owner).map(str::to_owned);
    HelpReview {
        basis: if verified_buyer {
            review_basis(row.basis.as_deref())
        } else {
            None
        },
        verified_buyer,
        seller_avatar_url: avatar,
        id: row.id,
        seller_id: row.seller_id,
        seller_name: row.seller_name,
        seller_avatar_color: row.seller_avatar_color,
        seller_verified: row.verified_seller || row.verified,
        rating: row.rating,
        text: row.text,
        author: row.author,
        created_at: row.created_at.to_string(),
    }
}

/// `loadHelpCenter`: three reads at the same time. The reviews are those of storefronts this site shows. Any failure fails the whole call, but the first read of the reviews.
///
/// # Errors
/// The database's, and those of [`EditionScope::seller_scope`].
pub async fn load_help_center(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    viewer: Option<Uuid>,
    media_base: Option<&str>,
    utc_year: i32,
) -> Result<HelpCenterData, ScopeError> {
    let viewer = viewer_or_nil(viewer);
    let answers = async {
        let rows = sqlx::query_as::<_, PostColumns>(post_sql!(
            r#"WHERE x."communitySlug" = ANY($1) AND x.status = 'published' AND x.official
               ORDER BY x.pinned DESC, x.score DESC, x."createdAt" ASC, x.id ASC LIMIT $2"#
        ))
        .bind(help_topic_slugs())
        .bind(ANSWERS)
        .fetch_all(db)
        .await?;
        serialize_posts(db, rows, viewer, media_base, utc_year).await
    };
    let questions = async {
        let rows = sqlx::query_as::<_, PostColumns>(post_sql!(
            r#"WHERE x."communitySlug" = ANY($1) AND x.status = 'published' AND NOT x.official
               ORDER BY x.score DESC, x."createdAt" DESC, x.id DESC LIMIT $2"#
        ))
        .bind(help_topic_slugs())
        .bind(QUESTIONS)
        .fetch_all(db)
        .await?;
        serialize_posts(db, rows, viewer, media_base, utc_year).await
    };
    let posts = async { tokio::try_join!(answers, questions).map_err(ScopeError::from) };
    let ((answers, questions), reviews) = tokio::try_join!(posts, reviews(db, scope, memo))?;
    Ok(HelpCenterData {
        answers,
        questions,
        reviews,
    })
}

/// `loadRelatedHelp`: `(id, title)` of the most read other official answers of the topic. The caller has passed the topic's gate.
///
/// # Errors
/// The database's.
pub async fn load_related_help(
    db: &Db,
    community: &str,
    exclude_id: &str,
    take: i64,
) -> Result<Vec<(String, String)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, title FROM "ForumPost"
           WHERE "communitySlug" = $1 AND status = 'published' AND official AND id <> $2
           ORDER BY "viewCount" DESC, "createdAt" ASC, id ASC LIMIT $3"#,
    )
    .bind(community)
    .bind(exclude_id)
    .bind(take)
    .fetch_all(db)
    .await?)
}

#[derive(sqlx::FromRow)]
struct CommentColumns {
    id: String,
    post_id: String,
    parent_id: Option<String>,
    body: String,
    author_name: Option<String>,
    author_role: Option<String>,
    helpful: bool,
    score: i32,
    reply_count: i32,
    created_at: DbTime,
    updated_at: DbTime,
    #[sqlx(flatten)]
    author: AuthorColumns,
}

/// `loadHelpThread`: None unless the id is a published post of a help topic. ⛔ This None is the page's 404.
///
/// # Errors
/// The database's.
pub async fn load_help_thread(
    db: &Db,
    id: &str,
    viewer: Option<Uuid>,
    media_base: Option<&str>,
    utc_year: i32,
) -> Result<Option<HelpThread>, DbError> {
    let viewer = viewer_or_nil(viewer);
    let row = sqlx::query_as::<_, PostColumns>(post_sql!(
        r#"WHERE x.id = $1 AND x.status = 'published' AND x."communitySlug" = ANY($2) LIMIT 1"#
    ))
    .bind(id)
    .bind(help_topic_slugs())
    .fetch_optional(db)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let posts = serialize_posts(db, vec![row], viewer, media_base, utc_year).await?;
    let Some(post) = posts.into_iter().next() else {
        return Ok(None);
    };

    let rows = sqlx::query_as::<_, CommentColumns>(concat!(
        r#"SELECT x.id, x."postId" AS post_id, x."parentId" AS parent_id, x.body, x."authorName" AS author_name,
                  x."authorRole" AS author_role, x.helpful, x.score, x."replyCount" AS reply_count,
                  x."createdAt" AS created_at, x."updatedAt" AS updated_at, "#,
        author_columns!(),
        r#" FROM "ForumComment" x "#,
        author_joins!(),
        r#" WHERE x."postId" = $1 AND x.status = 'published'
            ORDER BY x.helpful DESC, x.score DESC, x."createdAt" ASC, x.id ASC LIMIT 200"#
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let votes: Vec<(String, i32)> = sqlx::query_as(
        r#"SELECT "commentId", value FROM "ForumCommentVote" WHERE "commentId" = ANY($1) AND "profileId" = $2"#,
    )
    .bind(&ids)
    .bind(viewer)
    .fetch_all(db)
    .await?;
    let votes: HashMap<String, i32> = votes.into_iter().collect();

    let comments = rows
        .into_iter()
        .map(|row| CommentRow {
            votes: votes
                .get(&row.id)
                .map(|&value| Vote { value })
                .into_iter()
                .collect(),
            author: row.author.author(),
            id: row.id,
            post_id: row.post_id,
            parent_id: row.parent_id,
            body: row.body,
            author_name: row.author_name,
            author_role: row.author_role,
            helpful: row.helpful,
            score: row.score,
            reply_count: row.reply_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect();
    // `editedAt ?? createdAt`, never `updatedAt`: the sitemap's `lastmod` of the same page is this.
    let modified_at = post.edited_at.unwrap_or(post.created_at).to_string();
    Ok(Some(HelpThread {
        post,
        modified_at,
        comments,
    }))
}

#[cfg(test)]
#[path = "help_center_data_tests.rs"]
mod tests;

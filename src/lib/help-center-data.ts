import 'server-only'
import { db } from '@/lib/db'
import { getCurrentProfileId } from '@/lib/admin'
import { HELP_TOPIC_SLUGS } from '@/lib/help-center'
import { forumAuthorSelect, serializeForumPost } from '@/lib/forum/serialize'
import { liveStorefrontWhere } from '@/lib/storefront-gone'
import { editionSellerScope } from '@/lib/edition-scope'
import { storefrontAvatarUrl } from '@/lib/storefront-avatar'
import { isMissingRelation, reviewBasis, type ReviewBasis } from '@/lib/service-deal'

// Server-side reads for the Help Center at /help.
//
// WHY Prisma and not a fetch to /api/forum/*: eno.vn and eno.forum share ONE database,
// and Prisma lives here. /dashboard/forum already reads the Forum* tables directly for
// exactly this reason (src/app/[lang]/dashboard/forum/load-activity.ts). Going out over HTTP to
// our own API would add a hop, lose the request's cookie identity, and buy nothing.
//
// The payload shape is produced by the SAME serializer the API uses
// (src/lib/forum/serialize.ts), so a help card and a forum card are fed identical
// objects and the two renderers cannot drift in what they receive.

export type HelpPost = ReturnType<typeof serializeForumPost>

export type HelpReview = {
  id: string
  sellerId: string
  sellerName: string
  sellerAvatarUrl: string | null
  sellerAvatarColor: string
  sellerVerified: boolean
  rating: number
  text: string
  author: string
  verifiedBuyer: boolean
  /**
   * What the review is OF when it came through a seller-confirmed rental / lesson / service (Review.basis,
   * src/lib/service-deal.ts): the badge then reads "Confirmed rental / lesson / service" — ⛔ never "Verified" (spec v3
   * A1). Null for a goods sale or an accepted offer, which keep "Verified buyer".
   */
  basis: ReviewBasis | null
  createdAt: string
}

export type HelpCenterData = {
  answers: HelpPost[]
  questions: HelpPost[]
  reviews: HelpReview[]
}

// One viewer-scoped select, reused by both post queries. `votes`/`bookmarks` are filtered
// to the viewer so serializeForumPost can report viewerVote/saved; a signed-out reader
// gets an impossible id rather than a branch, which keeps the query shape constant.
function postSelect(viewerId: string) {
  return {
    id: true,
    communitySlug: true,
    kind: true,
    flair: true,
    flairVi: true,
    title: true,
    body: true,
    authorName: true,
    authorRole: true,
    author: { select: forumAuthorSelect },
    location: true,
    locationLabel: true,
    pinned: true,
    official: true,
    score: true,
    commentCount: true,
    viewCount: true,
    createdAt: true,
    updatedAt: true,
    // Copy edits only (I3b; C-DATES): /help/[id]'s `dateModified` (`modifiedAt` below) and the
    // serialized post's `editedAt` (serialize.ts) both read it — never `updatedAt`.
    editedAt: true,
    media: {
      select: { storagePath: true, mimeType: true, width: true, height: true, altText: true, position: true },
      orderBy: { position: 'asc' },
    },
    votes: { where: { profileId: viewerId }, select: { value: true } },
    bookmarks: { where: { profileId: viewerId }, select: { postId: true } },
  } as const
}

export async function loadHelpCenter(): Promise<HelpCenterData> {
  // ⚠️ THE VIEWER IS NEEDED ONLY TO MARK THEIR OWN VOTES AND BOOKMARKS, so it comes from the locally verified token, not
  // getCurrentProfile() — an auth-server round trip plus a provision and a heartbeat on every render (speed plan item 6).
  // Accepted: a session revoked elsewhere keeps seeing its own vote marks until its token expires; /api/me, on the same
  // page load, still provisions and still asks the auth server. Profile.id IS the auth user id.
  // A UUID column cannot be compared against an arbitrary string, so signed-out reads
  // use the nil UUID — a value no Profile can hold — rather than skipping the relation.
  const viewerId = (await getCurrentProfileId().catch(() => null)) ?? '00000000-0000-0000-0000-000000000000'
  const select = postSelect(viewerId)

  const [answers, questions, reviews] = await Promise.all([
    // Curated answers: the eno-team posts seeded by scripts/sync-help-center.ts.
    // Ordered by SCORE first — upvotes are meant to reorder the FAQ, which is the
    // owner's "people can upvote info they liked". createdAt breaks ties so a fresh
    // seed with no votes yet still reads in its curated order.
    db.forumPost.findMany({
      where: { communitySlug: { in: HELP_TOPIC_SLUGS }, status: 'published', official: true },
      orderBy: [{ pinned: 'desc' }, { score: 'desc' }, { createdAt: 'asc' }],
      select,
      take: 120,
    }),
    // Community questions asked inside the help topics — the Reddit half of the page.
    db.forumPost.findMany({
      where: { communitySlug: { in: HELP_TOPIC_SLUGS }, status: 'published', official: false },
      orderBy: [{ score: 'desc' }, { createdAt: 'desc' }],
      select,
      take: 30,
    }),
    // Business reviews are READ-ONLY here (owner decision 2026-07-21): they surface as
    // cards that deep-link to the canonical storefront, and are NOT syndicated into
    // ForumPost rows. Review has no status/moderation column and Report cannot target a
    // Review, so a copy on the forum could outlive a removal on the storefront.
    // ⛔ NOT A REVIEW OF A GONE STOREFRONT (src/lib/storefront-gone.ts, owner 2026-10-02): the card's
    // only action is the link to the shop, and an ownerless shop with nothing public 404s.
    // `basis` (scripts/deal-confirmation-ddl.mjs) is read with the storefront's missing-column fallback: a database without
    // the column answers the same read without it, and every badge then reads as before.
    (async () => {
      // …nor of a storefront this edition does not show (edition-scope.ts): its page answers 404 here too.
      const where = { text: { not: '' }, seller: liveStorefrontWhere(), ...(await editionSellerScope()) }
      const base = {
        id: true,
        sellerId: true,
        rating: true,
        text: true,
        author: true,
        authorProfileId: true,
        conversationId: true,
        createdAt: true,
        seller: { select: { name: true, avatarUrl: true, avatarColor: true, verified: true, verifiedSeller: true, owner: { select: { avatarUrl: true, accountType: true } } } },
      } as const
      try {
        return await db.review.findMany({ where, orderBy: { createdAt: 'desc' }, take: 12, select: { ...base, basis: true } })
      } catch (e) {
        // ⛔ ONLY A MISSING COLUMN reads without basis (codex, 2026-11-11): after any other failure the provenance would make a
        // confirmed rental read "Verified buyer" — so those rows lose their provenance too (no badge, never a wrong one).
        const missing = isMissingRelation(e)
        const rows = await db.review.findMany({ where, orderBy: { createdAt: 'desc' }, take: 12, select: base })
        return rows.map((r) => ({ ...r, ...(missing ? {} : { conversationId: null, authorProfileId: null }), basis: null as string | null }))
      }
    })(),
  ])

  return {
    answers: answers.map(serializeForumPost),
    questions: questions.map(serializeForumPost),
    reviews: reviews.map((review) => ({
      id: review.id,
      sellerId: review.sellerId,
      sellerName: review.seller.name,
      sellerAvatarUrl: storefrontAvatarUrl(review.seller),
      sellerAvatarColor: review.seller.avatarColor,
      sellerVerified: review.seller.verifiedSeller || review.seller.verified,
      rating: review.rating,
      text: review.text,
      author: review.author,
      // Same provenance rule the storefront uses: a review born from a real
      // conversation is a verified purchase; seeded/legacy rows carry no badge.
      verifiedBuyer: Boolean(review.authorProfileId && review.conversationId),
      basis: review.authorProfileId && review.conversationId ? reviewBasis(review.basis) : null,
      createdAt: review.createdAt.toISOString(),
    })),
  }
}

/**
 * Up to `take` other official answers in the same help topic, most-read first — the "Related answers"
 * block under a thread (C-HELP-CENTER). No edition gate of its own is needed: the thread being read
 * already passed `HELP_TOPIC_SLUGS` (loadHelpThread), and these share its topic.
 */
export async function loadRelatedHelp(community: string, excludeId: string, take = 3) {
  return db.forumPost.findMany({
    where: { communitySlug: community, status: 'published', official: true, id: { not: excludeId } },
    orderBy: [{ viewCount: 'desc' }, { createdAt: 'asc' }],
    take,
    select: { id: true, title: true },
  })
}

/**
 * One help answer + its comment tree, for /help/[id]. Returns null when the id is not a
 * published post in a help topic — so a normal forum thread id 404s here rather than
 * rendering inside the Help Center chrome.
 *
 * ⚠️ AND `HELP_TOPIC_SLUGS` IS EDITION-SCOPED, WHICH MAKES THIS FUNCTION THE 404 ITSELF.
 * A topic declared services-only in src/lib/help-center.ts is absent from that list on a
 * MARKETPLACE build, so its articles do not match, this returns null, and
 * src/app/[lang]/help/[id]/page.tsx calls `notFound()`. That is a genuine 404 — no redirect, no
 * empty shell, no soft-404 that Google keeps in the index.
 *
 * This was live in production: `/help/help-vietnam-evisa-entry-basics` returned 200 on
 * eno.vn (a licensed sàn TMĐT that may not surface e-visa services) and was in its
 * sitemap, on 2026-08-01. The article is a database ROW, so the `.svc.` route exclusion
 * and the `resolveAlias` stubs — this repo's two usual instruments — could not reach it.
 * The topic declaration is the only lever the code owns.
 */
export async function loadHelpThread(id: string) {
  // The same viewer read as loadHelpCenter: the locally verified token, only to mark their own vote and bookmark.
  const viewerId = (await getCurrentProfileId().catch(() => null)) ?? '00000000-0000-0000-0000-000000000000'

  const post = await db.forumPost.findFirst({
    where: { id, status: 'published', communitySlug: { in: HELP_TOPIC_SLUGS } },
    select: postSelect(viewerId),
  })
  if (!post) return null

  const comments = await db.forumComment.findMany({
    where: { postId: id, status: 'published' },
    orderBy: [{ helpful: 'desc' }, { score: 'desc' }, { createdAt: 'asc' }],
    take: 200,
    select: {
      id: true,
      postId: true,
      parentId: true,
      body: true,
      authorName: true,
      authorRole: true,
      author: { select: forumAuthorSelect },
      helpful: true,
      score: true,
      replyCount: true,
      createdAt: true,
      updatedAt: true,
      votes: { where: { profileId: viewerId }, select: { value: true } },
    },
  })

  /**
   * ⛔ `modifiedAt` IS `editedAt ?? createdAt`, NEVER `updatedAt` (SEO wave B, I3c). It is the page's
   * `dateModified` and the sitemap's `<lastmod>` for the same URL (sitemaps/pages.xml), so the two
   * agree. `updatedAt` moves on every write to the row — a vote's score, a comment count, a view, a
   * re-run of the help-center sync — none of which changes the answer a reader sees. `editedAt` is
   * set by a real edit (the forum edit route; scripts/sync-help-center.ts since I3b), and an answer
   * never edited since it was seeded has none, so it falls back to its `createdAt`.
   */
  const modifiedAt = (post.editedAt ?? post.createdAt).toISOString()
  return { post: serializeForumPost(post), modifiedAt, comments }
}

import { NextResponse, after } from 'next/server'
import { db } from '@/lib/db'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { IDENTITY_MARK_TP_SELECT, identityMarkShownOnCard } from '@/lib/teachers/identity-mark'
import { teacherVideoState } from '@/lib/teachers/share'
import { writerVerified as writerVerification } from '@/lib/teachers/writer-verified'
import { getAdmin } from '@/lib/admin'
import { SUPPORT_SELLER_ID } from '@/lib/support-thread'
import { RENTAL_DESK_SELLER_IDS } from '@/lib/rental-check/desk-ids'
import { JOBS_DESK_SELLER_ID } from '@/lib/teachers/job-dms/constants'
import { JOB_DM_ON_VERSIONS } from '@/lib/teachers/job-dms/consent'
import { ApiError, route } from '@/lib/api/handler'
import { actingAccountMismatch } from '@/lib/api/acting-account'
import { MESSAGE_ROW_SELECT, serializeMessage } from '@/lib/messages'
import { globalTopReactions } from '@/lib/reaction-tally'
import { maskEmailHandle } from '@/lib/utils'
import { threadKind } from '@/lib/thread-kind'
import { HIDDEN_DESK_OWNER_EMAILS, isSellerHiddenHere } from '@/lib/edition-scope'
import { isPublicListing, isStorefrontGone } from '@/lib/storefront-gone'
import { syncBadgeToProfile } from '@/lib/native-push'
import { dayCoarse } from '@/lib/last-seen'
import { takesOffers } from '@/lib/taxonomy'
import { blockStateBetween } from '@/lib/user-blocks'
import { logError } from '@/lib/log'
import { isEnoRunPartner } from '@/lib/eno-run-partners'
import { partnerBuyUrl } from '@/lib/partner-buy'
import { appReviewGate } from '@/lib/app-review-gates'
import { iosHideVisaFor } from '@/lib/ios-hide-visa'
import { isEVisaProductListing } from '@/lib/evisa-listing'
import { storefrontAvatarUrl } from '@/lib/storefront-avatar'
import { SALE_FACTS_SELECT, saleFacts } from '@/lib/core/sale-loop'
import { mayReviewDeal } from '@/lib/trade-loop'
import { confirmsLeft, dealInScope, dealRequested, dealState, isDealKind, mayReviewServiceDeal, withdrawUntil, type DealKind } from '@/lib/service-deal'
import { dealListingCompliance, readDealConfirmation } from '@/lib/service-deal-server'
import { mayReviewChat } from '@/lib/chat-review'
import { readChatReviewFacts } from '@/lib/chat-review-server'
import { messagingGate } from '@/lib/enforcement'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * THE LISTING-LESS "eno team" DESKS — unowned Seller rows a person's thread is with, by seller id: the rental desks (the
 * availability check, src/lib/rental-check/desk-ids.ts) and the jobs desk (teacher job DMs,
 * src/lib/teachers/job-dms/constants.ts). Every one gets the same chrome below — no storefront, no trust, no review
 * prompt, either side — and the thread says which desk it is (`desk`).
 * ⚠️ NOT THE SUPPORT DESK, which keeps its "eno Support" page and its link (see counterpartStorefront below).
 * ⚠️ A NEW DESK GOES HERE AND IN edition-scope.ts's reachableDeskSellerIds, or its thread loses this chrome — or vanishes
 * from the inbox and thread-open the day the allow-list is armed.
 */
const DESK_BY_SELLER_ID: ReadonlyMap<string, 'rental' | 'jobs'> = new Map<string, 'rental' | 'jobs'>([
  ...RENTAL_DESK_SELLER_IDS.map((id) => [id, 'rental'] as const),
  [JOBS_DESK_SELLER_ID, 'jobs'],
])

/**
 * Is this teacher's "Message me matching jobs and cover lessons in eno chat" switch ON — their own under the CURRENT
 * notice, or eno's default-on (consent.ts JOB_DM_ON_VERSIONS), which is the rule the jobs desk sends by (desk.ts sendJobDm)?
 * ⚠️ FAILS SOFT TO false: a failed read (or the table not migrated yet) costs the teacher the two quick replies, never
 * the thread — they can still type STOP.
 * ⚠️ A PAUSED switch (pausedAt — run.ts) is still ON here, on purpose: the pause note asks the teacher to choose, and the
 * two chips under it ARE the choice — "Keep sending jobs" (their own tap re-arms it) or "Stop job messages" (for good).
 */
async function jobMessagesSwitchOn(profileId: string): Promise<boolean> {
  try {
    const c = await db.teacherJobDmConsent.findUnique({ where: { profileId }, select: { optIn: true, noticeVersion: true } })
    return !!c?.optIn && c.noticeVersion !== null && JOB_DM_ON_VERSIONS.includes(c.noticeVersion)
  } catch (e) {
    console.error('[conversations] job-messages switch read failed', e)
    return false
  }
}

/**
 * The e-Visa context of a thread that is BOUND to a case (Conversation.visaApplicationId).
 *
 * Everything here is a PUBLIC fact — a mode, a listing, a price, a rate — and nothing in it
 * decrypts a payload or touches applicant data. The applicant's own answers reach their
 * browser through GET /api/visa/applications/[id], which scopes by user_id; they never ride
 * on the thread payload, which both participants read.
 *
 * ⚠️ LAZY IMPORTS, on purpose (the records.ts / setVisaCheckoutStatus idiom). This route is
 * the most-polled endpoint in the app; the visa module graph (service-role Supabase client,
 * the shop catalogue, the FX quote) must not load on the ordinary messaging path. It is
 * pulled in only inside this function, i.e. only for a visa thread.
 *
 * ⚠️ MONEY IS SERVER TRUTH. The đồng price is re-read from the listing and the dollars are a
 * SERVER-ISSUED quote (src/lib/visa/fx.ts) minted here, at display time — never converted in
 * the browser, whose FX cache is up to 12h old. A null quote is the honest FX-down state: the
 * client renders the đồng price, says the dollar amount is unavailable, and disables paying.
 * The checkout route re-issues and re-compares its own quote before charging, so this one is
 * a DISPLAY value and a confirmation token, never an input to a charge.
 */
async function visaThreadContext(applicationId: string) {
  const [{ getVisaThreadMode }, { canonicalVisaListingId }, { resolveVisaProduct }, { quoteVisaUsd }, { visaPaymentsConfig }] = await Promise.all([
    import('@/lib/visa/dm-thread'),
    import('@/lib/visa/dm-flow'),
    import('@/lib/visa-shop'),
    import('@/lib/visa/fx'),
    import('@/lib/visa/payments'),
  ])
  const { expectedVisaReadyAt } = await import('@/lib/visa/eta')
  // CANONICAL, not event-derived (Phase 2): this listingId is what the client echoes back
  // to checkout as its confirmation token, so it must be the same read checkout compares
  // against — column first, legacy event fallback — or every pay attempt after a picker
  // selection would 409 `listing_selection_mismatch`.
  const [mode, listingId] = await Promise.all([
    getVisaThreadMode(applicationId),
    canonicalVisaListingId(applicationId),
  ])
  const product = listingId ? await resolveVisaProduct(listingId) : null
  const quote = product ? await quoteVisaUsd({ listingId: product.listingId, priceVnd: product.priceVnd }) : null
  return {
    applicationId,
    mode,
    product: product
      ? {
        listingId: product.listingId,
        title: product.title,
        entryType: product.entryType,
        speed: product.speed,
        priceVnd: product.priceVnd,
        currency: product.currency,
        // The tier's submission window, recomputed per request — a thread left open must
        // not keep offering a desk that closed twenty minutes ago.
        acceptingNow: product.window.acceptingNow,
        nextOpensIso: product.window.nextOpensIso,
        // ⚠️ THE AUTHORITATIVE READY INSTANT, computed on the SERVER at request time. The pay
        // card discloses this before taking money for a closed-desk order, and it must not be
        // derived from a `new Date()` in a client render — that hydrates differently and goes
        // stale across a cutoff/midnight/weekend boundary while the card sits open (codex +
        // Gemini). Null when no honest promise exists; the card then refuses to offer payment.
        expectedReadyIso: product.speed
          ? (expectedVisaReadyAt({ startedAt: new Date(), speed: product.speed })?.toISOString() ?? null)
          : null,
      }
      : null,
    quote,
    // WHICH providers, never a fee: visaPaymentsConfig().feeCents prices nothing now that
    // visa services are ordinary listings (see the note on the type).
    providers: visaPaymentsConfig()?.providers ?? [],
  }
}

// GET one conversation + its messages (participant-only). Marks the caller's
// unread count to 0 (opening the thread = read) — UNLESS ?peek=1.
//
// ⚠️ ?peek=1 is not an optimisation, it is a correctness fix. The inbox warms its
// cache by fetching threads the user has NOT opened: chat-context prefetches the top
// three the moment the list loads, and each row prefetches on touchstart. Every one of
// those hit this route and silently cleared unread, so the newest threads — precisely
// the ones that should carry a badge — were marked read milliseconds after rendering,
// and merely starting to SCROLL the list marked rows read. Prefetch passes peek=1;
// only a real open (messages/[id] load()) clears the count.
//
// WS6 — on route(). `auth: 'userId'`, which is what the old code called (getCurrentProfileId) and
// what this endpoint actually needs: `meId` is compared against buyerProfileId/sellerProfileId and
// echoed back as `me`. This is the most-polled endpoint in the app (~1.5s per open tab), so
// 'profile' would add a Profile read plus lazy provisioning to every poll — the exact hot path
// src/lib/admin.ts warns about. Branches held: guest → 401 auth_required · unknown thread → 404
// not_found · a desk thread on the marketplace edition → 404 not_found (deliberately
// indistinguishable) · non-participant → 403 forbidden · success → the same payload, peek and the
// unread-clearing write unchanged.
//
// ⚠️ ACCEPTED WIRE CHANGE ON THE FAILURE PATH ONLY: the conversation read, the unread update and
// threadKind were unguarded, so a DB rejection used to be Next's default 500 and is now
// {"error":"internal_error"} 500. The two blocks that already fail soft — the review lookup and
// visaThreadContext — keep their own catch and are untouched by this.
export const GET = route({ auth: 'userId', agent: true }, async ({ req, params, userId: meId, agent }) => {
  const { id } = params
  const search = new URL(req.url).searchParams
  // ⛔ AN AGENT'S READ IS ALWAYS A PEEK (2026-11-17): it must not clear the person's unread count or bell, nor tell the
  // other side "Đã xem" for messages the person has not seen.
  // …and so is a HEAD (Next answers it with this handler): it shows nobody anything.
  const peek = !!agent || req.method === 'HEAD' || search.get('peek') === '1'
  /**
   * ⚠️ `?opened=1` IS THE THREAD PAGE'S ONE-TIME "I AM LOOKING AT THIS" CALL (si-04), sent on the first
   * load of a thread and never by the 15s poll, the focus refetch or a prefetch. It clears this thread's
   * bell notifications EVEN WHEN NOTHING IS UNREAD: an offer notification can outlive a zero `myUnread`
   * (the counter was cleared on another device, or a read raced the notification's insert), and the bell
   * then kept saying "unread" for a thread the person had read. Keeping it off the poll is what keeps the
   * poll write-free (a poll clears the bell only alongside the unread write it already makes — see the
   * clear below). `peek` always wins — a prefetch is never an open.
   */
  const opened = !peek && search.get('opened') === '1'
  // What 'Đã xem' can vouch for (inbox-07): `counterpartSeen` below is read from the unread counters AFTER
  // this instant, so it covers exactly the messages created at or before it. Taken first, on purpose — a
  // message that lands mid-request falls outside the claim (shown 'Đã gửi'), never inside it.
  const seenAsOf = new Date().toISOString()

  const convo = await db.conversation.findUnique({
    where: { id },
    select: {
      id: true, buyerProfileId: true, sellerProfileId: true, buyerUnread: true, sellerUnread: true,
      // The e-Visa case this thread is bound to (null on every ordinary thread). It is what
      // every visa card is validated against server-side, and the client needs it to tell a
      // LIVE card from the inert history a rebound thread leaves behind.
      visaApplicationId: true,
      // The teacher's four "Identity verified" inputs (IDENTITY_MARK_TP_SELECT) and the listing's card cache
      // (`identityMarkNotice` — a scalar of the row already read, so no round-trip of its own) are read for the school's
      // ONE boolean below (`teacherIdentityVerified`) and never sent — not the account id, the name, the hide or the
      // cached version (the `listing` below is built field by field).
      listing: { select: { id: true, title: true, images: true, price: true, currency: true, priceUnit: true, negotiable: true, availabilityConfirmedAt: true, ...SALE_FACTS_SELECT, status: true, listingType: true, verified: true, affiliateUrl: true, verificationNotes: true, subcategorySlug: true, identityMarkNotice: true, category: { select: { slug: true } }, teacherProfile: { select: { status: true, videoOnRequest: true, ...IDENTITY_MARK_TP_SELECT, private: { select: { videoPath: true, phone: true } } } } } },
      // Teachers (2026-09-30): the teacher's revocable share — decides the thread's contact strip.
      teacherContactShare: { select: { revokedAt: true, phoneShared: true } },
      // …and the intro video sent on request (2026-10-07): its own grant, and the school's ask.
      teacherVideoShare: { select: { requestedAt: true, sharedAt: true, revokedAt: true } },
      // `owner.locale` / `buyer.locale` = the counterpart's persisted app language, the ONLY
      // signal the live-translation toggle keys off (contract A). It is a language preference,
      // not personal data: nothing here says who they are or where they are.
      // `officialPartner` → the client hides the contact strip entirely.
      // ⚠️ THIS READS THE CONVERSATION'S SELLER; THE ENFORCEMENT READS THE LISTING'S. Two sources
      // for one fact, which a reviewer rightly flagged. They cannot diverge, and the reason is
      // worth writing down rather than rediscovering: `Conversation.listingId` IS retargeted (in
      // api/conversations/route.ts retargetForListing and lib/visa/dm-flow.ts) but `sellerId` is
      // not, and both retargets are seller-scoped — the candidate lookup filters on
      // `sellerId: listing.sellerId`, and the visa retarget stays inside the one desk storefront.
      // So conversation.seller IS the listing's seller, by construction of the only two writers.
      // If a third retarget is ever added that does not filter by seller, this display and the
      // server's refusal will disagree and the buyer gets a hidden strip on a revealable listing.
      // Belt: the server is authoritative either way, so the failure is a missing affordance, not
      // a leak.
      seller: { select: { id: true, ownerId: true, name: true, avatarColor: true, avatarUrl: true, trustScore: true, trustTier: true, memberSince: true, reviewCount: true, officialPartner: true, owner: { select: { lastSeenAt: true, locale: true, avatarUrl: true, accountType: true, email: true } } } },
      buyer: { select: { displayName: true, email: true, avatarColor: true, avatarUrl: true, lastSeenAt: true, locale: true } },
      // Bounded (audit P2): the full history shipped on EVERY call × a 15s poll per
      // open tab. Last 200 in reverse, un-reversed below — covers any realistic
      // active thread; older history is simply not re-sent.
      // MESSAGE_ROW_SELECT (src/lib/messages.ts) rather than a hand-listed set: it carries
      // metaJson, so a card kind can never be added without the thread reading its payload.
      messages: { orderBy: { createdAt: 'desc' }, take: 200, select: MESSAGE_ROW_SELECT },
    },
  })
  if (!convo) throw new ApiError('not_found', 404)

  /**
   * ⚠️ 404, NOT AN EMPTY THREAD. The two editions share one database, so a user who applied on
   * eno.forum can hold a direct link to that conversation and open it on eno.vn. Suppressing the
   * CARDS would not be enough: both concierges write their answers as kind-less plain text, so the
   * whole exchange stays readable as ordinary messages.
   *
   * Deliberately indistinguishable from a thread that does not exist — the same answer a stranger's
   * conversation id gets, so this cannot be used to confirm that a visa service exists.
   */
  /**
   * ⚠️ THE TEST IS THE SELLER, SO IT MUST NOT BE NESTED UNDER "HAS A LISTING". It used to be
   * wrapped in `if (convo.listing?.id)`, which let a LISTING-LESS thread with a hidden seller stay
   * openable by id — while the inbox (api/conversations/route.ts) and the unread badge
   * (unread/route.ts) both excluded it on `sellerId` alone. The result was a thread you could not
   * see, could not count, and could still read if you held the link. The listing was never what
   * decided this; it was incidental to the query that fetched it.
   */
  // Per-edition — see the note in src/lib/edition-scope.ts on editionHiddenSellerIds.
  if (await isSellerHiddenHere(convo.seller?.id)) {
    throw new ApiError('not_found', 404)
  }

  const iAmBuyer = convo.buyerProfileId === meId
  const iAmSeller = convo.sellerProfileId === meId
  /**
   * ⛔ THE SUPPORT DESK CAN OPEN A SUPPORT THREAD — the read half of the same grant the send route
   * carries. Both support seller rows are unowned on purpose, so `sellerProfileId` is null and
   * nobody matched `iAmSeller`: a thread a person can reach over WhatsApp was one support could
   * not read. The grant is exactly `sellerId === SUPPORT_SELLER_ID` plus admin, edition-scoped by
   * that constant — it confers nothing on an ordinary buyer↔seller conversation.
   */
  const iAmSupport = !agent && !iAmBuyer && !iAmSeller && convo.seller?.id === SUPPORT_SELLER_ID && !!(await getAdmin())
  if (!iAmBuyer && !iAmSeller && !iAmSupport) throw new ApiError('forbidden', 403)

  // Mark my side read — but only WRITE when there's actually something to clear,
  // so the ~1.5s polling reads stay write-free.
  const myUnread = iAmBuyer ? convo.buyerUnread : convo.sellerUnread
  // Refresh the app-icon badge — reading messages is one of only two ways the count goes DOWN, and no
  // ordinary push fires here. Deliberately ONLY when something was cleared (this unread write, or the bell
  // clear at the end of the handler): this route is polled, and syncing on every poll would hammer APNs to
  // send the same number. Scheduled ONCE — after() runs when the response is finished, so a sync scheduled
  // here already counts the bell rows cleared further down.
  let badgeSyncScheduled = false
  const syncBadge = () => {
    if (badgeSyncScheduled) return
    badgeSyncScheduled = true
    after(() => syncBadgeToProfile(meId))
  }
  if (myUnread > 0 && !peek) {
    await db.conversation.update({
      where: { id },
      data: iAmBuyer ? { buyerUnread: 0 } : { sellerUnread: 0 },
    })
    syncBadge()
  }
  // The bell clear (si-04) runs at the END of this handler, after the response body is built — see there.

  /**
   * 'Đã xem' (inbox-07): has the OTHER side read everything in this thread? Their own unread counter is
   * the only read receipt the schema keeps, so it is exactly that — zero means every message (mine
   * included) has been seen. Not a per-message timestamp, and the client shows it under my newest
   * bubble only, where "seen" and "everything seen" are the same claim.
   */
  const counterpartSeen = (iAmBuyer ? convo.sellerUnread : convo.buyerUnread) === 0

  // Counterpart's public storefront id (so the chat header name can deep-link to
  // their seller/business page). As a buyer that's the listing's seller directly;
  // as the seller it's the buyer's own storefront, if they have one.
  // When I'm the seller, the counterpart is the buyer's own storefront (if they have
  // one) — fetch its trust fields in the same lookup that resolves the deep-link id.
  /**
   * ⚠️ A DESK THREAD (DESK_BY_SELLER_ID — the rental desks, the jobs desk) HAS NO STOREFRONT ON EITHER SIDE. The
   * person's counterpart is an unowned "eno team" desk: it has no page worth linking, and its `memberSince` is the day the
   * row was lazily created, so the trust meta below would label eno's own team a "New user". The
   * operator's counterpart is a person asking for help (or a teacher eno writes to about jobs), not a trading partner —
   * their shop (if any) has nothing to do with the thread. And with no seller id the buyer's review prompt cannot fire:
   * there was no deal to review. So: no seller id, no trust, both ways.
   */
  const desk = DESK_BY_SELLER_ID.get(convo.seller.id) ?? null
  const isDeskThread = desk !== null
  const buyerStorefront = iAmBuyer || isDeskThread
    ? null
    : await db.seller.findUnique({
        where: { ownerId: convo.buyerProfileId },
        select: { id: true, trustScore: true, trustTier: true, memberSince: true, reviewCount: true },
      })
  const counterpartSellerId = isDeskThread ? null : iAmBuyer ? convo.seller.id : (buyerStorefront?.id ?? null)
  /**
   * ⛔ IS THERE A STOREFRONT TO LINK? The header name deep-links `/sellers/<id>`, and an OWNERLESS shop that
   * had listings and has no public one left is gone — it 404s (src/lib/storefront-gone.ts, owner 2026-10-02:
   * the emptied SuperSports shop). The support desks are NOT: unowned but never holding a listing, their
   * "eno Support" page is live, and the header (and the native apps) open it.
   * ⚠️ `sellerId` ITSELF IS KEPT — the buyer's review prompt keys on it, and a past deal with a shop that
   * has since emptied is still a deal. Only the link goes.
   * ⚠️ THIS ROUTE IS POLLED (~1.5s per open thread), so it is free on the common path: the operator side's
   * counterpart is the buyer's OWN shop (owned, never gone), an owned seller answers without a query, and
   * the thread's own listing, when it is public, already proves the shop is live. Only a buyer looking at
   * an ownerless shop with no public listing in hand pays the indexed probes.
   * ⚠️ THE SUPPORT DESK SKIPS EVEN THAT. It is unowned with no listings BY CONSTRUCTION (support-thread.ts),
   * so never gone, and its thread is the one every buyer has — so it is answered by id (linked), not
   * re-proved every poll. The other edition's desk can't reach this route (`SUPPORT_SELLER_ID` is
   * build-scoped) and still answers correctly through the probes; the rental and jobs desks already have no seller id.
   */
  const counterpartStorefront = !!counterpartSellerId && !(iAmBuyer && convo.seller.id !== SUPPORT_SELLER_ID && await isStorefrontGone(convo.seller, isPublicListing(convo.listing) ? 1 : 0))

  // Trust meta for the chat header (under the counterpart's name). Only present when
  // the counterpart has a seller identity. `isNew` = account <30d old with no reviews
  // yet → the client shows a neutral "New user" chip instead of a positive badge
  // (asymmetric honesty). The raw responseRate number is intentionally NOT sent — the
  // response bucket needs a per-thread 90d conversation count we don't add to this
  // frequently-polled endpoint, so the client renders only score/tenure/new state.
  const trustSrc = isDeskThread ? null : iAmBuyer ? convo.seller : buyerStorefront
  const NEW_ACCOUNT_MS = 30 * 24 * 60 * 60 * 1000
  // Counterpart PRESENCE (owner 2026-07-23: bidirectional in threads) — the other
  // PERSON's heartbeat: the seller's owner Profile when I'm the buyer, the buyer's
  // Profile when I'm the seller. DAY-coarse only (dayCoarse), never a raw timestamp —
  // same contract as the PDP/storefront presence. Participant-gated above.
  const counterpartLastSeenDay = dayCoarse(iAmBuyer ? convo.seller.owner?.lastSeenAt ?? null : convo.buyer.lastSeenAt)
  const counterpartTrust = trustSrc
    ? {
        trustScore: trustSrc.trustScore,
        trustTier: trustSrc.trustTier,
        memberSinceYear: new Date(trustSrc.memberSince).getFullYear(),
        isNew: Date.now() - new Date(trustSrc.memberSince).getTime() < NEW_ACCOUNT_MS && trustSrc.reviewCount === 0,
        lastSeenDay: counterpartLastSeenDay,
      }
    : null

  // Buyer side only: has this conversation already produced a review? One indexed
  // exists-check (unique on Review.conversationId) powers the post-transaction
  // review prompt. Pre-migration DB (scripts/add-review-cols.mjs not yet run) the
  // column is absent → treat as not-reviewed instead of 500ing the whole thread.
  let hasReviewed = false
  if (iAmBuyer) {
    try {
      hasReviewed = !!(await db.review.findUnique({ where: { conversationId: id }, select: { id: true } }))
    } catch { hasReviewed = false }
  }
  // Buyer side, the review card's two halves — the review POST's own rule (mayReviewDeal), so the card never offers what
  // the route refuses: `mayReviewSale` — the seller named ME as the buyer and I never said "No"; `mayReviewOffer` — an
  // accepted offer here would
  // count (false for a taken-down listing, or once I said "No, I didn't buy this"). "The listing is sold" offered the
  // card to everyone who had asked about the item (sweep, 2026-10-22).
  const reviewFacts = iAmBuyer && convo.listing ? saleFacts(convo.listing) : null
  const mayReviewSale = !!reviewFacts && mayReviewDeal(reviewFacts, meId, false)
  const mayReviewOffer = !!reviewFacts && mayReviewDeal(reviewFacts, meId, true)

  const img = (() => { try { return (JSON.parse(convo.listing?.images || '[]')[0] as string) ?? null } catch { return null } })()

  // FAILS SOFT, ALWAYS. A visa lookup (Supabase, the shop catalogue, the FX feed) must never
  // be able to 500 somebody's chat: without this block the thread simply renders the cards as
  // inert history, which is the same thing the desk's own side sees.
  let visa: Awaited<ReturnType<typeof visaThreadContext>> | null = null
  if (convo.visaApplicationId) {
    try {
      visa = await visaThreadContext(convo.visaApplicationId)
    } catch (e) {
      console.error('[conversations] visa context failed', e)
    }
  }

  // ⚠️ THE SAME PREDICATE THE INBOX AND THE ADMIN QUEUE USE, never a second rule. The desk sells
  // visas AND trip planning from ONE Seller row, so the thread's seller cannot say which it is; the
  // anchor listing can, and threadKind is where that lives. The thread page needs it to suppress
  // affordances that make no sense at a form desk — "is this still available?" being the obvious one.
  // ⚠️ A SUPPORT THREAD HAS NO LISTING, so there is nothing to ask threadKind about — it answers
  // "what kind of listing anchors this", and the answer here is "none". See Conversation.listingId.
  const kind = convo.listing ? await threadKind({ listingId: convo.listing.id }) : null

  /**
   * THE SERVICE-DEAL LOOP (src/lib/service-deal.ts, owner 2026-11-11): on a rental / lesson / service thread, the SELLER's
   * confirm control (`deal`) and the BUYER's review card (`mayReviewService`, `dealKind`). In scope: an ordinary
   * 'listing' thread, never a desk (DESK_BY_SELLER_ID), never a taken-down listing — the same pure predicate the deal
   * route asks (it adds the visa / trip desk check by seller AND listing, which only the write pays for).
   * ⚠️ THE MOST-POLLED ROUTE: the row is read only by the thread's two people on an ordinary 'listing' thread (never a
   * desk, a visa / itinerary or a support thread), in its OWN fail-soft findUnique (never a relation of the query above —
   * a missing table would 500 every chat on both editions before the DDL); a failure reads as "no deal". The seller side
   * reads it only when in scope, and adds the same unique Review read the buyer side already makes, so an offer-path
   * review shows as 'reviewed'. With no deal to show, the keys are OMITTED, so every other payload is byte-identical.
   * ⛔ UNDO AND REVIEW NEVER OVERLAP (spec v3 A2): `withdrawUntil` only while now < confirmedAt + 10 min; `mayReviewService`
   * only from that instant on (mayReviewServiceDeal's 'review_not_open') — the next poll after it opens the buyer's card.
   * ⛔ THE BUYER'S SIDE: THE ROW DECIDES (2026-11-11). Once a DealConfirmation exists, `mayReviewService` and `dealKind`
   * come from the ROW (its kind, its listing, its storefront) — never the listing's CURRENT type — so a seller who
   * switched a confirmed rental to 'wanted' or 'sell' cannot hide the buyer's card. So the buyer side reads the row on
   * EVERY ordinary listing thread (one unique-index read, the hasReviewed lookup's cost; skipped once this out-of-scope
   * thread has a review — nothing could open then), and only a takedown of the deal's listing still closes the card. With
   * no row and an out-of-scope listing the keys stay OMITTED (byte-identical). The SELLER side stays scoped to the
   * listing as it is now: a confirm is a new act about a rental / lesson / service, and the deal route refuses any other.
   */
  const dealThread = (iAmBuyer || iAmSeller) && !isDeskThread && kind === 'listing' && !!convo.listing
  const scopeHere: DealKind | null = dealThread
    ? dealInScope({
      listing: convo.listing ? { listingType: convo.listing.listingType, categorySlug: convo.listing.category?.slug ?? null, complianceStatus: convo.listing.complianceStatus, verified: convo.listing.verified, verificationNotes: convo.listing.verificationNotes, affiliateUrl: convo.listing.affiliateUrl } : null,
      threadKind: kind,
      enoDesk: false,
    })
    : null
  // The rental / lesson / service the listing is NOW (the 2026-11-11 rules, unchanged), and apart from it a goods sale that a
  // buyer may ASK about (B, 2026-12-08) — a purchase is never the seller's to start, so it never counts as `dealKindHere`.
  const dealKindHere: DealKind | null = scopeHere === 'purchase' ? null : scopeHere
  const purchaseHere = scopeHere === 'purchase'
  // The visa / trip storefront (a HIDDEN_DESK_OWNER_EMAILS account's) takes no deal — the deal route's own desk check, answered
  // from the join already made (opus, round 6 of 2026-11-11), for both sides.
  const deskStorefront = HIDDEN_DESK_OWNER_EMAILS.includes(convo.seller.owner?.email?.toLowerCase() ?? '')
  let dealPayload: Record<string, unknown> = {}
  /** A deal row on the thread, as this (buyer's) read saw it — every poll reads it here; A's card answer follows it below. */
  let buyerSawDealRow = false
  if (iAmBuyer && !iAmSeller && dealThread && convo.listing && (dealKindHere || !hasReviewed)) {
    const dealRow = await readDealConfirmation(id, { failSoft: true })
    buyerSawDealRow = !!dealRow
    const rowKind: DealKind | null = dealRow && isDealKind(dealRow.kind) ? dealRow.kind : null
    const shownKind = rowKind ?? dealKindHere ?? (purchaseHere && !hasReviewed ? 'purchase' : null)
    if (shownKind) {
      let mayReviewService = false
      if (!hasReviewed && dealRow && rowKind) {
        try {
          const complianceStatus = await dealListingCompliance(dealRow, convo.listing)
          mayReviewService = mayReviewServiceDeal(dealRow, meId, { sellerId: convo.seller.id, complianceStatus }, new Date()).ok
        } catch (e) {
          // The polled route fails soft: an unreadable deal listing closes the card for this poll, never the chat.
          console.error('[conversations] deal listing read failed', e)
        }
      }
      /**
       * B — THE BUYER'S "I BOUGHT THIS" (owner 2026-12-08): 'pending' while their request waits on the seller; 'available' on a
       * claimed storefront (the thread's seller profile owns it — a row's seller is NOT NULL) while nothing stands on the
       * thread and a confirm is left (deal route canRequestDeal; the message thresholds are the client's to show and the
       * route's to refuse). Omitted otherwise, and a goods thread with nothing to ask sends no deal keys at all.
       */
      const claimed = !!convo.sellerProfileId && convo.seller.ownerId === convo.sellerProfileId && !deskStorefront
      const dealRequest = hasReviewed ? undefined
        : dealRequested(dealRow) ? 'pending'
        : claimed && (!!dealKindHere || purchaseHere) && dealState(dealRow, false) === 'none' && confirmsLeft(dealRow) > 0 ? 'available'
        : undefined
      if (rowKind || shownKind !== 'purchase' || dealRequest) {
        dealPayload = { mayReviewService, dealKind: shownKind, ...(dealRequest ? { dealRequest } : {}) }
      }
    }
  } else if (iAmSeller && dealThread) {
    // ⛔ THE SELLER'S CONTROL FOLLOWS THE STORED DEAL TOO (codex + opus, 2026-11-11): a confirmed rental switched to 'sell'
    // inside the 10 minutes keeps its undo (the deal route takes it from the row). No row and an out-of-scope listing: no keys.
    const dealRow = await readDealConfirmation(id, { failSoft: true })
    // ⛔ A PURCHASE ONLY ONCE THE BUYER ASKED: with no row, a goods thread gets no control — nor this Review read (shownKind is
    // null there, as before 2026-12-08).
    const shownKind = (dealRow && isDealKind(dealRow.kind) ? dealRow.kind : null) ?? dealKindHere
    if (shownKind) {
      let threadReviewed = false
      try {
        threadReviewed = !!(await db.review.findUnique({ where: { conversationId: id }, select: { id: true } }))
      } catch { threadReviewed = false }
      const until = withdrawUntil(dealRow, threadReviewed, new Date())
      // Off a listing that is no longer a rental / lesson / service, the control only stands while it can DO something —
      // the undo, or the state a buyer gave it; a fresh confirm there would always be refused (opus, round 2).
      const state = dealState(dealRow, threadReviewed)
      // A FRESH confirm is offered only where the deal route would take it (opus, round 5): the route also refuses eno's own
      // visa / trip storefront, which is no DESK_BY_SELLER_ID desk. That storefront is the one a HIDDEN_DESK_OWNER_EMAILS
      // account owns (deskSellerIds), and this thread's seller row already carries its owner — so the same question is
      // answered from the join already made, with NO query on this polled route (opus, round 6). Its visa and trip
      // threads never get here: they are 'visa' / 'itinerary' threads where those run, and that seller is hidden where not.
      // A purchase is confirmable only on the buyer's request, or as the re-confirm of a purchase row (the seller's own undo
      // within its 10 minutes) — the deal route's rule; a withdrawn rental switched to goods offers nothing.
      // And a waiting request is confirmable only as what the buyer asked (a rental asked, the listing now goods: nothing).
      const purchaseAsked = purchaseHere && dealRow?.kind === 'purchase'
      const askedFits = !dealRequested(dealRow) || dealRow?.kind === scopeHere
      const confirmable = askedFits && (!!dealKindHere || purchaseAsked) && (!!dealRow || !deskStorefront)
      if (confirmable || state !== 'none') {
        dealPayload = {
          deal: {
            kind: shownKind,
            state,
            confirmsLeft: confirmsLeft(dealRow),
            ...(until ? { withdrawUntil: until.toISOString() } : {}),
            // B: the buyer asked and is waiting — the chat shows "{name} says they bought this — Confirm?".
            ...(state === 'none' && dealRequested(dealRow) ? { requested: true } : {}),
          },
        }
      }
    }
  }

  /**
   * App Store gate `ugc-safety`: is this thread CLOSED by a block between its two people? The thread page
   * swaps the composer for a "conversation closed" banner instead of letting a send fail into a toast.
   * 'you_blocked' tells the blocker the way back (Settings › Privacy); 'blocked' tells the other side the
   * thread is closed — never who did it, which is the only other party anyway. A support operator is not
   * a party to a block (the desk has no profile). ⚠️ THIS ROUTE IS THE MOST-POLLED ONE: off ⇒ no query;
   * on ⇒ one primary-key read per poll (blockStateBetween). The key is OMITTED when open, so the gate-off
   * payload is byte-for-byte what it was.
   */
  const blockState = iAmSupport ? 'none' : await blockStateBetween(meId, iAmBuyer ? convo.sellerProfileId : convo.buyerProfileId)
  /**
   * A — "CHATTED WITH THIS SELLER" (owner 2026-12-08, src/lib/chat-review.ts): may the buyer rate the seller from this chat,
   * with no sale? The review POST's own rule over the same facts (readChatReviewFacts). ⚠️ ASKED ON THE ONE-TIME OPEN ONLY
   * (`?opened=1`): it costs a handful of reads, and the polled route stays as it was — the page keeps the answer between
   * polls (messages/[id]/page.tsx). Only an ordinary listing thread's buyer, unreviewed and open; the key is omitted on
   * every other read, so those payloads are byte-identical.
   */
  let mayReviewChatHere: boolean | undefined
  if (opened && iAmBuyer && !iAmSeller && kind === 'listing' && convo.listing && !isDeskThread && !deskStorefront && !hasReviewed && blockState === 'none') {
    try {
      const f = await readChatReviewFacts({ conversationId: id, buyerProfileId: meId, sellerProfileId: convo.sellerProfileId, sellerId: convo.seller.id, listingId: convo.listing.id })
      mayReviewChatHere = !!f.buyerCreatedAt && mayReviewChat({
        actorProfileId: meId, buyerProfileId: convo.buyerProfileId, sellerProfileId: convo.sellerProfileId, threadKind: kind, enoDesk: f.enoDesk,
        listing: { complianceStatus: convo.listing.complianceStatus, verified: convo.listing.verified, verificationNotes: convo.listing.verificationNotes },
        sellerFirstReplyAt: f.sellerFirstReplyAt, buyerMessages: f.buyerMessages,
        buyer: { createdAt: f.buyerCreatedAt, phoneVerified: f.phoneVerified, suspended: !!(await messagingGate(meId)) },
        blocked: f.blocked, threadHasReview: hasReviewed, hasDealRow: f.hasDealRow, sale: reviewFacts, acceptedOffer: f.acceptedOffer,
        sellerChatReviewed: f.sellerChatReviewed, now: new Date(),
      }).ok
    } catch (e) {
      // Fails soft: the card stays away for this visit, the chat never fails over it.
      console.error('[conversations] chat-review read failed', e)
      mayReviewChatHere = false
    }
  }
  // ⛔ A poll that sees a deal row (the buyer asked "I bought this", the seller confirmed, declined or withdrew) says false, so the
  // page drops the answer the open gave: the review POST refuses a chat review wherever a row stands (commit gate, 2026-12-08 —
  // a declined ask must not bring back a card that can only fail).
  if (mayReviewChatHere === undefined && buyerSawDealRow) mayReviewChatHere = false
  /**
   * WHO IS WRITING, FOR THE TEACHER ONLY (teacher DM ladder, owner 2026-10-13): any account may now start a teacher chat,
   * so the teacher sees whether this one is a verified business, has a live identity check, or is not verified yet —
   * before they tap Share. The PUBLIC verification (writer-verified.ts), never the DM rung and never a document; a revoked
   * identity reads as not verified. The teacher's side of a teacher thread only — nobody else pays the reads.
   */
  const writerVerified = iAmSeller && convo.listing?.listingType === TEACHER_LISTING_TYPE
    ? await writerVerification(convo.buyerProfileId).catch(() => null)
    : null
  /**
   * THE JOBS DESK, THE TEACHER'S SIDE ONLY (teacher job DMs, 2026-10-20): whether their job-messages switch is on. The
   * thread page offers "Keep sending jobs" / "Stop job messages" only then — after a STOP the desk's own acknowledgement
   * is the newest message, and "Keep sending jobs" under it would promise what a switched-off teacher will not get. One
   * primary-key read, for this thread kind and side only (nobody else pays it); fails soft (jobMessagesSwitchOn).
   */
  const jobMessagesOn = desk === 'jobs' && iAmBuyer ? await jobMessagesSwitchOn(convo.buyerProfileId) : null
  /**
   * …AND THE MIRROR, FOR THE SCHOOL (owner, 2026-10-15; AUTOMATIC since 2026-10-16): "Identity verified" about the
   * TEACHER, to the school or member writing to them (src/lib/teachers/identity-mark.ts, the ONE predicate the profile
   * line and the card tick ask too): shown while the teacher's identity check is LIVE and the profile's name is within the
   * ID's, unless the teacher hid it. Only the boolean leaves; never a reason, a name or a version.
   * ⚠️ THE MOST-POLLED ROUTE (a 15 s poll per open thread), and the mark is no longer an opt-in a handful of teachers
   * switch on — so it is GATED ON THE CARD CACHE the listing row already carries (identityMarkShownOnCard): no read at all
   * unless that cache holds today's value, which only a teacher the mark was last judged SHOWN for has — nearly every
   * teacher's is NULL. Then one indexed identity read per poll, no memo: a revocation or a lapse since the cache was
   * written shows on the very next poll. Fails closed: a cache wrongly empty (a sync that failed) hides the chip until
   * the next card pass. None on the teacher's own side, on any other thread, or on a thread closed by a block (false —
   * the school is told nothing there). Follows the mark, not the profile's visibility. ⚠️ FAILS SOFT: a failed read is
   * false.
   */
  const teacherRow = convo.listing?.listingType === TEACHER_LISTING_TYPE ? convo.listing.teacherProfile : null
  const teacherIdentityVerified = iAmBuyer && blockState === 'none' && teacherRow
    ? await identityMarkShownOnCard({
      profileId: teacherRow.profileId, fullName: teacherRow.fullName,
      identityMarkOn: teacherRow.identityMarkOn, identityMarkWithdrawnAt: teacherRow.identityMarkWithdrawnAt,
    }, convo.listing?.identityMarkNotice ?? null, new Date()).catch(() => false)
    : false
  /**
   * ⚠️ APP STORE GATE `ios-hide-visa` (D5 = b; src/lib/ios-hide-visa.ts) — off by default: no read, no field, the
   * payload is byte-identical. On, for the iOS app only, an ordinary-kind thread about a PARTNER's e-Visa product
   * (isEVisaProductListing — VietKite's live listings) is flagged, because that chat is where the partner takes the
   * application: the thread page makes it read-only there, like the desk's own e-Visa threads (`kind === 'visa'`).
   * Starting such a chat from the app is already refused (POST /api/conversations); this covers one begun on the web.
   * One primary-key read, and only for that user agent with the gate on.
   */
  // The APPLICANT side only: the seller (the partner answering, or the desk) keeps an ordinary thread (opus, review).
  const eVisaProduct = !!convo.listing && kind === 'listing' && iAmBuyer && appReviewGate('ios-hide-visa') && iosHideVisaFor(req.headers.get('user-agent'))
    && await db.listing.findUnique({ where: { id: convo.listing.id }, select: { subcategorySlug: true, attributes: true, category: { select: { slug: true } } } })
      .then((l) => !!l && isEVisaProductListing({ categorySlug: l.category.slug, subcategorySlug: l.subcategorySlug, attributes: l.attributes }))
      .catch(() => false)

  /**
   * THE PARTNER WELCOME'S "Send my number" (src/lib/partner-welcome.ts, src/components/marketplace/partner-phone-chip.tsx): the
   * CUSTOMER's own Profile.phone (verified-only — phone sign-in), read only for the thread's customer on an open thread with
   * an official partner or a welcome in this page of messages (a welcome older than the 200 loaded is merged in by the
   * client later, so the partner flag keeps "Send my number" right on a long thread — gate review); nobody else's number, and
   * no field at all otherwise. Fails soft (null → the chip offers "Add my number").
   */
  const myPhone = iAmBuyer && !iAmSeller && blockState === 'none' && (convo.seller.officialPartner || convo.messages.some((m) => m.kind === 'partner_welcome'))
    ? await (async () => {
      try { return (await db.profile.findUnique({ where: { id: meId }, select: { phone: true } }))?.phone ?? null }
      catch (e) { logError(e, { op: 'thread.myPhone' }); return null }
    })()
    : undefined

  /**
   * THE "BUY NOW" BUTTON'S LINK (src/lib/partner-buy.ts, owner 2026-11-23): the listing's AccessTrade link, for the thread's two
   * people only, on an open listing thread with an eno-run partner (a PINNED pair — the cheap in-hand test first, so every other
   * thread pays no read). The thread page shows it only as a "Buy now" button under the buy-now welcome or the shop's "Buy now"
   * line — never as text. Omitted otherwise; fails soft (no button).
   */
  const buyUrl = (iAmBuyer || iAmSeller) && blockState === 'none' && kind === 'listing' && !!convo.listing
    && isEnoRunPartner(convo.seller)
    ? await partnerBuyUrl(convo.listing.id).catch((e) => { logError(e, { op: 'thread.buyUrl' }); return null })
    : null

  const body = {
    id: convo.id,
    me: meId,
    // Present only on a thread with a partner welcome, for its customer (above) — every other payload is unchanged.
    ...(myPhone !== undefined ? { myPhone } : {}),
    // Present only on an eno-run partner's listing thread with a live buy link (above).
    ...(buyUrl ? { buyUrl } : {}),
    /** 'visa' | 'itinerary' | 'listing' — what this thread is ABOUT. */
    kind,
    // Which "eno team" desk this listing-less thread is with ('rental' | 'jobs', DESK_BY_SELLER_ID) — present only on a
    // desk thread, so every other payload is unchanged. The jobs desk's tappable links and quick replies key on it.
    ...(desk ? { desk } : {}),
    // The teacher's side of a jobs-desk thread only: their job-messages switch (see jobMessagesOn above).
    ...(jobMessagesOn !== null ? { jobMessagesOn } : {}),
    // App Store gate `ios-hide-visa` — present only when true (see above), so the gate-off payload is unchanged.
    ...(eVisaProduct ? { eVisaProduct: true } : {}),
    // The seller of the listing reveals nothing here (they ARE the contact) — the client
    // uses this to hide the "Request number / Zalo" action for the seller side.
    iAmSeller,
    // An OFFICIAL PARTNER shares no phone by agreement, so the client hides the whole contact strip
    // rather than offering a button the server will refuse with 403 partner_chat_only.
    // ⚠️ TOP-LEVEL, NOT INSIDE `listing`, DELIBERATELY. It is a Seller fact, and nesting it under
    // `listing` would send the next reader to the listing select above, where it does not exist —
    // and would become an outright lie the day a conversation retarget crosses sellers.
    sellerIsPartner: convo.seller.officialPartner,
    // A thread about a teacher profile: the strip becomes "Share my contact" (teacher) or the shared
    // contact / CV (recruiter). `shared` only — the details themselves come from /api/teachers/contact.
    teacher: convo.listing?.listingType === TEACHER_LISTING_TYPE
      ? (() => {
          // The share is served only while the profile is live (src/lib/teachers/share.ts).
          const live = convo.listing.status === 'active' && convo.listing.verified && convo.listing.teacherProfile?.status === 'live'
          // The intro video kept private and sent on request — the derivation the video routes enforce
          // (teacherVideoState): flags only, never the stored path; the school watches via /api/teachers/video.
          const v = teacherVideoState(convo.teacherVideoShare, convo.listing.teacherProfile ?? {}, live)
          // ⛔ A thread closed by a block tells the SCHOOL nothing the teacher shares — the contact share nor the video (as the
          // read routes answer only `blocked`); the TEACHER keeps both, so a share made before the block stays withdrawable
          // (gate review, 2026-10-08).
          const closedToSchool = iAmBuyer && blockState !== 'none'
          return {
            shared: !closedToSchool && !!convo.teacherContactShare && !convo.teacherContactShare.revokedAt,
            live,
            // A3 (owner, 2026-10-08): a phone is required only while "Our staff may call me" is on, so the TEACHER's share
            // button names what it will hand over ("Share my email & CV" without one). The teacher's own fact, sent to the
            // teacher only — never whether the number exists, to the school. A boolean: the number never leaves here.
            // ⛔ …and whether the standing share INCLUDED the phone (gate review, 2026-10-09 — TeacherContactShare.phoneShared,
            // the flag /api/teachers/contact serves the phone by): an "email & CV" share keeps saying so after a phone is
            // added, and offers "Share my phone too". Teacher only, like hasPhone — the school's own read already shows it.
            ...(iAmSeller ? {
              writerVerified,
              hasPhone: !!convo.listing.teacherProfile?.private?.phone,
              phoneShared: !!convo.teacherContactShare && !convo.teacherContactShare.revokedAt && convo.teacherContactShare.phoneShared === true,
            } : {}),
            // The school's side only — always a boolean there (false when closed, off or unreadable); never on the teacher's.
            ...(iAmBuyer ? { teacherIdentityVerified } : {}),
            video: closedToSchool
              ? null
              : { available: v.available, shareOn: v.shareOn, shared: v.shared, requested: v.requested, askAgain: v.askAgain },
          }
        })()
      : null,
    // availabilityConfirmedAt powers the buyer's instant "still available?" answer
    // (fresh seller confirmation → answered inline, no message sent).
    // ⛔ NULL ON A SUPPORT THREAD. Every consumer of this payload assumed a listing because every
    // conversation had one; support is the first that does not, and a fabricated placeholder would
    // have to be filtered out of the thread header, the offer bar and the review prompt separately.
    // `categorySlug` / `subcategorySlug` feed the buyer's category openers in a fresh thread (inbox-13,
    // src/lib/openers.ts openersFor) — the same facts the PDP's opener picker reads.
    listing: convo.listing ? { id: convo.listing.id, title: convo.listing.title, image: img, price: convo.listing.price, currency: convo.listing.currency, priceUnit: convo.listing.priceUnit, negotiable: takesOffers(convo.listing), listingType: convo.listing.listingType, availabilityConfirmedAt: convo.listing.availabilityConfirmedAt?.toISOString() ?? null, status: convo.listing.status, categorySlug: convo.listing.category?.slug ?? null, subcategorySlug: convo.listing.subcategorySlug ?? null } : null,
    // Has the other side read everything here? Drives 'Đã xem / Đã gửi' under my newest bubble — and only
    // for a message created by `seenAsOf` (server clock): anything of mine appended later, by any path, is
    // outside what this read could see.
    counterpartSeen,
    seenAsOf,
    // Buyer already reviewed this conversation → the thread UIs hide the review prompt.
    hasReviewed,
    mayReviewSale,
    mayReviewOffer,
    ...(mayReviewChatHere === undefined ? {} : { mayReviewChat: mayReviewChatHere }),
    // The service-deal loop (above): `deal` on the seller side, `mayReviewService` + `dealKind` on the buyer side — present
    // only on an in-scope thread.
    ...dealPayload,
    // `locale` drives the live-translation toggle: the client offers it ONLY when the
    // counterpart's app language is KNOWN and differs from the viewer's. Null (they have
    // never synced a language) means no toggle at all — we never guess a language from a
    // name, a listing, or an IP, because a wrong guess translates a message that did not
    // need it and hides the words the other person actually chose.
    counterpart: iAmBuyer
      ? { name: convo.seller.name, avatarColor: convo.seller.avatarColor, avatarUrl: storefrontAvatarUrl(convo.seller), sellerId: counterpartSellerId, storefront: counterpartStorefront, trust: counterpartTrust, locale: convo.seller.owner?.locale ?? null }
      : { name: convo.buyer.displayName || maskEmailHandle(convo.buyer.email) || 'Buyer', avatarColor: convo.buyer.avatarColor, avatarUrl: convo.buyer.avatarUrl, sellerId: counterpartSellerId, storefront: counterpartStorefront, trust: counterpartTrust, locale: convo.buyer.locale ?? null },
    // The e-Visa case this thread is bound to, and the desk state the cards render against
    // (mode · the picked product · the server-issued USD quote · which providers are live).
    // null on every ordinary conversation, and on a visa thread whose context lookup failed.
    visaApplicationId: convo.visaApplicationId,
    visa,
    // take:200 fetched newest-first — restore chronological order for the client.
    // `meta` is the card payload, parsed and RE-VALIDATED here (parseMessageMeta is a strict
    // zod parse that is tolerant on read): a row that predates the column, was written by
    // hand, or carries a version this build does not understand arrives as null and renders
    // as an inert bubble instead of a live prompt.
    // ⛔ THROUGH serializeMessage, NEVER HAND-BUILT. It is what redacts a recalled message's body
    //    (the row keeps it for dispute review — see prisma/schema.prisma) and what folds reactions
    //    per viewer so the raw profileIds never leave the server. Both are invisible when missed:
    //    the thread renders correctly while having been handed the text it is hiding.
    // ⛔ THE JOBS DESK'S OWN MESSAGES ARE FLAGGED `fromDesk` — the one sender whose links the thread page draws as links
    //    (src/lib/chat-links.ts) and under whose newest message the teacher gets the two quick replies. The desk OPERATOR
    //    is the thread's sellerProfileId (the rental-desk pattern); the teacher's messages — and any from an operator the
    //    thread has since been re-pointed away from — are not flagged. A boolean, never the sender's id. Jobs desk only:
    //    no other thread's messages change shape.
    // ⛔ …AND EVERY MESSAGE eno ITSELF WROTE IS FLAGGED `fromEno` (owner, 2026-11-23: "make it clickable for all previous and
    //    future dms from us any link clickable instant redirect"): a desk's operator in a desk thread, or — in this edition's
    //    support thread — anyone but the person it belongs to (replies come from the admin surface). Its links are drawn as
    //    links (chat-links.ts enoMessageLinks). Nobody else's message is ever scanned.
    messages: [...convo.messages].reverse().map((m) => {
      const wire = serializeMessage(m, meId)
      const byDesk = !!desk && !!convo.sellerProfileId && m.senderProfileId === convo.sellerProfileId
      const bySupport = convo.seller.id === SUPPORT_SELLER_ID && !!m.senderProfileId && m.senderProfileId !== convo.buyerProfileId
      return {
        ...wire,
        ...(desk === 'jobs' && byDesk ? { fromDesk: true as const } : {}),
        ...(byDesk || bySupport ? { fromEno: true as const } : {}),
      }
    }),
    // The site-wide top five, so the quick reaction bar shows what people actually use rather than
    // five glyphs picked in a constant. Cached for an hour per instance — see reaction-tally.ts.
    topReactions: await globalTopReactions(),
    ...(blockState === 'none' ? {} : { closed: blockState === 'mine' ? 'you_blocked' as const : 'blocked' as const }),
  }

  /**
   * THE BELL CLEARS WITH THE THREAD (si-04) — LAST, after the body above was built. If anything before this
   * throws, the person gets an error AND keeps the notification, rather than an error that already marked
   * it read. Still after the edition-404 and participant-403 checks above, still never on a peek.
   * Every unread notification that deep-links HERE is read — by `conversationId`, with NO type list: the
   * rental desk writes its notifications under a variable type (messages.ts), and a type allow-list would
   * leave those behind. Scoped to `recipientId: meId`, so it can only ever touch the caller's own rows.
   * TWO MOMENTS WRITE IT, and a poll with nothing unread is neither — so polling stays write-free:
   *   · the one-time OPEN (`?opened=1`), whatever the counter says: a stale offer notification on a
   *     thread whose messages are already read still clears;
   *   · any non-peek read that is ALREADY writing because messages were unread (the update above). That
   *     is the offer that arrives while the thread is open: the page refetches on it (realtime, or the
   *     15s poll), the counter is >0, and its bell row clears with it instead of waiting for the next
   *     open. The row is written right after the message's transaction, so the realtime refetch almost
   *     always finds it; a miss is still cleared by the next open.
   * ⚠️ FAILS SOFT. A bell that stays lit is a nuisance; a thread that 500s because of it is an outage.
   * `openCleared` tells the page its open really cleared (the request carried `?opened=1` AND the update
   * succeeded) — only then does it stop asking; a failed clear is retried on its next refetch.
   * Rows already stale on threads read before this shipped are a data backfill, not this change.
   */
  let notificationsCleared = 0
  let openCleared = false
  if (opened || (myUnread > 0 && !peek)) {
    try {
      const r = await db.notification.updateMany({
        // ⚠️ `createdAt <= seenAsOf`: only rows that existed when this request began reading the thread. A
        // notification inserted mid-request (an offer landing between the read and this update) is about a
        // message this response may not even carry — it stays unread for the next read to clear.
        where: { recipientId: meId, conversationId: id, read: false, createdAt: { lte: new Date(seenAsOf) } },
        data: { read: true },
      })
      notificationsCleared = r.count
      openCleared = opened
      if (r.count > 0) syncBadge()
    } catch (e) {
      console.error('[conversations] notification clear failed', e)
    }
  }
  // How many bell notifications this read just marked read — the page refreshes the bell only when this
  // is non-zero. Always 0 on a peek, and on a poll with nothing unread.
  return { ...body, notificationsCleared, openCleared }
})

// DELETE a conversation from MY inbox only (per-user hide, non-destructive).
// Stamps the caller's *DeletedAt = now(); the inbox query hides it until a newer
// message arrives, so it reappears if the other party replies. The conversation
// and its messages stay intact for the other participant.
//
// WS6 — on route(), `auth: 'userId'` for the same reason as the GET above: id comparison only.
// Branches held: guest → 401 auth_required · unknown thread → 404 not_found · non-participant →
// 403 forbidden · success → 204 with an EMPTY body, returned as a Response so the wrapper does not
// JSON-wrap it. ⚠️ Same accepted failure-path change: an unguarded DB rejection is now
// {"error":"internal_error"} 500 rather than Next's default 500.
//
// ⚠️ NOTE THE ASYMMETRY WITH THE GET: this handler does NOT hide desk threads on the marketplace
// edition. That is pre-existing and correct — deleting is per-user and reveals nothing, so a
// forum-created visa thread can still be removed from an eno.vn inbox. Left exactly as it was.
//
// ⛔ FIRST LINE: the DELETE waits out a 5s undo window, so the account that tapped it travels with it
// (src/lib/api/acting-account.ts). A different account's session → 409 account_changed, before any
// read. If both accounts are in this thread, the session's own inbox would otherwise lose it.
export const DELETE = route({ auth: 'userId' }, async ({ req, params, userId: meId }) => {
  if (actingAccountMismatch(req, meId)) throw new ApiError('account_changed', 409)
  const { id } = params

  const convo = await db.conversation.findUnique({
    where: { id },
    select: { buyerProfileId: true, sellerProfileId: true, sellerId: true },
  })
  if (!convo) throw new ApiError('not_found', 404)

  const iAmBuyer = convo.buyerProfileId === meId
  const iAmSeller = convo.sellerProfileId === meId
  /**
   * ⚠️ THE SUPPORT OPERATOR MAY CLEAR A DESK THREAD FROM THEIR INBOX (sweep, 2026-10-22) — the same grant the GET above
   * and the send route carry: this edition's support desk, plus admin. A desk seller is unowned, so sellerProfileId is
   * always null there and the operator got 403 on every delete ("Couldn't delete — try again", the row came back). The
   * desk side's stamp below is shared by every operator, as unread.ts already notes.
   */
  const iAmSupport = !iAmBuyer && !iAmSeller && convo.sellerId === SUPPORT_SELLER_ID && !!(await getAdmin())
  if (!iAmBuyer && !iAmSeller && !iAmSupport) throw new ApiError('forbidden', 403)

  await db.conversation.update({
    where: { id },
    data: iAmBuyer
      ? { buyerDeletedAt: new Date(), buyerUnread: 0 }
      : { sellerDeletedAt: new Date(), sellerUnread: 0 },
  })
  return new NextResponse(null, { status: 204 })
})

import { NextResponse } from 'next/server'
import { db } from '@/lib/db'
import { severityForReason } from '@/lib/trust'
import { reporterStanding } from '@/lib/enforcement-machine'
import { rateLimit } from '@/lib/ratelimit'
import { DISPUTE_WINDOW_MS, notifyDispute, respondentProfileId } from '@/lib/dispute'
import { ApiError, route } from '@/lib/api/handler'
import { appReviewGate } from '@/lib/app-review-gates'
import { REFILE_COOLDOWN_STATUSES, refileSuppressed } from '@/lib/report-refile'
import { fileContentReport } from '@/lib/reported-content'
import { isContentId, type ContentKind } from '@/lib/reported-content-pointer'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const REASONS = ['scam', 'counterfeit', 'sold', 'wrong-info', 'duplicate', 'offensive', 'other'] as const
type Reason = (typeof REASONS)[number]

// A report can target a listing and/or a storefront. Reports surface only in the
// /admin queue; an admin-confirmed report moves the target's trust score.
// The refile cooldown (24h after a rejected report) now lives in src/lib/report-refile.ts, shared with
// the content reports below; re-exported here unchanged for this route's own tests.
export { REFILE_COOLDOWN_MS, REFILE_COOLDOWN_STATUSES, refileSuppressed } from '@/lib/report-refile'
const MAX_OPEN_PER_LISTING = 50
/** The reasons a review / help reply / help post can be reported for — report-button.tsx's chat subset. */
const CONTENT_REASONS = new Set<string>(['scam', 'offensive', 'other'])

/**
 * The CONTENT a report names — App Store gate `ugc-safety` (plan R5): exactly one of `reviewId`,
 * `commentId` (a help-centre reply) or `postId` (a member's help post), cuid-shaped. Null for anything
 * else — none, two, or a malformed id — and the request then answers 'Missing target' like any report
 * with no target. Never consulted while the gate is off.
 */
function contentTargetOf(body: { reviewId?: unknown; commentId?: unknown; postId?: unknown }): { kind: ContentKind; id: string } | null {
  const given = ([['review', body.reviewId], ['help-comment', body.commentId], ['help-post', body.postId]] as const)
    .filter(([, v]) => v !== undefined && v !== null && v !== '')
  if (given.length !== 1) return null
  const [kind, id] = given[0]
  return isContentId(id) ? { kind, id } : null
}

// ⚠️ WS6 MIGRATION — AUTH PREAMBLE ONLY, AND `auth: 'profile'` IS THE CORRECT MODE HERE, not the
// cheaper `'userId'`. This route reads the Profile ROW: `falseReportStrikes` feeds the standing
// ladder and `reportCooldownUntil` gates the anti-abuse cooldown, both before anything else runs.
// Downgrading to `'userId'` would mean fetching that row by hand — the same DB read, minus the
// wrapper's lazy provisioning. Guest → 401 `auth_required`, unchanged.
//
// ⚠️ THE RATE LIMIT DELIBERATELY STAYS IN THE HANDLER. route() runs `rateLimit:` immediately after
// auth, but here the standing ladder (403 `reporting_blocked`) and the cooldown (429
// `report_cooldown`) come FIRST. Hoisting the limiter would turn a blocked reporter's 403 into a 429
// once they exhausted the bucket — a wire change, and a worse message (their block is permanent
// until appealed, not a cooldown). Same for `body:`, which route() would parse before both gates.
//
// ⚠️ SIX ERROR STRINGS HERE ARE NOT IN `src/lib/api/errors.ts` AND ARE LEFT ALONE: 'Invalid body',
// 'Invalid reason', 'Conversation not found', 'Listing not found', 'Seller not found', 'Missing
// target'. They contain SPACES, which is why the harvest regex in errors.ts (`[A-Za-z0-9_.-]+`)
// never saw them. They stay as literal NextResponse.json returns — route() passes a Response through
// untouched — because normalising them is a client-visible rename, not a migration.
//
// ⚠️ FAILURE-PATH WIRE CHANGE, DELIBERATE: the `throw e` re-raise in the P2002 backstop (and any
// other unguarded DB error) used to reach Next's default 500 and now answers
// `{"error":"internal_error"}` 500. The P2002-with-a-winner branch is unaffected.
export const POST = route({ auth: 'profile' }, async ({ req, profile: reporter }) => {
  // Reporting requires an account so reports are ATTRIBUTABLE — that's what makes
  // the anti-abuse rules possible (trust-weighting, false-report penalty, cooldown).
  //
  // Repeat-false-reporter ladder (Phase 3, protects good sellers): 1 strike → the
  // existing cooldown below; ≥2 → reports still land but pre-screened (triaged last);
  // ≥3 → reporting is off for this account (calm client copy; appeal via Help).
  const standing = reporterStanding(reporter.falseReportStrikes)
  if (standing === 'blocked') {
    throw new ApiError('reporting_blocked', 403)
  }

  // Anti-abuse: a reporter with confirmed-false reports is temporarily blocked.
  if (reporter.reportCooldownUntil && reporter.reportCooldownUntil > new Date()) {
    throw new ApiError('report_cooldown', 429)
  }
  const rl = await rateLimit('report', reporter.id, 10, '1 h', { strict: true })
  if (!rl.success) throw new ApiError('rate_limited', 429)

  let body: { listingId?: string; sellerId?: string; conversationId?: string; reviewId?: string; commentId?: string; postId?: string; reason?: string; detail?: string }
  try {
    body = await req.json()
  } catch {
    return NextResponse.json({ error: 'Invalid body' }, { status: 400 })
  }

  const reason = String(body.reason || '').trim() as Reason
  const detail = body.detail ? String(body.detail).trim().slice(0, 1000) : null
  // ⚠️ 'Invalid reason' is NOT an ApiErrorCode (space in the string) — kept verbatim, see the header.
  if (!REASONS.includes(reason)) return NextResponse.json({ error: 'Invalid reason' }, { status: 400 })

  const conversationId = body.conversationId ? String(body.conversationId).trim() : null
  // ⚠️ `let`, NOT `const`, and the chat branch below OVERWRITES it. This is the value that
  // decides which listing gets `verified: false` when an admin confirms the report
  // (api/admin/moderate/route.ts), so a body-supplied id is an unpublish primitive aimed at
  // any listing the reporter names. The chat branch's own comment already promised to leave it
  // null; it simply never did, so the promise held only for callers who did not send the field.
  let listingId = body.listingId ? String(body.listingId).trim() : null
  let sellerId = body.sellerId ? String(body.sellerId).trim() : null
  let targetProfileId: string | null = null

  if (conversationId) {
    // Reported FROM a chat: the reporter must be a participant, and the target is
    // the OTHER party (a buyer reports the seller; a seller reports the buyer). We
    // deliberately leave listingId null — a harassment report shouldn't auto-unpublish
    // the listing on confirm; it's about the person/conversation. conversationId links
    // the thread so an admin can read the exchange before deciding.
    const convo = await db.conversation.findUnique({
      where: { id: conversationId },
      select: { id: true, buyerProfileId: true, sellerProfileId: true, sellerId: true },
    })
    if (!convo) return NextResponse.json({ error: 'Conversation not found' }, { status: 404 })
    const iAmBuyer = convo.buyerProfileId === reporter.id
    const iAmSeller = convo.sellerProfileId === reporter.id
    // Never let someone report a thread they aren't part of.
    if (!iAmBuyer && !iAmSeller) throw new ApiError('not_participant', 403)
    // Server-derived from here on: whatever listingId the client sent is discarded. A chat report
    // is about the PERSON, so confirming it must not unpublish a listing — exactly what the
    // comment at the top of this branch says. Deduplication is unaffected: dupeWhere tests
    // conversationId first.
    listingId = null
    if (iAmBuyer) {
      sellerId = convo.sellerId
      targetProfileId = convo.sellerProfileId ?? null
    } else {
      targetProfileId = convo.buyerProfileId
      sellerId = null
    }
  } else if (listingId) {
    const listing = await db.listing.findUnique({
      where: { id: listingId },
      select: { id: true, sellerId: true, seller: { select: { ownerId: true } } },
    })
    if (!listing) return NextResponse.json({ error: 'Listing not found' }, { status: 404 })
    // Always derive the storefront from the listing — never trust a client-supplied
    // sellerId here, or a report about listing X could be attributed to seller Y.
    sellerId = listing.sellerId
    targetProfileId = listing.seller?.ownerId ?? null
    const openCount = await db.report.count({ where: { listingId, status: 'open' } })
    // Already heavily flagged — silently accept (don't reveal the cap).
    if (openCount >= MAX_OPEN_PER_LISTING) return { ok: true }
  } else if (sellerId) {
    const seller = await db.seller.findUnique({ where: { id: sellerId }, select: { id: true, ownerId: true } })
    if (!seller) return NextResponse.json({ error: 'Seller not found' }, { status: 404 })
    targetProfileId = seller.ownerId ?? null
  } else {
    // App Store gate `ugc-safety` (plan R5): a seller review, a help-centre reply or a member's help post.
    // ⛔ A CONTENT CASE, NOT A CASE AGAINST A PERSON OR A SHOP — every target column stays NULL and the
    // content is named by the case's system pointer row (src/lib/reported-content.ts has the four reasons,
    // the first being that the usual reporter of a review is the reviewed shop's owner, whose own deletion
    // an open report on their storefront would hold). Its own dedupe and cooldown, keyed on the content.
    const content = appReviewGate('ugc-safety') ? contentTargetOf(body) : null
    if (!content) return NextResponse.json({ error: 'Missing target' }, { status: 400 })
    // A review or a reply cannot be "sold", a "duplicate" or "counterfeit": the dialog offers these three,
    // and the server holds the same line (opus, gate round 1).
    if (!CONTENT_REASONS.has(reason)) return NextResponse.json({ error: 'Invalid reason' }, { status: 400 })
    const r = await fileContentReport(reporter, content, reason, detail)
    if (r.outcome === 'not_found') throw new ApiError('not_found', 404)
    if (r.outcome === 'cannot_report_self') throw new ApiError('cannot_report_self', 400)
    // Same three answers as every other surface, byte-for-byte: a silent accept (refile cooldown), the
    // reporter's own open case, a new case. The dialog renders the same confirmation for all three.
    if (r.outcome === 'suppressed') return { ok: true }
    if (r.outcome === 'duplicate') return { ok: true, id: r.id }
    return NextResponse.json({ ok: true, id: r.id }, { status: 201 })
  }

  // Can't report yourself.
  if (targetProfileId && targetProfileId === reporter.id) {
    throw new ApiError('cannot_report_self', 400)
  }

  // One open report per reporter per SURFACE — keyed on the exact thing reported
  // (this listing / this chat / this storefront/account). The old key was the seller
  // IDENTITY, which silently dropped a report about a DIFFERENT listing from the same
  // seller (it looked submitted but never landed). Per-surface fixes that.
  const dupeWhere = conversationId
    ? { conversationId }
    : listingId
      ? { listingId, conversationId: null }
      : {
          // ⛔ THE SHOP ITSELF, so only reports filed about the shop: one on a listing or a chat of the same owner carries
          // the same target, and matching it answered "sent" to a report that was never written. The unique indexes'
          // own rule (unique-constraints.mjs §5).
          listingId: null,
          conversationId: null,
          ...(targetProfileId ? { targetProfileId } : { targetProfileId: null, targetSellerId: sellerId }),
        }
  const dupe = await db.report.findFirst({
    where: { reporterProfileId: reporter.id, status: 'open', ...dupeWhere },
    select: { id: true },
  })
  // Duplicate → hand back the EXISTING case id (the reporter's own open case), so the tap is
  // accepted rather than swallowed.
  // ⚠️ THE REPORT DIALOG DELIBERATELY IGNORES THE ID, on this path and every other. It used to link
  // the case only when an id came back, which told the reporter which path answered, including the
  // two silent ones below. Every 2xx now renders the same confirmation (report-button.tsx submit;
  // pinned by report-paths.test.tsx).
  if (dupe) return { ok: true, id: dupe.id }

  // ⛔ THE DEDUPE ABOVE ONLY SEES `status: 'open'`, WHICH MAKES IT A HARASSMENT LOOP.
  // Once a case is dismissed it stops matching, so the same reporter can refile
  // against the same surface immediately — and every refile fires a fresh bell and
  // push at the respondent. Withdraw, refile, repeat: the per-listing cap counts only
  // OPEN reports, so it never trips either.
  //
  // A cooldown that survives resolution is what closes it. Keyed on the same
  // (reporter, surface) pair as the dedupe, so it inherits the per-surface fix
  // recorded above rather than re-introducing the seller-identity key that used to
  // swallow reports about a different listing.
  //
  // ⚠️ ONLY REJECTED OUTCOMES COOL DOWN. `confirmed` is deliberately excluded: a
  // reporter who was RIGHT last time must be able to report the same surface again,
  // and a repeat offender is exactly the case the queue needs to see. Cooling those
  // down would punish accurate reporting and hide a pattern from admins.
  // ⚠️ `...dupeWhere` LAST IS SAFE AND CHECKED: it only ever carries conversationId,
  // listingId, targetProfileId and targetSellerId, never `status`, so it cannot
  // override the status filter and turn this into dead code.
  // ⚠️ Several rows, not findFirst — the decision variable is the latest SETTLED
  // time, and no single ordering gives that when resolvedAt is nullable. Bounded at
  // 10 because a reporter with more than ten rejected reports against one surface is
  // already past any cooldown question.
  const closed = await db.report.findMany({
    where: {
      reporterProfileId: reporter.id,
      status: { in: [...REFILE_COOLDOWN_STATUSES] },
      ...dupeWhere,
    },
    orderBy: { createdAt: 'desc' },
    take: 10,
    select: { resolvedAt: true, createdAt: true },
  })
  if (refileSuppressed(closed)) {
    // ⚠️ Same shape as the per-listing cap above: accept silently rather than
    // erroring. Telling the reporter a cooldown exists tells a harasser exactly how
    // long to wait, and an error would also surface as a retry loop in the client.
    // Nothing is created, so no bell and no push reach the respondent.
    // ⚠️ No `id` here, unlike the open-duplicate path: there is no case to route into.
    // ⛔ KEEP THIS BYTE-IDENTICAL TO THE CAP'S ANSWER ABOVE (200 `{"ok":true}`): the wire never says
    // WHICH rule held (report-paths.test.tsx pins it). That no case was opened is not secret from
    // the reporter, whose own Disputes list shows it; the rule and its window are. The dialog shows
    // the same "Report sent" for every 2xx and never says a case was opened.
    return { ok: true }
  }

  let created: { id: string; targetProfileId: string | null; targetSellerId: string | null }
  try {
    created = await db.report.create({
      data: {
        listingId,
        conversationId,
        reporterProfileId: reporter.id,
        targetProfileId,
        targetSellerId: sellerId,
        reason,
        detail,
        severity: severityForReason(reason),
        status: 'open',
        // Dispute center: every report opens a case with a 72h evidence window in
        // which BOTH sides can post statements/evidence in the case room (/disputes).
        evidenceUntil: new Date(Date.now() + DISPUTE_WINDOW_MS),
      },
      select: { id: true, targetProfileId: true, targetSellerId: true },
    })
  } catch (e) {
    // Unique-index backstop (unique-constraints.mjs §5): a double-tap raced past the
    // findFirst dedup above — hand back the winner's case, same as the dupe branch.
    if ((e as { code?: string })?.code === 'P2002') {
      const winner = await db.report.findFirst({
        where: { reporterProfileId: reporter.id, status: 'open', ...dupeWhere },
        select: { id: true },
      })
      if (winner) return { ok: true, id: winner.id }
    }
    throw e
  }

  // ≥2 strikes → pre-screen the report: it stays in the queue (never silently drop a
  // possibly-real scam report) but sorts LAST and is excluded from the buyer-waiting
  // SLA. Raw + guarded — preScreen lands with scripts/add-ban-evasion.mjs; before it
  // the report simply stays un-screened (fail-open toward the buyer, never a 500).
  if (standing === 'prescreen') {
    try {
      await db.$executeRaw`UPDATE "Report" SET "preScreen" = true WHERE "id" = ${created.id}`
    } catch { /* migration pending */ }
  }

  // Open the loop on both sides (new with the dispute center — filing used to be
  // silent): the reporter gets their case link, the respondent gets due-process
  // notice + the 72h window. Guest storefront → unreachable → ex parte, as today.
  await notifyDispute(reporter.id, created.id, 'opened_reporter')
  const respondent = await respondentProfileId(created)
  if (respondent && respondent !== reporter.id) await notifyDispute(respondent, created.id, 'opened_respondent')

  // 201 (not the wrapper's default 200) → an explicit Response, which route() returns untouched.
  return NextResponse.json({ ok: true, id: created.id }, { status: 201 })
})

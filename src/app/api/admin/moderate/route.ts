import { NextResponse } from 'next/server'
import { revalidatePublicPath } from '@/lib/revalidate-lang'
import { db } from '@/lib/db'
import { route } from '@/lib/api/handler'
import { applyTrustEvent, chargedReportIds, landReportCharge, penalizeSeller, recomputeTrust, recordChargeReversals, settleReportCharges, writeReportCharge, SEVERITY_PENALTY, FALSE_REPORT_PENALTY, REPORT_COOLDOWN_DAYS } from '@/lib/trust'
import { removalClosedBy, REPORT_CLOSED_BY_REMOVAL_PREFIX } from '@/lib/trust-math'
import { forgetPulledListings, syncEnforcement } from '@/lib/enforcement'
import { partitionByIdentityGate, settleHolds } from '@/lib/compliance/seller-publish-gate'
import { APPEAL_NOTICE, pickLocale } from '@/lib/admin-macros'
import { DISPUTE_BODY_MAX, DISPUTE_WINDOW_MS, addDisputeMessage, notifyDispute, respondentProfileId } from '@/lib/dispute'
import { logError } from '@/lib/log'
import { tombstoneListingsTx } from '@/lib/core/listing-tombstone'
import { licenceBlockedIds } from '@/lib/core/licence-check'
import { deskSellerIds } from '@/lib/edition-scope'
import { licenceClearedWhere } from '@/lib/licence-stamp'
import { NOT_REMOVED } from '@/lib/listing-removed'
import { refreshListingSurfaces } from '@/lib/listing-surfaces'
import { contentCaseWhere, takeDownReportedContent } from '@/lib/reported-content'
import { windowExtendedBody } from '@/lib/dispute-window-row'
import { TEACHER_LISTING_TYPE, TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { adminWithdrawDeal, isMissingRelation, type AdminWithdrawResult } from '@/lib/service-deal-server'
import { NOT_A_REVIEW_SEATS_LISTING } from '@/lib/review-seat-accounts'
import { NOT_PHOTO_HELD, PHOTO_HELD_NOTE } from '@/lib/listing-photo-hold'
import { photoPassSoon } from '@/lib/listing-photo-hooks'
import { reviewSeatListingIds } from '@/lib/review-seat-listings'

export const dynamic = 'force-dynamic'

const DAY_MS = 86_400_000

/**
 * A CONTENT case — a report on a seller review, a help-centre reply or a member's help post (App Store
 * gate `ugc-safety`, plan R5; src/lib/reported-content.ts). It carries no target column at all: the
 * content is named by the case's system pointer row. No other path files a report with all four NULL
 * (api/report answers 'Missing target'; the AI and image-match reports carry a listing), so this costs
 * the ordinary confirm no query.
 */
const isContentCase = (r: { listingId: string | null; conversationId: string | null; targetProfileId: string | null; targetSellerId: string | null }) =>
  !r.listingId && !r.conversationId && !r.targetProfileId && !r.targetSellerId

// Notify the reported party (if they have an account) that their content was actioned.
// Deep-links into the dispute room, where the decision + appeal path live. In their
// language (Profile.locale, EN/VI). Best-effort.
async function notifyActioned(targetProfileId: string, reportId: string) {
  const p = await db.profile.findUnique({ where: { id: targetProfileId }, select: { locale: true } })
  const l = pickLocale(p?.locale)
  await db.notification.create({
    data: { recipientId: targetProfileId, type: 'dispute', title: APPEAL_NOTICE.title[l], body: APPEAL_NOTICE.body[l], actorName: 'eno.vn moderation', url: `/disputes/${reportId}` },
  }).catch((e) => logError(e, { op: 'moderate.appealNotice' }))
}

// Tell each reporter their case closed with no violation — but ONLY for rows the
// caller actually transitioned this instant (matched by the unique resolve stamp),
// so a bulk/target dismiss can't double-notify on a concurrent resolve or replay.
// The respondent, told at filing they had 72 hours to answer, learns it closed with no
// action — as a single dismiss tells them — once per person, so a 20-report pile-on
// sends one notice, not 20 (sweep 2026-10-22: bulk paths told only reporters).
// Returns the transitioned ids — the caller settles any appeal charge they carried.
async function notifyDismissedReporters(match: { resolvedBy: string; resolvedAt: Date } & Record<string, unknown>): Promise<string[]> {
  const rows = await db.report.findMany({
    where: { ...match, status: 'dismissed' },
    select: { id: true, reporterProfileId: true, targetProfileId: true, targetSellerId: true },
  })
  const seenTargets = new Set<string>()
  const told = new Set<string>()
  for (const r of rows) {
    if (r.reporterProfileId) await notifyDispute(r.reporterProfileId, r.id, 'decided_dismissed_reporter')
    const key = r.targetProfileId ?? (r.targetSellerId && `seller:${r.targetSellerId}`)
    if (!key || seenTargets.has(key)) continue
    seenTargets.add(key)
    const respondent = await respondentProfileId(r)
    if (respondent && !told.has(respondent)) {
      told.add(respondent)
      await notifyDispute(respondent, r.id, 'decided_closed_respondent')
    }
  }
  return rows.map((r) => r.id)
}

// A report re-opened by APPEAL and now resolved NOT a violation (dismissed / abusive) is a
// WON appeal: settleReportCharges re-derives trust + enforcement for whoever it charged
// (#15, audit 2026-09-23). BEST-EFFORT, like the abusive-reporter purge: the report row has
// already flipped, so a throw here would 500 a decision that landed, and a retry would hit the
// idempotency guard and never re-run it. Nothing is lost by logging instead — computeTrustV2
// already ignores the charge on a dismissed/abusive report, so the owner's next recompute (the
// daily pass at the latest) lifts it and syncEnforcement follows.
async function settleAppeal(reportIds: string[], onHeld?: (n: number) => void): Promise<void> {
  if (!reportIds.length) return
  await settleReportCharges(reportIds, { onHeld }).catch((e) => logError(e, { op: 'moderate.settleAppealCharge' }))
}

/**
 * ⛔ A TAKEDOWN PURGES THE HOME PAGE TOO (2026-10-13). Its 6h-ISR HTML carries cards — the feed's first page, the rails
 * and, since that day, the "Find a teacher" shelf, which has NO client fetch behind it — so a listing pulled here stayed
 * on the home page, clickable, for up to six hours. Called after each takedown write that landed (reject goes through
 * refreshListingSurfaces' `home` instead); best effort: the takedown itself has, and a stale home heals on its window.
 * ⛔ …AND /c/teachers WHEN THE LISTING IS A TEACHER'S PROFILE (2026-10-20). That page's 6h-ISR HTML names every live
 * profile — its grid's cards and, since SEO plan §3(a) item 12, a plain link to each profile past them ("More teachers",
 * c/[category]/teacher-links.tsx) — so a profile pulled here stayed named and linked there for up to six hours.
 * `teacher` is read off the row the takedown itself wrote (its `listingType`; reject reads it with the row it already
 * reads): no extra read, and another category's takedown leaves /c/teachers alone. Each purge is tried on its own.
 */
function purgeHome(op: string, teacher = false): void {
  try { revalidatePublicPath('/') } catch (e) { logError(e, { op }) }
  if (teacher) {
    try { revalidatePublicPath(`/c/${TEACHERS_CATEGORY_SLUG}`) } catch (e) { logError(e, { op }) }
  }
}

/**
 * open → confirmed WITH its charge, in one transaction (trust.ts writeReportCharge): neither lands without the other.
 * Null when the case was no longer open — the idempotency gate: a double-click or retry can't re-dock the score.
 * `penalty` null = re-closed uncharged. What follows from a committed charge (the score, then the enforcement ladder:
 * a frozen scam → held, conduct-restricted → throttled, a corroborated pattern → warned) is re-derived by the daily pass
 * from the same ledger, so a failure there is logged, the takedown and the notices still run,
 * and `scorePending` tells staff that the account's other listings are not re-judged yet.
 */
async function confirmWithCharge(
  report: { id: string; targetProfileId: string | null; targetSellerId: string | null },
  data: { status: 'confirmed'; severity: string; resolvedBy: string; resolvedAt: Date; decisionNote?: string | null },
  penalty: number | null,
  onHeld: (n: number) => void,
): Promise<{ scorePending: boolean } | null> {
  const done = await db.$transaction(async (tx) => {
    const { count } = await tx.report.updateMany({ where: { id: report.id, status: 'open' }, data })
    return count ? { charge: penalty === null ? null : await writeReportCharge(tx, report, penalty) } : null
  }, { timeout: 30_000 }) // a guest storefront's listings are re-scored inside it
  if (!done) return null
  let scorePending = false
  if (done.charge) {
    try {
      const res = await landReportCharge(done.charge)
      if (res && report.targetProfileId) scorePending = (await syncEnforcement(report.targetProfileId, res.breakdown, { persistedScore: res.score, triggerReportId: report.id, onHeld })) === false
    } catch (e) {
      logError(e, { op: 'moderate.landCharge', reportId: report.id })
      scorePending = true
    }
  }
  return { scorePending }
}

// Single admin endpoint for the moderation queue. Every action re-checks the
// session server-side via getAdmin() — never trust a client-side gate.
//
// With manual verification removed, listings publish instantly; admin's job is
// (1) clearing the rare held listing (restricted/low-trust accounts) and
// (2) RESOLVING reports — which is what moves trust scores.
//
// ⚠️ WS6 MIGRATION — THE AUTH PREAMBLE AND NOTHING ELSE, DELIBERATELY. This is the most
// consequential handler in the app: fourteen actions (fifteen since 'withdraw-deal', 2026-11-12) that
// dock trust, apply the enforcement ladder, pull listings from sale, purge a false reporter's confirmed
// history and write into dispute rooms.
// Every one of those is irreversible. So exactly two lines were replaced — `getAdmin()` and its 403
// — and the 350-line switch below is byte-for-byte what it was, including every `NextResponse.json`
// return, every `.catch(logError)` and the idempotency guards (`upd.count === 0 → 200 {"ok":true}`)
// that keep an admin double-click from double-docking a score.
//
// `auth: 'admin'` is the only admissible mode: it emits `{"error":"Forbidden"}` 403 with the
// capital F this route already emitted, and it re-checks the session server-side on every request
// via getAdmin() exactly as before. Admin powers must NOT be on `auth: 'userId'`, whose locally
// verified JWT means a revoked admin keeps their powers until the token expires (~1h) — handler.ts
// says so in as many words.
//
// ⚠️ NO `body:` SCHEMA, AND ON THIS ROUTE IT IS NOT A CLOSE CALL. Malformed JSON answers
// `{"error":"Invalid body"}` and a missing id answers `{"error":"Missing id"}` — both free text,
// neither an ApiErrorCode, so neither is expressible as `invalidBodyCode`. The actions
// read disjoint field sets (`ids` for the bulk pair, `severity` for confirms, `message` for
// dispute-message, `note` for the note pair, `confirmedAt` for withdraw-deal), so one schema could only be a permissive union that
// validates nothing while still 400ing the `String(body.x ?? '')` coercions that today accept a
// number. The hand parse stays.
//
// ⚠️ NO `rateLimit:` — there was none, and adding one to a moderation console would be a behaviour
// change smuggled in as a migration. It would also be the wrong shape: the wrapper's limiter runs
// BEFORE the body is read, so it could not distinguish a bulk-confirm over 100 reports from a
// set-note keystroke.
//
// Branches held, all fifteen actions: guest / non-admin → 403 `{"error":"Forbidden"}` · malformed
// JSON → 400 `{"error":"Invalid body"}` · no id on a non-bulk action → 400 `{"error":"Missing id"}`
// · empty ids on bulk-dismiss/bulk-confirm → 400 `{"error":"No ids"}` · unknown report or listing →
// 404 `{"error":"Not found"}` · extend-window or withdraw-deal on an already-resolved case → 409
// `{"error":"already_resolved"}` · remediated on a non-confirmed report → 400
// `{"error":"not_confirmed"}` · withdraw-deal with no live confirmation the admin saw (no chat on the
// report, no / a stale `confirmedAt`, withdrawn meanwhile) → 409 `{"error":"not_confirmed"}`, reviewed
// → 409 `{"error":"already_reviewed"}`, declined → 409 `{"error":"deal_declined"}`, before the deal
// DDL → 503 `{"error":"migration_pending"}` · dispute-message with empty text → 400 `{"error":"empty"}` ·
// unrecognised action → 400 `{"error":"Unknown action"}` · a takedown write that failed after the
// trust dock landed → 500 `{"error":"takedown_failed", …}` with the still-public listing ids (the
// partial-success contract moderation-client.tsx depends on, preserved exactly) · success → 200,
// per-action shape unchanged (`{ok:true}` · `{ok,dismissed}` · `{ok,confirmed,skipped}` ·
// `{ok,evidenceUntil}` · `{ok,id}` · `{ok,remediated}`).
//
// ⚠️ ONE BRANCH IS NOT BYTE-IDENTICAL: there is no try/catch around the switch, so a rejection from
// a Prisma call that is NOT individually caught — applyTrustEvent, penalizeSeller, the approve
// $transaction, addDisputeMessage, the report reads — used to reach Next's default 500 HTML and now
// returns `{"error":"internal_error"}` 500, logged with an `op`. That is an improvement (a
// structured code, and never the exception text, which here could carry a reporter's identity), but
// it IS a wire change on those failure paths and is stated rather than claimed away. The DELIBERATE
// 500s are untouched: `takedown_failed` still returns its own body, because its whole point is that
// the trust dock landed and the listing did not come down.
export const POST = route({ auth: 'admin' }, async ({ req, admin }) => {
  let body: { action?: string; id?: string; severity?: string; ids?: string[]; note?: string; decisionNote?: string; message?: string; confirmedAt?: string }
  try {
    body = await req.json()
  } catch {
    return NextResponse.json({ error: 'Invalid body' }, { status: 400 })
  }
  // Optional outcome note on resolutions — shown to BOTH parties in the dispute room
  // (unlike internalNote, which stays staff-only).
  const decisionNote = String(body.decisionNote ?? '').trim().slice(0, DISPUTE_BODY_MAX) || null

  const action = String(body.action || '')
  const id = String(body.id || '').trim()
  const isBulk = action === 'bulk-dismiss' || action === 'bulk-confirm'
  if (!id && !isBulk) return NextResponse.json({ error: 'Missing id' }, { status: 400 })

  // ⚖️ SELLER IDENTITY GATE: a report resolution re-derives the seller's enforcement state, and a
  // DOWNGRADE below `held` restores the listings the hold pulled — which, for an owner the gate
  // refuses, are PARKED instead of published. Every syncEnforcement below reports that count here,
  // and the actions that can trigger one add `held` to their body (only when non-zero, so with the
  // gate off every body is byte-for-byte what it was) for the console to toast.
  let syncHeld = 0
  const onHeld = (n: number) => { syncHeld += n }
  // …and `scorePending` when a confirm's recompute failed after its charge committed (confirmWithCharge).
  let scorePending = false
  const withHeld = <T extends Record<string, unknown>>(b: T) => ({ ...b, ...(syncHeld ? { held: syncHeld } : {}), ...(scorePending ? { scorePending: true } : {}) })

  const normSeverity = (v: unknown): 'minor' | 'moderate' | 'severe' =>
    (['minor', 'moderate', 'severe'].includes(String(v)) ? String(v) : 'moderate') as 'minor' | 'moderate' | 'severe'

  switch (action) {
    case 'set-note': {
      // Staff-only note on the case — never shown to users.
      await db.report.update({ where: { id }, data: { internalNote: String(body.note ?? '').slice(0, 2000) || null } }).catch((e) => logError(e, { op: 'moderate.internalNote' }))
      return NextResponse.json({ ok: true })
    }

    case 'append-note': {
      // ATOMIC append (audit P2): the AI panel used to read the note from a PROP and
      // send the full concatenation — a stale read-modify-write that dropped whatever a
      // NoteEditor save, a second admin, or an earlier AI save wrote in between. One
      // SQL statement appends server-side; the 2000-char cap is enforced in the SET.
      const line = String(body.note ?? '').slice(0, 500)
      if (line) {
        await db.$executeRaw`UPDATE "Report" SET "internalNote" = left(coalesce("internalNote" || E'\n', '') || ${line}, 2000) WHERE id = ${id}`.catch((e) => logError(e, { op: 'moderate.appendInternalNote' }))
      }
      return NextResponse.json({ ok: true })
    }

    case 'dismiss-target': {
      // Clear a pile-on: dismiss EVERY open report sharing this report's target identity.
      const report = await db.report.findUnique({ where: { id }, select: { targetProfileId: true, targetSellerId: true, listingId: true } })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const where = report.targetProfileId ? { targetProfileId: report.targetProfileId }
        : report.targetSellerId ? { targetSellerId: report.targetSellerId }
        : report.listingId ? { listingId: report.listingId }
        : (await contentCaseWhere(id)) ?? { id }
      const stamp = new Date()
      const upd = await db.report.updateMany({ where: { ...where, status: 'open' }, data: { status: 'dismissed', resolvedBy: admin, resolvedAt: stamp } })
      // Notify from the rows THIS call actually transitioned (matched by our exact
      // resolve stamp), not a pre-read snapshot — so a concurrent resolve / double
      // click can't double-fire or send a "no violation" note on a case another admin
      // just confirmed.
      const dismissedIds = await notifyDismissedReporters({ ...where, resolvedBy: admin, resolvedAt: stamp })
      // An open report under APPEAL swept up here is a won appeal — lift its charge (#15).
      await settleAppeal(dismissedIds, onHeld)
      return NextResponse.json(withHeld({ ok: true, dismissed: upd.count }))
    }

    case 'bulk-dismiss': {
      const ids = (body.ids || []).map((x) => String(x)).slice(0, 200)
      if (!ids.length) return NextResponse.json({ error: 'No ids' }, { status: 400 })
      const stamp = new Date()
      const upd = await db.report.updateMany({ where: { id: { in: ids }, status: 'open' }, data: { status: 'dismissed', resolvedBy: admin, resolvedAt: stamp } })
      const dismissedIds = await notifyDismissedReporters({ id: { in: ids }, resolvedBy: admin, resolvedAt: stamp })
      await settleAppeal(dismissedIds, onHeld) // won appeals in the batch (#15)
      return NextResponse.json(withHeld({ ok: true, dismissed: upd.count }))
    }

    case 'bulk-confirm': {
      const ids = (body.ids || []).map((x) => String(x)).slice(0, 100)
      if (!ids.length) return NextResponse.json({ error: 'No ids' }, { status: 400 })
      const severity = normSeverity(body.severity)
      const penalty = -SEVERITY_PENALTY[severity]
      // ONE read for the whole batch (was a sequential per-id findUnique). The per-id
      // updateMany below stays: its open→confirmed guard is the idempotency gate that
      // keeps a retry / concurrent resolve from double-docking trust.
      const reports = await db.report.findMany({
        where: { id: { in: ids } },
        select: { id: true, targetProfileId: true, targetSellerId: true, listingId: true, conversationId: true, reporterProfileId: true, appealedAt: true },
      })
      // ⛔ AN APPEAL NEVER MINTS A FIRST CHARGE — see confirm-report. One ledger read for the appeals in
      // the batch; a report that was never appealed is charged exactly as before, with no read.
      const appealed = reports.filter((r) => r.appealedAt)
      const charged = appealed.length ? await chargedReportIds(appealed) : new Set<string>()
      let confirmed = 0
      // Listing ids whose takedown write failed — the report is docked but the listing is STILL PUBLIC.
      const takedownFailures: string[] = []
      // Content cases (ugc-safety) whose takedown failed — nothing was committed: the review / reply is STILL
      // UP and the case still OPEN and untold, for the next Confirm (see confirm-report).
      const contentStillUp: string[] = []
      for (const report of reports) {
        const rid = report.id
        // A CONTENT case is decided BY its takedown, in one transaction (see confirm-report). `keepOpen: ids` —
        // a case in THIS batch on the same content is decided by this loop, not closed as a sibling behind
        // its back (which would count it as skipped; opus, gate round 2).
        if (isContentCase(report)) {
          let res: Awaited<ReturnType<typeof takeDownReportedContent>> = null
          try {
            res = await takeDownReportedContent(rid, admin, { onHeld, keepOpen: ids, decide: { status: 'confirmed', severity, resolvedBy: admin, resolvedAt: new Date() } })
          } catch (e) {
            logError(e, { op: 'moderate.takeDownContent', reportId: rid })
            contentStillUp.push(rid)
            continue
          }
          if (res) {
            if (!res.decided) continue // already resolved — nothing done
            if (report.reporterProfileId) await notifyDispute(report.reporterProfileId, rid, 'decided_upheld_reporter')
            confirmed++
            continue
          }
          // No pointer row: not a content case after all — decided below like any other report.
        }
        // A denied appeal of a case that never charged (closed by a listing removal) is re-closed uncharged.
        const unchargedAppeal = !!report.appealedAt && !charged.has(rid)
        const decided = await confirmWithCharge(report, { status: 'confirmed', severity, resolvedBy: admin, resolvedAt: new Date() }, unchargedAppeal ? null : penalty, onHeld)
        if (!decided) continue // already resolved — no double-dock
        scorePending ||= decided.scorePending
        // ⚠️ A FAILED TAKEDOWN MUST NOT BE COUNTED AS A CONFIRMATION. This used to swallow the
        // error and fall through to `confirmed++` and a 200, so staff were told a listing had been
        // pulled while it was still public and still selling. Logging it (WS4) made the failure
        // visible in Cloud Logging but changed nothing the operator sees.
        if (report.listingId) {
          try {
            const pulled = await db.listing.update({ where: { id: report.listingId }, data: { verified: false, identityHold: false } })
            revalidatePublicPath(`/listings/${report.listingId}`)
            // ⚠️ AFTER EVERY LANDED TAKEDOWN, not once after the loop. A later step that throws (a notice, a dock) ends
            // the request as internal_error, and a purge waiting for the loop's end would never be asked for. Not once
            // at the first one either: Next keeps ONE pending entry per tag, applied when the response completes and
            // stamped with the LAST call's time — the stamp is what decides which cached copies are stale — so a home
            // page regenerated between two takedowns of this batch must be older than the last of them.
            // /c/teachers too when the row is a teacher's profile (the row the write returns — see purgeHome).
            purgeHome('moderate.bulkConfirm.home', pulled.listingType === TEACHER_LISTING_TYPE)
          } catch (e) {
            logError(e, { op: 'moderate.unverifyListing', reportId: rid, listingId: report.listingId })
            // Do NOT throw: the trust dock above already landed for THIS report, and aborting the
            // loop would strand the remaining reports half-applied with no way for the client to
            // tell which. Record it and report the count instead.
            takedownFailures.push(report.listingId)
          }
        }
        if (report.targetProfileId) await notifyActioned(report.targetProfileId, rid)
        if (report.reporterProfileId) await notifyDispute(report.reporterProfileId, rid, 'decided_upheld_reporter')
        confirmed++
      }
      // Counts back to the client: `skipped` = ids that were missing or already
      // resolved (idempotency skips) — surfaced in the admin toast.
      // ⚠️ NON-2xx WHEN ANY TAKEDOWN FAILED. The trust docks DID land, so this is a partial
      // success and the body says exactly which listings are still public — the operator has to
      // pull those by hand. moderation-client.tsx throws on !res.ok, so this surfaces without a
      // client change; the point is that "some listings are still up" can never read as success.
      if (takedownFailures.length || contentStillUp.length) {
        return NextResponse.json(
          { error: 'takedown_failed', confirmed, skipped: ids.length - confirmed, stillPublic: takedownFailures, ...(contentStillUp.length ? { contentStillUp } : {}) },
          { status: 500 },
        )
      }
      return NextResponse.json(withHeld({ ok: true, confirmed, skipped: ids.length - confirmed }))
    }

    case 'approve': {
      // Publish a held listing and dismiss any open reports against it.
      const listing = await db.listing.findUnique({ where: { id }, select: { id: true, verified: true, verificationNotes: true } })
      if (!listing) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      // ⛔ NOR A PHOTO-HELD ROW (listing-photo-hold.ts): it goes back through its seller's real photo or "Photo is fine".
      if (listing.verificationNotes === PHOTO_HELD_NOTE) return NextResponse.json({ error: 'photo_check_required' }, { status: 409 })
      // ⛔ NOT AN e-VISA / LEGAL & PERMITS ROW eno HAS NOT CHECKED (owner, 2026-10-14 — licence-stamp.ts). A content
      // verdict is not a licence check: such a row goes live only through Catalogue › Licence checks, which compares the
      // provider's values with the copies it emailed. 409 BEFORE any write, so its reports stay open as they are. This
      // action has no button in the console; the refusal is for the API caller who reaches for it anyway.
      const desk = await deskSellerIds()
      if ((await licenceBlockedIds([id], desk)).size) return NextResponse.json({ error: 'licence_check_required' }, { status: 409 })
      // ⛔ NOR A REVIEW SEAT'S LISTING, EVER (src/lib/review-seat-accounts.ts REVIEW_SEAT_HELD_NOTE — round 3, 2026-11-14):
      // an outside reviewer's test post is not for sale. 409 before any write — not parked either, which a release would
      // publish — and its reports stay as they are. By owner; the write below ANDs the same test.
      if ((await reviewSeatListingIds([id])).length) return NextResponse.json({ error: 'review_seat_listing' }, { status: 409 })
      // ⚖️ SELLER IDENTITY GATE (gate on only): the approval is a CONTENT verdict and still dismisses
      // the reports, but if the owner cannot publish yet the listing is PARKED (identityHold) rather
      // than published — releaseIdentityHolds() publishes it when they verify. `held: 1` tells the
      // console so the operator is not told a listing went live that did not. Gate off → `allowed`
      // is [id] with no read, and this is the old write verbatim.
      // ⚠️ An approval of a listing that is ALREADY verified changes nothing and is not parked — the
      // gate governs entering public state, and approving must never become a takedown.
      const { held: gated } = await partitionByIdentityGate([id])
      let held = gated.length && !listing.verified ? 1 : 0
      const dismissStamp = new Date()
      // ⛔ ONE TRANSACTION, AND THE REPORTS ARE DISMISSED ONLY IF THE LISTING WRITE MATCHED (commit gate, 2026-10-14): a
      // write the guards below make miss (a tombstone, or an e-Visa / Legal & permits row an edit re-held after the check
      // above) must not close the complaints while nothing was approved — it answers like the check would have.
      const approved = await db.$transaction(async (tx) => {
        // The publish clears identityHold: a row parked earlier for an owner the gate now allows must
        // not go live still carrying a hold (a live row with identityHold=true is one a later release
        // or a takedown that forgot the column could mis-handle). The response is unchanged.
        // ⛔ updateMany, CONDITIONAL (2026-10-14): never a tombstone (NOT_REMOVED — the guard this write lacked: an
        // approve used to republish a removed listing), and licenceClearedWhere — an edit that re-held an e-Visa /
        // Legal & permits row between the check above and this write makes it match nothing.
        const { count } = await tx.listing.updateMany({ where: { id, ...NOT_REMOVED, AND: [licenceClearedWhere(desk), NOT_A_REVIEW_SEATS_LISTING, NOT_PHOTO_HELD] }, data: held ? { verified: false, identityHold: true } : { verified: true, identityHold: false, verificationNotes: null } })
        if (count !== 1) return false
        await tx.report.updateMany({
          where: { listingId: id, status: 'open' },
          data: { status: 'dismissed', resolvedBy: admin, resolvedAt: dismissStamp },
        })
        return true
      })
      if (!approved) {
        return (await licenceBlockedIds([id], desk)).size
          ? NextResponse.json({ error: 'licence_check_required' }, { status: 409 })
          : NextResponse.json({ error: 'Not found' }, { status: 404 })
      }
      // Approving the listing clears an APPEALED report on it too — that is a won appeal, so
      // its charge (and the enforcement it drove) lifts now (#15). Only the rows THIS call
      // dismissed (matched by the resolve stamp); settleReportCharges ignores un-appealed ones.
      const approvedDismissed = await db.report.findMany({
        where: { listingId: id, status: 'dismissed', resolvedBy: admin, resolvedAt: dismissStamp, appealedAt: { not: null } },
        select: { id: true },
      }).catch((e) => { logError(e, { op: 'moderate.approveAppealLookup' }); return [] }) // best-effort, see settleAppeal
      if (approvedDismissed.length) await settleAppeal(approvedDismissed.map((r) => r.id), onHeld)
      // A verification that landed between the decision and the park: released now, and not held.
      if (held && (await settleHolds([id]))) held = 0
      photoPassSoon([id], 'pass')
      revalidatePublicPath(`/listings/${id}`)
      // …and the home page, as every takedown here purges it: the other direction, so an approved teacher is back on the
      // "Find a teacher" shelf — which has no client fetch — within the edge cache's window rather than the home page's
      // six hours (review, 2026-10-13). After EVERY approval: a "did this one publish?" test on the row read before the
      // write could race a concurrent relist, and an approval that published nothing costs one regeneration.
      purgeHome('moderate.approve.home')
      // `held` only when non-zero: with the gate off the body stays byte-for-byte `{"ok":true}`.
      return NextResponse.json(held ? { ok: true, held } : { ok: true })
    }

    case 'reject': {
      // ⛔ A TOMBSTONE, NOT A DELETE (2026-10-01 — src/lib/listing-removed.ts). This was
      // `db.listing.delete`, which also CASCADED the listing's reports (and every buyer's chat about
      // it): the moderation evidence went with the listing. Law 122/2025 Art 17.1(e) keeps posted
      // information for at least a year. Now: status 'removed' + unpublished, with a compliance_audit
      // row naming this moderator and the decision note. The partner externalId is KEPT, so a re-sync
      // cannot republish it.
      //
      // ⛔ AND THE CASE CLOSES, AS IT DID WHEN THE DELETE TOOK THE REPORTS WITH IT (2026-10-01, review).
      // The cascade was what made "Remove listing" close the case: the listing's reports vanished and
      // so did the queue entry. Kept rows stayed OPEN — the case sat in the queue after the removal,
      // blocked the tombstone's retention scrub (it skips a tombstone with an open report) and kept the
      // seller under the "open report" delete hold. So the listing's OPEN reports are resolved in the
      // same transaction as the tombstone: status 'confirmed' (the listing was removed — the dispute
      // room tells the reporter "upheld and action was taken"), by this moderator, with the decision
      // note. ⚠️ WITH NO TRUST CHARGE: the old path docked nothing, and the charge is the Confirm
      // button's job (a charge is a report_confirmed TrustEvent — trust.ts reads those, not the
      // status — so a confirmed report without one weighs nothing). An APPEALED report on the listing
      // (re-opened, its earlier charge still standing) is decided the same way: the charge it already
      // carries keeps standing, exactly as when the old cascade deleted the report.
      // `listingType`: whether the removal also purges /c/teachers (below) — read with the row, never on its own.
      const listing = await db.listing.findUnique({ where: { id }, select: { id: true, verified: true, listingType: true } })
      if (!listing) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const stamp = new Date()
      // ⚠️ LABELLED AS A REMOVAL CLOSURE (`listing-removed:<admin>`, trust-math.ts) so staff can tell this
      // uncharged 'confirmed' from a Confirm's. Its respondent may still appeal; denying that appeal does
      // not charge either (confirm-report: an appeal never mints a first charge).
      const closedBy = removalClosedBy(admin)
      const { removed, resolved } = await db.$transaction(async (tx) => {
        const removed = await tombstoneListingsTx(tx, [id], { actor: { kind: 'moderator', email: admin }, reason: 'moderation_rejected', note: decisionNote })
        // Also when the listing was ALREADY a tombstone (removed from the admin console earlier): the
        // moderator's decision on the case is the same, and the case must still leave the queue.
        const upd = await tx.report.updateMany({
          where: { listingId: id, status: 'open' },
          data: { status: 'confirmed', resolvedBy: closedBy, resolvedAt: stamp, ...(decisionNote ? { decisionNote } : {}) },
        })
        return { removed: removed.length, resolved: upd.count }
      })
      // The cached page (/listings/<id>, both languages) AND AI search — refreshListingSurfaces purges
      // and de-indexes anything no longer public. The old hard delete purged the page only.
      // `home`: the home page's 6h-ISR HTML carries cards too — its feed, rails and, since 2026-10-13, its "Find a
      // teacher" shelf — so a removed listing leaves it within the edge cache's five minutes, not its six hours.
      // `teachers`: a removed teacher profile leaves /c/teachers the same way — its grid and its "More teachers" list
      // name every live profile (see purgeHome).
      refreshListingSurfaces([id], 'moderate.reject', { home: true, teachers: listing.listingType === TEACHER_LISTING_TYPE })
      // The reporters' case rooms now survive the removal, so tell them how it ended — only for the
      // rows THIS call resolved (matched by the resolve stamp), as notifyDismissedReporters does.
      // Best-effort: the decision has landed.
      if (resolved) {
        try {
          const rows = await db.report.findMany({
            where: { listingId: id, status: 'confirmed', resolvedBy: closedBy, resolvedAt: stamp },
            select: { id: true, reporterProfileId: true },
          })
          // ⛔ ONE REPORTER'S FAILED NOTICE MUST NOT ABANDON THE REST — each is its own best effort.
          for (const r of rows) {
            if (!r.reporterProfileId) continue
            try {
              await notifyDispute(r.reporterProfileId, r.id, 'decided_upheld_reporter')
            } catch (e) {
              logError(e, { op: 'moderate.rejectNotifyReporters', reportId: r.id })
            }
          }
        } catch (e) {
          logError(e, { op: 'moderate.rejectNotifyReporters' })
        }
      }
      return NextResponse.json({ ok: true, removed, resolved })
    }

    case 'unpublish': {
      // A takedown that leaves no report, so it also drops the licence hold's mark (licence-stamp.ts LICENCE_HELD_NOTE):
      // approving the listing's licence later must not publish what a moderator unpublished.
      const pulled = await db.listing.update({ where: { id }, data: { verified: false, identityHold: false, verificationNotes: null } })
      revalidatePublicPath(`/listings/${id}`)
      purgeHome('moderate.unpublish.home', pulled.listingType === TEACHER_LISTING_TYPE)
      return NextResponse.json({ ok: true })
    }

    case 'confirm-report': {
      // Confirm → dock the TARGET's trust by the severity weight and pull the
      // offending listing. Works for owned accounts (audited via event log) AND
      // guest sellers (Seller mirror docked directly via penalizeSeller).
      const report = await db.report.findUnique({
        where: { id },
        select: { id: true, status: true, targetProfileId: true, targetSellerId: true, listingId: true, conversationId: true, severity: true, appealedAt: true },
      })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const contentCase = isContentCase(report)
      const sevInput = String(body.severity || '')
      const severity = (['minor', 'moderate', 'severe'].includes(sevInput)
        ? sevInput
        : report.severity || 'moderate') as 'minor' | 'moderate' | 'severe'
      // ⛔ AN APPEAL NEVER MINTS A FIRST CHARGE (2026-10-01, review). A case closed by a listing removal
      // ('reject' above, the admin console's "Remove") is 'confirmed' with NO charge, and its respondent is
      // offered "Appeal with proof"; the appeal re-opens it (open + appealedAt). Confirming it here — the
      // moderator DENYING the appeal — used to write report_confirmed for the first time: dedupe in
      // computeTrustV2 keeps the EARLIEST charge per report, and there was none, so contesting a removal
      // created the penalty it contested. A denied appeal re-closes the case as it was: one that never
      // charged stays uncharged (the ledger says so — chargedReportIds; the removal's resolvedBy label is
      // wiped by the appeal, so it cannot be the test), one that charged is re-confirmed exactly as before.
      // A report that was never appealed is a first decision and is charged as always, with no read.
      // ⚠️ READ BEFORE THE FLIP: a failed read must leave the case open (retryable), not confirmed with
      // the charge decision lost behind the idempotency guard below.
      const unchargedAppeal = !!report.appealedAt && !(await chargedReportIds([report])).has(id)
      // ⚠️ A CONTENT CASE (ugc-safety: a report on a review or a Help-centre reply/post) IS DECIDED BY ITS
      // TAKEDOWN — the open→confirmed flip runs INSIDE the removal's transaction, so the decision and the
      // removal commit together or not at all (src/lib/reported-content.ts). A failure answers 500 with
      // nothing committed: the case still open, the content up, nobody told; the next Confirm is an ordinary
      // one. A concurrent Dismiss cannot interleave (it finds the case no longer open, or this finds it so),
      // and no half-state needs releasing — the three earlier orderings each left one (codex + opus, gate
      // rounds 2-6). Nobody's trust is docked: the case has no target.
      if (contentCase && report.status === 'open') {
        let res: Awaited<ReturnType<typeof takeDownReportedContent>> = null
        try {
          res = await takeDownReportedContent(id, admin, { onHeld, decide: { status: 'confirmed', severity, resolvedBy: admin, resolvedAt: new Date(), decisionNote } })
        } catch (e) {
          logError(e, { op: 'moderate.takeDownContent', reportId: id })
          return NextResponse.json({ error: 'takedown_failed', reportId: id }, { status: 500 })
        }
        if (res) {
          if (res.decided) {
            const r = await db.report.findUnique({ where: { id }, select: { reporterProfileId: true } })
            if (r?.reporterProfileId) await notifyDispute(r.reporterProfileId, id, 'decided_upheld_reporter')
          }
          return NextResponse.json(withHeld({ ok: true }))
        }
        // No pointer row: not a content case after all — decided below like any other report.
      }
      // Idempotent: only the open→confirmed transition applies a penalty (admin
      // double-click / retry can't re-dock the score).
      // Re-closed uncharged (unchargedAppeal): no ledger row, no enforcement re-derive. The takedown and both notices below
      // still run — the moderator's decision on the case is still "upheld".
      const decided = await confirmWithCharge(report, { status: 'confirmed', severity, resolvedBy: admin, resolvedAt: new Date(), decisionNote }, unchargedAppeal ? null : -SEVERITY_PENALTY[severity], onHeld)
      if (!decided) {
        // A repeat Confirm of a content case that is already confirmed re-runs the takedown (idempotent — a
        // review already deleted or a reply already removed is a no-op; nothing restores removed help
        // content). Its decision committed with its removal, so this finds nothing to do unless the content
        // came back somehow — then THIS run removes it and the reporter hears it. Every other case answers
        // exactly as before.
        if (contentCase && report.status === 'confirmed') {
          let res: Awaited<ReturnType<typeof takeDownReportedContent>> = null
          try {
            res = await takeDownReportedContent(id, admin, { onHeld })
          } catch (e) {
            logError(e, { op: 'moderate.takeDownContent', reportId: id })
            return NextResponse.json({ error: 'takedown_failed', reportId: id }, { status: 500 })
          }
          if (res?.removed) {
            const r = await db.report.findUnique({ where: { id }, select: { reporterProfileId: true } })
            if (r?.reporterProfileId) await notifyDispute(r.reporterProfileId, id, 'decided_upheld_reporter')
          }
        }
        return NextResponse.json({ ok: true })
      }
      scorePending = decided.scorePending
      // Reactive: take the reported listing down immediately.
      // ⚠️ IF THIS FAILS, THE REQUEST FAILS. It used to swallow the error and return 200, so an
      // admin confirming a scam report was told the listing was pulled while it stayed public.
      let takedownFailed = false
      // A teacher's profile, by the row the takedown wrote: /c/teachers is purged with the home page (see purgeHome).
      let teacher = false
      if (report.listingId) {
        try {
          const pulled = await db.listing.update({ where: { id: report.listingId }, data: { verified: false, identityHold: false } })
          teacher = pulled.listingType === TEACHER_LISTING_TYPE
          revalidatePublicPath(`/listings/${report.listingId}`)
        } catch (e) {
          logError(e, { op: 'moderate.unverifyListing', reportId: id, listingId: report.listingId })
          takedownFailed = true
        }
        if (!takedownFailed) purgeHome('moderate.confirm.home', teacher)
        // ⛔ …AND OUT OF EVERY HOLD'S RESTORE LIST (review of the scam-hold release, 2026-09-24). The
        // sync above ran FIRST, so a hold it applied (a confirmed scam) has just pulled this very
        // listing and recorded it — and a listing an earlier hold pulled is recorded already. Both are
        // the same `verified=false`, so the eventual release, overturn or lift restored the reported
        // listing with the rest. After the sync, and whether or not the takedown write landed: the
        // hold's own pull already hid it, and it must never be the hold that republishes it — the
        // admin re-approves it in Moderation. Best-effort: the dock has landed, and the release and
        // overturn forget their charges' listings again before they restore (src/lib/scam-hold.ts).
        try {
          await forgetPulledListings([report.listingId])
        } catch (e) {
          logError(e, { op: 'moderate.forgetPulledListing', reportId: id, listingId: report.listingId })
        }
      }
      // Tell the reported party (if they have an account) + give them an appeal path,
      // and close the loop for the reporter (dispute center: outcomes reach both sides).
      if (report.targetProfileId) await notifyActioned(report.targetProfileId, id)
      const upheldReporter = await db.report.findUnique({ where: { id }, select: { reporterProfileId: true } })
      if (upheldReporter?.reporterProfileId) await notifyDispute(upheldReporter.reporterProfileId, id, 'decided_upheld_reporter')
      // ⚠️ A DISTINCT 500 — NOT AN UNCAUGHT THROW, and the difference matters. The report row
      // already flipped to `confirmed` above, so a retry hits the `upd.count === 0` idempotency
      // guard and returns a clean 200 with the listing still public — a bare throw would let the
      // operator "fix" it by retrying and be lied to a second time. The distinct code lets the
      // console say what is actually true: the trust dock landed, the listing did NOT come down,
      // pull it by hand.
      if (takedownFailed) {
        return NextResponse.json({ error: 'takedown_failed', listingId: report.listingId }, { status: 500 })
      }
      return NextResponse.json(withHeld({ ok: true }))
    }

    case 'dismiss-report': {
      const report = await db.report.findUnique({
        where: { id },
        select: { id: true, reporterProfileId: true, targetProfileId: true, targetSellerId: true },
      })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const upd = await db.report.updateMany({
        where: { id, status: 'open' },
        data: { status: 'dismissed', resolvedBy: admin, resolvedAt: new Date(), decisionNote },
      })
      if (upd.count === 0) return NextResponse.json({ ok: true })
      // A dismissed APPEAL is a won appeal: the report_confirmed charge stops counting
      // (computeTrustV2 ignores events on dismissed reports) and trust + enforcement are
      // re-derived NOW — before this, the penalty and any hold it caused simply stayed (#15).
      // No-op for an ordinary (never-confirmed) report.
      await settleAppeal([id], onHeld)
      // Outcome to both sides: reporter learns the finding; the respondent (who got
      // due-process notice at filing) learns the case closed with no action.
      if (report.reporterProfileId) await notifyDispute(report.reporterProfileId, id, 'decided_dismissed_reporter')
      const dismissedRespondent = await respondentProfileId(report)
      if (dismissedRespondent) await notifyDispute(dismissedRespondent, id, 'decided_closed_respondent')
      return NextResponse.json(withHeld({ ok: true }))
    }

    case 'abusive-report': {
      // The report was false/abusive → penalize the REPORTER (anti-fake-report):
      // a trust hit + a strike + a reporting cooldown. Idempotent on open→abusive.
      const report = await db.report.findUnique({
        where: { id },
        select: { id: true, reporterProfileId: true, targetProfileId: true, targetSellerId: true },
      })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const upd = await db.report.updateMany({
        where: { id, status: 'open' },
        data: { status: 'abusive', resolvedBy: admin, resolvedAt: new Date(), decisionNote },
      })
      if (upd.count === 0) return NextResponse.json({ ok: true })
      // An appealed report ruled abusive is a won appeal for the respondent — lift the
      // charge it carried (#15). No-op for an ordinary (never-confirmed) report.
      await settleAppeal([id], onHeld)
      // Outcome to both sides (best-effort, before the purge below).
      if (report.reporterProfileId) await notifyDispute(report.reporterProfileId, id, 'decided_abusive_reporter')
      const clearedRespondent = await respondentProfileId(report)
      if (clearedRespondent) await notifyDispute(clearedRespondent, id, 'decided_closed_respondent')
      if (report.reporterProfileId) {
        await db.profile.update({
          where: { id: report.reporterProfileId },
          data: {
            falseReportStrikes: { increment: 1 },
            reportCooldownUntil: new Date(Date.now() + REPORT_COOLDOWN_DAYS * DAY_MS),
          },
        })
        await applyTrustEvent(report.reporterProfileId, 'manual_adjust', -FALSE_REPORT_PENALTY, {
          reason: `false_report:${id}`,
          reportId: id,
        })
        // eBay-style retroactive purge: every OTHER report this reporter got CONFIRMED
        // is overturned, and each affected seller recomputed — computeTrustV2 EXCLUDES
        // overturned reports, so the stolen points restore exactly. Uncapped: getting
        // back what a false report took isn't "earning" (no +6/day wait). Best-effort.
        try {
          // ⚠️ AN APPEALED REPORT IS STILL THIS REPORTER'S CONFIRMED CHARGE. The appeal route re-opens a
          // decided case (status 'open' + appealedAt), and the charge keeps counting while the appeal
          // is pending — so 'confirmed' alone left an abusive reporter's contested reports docking the
          // very respondents who had appealed them.
          const purged = await db.report.findMany({
            where: {
              reporterProfileId: report.reporterProfileId,
              id: { not: id },
              OR: [{ status: 'confirmed' }, { status: 'open', appealedAt: { not: null } }],
            },
            select: { id: true, targetProfileId: true, targetSellerId: true, severity: true, resolvedBy: true },
            take: 200,
          })
          if (purged.length) {
            await db.report.updateMany({
              where: { id: { in: purged.map((r) => r.id) } },
              data: { status: 'overturned', resolvedBy: admin, resolvedAt: new Date() },
            })
            // The reversal goes in the LEDGER too: a Report row cascades away with its listing, and
            // with it the 'overturned' status computeTrustV2 reads — the charge would then return.
            await recordChargeReversals(purged, 'overturned')
            const affected = [...new Set(purged.map((r) => r.targetProfileId).filter((x): x is string => !!x))]
            for (const pid of affected) {
              const res = await recomputeTrust(pid, { uncapped: true })
              if (res) await syncEnforcement(pid, res.breakdown, { persistedScore: res.score, onHeld })
            }
            // Storefront-only targets (no owning profile at report time): the original
            // dock was a direct mirror mutation, so mirror the reversal the same way —
            // unless the shop was claimed since (then the owner recompute above/below
            // is the source of truth).
            for (const r of purged) {
              if (r.targetProfileId || !r.targetSellerId) continue
              // A report closed by REMOVING the listing was never charged (moderate reject / admin delete), so
              // overturning it refunds nothing — crediting here would hand the storefront points it never lost.
              if (r.resolvedBy?.startsWith(REPORT_CLOSED_BY_REMOVAL_PREFIX)) continue
              const s = await db.seller.findUnique({ where: { id: r.targetSellerId }, select: { ownerId: true } })
              if (!s) continue
              if (s.ownerId) {
                const res = await recomputeTrust(s.ownerId, { uncapped: true })
                if (res) await syncEnforcement(s.ownerId, res.breakdown, { persistedScore: res.score, onHeld })
              } else {
                await penalizeSeller(r.targetSellerId, SEVERITY_PENALTY[normSeverity(r.severity)], { reason: `overturned:${r.id}` })
              }
            }
          }
        } catch (e) {
          console.error('[moderate] abusive-reporter purge failed', e)
        }
      }
      return NextResponse.json(withHeld({ ok: true }))
    }

    case 'extend-window': {
      // Give both sides 72 more hours of evidence (Binance CS "requesting more proof").
      // Extends from now (or the current deadline if it's still in the future).
      const report = await db.report.findUnique({
        where: { id },
        select: { id: true, status: true, evidenceUntil: true, reporterProfileId: true, targetProfileId: true, targetSellerId: true },
      })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      if (report.status !== 'open') return NextResponse.json({ error: 'already_resolved' }, { status: 409 })
      const base = Math.max(Date.now(), report.evidenceUntil?.getTime() ?? 0)
      const until = new Date(base + DISPUTE_WINDOW_MS)
      await db.report.update({ where: { id }, data: { evidenceUntil: until } })
      // A visible thread event (notify:false — the richer copy below covers both sides).
      await addDisputeMessage(report, {
        senderProfileId: null, senderRole: 'system',
        body: windowExtendedBody(until),
      }, { notify: false }).catch((e) => logError(e, { op: 'moderate.extendWindowMessage' }))
      if (report.reporterProfileId) await notifyDispute(report.reporterProfileId, id, 'window_extended')
      const extendedRespondent = await respondentProfileId(report)
      if (extendedRespondent) await notifyDispute(extendedRespondent, id, 'window_extended')
      return NextResponse.json({ ok: true, evidenceUntil: until.toISOString() })
    }

    case 'dispute-message': {
      // Free-text admin message INTO the case room — the mediation channel the old
      // macro-only one-way notifications never allowed. The admin's individual
      // identity is never stored/exposed; rows render as "eno.vn moderation".
      const text = String(body.message ?? '').trim().slice(0, DISPUTE_BODY_MAX)
      if (!text) return NextResponse.json({ error: 'empty' }, { status: 400 })
      const report = await db.report.findUnique({
        where: { id },
        select: { id: true, status: true, reporterProfileId: true, targetProfileId: true, targetSellerId: true },
      })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      const row = await addDisputeMessage(report, { senderProfileId: null, senderRole: 'admin', body: text })
      return NextResponse.json({ ok: true, id: row.id })
    }

    case 'remediated': {
      // Amazon-style remediation: the seller demonstrably fixed the issue — the
      // confirmed report STAYS on record but its conduct weight halves (computeTrustV2
      // reads Report.remediatedAt). Idempotent (only the first mark recomputes).
      const report = await db.report.findUnique({ where: { id }, select: { id: true, status: true, targetProfileId: true } })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      if (report.status !== 'confirmed') return NextResponse.json({ error: 'not_confirmed' }, { status: 400 })
      // Typed one-shot write (the Phase 2 column is live) — remediatedAt:null keeps
      // an admin double-click from re-marking + re-recomputing.
      const upd = await db.report.updateMany({
        where: { id, remediatedAt: null },
        data: { remediatedAt: new Date() },
      })
      const marked = upd.count
      if (marked > 0 && report.targetProfileId) {
        const res = await recomputeTrust(report.targetProfileId)
        if (res) await syncEnforcement(report.targetProfileId, res.breakdown, { persistedScore: res.score, onHeld })
      }
      return NextResponse.json(withHeld({ ok: true, remediated: marked > 0 }))
    }

    case 'withdraw-deal': {
      // UNDO THE SELLER'S CONFIRMATION (owner, 2026-11-12) — a service deal's confirmation that stands past the seller's
      // own 10-minute undo, withdrawn by a moderator from the reported chat's case card (src/lib/service-deal-server.ts
      // adminWithdrawDeal holds the transaction and says what it does not do). ⛔ THE REPORT'S OWN CHAT ONLY: the thread
      // is read off Report.conversationId — set only for a report filed FROM the chat — never the reporter↔seller thread
      // the console DERIVES for a listing or account report, and never a conversation id the client sends. The case must
      // be open; its status is not changed here (the admin still confirms or dismisses it). `confirmedAt` is the
      // confirmation the card showed: a stale card loses with not_confirmed rather than undo one nobody looked at.
      const report = await db.report.findUnique({ where: { id }, select: { id: true, status: true, conversationId: true } })
      if (!report) return NextResponse.json({ error: 'Not found' }, { status: 404 })
      if (report.status !== 'open') return NextResponse.json({ error: 'already_resolved' }, { status: 409 })
      if (!report.conversationId) return NextResponse.json({ error: 'not_confirmed' }, { status: 409 })
      const seenMs = typeof body.confirmedAt === 'string' ? Date.parse(body.confirmedAt) : NaN
      if (!Number.isFinite(seenMs)) return NextResponse.json({ error: 'not_confirmed' }, { status: 409 })
      let res: AdminWithdrawResult
      try {
        res = await adminWithdrawDeal(report.conversationId, { admin, reportId: report.id, seenConfirmedAt: new Date(seenMs) })
      } catch (e) {
        if (isMissingRelation(e)) return NextResponse.json({ error: 'migration_pending' }, { status: 503 })
        throw e
      }
      if (!res.ok) {
        if (res.reason === 'already_reviewed') return NextResponse.json({ error: 'already_reviewed' }, { status: 409 })
        if (res.reason === 'deal_declined') return NextResponse.json({ error: 'deal_declined' }, { status: 409 })
        // Decided by another moderator between the status read above and the helper's lock on the report row.
        if (res.reason === 'already_resolved') return NextResponse.json({ error: 'already_resolved' }, { status: 409 })
        return NextResponse.json({ error: 'not_confirmed' }, { status: 409 })
      }
      return NextResponse.json({ ok: true })
    }

    default:
      return NextResponse.json({ error: 'Unknown action' }, { status: 400 })
  }
})

import { route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { pickLocale } from '@/lib/admin-macros'
import { sendPushToProfile } from '@/lib/push'
import { STALE_DAYS } from '@/lib/stale'
import { runTrustMaintenance } from '@/lib/trust'
import { recomputeResponseRates } from '@/lib/response-rate'
import { recomputeRankScoreAllActive } from '@/lib/ranking'
import { expireAwayJobPosts } from '@/lib/job-post-expiry'
import { rollupListingDailyStats } from '@/lib/listing-analytics'
import { sweepDisputeWindows } from '@/lib/dispute'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { sendTeacherCheckIns } from '@/lib/teachers/check-in'
import { sendDealRequestReminders } from '@/lib/deal-request-reminders'
import { sendApplyByNotices } from '@/lib/apply-by-notice'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 60

// At most one reminder per recipient per ~day — skips anyone reminded within this
// window so a never-confirming seller gets one nudge/day, not a backlog, and a
// duplicate cron fire on the same day is idempotent.
const REMIND_EVERY_MS = 20 * 60 * 60 * 1000
const MAX_SELLERS = 1000 // safety cap per run
const CONCURRENCY = 20   // bounded fan-out so we don't serialize hundreds of pushes

// Daily reminder job (Vercel Cron → see vercel.json). Guarded by CRON_SECRET:
// Vercel attaches `Authorization: Bearer $CRON_SECRET` to scheduled invocations.
// For every seller with ≥1 stale LIVE listing who hasn't opted out, drops one
// in-app notification (type 'reminder' → deep-links to /dashboard/availability) and sends a
// Web Push to their devices. One notification per seller per run (collapsed).
//
// ⚠️ WS6 MIGRATION — `auth: 'cron'`. The local `bearerOk()` + `if (!secret || !bearerOk(...))`
// block deleted here was one of FIVE byte-identical copies; the timing-safe comparison and the
// fail-closed-on-unset-secret behaviour now live once, in `src/lib/api/handler.ts`. The wire is
// unchanged in every branch:
//   · unset CRON_SECRET, or a missing/malformed/wrong Bearer token → `{"error":"forbidden"}` 401
//     (lowercase `forbidden`, status 401 — the mode reproduces that pairing deliberately)
//   · success → `{"ok":true,"sellersWithStale":…,"skipped":…,"notified":…,"pushed":…,"trust":…,
//     "responseRates":…,"reranked":…,"statRows":…,"disputeNudges":…,"teacherCheckIns":…,"dealRequestReminders":…,
//     "applyByNotices":…}` 200 — "teacherCheckIns" added 2026-10-27 (the teachers' weekly check-in), "dealRequestReminders"
//     2026-12-08 (a buyer's "I bought this" left unanswered two days), "applyByNotices" 2026-12-09 (a job whose "Apply by"
//     day has passed, told once per day stated); the others keep their order.
//
// ⚠️ ONE ACCEPTED WIRE CHANGE, STATED AS A SHAPE: any unhandled throw in this handler now returns
// `{"error":"internal_error"}` 500 instead of reaching Next's default 500 HTML page. This route
// has no top-level try/catch — the per-pass `try/catch`es below cover only the maintenance
// sweeps, not the reads above them — so that is a real change and not a theoretical one. Nothing
// but a scheduler reads these responses, and a JSON 500 is strictly more legible in the cron log
// than an HTML error page.
export const GET = route({ auth: 'cron' }, async () => {
  const cutoff = new Date(Date.now() - STALE_DAYS * 86_400_000)

  // Stale = verified + active, owned by a real account, not confirmed since cutoff.
  // ⛔ NEVER A TEACHER'S PROFILE (owner, 2026-10-27). The goods review asks "Tick anything that sold", and four teachers
  // ticked their own profile — meaning "yes, available" — and vanished from search. Teachers get their own weekly
  // check-in instead (src/lib/teachers/check-in.ts, the second pass below), which has no "sold" anywhere.
  const staleListings = await db.listing.findMany({
    where: {
      verified: true,
      status: 'active',
      listingType: { not: TEACHER_LISTING_TYPE },
      seller: { ownerId: { not: null } },
      // ⛔ NOT an eno-run partner's catalogue row (staff-only purchase link, 2026-11-15): its availability is the nightly
      // feed's, and the eno-held login that owns it is a support mailbox, not a seller who can tick 1,359 rows.
      purchaseLink: { is: null },
      OR: [{ availabilityConfirmedAt: { lt: cutoff } }, { availabilityConfirmedAt: null, postedAt: { lt: cutoff } }],
    },
    select: { seller: { select: { ownerId: true } } },
    take: MAX_SELLERS * 50, // bounded scan; tally collapses to ≤ owners
  })

  // Tally stale count per owning profile.
  const countByOwner = new Map<string, number>()
  for (const l of staleListings) {
    const owner = l.seller.ownerId
    if (owner) countByOwner.set(owner, (countByOwner.get(owner) ?? 0) + 1)
  }
  let notified = 0
  let pushed = 0
  let skippedRecent = 0
  // NOTE: no early return here — the maintenance passes below (trust, rank decay,
  // stat rollup, dispute-window nudges) must run even on a day with zero stale
  // listings (the old `return` skipped them all).
  if (countByOwner.size > 0) {
    // Respect the opt-out AND skip anyone already reminded within the window
    // (cross-run dedupe → one nudge/day, idempotent on a duplicate cron fire).
    const since = new Date(Date.now() - REMIND_EVERY_MS)
    const ownerIds = [...countByOwner.keys()].slice(0, MAX_SELLERS)
    const [optedIn, recent] = await Promise.all([
      db.profile.findMany({ where: { id: { in: ownerIds }, dailyReminderOptIn: true }, select: { id: true, locale: true } }),
      db.notification.findMany({ where: { recipientId: { in: ownerIds }, type: 'reminder', createdAt: { gt: since } }, select: { recipientId: true } }),
    ])
    const remindedRecently = new Set(recent.map((r) => r.recipientId))
    const targets = optedIn.filter((p) => !remindedRecently.has(p.id))
    skippedRecent = optedIn.length - targets.length

    // Bounded-concurrency fan-out so a few thousand sellers don't serialize past
    // maxDuration; each owner's work (1 notif insert + push) runs independently.
    for (let i = 0; i < targets.length; i += CONCURRENCY) {
      const batch = targets.slice(i, i + CONCURRENCY)
      const res = await Promise.all(
        batch.map(async (p) => {
          const n = countByOwner.get(p.id) ?? 0
          if (n === 0) return { notified: 0, pushed: 0 }
          const title = '⏰ ' + (n === 1 ? 'Confirm your listing is still available' : `Confirm ${n} listings are still available`)
          const body = 'Tap to refresh availability — fresh listings rise back to the top.'
          try {
            await db.notification.create({ data: { recipientId: p.id, type: 'reminder', title, body, actorName: null } })
            // The push goes in the seller's language; the bell row stays English (the bell words it itself).
            const vi = pickLocale(p.locale) === 'vi'
            const sent = await sendPushToProfile(p.id, {
              title: vi ? '⏰ ' + (n === 1 ? 'Xác nhận tin của bạn vẫn còn' : `Xác nhận ${n} tin vẫn còn`) : title,
              body: vi ? 'Chạm để cập nhật tình trạng — tin vừa cập nhật sẽ lên đầu.' : body,
              url: '/dashboard/availability',
              tag: 'eno-availability',
            })
            return { notified: 1, pushed: sent }
          } catch (e) {
            console.error('[cron] reminder failed for', p.id, e)
            return { notified: 0, pushed: 0 }
          }
        }),
      )
      for (const r of res) { notified += r.notified; pushed += r.pushed }
    }
  }

  // The teachers' WEEKLY check-in (owner, 2026-10-27) — "still looking for a job / still free for cover?", never "sold".
  // Its own pass and its own notification type, so the goods reminder's 20-hour dedupe never mixes with it.
  let teacherCheckIns = { notified: 0, pushed: 0 }
  try { teacherCheckIns = await sendTeacherCheckIns() } catch (e) { console.error('[cron] teacher check-ins', e) }
  // A buyer's "I bought this" the seller left unanswered for two days: one bell row + push per request (2026-12-08).
  let dealRequestReminders = { reminded: 0, pushed: 0 }
  try { dealRequestReminders = await sendDealRequestReminders() } catch (e) { console.error('[cron] deal-request reminders', e) }
  // A first-party job whose "Apply by" day has passed (off Google Jobs and the jobs board, still live here): one bell row to
  // its employer, once per listing per day stated, ≤100 a run (src/lib/apply-by-notice.ts, owner 2026-12-09).
  let applyByNotices = { notified: 0, due: 0 }
  try { applyByNotices = await sendApplyByNotices() } catch (e) { console.error('[cron] apply-by notices', e) }

  // Trust maintenance v2: recompute-all-active. NO calendar drift (the old +1/day
  // recovery and inactivity dock are gone) — the daily pass re-evaluates the
  // windowed/decayed composite so penalties fade on their half-lives, the 365d/90d
  // windows slide, and freshness stays honest. Bounded (count + soft deadline).
  // Real response metrics FIRST — the trust pass right below reads the denormalized
  // Seller.responseRate, so the order is load-bearing (dual review caught it flipped:
  // trust was scoring yesterday's rates). One set-based SQL; sellers below the 5-convo
  // sample floor are never written — see response-rate.ts.
  let responseRates = 0
  try { responseRates = await recomputeResponseRates() } catch (e) { console.error('[cron] response rates', e) }

  let trust = { recomputed: 0, scanned: 0 }
  try { trust = await runTrustMaintenance() } catch (e) { console.error('[cron] trust maintenance', e) }

  // Job posts whose poster is away 30 days leave the listings (src/lib/job-post-expiry.ts) — before the re-decay, which
  // then skips them.
  let jobPostsExpired = 0
  try { jobPostsExpired = (await expireAwayJobPosts()).length } catch (e) { console.error('[cron] job post expiry', e) }

  // Re-decay the feed rankScore for every live listing — recency drops a little each day,
  // so without this sweep the blended order would freeze at post-time freshness.
  // (It also moves a teacher who is away below every teacher who is here — ranking-formula.ts TEACHER_AWAY_*.)
  let reranked = 0
  try { reranked = await recomputeRankScoreAllActive() } catch (e) { console.error('[cron] rank re-decay', e) }

  // Snapshot per-listing cumulative views/leads for the day (partner analytics time series).
  let statRows = 0
  try { statRows = await rollupListingDailyStats() } catch (e) { console.error('[cron] daily stat rollup', e) }

  // Dispute center: nudge respondents whose evidence window closes within 24h and
  // who haven't said anything yet — the Binance "respond or the case proceeds" beat.
  let disputeNudges = 0
  try { disputeNudges = await sweepDisputeWindows() } catch (e) { console.error('[cron] dispute window sweep', e) }

  return { ok: true, sellersWithStale: countByOwner.size, skipped: skippedRecent, notified, pushed, trust, responseRates, jobPostsExpired, reranked, statRows, disputeNudges, teacherCheckIns, dealRequestReminders, applyByNotices }
})

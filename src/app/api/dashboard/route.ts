import { NextResponse } from 'next/server'
import { teacherDraftProgress } from '@/lib/teachers/draft'
import { db } from '@/lib/db'
import { getAdmin, getCurrentProfile, isCurrentUserAdminByClaims, missingProfileReason } from '@/lib/admin'
import { computeTrustV2 } from '@/lib/trust'
import { FLAG_REASONS, getEnforcement } from '@/lib/enforcement'
import { dashboardStatsCore, dashboardSummaryCore } from '@/lib/core/dashboard'
import { detailForReportedSide } from '@/lib/report-detail'
import { userHasVisaApplication } from '@/lib/visa/records'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

// Enforcement panel data (trust Phase 2) — powers the dashboard banner. Typed reads
// throughout: the Phase 2 columns/table are live on prod (add-enforcement.mjs ran).
async function enforcementPayload(profileId: string, sellerId: string | null) {
  const { state, until } = await getEnforcement(profileId)
  let action: {
    id: string; state: string; reason: string; notice: string | null
    createdAt: string; expiresAt: string | null; appealedAt: string | null; appealOutcome: string | null
  } | null = null
  if (state !== 'good_standing') {
    // Silent review flags EXCLUDED (Phase 3): the seller must never see them — a
    // flag row created after the real action would otherwise shadow it here and
    // leak the flag reason into the seller's banner.
    const a = await db.enforcementAction.findFirst({
      where: { profileId, status: 'active', reason: { notIn: [...FLAG_REASONS] } },
      orderBy: { createdAt: 'desc' },
      select: { id: true, state: true, reason: true, adminNote: true, createdAt: true, expiresAt: true, appealedAt: true, appealOutcome: true },
    })
    if (a) {
      action = {
        id: a.id, state: a.state, reason: a.reason, notice: a.adminNote,
        createdAt: a.createdAt.toISOString(), expiresAt: a.expiresAt?.toISOString() ?? null,
        appealedAt: a.appealedAt?.toISOString() ?? null, appealOutcome: a.appealOutcome,
      }
    }
  }
  // Open reports the seller hasn't answered yet (buyer-king SLA: replying within
  // 72h keeps them off the admin "buyer waiting" queue).
  // Each card must tell the seller WHICH listing and WHAT the buyer said — a bare
  // "possible scam" left sellers replying "its not what product". Reporter identity
  // is never included (due process = the facts, not the filer).
  const rows = await db.report.findMany({
    where: {
      status: 'open',
      sellerRespondedAt: null,
      OR: [{ targetProfileId: profileId }, ...(sellerId ? [{ targetSellerId: sellerId }] : [])],
    },
    orderBy: { createdAt: 'asc' },
    take: 5,
    select: {
      id: true, reason: true, detail: true, createdAt: true, evidenceUntil: true,
      listing: { select: { id: true, title: true, images: true } },
    },
  })
  const openReports = rows.map((r) => {
    let image: string | null = null
    try { image = (JSON.parse(r.listing?.images || '[]') as string[])[0] ?? null } catch { /* bad JSON */ }
    return {
      id: r.id, reason: r.reason, detail: detailForReportedSide(r.detail), createdAt: r.createdAt.toISOString(),
      evidenceUntil: r.evidenceUntil?.toISOString() ?? null,
      listing: r.listing ? { id: r.listing.id, title: r.listing.title, image } : null,
    }
  })
  return { state, until: until?.toISOString() ?? null, action, openReports }
}

// The rail's role and row flags — in BOTH views (the summary is what the rail reads), from one place so they cannot drift.
async function accountFlags(profileId: string, includeSupportDesk: boolean) {
  const [teacher, teacherDraft] = await Promise.all([
    // Gates the "Teacher profile" row — the way back to /teachers/edit (cover lessons, 2026-10-07). Read beside the
    // enforcement payload, never after it: every dashboard load would pay one more round-trip (gate review).
    db.teacherProfile.findUnique({ where: { profileId }, select: { id: true } }),
    // An unfinished one (owner, 2026-10-11): the same row, "Step X of Y · Continue" → /teachers/join. METADATA ONLY —
    // this response is cached in the browser (use-dashboard.ts), so it never carries an answer (src/lib/teachers/draft.ts).
    teacherDraftProgress(profileId),
  ])
  return {
    // Role flag for the nav rail's admin group. Server-computed against ADMIN_EMAILS;
    // profile.email is the auth session email (ensureProfile mirrors it), so this
    // matches getAdmin()'s verdict without a second auth round-trip. Display-only:
    // every /admin page + API still enforces getAdmin() server-side.
    // Session email, not Profile.email — an email change resyncs the JWT immediately
    // but existing Profile rows are not re-synced, and the rail must agree with the
    // server's own getAdmin() verdict.
    // ⚠️ PRE-FILTERED BY THE LOCALLY VERIFIED CLAIMS (speed plan item 6): getAdmin() is an auth-server round trip
    // on a route the home page, storefronts and every dashboard page fire; `includeSupportDesk` (the claims check
    // in GET) is "no" for everyone but the operators, and those are still confirmed by getAdmin().
    isAdmin: includeSupportDesk && !!(await getAdmin()),
    // Gates the "My e-Visa" rail row to people who have actually applied (chat-only flow).
    hasVisa: await userHasVisaApplication(profileId),
    hasTeacher: !!teacher,
    teacherDraft: teacher ? null : teacherDraft,
  }
}

const dashboardHeaders = { 'Cache-Control': 'private, no-store' }

// The seller CRM dashboard payload (owner-scoped). Answers the three questions a
// seller opens the dashboard for: new messages? how are my listings doing? what
// needs action? auth → core → respond (the aggregation is the shared
// dashboardStatsCore, whose `stats` the future /api/v1/analytics/summary reuses).
//
// ⚠️ WS6 — NOT MIGRATED: THE 401 CARRIES A PAYLOAD KEY, NOT AN ERROR CODE. A guest gets
// `{"dashboard":null}` with status 401 — the status is right but the body is the route's ordinary
// envelope with a null payload, and the dashboard client reads `data.dashboard` rather than
// `data.error`. `auth: 'profile'` would replace it with `{"error":"auth_required"}` and the page
// would render its loaded state against `undefined`. Everything else here is a single authed read
// path with no rate limit and no body, so the wrapper has nothing left to contribute.
export async function GET(request: Request) {
  const profile = await getCurrentProfile()
  if (!profile) {
    // ⚠️ 401 MEANS "NO SESSION", NOTHING ELSE: the dashboard page answers it with "your session has expired"
    // and a sign-out (inbox-10). An auth server that could not be asked is a 503 — the page's Retry state —
    // or a blip would sign people out of a session that was fine. Same `{ dashboard: null }` envelope both ways.
    const reason = await missingProfileReason()
    return NextResponse.json({ dashboard: null }, { status: reason === 'none' ? 401 : 503, headers: dashboardHeaders })
  }
  // trustProgress: the REAL v2 tier-gate inputs (src/lib/trust-math.ts tierFor) the
  // client can't derive itself — powers the "Your path to {next tier}" panel.
  // computeTrustV2 is a bounded set of owner-scoped indexed queries.
  // The unread tile counts exactly what the header badge counts (inbox-11): the same
  // conversationUnread() options /api/notifications passes, including its admin claims read.
  const includeSupportDesk = await isCurrentUserAdminByClaims()
  /**
   * ⛔ ?view=summary: NO LISTINGS, NO STATS (speed plan R13, audit api-01). The desktop rail fires this route on every
   * page, the explorer on home, category and storefront pages, and neither reads a listing: one account with thousands
   * of them got 16.5 MB per page view and stalled the only Node process for 0.4-0.65 s each time. The summary also
   * skips the trust and enforcement reads, which nothing on the web reads (the full answer below still carries both).
   * The plain URL keeps the full answer, unchanged, for /dashboard/listings and /dashboard/availability.
   */
  if (new URL(request.url).searchParams.get('view') === 'summary') {
    const [summary, flags] = await Promise.all([dashboardSummaryCore(profile), accountFlags(profile.id, includeSupportDesk)])
    return NextResponse.json({ dashboard: { ...summary, ...flags } }, { headers: dashboardHeaders })
  }
  const [dashboard, breakdown] = await Promise.all([
    dashboardStatsCore(profile, { includeSupportDesk }),
    computeTrustV2(profile.id).catch(() => null),
  ])
  // Sequential (needs the core's seller id) but cheap: 2–3 indexed PK reads on an
  // authed, owner-scoped route — never a public hot path.
  const [enforcement, flags] = await Promise.all([
    enforcementPayload(profile.id, dashboard.seller?.id ?? null),
    accountFlags(profile.id, includeSupportDesk),
  ])
  const i = breakdown?.inputs
  // Days since the most recent DEMOTION-RELEVANT confirmed report (the dual-threshold
  // windows the tier gates actually read) — null when the recent record is clean.
  const cleanBlocked = !!i && (i.reports90.count > 0 || i.reports180.count > 0)
  return NextResponse.json({
    dashboard: {
      ...dashboard,
      ...flags,
      enforcement,
      trustProgress: i
        ? {
            transactions365: i.transactions365,
            distinctBuyerReviews: i.distinctBuyerReviews,
            responseWilson: i.responseWilson,
            accountAgeDays: Math.floor(i.accountAgeDays),
            phoneVerified: i.phoneVerified,
            hasRecentConfirmedReport: cleanBlocked,
            hasScamHold: i.hasScamHold,
          }
        : null,
    },
  }, { headers: dashboardHeaders })
}

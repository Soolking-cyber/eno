import { z } from 'zod'
import { ApiError, route } from '@/lib/api/handler'
import { computeReferenceNow, loadPreviewReference } from '@/app/[lang]/hcmc-rent-index/load-rent-reference'
import { monitorReference, referenceFreshness, rentReferenceEnabled, verifyAggregate } from '@/lib/rent-reference'
import { approveRevision, saveRevision } from '@/lib/rent-reference-store'
import { prismaSql } from '@/lib/outcome-store'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

// ADMIN: the dated rent comparison's editorial desk (task 21). ⛔ 404 unless RENT_REFERENCE_ASSET=1.
// GET  → { approved, approval, latest, freshness, monitor, history }   (read-only: never computes)
// POST { action: 'compute' }                       → stores a NEW preview revision from the live listings (nothing public changes)
// POST { action: 'approve', revision, reason? }    → a person approves it; it then replaces the public comparison. A correction needs a reason.
// Admin chrome is English-only by convention.

const body = z.strictObject({
  action: z.enum(['compute', 'approve']),
  revision: z.string().regex(/^r-[0-9a-f]{12}$/).optional(),
  reason: z.string().trim().max(1000).optional(),
})

export const GET = route({ auth: 'admin' }, async () => {
  if (!rentReferenceEnabled()) throw new ApiError('not_found', 404)
  const s = await loadPreviewReference()
  return {
    approved: s.approved, approval: s.approval, latest: s.latest, history: s.history,
    freshness: s.approved ? referenceFreshness(s.approved.period.asOf, Date.now()) : null,
    problems: s.latest ? verifyAggregate(s.latest) : [],
    monitor: monitorReference({ approved: s.approved, latest: s.latest, now: Date.now() }),
  }
})

export const POST = route({ auth: 'admin', body }, async ({ admin, body: b }) => {
  if (!rentReferenceEnabled()) throw new ApiError('not_found', 404)
  if (b.action === 'compute') {
    const agg = await computeReferenceNow()
    const { created } = await saveRevision(prismaSql, agg, admin)
    return { revision: agg.revision, asOf: agg.period.asOf, created }
  }
  if (!b.revision) throw new ApiError('bad_request', 400)
  const r = await approveRevision(prismaSql, { revision: b.revision, actor: admin, reason: b.reason })
  if (!r.ok) throw new ApiError(r.error === 'unknown_revision' ? 'not_found' : 'bad_request', r.error === 'unknown_revision' ? 404 : 400)
  return { approval: r.approval }
})

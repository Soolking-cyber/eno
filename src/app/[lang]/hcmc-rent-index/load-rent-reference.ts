import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { provinceWhere } from '@/lib/province-match'
import { dedupeCandidateIds, isImportSource } from '@/lib/rent-index'
import { buildReferenceAggregate, type RefAggregate, type RefInputRow } from '@/lib/rent-reference'
import { approvalHistory, currentApproved, latestRevision, type Approval } from '@/lib/rent-reference-store'
import { prismaSql } from '@/lib/outcome-store'

/**
 * The reads behind the dated comparison (task 21). ⛔ Nothing here runs unless RENT_REFERENCE_ASSET=1 (callers check it).
 * `computeReferenceNow` is STAFF-TRIGGERED ONLY (POST /api/admin/rent-reference): the public page never computes, it serves the stored,
 * approved aggregate. Same read as the live index (rentals, active, verified, HCMC, edition scope; photos only for cross-post candidates),
 * plus the columns the import-window rule needs.
 */
const PHOTO_CHUNK = 5_000

function parseImages(json: string | null): string[] {
  try {
    const a: unknown = JSON.parse(json || '[]')
    return Array.isArray(a) ? a.filter((u): u is string => typeof u === 'string') : []
  } catch { return [] }
}

export async function computeReferenceNow(now: Date = new Date()): Promise<RefAggregate> {
  const rows = await db.listing.findMany({
    where: await scopedListingWhere({ category: { slug: 'rentals' }, status: 'active', verified: true, ...provinceWhere('Ho Chi Minh') }),
    select: {
      id: true, price: true, priceUnit: true, currency: true, listingType: true, subcategorySlug: true, district: true, areaM2: true,
      sellerId: true, attributes: true, affiliateUrl: true, postedAt: true, status: true, verified: true,
    },
    orderBy: { id: 'asc' },
  })
  const input: RefInputRow[] = rows.map((r) => ({ ...r, price: Number(r.price) }))
  const candidates = dedupeCandidateIds(input)
  const photos = new Map<string, string[]>()
  for (let i = 0; i < candidates.length; i += PHOTO_CHUNK) {
    const chunk = await db.listing.findMany({ where: await scopedListingWhere({ id: { in: candidates.slice(i, i + PHOTO_CHUNK) } }), select: { id: true, images: true } })
    for (const r of chunk) photos.set(r.id, parseImages(r.images))
  }
  const partners = new Map<string, string>()
  const ids = [...new Set(input.map((r) => r.sellerId))].filter((id) => !isImportSource(id))
  for (let i = 0; i < ids.length; i += PHOTO_CHUNK) {
    const ps = await db.seller.findMany({ where: { id: { in: ids.slice(i, i + PHOTO_CHUNK) }, officialPartner: true }, select: { id: true, name: true } })
    for (const p of ps) partners.set(p.id, p.name.trim())
  }
  return buildReferenceAggregate(input, { now, photos, partners })
}

export type PublicReference = { aggregate: RefAggregate; approval: Approval; history: Approval[] }

/** The approved revision and its history, or null (nothing approved, or the read failed: the page then shows nothing new, never a guess). */
export async function loadPublicReference(): Promise<PublicReference | null> {
  try {
    const cur = await currentApproved(prismaSql)
    if (!cur) return null
    return { ...cur, history: await approvalHistory(prismaSql) }
  } catch (e) {
    console.error('[rent-reference] read failed', e)
    return null
  }
}

export async function loadPreviewReference(): Promise<{ latest: RefAggregate | null; approved: RefAggregate | null; history: Approval[]; approval: Approval | null }> {
  const [latest, cur, history] = await Promise.all([latestRevision(prismaSql), currentApproved(prismaSql), approvalHistory(prismaSql)])
  return { latest, approved: cur?.aggregate ?? null, approval: cur?.approval ?? null, history }
}

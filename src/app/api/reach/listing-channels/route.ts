import { createHash, timingSafeEqual } from 'node:crypto'
import { NextResponse } from 'next/server'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { buildListingChannelsExport, type FetchRows } from '@/lib/listing-channels-export'
import { feedCategories } from '@/lib/product-feed'
import { asSnapshot } from '@/lib/indexnow-diff'
import { kv } from '@/lib/ratelimit'
import { listingPublicUrl } from '@/lib/listing-channels'

export const dynamic = 'force-dynamic'

/**
 * LISTING-LEVEL PUBLIC FACTS FOR REACH (task 17): per listing its status, revision and each channel's eligibility. Read-only; no seller data.
 * ⛔ DEFAULT OFF: 404 unless REACH_LISTING_CHANNELS_EXPORT=1 AND REACH_OUTCOMES_TOKEN is set (>= 32 chars; the same shared token as
 * /api/reach/outcomes, so the owner sets one secret). Never cached. Query: limit (<=200), cursor, since (ISO time, updatedAt >=).
 * Peer listings only (no affiliate link), in the sale categories, any status, so a sold or withdrawn unit is still reported as such.
 */
const NO_STORE = { 'Cache-Control': 'private, no-store' }
const digest = (s: string) => createHash('sha256').update(s).digest()

/** `images` is a JSON string column (serialize.ts safeParse). */
const imagesOf = (raw: string): string[] => { try { const v = JSON.parse(raw) as unknown; return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [] } catch { return [] } }

const fetchRows: FetchRows = async (after, since, take) => {
  const base = await scopedListingWhere({ affiliateUrl: null, listingType: 'sell', category: { slug: { in: feedCategories() } } })
  const and: object[] = [base]
  if (since !== null) and.push({ updatedAt: { gte: new Date(since) } })
  if (after) and.push({ OR: [{ updatedAt: { gt: new Date(after.t) } }, { updatedAt: new Date(after.t), id: { gt: after.id } }] })
  const rows = await db.listing.findMany({
    where: { AND: and },
    orderBy: [{ updatedAt: 'asc' }, { id: 'asc' }],
    take,
    select: {
      id: true, title: true, description: true, images: true, price: true, currency: true, priceUnit: true, listingType: true, subcategorySlug: true,
      condition: true, status: true, verified: true, complianceStatus: true, affiliateUrl: true, updatedAt: true, postedAt: true, category: { select: { slug: true, name: true } },
    },
  })
  // A listing a moderator pulled is `verified: false` again, which alone reads as "never reviewed". The publish record is the sitemap snapshot
  // the IndexNow cron keeps (its URL was listed) or a compliance takedown on file; unreadable snapshot = no evidence from it (never a guess).
  const needsEvidence = rows.some((l) => !l.verified)
  const listed = needsEvidence ? (await kv.get('indexnow:v1:eno.vn').then(asSnapshot).catch(() => null))?.urls ?? {} : {}
  return rows.map((l) => ({
    id: l.id, title: l.title, description: l.description, images: imagesOf(l.images), price: l.price, currency: l.currency === '₫' ? 'VND' : l.currency,
    priceUnit: l.priceUnit, listingType: l.listingType, categorySlug: l.category.slug, categoryName: l.category.name, subcategorySlug: l.subcategorySlug,
    condition: l.condition, status: l.status, verified: l.verified, wasPublic: !l.verified && (l.complianceStatus !== 'clear' || listingPublicUrl(l.id, 'https://eno.vn') in listed), affiliateUrl: l.affiliateUrl, inScope: true, updatedAt: l.updatedAt, postedAt: l.postedAt,
  }))
}

export async function GET(request: Request) {
  const token = process.env.REACH_OUTCOMES_TOKEN
  if (process.env.REACH_LISTING_CHANNELS_EXPORT !== '1' || !token || token.length < 32) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  const got = (request.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '')
  if (!got || !timingSafeEqual(digest(got), digest(token))) return NextResponse.json({ error: 'unauthorized' }, { status: 401, headers: NO_STORE })
  const url = new URL(request.url)
  const r = await buildListingChannelsExport(fetchRows, {
    limit: url.searchParams.get('limit'), cursor: url.searchParams.get('cursor'), since: url.searchParams.get('since'), now: Date.now(),
  })
  if (!r.ok) return NextResponse.json({ error: r.error }, { status: r.status, headers: NO_STORE })
  return NextResponse.json(r.body, { headers: { ...NO_STORE, 'X-Reach-Listing-Channels-Schema': r.body.schemaVersion } })
}

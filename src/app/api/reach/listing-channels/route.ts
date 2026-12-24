import { isShopLinkSeller } from '@/lib/eno-run-sellers'
import { createHash, timingSafeEqual } from 'node:crypto'
import { NextResponse } from 'next/server'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { buildListingChannelsExport, type FetchRows } from '@/lib/listing-channels-export'
import { feedCategories } from '@/lib/product-feed'
import { asSnapshot } from '@/lib/indexnow-diff'
import { kv } from '@/lib/ratelimit'
import { listingPublicUrl } from '@/lib/listing-channels'
import { submittedListingWhere } from '@/lib/sitemap'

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
      condition: true, status: true, verified: true, affiliateUrl: true, sellerId: true, updatedAt: true, postedAt: true, category: { select: { slug: true, name: true } },
    },
  })
  // Two facts about the sitemap, each read from its owner. (1) Its own rule, asked for this page's live rows: it also leaves out thin and
  // repeated imports, which no column here shows. (2) The snapshot the IndexNow cron diffs against: a URL still in it that the sitemap no longer
  // takes (sold, pulled by a moderator, edited down) is a removal that is due. Unreadable or never saved = null, told as unknown.
  const live = rows.filter((l) => l.verified && l.status === 'active').map((l) => l.id)
  const submitted = new Set(live.length ? (await db.listing.findMany({ where: await submittedListingWhere({ id: { in: live } }), select: { id: true } })).map((l) => l.id) : [])
  const listed = submitted.size < rows.length ? (await kv.get('indexnow:v1:eno.vn').then(asSnapshot).catch(() => null))?.urls ?? null : null
  return rows.map((l) => ({
    id: l.id, title: l.title, description: l.description, images: imagesOf(l.images), price: l.price, currency: l.currency === '₫' ? 'VND' : l.currency,
    priceUnit: l.priceUnit, listingType: l.listingType, categorySlug: l.category.slug, categoryName: l.category.name, subcategorySlug: l.subcategorySlug,
    condition: l.condition, status: l.status, verified: l.verified, affiliateUrl: l.affiliateUrl, shopLink: isShopLinkSeller(l.sellerId), inScope: true,
    inSitemap: submitted.has(l.id), inLastSitemap: listed && listingPublicUrl(l.id, 'https://eno.vn') in listed, updatedAt: l.updatedAt, postedAt: l.postedAt,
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

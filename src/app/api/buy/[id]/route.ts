import { NextResponse, type NextRequest } from 'next/server'
import { isCurrentUserAdminByClaims } from '@/lib/admin'
import { isBotRequest } from '@/lib/bot-ua'
import { clientIp } from '@/lib/client-ip'
import { isProductionEnoHost } from '@/lib/consent-value'
import { db } from '@/lib/db'
import { EDITION } from '@/lib/edition'
import { ENO_RUN_PARTNERS } from '@/lib/eno-run-partners'
import { scopedListingWhere } from '@/lib/edition-scope'
import { trackingLink } from '@/lib/accesstrade-crawl-feed'
import { KLOOK_CAMPAIGN_ID, ticketByKey } from '@/lib/guide-tickets'
import { logError } from '@/lib/log'
import { PARTNER_BUY_SELECT, partnerBuyUrlOf } from '@/lib/partner-buy'
import { allowBeacon, limiterKey, recordRumOps } from '@/lib/rum/store'
import { buyPlaceOf, withSubIds } from '@/lib/shop-buy-link'
import { vnDay } from '@/lib/signup-prompt'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * GET /api/buy/<listing id>?from=listing|price|guide|chat — "Buy at <shop>" (owner, 2026-12-24): counts the tap, then sends the
 * shopper to the shop through the listing's AccessTrade link. The customer's own click is what earns the commission.
 *
 * ⛔ NOT AN OPEN REDIRECT: the destination is only ever the stored link of a live listing of a pinned shop (partnerBuyUrlOf).
 * Anything else — sold, hidden, unknown — goes to the listing's own page, which says what happened to it.
 * ⚠️ THE COUNT IS A TUNING SIGNAL; AccessTrade's report is the money. Not counted: a crawler, a HEAD, a browser's prefetch,
 * eno's own admins, a non-production host, more than 30 a minute from one address. An uncounted tap is still sent on.
 */
const PER_MINUTE = 30
/** The count's label: the pinned shop's name, never a stored string. */
const buyShopOf = (sellerId: string) => ENO_RUN_PARTNERS.find((p) => p.sellerId === sellerId)?.name ?? 'other'
const HEADERS = { 'cache-control': 'private, no-store', 'x-robots-tag': 'noindex, nofollow', 'referrer-policy': 'strict-origin-when-cross-origin' }
const go = (location: string) => new NextResponse(null, { status: 302, headers: { ...HEADERS, location } })

async function counts(req: NextRequest): Promise<boolean> {
  if (process.env.NODE_ENV !== 'production' || req.method !== 'GET' || !isProductionEnoHost(req.headers.get('host'))) return false
  if (isBotRequest(req) || /prefetch|prerender/i.test(`${req.headers.get('sec-purpose') ?? ''} ${req.headers.get('purpose') ?? ''}`)) return false
  if (!allowBeacon(`buy:${limiterKey(clientIp(req))}`, PER_MINUTE)) return false
  return !(await isCurrentUserAdminByClaims().catch(() => false))
}

export async function GET(req: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  const id = (await params).id
  const from = buyPlaceOf(req.nextUrl.searchParams.get('from'))
  // A guide's tour or ticket (src/lib/guide-tickets.ts): a fixed list in the code, so still never an open redirect.
  const ticket = ticketByKey(id)
  if (ticket) {
    if (await counts(req)) recordRumOps(vnDay(Date.now()), EDITION, [{ family: 'buy', dims: `${from}|${ticket.key}`, bucket: 0, delta: 1 }])
    return go(withSubIds(trackingLink(KLOOK_CAMPAIGN_ID, ticket.page), ticket.key, from))
  }
  if (!/^[a-z0-9]{10,40}$/i.test(id)) return go('/')
  try {
    const row = await db.listing.findFirst({ where: await scopedListingWhere({ id }), select: PARTNER_BUY_SELECT })
    const url = partnerBuyUrlOf(row)
    if (!row || !url) return go(`/listings/${id}`)
    if (await counts(req)) recordRumOps(vnDay(Date.now()), EDITION, [{ family: 'buy', dims: `${from}|${buyShopOf(row.sellerId)}`, bucket: 0, delta: 1 }])
    return go(withSubIds(url, id, from))
  } catch (e) {
    logError(e, { op: 'buy.redirect' })
    return go(`/listings/${id}`)
  }
}

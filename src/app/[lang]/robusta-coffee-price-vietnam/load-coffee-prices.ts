import { cache } from 'react'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { seoLandingWhere } from '@/components/marketplace/seo-landing-where'
import { LANDING_TARGET } from '@/app/[lang]/wholesale-green-coffee-vietnam/landing-target'
import { BAG_KG, ENO_TRADING_SELLER_ID, coffeeKind, dailySeries, type CoffeeKind, type DayPrice } from '@/lib/coffee-prices'

export type CoffeeLot = {
  id: string
  title: string
  titleVi: string | null
  sellerName: string
  kind: CoffeeKind
  /** đồng per kg, as listed */
  price: number
  perBag: number
  perTonne: number
  series: DayPrice[]
}

export type CoffeePriceList = {
  lots: CoffeeLot[]
  /** The newest moment any lot's price was set: its last change, else its creation (the Dataset's dateModified, the sitemap's lastmod). */
  pricedAt: string
  /** The newest recorded price change of any lot, or null when none has changed price since it was listed. */
  lastChangeAt: string | null
  /** When this list was read: the prices are live, so this is the "as listed on" day the page and the meta name. */
  readAt: string
}

const ROW = {
  id: true,
  title: true,
  titleVi: true,
  price: true,
  priceUnit: true,
  currency: true,
  createdAt: true,
  seller: { select: { name: true } },
} as const

/**
 * eno Trading's wholesale green-coffee lots: the landing page's predicate (/wholesale-green-coffee-vietnam: verified,
 * active, food-drink › coffee-tea, listingType 'wholesale') narrowed to that one seller, priced per kg in đồng, each with
 * its daily series from the PriceChange audit.
 * ⛔ ONE SELLER (gate review 2026-11-30): the page states eno Trading's minimum order, bag and origin, which would be false
 * of another seller's lot. A second coffee seller gets its own terms written before it joins this list.
 * ⚠️ The seller id sits INSIDE the predicate, which scopedListingWhere then wraps (never spread beside it: edition-scope.ts).
 * ⚠️ ONLY 'VND/kg' ROWS: the per-bag and per-tonne columns multiply a kilogram price; a lot priced per bag or per tonne
 * would be multiplied into nonsense, so it is left out rather than guessed at.
 * ⚠️ READ PER REQUEST (the page is force-dynamic, like the rent index): a failed read answers null and the page says it
 * could not be read, instead of an hour of cached "no prices".
 */
async function readCoffeePrices(now: Date): Promise<CoffeePriceList | null> {
  try {
    // AND, not a spread: no key of ours can override one of the landing's (gate review).
    const where = await scopedListingWhere({ AND: [seoLandingWhere(LANDING_TARGET), { sellerId: ENO_TRADING_SELLER_ID, priceUnit: 'VND/kg', price: { gt: 0 } }] })
    const rows = await db.listing.findMany({
      where,
      select: {
        ...ROW,
        // EVERY change, not the window's: the newest one dates the list even when it is older than the window, and
        // dailySeries reads a pre-window change as the price the window opens at (gate review: a windowed read moved the date back).
        priceChanges: { orderBy: { createdAt: 'asc' }, select: { oldPrice: true, newPrice: true, createdAt: true } },
      },
      orderBy: { price: 'asc' },
      take: 60,
    })
    let pricedAt = 0
    let lastChange = 0
    const lots = rows.flatMap((r): CoffeeLot[] => {
      if (r.currency && r.currency !== '₫' && r.currency !== 'VND') return []
      const changed = r.priceChanges.at(-1)?.createdAt
      if (changed) lastChange = Math.max(lastChange, new Date(changed).getTime())
      pricedAt = Math.max(pricedAt, new Date(changed ?? r.createdAt).getTime())
      return [{
        id: r.id,
        title: r.title,
        titleVi: r.titleVi,
        sellerName: r.seller.name,
        kind: coffeeKind(r.title),
        price: r.price,
        perBag: r.price * BAG_KG,
        perTonne: r.price * 1000,
        series: dailySeries(r.priceChanges, r.price, r.createdAt, now),
      }]
    })
    return {
      lots,
      pricedAt: new Date(pricedAt || now.getTime()).toISOString(),
      lastChangeAt: lastChange ? new Date(lastChange).toISOString() : null,
      readAt: now.toISOString(),
    }
  } catch (err) {
    console.error('[coffee-prices] read failed', err)
    return null
  }
}

/**
 * One read per request: generateMetadata and the page both ask, and React's `cache` hands the second the first's promise
 * (gate review). Outside a request (the sitemap build) it is an ordinary call.
 */
export const loadCoffeePrices = cache((): Promise<CoffeePriceList | null> => readCoffeePrices(new Date()))

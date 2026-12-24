/**
 * THE COUNTED SHOP LINK (owner, 2026-12-24): every public "Buy at <shop>" points at GET /api/buy/<listing id>, which counts the
 * tap and sends the shopper on. The tracked AccessTrade address itself is never in a page, a card or a cached answer.
 */
export const BUY_PLACES = ['listing', 'price', 'guide', 'chat'] as const
export type BuyPlace = (typeof BUY_PLACES)[number]

export const buyPath = (listingId: string, from: BuyPlace) => `/api/buy/${encodeURIComponent(listingId)}?from=${from}`

export const buyPlaceOf = (v: string | null): BuyPlace => (BUY_PLACES as readonly string[]).includes(v ?? '') ? (v as BuyPlace) : 'listing'

/**
 * The tracked link with AccessTrade's own sub-ids, so an order in its report names the listing and the place that earned it:
 * sub1 = the listing, sub2 = the place. ⛔ Never an account, a chat or anything about the visitor.
 */
export function withSubIds(trackedUrl: string, listingId: string, from: BuyPlace): string {
  const u = new URL(trackedUrl)
  u.searchParams.set('sub1', listingId)
  u.searchParams.set('sub2', from)
  return u.toString()
}

// ── "Buy now": which listings carry it (owner, 2026-12-01) ─────────────────────────────────────────────────────────────
//
// Owner: "integrate vietqr checkout for partner products not rentals where users can click buy now button and checkout
// immediately via vietqr; currently set our acb as receiver for each product, later on each store will set up their bank".
// ONE rule, read by the listing page, the checkout page, the order API and the MCP tool — never re-derived elsewhere.
//
// ⛔ AN EXPLICIT LIST OF SHOPS, NOT `officialPartner` (plan review, 2026-12-01): the partner flag also covers eSIM (digital),
// tickets, ENO Trading's 60 kg coffee lots and the protected stores — none of which eno can buy and ship for a buyer. A shop
// joins Buy now by being added here, by a commit, after staff know how to buy from it.
//   · these shops' PHYSICAL goods only (BUY_NOW_CATEGORIES) — never rentals ('rent'), services, jobs or a licence-check aisle;
//   · for sale (listingType 'sell'), live (verified, status 'active'), priced in đồng;
//   · at least BUY_NOW_MIN_VND: delivery is free to the buyer and eno pays the store's own delivery fee, which on a
//     20,000 đ accessory is more than the item. Below it the listing keeps its usual contact path.
// Pure: no database, no server-only import, so a client component may ask it too.

/** Shop (Seller.id) → name, for the shops whose goods eno buys for a buyer. */
export const BUY_NOW_SHOPS: Readonly<Record<string, string>> = {
  cmwgyb5m10000rjq4xxjkwwaz: 'Hoàng Hà Mobile',
  cmt78nvif0000gpq48kvzmxjw: 'CellphoneS',
  cmtr9qva90000glq44fkjs18b: 'Điện Thoại Vui',
  cmwgyb5sl0001rjq4yuj9b2sq: 'ShopDunk',
  'ed20fff4-0ba5-4ee4-a032-743d9c7cdd4d': 'HAGA Smartech',
}
export const BUY_NOW_CATEGORIES: readonly string[] = ['electronics', 'furniture-appliances', 'fashion-beauty']

export const BUY_NOW_MIN_VND = 500_000
/** Well inside the table's int4 amount (2,147,483,647): the dearest partner product was 132,990,000 on 2026-12-01. */
export const BUY_NOW_MAX_VND = 500_000_000

export type BuyNowListing = {
  sellerId?: string | null
  listingType?: string | null
  verified?: boolean | null
  status?: string | null
  price?: number | null
  currency?: string | null
  categorySlug?: string | null
  /** ⛔ Required, so every caller says: a LINKED listing (one with a link to its source site — the PDP's `linkedSeller`) is
   *  bought on that site, and the Terms (`linked`) and Quy chế Art. 3 say eno takes no payment for it (gate 2026-12-01). */
  affiliateUrl: string | null | undefined
}

/** Whole đồng for a stored price (Listing.price is a Float). */
export const priceVnd = (price: number | null | undefined): number => (Number.isFinite(price) ? Math.round(price as number) : 0)

export const isBuyNowShop = (sellerId: string | null | undefined): boolean => !!sellerId && Object.hasOwn(BUY_NOW_SHOPS, sellerId)

/** May this listing be bought with "Buy now"? */
export function buyNowEligible(l: BuyNowListing | null | undefined): boolean {
  if (!l || !isBuyNowShop(l.sellerId) || l.affiliateUrl) return false
  if (l.listingType !== 'sell' || l.verified !== true || l.status !== 'active') return false
  if (!BUY_NOW_CATEGORIES.includes(l.categorySlug ?? '')) return false
  // Stored as '₫' (the data value, src/lib/vnd.ts); 'VND' accepted for the rows that carry the code.
  if (l.currency && l.currency !== '₫' && l.currency !== 'VND') return false
  const p = priceVnd(l.price)
  return p >= BUY_NOW_MIN_VND && p <= BUY_NOW_MAX_VND
}

/** The checkout page for a listing (relative; the site's origin is added where a full URL is needed). */
export const buyNowPath = (listingId: string): string => `/buy/${encodeURIComponent(listingId)}`
/** A buyer's order page: opens only for the buyer who placed it (and eno's admins). */
export const orderPagePath = (orderId: string): string => `/orders/${encodeURIComponent(orderId)}`

import type { Prisma } from '@/generated/prisma/client'
import { attrWhere } from '@/lib/attr-match'
import { OPEN_TO_FOREIGN_TENANTS } from '@/lib/goplus-seller'
import { MAX_MONTHLY_VND, MIN_CELL_N, MIN_MONTHLY_VND, isMonthlyRent, quantile } from '@/lib/rent-index'

/**
 * THE RENTALS PAGES BY DISTRICT AND BEDROOMS — `/c/rentals/1-bedroom-district-1` (2027-01-02). Asked for "a 1 bedroom in Thao Dien under 12
 * million", AI answers cite narrow live list pages, and eno.vn had the district and the building but not the size. Rendered by the
 * district template (`[district]/page.tsx`), rentals only, as the building pages are (rental-buildings.ts).
 * ⛔ ONLY HOMES A FOREIGNER CAN RENT (goplus-seller.ts), in the grid, the counts, the table and the sitemap's floor alike, and the page says so.
 * ⛔ THE FEED CANNOT ANSWER FOR THIS SCOPE: `/api/listings?district=d2` also takes in Thủ Đức (district-match.ts SEARCH_WIDENED_DISTRICTS).
 * So the page has no sort and no Show more over the feed; its next 24 homes are its own `?page=N`, read with the same `where`.
 * ⛔ LISTED BY HAND, each with ten such homes or more on 2027-01-02.
 */
export type RentalSizePage = {
  /** `/c/rentals/<slug>`; never a district's, a city's or a building's slug, or an alias of one (rental-size-pages.test.ts). */
  slug: string
  /** A DISTRICTS slug. */
  district: string
  bedrooms: 1 | 2
}

export const RENTAL_SIZE_PAGES: readonly RentalSizePage[] = [
  { slug: '1-bedroom-district-1', district: 'd1', bedrooms: 1 },
  { slug: '1-bedroom-district-2-thao-dien', district: 'd2', bedrooms: 1 },
  { slug: '1-bedroom-district-3', district: 'd3', bedrooms: 1 },
  { slug: '1-bedroom-district-4', district: 'd4', bedrooms: 1 },
  { slug: '1-bedroom-binh-thanh', district: 'binh-thanh', bedrooms: 1 },
  { slug: '2-bedroom-district-1', district: 'd1', bedrooms: 2 },
  { slug: '2-bedroom-district-2-thao-dien', district: 'd2', bedrooms: 2 },
  { slug: '2-bedroom-district-4', district: 'd4', bedrooms: 2 },
  { slug: '2-bedroom-district-7', district: 'd7', bedrooms: 2 },
  { slug: '2-bedroom-binh-thanh', district: 'binh-thanh', bedrooms: 2 },
]

export const rentalSizePageForSlug = (slug: string): RentalSizePage | null => RENTAL_SIZE_PAGES.find((p) => p.slug === slug) ?? null

/** The homes a size page lists, inside its district's own scope (district-slug.ts districtScopeForSlug, the strict one). */
export function rentalSizeWhere(page: RentalSizePage, district: Prisma.ListingWhereInput | null): Prisma.ListingWhereInput {
  return {
    AND: [
      // ⛔ No district scope matches nothing, never the whole city.
      district ?? { id: { in: [] } },
      { subcategorySlug: 'apartment-rental' },
      attrWhere('bedrooms', String(page.bedrooms)),
      OPEN_TO_FOREIGN_TENANTS,
    ],
  }
}

/** The budgets the table asks about, in đồng a month. */
export const RENT_BUDGETS = [12_000_000, 15_000_000, 20_000_000, 25_000_000, 30_000_000] as const

export type RentalSizeRents = {
  /** The lowest asking rent a month; null with no monthly rent in scope. */
  lowest: number | null
  /** ⛔ Null from fewer than MIN_CELL_N rents, the rent index's own rule. */
  median: number | null
  /** How many homes ask `max` or less, only budgets with a home in them. */
  budgets: { max: number; n: number }[]
}

/** The page's rents, from the very rows it lists. A price that is no monthly rent in đồng, by the rent index's rules, is no rent here. */
export function rentalSizeRents(rows: readonly { price: number | null; priceUnit: string | null; currency: string | null; sellerId: string }[]): RentalSizeRents {
  const rents = rows
    .filter((r) => r.currency === '₫' && isMonthlyRent(r.priceUnit, r.sellerId))
    .map((r) => Number(r.price))
    .filter((p) => p >= MIN_MONTHLY_VND && p <= MAX_MONTHLY_VND)
    .sort((a, b) => a - b)
  return {
    lowest: rents[0] ?? null,
    median: rents.length >= MIN_CELL_N ? quantile(rents, 0.5) : null,
    budgets: RENT_BUDGETS.map((max) => ({ max, n: rents.filter((p) => p <= max).length })).filter((b) => b.n > 0),
  }
}

/** What `rentalSizeRents` reads of a listing. */
export const RENTAL_SIZE_RENT_SELECT = { price: true, priceUnit: true, currency: true, sellerId: true } as const

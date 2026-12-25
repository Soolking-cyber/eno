import { APARTMENT_BANDS, MIN_CELL_N, apartmentBand, apartmentType, bedroomCount, quantile } from '@/lib/rent-index'
import type { RentCell } from '@/lib/district-rent-cells'

/**
 * THE RENTALS BUILDING PAGES — `/c/rentals/masteri-thao-dien` (owner, 2026-12-25). All ten results Google gives for "masteri
 * thao dien apartment for rent" are sites with their own page or post for the building, mostly small agencies; eno.vn had 102 homes there and no page.
 * Rendered by the district template (`[district]/page.tsx`), rentals only, scoped by `Listing.buildingKey` — the feed's own
 * `?building=` (feed-query.ts), so Show more pages over the same set.
 * ⛔ A BUILDING IS LISTED HERE BY HAND: its name is what people search, and a page is only worth having with enough homes in it.
 * ⚠️ THE EXPLORER HAS NO `?building=` ADDRESS, so its links carry the district and the name as a search (`q`), which finds the same homes.
 */
export type RentalBuilding = {
  /** `/c/rentals/<slug>`; never a district's or a city's slug (rental-buildings.test.ts). */
  slug: string
  /** `Listing.buildingKey`. */
  key: string
  /** A DISTRICTS slug. */
  district: string
  label: { en: string; vi: string }
  /** The title and H1 place: the building and the district as people write it. */
  search: { en: string; vi: string }
}

function building(slug: string, key: string, district: string, label: RentalBuilding['label'], area: RentalBuilding['label']): RentalBuilding {
  return { slug, key, district, label, search: { en: `${label.en}, ${area.en}`, vi: `${label.vi}, ${area.vi}` } }
}

/** The buildings with ten live homes or more on 2026-12-25, most homes first (owner, the same day: "yes" to these pages). */
export const RENTAL_BUILDINGS: readonly RentalBuilding[] = [
  building('masteri-thao-dien', 'masteri-thao-dien', 'd2', { en: 'Masteri Thao Dien', vi: 'Masteri Thảo Điền' }, { en: 'District 2', vi: 'Quận 2' }),
  building('empire-city', 'empire-city', 'd2', { en: 'Empire City', vi: 'Empire City' }, { en: 'District 2', vi: 'Quận 2' }),
  building('diamond-island', 'dao-kim-cuong-diamond-island', 'd2', { en: 'Diamond Island', vi: 'Đảo Kim Cương' }, { en: 'District 2', vi: 'Quận 2' }),
  building('the-marq', 'the-marq', 'd1', { en: 'The Marq', vi: 'The Marq' }, { en: 'District 1', vi: 'Quận 1' }),
  building('masteri-millennium', 'masteri-millennium', 'd4', { en: 'Masteri Millennium', vi: 'Masteri Millennium' }, { en: 'District 4', vi: 'Quận 4' }),
  building('celesta-rise', 'celesta-rise', 'nha-be', { en: 'Celesta Rise', vi: 'Celesta Rise' }, { en: 'Nha Be', vi: 'Nhà Bè' }),
  building('feliz-en-vista', 'feliz-en-vista', 'd2', { en: 'Feliz en Vista', vi: 'Feliz en Vista' }, { en: 'District 2', vi: 'Quận 2' }),
  building('lumiere-riverside', 'masterise-lumiere-riverside', 'd2', { en: 'Lumiere Riverside', vi: 'Lumiere Riverside' }, { en: 'District 2', vi: 'Quận 2' }),
  building('sunwah-pearl', 'sunwah-pearl', 'binh-thanh', { en: 'Sunwah Pearl', vi: 'Sunwah Pearl' }, { en: 'Binh Thanh', vi: 'Bình Thạnh' }),
  building('estella-heights', 'estella-heights', 'd2', { en: 'Estella Heights', vi: 'Estella Heights' }, { en: 'District 2', vi: 'Quận 2' }),
  building('the-river-thu-thiem', 'the-river-thu-thiem', 'd2', { en: 'The River Thu Thiem', vi: 'The River Thủ Thiêm' }, { en: 'District 2', vi: 'Quận 2' }),
  building('vinhomes-central-park', 'vinhomes-central-park', 'binh-thanh', { en: 'Vinhomes Central Park', vi: 'Vinhomes Central Park' }, { en: 'Binh Thanh', vi: 'Bình Thạnh' }),
]

export const rentalBuildingForSlug = (slug: string): RentalBuilding | null => RENTAL_BUILDINGS.find((b) => b.slug === slug) ?? null
export const rentalBuildingForKey = (key: string | null | undefined): RentalBuilding | null => (key ? RENTAL_BUILDINGS.find((b) => b.key === key) ?? null : null)

/** The building's median asking rents by apartment size, under the Rent Index's own rule: no figure from fewer than ten homes. */
export function buildingRentCells(rows: readonly { price: number | null; attributes: string | null }[]): RentCell[] {
  return APARTMENT_BANDS.flatMap((kind) => {
    const prices = rows.filter((r) => apartmentBand(bedroomCount(r.attributes), apartmentType(r.attributes)) === kind)
      .map((r) => Number(r.price)).filter((p) => p > 0).sort((a, b) => a - b)
    return prices.length >= MIN_CELL_N ? [{ kind, median: quantile(prices, 0.5), n: prices.length }] : []
  })
}

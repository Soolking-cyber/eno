import { districtSlugsFor } from '@/lib/facet-counts'
import { priceUnitSuffix } from '@/lib/price-unit'
import { rentalFactsApply } from '@/lib/rental-facts'
import { slugify } from '@/lib/slug'

/** The district's key in the feed. "Quận 2" is listed under Thủ Đức as well (it merged into it): the numbered one, which is the narrower. */
function districtKey(name: string): string {
  const keys = districtSlugsFor({ district: name })
  const numbered = `d${/\d+/.exec(name)?.[0]}`
  return keys.includes(numbered) ? numbered : keys[0] ?? slugify(name)
}

/**
 * What "More like this" needs to find homes near this one (related-listings.tsx, 2026-12-20): its district as the feed's `?district=` takes it, and its
 * rent when that is a monthly price in đồng. Nothing for anything else: a district means nothing on a phone, and hire prices are per day.
 */
export function similarHome(l: { categorySlug: string; subcategorySlug: string | null; listingType: string | null; currency: string | null; price: number; priceUnit: string | null; district: string | null }): { district?: string; monthlyRent?: number } {
  if (!rentalFactsApply({ categorySlug: l.categorySlug, subcategorySlug: l.subcategorySlug, listingType: l.listingType, currency: l.currency })) return {}
  return {
    ...(l.district ? { district: districtKey(l.district) } : {}),
    ...(l.price > 0 && priceUnitSuffix(l.priceUnit) === 'month' ? { monthlyRent: l.price } : {}),
  }
}

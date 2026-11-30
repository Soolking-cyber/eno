import { slugify } from '@/lib/slug'

/**
 * THE RENTALS CITY PAGES — `/c/rentals/ho-chi-minh-city`, `/c/rentals/hanoi`, `/c/rentals/da-nang` (owner, 2026-11-30: "rent
 * apartment in saigon or rent apartment in ho chi minh searches dont show us in any mean in first page … same for da nang and
 * hanoi"). Google's page 1 for those searches is Facebook groups and small sites with ONE PAGE PER CITY titled as the query
 * (icekem.com, Ahrefs DR 2.5; ChoBatDongSan, DR 4.4, #1 for Da Nang with two listings); eno.vn had none — one hub for three
 * cities and district pages. These are that page, rendered by the district template (`[district]/page.tsx`), rentals only.
 *
 * ⛔ A CITY IS THE AREA FILTER'S PROVINCE, NEVER A SECOND DEFINITION (Opus plan review 2026-11-30). The page scopes
 * `provinceWhere(province)` — the predicate `/api/listings?province=` applies and the hub's city counts use
 * (category-data.ts, site-facts.ts CITY_PROVINCES) — and its explorer links carry `province=<vn-units code>`, which the explorer
 * reads back (explorer-url.ts). A slugified `Listing.city` table missed stored spellings ('Ho Chi Minh City' slugifies to
 * `ho-chi-minh-city`, not `ho-chi-minh`) and, sent as `district=`, matched nothing in the feed.
 * `province` equals site-facts' CITY_PROVINCES (server-only, so not imported here); rental-cities.test.ts holds the two equal.
 *
 * `label` is the breadcrumb, chip and JSON-LD name; `search` is the title/H1 place — HCMC adds "(Saigon)" / "(Sài Gòn)", the
 * other half of the owner's query; `short` follows a district's name in its title and H1 ("Tay Ho, Hanoi"; HCMC's districts
 * keep their long-standing ", HCMC").
 */
export type RentalCity = {
  slug: string
  province: string
  /** vn-units code — the explorer's `?province=` URL value. */
  code: string
  label: { en: string; vi: string }
  search: { en: string; vi: string }
  short: { en: string; vi: string }
}

export const RENTAL_CITIES: readonly RentalCity[] = [
  {
    slug: 'ho-chi-minh-city', province: 'Ho Chi Minh', code: '79',
    label: { en: 'Ho Chi Minh City', vi: 'TP. Hồ Chí Minh' },
    search: { en: 'Ho Chi Minh City (Saigon)', vi: 'TP. Hồ Chí Minh (Sài Gòn)' },
    short: { en: 'HCMC', vi: 'TP.HCM' },
  },
  {
    slug: 'hanoi', province: 'Ha Noi', code: '01',
    label: { en: 'Hanoi', vi: 'Hà Nội' }, search: { en: 'Hanoi', vi: 'Hà Nội' }, short: { en: 'Hanoi', vi: 'Hà Nội' },
  },
  {
    slug: 'da-nang', province: 'Da Nang', code: '48',
    label: { en: 'Da Nang', vi: 'Đà Nẵng' }, search: { en: 'Da Nang', vi: 'Đà Nẵng' }, short: { en: 'Da Nang', vi: 'Đà Nẵng' },
  },
]

export const HCMC_RENTAL_CITY = RENTAL_CITIES[0]

/**
 * Other spellings of a city's URL that 308 to it — the slugs a person or an old link would type, and the stored-name slugs a
 * `Listing.district` of "Hà Nội" / "Thành phố Đà Nẵng" would make into a district chip. Never a district's slug: none of
 * these is a DISTRICTS key or alias (rental-cities.test.ts).
 */
const CITY_ALIASES: ReadonlyMap<string, string> = new Map([
  ['saigon', 'ho-chi-minh-city'], ['sai-gon', 'ho-chi-minh-city'], ['ho-chi-minh', 'ho-chi-minh-city'], ['hcmc', 'ho-chi-minh-city'],
  ['tp-ho-chi-minh', 'ho-chi-minh-city'], ['thanh-pho-ho-chi-minh', 'ho-chi-minh-city'], ['tp-hcm', 'ho-chi-minh-city'],
  ['ha-noi', 'hanoi'], ['thanh-pho-ha-noi', 'hanoi'], ['tp-ha-noi', 'hanoi'],
  ['danang', 'da-nang'], ['thanh-pho-da-nang', 'da-nang'], ['tp-da-nang', 'da-nang'],
])

/** The city page a rentals slug names — its own slug or an alias (`slug` is the canonical city slug to 308 to). */
export function rentalCityForSlug(raw: string): RentalCity | null {
  const s = slugify(raw)
  const slug = CITY_ALIASES.get(s) ?? s
  return RENTAL_CITIES.find((c) => c.slug === slug) ?? null
}

/** Is this slug (as it arrived) a rentals city page or one of its aliases? The district chips leave these out. */
export function isRentalCitySlug(raw: string): boolean {
  return rentalCityForSlug(raw) !== null
}

/**
 * The city a stored `Listing.city` value names, by the area filter's own aliases (`provinceCityAliases` covers 'Hồ Chí Minh',
 * 'Ho Chi Minh City', 'Hà Nội', 'Hanoi' …). Passed in so this module stays free of the vn-units table.
 */
export function rentalCityOfStored(city: string | null | undefined, matches: (stored: string, province: string) => boolean): RentalCity | null {
  const c = city?.trim()
  if (!c) return null
  return RENTAL_CITIES.find((x) => matches(c, x.province)) ?? null
}

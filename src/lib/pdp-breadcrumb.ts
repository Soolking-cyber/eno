import { POST_HIDDEN_ON_MARKETPLACE, subcategoriesFor } from '@/lib/taxonomy'
import { isRetiredNavCategory } from '@/lib/retired-categories'
import { localizedHref } from '@/lib/lang-pinned'
import { rentalCityOfName } from '@/lib/rental-cities'
import { rentalBuildingForKey } from '@/lib/rental-buildings'
import { districtLabel, districtLinkSlug, isCuratedDistrict } from '@/lib/district-canonical'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { vehicleHubPathFor } from '@/lib/vehicle-hub-slugs'

/**
 * THE LISTING PAGE'S BREADCRUMB TRAIL, AS DATA (NAV-10, UX3 2026-10-05) — the visible trail in
 * src/app/[lang]/listings/[id]/(pdp)/page.tsx and its BreadcrumbList JSON-LD are both built from here, so
 * the two cannot drift apart.
 *
 *   <site> / <category> / <subcategory> / <title>
 *
 * ⛔ THE ROOT IS THE SITE'S NAME, NEVER "Home". The category furniture-appliances is called "Home" in
 * English, so an English furniture listing read "Home / Home / …" (measured, nav audit N12) — and
 * "Trang chủ" in the JSON-LD said nothing a crawler could use. `siteName` is SITE_NAME at the call
 * site: eno.forum's trail must not name eno.vn.
 *
 * ⛔ A SUBCATEGORY CRUMB, SO THE TRAIL NO LONGER STOPS AT THE CATEGORY. A motorbike-rental listing's only
 * way up was "Cho thuê", whose page is about flats. Its target:
 *   · a car or motorbike hire listing in Ho Chi Minh City → its hub, in the page's language
 *     (/thue-xe-may-tphcm, /motorbike-rental-ho-chi-minh-city …) — a real, indexable page, so the JSON-LD
 *     carries it. Marketplace only: no eno.forum surface links the hubs (their route files say so).
 *   · a home for rent (apartment, house, room) in Ho Chi Minh City, Hanoi or Da Nang → its CITY PAGE
 *     (/c/rentals/ho-chi-minh-city …), named by the city (owner, 2026-12-25). 5,177 homes linked only the all-Vietnam
 *     /c/rentals and a `nofollow` filter, so the page that lists them had the footer's link and little else, and Google
 *     showed it 8 times in a month. Marketplace only, like the hubs.
 *   · anything else → the explorer filtered to category + subcategory. That URL canonicalises to `/`, so
 *     it is a visible crumb only — the same rule as a retired shelf's category crumb below: a
 *     BreadcrumbList item whose canonical is another page is a claim the page does not make.
 */

export type SubcategoryCrumb = {
  /** The taxonomy's names — the visible crumb renders `<Bilingual en={name} vi={nameVi || name} />`. */
  name: string
  nameVi: string
  /** A path, before localizedHref: the hub (already in the page's language) or the explorer. */
  href: string
  /** True for a hub or a city page: an indexable page, so a BreadcrumbList item too. */
  hub: boolean
  /** A city's name, which is never machine-translated: the visible crumb renders `<PlaceName>`. */
  place?: true
}

export function subcategoryCrumb(
  l: { categorySlug: string; subcategorySlug: string | null | undefined; city: string | null | undefined },
  lang: 'en' | 'vi',
  marketplace: boolean,
): SubcategoryCrumb | null {
  if (!l.subcategorySlug) return null
  // ⛔ NOT FOR A SUBCATEGORY THIS EDITION WITHHOLDS (taxonomy.ts POST_HIDDEN_ON_MARKETPLACE — today
  // tickets-travel/visa-runs on eno.vn, O-34): the licensed marketplace's chrome must not ADD visa wording
  // to a page, whatever the row itself says. The category crumb still leads up.
  // ⚠️ THE EDITION'S LIST (codex, gate 2026-10-05): a crumb is BROWSE chrome. The e-Visa subcategory
  // (services/visa-legal) is not withheld — the owner opened it on both editions on 2026-10-14 — so its listings'
  // trail names it "e-Visa" / "Visa điện tử" on eno.vn too, as the category panel and facets do.
  if (marketplace && POST_HIDDEN_ON_MARKETPLACE.has(`${l.categorySlug}/${l.subcategorySlug}`)) return null
  const sub = subcategoriesFor(l.categorySlug).find((s) => s.slug === l.subcategorySlug)
  if (!sub) return null
  const city = marketplace && l.categorySlug === 'rentals' && (HOME_RENTAL_SUBCATS as readonly string[]).includes(sub.slug) ? rentalCityOfName(l.city) : null
  if (city) return { name: city.label.en, nameVi: city.label.vi, href: `/c/rentals/${city.slug}`, hub: true, place: true }
  const hub = marketplace ? vehicleHubPathFor(l, lang) : null
  const explorer = `/?${new URLSearchParams({ category: l.categorySlug, subcategory: sub.slug }).toString()}`
  return { name: sub.name, nameVi: sub.nameVi, href: hub ?? explorer, hub: hub !== null }
}

/**
 * THE LEVEL UNDER A HOME'S CITY: its building's page (rental-buildings.ts), else its Ho Chi Minh City district's (/c/rentals/d2 …), else none
 * (owner, 2026-12-25). Small sites with a page per place ranked above the district pages, and no home on those pages linked them.
 * ⛔ ONLY UNDER THE HO CHI MINH CITY PAGE'S CRUMB: `DISTRICTS` is this city's, and Dong Nai has a "Huyện Tân Phú" of its own.
 */
export function placeCrumb(city: SubcategoryCrumb | null, l: { buildingKey?: string | null; district?: string | null }): SubcategoryCrumb | null {
  if (!city?.place || city.href !== '/c/rentals/ho-chi-minh-city') return null
  const at = (slug: string, label: { en: string; vi: string }): SubcategoryCrumb => ({ name: label.en, nameVi: label.vi, href: `/c/rentals/${slug}`, hub: true, place: true })
  const building = rentalBuildingForKey(l.buildingKey)
  if (building) return at(building.slug, building.label)
  const slug = l.district ? districtLinkSlug(l.district) : ''
  return slug && isCuratedDistrict(slug) ? at(slug, districtLabel(slug)) : null
}

type LdItem = { '@type': 'ListItem'; name: string; item: string; position: number }

/**
 * The BreadcrumbList for the visible trail: the same levels, named in the page's language like the
 * crumbs (the category's `nameVi` on a Vietnamese page, as /c does since SEO wave B, V2), minus the
 * levels whose link canonicalises elsewhere (a retired shelf's category, an explorer subcategory). The
 * last item is the listing's source title, as before.
 */
export function pdpBreadcrumbLd(input: {
  hostUrl: string
  siteName: string
  lang: 'en' | 'vi'
  category: { slug: string; name: string; nameVi?: string | null }
  subcategory: SubcategoryCrumb | null
  /** The building or district under the city (placeCrumb). */
  place?: SubcategoryCrumb | null
  title: string
  canonicalUrl: string
}) {
  const { hostUrl, siteName, lang, category, subcategory, place, title, canonicalUrl } = input
  const named = (en: string, vi: string | null | undefined) => (lang === 'vi' ? vi || en : en)
  const levels: Omit<LdItem, '@type' | 'position'>[] = [
    { name: siteName, item: hostUrl },
    ...(isRetiredNavCategory(category.slug) ? [] : [{ name: named(category.name, category.nameVi), item: `${hostUrl}/c/${category.slug}` }]),
    ...(subcategory?.hub ? [{ name: named(subcategory.name, subcategory.nameVi), item: `${hostUrl}${localizedHref(subcategory.href, lang)}` }] : []),
    ...(place ? [{ name: named(place.name, place.nameVi), item: `${hostUrl}${localizedHref(place.href, lang)}` }] : []),
    { name: title, item: canonicalUrl },
  ]
  return {
    '@context': 'https://schema.org/',
    '@type': 'BreadcrumbList',
    itemListElement: levels.map((l, i): LdItem => ({ '@type': 'ListItem', ...l, position: i + 1 })),
  }
}

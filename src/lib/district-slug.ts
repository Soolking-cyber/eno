import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { slugify } from '@/lib/slug'
import { prefixedTwinSlug } from '@/lib/district-canonical'
import type { Prisma } from '@/generated/prisma/client'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { districtMatchWhere, longerDistrictSpellings, SEARCH_WIDENED_DISTRICTS } from '@/lib/district-match'

/**
 * RESOLVES A SEO DISTRICT SLUG BACK TO THE DISTRICT VALUES LISTINGS ACTUALLY CARRY.
 *
 * ⛔ TWO DIFFERENT SLUG SPACES SHARE ONE URL PARAM, AND ONLY ONE OF THEM WAS UNDERSTOOD. The
 * explorer's `?district=` takes a key out of `DISTRICTS` (`d1`, `binh-thanh`) with its own list of
 * spellings to match. The `/c/<category>/<district>` landing pages take `slugify(listing.district)`
 * — the FREE-TEXT value a seller typed, slugified (`district-1`, `thao-dien`). They coincide often
 * enough to look like one scheme and diverge often enough to lose the scope: a district page's
 * "Refine in full search" handed the explorer a slug it could not resolve, and `buildDistrictFilter`
 * answered `undefined`, which means NO FILTER — so leaving a district page for the full catalogue
 * silently dropped the district and returned the whole category.
 *
 * ⚠️ A SLUG THAT RESOLVES TO NOTHING MUST MATCH NOTHING. The old fall-through returned every
 * listing for an unknown value, so `?district=anything` read as `?district=all`. A filter that
 * cannot be satisfied is an empty result, never an unfiltered one.
 *
 * ⚠️ THE LIST IS AGGREGATED, NOT SCANNED. `groupBy` is one GROUP BY over the district column; the
 * page that used to do this filtered 600 fetched rows in JavaScript, which both missed districts
 * past the cap and reported the cap as the district's inventory.
 */

/** How long a resolved district list stays usable. Districts change when listings are posted. */
const TTL = 5 * 60_000
/** Districts are a small, slow-moving vocabulary — a few hundred strings for the whole catalogue. */
const MAX_DISTRICTS = 2000

let cached: { at: number; names: string[] } | null = null

/** Every distinct district value the PUBLIC catalogue currently carries, briefly memoized. */
export async function allDistrictNames(): Promise<string[]> {
  if (cached && Date.now() - cached.at < TTL) return cached.names
  const groups = await db.listing.groupBy({
    by: ['district'],
    // ⚠️ EDITION-SCOPED LIKE EVERY OTHER LISTING READ. A district that only a hidden desk seller
    // uses must not resolve on the marketplace — its page would then 404, which is the right
    // answer there. The build is one edition, so this stays a single cache.
    where: await scopedListingWhere({ verified: true, status: 'active', district: { not: null } }),
    orderBy: { district: 'asc' },
    take: MAX_DISTRICTS,
  })
  const names = groups.map((g) => g.district).filter((d): d is string => !!d)
  // ⛔ A SILENT TRUNCATION HERE 404s A REAL DISTRICT. The cap is a sanity bound, not a policy: if
  // the catalogue ever carries more distinct free-text districts than it, the tail is dropped
  // ALPHABETICALLY and every page under those names answers "no such district" for the whole TTL,
  // with nothing in the logs. Say so instead (external review).
  if (groups.length >= MAX_DISTRICTS) {
    console.error(`[district-slug] district vocabulary hit the ${MAX_DISTRICTS} cap — names past it are unresolvable; raise MAX_DISTRICTS`)
  }
  cached = { at: Date.now(), names }
  return names
}

/**
 * The stored district names whose slug is `slug` — usually one, occasionally several when two
 * spellings ("Thao Dien" / "Thảo Điền") slugify the same way and must be treated as one place.
 * Empty when nothing matches, which callers must read as "no such district", never as "no filter".
 */
export async function districtNamesForSlug(slug: string): Promise<string[]> {
  const wanted = slug.trim()
  if (!wanted) return []
  // …and the prefixed spellings of a non-curated place ("Quận Tây Hồ" under `tay-ho`): the page's URL drops the prefix
  // (district-canonical.ts strippedAdminPrefix), so its scope must hold the rows the prefixed URL used to show.
  return (await allDistrictNames()).filter((n) => slugify(n) === wanted || prefixedTwinSlug(n) === wanted)
}

/**
 * The urban districts (quận) of Hanoi and Da Nang as they were until 2025, by slug: `quan-tay-ho` is `/tay-ho` whatever rows exist.
 * ⛔ A LIST, NOT THE STORED NAMES ALONE: the redirect below reads stored "Quận Tây Hồ" rows, and when the last of those expired rows
 * was deleted nine of these URLs answered 404 again (2026-12-22, GSC). None is a curated HCMC place (pinned in the test).
 */
const FORMER_QUAN: ReadonlySet<string> = new Set([
  'ba-dinh', 'hoan-kiem', 'tay-ho', 'long-bien', 'cau-giay', 'dong-da', 'hai-ba-trung', 'hoang-mai', 'thanh-xuan', 'nam-tu-liem', 'bac-tu-liem', 'ha-dong',
  'hai-chau', 'thanh-khe', 'son-tra', 'ngu-hanh-son', 'lien-chieu', 'cam-le',
])

let prefixedCache: { at: number; map: Map<string, string> } | null = null

/**
 * THE UNPREFIXED URL OF AN OLD PREFIXED DISTRICT SLUG — `quan-tay-ho` → `tay-ho` — or null.
 *
 * A Hanoi or Da Nang quận is known by name (FORMER_QUAN). Any other is read from the stored names of ANY status: the "Quận Tây Hồ" rows the Hanoi URL was built from are all expired, and the URL kept
 * its search impressions (GSC 2026-11-30). A stored "Quận"/"Huyện" name maps its own slug to its twin (district-canonical.ts
 * `prefixedTwinSlug`), so "Quán Thánh" — a name — never redirects. Memoized like the vocabulary above; the page counts the target
 * before it 308s, so a stale entry can never redirect to a 404.
 */
export async function adminPrefixTarget(slug: string): Promise<string | null> {
  if (slug.startsWith('quan-') && FORMER_QUAN.has(slug.slice(5))) return slug.slice(5)
  if (!prefixedCache || Date.now() - prefixedCache.at >= TTL) {
    const groups = await db.listing.groupBy({
      by: ['district'],
      where: await scopedListingWhere({ OR: [{ district: { startsWith: 'Quận ' } }, { district: { startsWith: 'Huyện ' } }] }),
      orderBy: { district: 'asc' },
      take: MAX_DISTRICTS,
    })
    // Never silent at the cap (as allDistrictNames): "Huyện …" sorts first, so the tail lost would be the "Quận …" redirects.
    if (groups.length >= MAX_DISTRICTS) console.error(`[district-slug] prefixed district names hit the ${MAX_DISTRICTS} cap — some old quan-/huyen- URLs 404; raise MAX_DISTRICTS`)
    const map = new Map<string, string>()
    for (const g of groups) {
      const twin = g.district ? prefixedTwinSlug(g.district) : null
      if (twin) map.set(slugify(g.district!), twin)
    }
    prefixedCache = { at: Date.now(), map }
  }
  return prefixedCache.map.get(slug) ?? null
}

/** Test seam: forget the memoized district list. */
export function resetDistrictNameCache(): void {
  cached = null
  prefixedCache = null
}


/**
 * THE ONE DEFINITION OF "LISTINGS IN THIS DISTRICT" — used by the landing page AND by the feed.
 *
 * ⛔ TWO RESOLVERS MEANT TWO SCOPES FOR THE SAME URL, AND IT AFFECTED MORE THAN HALF OF THEM.
 * `/c/<cat>/binh-thanh` counted and rendered `district IN ('Bình Thạnh')` — exact stored names —
 * while every sort, search and Show-more from that page sent `district=binh-thanh` to the feed,
 * which matched the CURATED entry and filtered `district LIKE '%Binh Thanh%' OR location LIKE …`.
 * A broader set. So the first interaction on the page silently changed both the total and which
 * listings were in scope. Measured 2026-09-06: **12 of the 23 curated slugs are exactly what a
 * stored district name slugifies to**, so this was the common case, not the edge.
 *
 * The precedence is the feed's long-standing one, because the explorer's chips have always meant
 * the curated match: a curated entry with spellings wins, and anything else falls back to the
 * stored names that slugify to this value. `null` means "no district scope" — the `all` case.
 * Callers must read an empty match as "no such district", never as "no filter".
 */
export async function districtScopeForSlug(slug: string): Promise<Prisma.ListingWhereInput | null> {
  const value = slug.trim()
  if (!value || value === 'all') return null
  const curated = DISTRICTS.find((d) => d.slug === value)
  if (curated?.match?.length) {
    // ⛔ NUMBER-BOUNDED for the numbered spellings: a bare `contains 'Quận 1'` also matched Quận 10,
    // 11 and 12 (d1 returned 2,794 rentals for a district holding 1,373). See district-match.ts.
    const scope = districtMatchWhere(curated.match)
    /**
     * ⛔ AND THE CANONICAL COLUMN MAY NOT NAME A LONGER DISTRICT (decf5f4a, kept through the merge
     * with the number-bounded match above). Measured on the live feed before either guard:
     * `?district=d1` returned 2,573 listings of which 59 of 60 sampled were in Quận 12. The bounded
     * match already refuses "Quận 12" in either column; this second guard refuses a row whose
     * `district` IS a longer name even when its free-text `location` happens to mention ours at a
     * boundary ("Quận 12 … gần Quận 1"). The exclusions are derived from the curated list
     * (longerDistrictSpellings), never typed out, so they cannot rot when a district is added.
     *
     * ⚠️ THE EXCLUSION TESTS `district` ONLY, NEVER `location` (reviewer). `location` is free text —
     * "Quận 1, gần Quận 10", a cross-street, a directions blurb — so excluding on it would drop
     * genuine District 1 listings for mentioning a neighbour, trading a false-positive bug for a
     * false-negative one. facet-counts.ts mirrors exactly this pair, so the chip count equals the tap.
     */
    const longer = longerDistrictSpellings(curated.slug)
    if (longer.length) {
      // ⚠️ A NULL district names no longer one, and SQL's NOT over a NULL column is not true: it is let through by name.
      return { AND: [scope, { OR: [{ district: null }, { NOT: { OR: longer.map((m) => ({ district: { contains: m } })) } }] }] }
    }
    return scope
  }
  return { district: { in: await districtNamesForSlug(value) } }
}

/**
 * The district scope SEARCH applies (the feed and its suggestions): districtScopeForSlug, except that d2 and d9 also
 * take in Thủ Đức (SEARCH_WIDENED_DISTRICTS, district-match.ts says why). Landing pages, the sitemap and the rent
 * index keep districtScopeForSlug, the strict definition.
 */
export async function searchDistrictScopeForSlug(slug: string): Promise<Prisma.ListingWhereInput | null> {
  const own = await districtScopeForSlug(slug)
  const wider = SEARCH_WIDENED_DISTRICTS.get(slug.trim())
  if (!wider) return own
  const umbrella = await districtScopeForSlug(wider)
  return own && umbrella ? { OR: [own, umbrella] } : (own ?? umbrella)
}

/** The name to show for a district slug: the curated label when there is one. */
export function curatedDistrictName(slug: string, lang?: string): string | null {
  const d = DISTRICTS.find((x) => x.slug === slug.trim())
  if (!d || d.slug === 'all') return null
  return lang === 'vi' ? d.name : d.nameEn
}

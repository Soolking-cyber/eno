import type { Prisma } from '@/generated/prisma/client'
import { fold } from './fold'
import { districtScopeForSlug, searchDistrictScopeForSlug } from './district-slug'
import { hasPlainTextFallback, inferDistrictFromQuery, strippedUnderExplicitDistrict, type DistrictInference } from './district-query'
import { SEARCH_WIDENED_DISTRICTS } from './district-match'
import { db } from './db'
import { scopedListingWhere } from './edition-scope'
import { toUrlParams, type SavedSearchParams } from './saved-search'
import { attrFiltersFrom, attrWhere, rangeWhereFrom } from './attr-match'
import { POSTED_FACET_KEY, postedOffered } from './posted-filter'
import { VIDEO_FACET_KEY, videoOffered } from './video-filter'
import { HOME_RENTAL_SUBCATS } from './rental-homes'

/**
 * When the alerts for d2 and d9 began to take in Thủ Đức, as their search does. An ALERT counts the wider area's homes from
 * this moment only: its `lastNotifiedAt` can be months old, and everything listed there since would arrive as one alert.
 */
export const ALERT_AREA_WIDENED_AT = new Date('2026-12-26T07:15:00+07:00')

// Build the Prisma where for a saved search — IDENTICAL semantics to the public
// feed (/api/listings) so "matches" line up with what the buyer would see.
//
// ⛔ THE DISTRICT IS THE FEED'S OWN SCOPE NOW (searchDistrictScopeForSlug), NOT A COPY OF IT. The copy
// that lived here knew only the curated keys, so a search saved from a /c/<category>/<district>
// page (`district=quan-7`) resolved to NO filter and alerted on the whole category, and `d1` still
// matched Quận 10–12. A district typed into the query ("căn hộ quận 7") is read the way the feed
// reads it too (src/lib/district-query.ts), so the alert fires for the listings the search showed.
// ⚠️ The remaining text is still matched as ONE phrase here, where the feed ANDs its words — that
// difference predates this and is left alone rather than changing every stored alert at once.
// ⚠️ ITS OWN MODULE BECAUSE IT READS THE DATABASE (district-slug resolves a landing slug against the
// stored names). ./saved-search.ts keeps the pure parsing and labelling helpers, so importing those
// can never drag Prisma along. Async since 2026-09-24; its one caller is the alert cron, which awaits it.
// `alert`: for the alert's count (ALERT_AREA_WIDENED_AT); every other caller gets the search's own area.
export async function buildListingWhere(p: SavedSearchParams, { alert = false }: { alert?: boolean } = {}): Promise<Prisma.ListingWhereInput> {
  const noDistrict = !p.district || p.district === 'all'
  const parsed = p.q ? inferDistrictFromQuery(p.q) : null
  // Under an explicit district only a NUMBERED phrase leaves the words, as on the feed (buildFeedFilters).
  const phrase = parsed && (noDistrict || strippedUnderExplicitDistrict(parsed)) ? parsed : null
  // An explicit district wins; a district typed into the words is read only without one.
  const inferred = noDistrict ? phrase : null
  const slug = inferred?.slug ?? (noDistrict ? 'all' : p.district!)
  const read = await whereFor(p, phrase, slug, alert)
  /**
   * ⛔ THE FEED'S SAFETY NET (resolveFeedFilters in src/app/api/listings/feed-query.ts): when the
   * district reading matches no live listing and the plain words match some, the feed serves the
   * plain words — so the alert watches the plain words too, or a saved "Hồi ức Phú Nhuận" (a book)
   * alerts inside a district the search never showed and never fires. Decided over every LIVE listing (the cron adds its own "new since"
   * window afterwards) and WITHOUT the price band, exactly as the feed decides (codex). Re-decided on
   * every cron run, so the day a district match goes live the alert follows the feed back.
   * ⚠️ A failed probe keeps the district reading — an alert must not error over its own safety net.
   */
  if (!inferred || !hasPlainTextFallback(inferred)) return read
  const noBand = { ...p, priceMin: undefined, priceMax: undefined }
  const anyLive = async (where: Prisma.ListingWhereInput) =>
    !!(await db.listing.findFirst({ where: await scopedListingWhere(where), select: { id: true } }))
  if (await anyLive(await whereFor(noBand, phrase, slug)).catch(() => true)) return read
  const plainHasRows = await anyLive(await whereFor(noBand, null, 'all')).catch(() => false)
  return plainHasRows ? whereFor(p, null, 'all') : read
}

/**
 * The where for `p`, with the words read through `phrase` (a district reading whose phrase is
 * stripped from the text — the district applied, or a place search under an explicit pick, which
 * wins) and the district scope `districtSlug`.
 */
async function whereFor(p: SavedSearchParams, phrase: DistrictInference | null, districtSlug: string, alert = false): Promise<Prisma.ListingWhereInput> {
  const and: Prisma.ListingWhereInput[] = [{ verified: true }, { status: 'active' }]
  if (p.category) and.push({ category: { slug: p.category } })
  if (p.subcategory) and.push({ subcategorySlug: p.subcategory })
  else if (p.homesOnly) and.push({ subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } })
  if (p.brand) and.push({ brandSlug: p.brand })
  if (p.model) and.push({ model: p.model })
  if (p.listingType) and.push({ listingType: p.listingType })
  if (p.condition === 'new') and.push({ OR: [{ condition: { contains: 'new' } }, { condition: { contains: 'mới' } }] })
  else if (p.condition === 'used') and.push({ NOT: { OR: [{ condition: { contains: 'new' } }, { condition: { contains: 'mới' } }] } })
  if (typeof p.priceMin === 'number' || typeof p.priceMax === 'number') {
    const price: Prisma.FloatFilter = {}
    if (typeof p.priceMin === 'number') price.gte = p.priceMin
    if (typeof p.priceMax === 'number') price.lte = p.priceMax
    and.push({ price })
  }
  // `all` is "no district" everywhere else (the feed, the facet counts); normalizeParams never stores
  // it, but a row written before it existed could, and must not suppress the inference.
  const text = phrase ? phrase.rest : p.q
  if (text) and.push({ searchText: { contains: fold(text) } })
  const df = await searchDistrictScopeForSlug(districtSlug)
  const own = alert && SEARCH_WIDENED_DISTRICTS.has(districtSlug.trim()) ? await districtScopeForSlug(districtSlug) : null
  if (df) and.push(own ? { OR: [own, { AND: [df, { createdAt: { gte: ALERT_AREA_WIDENED_AT } }] }] } : df)
  /**
   * ⛔ FACET FILTERS BY THE FEED'S OWN RULES, READ OFF THE ALERT'S OWN LINK (2026-10-09). Every `attr_*` but `posted`
   * was matched here as the plain text `"key":"value"` in `attributes`, while the feed reads it through attr-match.ts:
   * the `facetTokens` column, the derived expansions (a city's "Can teach in" also finds its districts and
   * "anywhere" — places.ts workInFilterKeys; a cover area its umbrella — cover.ts; "weekly" also priced by the day), the
   * open-ended "6+" bucket and the "Fits" chips whose rows store a device name. Apartment amenities live only in tokens,
   * so "pool" never fired.
   * ⛔ AND A RANGE FACET (year, mileage, engine, size, salary) IS A NUMERIC COLUMN, NEVER `attributes`. It went out as
   * `attr_year=2018-2022` — a text match no row has — so a range alert never fired. toUrlParams now names every key the
   * way the explorer does (taxonomy.ts facetParamName: a range facet of the view as `range_<column>`), and the feed's
   * range loop (attr-match.ts rangeWhereFrom) turns it into `{ year: { gte: 2018, lte: 2022 } }`.
   * So it is the feed's two loops (feed-query.ts: `attrFiltersFrom` → `attrWhere`, then `rangeWhereFrom`) over the one
   * URL the notification opens (`/?${toUrlParams(p)}`, the cron's deep link): the alert counts exactly the clauses that
   * link's feed applies, and the explorer the link opens draws the same filters (explorer-url.ts parseFilterParams).
   * ⚠️ Except a stored key the view does not offer (a row saved before the explorer pruned stale filters, 2026-09-25):
   * it still narrows the alert as it always did, as `attr_<key>`, while the explorer drops it from the opened feed.
   * ⚠️ `posted` filters `postedAt`, never `attributes` (posted-filter.ts), and only where the feed offers it — never
   * invisibly on vehicle hire; its window is measured back from when the alert runs ("posted this week").
   * ⚠️ `hasVideo` ("Has video", video-filter.ts) is the `video` column, under the same offered-only rule; a multi facet's
   * list (amenities, multi-facet.ts) is AND-ed inside attrWhere, so "no landlord + car access" alerts on rooms with both.
   * ⚠️ A TEACHERS alert counts no row, by decision: the cron scopes through scopedListingWhere's default, which leaves the
   * teachers category out (edition-scope.ts), and the owner's call (2026-10-09) is no saved search there at all —
   * saved-search.ts savedSearchOffered, which every Save-search / "Create an alert" entry point reads.
   * ⛔ saved-search.where.test.ts pins these clauses to buildFeedFilters' for the same link.
   */
  const link = new URLSearchParams(toUrlParams(p))
  for (const { key, value } of attrFiltersFrom(link)) {
    if (key === POSTED_FACET_KEY && !postedOffered(p.category, p.subcategory)) continue
    if (key === VIDEO_FACET_KEY && !videoOffered(p.category, p.subcategory)) continue
    and.push(attrWhere(key, value))
  }
  and.push(...rangeWhereFrom(link))
  return { AND: and }
}

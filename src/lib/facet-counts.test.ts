import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Prisma } from '@/generated/prisma/client'
import { CATEGORY_BY_SLUG, rangeFacetsFor, typesFor } from '@/lib/taxonomy'
import { attrWhere } from '@/lib/attr-match'
import { normalizeForSave, normalizeTeacherInput } from '@/lib/teachers/profile'
import { teacherListingProjection } from '@/lib/teachers/projection'

/**
 * Live chip counts.
 *
 * ⚠️ WHAT THIS FILE IS ACTUALLY PROTECTING is one property: THE NUMBER ON A CHIP EQUALS WHAT
 * TAPPING IT RETURNS. Every assertion below is a way that property can break —
 *   · a dimension that constrains its own options (release semantics),
 *   · a hand-written classifier drifting from the Prisma predicate it mirrors (condition, district),
 *   · a count taken without the marketplace scope, which would put e-Visa SKUs in a chip total on
 *     the licensed sàn TMĐT,
 *   · an `all` that is not what clearing the chip returns.
 * A test that only checked "returns some numbers" would pass through all four.
 */

const h = vi.hoisted(() => ({
  scope: { sellerId: { notIn: ['desk-1'] } } as { sellerId?: { notIn: string[] } },
  calls: [] as { by: string[]; where: Prisma.ListingWhereInput; count?: Record<string, unknown> }[],
  groups: {} as Record<string, unknown[]>,
  throwOn: null as string | null,
  categoryCalls: 0,
  // `count` serves the Posted rail (src/lib/posted-filter.ts): one total, then one per window.
  counts: [] as Prisma.ListingWhereInput[],
  countAnswers: [] as number[],
}))

vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      groupBy: async (args: { by: string[]; where: Prisma.ListingWhereInput; _count?: Record<string, unknown> }) => {
        h.calls.push({ by: args.by, where: args.where, count: args._count })
        const key = args.by.join('+')
        if (h.throwOn === key) throw new Error('groupBy exploded')
        // A rentals view also groups by the type and the price unit (they answer "Monthly" — attr-match.ts RENTAL_UNITS).
        return h.groups[key] ?? h.groups[key.replace('+listingType+priceUnit', '')] ?? []
      },
      count: async (args: { where: Prisma.ListingWhereInput }) => {
        h.counts.push(args.where)
        return h.countAnswers[h.counts.length - 1] ?? 0
      },
    },
    category: {
      findMany: async () => {
        h.categoryCalls++
        return [
          { id: 'c-veh', slug: 'vehicles' },
          { id: 'c-ele', slug: 'electronics' },
          { id: 'c-fas', slug: 'fashion-beauty' },
          // A row the taxonomy does not know about — the shape the seeding rule is about.
          { id: 'c-ghost', slug: 'ghost-category' },
        ]
      },
    },
  },
}))

// The real module pulls in `server-only`, the visa-shop + trip-desk address lists and a db read.
// The unit under test only needs two things from it: the scope value it must AND into every base,
// and the error class it must NOT swallow.
vi.mock('@/lib/edition-scope', () => {
  class DeskResolutionError extends Error {}
  return {
    DeskResolutionError,
    marketplaceListingScope: async () => h.scope,
    teacherExclusion: async () => null,
    // The real one AND-composes rather than spreading, because spread would let a caller's own
    // `sellerId` silently overwrite the exclusion. The fake keeps that shape so the assertions
    // below are about the real wire format.
    scopedListingWhere: async (where: Prisma.ListingWhereInput) =>
      h.scope.sellerId ? { AND: [where, { sellerId: h.scope.sellerId }] } : where,
  }
})

const { DeskResolutionError } = await import('@/lib/edition-scope')
const {
  computeFacetCounts,
  conditionBucket,
  defaultDimensions,
  districtSlugsFor,
  matchesProvince,
  releasedParams,
  subcategoryDropPlan,
  yearBands,
  YEAR_BAND_MIN,
  __clearFacetCountCache,
} = await import('./facet-counts')

/**
 * Records what the builder was asked, and produces a filter array shaped like the real feed's.
 *
 * ⚠️ IT IGNORES PARAMS IT DOES NOT KNOW, exactly as `buildFeedFilters` does. An earlier version
 * turned every key into a filter, which quietly made unknown params look load-bearing and would
 * have hidden the cache-key finding this file now pins.
 */
const FILTER_PARAMS = ['category', 'subcategory', 'district', 'province', 'ward', 'condition', 'featured', 'priceMin', 'priceMax', 'type', 'brand', 'model', 'hasVideo', 'deal']
const seen: URLSearchParams[] = []
const buildFilters = async (params: URLSearchParams) => {
  seen.push(new URLSearchParams(params))
  const andFilters: Prisma.ListingWhereInput[] = [{ verified: true }, { status: 'active' }]
  for (const [k, v] of params) {
    if (!FILTER_PARAMS.includes(k) && !k.startsWith('attr_') && !k.startsWith('range_')) continue
    andFilters.push({ [k]: v } as Prisma.ListingWhereInput)
  }
  let pgTextFilter: Prisma.ListingWhereInput | null = null
  const q = params.get('q')
  if (q) {
    pgTextFilter = { searchText: { contains: q } }
    andFilters.push(pgTextFilter)
  }
  return { andFilters, pgTextFilter }
}

/**
 * computeFacetCounts resolves its bases in this fixed order — see the Promise.all in the module.
 * A test that reads `seen` positionally must therefore request ALL of them.
 */
const ORDER = ['category', 'subcategory', 'brand', 'condition', 'type', 'year', 'area']
/** The params handed to the builder for one dimension, as a plain object. Requires ORDER. */
const paramsFor = (dimension: string) => Object.fromEntries(seen[ORDER.indexOf(dimension)]!)

/** The feed's own filter array out of the scoped `{ AND: [{ AND: base }, scope] }` wrapper. */
const baseOf = (where: Prisma.ListingWhereInput) => {
  const outer = (where as { AND: Prisma.ListingWhereInput[] }).AND
  return (outer[0] as { AND: Prisma.ListingWhereInput[] }).AND
}

beforeEach(() => {
  h.scope = { sellerId: { notIn: ['desk-1'] } }
  h.calls = []
  h.groups = {}
  h.throwOn = null
  h.categoryCalls = 0
  h.counts = []
  h.countAnswers = []
  seen.length = 0
  __clearFacetCountCache()
})

describe('releasedParams — the intent words\u2019 type (2026-12-11)', () => {
  it('writes the type the words chose back into every base but the type rail\u2019s, and drops the words', () => {
    const src = new URLSearchParams({ q: 'house for rent', category: 'rentals' })
    expect(Object.fromEntries(releasedParams(src, 'subcategory', null, false, 'rent'))).toEqual({ category: 'rentals', type: 'rent' })
    expect(releasedParams(src, 'type', null, false, 'rent').get('type')).toBeNull()
    expect(releasedParams(src, 'subcategory', null, false, null).get('type')).toBeNull()
  })
})

describe('releasedParams', () => {
  it('releases the whole category cascade, because a category tap clears it', () => {
    const p = releasedParams(
      new URLSearchParams({
        category: 'vehicles', subcategory: 'motorbikes', brand: 'honda', model: 'Wave',
        attr_transmission: 'manual', range_year: '2015-2020',
        condition: 'used', type: 'sell', district: 'd1', priceMin: '1000', priceMax: '5000000',
      }),
      'category',
    )
    // ⛔ THE PRICE BAND IS RELEASED TOO, AND THE FIRST VERSION OF THIS TEST ASSERTED THE OPPOSITE.
    // A released dimension must mirror what the TAP actually clears, and `handleCategorySelect` in
    // listings-explorer.tsx also does `setPriceRange('all')` — "price brackets are
    // category-specific". Counting the category rail with the old band still applied produced the
    // exact lie this module exists to prevent, in the direction nobody notices: a buyer browsing
    // Electronics under 5,000,000 ₫ saw "Vehicles · 0", because almost no motorbike is under 5M —
    // yet tapping it would have reset the band and returned hundreds. Off by two orders of
    // magnitude, and it SUPPRESSES a tap that would have worked. Found by an external reviewer.
    // If that handler ever stops clearing the price, this expectation moves back with it.
    expect(Object.fromEntries(p)).toEqual({ condition: 'used', type: 'sell', district: 'd1' })
  })

  it('releases ONLY the subcategory for the subcategory rail — brand survives a subcategory tap', () => {
    const p = releasedParams(new URLSearchParams({ category: 'vehicles', subcategory: 'motorbikes', brand: 'honda' }), 'subcategory')
    expect(Object.fromEntries(p)).toEqual({ category: 'vehicles', brand: 'honda' })
  })

  it('releases brand AND model together, from either side', () => {
    const src = new URLSearchParams({ category: 'vehicles', brand: 'honda', model: 'Wave', condition: 'new' })
    expect(Object.fromEntries(releasedParams(src, 'brand'))).toEqual({ category: 'vehicles', condition: 'new' })
    expect(Object.fromEntries(releasedParams(src, 'model'))).toEqual({ category: 'vehicles', condition: 'new' })
  })

  /**
   * ⛔ THE TEXT IS DROPPED FROM EVERY COUNT, BUT A DISTRICT READ OUT OF IT IS A STRUCTURAL FILTER.
   * The feed turns "căn hộ quận 7" into the d7 scope; deleting `q` without keeping that would count
   * every chip over the whole city while the grid shows Quận 7.
   */
  it('keeps a district inferred from the query as the district param — except on the area rail', () => {
    const src = new URLSearchParams({ category: 'rentals', q: 'căn hộ quận 7', condition: 'new' })
    expect(Object.fromEntries(releasedParams(src, 'condition'))).toEqual({ category: 'rentals', district: 'd7' })
    expect(Object.fromEntries(releasedParams(src, 'area'))).toEqual({ category: 'rentals', condition: 'new' })
  })

  it('reads the words the way the feed does, on every rail — the category rail included', () => {
    // A bare shorthand is text in the feed, so it is dropped here with the rest of the text.
    expect(releasedParams(new URLSearchParams({ category: 'rentals', q: 'Q7' }), 'condition').get('district')).toBeNull()
    expect(releasedParams(new URLSearchParams({ category: 'rentals', q: 'căn hộ Q7' }), 'category').get('district')).toBe('d7')
    expect(releasedParams(new URLSearchParams({ category: 'rentals', q: 'Quận 7' }), 'category').get('district')).toBe('d7')
  })

  /**
   * ⛔ THE ROUTE'S DECISION, NOT A FRESH PARSE (verifier, 2026-09-24). When the district reading
   * finds nothing and the plain words find something, the feed serves the plain words and applies no
   * district; the counts must then not be computed inside that district.
   */
  it('writes back the district the feed APPLIED — none when the route says none, whatever the words parse as', () => {
    const src = new URLSearchParams({ q: 'Hồi ức Phú Nhuận' })
    expect(releasedParams(src, 'condition').get('district')).toBe('phu-nhuan') // no decision handed over
    expect(releasedParams(src, 'condition', null).get('district')).toBeNull()
    expect(releasedParams(new URLSearchParams({ q: 'căn hộ quận 7' }), 'condition', 'd7').get('district')).toBe('d7')
  })

  /**
   * ⛔ CONDITION WORDS ALONE ARE THE SALE SCOPE (commit gate, 2026-10-04). The feed answers "second hand" /
   * "đồ cũ" with the items for sale — the `type=sell` filter — and keeps it in its own facet base; these
   * bases never see `q`, so the route hands over the decision (`saleScopeFromWords`) and it is written
   * back like a district. Condition words never filter the condition, so nothing touches `condition`.
   */
  it('writes back type=sell for a query of condition words only — except on the type rail', () => {
    const src = new URLSearchParams({ category: 'furniture-appliances', q: 'đồ cũ' })
    expect(Object.fromEntries(releasedParams(src, 'brand', null, true))).toEqual({ category: 'furniture-appliances', type: 'sell' })
    expect(Object.fromEntries(releasedParams(src, 'condition', null, true))).toEqual({ category: 'furniture-appliances', type: 'sell' })
    expect(Object.fromEntries(releasedParams(src, 'subcategory', null, true))).toEqual({ category: 'furniture-appliances', type: 'sell' })
    // The type rail counts "if you pick THIS type instead" — a picked type replaces the words' scope.
    expect(Object.fromEntries(releasedParams(src, 'type', null, true))).toEqual({ category: 'furniture-appliances' })
    // No decision handed over (or words beside other words): nothing is written.
    expect(releasedParams(src, 'brand', null).get('type')).toBeNull()
    expect(releasedParams(new URLSearchParams({ q: 'iphone cũ' }), 'brand', null, false).get('type')).toBeNull()
  })

  it('an explicit district is never overwritten by the query', () => {
    const src = new URLSearchParams({ district: 'd1', q: 'quận 7' })
    expect(Object.fromEntries(releasedParams(src, 'condition'))).toEqual({ district: 'd1' })
  })

  it('releases every location param together — a place replaces a place', () => {
    const p = releasedParams(new URLSearchParams({ district: 'd1', province: 'Hanoi', ward: 'X', category: 'vehicles' }), 'area')
    expect(Object.fromEntries(p)).toEqual({ category: 'vehicles' })
  })

  it('releases only range_year for the year rail, leaving the other range facets applied', () => {
    const p = releasedParams(new URLSearchParams({ range_year: '2015-2020', range_mileageKm: '0-30000' }), 'year')
    expect(Object.fromEntries(p)).toEqual({ range_mileageKm: '0-30000' })
  })

  it('strips histogram — the landmine: it suppresses the price filter inside the builder', () => {
    // buildFeedFilters skips the price clause when histogram=1. Leaving it in would silently widen
    // every count by the whole price range the user had chosen.
    const p = releasedParams(new URLSearchParams({ histogram: '1', priceMin: '5000', offset: '48', limit: '24', lang: 'ko', sort: 'price-low' }), 'condition')
    expect(Object.fromEntries(p)).toEqual({ priceMin: '5000' })
  })

  it('does not mutate the caller’s params', () => {
    const src = new URLSearchParams({ category: 'vehicles', brand: 'honda' })
    releasedParams(src, 'category')
    expect(Object.fromEntries(src)).toEqual({ category: 'vehicles', brand: 'honda' })
  })
})

describe('conditionBucket — mirrors the NEWISH predicate in buildFeedFilters', () => {
  // like_new (the post form's third word, 2026-11-17) is new-ish only through `includes('new')`.
  it.each([['new', 'new'], ['New', 'new'], ['Like new', 'new'], ['like_new', 'new'], ['Mới', 'new'], ['như mới', 'new']])(
    '%s is new-ish', (input, expected) => expect(conditionBucket(input)).toBe(expected),
  )

  it.each(['used', 'Used', 'Good', 'fair', ''])('%s counts as used (condition set, not new-ish)', (input) => {
    expect(conditionBucket(input)).toBe('used')
  })

  it('leaves an unset condition in NEITHER bucket — the filter requires condition NOT NULL for used', () => {
    expect(conditionBucket(null)).toBeNull()
    expect(conditionBucket(undefined)).toBeNull()
  })
})

describe('districtSlugsFor — mirrors buildDistrictFilter', () => {
  it('a row without a district is placed by its location, at the number boundary', () => {
    expect(districtSlugsFor({ district: null, location: 'Phường 1, Quận 12, TP.HCM' })).toEqual(['d12'])
    expect(districtSlugsFor({ district: null, location: 'Quận 1, TP.HCM' })).toEqual(['d1'])
  })
  it('a Thủ Đức row also counts for the d2 and d9 chips, which search widens to Thủ Đức (owner 2026-11-16)', () => {
    const slugs = districtSlugsFor({ district: 'TP. Thủ Đức', location: '' })
    expect(slugs).toEqual(expect.arrayContaining(['thu-duc', 'd2', 'd9']))
    expect(districtSlugsFor({ district: 'Quận 7', location: '' })).not.toContain('d2')
  })

  it('matches on the district column or the location column', () => {
    expect(districtSlugsFor({ district: 'Bình Thạnh', location: 'x' })).toContain('binh-thanh')
    expect(districtSlugsFor({ district: null, location: 'Phú Mỹ Hưng' })).toContain('d7')
  })

  it('is CASE-SENSITIVE, because Prisma `contains` without a mode compiles to LIKE', () => {
    expect(districtSlugsFor({ district: 'bình thạnh', location: '' })).toEqual([])
  })

  it('no longer counts District 10 as District 1 — the filter is number-bounded now, and this follows it', () => {
    // ⛔ This asserted ['d1', 'd10'] while the filter matched 'Quận 1' as a bare substring (d1 = 2,794
    // rentals for a district holding 1,373). The filter was fixed (src/lib/district-match.ts) and
    // the mirror goes through the same module, so the count still equals the tap.
    expect(districtSlugsFor({ district: 'District 10', location: '' })).toEqual(['d10'])
    expect(districtSlugsFor({ district: 'Quận 12', location: 'Quận 12 (P. Đông Hưng Thuận mới)' })).toEqual(['d12'])
    expect(districtSlugsFor({ district: null, location: 'Phường 5, Quận 1, Hồ Chí Minh' })).toEqual(['d1'])
  })

  /**
   * The feed's second guard (decf5f4a): the canonical `district` column may not name a longer
   * district, even when free-text `location` mentions ours at a boundary. The mirror must follow it
   * or the d1 chip counts a row the d1 tap does not return.
   */
  it('refuses a row whose district column names a longer district, as the feed does', () => {
    expect(districtSlugsFor({ district: 'Quận 12', location: 'Quận 12, gần Quận 1' })).toEqual(['d12'])
    expect(districtSlugsFor({ district: 'Quận 1', location: 'gần Quận 12' })).toContain('d1')
  })

  it('never emits the "all" slug — that is the released state, not an option', () => {
    expect(districtSlugsFor({ district: 'Toàn bộ HCMC', location: '' })).toEqual([])
  })
})

describe('matchesProvince', () => {
  it('matches city or location, case-sensitively', () => {
    expect(matchesProvince({ city: 'Ho Chi Minh City', location: 'x' }, 'Ho Chi Minh City')).toBe(true)
    expect(matchesProvince({ city: 'x', location: 'Hanoi, Ba Dinh' }, 'Hanoi')).toBe(true)
    expect(matchesProvince({ city: 'hanoi', location: '' }, 'Hanoi')).toBe(false)
  })
})

describe('yearBands', () => {
  it('emits keys that are valid range_year params, newest first', () => {
    expect(yearBands(new Date('2026-08-11T00:00:00Z')).map((b) => b.key)).toEqual(['2022-2027', '2017-2021', '2012-2016', '1990-2011'])
  })

  it('never reaches below the year facet’s own slider domain', () => {
    for (const b of yearBands(new Date('2026-01-01T00:00:00Z'))) expect(b.min).toBeGreaterThanOrEqual(YEAR_BAND_MIN)
  })

  it('agrees with the taxonomy’s declared year range — the drift this constant can suffer', () => {
    const facet = rangeFacetsFor('vehicles').find((f) => f.range.column === 'year')
    expect(facet?.range.min).toBe(YEAR_BAND_MIN)
  })
})

describe('defaultDimensions', () => {
  it('counts the category, condition, type, area and Good-price rails with no category chosen', () => {
    expect(defaultDimensions(new URLSearchParams())).toEqual(['category', 'condition', 'type', 'area', 'deal'])
  })

  it('adds the Filter-panel rail only where the view offers attribute or range facets', () => {
    expect(defaultDimensions(new URLSearchParams())).not.toContain('attr')
    expect(defaultDimensions(new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental' }))).toContain('attr')
    // `priorityCategory` stands in for `category` (a brand pick sends it instead).
    expect(defaultDimensions(new URLSearchParams({ priorityCategory: 'electronics', brand: 'apple' }))).toContain('attr')
  })

  it('adds brand + year inside a brand category with a year facet, and model only once a brand is picked', () => {
    expect(defaultDimensions(new URLSearchParams({ category: 'vehicles' }))).toContain('brand')
    expect(defaultDimensions(new URLSearchParams({ category: 'vehicles' }))).toContain('year')
    expect(defaultDimensions(new URLSearchParams({ category: 'vehicles' }))).not.toContain('model')
    expect(defaultDimensions(new URLSearchParams({ category: 'vehicles', brand: 'honda' }))).toContain('model')
  })

  it('offers no brand rail where the catalogue has no brands', () => {
    expect(defaultDimensions(new URLSearchParams({ category: 'services' }))).not.toContain('brand')
  })

  it('leaves subcategory to the feed route, which already has that groupBy', () => {
    expect(defaultDimensions(new URLSearchParams({ category: 'vehicles' }))).not.toContain('subcategory')
  })
})

describe('computeFacetCounts', () => {
  const run = (query: Record<string, string>, dimensions?: string[]) =>
    computeFacetCounts({
      searchParams: new URLSearchParams(query),
      buildFilters,
      dimensions: dimensions as Parameters<typeof computeFacetCounts>[0]['dimensions'],
      now: new Date('2026-08-11T00:00:00Z'),
    })

  it('counts each dimension with the OTHERS applied and its own released', async () => {
    await run({ category: 'vehicles', brand: 'honda', condition: 'used', district: 'd1' }, ORDER)
    // The brand base still carries condition + district, and no longer carries brand.
    expect(paramsFor('brand')).toEqual({ category: 'vehicles', condition: 'used', district: 'd1' })
    // The condition base still carries brand.
    expect(paramsFor('condition')).toEqual({ category: 'vehicles', brand: 'honda', district: 'd1' })
  })

  it('wraps EVERY read in the marketplace scope, even though the builder never added it', async () => {
    // The builder fake deliberately never adds the desk exclusion, so this proves the module's own
    // guard rather than one inherited from the feed. An unscoped count puts the visa desk's e-Visa
    // SKUs into a chip total on the licensed sàn TMĐT.
    await run({ category: 'vehicles' }, ['category', 'condition', 'type', 'area'])
    expect(h.calls).toHaveLength(4)
    for (const c of h.calls) {
      expect((c.where as { AND: Prisma.ListingWhereInput[] }).AND[1]).toEqual({ sellerId: { notIn: ['desk-1'] } })
    }
  })

  it('adds no scope operand on the services edition, where the desk is allowed', async () => {
    h.scope = {}
    await run({}, ['condition'])
    expect(JSON.stringify(h.calls[0]!.where)).not.toContain('sellerId')
  })

  it('counts every rail but the type one inside the sale scope when the query was only condition words', async () => {
    await computeFacetCounts({
      searchParams: new URLSearchParams({ category: 'vehicles', q: 'second hand' }),
      buildFilters,
      saleScopeFromWords: true,
      dimensions: ORDER as Parameters<typeof computeFacetCounts>[0]['dimensions'],
      now: new Date('2026-08-11T00:00:00Z'),
    })
    expect(paramsFor('brand')).toEqual({ category: 'vehicles', type: 'sell' })
    expect(paramsFor('condition')).toEqual({ category: 'vehicles', type: 'sell' })
    expect(paramsFor('area')).toEqual({ category: 'vehicles', type: 'sell' })
    expect(paramsFor('type')).toEqual({ category: 'vehicles' })
  })

  it('drops the free-text clause from every base', async () => {
    await run({ q: 'honda', category: 'vehicles' }, ['condition'])
    expect(baseOf(h.calls[0]!.where)).not.toContainEqual({ searchText: { contains: 'honda' } })
    expect(baseOf(h.calls[0]!.where)).toContainEqual({ category: 'vehicles' })
  })

  it('strips a text clause even if a builder produces one from something other than ?q=', async () => {
    // The belt-and-braces half: deleting `q` is what keeps the memo key small, but the module also
    // drops whatever the builder reports as its text filter, so a future keyword param cannot
    // quietly re-enter the counts.
    const text = { searchText: { contains: 'sneaky' } }
    await computeFacetCounts({
      searchParams: new URLSearchParams({ category: 'vehicles' }),
      buildFilters: async () => ({ andFilters: [{ status: 'active' }, text], pgTextFilter: text }),
      dimensions: ['condition'],
    })
    expect(baseOf(h.calls[0]!.where)).toEqual([{ status: 'active' }])
  })

  it('does not let the search box split the memo — every keystroke would be a fresh 6 aggregates', async () => {
    // Instant search debounces at 150ms, so typing "macbook" fires several distinct `q` values
    // whose count payloads are byte-identical (the counts ignore `q`). If `q` reached the cache
    // key, each one would miss the memo and pay for the whole fan-out.
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const a = await run({ category: 'vehicles', q: 'mac' }, ['condition'])
    const b = await run({ category: 'vehicles', q: 'macbook' }, ['condition'])
    const c = await run({ category: 'vehicles' }, ['condition'])
    expect(h.calls).toHaveLength(1)
    expect(b).toEqual(a)
    expect(c).toEqual(a)
  })

  it('coalesces concurrent requests asking the identical question into one fan-out', async () => {
    // The window a results cache cannot cover: nothing is cached until the first one finishes, so
    // without single-flight N simultaneous first-page requests each run their own six aggregates.
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const [a, b, c] = await Promise.all([
      run({ category: 'vehicles' }, ['condition']),
      run({ category: 'vehicles' }, ['condition']),
      run({ category: 'vehicles' }, ['condition']),
    ])
    expect(h.calls).toHaveLength(1)
    expect(b).toBe(a) // the same frozen object, not three copies
    expect(c).toBe(a)
  })

  it('sheds counts rather than the feed when too many DIFFERENT questions are in flight', async () => {
    // `?priceMin=1,2,3…` are params the feed HONOURS, so each is a real miss the memo cannot
    // absorb. Past the ceiling this returns {} — chips lose their numbers, the pool keeps its
    // connections for the rows the user actually came for.
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const results = await Promise.all(
      [1, 2, 3, 4, 5, 6, 7, 8].map((n) => run({ category: 'vehicles', priceMin: String(n) }, ['condition'])),
    )
    expect(h.calls.length).toBeLessThanOrEqual(4)
    expect(results.filter((r) => r.condition).length).toBeLessThanOrEqual(4)
    expect(results.filter((r) => !r.condition).length).toBeGreaterThan(0) // the shed ones
  })

  it('hands out a frozen payload, so one consumer cannot rewrite the cached answer for everyone', async () => {
    // A memo hit returns the SAME object, nested records and all. Without the freeze, a caller
    // tidying its own rail would silently rewrite what every other request gets for 60s.
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const first = await run({ category: 'vehicles' }, ['condition'])
    expect(() => { (first.condition!.values as Record<string, number>).used = 999 }).toThrow(TypeError)
    const second = await run({ category: 'vehicles' }, ['condition'])
    expect(second.condition!.values.used).toBe(4)
  })

  it('cannot have its memo busted by a param the feed does not filter on', async () => {
    // The key is the `where` clauses, not the query string, so `?nocache=…` / `?utm_source=…` /
    // any unknown key produces the identical predicates and therefore the identical key. Keying on
    // the query string would make a six-aggregate cache miss available to anyone with a URL bar.
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    await run({ category: 'vehicles' }, ['condition'])
    await run({ category: 'vehicles', nocache: '1' }, ['condition'])
    await run({ category: 'vehicles', utm_source: 'fb', ref: 'x' }, ['condition'])
    expect(h.calls).toHaveLength(1)
  })

  it('still splits the memo on the selected brand, which shapes the model rail but no base', async () => {
    // brand is RELEASED from every base, so two brands in one category share their predicates —
    // and would share a cache entry, and the second would be served the first one's model rail.
    h.groups['brandSlug+model'] = [
      { brandSlug: 'honda', model: 'Wave', _count: { _all: 2 } },
      { brandSlug: 'yamaha', model: 'Sirius', _count: { _all: 4 } },
    ]
    const honda = await run({ category: 'vehicles', brand: 'honda' }, ['brand', 'model'])
    const yamaha = await run({ category: 'vehicles', brand: 'yamaha' }, ['brand', 'model'])
    expect(honda.model).toEqual({ all: 2, values: { Wave: 2 } })
    expect(yamaha.model).toEqual({ all: 4, values: { Sirius: 4 } })
  })

  it('reports the category rail with an honest zero for an empty category', async () => {
    h.groups.categoryId = [
      { categoryId: 'c-veh', _count: { _all: 5 } },
      { categoryId: 'c-ele', _count: { _all: 3 } },
    ]
    const out = await run({ category: 'vehicles' }, ['category'])
    // Seeded from the TAXONOMY, so every real category is a chip whether or not it holds stock…
    expect(out.category!.all).toBe(8)
    expect(Object.keys(out.category!.values).sort()).toEqual(Object.keys(CATEGORY_BY_SLUG).sort())
    expect(out.category!.values.vehicles).toBe(5)
    expect(out.category!.values.electronics).toBe(3)
    expect(out.category!.values.pets).toBe(0)
  })

  it('never invents a chip for a category that exists only in the database', async () => {
    // …and a row the taxonomy has never heard of gets its real count reported without being seeded
    // as an option. The seed is the canonical, edition-reviewed list; the database is not.
    h.groups.categoryId = [{ categoryId: 'c-ghost', _count: { _all: 4 } }]
    const out = await run({}, ['category'])
    expect(out.category!.all).toBe(4)
    expect(out.category!.values['ghost-category']).toBe(4) // counted, because the rows are real
    expect(out.category!.values.pets).toBe(0)
  })

  it('serves brand AND model from one groupBy, with model narrowed to the chosen brand', async () => {
    h.groups['brandSlug+model'] = [
      { brandSlug: 'honda', model: 'Wave', _count: { _all: 2 } },
      { brandSlug: 'honda', model: null, _count: { _all: 1 } },
      { brandSlug: 'yamaha', model: 'Sirius', _count: { _all: 4 } },
      { brandSlug: null, model: null, _count: { _all: 3 } },
    ]
    const out = await run({ category: 'vehicles', brand: 'honda' }, ['brand', 'model'])
    expect(h.calls).toHaveLength(1)
    // brand.all is what clearing the brand chip returns — including the 3 rows with no brand.
    expect(out.brand).toEqual({ all: 10, values: { honda: 3, yamaha: 4 } })
    // model.all is what clearing the MODEL chip returns while Honda stays selected.
    expect(out.model).toEqual({ all: 3, values: { Wave: 2 } })
  })

  it('omits the model rail until a brand is chosen', async () => {
    h.groups['brandSlug+model'] = [{ brandSlug: 'honda', model: 'Wave', _count: { _all: 2 } }]
    const out = await run({ category: 'vehicles' }, ['brand', 'model'])
    expect(out.brand).toBeDefined()
    expect(out.model).toBeUndefined()
  })

  it('buckets raw condition strings the way the filter does, and keeps unset rows in `all` only', async () => {
    h.groups.condition = [
      { condition: null, _count: { _all: 5 } },
      { condition: 'Like New', _count: { _all: 2 } },
      { condition: 'Mới', _count: { _all: 1 } },
      { condition: 'used', _count: { _all: 4 } },
      { condition: '', _count: { _all: 1 } },
    ]
    const out = await run({}, ['condition'])
    expect(out.condition).toEqual({ all: 13, values: { new: 3, used: 5 } })
  })

  it('seeds the intent rail so an intent with no inventory still shows an honest 0', async () => {
    h.groups.listingType = [{ listingType: 'sell', _count: { _all: 7 } }]
    const out = await run({}, ['type'])
    expect(out.type!.all).toBe(7)
    expect(out.type!.values.sell).toBe(7)
    expect(out.type!.values.rent).toBe(0)
  })

  it('narrows the intent SEED to the category’s own types', async () => {
    h.groups.listingType = [{ listingType: 'sell', _count: { _all: 7 } }]
    const out = await run({ category: 'vehicles' }, ['type'])
    // ⚠️ ASSERTED AGAINST typesFor, NOT A HARDCODED LIST. This used to read `toEqual(['sell'])`,
    // which pinned the CONTENTS of Vehicles rather than the behaviour under test — so adding the
    // Wanted and Wholesale intents in 2026-08 failed it for the one reason it was never about.
    // Derived, it still fails the moment the seed stops following the category.
    expect(Object.keys(out.type!.values).sort()).toEqual([...typesFor('vehicles')].sort())
    // ⛔ AND THE INVARIANT THE OLD ASSERTION WAS REALLY PROTECTING, now stated outright: Vehicles
    // is BUY-SELL-ONLY since rentals became its own category, so `rent` must never be seeded here.
    expect(Object.keys(out.type!.values)).not.toContain('rent')
  })

  it('still reports a stray intent the category no longer offers, rather than hiding the rows', async () => {
    // A legacy `rent` row left in Vehicles. Suppressing it would hide real inventory from a count
    // whose whole job is to be true, so it is reported — which is exactly why the rail must be
    // rendered from typesFor(category) and not from Object.keys(values). Pinned here because the
    // previous version of this test asserted the opposite by accident, on a mock with no such row.
    h.groups.listingType = [
      { listingType: 'sell', _count: { _all: 7 } },
      { listingType: 'rent', _count: { _all: 2 } },
    ]
    const out = await run({ category: 'vehicles' }, ['type'])
    expect(out.type!.all).toBe(9)
    // The stray row is REPORTED, which is the whole point — asserted on the two keys that carry
    // the claim rather than on the whole object, so a new seeded intent (which lands at 0) cannot
    // fail a test about legacy rows.
    expect(out.type!.values.sell).toBe(7)
    expect(out.type!.values.rent).toBe(2)
  })

  it('buckets years into the chips and leaves year-less rows out of every band', async () => {
    h.groups.year = [
      { year: null, _count: { _all: 6 } },
      { year: 2026, _count: { _all: 2 } },
      { year: 2015, _count: { _all: 3 } },
    ]
    const out = await run({ category: 'vehicles' }, ['year'])
    expect(out.year!.all).toBe(11) // clearing the year chip returns the year-less rows too
    expect(out.year!.values['2022-2027']).toBe(2)
    expect(out.year!.values['2012-2016']).toBe(3)
    expect(out.year!.values['2017-2021']).toBe(0)
  })

  it('counts districts across the district AND location columns from one groupBy', async () => {
    h.groups['district+location+city'] = [
      { district: 'Bình Thạnh', location: 'Bình Thạnh', city: 'Hồ Chí Minh', _count: { _all: 4 } },
      { district: null, location: 'Phú Mỹ Hưng', city: 'Ho Chi Minh City', _count: { _all: 2 } },
      { district: 'An Khánh', location: 'An Khánh', city: 'Hồ Chí Minh', _count: { _all: 9 } },
    ]
    const out = await run({}, ['area'])
    expect(out.area!.all).toBe(15) // every row, matched or not — that is what clearing the rail returns
    expect(out.area!.values['binh-thanh']).toBe(4)
    expect(out.area!.values.d7).toBe(2)
    expect(out.area!.values.d1).toBe(0)
  })

  it('counts only the province values the caller renders, since /api/geo owns that list', async () => {
    h.groups['district+location+city'] = [
      { district: null, location: 'x', city: 'Ho Chi Minh City', _count: { _all: 3 } },
      { district: null, location: 'x', city: 'Hanoi', _count: { _all: 2 } },
    ]
    const withOut = await run({}, ['area'])
    expect(withOut.province).toBeUndefined()
    const out = await computeFacetCounts({
      searchParams: new URLSearchParams(),
      buildFilters,
      dimensions: ['area'],
      provinceValues: ['Ho Chi Minh City', 'Hanoi', 'Da Nang'],
    })
    expect(out.province).toEqual({ all: 5, values: { 'Ho Chi Minh City': 3, Hanoi: 2, 'Da Nang': 0 } })
  })

  it('runs ONE aggregate per shared base, not one per rail', async () => {
    await run({ category: 'vehicles', brand: 'honda' }, ['category', 'brand', 'model', 'condition', 'type', 'year', 'area'])
    // seven rails, six queries: brand+model share a base, and the area rail answers district and
    // province from the same grouping.
    expect(h.calls).toHaveLength(6)
    expect(h.calls.map((c) => c.by.join('+'))).toEqual([
      'categoryId', 'brandSlug+model', 'condition', 'listingType', 'year', 'district+location+city',
    ])
  })

  it('serves an identical repeat question from the memo without touching the database', async () => {
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const first = await run({ category: 'vehicles' }, ['condition'])
    const before = h.calls.length
    const second = await run({ category: 'vehicles' }, ['condition'])
    expect(h.calls).toHaveLength(before)
    expect(second).toEqual(first)
  })

  it('keys the memo on the filters, so a different chip set is a different answer', async () => {
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    await run({ category: 'vehicles' }, ['condition'])
    await run({ category: 'electronics' }, ['condition'])
    expect(h.calls).toHaveLength(2)
  })

  it('reads the category id→slug map once and reuses it', async () => {
    h.groups.categoryId = [{ categoryId: 'c-veh', _count: { _all: 1 } }]
    await run({ category: 'vehicles' }, ['category'])
    await run({ category: 'electronics' }, ['category'])
    expect(h.categoryCalls).toBe(1)
  })

  it('fails SOFT on a database error — the feed must not 500 over a chip label', async () => {
    h.throwOn = 'condition'
    await expect(run({}, ['condition'])).resolves.toEqual({})
  })

  it('does not cache a failure', async () => {
    h.throwOn = 'condition'
    await run({}, ['condition'])
    h.throwOn = null
    h.groups.condition = [{ condition: 'used', _count: { _all: 4 } }]
    const out = await run({}, ['condition'])
    expect(out.condition!.all).toBe(4)
  })

  it('still fails LOUD when the visa/trip desk cannot be resolved', async () => {
    // The one error that must not be swallowed: it means the exclusion could not be applied, and a
    // silently unfiltered marketplace is a licensing breach nobody notices.
    const boom = new (DeskResolutionError as new (m: string) => Error)('no desk seller could be resolved')
    await expect(
      computeFacetCounts({
        searchParams: new URLSearchParams(),
        buildFilters: async () => { throw boom },
        dimensions: ['condition'],
      }),
    ).rejects.toBe(boom)
  })
})

/**
 * The Filter panel's rails (2026-09-25). Same property as everything above — the number on a chip is
 * what its tap returns — for the attribute chips, which the feed filters with `contains` needles
 * (src/lib/attr-match.ts) and this module classifies in memory over one groupBy.
 */
describe('attribute, range and Good-price rails', () => {
  const run = (query: Record<string, string>, dimensions: string[]) =>
    computeFacetCounts({
      searchParams: new URLSearchParams(query),
      buildFilters,
      dimensions: dimensions as Parameters<typeof computeFacetCounts>[0]['dimensions'],
    })
  const bucket = (attributes: string | null, n: number, areaM2 = 0, facetTokens: string | null = null) =>
    ({ attributes, facetTokens, _count: { _all: n, areaM2 } })

  it('releases EVERY attr_* from one base and keeps range_* in it', () => {
    const p = releasedParams(new URLSearchParams({ category: 'rentals', attr_bedrooms: '2', attr_furnishing: 'fully', range_areaM2: '50-' }), 'attr')
    expect(Object.fromEntries(p)).toEqual({ category: 'rentals', range_areaM2: '50-' })
  })

  it('counts each facet with the OTHER attribute filters applied and its own released', async () => {
    h.groups['attributes+facetTokens'] = [
      bucket('{"bedrooms":"2","furnishing":"fully"}', 10, 10),
      bucket('{"bedrooms":"2","furnishing":"partly"}', 4, 4),
      bucket('{"bedrooms":"3","furnishing":"fully"}', 3, 2),
      bucket('{"bedrooms":"6"}', 2, 2),
      bucket(null, 7, 5),
    ]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental', attr_bedrooms: '2', attr_furnishing: 'fully' }, ['attr'])
    // The groupBy ran over a base with NO attr_* at all.
    expect(h.calls.map((c) => c.by.join('+'))).toEqual(['attributes+facetTokens+listingType+priceUnit'])
    expect(JSON.stringify(h.calls[0].where)).not.toContain('attr_')
    // Bedrooms rail: furnishing=fully applied, bedrooms released → the 10 + 3 rows.
    expect(out.attr!.bedrooms).toEqual({ all: 13, values: { 0: 0, 1: 0, 2: 10, 3: 3, 4: 0, 5: 0, 6: 0 } })
    // Furnishing rail: bedrooms=2 applied → 10 fully, 4 partly.
    expect(out.attr!.furnishing).toEqual({ all: 14, values: { premium: 0, fully: 10, partly: 4 } })
    // Range presence: EVERY attr filter applied — only the 10-row bucket survives.
    expect(out.rangePresent).toEqual({ areaM2: 10 })
    expect(out.attrScope).toBe('rentals/apartment-rental')
  })

  it('counts the Posted rail with its own released base, one count per window, inside the other filters', async () => {
    h.counts = []
    h.countAnswers = [40, 3, 9, 21] // total, then 1d / 3d / 7d
    h.groups['attributes+facetTokens'] = [bucket('{"bedrooms":"2"}', 21)]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental', attr_posted: '7d', attr_bedrooms: '2' }, ['attr'])
    expect(out.attr!.posted).toEqual({ all: 40, values: { '1d': 3, '3d': 9, '7d': 21 } })
    expect(h.counts).toHaveLength(4)
    const total = JSON.stringify(h.counts[0])
    // Its own filter is released from its base; the bedrooms filter is not. (The test's buildFilters
    // echoes params, so a base shows the PARAM; the windows add the real postedAt clause on top.)
    expect(total).not.toContain('attr_posted')
    expect(total).toContain('attr_bedrooms')
    // Each window narrows that same base by postedAt.
    for (const w of h.counts.slice(1)) expect(JSON.stringify(w)).toContain('postedAt')
    // The attribute rails' base keeps the chosen window, so every other chip counts inside it.
    const attrCall = h.calls.find((c) => c.by.join('+').startsWith('attributes+facetTokens'))
    expect(JSON.stringify(attrCall!.where)).toContain('attr_posted')
  })

  it('measures every base and every window from ONE reference instant — the one the route passes', async () => {
    h.counts = []
    const instants: (Date | undefined)[] = []
    const now = new Date('2026-10-02T07:39:59.900Z') // 100 ms before a 5-minute step
    await computeFacetCounts({
      searchParams: new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental', attr_posted: '1d' }),
      buildFilters: async (p, o) => { instants.push(o?.now); return buildFilters(p) },
      dimensions: ['attr'],
      now,
    })
    expect(instants.length).toBeGreaterThan(0)
    for (const t of instants) expect(t).toBe(now)
    // The 1d window is measured back from that instant's step (07:40), not from the wall clock.
    expect(JSON.stringify(h.counts[1])).toContain('2026-10-01T07:40:00.000Z')
  })

  it('asks no Posted counts on vehicle hire, where the filter is not offered', async () => {
    h.counts = []
    await run({ category: 'rentals', subcategory: 'car-rental' }, ['attr'])
    expect(h.counts).toHaveLength(0)
  })

  it('counts the open-ended top bucket as ≥6, the way the filter does', async () => {
    h.groups['attributes+facetTokens'] = [bucket('{"bedrooms":"6"}', 2), bucket('{"bedrooms":"9"}', 1), bucket('{"bedrooms":"5"}', 4)]
    const out = await run({ category: 'rentals', subcategory: 'house-rental' }, ['attr'])
    expect(out.attr!.bedrooms.values['6']).toBe(3)
    expect(out.attr!.bedrooms.values['5']).toBe(4)
  })

  it('matches multi-valued facetTokens like the feed does', async () => {
    h.groups['attributes+facetTokens'] = [bucket(null, 5, 0, '|size:m|size:l|'), bucket(null, 2, 0, '|size:m-l|')]
    const out = await run({ category: 'sports', subcategory: 'sportswear' }, ['attr'])
    expect(out.attr!.size.values.m).toBe(5)
    expect(out.attr!.size.values.l).toBe(5)
  })

  /**
   * ⛔ "CAN TEACH IN" AND "IN VIETNAM NOW" (teacher onboarding redesign, owner, 2026-10-08): the number on every one of the
   * 65 places is what its tap returns — with the other filter applied. Four teachers' REAL tokens (the save path's own
   * builders), each standing for a few rows; the expected count is the feed's own predicate (attrWhere's `contains`
   * needles) summed over the rows that pass the other filter too.
   */
  it('teachers: every "Can teach in" count equals what the feed returns for that tap, the "In Vietnam now" filter applied', async () => {
    const CAT = { name: 'Teachers', nameVi: 'Giáo viên' }
    const BASE = { subjects: ['general-english'], ageGroups: ['adults'], experienceBand: '3-5-years', fullName: 'T', nationality: 'GB', englishLevel: 'native', headline: 'Experienced teacher', teachAreasConfirmed: true }
    const tokensOf = (a: Record<string, unknown>) => teacherListingProjection(normalizeForSave(normalizeTeacherInput({ ...BASE, ...a })), CAT).facetTokens
    const people = [
      { n: 3, facetTokens: tokensOf({ livesIn: 'city', currentCity: 'ho-chi-minh-city', currentDistrictKey: 'd7', jobTypes: ['private'], teachAreas: ['d7', 'd4'] }) },
      { n: 2, facetTokens: tokensOf({ livesIn: 'elsewhere', currentProvince: '52', jobTypes: ['parttime'], relocate: 'no', teachAreas: ['online', 'p-52'] }) },
      { n: 4, facetTokens: tokensOf({ livesIn: 'abroad', jobTypes: ['private'], relocate: 'online-only', teachAreas: ['online'] }) },
      { n: 1, facetTokens: tokensOf({ livesIn: 'city', currentCity: 'ha-noi', jobTypes: ['fulltime'], relocate: 'anywhere', teachAreas: ['ha-noi', 'anywhere'] }) },
    ]
    h.groups['attributes+facetTokens'] = people.map((p) => bucket(null, p.n, 0, p.facetTokens))
    const feedFinds = (key: string, value: string, row: { facetTokens: string | null }) =>
      ((attrWhere(key, value) as { OR: { facetTokens?: { contains: string } }[] }).OR).some((c) => !!c.facetTokens && (row.facetTokens ?? '').includes(c.facetTokens.contains))
    const out = await run({ category: 'teachers', attr_inVietnam: 'yes' }, ['attr'])
    const inVietnam = people.filter((p) => feedFinds('inVietnam', 'yes', p))
    expect(inVietnam.map((p) => p.n)).toEqual([3, 2, 1]) // the teacher abroad is the one left out
    const workIn = CATEGORY_BY_SLUG.teachers!.facets.find((f) => f.key === 'workIn')!.options.map((o) => o.value)
    expect(out.attr!.workIn.all).toBe(6)
    for (const v of workIn) {
      expect(out.attr!.workIn.values[v], `attr_workIn=${v}`).toBe(inVietnam.filter((p) => feedFinds('workIn', v, p)).reduce((s, p) => s + p.n, 0))
    }
    // Spot checks the sums above stand for: HCMC finds D7 + "anywhere"; Online finds Gia Lai only (the teacher abroad is
    // filtered out by "In Vietnam now"); a Gia Lai search finds Gia Lai + "anywhere".
    expect(out.attr!.workIn.values['ho-chi-minh-city']).toBe(4)
    expect(out.attr!.workIn.values.online).toBe(2)
    expect(out.attr!.workIn.values['p-52']).toBe(3)
    // …and the "In Vietnam now" rail itself, with its own filter released: 6 of all 10.
    expect(out.attr!.inVietnam).toEqual({ all: 10, values: { yes: 6 } })
  })

  it('splits the memo on the active attribute filters, which no base carries', async () => {
    h.groups['attributes+facetTokens'] = [bucket('{"bedrooms":"2"}', 1)]
    await run({ category: 'rentals', subcategory: 'apartment-rental', attr_bedrooms: '2' }, ['attr'])
    await run({ category: 'rentals', subcategory: 'apartment-rental', attr_bedrooms: '3' }, ['attr'])
    expect(h.calls).toHaveLength(2)
  })

  it('answers the intent menu AND Good price from ONE groupBy while neither is set', async () => {
    h.groups['listingType+marketPosition'] = [
      { listingType: 'sell', marketPosition: 'low', _count: { _all: 2 } },
      { listingType: 'sell', marketPosition: null, _count: { _all: 5 } },
      { listingType: 'free', marketPosition: null, _count: { _all: 1 } },
    ]
    const out = await run({ category: 'electronics' }, ['type', 'deal'])
    expect(h.calls.map((c) => c.by.join('+'))).toEqual(['listingType+marketPosition'])
    expect(out.type!.values.sell).toBe(7)
    expect(out.type!.all).toBe(8)
    expect(out.deal).toEqual({ all: 8, values: { good: 2 } })
    // With `deal` set the two bases differ, so each rail gets its own query again.
    h.calls = []
    await run({ category: 'electronics', deal: 'good' }, ['type', 'deal'])
    expect(h.calls.map((c) => c.by.join('+')).sort()).toEqual(['listingType', 'marketPosition'])
  })

  it('counts Good price from marketPosition with deal released', async () => {
    h.groups.marketPosition = [
      { marketPosition: 'low', _count: { _all: 3 } },
      { marketPosition: 'fair', _count: { _all: 5 } },
      { marketPosition: null, _count: { _all: 9 } },
    ]
    const out = await run({ category: 'electronics', deal: 'good' }, ['deal'])
    expect(out.deal).toEqual({ all: 17, values: { good: 3 } })
    expect(JSON.stringify(h.calls[0].where)).not.toContain('deal')
  })
})

describe('model chips under a soft (priorityCategory) brand search', () => {
  it('counts each model inside the category its tap sets, and keeps the brand rail and "All" soft', async () => {
    h.groups['brandSlug+model+categoryId'] = [
      { brandSlug: 'apple', model: 'MacBook Pro', categoryId: 'c-ele', _count: { _all: 52 } },
      { brandSlug: 'apple', model: 'MacBook Pro', categoryId: 'c-fas', _count: { _all: 11 } },
      { brandSlug: 'apple', model: 'AirTag', categoryId: 'c-fas', _count: { _all: 3 } },
      { brandSlug: 'samsung', model: 'S26', categoryId: 'c-ele', _count: { _all: 9 } },
    ]
    const out = await computeFacetCounts({
      searchParams: new URLSearchParams({ brand: 'apple', priorityCategory: 'electronics' }),
      buildFilters,
      dimensions: ['brand', 'model'],
    })
    expect(h.calls.map((c) => c.by.join('+'))).toEqual(['brandSlug+model+categoryId'])
    // The model tap sets category=electronics: 52, not 63; AirTag lives only in fashion → 0.
    expect(out.model!.values).toEqual({ 'MacBook Pro': 52 })
    // "All" models and the brand tiles tap with the soft scope, so they count every category.
    expect(out.model!.all).toBe(66)
    expect(out.brand!.values).toEqual({ apple: 66, samsung: 9 })
  })

  it('keeps the two-column grouping when the category is hard', async () => {
    h.groups['brandSlug+model'] = [{ brandSlug: 'apple', model: 'MacBook Pro', _count: { _all: 52 } }]
    await computeFacetCounts({ searchParams: new URLSearchParams({ brand: 'apple', category: 'electronics' }), buildFilters, dimensions: ['brand', 'model'] })
    expect(h.calls.map((c) => c.by.join('+'))).toEqual(['brandSlug+model'])
  })
})

describe('subcategoryDropPlan — what each sibling tap drops', () => {
  it('is null while no subcategory-scoped filter is active', () => {
    expect(subcategoryDropPlan(new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental' }), 'rentals')).toBeNull()
  })

  it('is null for a slug that only names an object’s built-in key', () => {
    expect(subcategoryDropPlan(new URLSearchParams({ category: 'constructor', attr_bedrooms: '2' }), 'constructor')).toBeNull()
  })

  it('drops bedrooms for Office and All, keeps it for House and Room', () => {
    const plan = subcategoryDropPlan(new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental', attr_bedrooms: '2' }), 'rentals')!
    expect(plan.get('office-rental')).toEqual(['attr_bedrooms'])
    expect(plan.get('')).toEqual(['attr_bedrooms'])
    expect(plan.get('house-rental')).toEqual([])
    expect(plan.get('room-rental')).toEqual([])
  })

  it('treats a range facet by its column', () => {
    const plan = subcategoryDropPlan(new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental', range_areaM2: '50-' }), 'rentals')!
    expect(plan.get('car-rental')).toEqual(['range_areaM2'])
    expect(plan.get('office-rental')).toEqual([])
  })

  it('never drops a param that is not one of the category’s facets — the feed still applies it', () => {
    expect(subcategoryDropPlan(new URLSearchParams({ category: 'rentals', attr_nonsense: 'x' }), 'rentals')).toBeNull()
  })
})

/**
 * GoPlus partnership (2026-10-19): the amenities rail is MULTI-SELECT (src/lib/multi-facet.ts) and "Has video" reads the
 * `video` COLUMN (src/lib/video-filter.ts). Same property as every rail above: an UNPICKED chip's number is what its tap
 * returns; a PICKED chip reads the current result, exactly as a selected single-select chip does (its tap takes it back
 * out, and no rail on this site prints what releasing a pick would give).
 */
describe('the Rental period rail reads the price unit too (2026-12-14)', () => {
  it('counts a flat priced per month as Monthly whether or not its poster ticked it, and never a job', async () => {
    const unit = (listingType: string, priceUnit: string, n: number, attributes: string | null = null) => ({ attributes, facetTokens: null, listingType, priceUnit, _count: { _all: n } })
    h.groups['attributes+facetTokens'] = [unit('rent', 'VND/month', 5207), unit('rent', 'VND/month', 4, '{"rentalPeriod":"monthly"}'), unit('rent', 'VND/day', 3), unit('wanted', 'VND', 2)]
    const out = await computeFacetCounts({ searchParams: new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental' }), buildFilters, dimensions: ['attr'] })
    expect(out.attr!.rentalPeriod.values.monthly).toBe(5211)
    expect(out.attr!.rentalPeriod.values.daily).toBe(3)
    expect(out.attr!.rentalPeriod.values.weekly).toBe(3)
    expect(out.attr!.rentalPeriod.all).toBe(5216)
  })
})

describe('amenities (multi-select) and Has-video rails', () => {
  const run = (query: Record<string, string>) =>
    computeFacetCounts({ searchParams: new URLSearchParams(query), buildFilters, dimensions: ['attr'] })
  /** A bucket of `n` rows sharing these amenity tokens, `video` of which carry a clip. */
  const room = (amenities: string[], n: number, video = 0) =>
    ({ attributes: null, facetTokens: amenities.length ? `|${amenities.map((a) => `amenities:${a}`).join('|')}|` : null, _count: { _all: n, areaM2: 0, video } })

  it('counts an amenity as the tap would leave it: the current picks PLUS that one, AND-ed', async () => {
    h.groups['attributes+facetTokens'] = [
      room(['no-landlord', 'car-alley', 'aircon'], 3),
      room(['no-landlord', 'aircon'], 5),
      room(['car-alley'], 4),
      room(['aircon'], 10),
    ]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental', attr_amenities: 'no-landlord' })
    const a = out.attr!.amenities
    // `all` is the current result (no-landlord applied): 3 + 5.
    expect(a.all).toBe(8)
    // The picked option reads the current result; adding car-alley leaves 3; adding aircon leaves 8 (a no-op).
    expect(a.values['no-landlord']).toBe(8)
    expect(a.values['car-alley']).toBe(3)
    expect(a.values.aircon).toBe(8)
    expect(a.values.pets).toBe(0)
  })

  it('with nothing picked it is the plain rule: every option over the released total', async () => {
    h.groups['attributes+facetTokens'] = [room(['no-landlord', 'car-alley'], 3), room(['car-alley'], 4), room([], 6)]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental' })
    expect(out.attr!.amenities.all).toBe(13)
    expect(out.attr!.amenities.values['no-landlord']).toBe(3)
    expect(out.attr!.amenities.values['car-alley']).toBe(7)
  })

  it('applies the whole list to every OTHER rail, and agrees with the feed predicate row for row', async () => {
    h.groups['attributes+facetTokens'] = [
      { attributes: '{"bedrooms":"1"}', facetTokens: '|amenities:no-landlord|amenities:car-alley|', _count: { _all: 2, areaM2: 0, video: 0 } },
      { attributes: '{"bedrooms":"1"}', facetTokens: '|amenities:no-landlord|', _count: { _all: 6, areaM2: 0, video: 0 } },
      { attributes: '{"bedrooms":"2"}', facetTokens: '|amenities:car-alley|', _count: { _all: 9, areaM2: 0, video: 0 } },
    ]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental', attr_amenities: 'car-alley,no-landlord' })
    // Only the 2-row bucket carries both — the bedrooms rail counts inside it.
    expect(out.attr!.bedrooms.all).toBe(2)
    expect(out.attr!.bedrooms.values['1']).toBe(2)
    expect(out.attr!.bedrooms.values['2']).toBe(0)
  })

  it('reads Has video off the same groupBy — its non-null `video` count — with no query of its own', async () => {
    h.counts = []
    h.groups['attributes+facetTokens'] = [room(['no-landlord'], 4, 1), room(['aircon'], 6, 5)]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental' })
    expect(out.attr!.hasVideo).toEqual({ all: 10, values: { yes: 6 } })
    const call = h.calls.find((c) => c.by.join('+').startsWith('attributes+facetTokens'))
    // The non-null `video` count rides on the attribute groupBy…
    expect(call!.count).toMatchObject({ _all: true, video: true })
    // …and only the Posted rail asks `count`s; Has video never does.
    expect(h.counts.every((w) => !JSON.stringify(w).includes('video'))).toBe(true)
  })

  it('while Has video is on, every other chip counts only the rows with a video', async () => {
    h.groups['attributes+facetTokens'] = [room(['no-landlord'], 4, 1), room(['car-alley'], 6, 5)]
    const out = await run({ category: 'rentals', subcategory: 'apartment-rental', attr_hasVideo: 'yes' })
    expect(out.attr!.amenities.values['no-landlord']).toBe(1)
    expect(out.attr!.amenities.values['car-alley']).toBe(5)
    expect(out.attr!.amenities.all).toBe(6)
    // Its own rail is released: all rows, and the ones with a video.
    expect(out.attr!.hasVideo).toEqual({ all: 10, values: { yes: 6 } })
    // The attribute base released it (the column is applied in memory, by weight).
    const call = h.calls.find((c) => c.by.join('+').startsWith('attributes+facetTokens'))
    expect(JSON.stringify(call!.where)).not.toContain('attr_hasVideo')
  })

  // A reviewer asked whether "Posted this week · N" still counts inside "Has video". It must: the Posted rail's base
  // releases only `attr_posted`, so `attr_hasVideo` reaches its database `where` (this file's buildFilters echoes the
  // params it is given; the real one turns it into `video IS NOT NULL` — attr-match.test.ts).
  it('keeps Has video inside the Posted rail — its counts are built with the filter on', async () => {
    h.counts = []
    h.groups['attributes+facetTokens'] = [room(['no-landlord'], 4, 1)]
    await run({ category: 'rentals', subcategory: 'apartment-rental', attr_hasVideo: 'yes' })
    expect(h.counts.length).toBeGreaterThan(0)
    for (const w of h.counts) expect(JSON.stringify(w)).toContain('"attr_hasVideo":"yes"')
  })

  it('offers neither rail outside apartments, and asks no video count there', async () => {
    h.groups['attributes+facetTokens'] = [{ attributes: '{"bedrooms":"2"}', facetTokens: null, _count: { _all: 3, areaM2: 0 } }]
    const out = await run({ category: 'rentals', subcategory: 'house-rental' })
    expect(out.attr!.amenities).toBeUndefined()
    expect(out.attr!.hasVideo).toBeUndefined()
    expect(h.calls.find((c) => c.by.join('+').startsWith('attributes+facetTokens'))!.count).not.toHaveProperty('video')
  })
})

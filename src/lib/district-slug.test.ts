import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

/**
 * ⛔ AN UNRESOLVABLE DISTRICT USED TO MEAN "NO DISTRICT FILTER".
 *
 * `/c/<category>/<district>` slugifies the free-text district a seller typed; the explorer's
 * `?district=` takes a curated key out of DISTRICTS. They are two vocabularies sharing one param.
 * Handing the first to the API resolved to `undefined`, and an undefined filter is an ABSENT
 * filter — so "Refine in full search" from a district page returned the whole category, and
 * `?district=anything` returned the whole catalogue.
 *
 * The district vocabulary is read from a real Postgres (src/test/pg8.ts, docs/prisma8-move.md): one GROUP BY, ordered by
 * the stored name — so the names below come back in the database's order, not the order they were seeded in.
 */
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The edition scope, in the shape the real scopedListingWhere returns (the desk excluded, the teachers category excluded):
// its own tests cover what it adds; here it proves both reads apply it.
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: Record<string, unknown>) => ({ AND: [w, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] }),
}))

const { adminPrefixTarget, allDistrictNames, districtNamesForSlug, resetDistrictNameCache, districtScopeForSlug } = await import('./district-slug')
const { districtMatchWhere } = await import('./district-match')
const { DISTRICTS } = await import('@/components/marketplace/listings-explorer.constants')
const { scopedListingWhere } = await import('@/lib/edition-scope')
const { slugify } = await import('@/lib/slug')

let n = 0
/** The catalogue: one live listing per name (plus any `over` rows), nothing else. */
async function seed(districts: (string | null)[], over: { district: string | null; [k: string]: unknown }[] = []) {
  const { db7, reset } = await pg8()
  await reset()
  resetDistrictNameCache()
  await db7.category.createMany({
    data: [
      { id: 'rentals', name: 'Rentals', nameVi: 'Thuê', slug: 'rentals', icon: 'i', color: 'c' },
      { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
    ],
  })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }] })
  const row = (r: Record<string, unknown>) => ({
    id: `L${++n}`, sellerId: 'shop', categoryId: 'rentals', status: 'active', verified: true, title: 't', description: 'd', price: 1,
    location: 'l', city: 'c', images: '[]', ...r,
  })
  await db7.listing.createMany({ data: [...districts.map((district) => row({ district })), ...over.map(row)] })
}

/** A distinct name per predicate of the vocabulary read: dropping any one of them brings its name in. */
const VOCAB_DECOYS = [
  { district: 'Decoy Unverified', verified: false },
  { district: 'Decoy Sold', status: 'sold' },
  { district: 'Decoy Desk', sellerId: 'desk' },
  { district: 'Decoy Teachers', categoryId: 'teachers' },
]

const { pool } = await pg8()
let reads = 0
pool.on('acquire', () => { reads++ })

beforeAll(async () => { await pg8() }, 60_000) // the first pg8() of the file starts the database
beforeEach(async () => {
  await seed(['District 1', 'Thao Dien', 'Thảo Điền', 'Bình Thạnh', null], VOCAB_DECOYS)
  reads = 0
})
afterAll(async () => (await pg8()).close())

describe('the prefixed twins (GSC 2026-11-30: /c/rentals/quan-tay-ho had impressions and answered 404)', () => {
  it('an unprefixed place’s scope holds its stored "Quận …" spelling too', async () => {
    await seed(['Tây Hồ', 'Quận Tây Hồ', 'Quán Thánh'])
    expect(await districtNamesForSlug('tay-ho')).toEqual(['Quận Tây Hồ', 'Tây Hồ'])
    // The old slug still resolves its own stored spelling (saved searches), and a name is never a prefix.
    expect(await districtNamesForSlug('quan-tay-ho')).toEqual(['Quận Tây Hồ'])
    expect(await districtNamesForSlug('thanh')).toEqual([])
  })

  it('adminPrefixTarget maps an old prefixed slug to its twin from stored names, and nothing else', async () => {
    await seed(['Quận Tây Hồ', 'Huyện Tân Phú', 'Quận 13'])
    expect(await adminPrefixTarget('quan-tay-ho')).toBe('tay-ho')
    expect(await adminPrefixTarget('huyen-tan-phu')).toBeNull()
    expect(await adminPrefixTarget('quan-13')).toBeNull()
    expect(await adminPrefixTarget('quan-thanh')).toBeNull()
  })

  it('adminPrefixTarget reads stored names of ANY status, edition-scoped, prefixed only', async () => {
    await seed([], [
      { district: 'Quận Tây Hồ', status: 'expired', verified: false }, // every Hanoi row is expired (GSC 2026-11-30): still read
      { district: 'Quận Ba Đình', sellerId: 'desk' }, // the desk's: out of scope
      { district: 'Quận Hoàn Kiếm', categoryId: 'teachers' }, // the teachers category: out of scope
      { district: 'Xã Quận Cầu Giấy' }, // the prefix must START the name
    ])
    expect(await adminPrefixTarget('quan-tay-ho')).toBe('tay-ho')
    expect(await adminPrefixTarget('quan-ba-dinh')).toBeNull()
    expect(await adminPrefixTarget('quan-hoan-kiem')).toBeNull()
    expect(await adminPrefixTarget('xa-quan-cau-giay')).toBeNull()
  })
})

describe('districtNamesForSlug', () => {
  it('resolves a slugified stored name back to that name', async () => {
    expect(await districtNamesForSlug('district-1')).toEqual(['District 1'])
  })

  it('returns EVERY spelling that slugifies the same way — they are one place', async () => {
    // ⚠️ A find() here would show half of Thao Dien's listings and count the other half as a
    // different district.
    expect(await districtNamesForSlug('thao-dien')).toEqual(['Thao Dien', 'Thảo Điền'])
  })

  it('resolves an accented name through its slug', async () => {
    expect(await districtNamesForSlug('binh-thanh')).toEqual(['Bình Thạnh'])
  })

  it('returns nothing for an unknown slug — the caller must not read that as "no filter"', async () => {
    expect(await districtNamesForSlug('not-a-place')).toEqual([])
  })

  it('returns nothing for an empty slug', async () => {
    expect(await districtNamesForSlug('   ')).toEqual([])
    expect(reads).toBe(0)
  })

  it('drops null districts rather than resolving them to the empty slug', async () => {
    expect(await allDistrictNames()).not.toContain(null)
  })

  it('the PUBLIC vocabulary: live rows in the edition scope only, one entry per name, in the database\'s order', async () => {
    await seed(['Thao Dien', 'District 1', 'Thao Dien', 'Bình Thạnh'], VOCAB_DECOYS)
    expect(await allDistrictNames()).toEqual(['Bình Thạnh', 'District 1', 'Thao Dien'])
  })

  it('memoizes the vocabulary — one aggregate serves many lookups', async () => {
    await districtNamesForSlug('district-1')
    await districtNamesForSlug('thao-dien')
    await allDistrictNames()
    expect(reads).toBe(1)
  })

  it('⛔ never silent at the cap: the first MAX names by name, and an error in the log', async () => {
    const names = Array.from({ length: 2001 }, (_, i) => `Place ${String(i).padStart(4, '0')}`)
    await seed([...names].reverse())
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      expect(await allDistrictNames()).toEqual(names.slice(0, 2000))
      expect(error).toHaveBeenCalledOnce()
      expect(String(error.mock.calls[0][0])).toContain('hit the 2000 cap')
    } finally { error.mockRestore() }
  })
})

describe('returns what the Prisma 7 query returned (removed with Prisma 7)', () => {
  const MIXED = ['Quận Tây Hồ', 'Huyện Tân Phú', 'Quận 13', 'Tây Hồ', 'Quận  Long Biên', 'Thao Dien', 'Thảo Điền', 'District 1', 'quận Hai Bà Trưng']
  const OVER = [
    ...VOCAB_DECOYS,
    { district: 'Quận Đống Đa', status: 'expired' }, { district: 'Quận Ba Đình', sellerId: 'desk' },
    { district: 'Huyện Sóc Sơn', categoryId: 'teachers' }, { district: null },
  ]

  it('allDistrictNames: the same names in the same order', async () => {
    await seed(MIXED, OVER)
    const { db7 } = await pg8()
    const groups = await db7.listing.groupBy({
      by: ['district'],
      where: await scopedListingWhere({ verified: true, status: 'active', district: { not: null } }),
      orderBy: { district: 'asc' },
      take: 2000,
    })
    const want = groups.map((g) => g.district).filter((d): d is string => !!d)
    expect(want.length).toBeGreaterThan(5)
    expect(await allDistrictNames()).toEqual(want)
  })

  it('adminPrefixTarget: the same answer for every stored name', async () => {
    await seed(MIXED, OVER)
    const { db7 } = await pg8()
    const groups = await db7.listing.groupBy({
      by: ['district'],
      where: await scopedListingWhere({ OR: [{ district: { startsWith: 'Quận ' } }, { district: { startsWith: 'Huyện ' } }] }),
      orderBy: { district: 'asc' },
      take: 2000,
    })
    const { prefixedTwinSlug } = await import('@/lib/district-canonical')
    const want = new Map<string, string>()
    for (const g of groups) { const twin = g.district ? prefixedTwinSlug(g.district) : null; if (twin) want.set(slugify(g.district!), twin) }
    expect(want.size).toBeGreaterThan(1)
    const every = [...MIXED, ...OVER.map((o) => o.district)].filter((d): d is string => !!d)
    for (const name of every) expect(await adminPrefixTarget(slugify(name)), name).toBe(want.get(slugify(name)) ?? null)
  })
})

describe('curated district scope — the "Quận 1 matches Quận 12" bug', () => {
  const flat = (w: unknown): string[] => JSON.stringify(w).match(/"contains":"[^"]+"/g)?.map(m => m.slice(12, -1)) ?? []

  /**
   * ⛔ THIS SHIPPED AND IT WAS BAD. `contains: 'Quận 1'` also matches "Quận 12", so measured on the
   * live feed `?district=d1` returned 2,573 listings of which 59 of 60 sampled were in Quận 12 —
   * District 1 is the city centre and among the most-used filters on the site. After the fix the
   * same query returns 1,297 and 60 of 60 sampled are Quận 1.
   */
  it('excludes the longer district names its own spellings are a prefix of', async () => {
    const w = await districtScopeForSlug('d1')
    const json = JSON.stringify(w)
    expect(json).toContain('NOT')
    const excluded = flat((w as { AND: unknown[] }).AND[1])
    expect(excluded).toEqual(expect.arrayContaining(['Quận 10', 'Quận 11', 'Quận 12']))
    expect(excluded).toEqual(expect.arrayContaining(['District 10', 'District 11', 'District 12']))
    /**
     * ⚠️ AND THE EXCLUSION NEVER TOUCHES `location`. It is free text, so excluding on it would drop
     * a real District 1 listing whose address or directions happen to name a neighbour — trading a
     * false-positive bug for a quieter false-negative one.
     */
    expect(JSON.stringify((w as { AND: unknown[] }).AND[1])).not.toContain('location')
  })

  /** A district whose name is nobody's prefix must not pay for the guard. */
  it('adds no exclusions where none can apply', async () => {
    const w = await districtScopeForSlug('binh-thanh')
    expect(JSON.stringify(w)).not.toContain('NOT')
  })

  /** The exclusions come from the curated list, so a two-digit district excludes nothing. */
  it('does not exclude anything from the longest name in a family', async () => {
    // ⚠️ The number-bounded match (district-match.ts) carries its own NOT inside the scope, so the
    // test is "no exclusion ANDed on top", not "no NOT anywhere" (merge of decf5f4a with 7603f2dd).
    const d12 = DISTRICTS.find((d) => d.slug === 'd12')!
    expect(await districtScopeForSlug('d12')).toEqual(districtMatchWhere(d12.match!))
  })

  /** Unchanged: `all` is no scope, and an unknown slug must narrow to nothing, never to everything. */
  it('keeps the all/unknown contract', async () => {
    expect(await districtScopeForSlug('all')).toBeNull()
    expect(await districtScopeForSlug('')).toBeNull()
  })
})

/**
 * ⚠️ THE PAGE URL MOVED; THE FEED FILTER DID NOT. `/c/<cat>/thao-dien` now 308s to the curated place
 * (district-canonical.ts), but `/api/listings?district=thao-dien` is also what saved searches and
 * shared explorer links carry, so it keeps resolving through the stored names exactly as before —
 * choosing which URL a page lives at must not change what an existing filter returns.
 */
describe('legacy stored-name slugs still filter the feed', () => {
  it('resolves a non-curated slug through the stored names, not through its canonical page', async () => {
    expect(await districtScopeForSlug('thao-dien')).toEqual({ district: { in: ['Thao Dien', 'Thảo Điền'] } })
    expect(await districtScopeForSlug('district-1')).toEqual({ district: { in: ['District 1'] } })
  })
})

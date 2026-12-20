import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'
import { districtMatchWhere } from '@/lib/district-match'
import { RENTAL_PLACES } from '@/lib/rental-places'

/**
 * ⛔ A PAGE UNDER ITS FLOOR SAYS `noindex` ONLY AFTER 14 DAYS THERE (SEO wave B, I1b; owner decision
 * I-g). /c/vehicles, /c/baby-kids, /c/hobbies-sports, /c/pets and /c/food-drink were crawled while
 * empty and kept the tag for weeks after they filled (URL Inspection, 2026-09-28).
 *
 * The rows are real rows on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md): the `where` the helper builds runs
 * as SQL, so the boundary is tested on the predicate, not on a reading of it.
 */

type Row = {
  id: string
  categoryId: string
  district: string | null
  sellerId: string
  verified: boolean
  status: string
  updatedAt: Date
  soldAt: Date | null
  takenDownAt: Date | null
}

vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The marketplace scope: the desk's rows never count toward a marketplace page, departures included — and teacher
// rows only when the caller lifts the default exclusion, as the real scopedListingWhere does.
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: object, opts?: { teachers?: boolean }) =>
    ({ AND: [w, { sellerId: { notIn: ['desk'] } }, ...(opts?.teachers ? [] : [{ NOT: { categoryId: 'teachers' } }])] }),
}))

const { staleBelowFloor } = await import('./stale-noindex')
const { belowFloorThroughWindow, MIN_CATEGORY_LISTINGS, MIN_INDEXABLE_LISTINGS, STALE_NOINDEX_MS, staleWindowStart } = await import('./index-floor')
const { scopedListingWhere } = await import('@/lib/edition-scope')

/** Every statement sent while recording (seeding is not), as Postgres received it: the helper's reads. */
const h = { calls: [] as string[] }
let recording = false
async function record() {
  const { pool } = await pg8()
  pool.on('acquire', (client) => {
    const c = client as typeof client & { recorded?: true }
    if (c.recorded) return
    c.recorded = true
    const query = c.query.bind(c) as (...a: unknown[]) => unknown
    ;(c as { query: unknown }).query = (...a: unknown[]) => {
      const text = typeof a[0] === 'string' ? a[0] : (a[0] as { text?: string } | undefined)?.text
      if (recording && text) h.calls.push(text)
      return query(...a)
    }
  })
}

const NOW = Date.UTC(2026, 8, 29, 8, 0, 0)
const EDGE = NOW - STALE_NOINDEX_MS // the window's first instant: 2026-09-15T08:00Z
const OLD = new Date(EDGE - 30 * 86_400_000)

let seq = 0
const row = (over: Partial<Row>): Row => ({
  id: `r${++seq}`,
  categoryId: 'pets',
  district: null,
  sellerId: 'seller',
  verified: true,
  status: 'sold',
  updatedAt: OLD,
  soldAt: null,
  takenDownAt: null,
  ...over,
})
const category = (live: number) => staleBelowFloor({ where: { categoryId: 'pets' }, live, floor: MIN_CATEGORY_LISTINGS, now: NOW })
const district = (live: number) =>
  staleBelowFloor({ where: { AND: [{ categoryId: 'pets' }, { district: 'Quận 1' }] }, live, floor: MIN_INDEXABLE_LISTINGS, now: NOW })

/** Puts the rows in the database (the only rows there) and starts recording the helper's counts. */
async function rows(...list: Row[]) {
  const { db7, pool } = await pg8()
  recording = false
  await pool.query('DELETE FROM "Listing"')
  if (list.length) {
    await db7.listing.createMany({
      data: list.map((r) => ({ ...r, title: r.id, description: 'd', price: 1, location: r.district ?? 'l', city: 'c', images: '[]' })),
    })
    // @updatedAt: set the stored instant explicitly, whatever the client wrote — as UTC wall time, the way Prisma stores a
    // DateTime (a Date parameter would reach this `timestamp` column in the process's local time).
    for (const r of list) await pool.query('UPDATE "Listing" SET "updatedAt" = $1 WHERE id = $2', [r.updatedAt.toISOString(), r.id])
  }
  h.calls = []
  recording = true
}

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.createMany({
    data: ['pets', 'vehicles', 'teachers', 'rentals'].map((id) => ({ id, name: id, nameVi: id, slug: id, icon: 'i', color: 'c' })),
  })
  await db7.seller.createMany({ data: [{ id: 'seller', name: 'Seller' }, { id: 'desk', name: 'Desk' }] })
  await record()
}, 60_000) // the first pg8() of the file starts the database
afterAll(async () => (await pg8()).close())

beforeEach(async () => {
  await rows()
})

describe('an empty category page', () => {
  it('is noindex when nothing ever lived in it', async () => {
    expect(await category(0)).toBe(true)
  })

  it('stays indexable while its last listing left less than 14 days ago', async () => {
    await rows(row({ status: 'sold', updatedAt: new Date(EDGE + 1) }))
    expect(await category(0)).toBe(false)
  })

  it('turns noindex at exactly 14 days empty, and after', async () => {
    await rows(row({ status: 'sold', updatedAt: new Date(EDGE) }))
    expect(await category(0)).toBe(true)
    await rows(row({ status: 'hidden', updatedAt: OLD }))
    expect(await category(0)).toBe(true)
  })

  it('counts every way of leaving: sold, hidden, unverified, taken down', async () => {
    const recent = new Date(NOW - 86_400_000)
    for (const left of [
      row({ status: 'sold', updatedAt: recent }),
      row({ status: 'hidden', updatedAt: recent }),
      row({ status: 'active', verified: false, updatedAt: recent }),
      row({ status: 'active', verified: false, updatedAt: OLD, takenDownAt: recent }),
      row({ status: 'sold', updatedAt: OLD, soldAt: recent }),
    ]) {
      await rows(left)
      expect(await category(0), JSON.stringify(left)).toBe(false)
    }
  })

  it('ignores another category\'s departures and the desk\'s (edition scope)', async () => {
    const recent = new Date(NOW - 86_400_000)
    await rows(row({ categoryId: 'vehicles', updatedAt: recent }), row({ sellerId: 'desk', updatedAt: recent }))
    expect(await category(0)).toBe(true)
  })

  it('never queries while the category holds a live listing', async () => {
    expect(await category(1)).toBe(false)
    expect(await category(25_502)).toBe(false)
    expect(h.calls).toHaveLength(0)
  })

  it('asks for at most the one row that settles it', async () => {
    await category(0)
    expect(h.calls).toHaveLength(1)
    expect(h.calls[0]).toMatch(/^SELECT COUNT\(\*\)[^]* LIMIT 1\)/) // COUNT(*) over a LIMIT 1 subquery
  })
})

/**
 * A TEACHERS PAGE (2026-10-14). The count re-scopes its `where`, and the default teacher exclusion zeroed it on every
 * teachers page, so the grace window never applied there; the pages pass `teachers` for the teachers category only.
 */
describe('a teachers page', () => {
  const teachers = (live: number, lift?: boolean) =>
    staleBelowFloor({ where: { categoryId: 'teachers' }, live, floor: MIN_CATEGORY_LISTINGS, now: NOW, ...(lift === undefined ? {} : { teachers: lift }) })

  it('counts a teacher who left inside the window when the page lifts the exclusion', async () => {
    await rows(row({ categoryId: 'teachers', status: 'hidden', updatedAt: new Date(NOW - 86_400_000) }))
    expect(await teachers(0, true)).toBe(false)
  })

  it('keeps the exclusion by default — the same departure does not count', async () => {
    await rows(row({ categoryId: 'teachers', status: 'hidden', updatedAt: new Date(NOW - 86_400_000) }))
    expect(await teachers(0)).toBe(true)
    expect(await teachers(0, false)).toBe(true)
  })
})

describe('a district page under the floor of 10', () => {
  const inQ1 = (over: Partial<Row>) => row({ district: 'Quận 1', ...over })
  const recent = new Date(NOW - 3 * 86_400_000)

  it('turns noindex when it has been under 10 all window', async () => {
    await rows(inQ1({ status: 'sold', updatedAt: OLD }))
    expect(await district(MIN_INDEXABLE_LISTINGS - 1)).toBe(true)
    expect(await district(1)).toBe(true)
  })

  it('stays indexable when enough left inside the window that it may have held 10', async () => {
    await rows(inQ1({ status: 'sold', updatedAt: recent }))
    expect(await district(MIN_INDEXABLE_LISTINGS - 1)).toBe(false) // 9 + 1
    const five = Array.from({ length: 5 }, () => inQ1({ status: 'hidden', updatedAt: recent }))
    await rows(...five)
    expect(await district(5)).toBe(false) // 5 + 5
    await rows(...five.slice(1))
    expect(await district(5)).toBe(true) // 5 + 4
  })

  it('reads the boundary the same way: a departure at exactly 14 days no longer counts', async () => {
    await rows(inQ1({ status: 'sold', updatedAt: new Date(EDGE) }))
    expect(await district(MIN_INDEXABLE_LISTINGS - 1)).toBe(true)
    await rows(inQ1({ status: 'sold', updatedAt: new Date(EDGE + 1) }))
    expect(await district(MIN_INDEXABLE_LISTINGS - 1)).toBe(false)
  })

  it('is not lifted by activity on LIVE rows — a view, an edit, a new listing', async () => {
    // Nine live rows touched today (the counters bump updatedAt until I3a) are the page's 9, not departures.
    await rows(...Array.from({ length: 9 }, () => inQ1({ status: 'active', verified: true, updatedAt: new Date(NOW - 1000) })))
    expect(await district(9)).toBe(true)
  })

  it('ignores departures from another place in the same category', async () => {
    await rows(row({ district: 'Quận 3', status: 'sold', updatedAt: recent }))
    expect(await district(MIN_INDEXABLE_LISTINGS - 1)).toBe(true)
  })

  it('never queries at or over the floor, and caps the count at what is missing', async () => {
    expect(await district(MIN_INDEXABLE_LISTINGS)).toBe(false)
    expect(h.calls).toHaveLength(0)
    await district(4)
    expect(h.calls[0]).toMatch(new RegExp(` LIMIT ${MIN_INDEXABLE_LISTINGS - 4}\\)`))
  })
})

describe('parity', () => {
  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const recent = new Date(NOW - 86_400_000)
    const list: Row[] = [
      ...Array.from({ length: 4 }, (_, i) => row({ district: 'Quận 1', status: i % 2 ? 'sold' : 'hidden', updatedAt: recent })),
      row({ district: 'Quận 10', status: 'sold', updatedAt: recent }),
      row({ district: 'Quận 1', status: 'active', verified: false, updatedAt: OLD, takenDownAt: recent }),
      row({ district: 'Quận 1', status: 'sold', updatedAt: new Date(EDGE) }),
      row({ district: 'Quận 1', status: 'active', updatedAt: recent }), // live: not a departure
      row({ district: null, status: 'sold', updatedAt: OLD, soldAt: recent }),
      row({ district: 'Quận 1', sellerId: 'desk', updatedAt: recent }),
      row({ categoryId: 'teachers', district: 'Quận 1', status: 'hidden', updatedAt: recent }),
      ...['motorbike-rental', 'apartment', null].map((sub) => ({ ...row({ categoryId: 'rentals', district: 'Quận 1', updatedAt: recent }), subcategorySlug: sub })),
      // A model price page's scope (model-pages.ts): a relation filter on the category's slug, `in` spellings, a sale type.
      ...([['iPhone 15', 'sell'], ['iphone 15', 'sell'], ['iPhone 15', 'buy'], ['iPhone 14', 'sell'], ['iPhone 15', 'sell']] as const).map(([model, listingType], i) => ({
        ...row({ status: i % 2 ? 'sold' : 'hidden', updatedAt: recent }), subcategorySlug: 'phones', brandSlug: 'apple', model, listingType,
      })),
    ]
    await rows(...(list as Row[]))
    const wheres: Array<[object, number, boolean]> = [
      [{ categoryId: 'pets' }, MIN_CATEGORY_LISTINGS, false],
      [{ AND: [{ categoryId: 'pets' }, { district: 'Quận 1' }] }, MIN_INDEXABLE_LISTINGS, false],
      [{ AND: [{ categoryId: 'pets' }, districtMatchWhere(['Quận 1'])] }, MIN_INDEXABLE_LISTINGS, false],
      [{ AND: [{ AND: [{ categoryId: 'rentals' }, RENTAL_PLACES] }, districtMatchWhere(['Quận 1'])] }, MIN_INDEXABLE_LISTINGS, false],
      [{ categoryId: 'teachers' }, MIN_CATEGORY_LISTINGS, true],
      [{ categoryId: 'teachers' }, MIN_CATEGORY_LISTINGS, false],
      [{ AND: [{ category: { slug: 'pets' } }, { subcategorySlug: 'phones' }, { brandSlug: 'apple' }, { model: { in: ['iPhone 15', 'iphone 15'] } }, { listingType: 'sell' }, { price: { gt: 0 } }] }, 5 /* PRICE_STAT_MIN_SAMPLE, price-stat.ts */, false],
    ]
    const since = staleWindowStart(NOW)
    const answers = new Set<boolean>()
    for (const [where, floor, teachers] of wheres) {
      for (let live = 0; live < floor; live++) {
        const p7 = await db7.listing.count({
          where: await scopedListingWhere({
            AND: [where, { OR: [{ verified: false }, { status: { not: 'active' } }] }, { OR: [{ updatedAt: { gt: since } }, { soldAt: { gt: since } }, { takenDownAt: { gt: since } }] }],
          }, { teachers }),
          take: floor - live,
        })
        const got = await staleBelowFloor({ where, live, floor, now: NOW, teachers })
        expect(got, `${JSON.stringify(where)} live ${live}`).toBe(belowFloorThroughWindow(live, p7, floor))
        answers.add(got)
      }
    }
    expect([...answers].sort()).toEqual([false, true])
    // Not vacuous (gate 2026-12-20): the model page's scope keeps exactly 3 of its 5 rows (both spellings; a 'buy' and
    // another model drop out). The loop above tries every live count below the floor, so a compiled filter that kept one
    // row more or fewer would flip the answer at one of them.
    const model = wheres.at(-1)![0]
    expect(await db7.listing.count({ where: { AND: [model, { OR: [{ verified: false }, { status: { not: 'active' } }] }] } })).toBe(3)
  })
})

/**
 * THE WIRING — each page decides its robots tag through this helper, on its own count and floor, and
 * nothing else sets `noindex` on them.
 */
describe('the category and district pages read it', () => {
  const APP = join(process.cwd(), 'src/app/[lang]/c/[category]')
  const metadataOf = (src: string) => src.slice(src.indexOf('async function baseMetadata('), src.indexOf('export default async function'))

  it('/c/<slug>: its live count against one listing, over the whole category', () => {
    const meta = metadataOf(readFileSync(join(APP, '(index)/page.tsx'), 'utf8'))
    expect(meta).toMatch(/const emptyForTheWindow = await staleBelowFloor\(\{ where: \{ categoryId: cat\.id \}, live, floor: MIN_CATEGORY_LISTINGS, teachers: cat\.slug === TEACHERS_CATEGORY_SLUG \}\)/)
    // …or a retired shelf whatever its count (second-hand focus, 2026-10-03 — src/lib/retired-categories.ts).
    expect(meta).toMatch(/\.\.\.\(emptyForTheWindow \|\| isRetiredNavCategory\(cat\.slug\) \? \{ robots: \{ index: false, follow: true \} \} : \{\}\)/)
    expect(meta.match(/robots:/g)).toHaveLength(1)
    expect(meta).not.toMatch(/live === 0 \?/)
  })

  it('/c/<slug>/<district>: its full count against the floor of 10, over its own scope without liveness', () => {
    const src = readFileSync(join(APP, '[district]/page.tsx'), 'utf8')
    expect(src).toMatch(/staleBelowFloor\(\{\s*where: \{ AND: \[placesOnly \? \{ AND: \[\{ categoryId: cat\.id \}, RENTAL_PLACES\] \} : \{ categoryId: cat\.id \}, scope\] \},\s*live: total,\s*floor: MIN_INDEXABLE_LISTINGS,\s*teachers: categorySlug === TEACHERS_CATEGORY_SLUG,\s*\}\)/)
    const meta = metadataOf(src)
    expect(meta).toMatch(/\.\.\.\(data\.noindex \|\| isRetiredNavCategory\(data\.cat\.slug\) \? \{ robots: \{ index: false, follow: true \} \} : \{\}\)/)
    expect(meta.match(/robots:/g)).toHaveLength(1)
  })
})

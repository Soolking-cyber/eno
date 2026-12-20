// @vitest-environment node
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import pg from 'pg'
import { pg8 } from '@/test/pg8'

/**
 * iOS 1.3 system surfaces (src/lib/native-surfaces.ts): the widget's tiles and a chat notification's photo. Pinned here:
 * the price reads as the card's, the photo is the card's optimizer URL on eno.vn, and no visa / e-Visa / legal-permits
 * listing reaches either surface. Both reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md).
 */
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// /feed.xml's public set and the edition scope, in the shapes the real ones return (verified + active, the desk excluded,
// no affiliate row, the teacher category and teachers' shops out): their own tests cover what they add.
const PUBLIC = {
  AND: [
    { AND: [{ AND: [{ verified: true, status: 'active' }, { sellerId: { notIn: ['desk'] } }] }, { affiliateUrl: null }] },
    { categoryId: { not: 'teachers' } },
    { sellerId: { notIn: ['teach-shop'] } },
  ],
}
vi.mock('@/lib/schema-feed', () => ({ publicFeedListingWhere: async () => PUBLIC }))
const scoped = (where: object) => ({ AND: [where, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] })
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (where: object) => scoped(where) }))

const { APP_ORIGIN, NOT_ON_APP_SURFACES, WIDGET_ITEMS, appImageUrl, cardPriceText, chatPushPhoto, resetWidgetFeedForTest, widgetFeed, widgetItems } = await import('./native-surfaces')
type WidgetRow = import('./native-surfaces').WidgetRow

const PHOTO = 'https://sb.eno.vn/storage/v1/object/public/listings/u1/a.webp'
const row = (over: Partial<WidgetRow> = {}): WidgetRow => ({
  id: 'l1', title: 'MacBook Air M2', titleVi: null, images: JSON.stringify([PHOTO]),
  price: 12_800_000, currency: '₫', priceUnit: '', listingType: 'sell', sellerId: 's1', ...over,
})

beforeEach(() => { resetWidgetFeedForTest() })
afterEach(() => { vi.useRealTimers() })

describe('cardPriceText — a card\'s price line as text', () => {
  it('a whole-thousand sale price of a million or more reads in millions, as on a card', () => {
    expect(cardPriceText(row(), 'en')).toBe('12.8M đ')
    expect(cardPriceText(row(), 'vi')).toBe('12,8 triệu')
  })

  it('an odd sale price keeps every digit (never rounded on a card)', () => {
    expect(cardPriceText(row({ price: 12_345_678 }), 'en')).toBe('12,345,678 đ')
    expect(cardPriceText(row({ price: 12_345_678 }), 'vi')).toBe('12.345.678 đ')
  })

  it('a rent carries its period: short in English, the Vietnamese word in Vietnamese', () => {
    const rent = row({ price: 8_500_000, priceUnit: 'VND/month', listingType: 'rent' })
    expect(cardPriceText(rent, 'en')).toBe('8.5M đ/mo')
    expect(cardPriceText(rent, 'vi')).toBe('8,5 triệu / tháng')
    // An odd per-unit price is rounded to the step and marked, as Price does.
    expect(cardPriceText({ ...rent, price: 8_555_555 }, 'en')).toBe('≈ 8.556M đ/mo')
  })

  it('a bare VND from a seller proven to store monthly rents reads per month (displayPriceUnit)', () => {
    expect(cardPriceText(row({ price: 9_000_000, priceUnit: 'VND', listingType: 'rent', sellerId: 'cmub0wead0000zrq418bqq27m' }), 'en')).toBe('9M đ/mo')
  })

  it('under a million: the full figure, with the locale\'s grouping', () => {
    expect(cardPriceText(row({ price: 350_000 }), 'en')).toBe('350,000 đ')
    expect(cardPriceText(row({ price: 350_000 }), 'vi')).toBe('350.000 đ')
  })

  it('zero is Free — except a job (Negotiable) and a teacher (rate on request)', () => {
    expect(cardPriceText(row({ price: 0 }), 'en')).toBe('Free')
    expect(cardPriceText(row({ price: 0 }), 'vi')).toBe('Miễn phí')
    expect(cardPriceText(row({ price: 0, listingType: 'job' }), 'en')).toBe('Negotiable')
    expect(cardPriceText(row({ price: 0, listingType: 'job' }), 'vi')).toBe('Thỏa thuận')
    expect(cardPriceText(row({ price: 0, listingType: 'teacher' }), 'en')).toBe('Rate on request')
  })
})

describe('appImageUrl — the card\'s optimizer URL, on the app\'s origin', () => {
  it('a storage photo goes through /_next/image on eno.vn at an allowed width and quality', () => {
    expect(appImageUrl(PHOTO, 256)).toBe(`${APP_ORIGIN}/_next/image?url=${encodeURIComponent(PHOTO)}&w=256&q=60`)
    expect(appImageUrl(PHOTO, 640)).toBe(`${APP_ORIGIN}/_next/image?url=${encodeURIComponent(PHOTO)}&w=640&q=60`)
    expect(APP_ORIGIN).toBe('https://eno.vn')
  })

  it('refuses anything that is not an https or a root-relative image src', () => {
    for (const bad of [null, 42, '', 'http://sb.eno.vn/x.webp', '//evil.test/x.webp', '/\\evil.test/x.webp', 'javascript:alert(1)', 'https://user@evil.test/x.webp']) {
      expect(appImageUrl(bad, 256)).toBeNull()
    }
  })
})

describe('the widget tiles', () => {
  it('a tile is a photo, a title and a price — a row without a usable photo is skipped', () => {
    const feed = widgetItems([row({ id: 'a' }), row({ id: 'b', images: '[]' }), row({ id: 'c', images: 'not json' }), row({ id: 'd', titleVi: 'Máy MacBook' })])
    expect(feed.en.map((t) => t.id)).toEqual(['a', 'd'])
    expect(feed.en[0]).toEqual({ id: 'a', title: 'MacBook Air M2', price: '12.8M đ', image: appImageUrl(PHOTO, 256) })
    expect(Object.keys(feed.en[0]).sort()).toEqual(['id', 'image', 'price', 'title'])
    // Vietnamese takes the stored Vietnamese title where there is one, and its own price line.
    expect(feed.vi.map((t) => t.title)).toEqual(['MacBook Air M2', 'Máy MacBook'])
    expect(feed.vi[0].price).toBe('12,8 triệu')
  })

  it('at most WIDGET_ITEMS tiles', () => {
    const feed = widgetItems(Array.from({ length: 20 }, (_, i) => row({ id: `l${i}` })))
    expect(feed.en).toHaveLength(WIDGET_ITEMS)
    expect(feed.vi).toHaveLength(WIDGET_ITEMS)
  })

  it('NOT_ON_APP_SURFACES keeps a listing with no subcategory and drops the three aisles', () => {
    expect(NOT_ON_APP_SURFACES).toEqual({ OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: ['visa-legal', 'legal-permits', 'visa-runs'] } }] })
  })

})

// ── The two reads, on the database ───────────────────────────────────────────────────────────────────────────────────
afterAll(async () => (await pg8()).close())

const PROFILE = '00000000-0000-4000-8000-000000000001'
const T0 = Date.parse('2026-11-20T00:00:00.000Z')
const photo = (id: string) => JSON.stringify([`https://sb.eno.vn/storage/v1/object/public/listings/u1/${id}.webp`])

/** One row per predicate of the widget read, each NEWER than every tile, so dropping the predicate puts it first. */
const WIDGET_DECOYS: [string, Record<string, unknown>][] = [
  ['D-unverified', { verified: false }], ['D-sold', { status: 'sold' }], ['D-desk', { sellerId: 'desk' }],
  ['D-affiliate', { affiliateUrl: 'https://partner.test/x' }], ['D-teachers', { categoryId: 'teachers' }], ['D-teach-shop', { sellerId: 'teach-shop' }],
  ['D-visa', { subcategorySlug: 'visa-legal' }], ['D-permits', { subcategorySlug: 'legal-permits' }], ['D-visa-runs', { subcategorySlug: 'visa-runs' }],
]

async function seed() {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: PROFILE }] })
  await db7.category.createMany({
    data: [
      { id: 'phones', name: 'Phones', nameVi: 'Điện thoại', slug: 'phones', icon: 'i', color: 'c' },
      { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
    ],
  })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }, { id: 'teach-shop', name: 'Jane' }] })
  const listing = (id: string, minute: number, over: Record<string, unknown> = {}) => ({
    id, sellerId: 'shop', categoryId: 'phones', status: 'active', verified: true, title: `Phone ${id}`, titleVi: `Điện thoại ${id}`,
    description: 'd', price: 12_800_000, currency: '₫', priceUnit: '', listingType: 'sell', location: 'l', city: 'c', images: photo(id),
    subcategorySlug: minute % 2 ? null : 'smartphones', postedAt: new Date(T0 + minute * 60_000), ...over,
  })
  await db7.listing.createMany({
    data: [
      // Ten tiles, one a minute, then a TIE at the newest minute (T-b and T-a): the id breaks it, highest first.
      ...Array.from({ length: 10 }, (_, i) => listing(`T${i}`, i)),
      listing('T-a', 20), listing('T-b', 20),
      ...WIDGET_DECOYS.map(([id, over]) => listing(id, 30, over)),
    ],
  })
}

describe('the widget read — /feed.xml\'s public set minus the visa, e-Visa and legal-permits aisles, newest first, bounded', () => {
  beforeAll(async () => { await seed() }, 60_000) // the first pg8() of the file starts the database

  it('the newest WIDGET_ITEMS tiles of the public set, ties broken by id; no decoy', async () => {
    const feed = await widgetFeed()
    expect(feed?.en.map((t) => t.id)).toEqual(['T-b', 'T-a', 'T9', 'T8', 'T7', 'T6', 'T5', 'T4'])
    expect(feed?.en).toHaveLength(WIDGET_ITEMS)
    expect(feed?.en[0]).toEqual({ id: 'T-b', title: 'Phone T-b', price: '12.8M đ', image: appImageUrl(JSON.parse(photo('T-b'))[0], 256) })
    expect(feed?.vi[0].title).toBe('Điện thoại T-b')
  })

  it('⛔ reads only a tile\'s columns: no seller, contact or person', async () => {
    // The SQL itself: the select list of the one Listing read is the tile's three things (photo, title, price) and what the
    // price line needs — no relation is read at all.
    const original = pg.Client.prototype.query
    const sent: string[] = []
    pg.Client.prototype.query = function (this: pg.Client, ...args: unknown[]) {
      const q = args[0] as string | { text?: string }
      sent.push(typeof q === 'string' ? q : q?.text ?? '')
      return (original as (...a: unknown[]) => unknown).apply(this, args)
    } as typeof original
    try { await widgetFeed() } finally { pg.Client.prototype.query = original }
    const reads = sent.filter((q) => q.includes('FROM "public"."Listing"'))
    expect(reads).toHaveLength(1)
    const columns = [...reads[0].slice(0, reads[0].indexOf(' FROM ')).matchAll(/ AS "([^"]+)"/g)].map((m) => m[1]).sort()
    expect(columns).toEqual(['currency', 'id', 'images', 'listingType', 'price', 'priceUnit', 'sellerId', 'title', 'titleVi'])
    expect(reads[0]).not.toMatch(/"Seller"|"Profile"|json_/)
  })

  it('bounded at the read: a tile past the 40 newest rows is never read, whatever the rows before it hold', async () => {
    const { pool } = await pg8()
    // The 40 newest public rows lose their photo: the 41st (T0, the oldest tile) has one, and must stay unread.
    const newest = ['T-b', 'T-a', ...Array.from({ length: 9 }, (_, i) => `T${9 - i}`)]
    await pool.query(`UPDATE "Listing" SET images = '[]' WHERE id = ANY($1)`, [newest])
    const { db7 } = await pg8()
    await db7.listing.createMany({
      data: Array.from({ length: 29 }, (_, i) => ({
        id: `P${String(i).padStart(2, '0')}`, sellerId: 'shop', categoryId: 'phones', status: 'active', verified: true, title: 'p', description: 'd',
        price: 1, location: 'l', city: 'c', images: '[]', postedAt: new Date(T0 + (11 + i % 9) * 60_000),
      })),
    })
    try {
      expect((await widgetFeed())?.en).toEqual([])
      resetWidgetFeedForTest()
      await pool.query(`DELETE FROM "Listing" WHERE id = 'P00'`) // 39 newer rows: T0 is now the 40th, and read
      expect((await widgetFeed())?.en.map((t) => t.id)).toEqual(['T0'])
    } finally {
      await pool.query(`DELETE FROM "Listing" WHERE id LIKE 'P%'`)
      for (const id of newest) await pool.query(`UPDATE "Listing" SET images = $2 WHERE id = $1`, [id, photo(id)])
    }
  })

  it('one read per 10-minute window; past 30 minutes without a fresh read the answer is null, never old tiles', async () => {
    const { pool } = await pg8()
    let reads = 0
    const count = () => { reads++ }
    pool.on('acquire', count)
    vi.useFakeTimers({ toFake: ['Date'] })
    try {
      expect((await widgetFeed())?.en).toHaveLength(WIDGET_ITEMS)
      expect((await widgetFeed())?.en).toHaveLength(WIDGET_ITEMS)
      expect(reads).toBe(1)
      vi.setSystemTime(Date.now() + 31 * 60_000)
      vi.spyOn(console, 'error').mockImplementation(() => {})
      await pool.query('ALTER TABLE "Listing" RENAME TO "Listing_gone"') // the next read fails
      try { expect(await widgetFeed()).toBeNull() } finally { await pool.query('ALTER TABLE "Listing_gone" RENAME TO "Listing"') }
    } finally { pool.off('acquire', count); vi.mocked(console.error).mockRestore?.() }
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const rows = await db7.listing.findMany({
      where: { AND: [PUBLIC, NOT_ON_APP_SURFACES] },
      select: { id: true, title: true, titleVi: true, images: true, price: true, currency: true, priceUnit: true, listingType: true, sellerId: true },
      orderBy: [{ postedAt: 'desc' }, { id: 'desc' }],
      take: 40,
    })
    expect(rows.length).toBeGreaterThan(WIDGET_ITEMS)
    expect(await widgetFeed()).toEqual(widgetItems(rows))
  })
})

describe('a chat notification\'s photo', () => {
  const PHOTO2 = 'https://sb.eno.vn/storage/v1/object/public/listings/u1/b.webp'
  // One conversation per reason a photo is refused, each on a listing that has one.
  const CHATS: [string, string | null, Record<string, unknown>][] = [
    ['c-live', 'C-live', {}], ['c-live-aisle', 'C-live-aisle', { subcategorySlug: 'smartphones' }],
    ['c-hidden', 'C-hidden', { status: 'hidden' }], ['c-sold', 'C-sold', { status: 'sold' }], ['c-held', 'C-held', { verified: false }],
    ['c-desk', 'C-desk', { sellerId: 'desk' }], ['c-teacher', 'C-teacher', { categoryId: 'teachers' }],
    ['c-visa', 'C-visa', { subcategorySlug: 'visa-legal' }], ['c-permits', 'C-permits', { subcategorySlug: 'legal-permits' }],
    ['c-visa-runs', 'C-visa-runs', { subcategorySlug: 'visa-runs' }], ['c-nophoto', 'C-nophoto', { images: '[]' }],
    ['c-support', null, {}],
  ]
  beforeAll(async () => {
    await seed()
    const { db7 } = await pg8()
    await db7.listing.createMany({
      data: CHATS.filter(([, l]) => l).map(([, id, over]) => ({
        id: id!, sellerId: 'shop', categoryId: 'phones', status: 'active', verified: true, title: 't', description: 'd', price: 1,
        location: 'l', city: 'c', images: JSON.stringify([`https://sb.eno.vn/storage/v1/object/public/listings/u1/${id}.webp`, PHOTO2]), ...over,
      })),
    })
    await db7.conversation.createMany({ data: CHATS.map(([id, listingId]) => ({ id, listingId, buyerProfileId: PROFILE, sellerId: 'shop' })) })
  }, 60_000)

  const first = (id: string) => appImageUrl(`https://sb.eno.vn/storage/v1/object/public/listings/u1/${id}.webp`, 640)

  it('the conversation\'s listing, scoped, public now, outside the visa aisles — at 640 through the optimizer', async () => {
    expect(await chatPushPhoto('c-live')).toBe(first('C-live'))
    expect(await chatPushPhoto('c-live-aisle')).toBe(first('C-live-aisle'))
    expect(first('C-live')).toContain('&w=640&')
  })

  it('no listing (a support thread, a hidden, sold or held listing, the desk, a teacher, the three aisles, no photo) → no photo', async () => {
    for (const c of ['c-hidden', 'c-sold', 'c-held', 'c-desk', 'c-teacher', 'c-visa', 'c-permits', 'c-visa-runs', 'c-nophoto', 'c-support', 'missing']) {
      expect(await chatPushPhoto(c), c).toBeNull()
    }
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const answers: (string | null)[] = []
    for (const [c] of [...CHATS, ['missing'] as const]) {
      const p7 = await db7.listing.findFirst({
        where: scoped({ AND: [{ conversations: { some: { id: c } } }, { verified: true, status: 'active' }, NOT_ON_APP_SURFACES] }),
        select: { images: true },
      })
      const list = p7 ? (JSON.parse(p7.images) as unknown[]) : []
      const want = p7 ? appImageUrl(list.find((x) => typeof x === 'string'), 640) : null
      const got = await chatPushPhoto(c)
      expect(got, c).toBe(want)
      answers.push(got)
    }
    expect(answers.filter(Boolean)).toHaveLength(2) // both answers occur
  })
})

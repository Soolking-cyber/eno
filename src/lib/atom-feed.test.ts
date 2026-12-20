import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The Atom feed's document (owner 2026-11-19: "No RSS or Atom feed declared in the page head"). The read is the schema feed's
// public set (publicFeedListingWhere, pinned by the schema feed's own tests); this pins the XML: well-formed, escaped, newest
// first, dated, and nothing but what the listing page says. The read itself runs on a real Postgres (src/test/pg8.ts,
// docs/prisma8-move.md), not a mock of the query.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The public set, in the shape the real publicFeedListingWhere returns (the sitemap's set — verified + active, the desk
// excluded, no affiliate row — minus the teacher category and every teacher's shop): its own tests cover what it adds.
const PUBLIC = {
  AND: [
    { AND: [{ AND: [{ verified: true, status: 'active' }, { sellerId: { notIn: ['desk'] } }] }, { affiliateUrl: null }] },
    { categoryId: { not: 'teachers' } },
    { sellerId: { notIn: ['teach-shop'] } },
  ],
}
vi.mock('@/lib/schema-feed', () => ({ publicFeedListingWhere: async () => PUBLIC }))
vi.mock('@/lib/sitemap', () => ({ siteOrigin: () => 'https://eno.vn' }))

const { ATOM_FEED_CAP, atomFeedBody, atomFeedXml, summaryOf, xmlText } = await import('./atom-feed')

const row = (id: string, title: string, at: string, description: string | null = 'A good bike') => ({
  id, title, description, postedAt: new Date(at), createdAt: new Date(at), listingType: 'sell',
  category: { slug: 'vehicles', name: 'Vehicles' },
})

describe('atomFeedXml', () => {
  it('a valid Atom document: self link, alternate, author, updated = the newest entry, newest first', () => {
    const xml = atomFeedXml([row('a', 'Old bike', '2026-11-01T00:00:00Z'), row('b', 'New bike', '2026-11-18T08:00:00Z')], 'https://eno.vn')
    expect(xml.startsWith('<?xml version="1.0" encoding="utf-8"?>\n<feed xmlns="http://www.w3.org/2005/Atom">')).toBe(true)
    expect(xml).toContain('<id>https://eno.vn/feed.xml</id>')
    expect(xml).toContain('<link rel="self" type="application/atom+xml" href="https://eno.vn/feed.xml"/>')
    expect(xml).toContain('<updated>2026-11-18T08:00:00.000Z</updated>')
    expect(xml).toContain('<title>eno.vn — newest listings</title>')
    expect(xml).toContain('<author><name>eno.vn</name><uri>https://eno.vn/</uri></author>')
    expect(xml.indexOf('New bike')).toBeLessThan(xml.indexOf('Old bike'))
    expect(xml).toContain('<link rel="alternate" type="text/html" href="https://eno.vn/listings/b"/>')
    expect(xml).toContain('<category term="vehicles" label="Vehicles"/>')
    expect(xml.trimEnd().endsWith('</feed>')).toBe(true)
  })

  it('⛔ escapes every text and attribute, and drops the control characters XML forbids', () => {
    const xml = atomFeedXml([row('x', 'Tom & Jerry <b>"rare"</b>', '2026-11-18T00:00:00Z', 'ok\u0007 fine')], 'https://eno.vn')
    expect(xml).toContain('<title>Tom &amp; Jerry &lt;b&gt;&quot;rare&quot;&lt;/b&gt;</title>')
    expect(xml).toContain('<summary type="text">ok fine</summary>')
    expect(xml).not.toContain('\u0007')
    expect(xmlText("it's")).toBe('it&apos;s')
  })

  it('no entries: still a valid feed, dated now', () => {
    const xml = atomFeedXml([], 'https://eno.vn', new Date('2026-11-19T00:00:00Z'))
    expect(xml).toContain('<updated>2026-11-19T00:00:00.000Z</updated>')
    expect(xml).not.toContain('<entry>')
  })

  it('a row with no description carries no empty summary', () => {
    expect(atomFeedXml([row('n', 'No text', '2026-11-18T00:00:00Z', null)], 'https://eno.vn')).not.toContain('<summary')
  })

  it('bounded: the newest 50', () => expect(ATOM_FEED_CAP).toBe(50))
})

describe('summaryOf', () => {
  it('one line, cut at a word with an ellipsis', () => {
    expect(summaryOf('a\n\n  b')).toBe('a b')
    const s = summaryOf(`${'word '.repeat(100)}`)
    expect(s.length).toBeLessThanOrEqual(281)
    expect(s.endsWith('word…')).toBe(true)
  })
})

describe('atomFeedBody — the newest ATOM_FEED_CAP of the public set', () => {
  // ATOM_FEED_CAP + 2 public listings, one a minute, except that the three oldest (L000, L001, L002) share one minute: the
  // cap falls inside that TIE, so the id decides which one of them makes the feed (the highest, L002).
  const T0 = Date.parse('2026-11-01T00:00:00.000Z')
  const at = (i: number) => new Date(T0 + Math.max(i, 2) * 60_000 + 123)
  const ids = Array.from({ length: ATOM_FEED_CAP + 2 }, (_, i) => `L${String(i).padStart(3, '0')}`)
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.category.createMany({
      data: [
        { id: 'vehicles', name: 'Vehicles & bikes', nameVi: 'Xe', slug: 'vehicles', icon: 'i', color: 'c' },
        { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
      ],
    })
    await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }, { id: 'teach-shop', name: 'Jane' }] })
    const listing = (id: string, postedAt: Date, over: Record<string, unknown> = {}) => ({
      id, sellerId: 'shop', categoryId: 'vehicles', status: 'active', verified: true, title: `Bike ${id}`, description: `About ${id}`, price: 1,
      location: 'l', city: 'c', images: '[]', postedAt, createdAt: new Date(T0 - 86_400_000), listingType: 'sell', ...over,
    })
    const newest = new Date(T0 + 10 * 86_400_000) // newer than every public row: each decoy would lead the feed
    await db7.listing.createMany({
      data: [
        ...ids.map((id, i) => listing(id, at(i))),
        listing('D-unverified', newest, { verified: false }), listing('D-sold', newest, { status: 'sold' }),
        listing('D-desk', newest, { sellerId: 'desk' }), listing('D-affiliate', newest, { affiliateUrl: 'https://partner.test/x' }),
        listing('D-teachers', newest, { categoryId: 'teachers' }), listing('D-teach-shop', newest, { sellerId: 'teach-shop' }),
      ],
    })
  }, 60_000) // the first pg8() of the file starts the database
  afterAll(async () => (await pg8()).close())

  const entryIds = (xml: string) => [...xml.matchAll(/<id>https:\/\/eno\.vn\/listings\/([^<]+)<\/id>/g)].map((m) => m[1])

  it('the newest 50 by listing date, ties broken by id (highest first); no row outside the public set', async () => {
    const xml = await atomFeedBody()
    // Newest first, L051 down to L002: L001 and L000 are past the cap — tied with L002 on postedAt, lower by id.
    const want = ids.slice(2).reverse()
    expect(want).toHaveLength(ATOM_FEED_CAP)
    expect(entryIds(xml)).toEqual(want)
    expect(xml).not.toContain('D-')
    expect(xml).toContain(`<updated>${at(ATOM_FEED_CAP + 1).toISOString()}</updated>`)
    expect(xml).toContain('<category term="vehicles" label="Vehicles &amp; bikes"/>')
    expect(xml).toContain('<summary type="text">About L051</summary>')
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const rows = await db7.listing.findMany({
      where: PUBLIC,
      select: { id: true, title: true, description: true, postedAt: true, createdAt: true, listingType: true, category: { select: { slug: true, name: true } } },
      orderBy: [{ postedAt: 'desc' }, { id: 'desc' }],
      take: ATOM_FEED_CAP,
    })
    expect(rows).toHaveLength(ATOM_FEED_CAP)
    expect(await atomFeedBody()).toBe(atomFeedXml(rows, 'https://eno.vn'))
  })

  it('an empty public set: still a valid feed, with no entry', async () => {
    const { pool } = await pg8()
    await pool.query(`UPDATE "Listing" SET verified = false WHERE id LIKE 'L%'`)
    try {
      const xml = await atomFeedBody()
      expect(xml).toContain('<feed xmlns="http://www.w3.org/2005/Atom">')
      expect(xml).not.toContain('<entry>')
    } finally { await pool.query(`UPDATE "Listing" SET verified = true WHERE id LIKE 'L%'`) }
  })
})

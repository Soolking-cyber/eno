import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { listingChannels, revisionOf, type ChannelRow } from './listing-channels'
import { buildListingChannelsExport, decodeCursor, encodeCursor } from './listing-channels-export'

const T = Date.parse('2026-12-10T03:00:00Z')
const phone = (o: Partial<ChannelRow> = {}): ChannelRow => ({
  id: 'qa-phone-1', title: 'iPhone 13 128GB, used', description: 'Used iPhone 13, battery 88%, a scratch on the back.', images: ['https://x.test/a.jpg'], price: 7_500_000, currency: 'VND', priceUnit: 'VND',
  listingType: 'sell', categorySlug: 'electronics', categoryName: 'Electronics', subcategorySlug: 'phones-tablets', condition: 'used', status: 'active', verified: true,
  affiliateUrl: null, inScope: true, inSitemap: true, inLastSitemap: true, updatedAt: T, postedAt: T, ...o,
})
const by = (r: ReturnType<typeof listingChannels>, c: string) => r.channels.find((x) => x.channel === c)!

describe('one reviewed revision, every channel', () => {
  it('an active, reviewed phone is offered on all five channels', () => {
    const r = listingChannels(phone())
    expect(r.channels.map((c) => [c.channel, c.eligible, c.offered])).toEqual([['html', true, true], ['jsonld', true, true], ['feed', true, true], ['mcp', true, true], ['index_notification', true, true]])
    expect(by(r, 'index_notification').expected).toBe('submit')
    expect(r.url).toBe('https://eno.vn/listings/qa-phone-1')
  })
  it('before moderation (not verified) nothing is offered anywhere', () => {
    const r = listingChannels(phone({ verified: false, inSitemap: false, inLastSitemap: false }))
    expect(r.channels.every((c) => !c.eligible && !c.offered)).toBe(true)
    expect(by(r, 'index_notification').expected).toBe('none')
  })
  it('a removal is due only while the last sitemap sent still lists the URL: pulled by a moderator, sold, hidden, or edited down while live', () => {
    for (const o of [{ verified: false }, { status: 'sold' }, { status: 'hidden' }, { status: 'active' }, { affiliateUrl: 'https://p.test/x' }]) {
      const due = by(listingChannels(phone({ ...o, inSitemap: false, inLastSitemap: true })), 'index_notification')
      expect(due, JSON.stringify(o)).toMatchObject({ eligible: false, offered: false, expected: 'remove' })
      expect(due.reason).toContain('a removal notification is due')
      // the cron has run since (or the URL was never listed): nothing is due any more
      const done = by(listingChannels(phone({ ...o, inSitemap: false, inLastSitemap: false })), 'index_notification')
      expect(done, JSON.stringify(o)).toMatchObject({ eligible: false, offered: false, expected: 'none' })
      expect(done.reason).toMatch(/^not in the sitemap/)
    }
  })
  it('an unreadable snapshot is UNKNOWN, never "nothing is due"; a live listing in the sitemap needs no snapshot', () => {
    const r = by(listingChannels(phone({ status: 'sold', inSitemap: false, inLastSitemap: null })), 'index_notification')
    expect(r).not.toHaveProperty('expected')
    expect(r.reason).toContain('unknown')
    expect(by(listingChannels(phone({ inLastSitemap: null })), 'index_notification').expected).toBe('submit')
  })
  it('a row that is not live, or out of scope, is never "in the sitemap" whatever the caller says', () => {
    for (const o of [{ status: 'sold' }, { verified: false }, { inScope: false }]) expect(by(listingChannels(phone({ ...o, inSitemap: true })), 'index_notification')).toMatchObject({ eligible: false, offered: false, expected: 'remove' })
  })
  it('a live listing the sitemap leaves out (a thin or repeated import) is public and searchable, never "in the sitemap"', () => {
    const r = listingChannels(phone({ inSitemap: false, inLastSitemap: false }))
    expect(r.channels.map((c) => [c.channel, c.eligible])).toEqual([['html', true], ['jsonld', true], ['feed', true], ['mcp', true], ['index_notification', false]])
    expect(by(r, 'html').reason).toBe('public page, not in the sitemap')
  })
  it('a price change is a new revision, and the markup states the new price', () => {
    const a = listingChannels(phone()), b = listingChannels(phone({ price: 7_000_000, updatedAt: T + 3600_000 }))
    expect(a.revision).not.toBe(b.revision)
    expect(b.revisedAt).toBe(new Date(T + 3600_000).toISOString())
    expect(revisionOf(phone())).toBe(a.revision) // deterministic
  })
  it('a sold unit is offered nowhere: page noindex, SoldOut markup, out of feed, search and sitemap (removal)', () => {
    const r = listingChannels(phone({ status: 'sold', inSitemap: false }))
    expect(r.channels.map((c) => [c.channel, c.eligible, c.offered])).toEqual([['html', true, false], ['jsonld', true, false], ['feed', false, false], ['mcp', false, false], ['index_notification', false, false]])
    expect(by(r, 'jsonld').reason).toContain('SoldOut')
    expect(by(r, 'index_notification').expected).toBe('remove')
    expect(r.revision).not.toBe(listingChannels(phone()).revision)
  })
  it('a withdrawn (hidden) unit has no page, markup, feed row, search hit; a removal is due', () => {
    const r = listingChannels(phone({ status: 'hidden', inSitemap: false }))
    expect(r.channels.every((c) => !c.eligible && !c.offered)).toBe(true)
    expect(by(r, 'index_notification').expected).toBe('remove')
  })
  it('does not assume a destination takes it: eligibility is our side only, and rows the feed refuses stay out', () => {
    for (const o of [{ affiliateUrl: 'https://partner.test/x' }, { listingType: 'rent' }, { categorySlug: 'rentals', categoryName: 'Rentals' }, { priceUnit: 'VND/hour' }, { price: 0 }, { inScope: false }, { categorySlug: 'jobs', categoryName: 'Jobs' }]) {
      expect(by(listingChannels(phone(o as Partial<ChannelRow>)), 'feed').eligible, JSON.stringify(o)).toBe(false)
    }
    expect(by(listingChannels(phone()), 'feed').reason).toContain('our side only')
  })
  it('a policy-excluded title is not a feed row', () => {
    // the rule list is the feed's own (product-feed.test.ts holds the words); here only that the same function decides
    expect(readFileSync(join(__dirname, 'listing-channels.ts'), 'utf8')).toContain('goodsFeedExcluded(r.title) === null')
  })
  it('carries no seller data', () => {
    const json = JSON.stringify(listingChannels(phone()))
    expect(json).not.toMatch(/seller|email|@|owner/i)
    expect(Object.keys(listingChannels(phone())).sort()).toEqual(['channels', 'currency', 'listingId', 'price', 'revisedAt', 'revision', 'status', 'url', 'viewable'])
  })
  it('a listing nobody can open keeps its row but exports no price and no revision', () => {
    for (const o of [{ verified: false }, { status: 'hidden' }, { status: 'removed' }, { status: 'expired' }, { inScope: false }]) {
      const r = listingChannels(phone(o))
      expect(r.viewable).toBe(false)
      expect(r).not.toHaveProperty('price')
      expect(r).not.toHaveProperty('revision')
      expect(r.listingId).toBe('qa-phone-1')
    }
    for (const status of ['active', 'sold']) {
      const r = listingChannels(phone({ status }))
      expect(r).toMatchObject({ viewable: true, price: 7_500_000 })
      expect(r.revision).toBeTruthy()
    }
  })
  it('the feed route still filters the way this module says (source check)', () => {
    const feed = readFileSync(join(__dirname, '../app/api/feeds/google-shopping/route.ts'), 'utf8')
    for (const needle of ['verified: true', "status: 'active'", 'affiliateUrl: null', 'feedListingTypes()', 'feedCategories()', 'FEED_EXCLUDED_PRICE_UNITS']) expect(feed).toContain(needle)
    const sm = readFileSync(join(__dirname, 'sitemap.ts'), 'utf8')
    expect(sm).toContain("verified: true, status: 'active'")
    const ld = readFileSync(join(__dirname, 'listing-jsonld.ts'), 'utf8')
    expect(ld).toContain("l.status === 'sold' ? 'https://schema.org/SoldOut'")
  })
})

describe('exchange body', () => {
  const rows = Array.from({ length: 5 }, (_, i) => phone({ id: `r${i}`, updatedAt: T + i * 1000 }))
  const fetch = async (after: { t: number; id: string } | null, since: number | null, take: number) =>
    rows.filter((r) => (since === null || +r.updatedAt >= since) && (!after || +r.updatedAt > after.t || (+r.updatedAt === after.t && r.id > after.id))).slice(0, take)
  it('pages with an opaque cursor, bounded', async () => {
    const a = await buildListingChannelsExport(fetch, { limit: '2', cursor: null, since: null, now: T })
    if (!a.ok) throw new Error('x')
    expect(a.body.listings.map((l) => l.listingId)).toEqual(['r0', 'r1'])
    const b = await buildListingChannelsExport(fetch, { limit: '2', cursor: a.body.page.nextCursor, since: null, now: T })
    if (!b.ok) throw new Error('x')
    expect(b.body.listings.map((l) => l.listingId)).toEqual(['r2', 'r3'])
    const c = await buildListingChannelsExport(fetch, { limit: '2', cursor: b.body.page.nextCursor, since: null, now: T })
    expect(c.ok && c.body.listings.map((l) => l.listingId)).toEqual(['r4'])
    expect(c.ok && c.body.page.nextCursor).toBeNull()
    expect(a.body.schemaVersion).toBe('1.0.0')
    expect(a.body.definitions.notAcceptance).toContain('never means a destination accepted')
  })
  it('refuses bad input', async () => {
    for (const q of [{ limit: '0' }, { limit: 'x' }, { limit: '99999' }, { cursor: '!!' }, { since: 'yesterday' }]) {
      const r = await buildListingChannelsExport(fetch, { limit: null, cursor: null, since: null, now: T, ...q } as never)
      if (q.limit === '99999') expect(r.ok).toBe(false) // 5 digits
      else expect(r.ok).toBe(false)
    }
    expect(decodeCursor(encodeCursor({ t: 5, id: 'a' }))).toEqual({ t: 5, id: 'a' })
    const big = await buildListingChannelsExport(fetch, { limit: '9999', cursor: null, since: null, now: T })
    expect(big.ok && big.body.page.limit).toBe(200)
  })
  it('the route is OFF by default and token-gated', () => {
    const r = readFileSync(join(__dirname, '../app/api/reach/listing-channels/route.ts'), 'utf8')
    expect(r).toContain("process.env.REACH_LISTING_CHANNELS_EXPORT !== '1'")
    expect(r).toContain('timingSafeEqual')
    // whether a live row is in the sitemap is the sitemap's answer, never a second copy of its rule
    expect(r).toContain('submittedListingWhere({ id: { in: live } })')
    expect(r).toContain("kv.get('indexnow:v1:eno.vn')")
    const cron = readFileSync(join(__dirname, '../app/api/cron/indexnow/route.ts'), 'utf8')
    expect(cron).toContain("SNAPSHOT_KEY = 'indexnow:v1:eno.vn'")
    expect(r).toContain('status: 404')
  })
})

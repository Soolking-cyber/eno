import { beforeEach, describe, expect, it, vi } from 'vitest'

// ── Publish-time syndication posts only what is PUBLIC, here, now (audit #22) ─────────────────────

const h = vi.hoisted(() => ({
  row: null as null | { verified: boolean; status: string; sellerId: string },
  hidden: false,
  desk: false,
  quotaOk: true,
  quotaThrows: false,
  claims: 0,
}))
vi.mock('server-only', () => ({}))
vi.mock('./db', () => ({
  db: {
    listing: { findUnique: async () => h.row },
    $executeRaw: async () => { h.claims++; return 0 },
    $queryRaw: async () => [],
  },
}))
vi.mock('./edition-scope', () => ({
  isSellerHiddenHere: async () => h.hidden,
  isServicesDeskListing: async () => h.desk,
}))
vi.mock('./ratelimit', () => ({
  rateLimit: async () => { if (h.quotaThrows) throw new Error('db down'); return { success: h.quotaOk } },
}))

const fetchSpy = vi.fn(async (_url: RequestInfo | URL, _init?: RequestInit) => new Response('{"ok":true}', { status: 200 }))
vi.stubGlobal('fetch', fetchSpy)
vi.stubEnv('TELEGRAM_BOT_TOKEN', 't'); vi.stubEnv('TELEGRAM_CHAT_ID', 'c'); vi.stubEnv('FB_PAGE_ID', 'p'); vi.stubEnv('FB_PAGE_TOKEN', 'k')

const { syndicateListingIfPublic, priceLine } = await import('./syndicate')
const L = { id: 'l1', title: 'Bike', price: 1000000, currency: 'VND', location: 'HCM', district: null, image: null, categoryName: 'Vehicles' }
// Either channel counts as a post — the gate must stop BOTH.
const posted = () => fetchSpy.mock.calls.some(([u]) => /api\.telegram\.org|graph\.facebook\.com/.test(String(u)))

beforeEach(() => {
  fetchSpy.mockClear()
  h.row = { verified: true, status: 'active', sellerId: 's1' }; h.hidden = false; h.desk = false; h.quotaOk = true; h.quotaThrows = false; h.claims = 0
})

describe('syndicateListingIfPublic', () => {
  it('posts a public listing of a visible seller — to both channels', async () => {
    await syndicateListingIfPublic(L)
    const urls = fetchSpy.mock.calls.map(([u]) => String(u))
    expect(urls.some((u) => u.includes('api.telegram.org'))).toBe(true)
    expect(urls.some((u) => u.includes('graph.facebook.com'))).toBe(true)
  })

  it('⛔ not a listing moderation held (verified:false) or took off sale', async () => {
    h.row = { verified: false, status: 'active', sellerId: 's1' }
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
    h.row = { verified: true, status: 'hidden', sellerId: 's1' }
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
    h.row = null
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
  })

  it('⛔ not a seller this edition hides, and never the services desk', async () => {
    h.hidden = true
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
    h.hidden = false; h.desk = true
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
  })

  it('records a listing for the daily job only when the Page really got it', async () => {
    await syndicateListingIfPublic(L)
    expect(h.claims).toBe(1)
    vi.stubEnv('FB_PAGE_TOKEN', '')
    try { await syndicateListingIfPublic(L) } finally { vi.stubEnv('FB_PAGE_TOKEN', 'k') }
    expect(h.claims).toBe(1)
  })

  it('stops at the daily cap, and fails CLOSED if the limiter errors', async () => {
    h.quotaOk = false
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
    h.quotaOk = true; h.quotaThrows = true
    await syndicateListingIfPublic(L); expect(posted()).toBe(false)
  })
})

describe('the caption\'s money line — a JOB is posted as a salary, never as a sale price', () => {
  it('a job with a salary carries its period; one without says the pay is negotiable, never "0 đ"', () => {
    expect(priceLine({ price: 45_000_000, currency: '₫', listingType: 'job', priceUnit: 'VND/month' })).toBe('Lương: 45.000.000 đ / tháng')
    expect(priceLine({ price: 0, currency: '₫', listingType: 'job', priceUnit: 'VND/month' })).toBe('Lương: thỏa thuận')
    // An hourly service keeps its period (services › Pricing, 2026-10-14); a one-time one is a plain figure.
    expect(priceLine({ price: 150_000, currency: '₫', listingType: 'service', priceUnit: 'VND/hour' })).toBe('150.000 đ / giờ')
    expect(priceLine({ price: 150_000, currency: '₫', listingType: 'service', priceUnit: 'VND/service' })).toBe('150.000 đ')
    // A job whose unit was never stamped (switched from Wanted before the unit rule) is still monthly.
    expect(priceLine({ price: 12_000_000, currency: '₫', listingType: 'job', priceUnit: 'VND' })).toBe('Lương: 12.000.000 đ / tháng')
  })

  it('a RENT carries its period — per hour, day, week or month — and a bare VND claims none', () => {
    expect(priceLine({ price: 150_000, currency: '₫', listingType: 'rent', priceUnit: 'VND/day' })).toBe('150.000 đ / ngày')
    expect(priceLine({ price: 60_000, currency: '₫', listingType: 'rent', priceUnit: 'VND/hour' })).toBe('60.000 đ / giờ')
    expect(priceLine({ price: 900_000, currency: '₫', listingType: 'rent', priceUnit: 'VND/week' })).toBe('900.000 đ / tuần')
    expect(priceLine({ price: 8_000_000, currency: '₫', listingType: 'rent', priceUnit: 'VND/month' })).toBe('8.000.000 đ / tháng')
    expect(priceLine({ price: 8_000_000, currency: '₫', listingType: 'rent', priceUnit: 'VND' })).toBe('8.000.000 đ')
  })

  it('CONTROL: everything else keeps the plain price', () => {
    expect(priceLine({ price: 12_000_000, currency: '₫', listingType: 'sell', priceUnit: 'VND' })).toBe('12.000.000 đ')
    expect(priceLine({ price: 12_000_000, currency: '₫' })).toBe('12.000.000 đ')
  })
})

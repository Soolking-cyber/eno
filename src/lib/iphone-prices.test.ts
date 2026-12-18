import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * iPhone asking prices (src/lib/iphone-prices.ts): which model pages become rows, their order, the hourly snapshot the page and the
 * CSV share, and the file itself (src/app/iphone-prices-vietnam.csv/route.ts).
 */
const m = vi.hoisted(() => ({
  index: { bySlug: new Map<string, Record<string, unknown>>() },
  pages: [] as { slug: string }[],
  bands: new Map<string, Record<string, unknown> | null>(),
  reads: 0,
  fail: false,
}))

vi.mock('server-only', () => ({}))
vi.mock('@/lib/model-pages', () => ({
  modelPageIndex: async () => m.index,
  submittableModelPages: async () => m.pages,
  modelPagePath: (slug: string, lang: string) => (lang === 'vi' ? `/gia/${slug}` : `/price/${slug}`),
  loadModelBand: async (e: { slug: string }) => {
    m.reads++
    if (m.fail) throw new Error('db down')
    return m.bands.get(e.slug) ?? null
  },
}))

import { __resetIphonePrices, iphonePricesCsv, iphonePricesDataset, loadIphonePrices, sortIphoneRows, type IphonePriceRow } from './iphone-prices'
import { GET } from '@/app/iphone-prices-vietnam.csv/route'

const entry = (slug: string, name: string, model: string, over: Record<string, unknown> = {}) =>
  ({ slug, name, model, brandSlug: 'apple', subcategorySlug: 'phones-tablets', ...over })
const band = (n: number, sellers: number, p25: number, p75: number, claim = true) => ({ n, sellers, p25, p75, low: 1, high: 99_000_000, claim })

function seed() {
  const entries = [
    entry('apple-iphone-13', 'Apple iPhone 13', 'iPhone 13'),
    entry('apple-iphone-16-pro-max', 'Apple iPhone 16 Pro Max', 'iPhone 16 Pro Max'),
    entry('apple-iphone-16', 'Apple iPhone 16', 'iPhone 16'),
    entry('apple-iphone-16-pro', 'Apple iPhone 16 Pro', 'iPhone 16 Pro'),
    entry('apple-ipad-air', 'Apple iPad Air', 'iPad Air'),
    entry('apple-iphone-15-case', 'Apple iPhone 15', 'iPhone 15', { subcategorySlug: 'phone-cases' }),
    entry('samsung-galaxy-s24', 'Samsung Galaxy S24', 'Galaxy S24', { brandSlug: 'samsung' }),
    entry('apple-iphone-14-plus', 'Apple iPhone 14 Plus', 'iPhone 14 Plus'),
  ]
  m.index = { bySlug: new Map(entries.map((e) => [e.slug as string, e])) }
  m.pages = entries.map((e) => ({ slug: e.slug as string }))
  m.bands = new Map<string, Record<string, unknown> | null>([
    ['apple-iphone-13', band(7, 4, 8_700_000, 9_500_000)],
    ['apple-iphone-16-pro-max', band(40, 12, 25_000_000, 28_500_000)],
    ['apple-iphone-16', band(6, 3, 17_100_000, 17_600_000)],
    ['apple-iphone-16-pro', band(5, 2, 20_000_000, 22_000_000, false)],
    ['apple-ipad-air', band(9, 5, 10_000_000, 12_000_000)],
    ['apple-iphone-15-case', band(9, 5, 100_000, 200_000)],
    ['samsung-galaxy-s24', band(9, 5, 15_000_000, 17_000_000)],
    ['apple-iphone-14-plus', null],
  ])
  m.reads = 0
  m.fail = false
}

beforeEach(() => {
  __resetIphonePrices()
  seed()
})
afterEach(() => vi.useRealTimers())

describe('iPhone asking prices', () => {
  it('rows: Apple iPhones on the phone shelf whose band claims a market (5+ listings, 3+ sellers, a sane spread), newest first', async () => {
    const p = await loadIphonePrices(new Date('2026-12-11T03:00:00Z'))
    expect(p.rows.map((r) => r.slug)).toEqual(['apple-iphone-16-pro-max', 'apple-iphone-16', 'apple-iphone-13'])
    expect(p.rows[1]).toEqual({ slug: 'apple-iphone-16', name: 'Apple iPhone 16', n: 6, sellers: 3, p25: 17_100_000, p75: 17_600_000 })
    expect(p.computedAt).toBe('2026-12-11T03:00:00.000Z')
    // ⛔ never one seller's price: no lowest or highest listing in a row
    expect(Object.keys(p.rows[0])).not.toContain('low')
    expect(m.reads, 'one band read per iPhone page, none for the iPad, the case shelf or Samsung').toBe(5)
  })

  it('orders a generation Pro Max, Pro, Plus, plain, then older generations', () => {
    const r = (name: string): IphonePriceRow => ({ slug: name, name, n: 5, sellers: 3, p25: 1, p75: 2 })
    const names = ['Apple iPhone 15', 'Apple iPhone 16 Plus', 'Apple iPhone 16', 'Apple iPhone 16 Pro Max', 'Apple iPhone 16 Pro', 'Apple iPhone 17 Pro', 'Apple iPhone 16e']
    expect(sortIphoneRows(names.map(r)).map((x) => x.name)).toEqual([
      'Apple iPhone 17 Pro', 'Apple iPhone 16 Pro Max', 'Apple iPhone 16 Pro', 'Apple iPhone 16 Plus', 'Apple iPhone 16', 'Apple iPhone 16e', 'Apple iPhone 15',
    ])
  })

  it('one snapshot an hour, shared in flight; a failed read is not kept', async () => {
    const t0 = new Date('2026-12-11T03:00:00Z')
    const [a, b] = await Promise.all([loadIphonePrices(t0), loadIphonePrices(t0)])
    expect(a).toBe(b)
    expect(await loadIphonePrices(new Date(t0.getTime() + 59 * 60_000))).toBe(a)
    expect(m.reads).toBe(5)
    const c = await loadIphonePrices(new Date(t0.getTime() + 61 * 60_000))
    expect(c).not.toBe(a)
    __resetIphonePrices()
    m.fail = true
    await expect(loadIphonePrices(t0)).rejects.toThrow('db down')
    m.fail = false
    expect((await loadIphonePrices(t0)).rows).toHaveLength(3)
  })

  it('the CSV: one row per model, stamped with the snapshot, linking each model page; formula-safe', () => {
    const csv = iphonePricesCsv({ computedAt: '2026-12-11T03:00:00.000Z', rows: [{ slug: 'apple-iphone-16', name: '=Apple iPhone 16', n: 6, sellers: 3, p25: 17_100_000, p75: 17_600_000 }] })
    expect(csv).toBe(
      'computed_utc,model,listings,sellers,typical_asking_low_vnd,typical_asking_high_vnd,page_url\r\n' +
      "2026-12-11T03:00:00.000Z,'=Apple iPhone 16,6,3,17100000,17600000,https://eno.vn/price/apple-iphone-16\r\n",
    )
  })
})

describe('the Dataset JSON-LD (on /buying-a-used-iphone-vietnam)', () => {
  const site = { origin: 'https://eno.vn', url: 'https://eno.vn/buying-a-used-iphone-vietnam', siteName: 'eno.vn' }

  it('covers the snapshot\'s day in Ho Chi Minh City — never a range of posting dates — and names no version', () => {
    // 18:09 UTC on 17 December is 01:09 on 18 December in Ho Chi Minh City.
    const ld = iphonePricesDataset({ rows: [], computedAt: '2026-12-17T18:09:00.000Z' }, site)
    expect([ld.temporalCoverage, ld.dateModified]).toEqual(['2026-12-18', '2026-12-17T18:09:00.000Z'])
    expect(ld).not.toHaveProperty('version')
    expect(ld.usageInfo).toBe('https://eno.vn/buying-a-used-iphone-vietnam#cite')
    expect(ld.distribution).toEqual([{ '@type': 'DataDownload', encodingFormat: 'text/csv', contentUrl: 'https://eno.vn/iphone-prices-vietnam.csv' }])
  })

  it('leaves the coverage out when the snapshot time does not parse, rather than throwing', () => {
    expect(iphonePricesDataset({ rows: [], computedAt: 'not a time' }, site)).not.toHaveProperty('temporalCoverage')
  })
})

describe('/iphone-prices-vietnam.csv', () => {
  it('serves the snapshot as CSV, revalidated each time, pointing at the cite box and the licence', async () => {
    const res = await GET()
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('text/csv; charset=utf-8')
    expect(res.headers.get('cache-control')).toBe('no-cache')
    expect(res.headers.get('link')).toMatch(/\/buying-a-used-iphone-vietnam#cite>; rel="describedby", <https:\/\/creativecommons\.org\/licenses\/by\/4\.0\/>; rel="license"$/)
    const body = await res.text()
    expect(body.split('\r\n').filter(Boolean)).toHaveLength(4)
  })

  it('a failed read or no rows is a 503 nobody caches, never a header-only 200', async () => {
    m.fail = true
    const res = await GET()
    expect(res.status).toBe(503)
    expect(res.headers.get('cache-control')).toBe('no-store')
    __resetIphonePrices()
    m.fail = false
    m.pages = []
    expect((await GET()).status).toBe(503)
  })
})

import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import type { RentIndex, Stats } from '@/lib/rent-index'

/**
 * /og/charts/<page>[.vi].png: the answers around the picture (unknown file, query string, failed read, no chart) and a real
 * render of each chart — next/og draws it here as it does on the box, so a layout the renderer refuses fails this test.
 */
const h = vi.hoisted(() => ({
  lookup: { known: false } as { known: true; index: unknown } | { known: false },
  coffee: null as unknown,
  coffeeReads: 0,
}))
vi.mock('@/app/[lang]/hcmc-rent-index/load-rent-index', () => ({ loadRentIndex: async () => h.lookup }))
vi.mock('@/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices', () => ({
  loadCoffeePrices: async () => {
    h.coffeeReads++
    return h.coffee
  },
}))

const stats = (n: number, median: number | null): Stats => ({ n, median, p25: median && median * 0.7, p75: median && median * 1.4, nArea: n, medianPerM2: null })
const index = (count: number) =>
  ({
    computedAt: '2026-12-08T19:02:16.427Z',
    cityWide: { apartment: stats(4132, 5_500_000) },
    districts: Array.from({ length: count }, (_, i) => ({ slug: `d${i}`, name: `Quận ${i + 1}`, nameEn: `District ${i + 1}`, partOf: null, total: 90 - i, cells: { apartment: stats(90 - i, 6_000_000 + i * 2_000_000) }, bands: {} })),
  }) as unknown as RentIndex
const lot = (id: string, title: string, prices: number[]) => ({
  id, title, titleVi: null, sellerName: 'eno Trading', kind: 'commercial', price: prices.at(-1)!, perBag: 0, perTonne: 0,
  series: prices.map((price, i) => ({ day: `2026-11-${String(10 + i).padStart(2, '0')}`, price })),
})

type Route = typeof import('./route')
let route: Route
beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  route = await import('./route')
})
afterAll(() => { vi.unstubAllEnvs() })
beforeEach(() => { h.lookup = { known: false } })

const get = (file: string, query = '') => route.GET(new Request(`https://eno.vn/og/charts/${file}${query}`), { params: Promise.resolve({ file }) })
const isPng = async (r: Response) => {
  const b = new Uint8Array(await r.arrayBuffer())
  return b.length > 5000 && [137, 80, 78, 71].every((v, i) => b[i] === v)
}

describe('/og/charts', () => {
  it('answers only its own files', async () => {
    expect((await get('other.png')).status).toBe(404)
    expect((await get('hcmc-rent-index.ko.png')).status).toBe(404)
  })

  it('sends a query string to the bare path, so it cannot key a fresh render', async () => {
    const r = await get('hcmc-rent-index.png', '?v=1')
    expect(r.status).toBe(308)
    expect(r.headers.get('location')).toBe('/og/charts/hcmc-rent-index.png')
  })

  it('a failed read is a 503 nobody keeps, never a picture of nothing', async () => {
    const r = await get('hcmc-rent-index.png')
    expect(r.status).toBe(503)
    expect(r.headers.get('cache-control')).toBe('no-store')
  })

  it('no chart on the page is no picture', async () => {
    h.lookup = { known: true, index: index(2) }
    expect((await get('hcmc-rent-index.png')).status).toBe(404)
  })

  it('draws the rent index in both languages, cached at the edge for hours', async () => {
    h.lookup = { known: true, index: index(20) }
    for (const file of ['hcmc-rent-index.png', 'hcmc-rent-index.vi.png']) {
      const r = await get(file)
      expect(r.status, file).toBe(200)
      expect(r.headers.get('content-type')).toBe('image/png')
      expect(r.headers.get('cache-control')).toContain('s-maxage=21600')
      expect(await isPng(r), file).toBe(true)
    }
  }, 60_000)

  it('draws again when anything it shows changes, even on the same snapshot date (gate review)', async () => {
    h.lookup = { known: true, index: index(20) }
    const before = new Uint8Array(await (await get('hcmc-rent-index.png')).arrayBuffer())
    const same = new Uint8Array(await (await get('hcmc-rent-index.png')).arrayBuffer())
    expect(Buffer.compare(before, same)).toBe(0)
    const renamed = index(20) as unknown as { districts: { nameEn: string }[] }
    renamed.districts[0].nameEn = 'Renamed district'
    h.lookup = { known: true, index: renamed }
    const after = new Uint8Array(await (await get('hcmc-rent-index.png')).arrayBuffer())
    expect(Buffer.compare(before, after)).not.toBe(0)
  }, 60_000)

  it('a face it cannot read is a 503 nobody keeps', async () => {
    vi.resetModules()
    vi.doMock('node:fs/promises', async (orig) => ({ ...(await orig<typeof import('node:fs/promises')>()), readFile: async () => { throw new Error('gone') } }))
    const broken = await import('./route')
    h.lookup = { known: true, index: index(20) }
    const r = await broken.GET(new Request('https://eno.vn/og/charts/hcmc-rent-index.png'), { params: Promise.resolve({ file: 'hcmc-rent-index.png' }) })
    expect(r.status).toBe(503)
    expect(r.headers.get('cache-control')).toBe('no-store')
    vi.doUnmock('node:fs/promises')
  })

  it('draws the coffee lots, reads them at most once an hour, and holds a failure', async () => {
    h.coffee = null
    expect((await get('robusta-coffee-price-vietnam.png')).status).toBe(503)
    const reads = h.coffeeReads
    expect((await get('robusta-coffee-price-vietnam.png')).status).toBe(503)
    expect(h.coffeeReads, 'a failure is held, not retried on every request').toBe(reads)
  })
})

describe('/og/charts coffee, read once', () => {
  beforeAll(async () => {
    vi.resetModules()
    route = await import('./route')
  })
  it('draws it, then serves later requests from the hour-old read', async () => {
    h.coffee = { pricedAt: '2026-12-01T00:00:00Z', readAt: '2026-12-09T00:00:00Z', lastChangeAt: null, lots: [lot('a', 'Robusta S18 wet polished', [95_000, 96_000, 96_500]), lot('b', 'Robusta S16 natural', [88_000, 87_000])] }
    const before = h.coffeeReads
    const r = await get('robusta-coffee-price-vietnam.vi.png')
    expect(r.status).toBe(200)
    expect(await isPng(r)).toBe(true)
    expect((await get('robusta-coffee-price-vietnam.png')).status).toBe(200)
    expect(h.coffeeReads - before).toBe(1)
  }, 60_000)
})

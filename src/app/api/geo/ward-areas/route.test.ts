import { NextRequest } from 'next/server'
import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * /api/geo/ward-areas — the browse map's ward centres (owner 2026-12-10). It reads the outline cache only, and only for a
 * real ward of the province the city names; a known ward with nothing cached comes back `cold` for the explorer to warm.
 */
const h = vi.hoisted(() => ({ rows: [] as { key: string; geojson: unknown; found: boolean }[], asked: [] as unknown[], fail: false }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({
  db: {
    $queryRaw: async (q: { values?: unknown[] }) => {
      if (h.fail) throw new Error('down')
      h.asked.push(q?.values ?? [])
      return h.rows
    },
  },
}))

const box = (w: number, s: number, e: number, n: number) => ({ type: 'Polygon', coordinates: [[[w, s], [e, s], [e, n], [w, n], [w, s]]] })
const HOI_AN = 'ward|đà nẵng|hội an'
const CAM_LE = 'ward|đà nẵng|cẩm lệ'

const load = async () => (await import('./route')).GET
const get = async (GET: Awaited<ReturnType<typeof load>>, pairs: string[]) => {
  const q = new URLSearchParams()
  for (const p of pairs) q.append('w', p)
  const res = await GET(new NextRequest(`https://eno.vn/api/geo/ward-areas?${q}`))
  return { res, body: (await res.json()) as { areas: Record<string, { lat: number; lng: number; radiusM: number }>; cold: { keys: string[]; name: string; province: string }[] } }
}

beforeEach(() => { h.rows = []; h.asked = []; h.fail = false; vi.resetModules() })

describe('/api/geo/ward-areas', () => {
  it('a cached ward comes back as its centre, keyed as the map looks it up', async () => {
    h.rows = [{ key: HOI_AN, geojson: box(108.304, 15.855, 108.361, 15.886), found: true }]
    const { body, res } = await get(await load(), ['Đà Nẵng|Hội An'])
    expect(body.areas['danang|hoian'].lat).toBeCloseTo(15.8705, 3)
    expect(body.areas['danang|hoian'].lng).toBeCloseTo(108.3325, 3)
    expect(body.cold).toEqual([])
    expect(res.headers.get('cache-control')).toContain('s-maxage=3600')
  })

  it('a known ward with nothing cached is `cold`, under its official province, with a short edge life', async () => {
    const { body, res } = await get(await load(), ['Đà Nẵng|Cẩm Lệ'])
    expect(body.areas).toEqual({})
    expect(body.cold).toEqual([{ keys: ['danang|camle'], name: 'Cẩm Lệ', province: 'Đà Nẵng' }])
    expect(res.headers.get('cache-control')).toContain('s-maxage=300')
  })

  it('"Ho Chi Minh City" and other city spellings ask under the official province', async () => {
    const { body } = await get(await load(), ['Ho Chi Minh City|Sài Gòn'])
    expect(body.cold).toEqual([{ keys: ['hochiminhcity|saigon'], name: 'Sài Gòn', province: 'Hồ Chí Minh' }])
  })

  it('one ward under two city spellings: each spelling gets its centre, cold or cached (Opus gate)', async () => {
    const pairs = ['Ho Chi Minh City|Sài Gòn', 'Hồ Chí Minh|Sài Gòn']
    const cold = await get(await load(), pairs)
    expect(cold.body.cold).toEqual([{ keys: ['hochiminhcity|saigon', 'hochiminh|saigon'], name: 'Sài Gòn', province: 'Hồ Chí Minh' }])
    vi.resetModules()
    h.rows = [{ key: 'ward|hồ chí minh|sài gòn', geojson: box(106.69, 10.77, 106.71, 10.79), found: true }]
    const warm = await get(await load(), pairs)
    expect(Object.keys(warm.body.areas).sort()).toEqual(['hochiminhcity|saigon', 'hochiminh|saigon'])
  })

  it('⛔ anything not a ward of that province never reaches the database', async () => {
    const { body } = await get(await load(), ['Hà Nội|Hội An', 'Hà Nội|Bắc Từ Liêm', 'Atlantis|Hội An', 'no-bar', '|Hội An', `Đà Nẵng|${'x'.repeat(200)}`])
    expect(body).toEqual({ areas: {}, cold: [] })
    expect(h.asked).toEqual([])
  })

  it('a cached miss (OSM has no outline) is neither an area nor cold — and is read again, so a ward OSM gains is drawn', async () => {
    const GET = await load()
    h.rows = [{ key: CAM_LE, geojson: null, found: false }]
    expect((await get(GET, ['Đà Nẵng|Cẩm Lệ'])).body).toEqual({ areas: {}, cold: [] })
    h.rows = [{ key: CAM_LE, geojson: box(108.158, 15.993, 108.221, 16.038), found: true }]
    expect(Object.keys((await get(GET, ['Đà Nẵng|Cẩm Lệ'])).body.areas)).toEqual(['danang|camle'])
  })

  it('a ward written without accents asks under its own name — one outline for every spelling', async () => {
    h.rows = [{ key: HOI_AN, geojson: box(108.304, 15.855, 108.361, 15.886), found: true }]
    const { body } = await get(await load(), ['Da Nang|Hoi An'])
    expect(Object.keys(body.areas)).toEqual(['danang|hoian'])
    expect(h.asked[0]).toEqual([HOI_AN])
  })

  it('an outline read once is not read again by this process', async () => {
    const GET = await load()
    h.rows = [{ key: HOI_AN, geojson: box(108.304, 15.855, 108.361, 15.886), found: true }]
    await get(GET, ['Đà Nẵng|Hội An'])
    h.rows = []
    const { body } = await get(GET, ['Đà Nẵng|Hội An'])
    expect(body.areas['danang|hoian']).toBeTruthy()
    expect(h.asked.length).toBe(1)
  })

  it('the cache unreadable: nothing, never an error, and nothing cached at the edge', async () => {
    h.fail = true
    const { body, res } = await get(await load(), ['Đà Nẵng|Hội An'])
    expect(res.status).toBe(200)
    expect(body).toEqual({ areas: {}, cold: [] })
    expect(res.headers.get('cache-control')).toBe('no-store')
  })

  it('at most 40 pairs are read', async () => {
    const pairs = Array.from({ length: 60 }, () => 'Đà Nẵng|Hội An').map((p, i) => (i < 45 ? p : 'Đà Nẵng|Cẩm Lệ'))
    const { body } = await get(await load(), pairs)
    expect(body.cold.map((c) => c.name)).toEqual(['Hội An'])
  })
})

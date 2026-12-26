// What the geo, geocode and fx handlers answer to made-up requests and made-up outside answers: the real handlers, called as functions,
// with `fetch`, the clock and the database in this file's hands. rust/crates/eno-geo/tests/cases.rs asks the Rust routes the same.
// The inputs come from a fixed seed, so the file only changes when the code does. For a far larger set, once:
//   bun scripts/contract/geo-cases.ts <file> <cases per route>
import { state, type WithPrivate } from './stubs'
import './geo'

type Upstream = { status: number; body: string }
type Row = { key: string; geojson: unknown; found: boolean }
export type GeoCase = {
  path: string
  /** The outside answers in the order the calls are made; one call more than there are answers fails. */
  upstream: Upstream[]
  /** Rows of "GeoBoundary"; null: the database is away. */
  rows: Row[] | null
  answer: { status: number; headers: Record<string, string>; body: string }
  calls: string[]
  saved: [key: string, geojson: string | null, found: boolean] | null
}

type Handler = (req: never, ctx: never) => Promise<Response>

/** mulberry32 */
function random(seed: number) {
  const next = () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  const int = (n: number) => Math.floor(next() * n)
  return { next, int, chance: (p: number) => next() < p, pick: <T>(list: readonly T[]): T => list[int(list.length)] }
}
type Random = ReturnType<typeof random>

const NOT_JSON = ['', '{', '<html>', '[1,]', 'null', '0', '""', '[]', '{}', 'true', '[null]', '[[]]', '[1,"a"]', '\ufeff{}']
/** What a field may hold instead of what it should. */
const WRONG = [null, 0, 1.5, '', ' ', 'x', '10.5', true, false, [], [7], ['a', 'b'], {}, { a: 1 }, -0, 1e21, 'Quận 1']

function spelled(r: Random, name: string): string {
  return r.pick([(s: string) => s, (s: string) => s, (s: string) => s.toUpperCase(), (s: string) => s.normalize('NFD'), (s: string) => ` ${s} `, (s: string) => s.toLowerCase(), (s: string) => (r.chance(0.3) ? s.normalize('NFD').replace(/[\u0300-\u036f]/g, '') : s), (s: string) => (r.chance(0.3) ? s.replace(' ', '  ') : s)])(name)
}

function ring(r: Random, points: number, broken: boolean): unknown[] {
  const [x, y, size] = [102 + r.next() * 8, 8.5 + r.next() * 14, 0.0005 + r.next() ** 3 * 0.2]
  const out: unknown[] = Array.from({ length: points }, (_, i) => {
    const at = (i / points) * 2 * Math.PI
    const wobble = 1 + (r.next() - 0.5) * r.pick([0, 0.001, 0.05, 0.6])
    return [Number((x + Math.cos(at) * size * wobble).toFixed(7)), Number((y + Math.sin(at) * size * wobble).toFixed(7))]
  })
  if (r.chance(0.5)) out.reverse()
  if (!r.chance(0.05)) out.push(out[0])
  if (r.chance(0.1)) out.splice(1, 0, out[0], out[0])
  if (broken) out[r.int(out.length)] = r.pick([null, 5, [], [106.7], ['106.7', '10.7'], [null, null], [106.7, 10.7, 3], {}, [106.7, 'x']])
  return out
}

function geometry(r: Random): unknown {
  const broken = r.chance(0.08)
  const rings = () => Array.from({ length: r.pick([1, 1, 1, 2]) }, () => ring(r, r.pick([1, 2, 3, 4, 8, 14, 24]), broken && r.chance(0.5)))
  if (r.chance(0.04)) return r.pick(WRONG)
  if (r.chance(0.04)) return { type: r.pick(['Polygon', 'MultiPolygon']), coordinates: r.pick([...WRONG, [[]], [[[]]], [null], ['abcd']]) }
  if (r.chance(0.06)) return { type: r.pick(['Point', 'LineString']), coordinates: [106.7, 10.7] }
  return r.chance(0.65) ? { type: 'Polygon', coordinates: rings() } : { type: 'MultiPolygon', coordinates: Array.from({ length: 1 + r.int(3) }, rings) }
}

const PREFIXES = ['', '', 'Phường ', 'Quận ', 'Huyện ', 'Thành phố ', 'Thị trấn ', 'Thị xã ', 'Xã ', 'Ấp ', 'P. ', 'TT.', 'Khu phố ', 'phường ', 'Làng ', 'Bản']
function outlines(r: Random, name: string, province: string): Upstream {
  if (r.chance(0.04)) return { status: 200, body: r.pick(NOT_JSON) }
  if (r.chance(0.04)) return { status: r.pick([404, 429, 500, 503, 204]), body: '[]' }
  const plain = name.replace(/\s*\(.*\)$/, '').replace(/^(TP|Quận) /, r.pick(['', '$&', 'Quận ', 'Thành phố ']))
  const one = () => {
    if (r.chance(0.01)) return r.pick([null, 5, 'x', []])
    const o: Record<string, unknown> = {
      place_id: r.int(1e6), category: r.chance(0.85) ? 'boundary' : 'place', type: r.pick(['administrative', 'administrative', 'historic', 'postal_code']),
      display_name: `${r.pick(PREFIXES)}${spelled(r, r.chance(0.85) ? plain : 'Nơi Khác')}${r.pick([', ', ',', ''])}${spelled(r, r.pick([province, province, 'Đồng Nai']))}, Việt Nam`,
      geojson: geometry(r),
    }
    if (r.chance(0.03)) o.display_name = r.pick(WRONG)
    if (r.chance(0.03)) delete o[r.pick(Object.keys(o))]
    return o
  }
  return { status: 200, body: JSON.stringify(Array.from({ length: r.pick([0, 1, 1, 2, 4]) }, one)) }
}

const wrong = (r: Random, p: number, v: unknown) => (r.chance(p) ? r.pick(WRONG) : v)
const query = (o: Record<string, string | string[] | undefined>) => {
  const q = new URLSearchParams()
  for (const [k, v] of Object.entries(o)) for (const one of [v].flat()) if (one !== undefined) q.append(k, one)
  return q.size ? `?${q}` : ''
}

const PLACES = ['Song Hành', 'McDonald\'s', 'Đường  số 7', 'Vincom Thảo Điền', 'Hồ Chí Minh', 'Huế City', 'Hanoi', 'Hà Nội', 'Ho Chi Minh City', 'Thành phố Hồ Chí Minh', 'TP. Hồ Chí Minh', 'TP Hải Phòng', 'Haiphong City', 'An Khánh', 'an khanh', 'Quận 1', 'District 7', 'Thủ Đức', 'Phú Nhuận', 'Tỉnh Thanh Hóa', 'Thanh Hóa City', 'Ấp 43', 'ẤP 43', '🍜 Phở'.repeat(3), 'x'.repeat(119) + '🍜y', '李小龙', 'Ω ΑΣ', 'İstanbul']

async function search(r: Random): Promise<[string, Upstream[]]> {
  const q = r.pick(['  12  Trần   Não ', 'ab', 'a b', 'PHỞ hòa', '', ' \u00a0\u2003 xyz\ufeff ', `${'đường '.repeat(40)}`, `${'a'.repeat(159)}🍜🍜`, 'a+b&c=d#e%', '12/3 "quoted"', '🍜🍜', '\u0000abc'])
  const row = () => (r.chance(0.02) ? r.pick([null, 5, 'x']) : {
    display_name: wrong(r, 0.12, `${r.pick(PLACES)}, ${r.pick(PLACES)}${r.pick([', Việt Nam', ', Vietnam', ',VIET NAM', ', VIỆT NAM', ' Vietnam', ', Vietnam ', ''])}`),
    lat: wrong(r, 0.15, r.pick(['10.8016000', '8', '23.6', '23.60001', ' 10.5 ', '1e1', 10.25, '10,5', '0x0A'])), lon: wrong(r, 0.15, r.pick(['106.7371', '102', '110', '110.1', '+106.5', 106.123456789012, 'Infinity'])),
  })
  const body = r.chance(0.1) ? r.pick(NOT_JSON) : JSON.stringify(Array.from({ length: r.int(6) }, row))
  return [`/api/geocode/search${query({ q: r.chance(0.7) ? `${r.pick(PLACES)} ${r.int(1e6)}` : q, lang: r.pick(['vi', 'en', 'VI', undefined]) })}`, [{ status: r.chance(0.06) ? r.pick([400, 429, 500]) : 200, body }]]
}

async function suggest(r: Random): Promise<[string, Upstream[]]> {
  const feature = () => (r.chance(0.02) ? r.pick([null, 5, 'x']) : {
    geometry: wrong(r, 0.03, { coordinates: wrong(r, 0.04, [wrong(r, 0.05, r.pick([106.7416, 106.7416, 106.74203, 102, 117.5, 117.6, '106.7'])), wrong(r, 0.05, r.pick([10.80244, 10.80244, 10.8028, 6, 23.6, 23.7]))]) }),
    properties: wrong(r, 0.03, Object.fromEntries(['name', 'housenumber', 'street', 'district', 'city', 'county', 'state'].filter(() => r.chance(0.6)).map((k) => [k, wrong(r, 0.05, r.pick(PLACES))]).concat(r.chance(0.5) ? [['osm_key', r.pick(['place', 'boundary', 'amenity', 'highway'])]] : []))),
  })
  const body = r.chance(0.1) ? r.pick(NOT_JSON) : JSON.stringify({ features: wrong(r, 0.04, Array.from({ length: r.int(7) }, feature)) })
  const at = () => r.pick(['10.8', '10.80005', '-0.001', '0', '', 'x', '90', '91', '181', '106.74', '1e1', ' 10 ', 'Infinity', '0x10', '10.00005', '1.005', undefined])
  return [`/api/geocode/suggest${query({ q: r.chance(0.8) ? r.pick(PLACES) : r.pick(['ab', '', '  a  b ', `${'b'.repeat(119)}🍜`]), lang: r.pick(['vi', 'en', undefined]), lat: at(), lng: at() })}`, [{ status: r.chance(0.1) ? r.pick([400, 404, 500]) : 200, body }]]
}

async function reverse(r: Random): Promise<[string, Upstream[]]> {
  const at = () => r.pick(['10.787312', '106.749811', '-10.00005', '1e1', '0x6A', ' 10 ', '', 'x', 'Infinity', '1e21', '10.7873\u00a0', '+5', '.5', '5.', '-0', '1.00005', String(r.next() * 180), String(r.next() * 180), String(r.next() * 180)])
  const comp = () => (r.chance(0.01) ? r.pick([null, 5, 'x', {}]) : { long_name: wrong(r, 0.05, r.pick(PLACES)), types: wrong(r, 0.01, [r.pick(['administrative_area_level_1', 'administrative_area_level_2', 'administrative_area_level_3', 'sublocality_level_1', 'sublocality_level_2', 'sublocality', 'locality', 'neighborhood', 'route']), 'political']) })
  const google = r.chance(0.1) ? r.pick(NOT_JSON) : JSON.stringify({
    status: r.chance(0.7) ? 'OK' : r.pick(['ZERO_RESULTS', 'OVER_QUERY_LIMIT', null]),
    results: wrong(r, 0.04, Array.from({ length: r.int(4) }, () => (r.chance(0.02) ? r.pick([null, 5]) : { formatted_address: wrong(r, 0.06, `${r.pick(PLACES)}, ${r.pick(PLACES)}${r.pick([', Vietnam', 'vietnam', ', Việt Nam', ''])}`), address_components: wrong(r, 0.05, Array.from({ length: r.int(6) }, comp)) }))),
  })
  const keys = ['house_number', 'road', 'quarter', 'suburb', 'ward', 'neighbourhood', 'village', 'hamlet', 'city_district', 'municipality', 'district', 'county', 'city', 'town', 'state', 'region', '7']
  const nominatim = r.chance(0.1) ? r.pick(NOT_JSON) : JSON.stringify({ display_name: wrong(r, 0.1, r.pick(PLACES)), address: wrong(r, 0.06, Object.fromEntries(keys.filter(() => r.chance(0.35)).map((k) => [k, wrong(r, 0.06, r.pick(PLACES))]))) })
  const status = () => (r.chance(0.08) ? 500 : 200)
  return [`/api/reverse-geocode${query({ lat: at(), lng: at(), lang: r.pick(['vi', 'en', undefined]) })}`, [{ status: status(), body: google }, { status: status(), body: nominatim }]]
}

async function fx(r: Random): Promise<[string, Upstream[]]> {
  const rates = Object.fromEntries(['VND', 'USD', 'KRW', '7', '10', 'BTC'].filter(() => r.chance(0.7)).map((k) => [k, r.pick([1, 0.000038, 4.1e-10, 1e-7, 123456789.125, 1e21, 26350.5])]))
  const body = r.chance(0.2) ? r.pick(NOT_JSON) : JSON.stringify({ result: r.chance(0.85) ? 'success' : r.pick(['error', null, true]), time_last_update_unix: wrong(r, 0.2, 1766620951), rates: wrong(r, 0.2, rates) })
  return ['/api/fx', [{ status: r.chance(0.2) ? r.pick([500, 404, 201]) : 200, body }]]
}

export async function geoCases(perRoute = 30): Promise<GeoCase[]> {
  const units = (await import('../../../src/data/vn-units.json')).default
  const { DISTRICTS } = await import('../../../src/components/marketplace/listings-explorer.constants')
  const { PROVINCE_ALIASES } = await import('../../../src/lib/vn-ward-pairs')
  const { boundaryCacheKey } = await import('../../../src/lib/geo-boundary')
  const { NextRequest } = await import('next/server')
  const routes: Record<string, Handler> = {
    '/api/geo': (await import('../../../src/app/api/geo/route')).GET,
    '/api/geo/boundary': (await import('../../../src/app/api/geo/boundary/route')).GET,
    '/api/geo/boundaries': (await import('../../../src/app/api/geo/boundaries/route')).GET,
    '/api/geo/ward-areas': (await import('../../../src/app/api/geo/ward-areas/route')).GET,
    '/api/geocode/search': (await import('../../../src/app/api/geocode/search/route')).GET,
    '/api/geocode/suggest': (await import('../../../src/app/api/geocode/suggest/route')).GET,
    '/api/reverse-geocode': (await import('../../../src/app/api/reverse-geocode/route')).GET,
    '/api/fx': (await import('../../../src/app/api/fx/route')).GET,
  } as unknown as Record<string, Handler>
  const areaMemo = (await import('../../../src/app/api/geo/ward-areas/route') as unknown as WithPrivate).__contract.areaMemo as Map<string, unknown>
  const hcmc = units.find((p) => p.code === '79')
  if (!hcmc) throw new Error('vn-units.json has no Ho Chi Minh City')
  const districts = DISTRICTS.filter((d) => d.slug !== 'all')

  const geo = (r: Random): [string, Upstream[]] => {
    const p = r.pick(units.filter((u) => u.wards.length < 60))
    return [`/api/geo${query({ type: r.pick(['wards', 'wards', 'WARDS', 'provinces', undefined]), province: r.chance(0.8) ? p.code : r.pick(['0', '', '079', undefined]), grouped: r.pick(['1', 'true', undefined]) })}`, []]
  }
  const boundary = (r: Random, i: number): [string, Upstream[]] => {
    const district = i % 2 === 0
    const p = district ? hcmc : r.pick(units)
    const unit = district ? districts[(i / 2) % districts.length] : r.pick(p.wards)
    const [name, province] = [spelled(r, r.pick([unit.name, unit.name, unit.nameEn])), spelled(r, r.pick([p.name, p.nameEn]))]
    const kind = r.chance(0.96) ? (district ? 'district' : 'ward') : r.pick(['', 'WARD', undefined, district ? 'ward' : 'district'])
    return [`/api/geo/boundary${query({ kind, name: r.chance(0.97) ? name : r.pick(['', 'x'.repeat(81), undefined]), province: r.chance(0.97) ? province : r.pick(['', 'Atlantis', undefined]) })}`, Array.from({ length: 6 }, () => outlines(r, unit.name, p.name))]
  }
  const stored = (r: Random, key: string): Row[] => (r.chance(0.12) ? [] : r.chance(0.2) ? [{ key, geojson: null, found: false }] : [{ key, geojson: r.chance(0.03) ? null : geometry(r), found: true }])
  const boundaries = (r: Random, i: number): [string, Upstream[], Row[] | null] => {
    const p = r.chance(0.8) ? hcmc : r.pick(units)
    // Whole lists are long: only a few districts have a row, except in every eighth case, where all do and most are misses.
    const rows = districts.flatMap((d) => { const key = boundaryCacheKey('district', d.name, p.name); return i % 8 === 0 ? [{ key, geojson: d.slug === 'd1' ? geometry(r) : null, found: d.slug === 'd1' }] : r.chance(0.15) ? stored(r, key) : [] })
    return [`/api/geo/boundaries${query({ province: r.chance(0.92) ? spelled(r, r.pick([p.name, p.nameEn])) : r.pick(['', 'Sài Gòn', undefined]) })}`, [], r.chance(0.05) ? null : rows]
  }
  const aliases = Object.keys(PROVINCE_ALIASES)
  const areas = (r: Random): [string, Upstream[], Row[] | null] => {
    const rows: Row[] = []
    const w = Array.from({ length: r.pick([0, 1, 2, 5, 9]) }, () => {
      const p = r.chance(0.6) ? hcmc : r.pick(units)
      const u = r.pick(p.wards)
      const key = boundaryCacheKey('ward', u.name, p.name)
      if (!rows.some((x) => x.key === key)) rows.push(...stored(r, key))
      const pair = () => `${spelled(r, r.pick([p.name, p.nameEn, ...(p === hcmc ? ['TP. HCM', 'saigon', 'Bình Dương'] : []), r.pick(aliases)]))}${r.pick(['|', '|', '|', ' | '])}${spelled(r, r.pick([u.name, u.nameEn]))}`
      return r.chance(0.05) ? r.pick(['', '|', 'x', '|x', 'constructor|x', 'y'.repeat(161)]) : r.chance(0.3) ? [pair(), pair()] : pair()
    }).flat()
    return [`/api/geo/ward-areas${query({ w: r.chance(0.03) ? Array.from({ length: 12 }, () => w).flat().slice(0, 60) : w })}`, [], r.chance(0.05) ? null : rows]
  }

  // The first and the third answer whole tables: fewer of them keep the file small.
  const share = [0.08, 1.5, 0.2, 0.7, 1, 1, 1, 0.3]
  const makers: ((r: Random, i: number) => [string, Upstream[], (Row[] | null)?] | Promise<[string, Upstream[], (Row[] | null)?]>)[] = [geo, boundary, boundaries, areas, search, suggest, reverse, fx]
  const real = { fetch: globalThis.fetch, now: Date.now, timeout: globalThis.setTimeout, log: console.log }
  const out: GeoCase[] = []
  let now = real.now()
  try {
    // Two days pass between two cases, so that no in-process memory answers (the one without an age is emptied); the pause between two questions to one service is not waited for.
    Date.now = () => now
    globalThis.setTimeout = ((f: () => void) => { queueMicrotask(f); return 0 }) as unknown as typeof setTimeout
    console.log = () => {}
    for (const [m, make] of makers.entries()) {
      const r = random(1000 + m)
      for (let i = 0; i < perRoute * share[m]; i++) {
        now += 2 * 86_400_000
        areaMemo.clear()
        const [path, upstream, rows = null] = await make(r, i)
        const calls: string[] = []
        let saved: GeoCase['saved'] = null
        globalThis.fetch = (async (input: RequestInfo | URL) => {
          const u = new URL(String(input))
          const next = upstream[calls.push(`${u.host}${u.pathname}${u.search}`) - 1]
          if (!next) throw new TypeError('no answer')
          return new Response(next.status === 204 ? null : next.body, { status: next.status })
        }) as typeof fetch
        state.query = rows ? async (sql) => rows.filter((x) => sql.values.includes(x.key)).map((x) => ({ ...x, stale: false })) : undefined
        state.execute = async (sql) => { saved = sql.values as unknown as GeoCase['saved']; return 1 }
        const request = new NextRequest(`https://eno.vn${path}`)
        const res = await routes[request.nextUrl.pathname](request as never, { params: Promise.resolve({}) } as never)
        out.push({ path, upstream: upstream.slice(0, calls.length), rows, answer: { status: res.status, headers: Object.fromEntries([...res.headers].sort(([a], [b]) => (a < b ? -1 : 1))), body: await res.text() }, calls, saved })
      }
    }
  } finally {
    globalThis.fetch = real.fetch; Date.now = real.now; globalThis.setTimeout = real.timeout; console.log = real.log
    state.query = undefined; state.execute = undefined
  }
  return out
}

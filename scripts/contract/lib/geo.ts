// The tables of the geo routes and the documents without a dynamic part, for rust/crates/eno-geo and eno-server.
import { STAND_IN } from './env'
import type { WithPrivate } from './stubs'

// The route reads it once, as its module loads.
process.env.GOOGLE_MAPS_API_KEY = STAND_IN.google

const priv = async (m: Promise<unknown>) => (await m as WithPrivate).__contract

/** Answers that depend on nothing in the request: the route itself is called and what it says is kept. */
export async function documents() {
  const routes = { '/api/well-known/openai-apps-challenge': await import('../../../src/app/api/well-known/openai-apps-challenge/route') }
  const out: Record<string, { status: number; headers: Record<string, string>; body: string }> = {}
  for (const [path, { GET }] of Object.entries(routes)) {
    if (GET.length) throw new Error(`${path}: GET reads the request, so its answer is no fixed document`)
    const res = GET()
    out[path] = { status: res.status, headers: Object.fromEntries(res.headers), body: await res.text() }
  }
  return out
}

export async function geoData() {
  const units = (await import('../../../src/data/vn-units.json')).default
  const { groupHcmcWards } = await import('../../../src/lib/hcmc-ward-groups')
  const { DISTRICTS } = await import('../../../src/components/marketplace/listings-explorer.constants')
  const { PROVINCE_ALIASES } = await import('../../../src/lib/vn-ward-pairs')
  const geo = await priv(import('../../../src/app/api/geo/route'))
  const boundary = await priv(import('../../../src/app/api/geo/boundary/route'))
  const areas = await priv(import('../../../src/app/api/geo/ward-areas/route'))
  const search = await priv(import('../../../src/app/api/geocode/search/route'))
  const suggest = await priv(import('../../../src/app/api/geocode/suggest/route'))
  const reverse = await priv(import('../../../src/app/api/reverse-geocode/route'))
  const suggestBox = (await priv(import('../../../src/lib/geo-suggest'))).VN
  for (const p of units) for (const u of [p, ...p.wards]) {
    const keys = Object.keys(u).join()
    if (keys !== 'code,name,nameEn' && keys !== 'code,name,nameEn,wards') throw new Error(`vn-units.json: a unit with the keys ${keys}, which /api/geo would answer and Rust would not`)
  }
  const grouped = (code: string) => groupHcmcWards(code, units.find((p) => p.code === code)?.wards ?? [])
  for (const p of units) if (p.code !== '79' && grouped(p.code) !== p.wards) throw new Error(`province ${p.code} is grouped too: rust/crates/eno-geo groups 79 only`)
  return {
    // [code, name, nameEn], in the dataset's order.
    provinces: units.map((p) => ({ code: p.code, name: p.name, nameEn: p.nameEn, wards: p.wards.map((w) => [w.code, w.name, w.nameEn]) })),
    // [code, heading, English heading] of Ho Chi Minh City's wards, in the order `grouped=1` gives.
    hcmcGroups: grouped('79').map((w) => [w.code, w.group ?? null, w.groupEn ?? null]),
    districts: DISTRICTS.filter((d) => d.slug !== 'all').map((d) => [d.slug, d.name, d.nameEn]),
    provinceAliases: PROVINCE_ALIASES,
    districtKeys: reverse.DISTRICT_KEYS,
    // Compared with the constants in the Rust source by a test there.
    constants: {
      geoCacheControl: geo.CACHE,
      boundaryMissDays: boundary.MISS_TTL_DAYS,
      wardAreasMaxPairs: areas.MAX_PAIRS,
      searchBox: search.VN, searchCacheMs: search.CACHE_MS, searchCacheMax: search.CACHE_MAX,
      suggestBox, suggestTimeoutMs: suggest.TIMEOUT_MS, suggestDownMs: suggest.DOWN_MS, suggestCacheMs: suggest.CACHE_MS, suggestCacheMax: suggest.CACHE_MAX,
      reverseCacheMs: reverse.GEOCODE_CACHE_TTL_MS, reverseCacheMax: reverse.GEOCODE_CACHE_MAX,
    },
  }
}

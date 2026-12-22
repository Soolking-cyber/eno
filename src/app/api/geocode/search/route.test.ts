import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rateOk: true, auth: undefined as string | undefined, deny: '', keys: [] as string[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/api/handler', () => ({ route: (o: { auth?: string }, fn: (c: { req: Request }) => Promise<Response>) => { h.auth = o.auth; return (req: Request) => fn({ req }) } }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async (bucket: string, key: string) => { h.keys.push(`${bucket} ${key}`); return { success: h.rateOk && bucket !== h.deny } } }))

const { GET } = await import('./route')
const get = (q: string, lang = 'vi') => GET(new Request(`https://eno.vn/api/geocode/search?q=${encodeURIComponent(q)}&lang=${lang}`))

beforeEach(() => { h.rateOk = true; h.deny = ''; h.keys = [] })
afterEach(() => vi.unstubAllGlobals())

// Owner, 2026-11-07: type an address, find the place (OpenStreetMap, on Enter).
describe('address search', () => {
  it('asks Nominatim for Vietnam only, five at most, in the page language, and answers label + point', async () => {
    const f = vi.fn(async () => new Response(JSON.stringify([
      { display_name: 'Song Hành, Phường An Khánh, Thành phố Hồ Chí Minh, Việt Nam', lat: '10.8016', lon: '106.7371' },
      { display_name: 'Somewhere else', lat: '48.85', lon: '2.35' },
    ])))
    vi.stubGlobal('fetch', f)
    const r = await (await get('Song Hành An Khánh')).json()
    const u = new URL(String((f.mock.calls[0] as unknown[])[0]))
    expect(u.origin + u.pathname).toBe('https://nominatim.openstreetmap.org/search')
    expect(u.searchParams.get('countrycodes')).toBe('vn')
    expect(u.searchParams.get('limit')).toBe('5')
    expect(u.searchParams.get('accept-language')).toBe('vi')
    // ⛔ Only the text, no caller details: a fixed User-Agent and nothing else.
    expect((f.mock.calls[0] as unknown[])[1]).toMatchObject({ headers: { 'User-Agent': 'eno.vn Marketplace/1.0 (https://eno.vn)' } })
    expect(r).toEqual({ results: [{ label: 'Song Hành, Phường An Khánh, Thành phố Hồ Chí Minh', lat: 10.8016, lng: 106.7371 }] })
  })
  it('⛔ a guest may search: the post form is filled in before signing in — limited per connection, an IPv6 by its /64', async () => {
    expect(h.auth).toBe('public')
    const f = vi.fn(async () => new Response('[]'))
    vi.stubGlobal('fetch', f)
    const from = (ip: string, q: string) => GET(new Request(`https://eno.vn/api/geocode/search?q=${q}`, { headers: { 'cf-connecting-ip': ip } }))
    expect((await from('2405:4803:c7fd:1::9', 'guest one')).status).toBe(200)
    expect(h.keys[0]).toBe('geocode-search v6:2405:4803:c7fd:1')
    h.deny = 'geocode-search'; h.keys = []
    expect((await from('1.2.3.4', 'guest two')).status).toBe(429)
    // Refused before the budget everyone shares is touched.
    expect(h.keys).toEqual(['geocode-search 1.2.3.4'])
    expect(f).toHaveBeenCalledTimes(1)
  })
  it('under three letters asks nothing; the shared budget spent is a 429; a repeat is answered from memory', async () => {
    const f = vi.fn(async () => new Response(JSON.stringify([{ display_name: 'Quận 7, Hồ Chí Minh', lat: '10.73', lon: '106.72' }])))
    vi.stubGlobal('fetch', f)
    expect(await (await get('Q7')).json()).toEqual({ results: [] })
    expect(f).not.toHaveBeenCalled()
    await get('Quận 7 cache test')
    h.rateOk = false
    expect((await get('Quận 7 cache test')).status).toBe(200)
    expect(f).toHaveBeenCalledTimes(1)
    expect((await get('Somewhere new')).status).toBe(429)
  })
})

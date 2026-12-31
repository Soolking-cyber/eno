// @vitest-environment node
import { beforeEach, expect, it, vi } from 'vitest'

vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const h = vi.hoisted(() => ({ totals: {} as Record<string, number | null>, asked: [] as string[], limited: [] as unknown[][], ok: true, dict: {} as Record<string, string>, logged: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => null, getCurrentProfile: async () => null, getCurrentProfileId: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async (...a: unknown[]) => { h.limited.push(a); return { success: h.ok, remaining: 1, limit: 1, resetSec: 60 } } }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '2001:db8:1:2:aaaa::1' }))
vi.mock('@/lib/log', () => ({ logWarn: (...a: unknown[]) => { h.logged.push(a) }, logError: (...a: unknown[]) => { h.logged.push(a) }, logInfo: () => {} }))
vi.mock('@/lib/i18n/ui-dict.server', () => ({ primeUiDict: async () => h.dict }))
vi.mock('@/lib/concierge/page-state', () => ({
  viewCounts: async () => ({ facets: { area: { d1: 3, d3: 2 } }, attr: {}, prices: null }),
  pageStateFor: async (href: string) => { h.asked.push(href); const t = h.totals[href]; if (t === undefined) return { total: 5 }; if (t === -1) throw new Error('down'); return { total: t } },
}))
const { POST } = await import('./route')

const ask = (body: unknown) => POST(new Request('https://eno.vn/api/search/understand', { method: 'POST', headers: { 'content-type': 'application/json' }, body: typeof body === 'string' ? body : JSON.stringify(body) }))
const D1 = '/?category=rentals&subcategory=apartment-rental&district=d1'
beforeEach(() => { Object.assign(h, { totals: {}, ok: true, dict: {} }); h.asked.length = 0; h.limited.length = 0; h.logged.length = 0 })

it('the view, what was searched, and the page\'s own count', async () => {
  const r = await ask({ text: 'apartment in district 1', lang: 'en' })
  expect(r.headers.get('cache-control')).toBe('private, no-store')
  expect(await r.json()).toEqual({ href: D1, said: [{ en: 'Rentals', vi: 'Cho thuê' }, { en: 'Apartment', vi: 'Căn hộ' }, { en: 'District 1', vi: 'Quận 1' }], total: 5, wider: null })
  expect(h.limited).toEqual([['search-understand', 'v6:2001:db8:1:2', 20, '1 m']])
})
it('empty: the nearest wider search that has something, offered with its count; none has: null', async () => {
  h.totals = { [D1]: 0 }
  expect(await (await ask({ text: 'apartment in district 1' })).json()).toMatchObject({ href: D1, total: 0, wider: { href: '/?category=rentals&subcategory=apartment-rental', total: 5 } })
  h.totals = { [D1]: 0, '/?category=rentals&subcategory=apartment-rental': 0 }
  expect(await (await ask({ text: 'apartment in district 1' })).json()).toMatchObject({ total: 0, wider: null })
})
it('⛔ not counted (late or broken) is null, never "nothing", and no word of it is logged', async () => {
  h.totals = { [D1]: -1 }
  expect(await (await ask({ text: 'apartment in district 1' })).json()).toMatchObject({ href: D1, total: null, wider: null })
  expect(JSON.stringify(h.logged)).not.toMatch(/apartment|district/)
})
it('nothing to search for; the names of another language', async () => {
  expect(await (await ask({ text: 'hello' })).json()).toEqual({ href: null })
  h.dict = { Apartment: '아파트' }
  expect((await (await ask({ text: 'District 1 아파트', lang: 'ko' })).json()).href).toContain('subcategory=apartment-rental&district=d1')
})
it('⛔ refuses what is no sentence, before anything is read, and an address that asks too often', async () => {
  for (const bad of [{}, { text: '' }, { text: 5 }, { text: 'x'.repeat(201) }, 'not json', JSON.stringify({ text: 'a', pad: 'x'.repeat(5_000) })]) expect((await ask(bad)).status).toBeGreaterThanOrEqual(400)
  expect(h.asked).toEqual([])
  h.ok = false
  expect((await ask({ text: 'sofa' })).status).toBe(429)
  expect(h.asked).toEqual([])
})
it('a conversation: the question and its answers, the next step, a quick answer, the end', async () => {
  h.totals = { '/?category=rentals&subcategory=apartment-rental': 50 }
  const first = await (await ask({ talk: {}, text: 'apartment', lang: 'en' })).json()
  expect(first).toMatchObject({ href: '/?category=rentals&subcategory=apartment-rental', total: 50, ask: { line: 'ask-area', options: [{ pick: 'district=d1', en: 'District 1', vi: 'Quận 1' }, { pick: 'district=d3' }] }, talk: { asking: 'area' } })
  expect(await (await ask({ talk: first.talk, pick: 'district=d1' })).json()).toMatchObject({ href: D1, total: 5, ask: null })
  expect(await (await ask({ talk: first.talk, text: 'district 1' })).json()).toMatchObject({ href: D1 })
  expect(await (await ask({ talk: first.talk, text: "that's all" })).json()).toEqual({ end: true })
  expect(await (await ask({ talk: first.talk, text: 'xyzzy blah blah blah blah blah' })).json()).toEqual({ href: null, talk: first.talk })
})
it('⛔ a conversation that is not ours is refused: a question unknown, both answers or none, a pick without one', async () => {
  for (const bad of [{ talk: {} }, { talk: {}, text: 'a', pick: 'end' }, { pick: 'end' }, { talk: { asking: 'name' }, text: 'a' }, { talk: { href: 'x'.repeat(1_201) }, text: 'a' }]) expect((await ask(bad)).status).toBe(400)
  expect(h.asked).toEqual([])
})

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// /api/translate's answer when the PROVIDER fails (gate review, 2026-10-07): source text for the misses, flagged
// `partial` — so the dictionary loader does not persist it and mt-client retries it rather than giving it up as a
// string that translates to itself.
const h = vi.hoisted(() => ({ providerDown: false, uncached: 0, priced: 0, limits: [] as string[], allowed: true, charged: 0, provider: 0, savedReads: 0, savedFails: false }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async (name: string) => { h.limits.push(name); return { success: h.allowed } }, kv: { incrby: async () => { h.charged++; return 1 } } }))
vi.mock('@/lib/translate', () => ({
  LANGS: ['en', 'vi', 'ko', 'de'],
  uncachedStats: async () => { h.priced++; return { count: h.uncached, chars: h.uncached * 10 } },
  translateBatch: async (texts: string[], _t: string, opts?: { stats?: { providerFailed: boolean } }) => {
    h.provider++
    if (h.providerDown && opts?.stats) opts.stats.providerFailed = true
    return h.providerDown ? texts : texts.map((t) => `ko:${t}`)
  },
  savedTranslations: async (texts: string[], target: string) => {
    h.savedReads++
    if (h.savedFails) throw new Error('database')
    return texts.map((t) => (t.startsWith('saved') ? `${target}:${t}` : t === 'iPhone 15' ? t : null))
  },
}))

const { POST } = await import('./route')
const ask = async (texts: string[]) =>
  (await POST(new Request('https://eno.vn/api/translate', { method: 'POST', body: JSON.stringify({ texts, target: 'ko' }) }))).json()

beforeEach(() => { h.providerDown = false; h.uncached = 1 })

describe('/api/translate', () => {
  it('a provider failure answers source text flagged partial', async () => {
    h.providerDown = true
    expect(await ask(['Cover lessons'])).toEqual({ translations: ['Cover lessons'], partial: true })
  })
  it('a normal answer carries no flag', async () => {
    expect(await ask(['Cover lessons'])).toEqual({ translations: ['ko:Cover lessons'] })
  })
})

describe('/api/translate — the body cap (appsec-02): 1 MB, read before it is parsed or priced', () => {
  it('the route\'s own ceiling, 1,500 strings, at ~170 bytes each (4× fits under the cap) is answered', async () => {
    h.uncached = 0
    const texts = Array.from({ length: 1_500 }, (_, i) => `${i} Căn hộ 2 phòng ngủ Quận 7 — view sông, full nội thất, gần Lotte Mart`.padEnd(120, '.'))
    const body = JSON.stringify({ texts, target: 'ko' })
    expect(Buffer.byteLength(body) * 4).toBeLessThanOrEqual(1024 * 1024)
    expect((await ask(texts)).translations).toHaveLength(1_500)
  })

  it('⛔ one byte past 1 MB is 413 payload_too_large: never parsed, never priced, never sent to the provider', async () => {
    h.priced = 0
    const shell = JSON.stringify({ texts: ['x'], target: 'ko', pad: '' })
    const body = JSON.stringify({ texts: ['x'], target: 'ko', pad: 'a'.repeat(1024 * 1024 + 1 - shell.length) })
    const res = await POST(new Request('https://eno.vn/api/translate', { method: 'POST', body }))
    expect(res.status).toBe(413)
    expect(await res.json()).toEqual({ error: 'payload_too_large' })
    expect(h.priced).toBe(0)
  })
})

/** ⛔ A new listing shown in one of the twelve new languages asks for its SAVED row only (src/lib/i18n/mt-saved.ts; owner, 2026-12-02). */
describe('/api/translate — cachedOnly', () => {
  const post = (body: unknown) => POST(new Request('https://eno.vn/api/translate', { method: 'POST', body: JSON.stringify(body) }))
  beforeEach(() => { h.priced = h.charged = h.provider = h.savedReads = 0; h.limits = []; h.allowed = true; h.savedFails = false })
  afterEach(() => { h.allowed = true })

  it('⛔ a miss calls no provider, prices nothing, charges nothing: it answers null, which a text that translates to itself does not', async () => {
    const r = await post({ texts: ['saved title', 'never translated', 'iPhone 15'], target: 'de', cachedOnly: true })
    expect(r.status).toBe(200)
    expect(await r.json()).toEqual({ translations: ['de:saved title', null, 'iPhone 15'] })
    expect([h.provider, h.priced, h.charged, h.limits]).toEqual([0, 0, 0, ['translate-saved']])
  })
  it('a database failure and a caller past the read limit both get "no rows": never an error, and past the limit not even a read', async () => {
    h.savedFails = true
    const down = await post({ texts: ['saved x', 'y'], target: 'de', cachedOnly: true })
    expect([down.status, await down.json()]).toEqual([200, { translations: [null, null] }])
    h.allowed = false; h.savedReads = 0
    const over = await post({ texts: ['saved x'], target: 'de', cachedOnly: true })
    expect([over.status, await over.json(), h.savedReads, h.provider]).toEqual([200, { translations: [null] }, 0, 0])
  })
  it('at most 200 strings, in one of the site\'s languages; only a literal true asks for saved rows', async () => {
    expect((await post({ texts: Array(200).fill('x'), target: 'de', cachedOnly: true })).status).toBe(200)
    for (const bad of [{ texts: Array(201).fill('x'), target: 'de' }, { texts: [1], target: 'de' }, { texts: ['x'], target: 'xx' }]) expect((await post({ ...bad, cachedOnly: true })).status).toBe(400)
    expect(await (await post({ texts: ['x'], target: 'ko', cachedOnly: 'yes' })).json()).toEqual({ translations: ['ko:x'] })
  })
})

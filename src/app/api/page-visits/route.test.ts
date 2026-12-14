import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ recorded: [] as unknown[][], admin: false as boolean | 'throw', allow: true, n: 0 }))
vi.mock('@/lib/admin', () => ({ isCurrentUserAdminByClaims: async () => { if (h.admin === 'throw') throw new Error('no claims'); return h.admin } }))
vi.mock('@/lib/page-visits/store', () => ({ recordVisit: (...a: unknown[]) => { h.recorded.push(a); return true }, visitsTo: async () => h.n }))
vi.mock('@/lib/rum/store', () => ({ allowBeacon: () => h.allow, limiterKey: (ip: string) => ip }))
const { NextRequest } = await import('next/server')
const { GET, POST } = await import('./route')

const UA = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1'
const send = (body: unknown, { host = 'eno.vn', origin = `https://${host}` as string | null, ua = UA, raw = '' } = {}) => {
  const text = raw || JSON.stringify(body)
  return POST(new NextRequest(`https://${host}/api/page-visits`, { method: 'POST', body: text, headers: { host, 'content-length': String(Buffer.byteLength(text)), 'user-agent': ua, 'cf-connecting-ip': '203.0.113.7', ...(origin ? { origin } : {}) } }))
}
beforeEach(() => { vi.stubEnv('NODE_ENV', 'production'); vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn'); h.recorded = []; h.admin = false; h.allow = true; h.n = 0 })
afterEach(() => { vi.unstubAllEnvs() })

describe('/api/page-visits', () => {
  it('counts a page on eno.vn, on a shop and on ucp, and an email visit apart', async () => {
    expect((await send({ p: '/guides/x' })).status).toBe(204)
    await send({ p: '/' }, { host: 'jhouse.eno.vn' })
    await send({ p: '/', r: 'mail' }, { host: 'ucp.eno.vn' })
    expect(h.recorded.map((r) => r[0])).toEqual(['/guides/x', 'jhouse:/', 'ucp:/', 'ucp:/#mail'])
  })
  it('counts nothing for another origin, a crawler, a private page, a big or broken body, over the limit, or off the live sites', async () => {
    await send({ p: '/' }, { origin: 'https://evil.example' })
    await send({ p: '/' }, { origin: null })
    await send({ p: '/' }, { ua: 'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)' })
    await send({ p: '/messages/1' })
    await send({ p: '/', x: 'a'.repeat(500) })
    await send(null, { raw: '{' })
    await send(null, { raw: 'null' })
    await send({ p: '/' }, { host: 'localhost:3000' })
    h.allow = false
    await send({ p: '/' })
    expect(h.recorded).toEqual([])
  })
  it("leaves eno's own operators out on the apex only, and counts when it cannot tell", async () => {
    h.admin = true
    await send({ p: '/' })
    expect(h.recorded).toHaveLength(0)
    await send({ p: '/' }, { host: 'ucp.eno.vn' })
    h.admin = 'throw'
    await send({ p: '/' })
    expect(h.recorded).toHaveLength(2)
  })
  it('answers the number, and 0 for a page that is not counted', async () => {
    h.n = 37
    const read = async (p: string) => (await GET(new NextRequest(`https://eno.vn/api/page-visits?p=${encodeURIComponent(p)}`, { headers: { host: 'eno.vn' } }))).json()
    expect(await read('/guides/x')).toEqual({ n: 37 })
    expect(await read('/account')).toEqual({ n: 0 })
    h.allow = false
    expect(await read('/guides/x'), 'reads have a limit too').toEqual({ n: 0 })
  })
})

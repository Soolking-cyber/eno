import { describe, expect, it, vi } from 'vitest'

vi.hoisted(() => { process.env.NEXT_PUBLIC_ENO_EDITION = 'marketplace' })
const rl = vi.hoisted(() => ({ ok: true }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: rl.ok, resetSec: 7 }) }))
vi.mock('@/app/api/mcp/search/tools', () => ({ SearchToolError: class extends Error {}, SEARCH_TOOLS_BY_NAME: new Map() }))
const { odpGet } = await import('./http')

const req = (accept?: string) => new Request('https://eno.vn/api/odp/offerings', { headers: accept ? { accept } : {} })

describe('the ODP door', () => {
  it('answers application/odp+json, cacheable, in English', async () => {
    const res = await odpGet(req('application/odp+json'), 300, async () => ({ odp_version: '1.0', items: [] }))
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('application/odp+json')
    expect(res.headers.get('cache-control')).toBe('public, max-age=300')
    expect(res.headers.get('content-language')).toBe('en')
    expect(res.headers.get('vary')).toBe('Accept')
  })

  it('406 for an Accept it cannot meet; 404 as Problem Details; a wildcard or no Accept is fine', async () => {
    const no = await odpGet(req('text/html'), 300, async () => ({}))
    expect(no.status).toBe(406)
    expect(no.headers.get('content-type')).toBe('application/problem+json')
    expect(await no.json()).toMatchObject({ status: 406, code: 'NOT_ACCEPTABLE', title: expect.any(String), type: 'about:blank' })
    expect((await odpGet(req('*/*'), 300, async () => ({}))).status).toBe(200)
    expect((await odpGet(req('application/json'), 300, async () => ({}))).status).toBe(200)
    expect((await odpGet(req(), 300, async () => ({}))).status).toBe(200)
    const missing = await odpGet(req(), 300, async () => null)
    expect(missing.status).toBe(404)
    expect(await missing.json()).toMatchObject({ code: 'NOT_FOUND' })
  })

  it('429 with Retry-After as Problem Details when the limit is spent', async () => {
    rl.ok = false
    const res = await odpGet(req(), 300, async () => ({}))
    rl.ok = true
    expect(res.status).toBe(429)
    expect(res.headers.get('retry-after')).toBe('7')
    expect(await res.json()).toMatchObject({ code: 'RATE_LIMITED' })
  })
})

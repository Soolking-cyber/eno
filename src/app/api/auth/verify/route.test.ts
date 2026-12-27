import { beforeEach, describe, expect, it, vi } from 'vitest'

/** POST /api/auth/verify: the counted door in front of GoTrue's /verify (nginx sends sb.eno.vn/auth/v1/verify here). */
const h = vi.hoisted(() => ({ used: new Map<string, number>(), sent: [] as Array<{ url: string; body: any; headers: Headers }>, answer: null as unknown as () => Response }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => null, getAdmin: async () => null, getCurrentProfile: async () => null }))
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('@/lib/client-ip', () => ({ clientIp: (r: Request) => r.headers.get('cf-connecting-ip') ?? 'off-edge' }))
vi.mock('@/lib/ratelimit', () => ({
  rateLimit: async (name: string, key: string, limit: number, _w: string, o?: { strict?: boolean }) => {
    expect(o?.strict).toBe(true)
    const k = `${name}|${key}`, n = (h.used.get(k) ?? 0) + 1
    h.used.set(k, n)
    return { success: n <= limit, resetSec: 60 }
  },
}))
const { POST } = await import('./route')

let ip = 0
const ask = async (body: unknown, headers: Record<string, string> = {}) => {
  const res = await POST(new Request('https://sb.eno.vn/api/auth/verify', {
    method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body),
    headers: { 'content-type': 'application/json', apikey: 'pub', 'x-eno-origin': 'https://eno.vn', 'cf-connecting-ip': `203.0.113.${ip++ % 250}`, ...headers },
  }))
  return { status: res.status, headers: res.headers, body: await res.json() }
}
const code = (email: string, token = '000000') => ({ type: 'email', email, token })

beforeEach(() => {
  h.used.clear(); h.sent = []; process.env.SUPABASE_INTERNAL_FETCH = 'true'
  h.answer = () => new Response(JSON.stringify({ code: 403, error_code: 'otp_expired', msg: 'Token has expired or is invalid' }), {
    status: 403, headers: { 'content-type': 'application/json', 'access-control-allow-origin': 'https://eno.vn', 'x-internal': 'no' },
  })
  vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
    h.sent.push({ url, body: JSON.parse(String(init.body)), headers: new Headers(init.headers) })
    return h.answer()
  }))
})

describe('POST /api/auth/verify', () => {
  it('⛔ ten tries an hour for one account, from any number of addresses; another account is untouched', async () => {
    for (let i = 0; i < 10; i++) expect((await ask(code('Lan@Example.com', `00000${i}`))).status).toBe(403)
    const full = await ask(code('lan@example.com'))
    expect(full.status).toBe(429)
    expect(full.body.error_code).toBe('over_request_rate_limit')
    expect(full.headers.get('access-control-allow-origin')).toBe('https://eno.vn')
    expect(h.sent).toHaveLength(10)
    expect((await ask(code('minh@example.com'))).status).toBe(403)
  })

  it('one address cannot go through many accounts', async () => {
    for (let i = 0; i < 60; i++) await ask(code(`a${i}@example.com`), { 'cf-connecting-ip': '198.51.100.7' })
    expect((await ask(code('b@example.com'), { 'cf-connecting-ip': '198.51.100.7' })).status).toBe(429)
    expect(h.sent).toHaveLength(60)
  })

  it.each([
    ['a token_hash', { type: 'email', token_hash: 'a'.repeat(56) }],
    ['a token_hash beside a code', { type: 'email', email: 'a@example.com', token: 'a'.repeat(56), token_hash: 'x' }],
    ['no address', { type: 'email', token: '123456' }],
    ['an unknown type', { type: 'x', email: 'a@example.com', token: '123456' }],
    ['null', null],
    ['not JSON', '{'],
  ])('⛔ %s never reaches GoTrue', async (_n, body) => {
    expect((await ask(body)).status).toBe(400)
    expect(h.sent).toHaveLength(0)
  })

  it('⛔ GoTrue checks the account that was counted: a second, differently spelt name is not passed on', async () => {
    await ask('{"type":"email","email":"mine@example.com","Email":"victim@example.com","token":"123456"}')
    expect(h.sent[0].body).toEqual({ type: 'email', email: 'mine@example.com', token: '123456' })
  })

  it('a right code: the session comes back whole, readable by the page, stored by nobody', async () => {
    h.answer = () => new Response('{"access_token":"t"}', { status: 200, headers: { 'content-type': 'application/json', 'access-control-allow-origin': 'https://eno.vn' } })
    const r = await ask(code('lan@example.com', '00730251'))
    expect(r).toMatchObject({ status: 200, body: { access_token: 't' } })
    expect(r.headers.get('cache-control')).toBe('no-store')
    expect(r.headers.get('access-control-allow-origin')).toBe('https://eno.vn')
    expect(h.sent[0].url).toBe('http://supabase-envoy:8000/auth/v1/verify')
    expect(h.sent[0].body.token).toBe('00730251')
    expect(h.sent[0].headers.get('apikey')).toBe('pub')
    expect(h.sent[0].headers.get('origin')).toBe('https://eno.vn')
  })

  it('without the internal gateway it answers 503: the public address leads back here', async () => {
    delete process.env.SUPABASE_INTERNAL_FETCH
    expect((await ask(code('lan@example.com'))).status).toBe(503)
    expect(h.sent).toHaveLength(0)
  })

  it('src/proxy.ts lets it through on the gateway\'s host, with the edge header only', async () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn'); vi.stubEnv('EDGE_SECRET', 'edge')
    const { NextRequest } = await import('next/server')
    const { proxy } = await import('@/proxy')
    const go = async (headers: Record<string, string>) => (await proxy(new NextRequest('https://sb.eno.vn/api/auth/verify', { method: 'POST', headers: { host: 'sb.eno.vn', ...headers } })))
    expect((await go({ 'x-eno-origin': 'http://localhost:3101', 'x-eno-edge': 'edge' })).headers.get('x-middleware-next')).toBe('1')
    expect((await go({ 'x-eno-origin': 'https://eno.vn' })).status).toBe(403)
    vi.unstubAllEnvs()
  })
})

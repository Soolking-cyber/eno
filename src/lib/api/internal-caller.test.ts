import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/db', () => ({ db: {} }))

import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'

/** WHO MAY CALL /api/internal/*. Both ways of getting this wrong are quiet, so every refusal is tried with the RIGHT secret. */
const SECRET = 'for-tests-'.repeat(4)
const ran = vi.fn(async () => ({ reached: true }))
const POST = neverStored(route({ auth: 'internal' }, ran))
const call = (headers: Record<string, string> = {}) =>
  POST(new Request('http://127.0.0.1:3001/api/internal/x', { method: 'POST', headers: { host: '127.0.0.1:3001', 'x-eno-internal': SECRET, ...headers } }))

const refused = async (res: Response) => {
  expect(res.status).toBe(401)
  expect(await res.text()).toBe('{"error":"forbidden"}')
  expect(res.headers.get('cache-control')).toBe('private, no-store')
  expect(ran).not.toHaveBeenCalled()
}

beforeEach(() => { ran.mockClear(); vi.stubEnv('ENO_INTERNAL_SECRET', SECRET); vi.stubEnv('EDGE_SECRET', 'edge') })
afterEach(() => vi.unstubAllEnvs())

describe('the secret', () => {
  it('the right one, from this machine: answered, and never stored', async () => {
    const res = await call()
    expect(await res.json()).toEqual({ reached: true })
    expect(res.headers.get('cache-control')).toBe('private, no-store')
  })
  it('⛔ unset, empty or too short: closed, whatever is sent', async () => {
    for (const value of [undefined, '', '   ', 'short', 'x'.repeat(31)]) {
      vi.stubEnv('ENO_INTERNAL_SECRET', value)
      for (const sent of [value ?? '', '', 'undefined', SECRET]) await refused(await call({ 'x-eno-internal': sent }))
    }
  })
  it('⛔ wrong, one character off, longer, missing, or in the Authorization header', async () => {
    for (const sent of ['wrong', `${SECRET.slice(0, -1)}X`, `${SECRET}X`, '']) await refused(await call({ 'x-eno-internal': sent }))
    await refused(await call({ 'x-eno-internal': '', authorization: `Bearer ${SECRET}` }))
  })
  it('⛔ another secret of the app does not open it', async () => {
    vi.stubEnv('CRON_SECRET', 'c'.repeat(40))
    await refused(await call({ 'x-eno-internal': 'c'.repeat(40), authorization: `Bearer ${'c'.repeat(40)}` }))
  })
})

describe('⛔ a request that came through the public proxy is refused with the right secret', () => {
  it.each([
    ['x-real-ip', '203.0.113.9'], ['x-eno-edge', 'edge'], ['cf-connecting-ip', '203.0.113.9'], ['cf-ray', '1-HKG'],
    ['cf-visitor', '{"scheme":"https"}'], ['cdn-loop', 'cloudflare'], ['x-forwarded-proto', 'https'],
    ['x-forwarded-proto', 'http, https'],
  ])('%s: %s', async (name, value) => refused(await call({ [name]: value })))

  it.each(['eno.vn', 'www.eno.vn', 'shop.eno.vn', 'localhost.evil.test', '127.0.0.1.evil.test', 'eno-vn.evil.test', ''])('host %s', async (host) => refused(await call({ host })))

  it('what Next itself adds to a direct call is no mark', async () => {
    for (const host of ['127.0.0.1:3001', 'localhost:3001', '[::1]:3001', 'eno-vn:8080', 'eno-vn-app:8080']) {
      const res = await call({ host, 'x-forwarded-for': '172.18.0.5', 'x-forwarded-proto': 'http', 'x-forwarded-host': host, 'x-forwarded-port': '8080' })
      expect(res.status, host).toBe(200)
    }
  })
})

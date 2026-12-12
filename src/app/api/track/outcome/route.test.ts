import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({
  handle: vi.fn(async () => ({ status: 'purged' })),
  body: {} as Record<string, unknown>,
}))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true }) }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '1.1.1.1' }))
vi.mock('@/lib/api/body', () => ({ readJsonCapped: async () => h.body }))
vi.mock('@/lib/bot-ua', () => ({ isBotRequest: () => false }))
vi.mock('@/lib/consent-value', () => ({ serverConsent: () => ({ a: true }) }))
vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => 'p1', isCurrentUserAdminByClaims: async () => false }))
vi.mock('@/lib/outcome-capture', () => ({ handleBeacon: h.handle }))
vi.mock('@/lib/outcome-store', () => ({ prismaSql: {} }))

const { POST } = await import('./route')
const req = () => new Request('http://x.test/api/track/outcome', { method: 'POST', headers: { host: 'x.test' }, body: '{}' }) as never

beforeEach(() => { h.handle.mockClear(); vi.unstubAllEnvs() })

describe('/api/track/outcome with the flag off', () => {
  it('still honours a withdrawal (op revoke), passing the signed-in profile', async () => {
    h.body = { op: 'revoke', sid: 'a'.repeat(32) }
    const r = await POST(req())
    expect(r.status).toBe(204)
    expect(h.handle).toHaveBeenCalledTimes(1)
    expect((h.handle.mock.calls[0] as unknown[])[5]).toBe('p1')
  })
  it('a missing table (the handler throws) is harmless: still a bodyless 204', async () => {
    h.handle.mockRejectedValueOnce(new Error('relation "outcome_session" does not exist'))
    h.body = { op: 'revoke', sid: 'a'.repeat(32) }
    expect((await POST(req())).status).toBe(204)
  })
  it('everything else is discarded without touching the store', async () => {
    for (const op of ['landing', 'action']) { h.body = { op, sid: 'a'.repeat(32), kind: 'listing', listingId: 'x' }; expect((await POST(req())).status).toBe(204) }
    expect(h.handle).not.toHaveBeenCalled()
  })
  it('with the flag on, a landing reaches the handler', async () => {
    vi.stubEnv('OUTCOME_SESSIONS', '1')
    h.body = { op: 'landing', sid: 'a'.repeat(32) }
    await POST(req())
    expect(h.handle).toHaveBeenCalledTimes(1)
  })
})

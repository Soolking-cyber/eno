import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/outcome-store', () => ({
  prismaSql: {},
  loadCohortInput: async (_s: unknown, r: { now: number }) => ({ sessions: [], listingClaims: [], sellerListings: [], conversationClaims: [], now: r.now }),
}))
import { GET } from './route'

const TOKEN = 't'.repeat(40)
const req = (h: Record<string, string> = {}, qs = '') => new Request(`http://x/api/reach/outcomes${qs}`, { headers: h })
afterEach(() => { vi.unstubAllEnvs() })

describe('GET /api/reach/outcomes', () => {
  it('is OFF by default (404), even with a token', async () => {
    expect((await GET(req({ authorization: `Bearer ${TOKEN}` }))).status).toBe(404)
    vi.stubEnv('REACH_OUTCOMES_TOKEN', TOKEN)
    expect((await GET(req({ authorization: `Bearer ${TOKEN}` }))).status).toBe(404)
  })
  it('flag without a (long enough) token is still 404', async () => {
    vi.stubEnv('REACH_OUTCOMES_EXPORT', '1')
    expect((await GET(req())).status).toBe(404)
    vi.stubEnv('REACH_OUTCOMES_TOKEN', 'short')
    expect((await GET(req({ authorization: 'Bearer short' }))).status).toBe(404)
  })
  it('401 on missing or wrong bearer; 200 versioned + ETag on the right one; 304 on If-None-Match', async () => {
    vi.stubEnv('REACH_OUTCOMES_EXPORT', '1')
    vi.stubEnv('REACH_OUTCOMES_TOKEN', TOKEN)
    expect((await GET(req())).status).toBe(401)
    expect((await GET(req({ authorization: 'Bearer wrong' }))).status).toBe(401)
    const ok = await GET(req({ authorization: `Bearer ${TOKEN}` }))
    expect(ok.status).toBe(200)
    expect(ok.headers.get('x-reach-outcomes-schema')).toBe('1.0.0')
    expect(ok.headers.get('cache-control')).toContain('no-store')
    const etag = ok.headers.get('etag') as string
    expect(etag).toMatch(/^"[0-9a-f]{32}"$/)
    expect((await GET(req({ authorization: `Bearer ${TOKEN}`, 'if-none-match': etag }))).status).toBe(304)
    expect((await GET(req({ authorization: `Bearer ${TOKEN}` }, '?from=2026-01-01&to=2026-12-07'))).status).toBe(400)
  })
})

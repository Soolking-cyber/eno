import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/** Reach's partner leads (route.ts): off without the switch AND its own token, refused without the right one, never cached. */
vi.mock('@/lib/partner-chat-leads', () => ({
  MAX_PAGE: 200,
  NOTICE_FROM: new Date('2026-12-15T00:00:00+07:00'),
  partnerLeadsAfter: vi.fn(async () => ({ leads: [{ conversationId: 'c1' }], next: null })),
  goneBuyers: vi.fn(async (ids: string[]) => ids.slice(0, 1)),
  blockedPairs: vi.fn(async (ids: string[]) => ids.slice(1, 2).map((buyerId) => ({ buyerId, sellerId: 's1' }))),
}))
const { partnerLeadsAfter, goneBuyers } = await import('@/lib/partner-chat-leads')
const { GET, POST } = await import('./route')

const TOKEN = 'y'.repeat(40)
const COUNTER = 'x'.repeat(40)
const req = (auth?: string, q = '') => new Request(`https://eno.vn/api/partner-inbox/leads${q}`, auth ? { headers: { authorization: auth } } : {})
const post = (auth: string, body: unknown) => new Request('https://eno.vn/api/partner-inbox/leads', { method: 'POST', headers: { authorization: auth, 'content-type': 'application/json' }, body: JSON.stringify(body) })

beforeEach(() => { vi.mocked(partnerLeadsAfter).mockClear(); vi.mocked(goneBuyers).mockClear(); vi.unstubAllEnvs() })
afterEach(() => vi.unstubAllEnvs())

describe('GET /api/partner-inbox/leads', () => {
  it('is off (404) unless PARTNER_LEADS_EXPORT=1 and PARTNER_LEADS_TOKEN (≥ 32) are both set', async () => {
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    expect((await GET(req(`Bearer ${TOKEN}`))).status).toBe(404)
    vi.stubEnv('PARTNER_LEADS_EXPORT', '1')
    vi.stubEnv('PARTNER_LEADS_TOKEN', 'short')
    expect((await GET(req('Bearer short'))).status).toBe(404)
    expect((await POST(post('Bearer short', { buyerIds: [] }))).status).toBe(404)
    expect(partnerLeadsAfter).not.toHaveBeenCalled()
  })

  it('the deleted-accounts check needs only the token: switching the export off never stops the deletions', async () => {
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    expect((await GET(req(`Bearer ${TOKEN}`))).status).toBe(404)
    const r = await POST(post(`Bearer ${TOKEN}`, { buyerIds: ['a'] }))
    expect(r.status).toBe(200)
    expect(await r.json()).toEqual({ gone: ['a'], blocked: [] })
  })

  it('never takes the partner-inbox counter token, nor a wrong one', async () => {
    vi.stubEnv('PARTNER_LEADS_EXPORT', '1')
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    vi.stubEnv('PARTNER_INBOX_TOKEN', COUNTER)
    for (const a of [undefined, 'Bearer', `Bearer ${COUNTER}`, `Bearer ${TOKEN}x`, TOKEN.slice(1)]) {
      const r = await GET(req(a))
      expect(r.status, String(a)).toBe(401)
      expect(r.headers.get('cache-control')).toBe('private, no-store')
    }
    expect((await POST(post(`Bearer ${COUNTER}`, { buyerIds: ['a'] }))).status).toBe(401)
    expect(partnerLeadsAfter).not.toHaveBeenCalled()
    expect(goneBuyers).not.toHaveBeenCalled()
  })

  it('with the token: the page after the cursor, never cached; a bad time is refused', async () => {
    vi.stubEnv('PARTNER_LEADS_EXPORT', '1')
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    // no PARTNER_LEADS_FROM: the leads stay off
    expect((await GET(req(`Bearer ${TOKEN}`, '?after=2026-12-01T00:00:00.000Z'))).status).toBe(404)
    vi.stubEnv('PARTNER_LEADS_FROM', '2026-12-15T00:00:00.000Z')
    const r = await GET(req(`Bearer ${TOKEN}`, '?after=2026-12-16T00:00:00.000Z&afterId=c0&limit=50'))
    expect(r.status).toBe(200)
    expect(r.headers.get('cache-control')).toBe('private, no-store')
    expect(await r.json()).toEqual({ leads: [{ conversationId: 'c1' }], next: null })
    expect(partnerLeadsAfter).toHaveBeenCalledWith(new Date('2026-12-16T00:00:00.000Z'), 'c0', 50)
    expect((await GET(req(`Bearer ${TOKEN}`, '?after=nonsense'))).status).toBe(400)
  })

  it('never exports anyone who wrote before PARTNER_LEADS_FROM (before /privacy said so)', async () => {
    vi.stubEnv('PARTNER_LEADS_EXPORT', '1')
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    vi.stubEnv('PARTNER_LEADS_FROM', '2026-12-15T10:00:00.000Z')
    await GET(req(`Bearer ${TOKEN}`, '?after=2026-11-15T00:00:00.000Z&afterId=old'))
    expect(partnerLeadsAfter).toHaveBeenLastCalledWith(new Date('2026-12-15T10:00:00.000Z'), '', 200)
    await GET(req(`Bearer ${TOKEN}`))
    expect(partnerLeadsAfter).toHaveBeenLastCalledWith(new Date('2026-12-15T10:00:00.000Z'), '', 200)
    // a setting earlier than the day /privacy said so is never obeyed
    vi.stubEnv('PARTNER_LEADS_FROM', '2026-01-01T00:00:00.000Z')
    await GET(req(`Bearer ${TOKEN}`))
    expect(partnerLeadsAfter).toHaveBeenLastCalledWith(new Date('2026-12-14T17:00:00.000Z'), '', 200)
    vi.stubEnv('PARTNER_LEADS_FROM', 'soon')
    expect((await GET(req(`Bearer ${TOKEN}`))).status).toBe(404)
  })

  it('POST: which accounts are gone; a body without a list is refused', async () => {
    vi.stubEnv('PARTNER_LEADS_EXPORT', '1')
    vi.stubEnv('PARTNER_LEADS_TOKEN', TOKEN)
    const r = await POST(post(`Bearer ${TOKEN}`, { buyerIds: ['a', 'b', 3] }))
    expect(r.status).toBe(200)
    expect(await r.json()).toEqual({ gone: ['a'], blocked: [{ buyerId: 'b', sellerId: 's1' }] })
    expect(goneBuyers).toHaveBeenCalledWith(['a', 'b'])
    expect((await POST(post(`Bearer ${TOKEN}`, { ids: [] }))).status).toBe(400)
    // more than 5,000 is refused, never cut short (an unchecked id would read as "still there")
    expect((await POST(post(`Bearer ${TOKEN}`, { buyerIds: Array.from({ length: 5001 }, (_, i) => `id${i}`) }))).status).toBe(413)
  })
})

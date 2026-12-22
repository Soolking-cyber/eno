import { beforeEach, describe, expect, it, vi } from 'vitest'

// The reply reminders cron (2026-12-22). The send loop's contract is pinned on teacher-message-emails' route test; this pins
// what is this route's own: a dry run writes and sends nothing, eno's own shops are left out, each list's email and links.
const h = vi.hoisted(() => ({ sends: [] as { to: string; subject: string; headers: Record<string, string> }[], keys: [] as string[], skip: [] as string[], claims: [] as string[], stop: false }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true }) }))
vi.mock('@/lib/unsubscribe-token', () => ({ mintUnsubscribeToken: (id: string) => `signed-${id}` }))
vi.mock('@/lib/partner-inbox', () => ({ partnerInboxSellers: async () => [{ id: 'eno-shop' }] }))
vi.mock('@/lib/mail', () => ({
  mailEnabled: () => true,
  sendMailOnce: async (m: never, o: { idempotencyKey: string }) => {
    h.sends.push(m); h.keys.push(o.idempotencyKey)
    return h.stop ? { outcome: 'refused', stopRun: true, name: 'daily_quota_exceeded', retryAfterMs: null } : { outcome: 'sent', stopRun: false, name: null, retryAfterMs: null }
  },
}))
vi.mock('@/lib/db', () => ({
  db: {
    teacherMessageEmailState: { findMany: async () => [] },
    teacherMessageEmailThread: { findMany: async () => [] },
    profile: { findMany: async () => [{ id: 's1', email: 's1@example.com', locale: 'vi' }, { id: 't1', email: 't1@example.com', locale: 'en' }] },
  },
}))
const due = { conversationId: 'c1', stage: 1, prev: null, anchor: new Date() }
vi.mock('@/lib/teachers/message-emails', async (orig) => ({
  ...(await orig<object>()),
  quietSoon: () => false,
  loadUnreadThreads: async (_db: unknown, _who: string, skip: string[]) => { h.skip = skip; return [{ conversationId: 'c1', teacherProfileId: 's1', unread: 1, window: [] }] },
  loadEmailsLast24h: async () => new Map(),
  planMessageEmails: () => [{ audience: 'seller', teacherProfileId: 's1', due: [due], threadIds: ['c1'], hadState: false, prevLastEmailAt: null }],
  claimMessageEmail: async () => { h.claims.push('s1'); return { counts: { 1: 1, 2: 0, 3: 0 }, unreadThreads: 1, applied: [due] } },
  releaseMessageEmail: async () => {},
}))
vi.mock('@/lib/teachers/read-unanswered', () => ({
  loadReadThreads: async () => [{ conversationId: 'c2', teacherProfileId: 't1', messageAt: new Date(), row: null }],
  planReadEmails: () => [{ teacherProfileId: 't1', due: [{ conversationId: 'c2' }], hadState: false, prevLastEmailAt: null }],
  claimReadEmail: async () => { h.claims.push('t1'); return { applied: [{ conversationId: 'c2', prev: null }] } },
}))
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { GET } = await import('./route')
const call = (qs = '', auth: string | null = 'Bearer cron-secret') => GET(new Request(`https://eno.vn/api/cron/reply-reminders${qs}`, { headers: auth ? { authorization: auth } : {} }) as never) as Promise<Response>

beforeEach(() => { process.env.CRON_SECRET = 'cron-secret'; h.sends = []; h.keys = []; h.skip = []; h.claims = []; h.stop = false })

describe('GET /api/cron/reply-reminders', () => {
  it('needs the cron secret', async () => {
    expect((await call('', null)).status).toBe(401)
    expect(h.sends).toEqual([])
  })
  it('⛔ a dry run counts, and claims and sends nothing', async () => {
    const res = await call('?dryRun=1')
    const text = await res.text()
    expect(JSON.parse(text)).toMatchObject({ dryRun: true, unread: 1, sellers: 1, first: 1, second: 0, read: 1, teachers: 1 })
    expect(text.length).toBeLessThan(200) // eno-cron.sh prints the first 200 bytes
    expect([h.sends, h.claims]).toEqual([[], []])
  })
  it('writes to the seller in their language and to the teacher, each with the one-click headers of the shared list', async () => {
    expect(await (await call()).json()).toMatchObject({ ok: true, teachers: 2, sent: 2 })
    expect(h.sends.map((m) => [m.to, m.subject])).toEqual([['s1@example.com', 'Bạn có tin nhắn mới về tin đăng trên eno.vn'], ['t1@example.com', 'Did you mean to reply?']])
    expect(h.sends[0].headers['List-Unsubscribe']).toBe('<https://eno.vn/api/unsubscribe?token=signed-s1&list=messages>')
    expect(h.keys.map((k) => k.replace(/\d+$/, ''))).toEqual(['reply-reminders/seller/s1/', 'reply-reminders/teacher/t1/'])
  })
  it('⛔ leaves out the shops eno answers', async () => {
    await call()
    expect(h.skip).toEqual(['eno-shop'])
  })
  it('an exhausted quota stops both lists', async () => {
    h.stop = true
    const res = await call()
    expect(res.status).toBe(500)
    expect(await res.json()).toMatchObject({ stopped: 'daily_quota_exceeded', sent: 0, left: 1 })
    expect(h.sends).toHaveLength(1)
  })
})

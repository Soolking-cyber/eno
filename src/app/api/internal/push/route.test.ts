import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/** THE RUST SERVICE'S PUSH: handed over once, sent after the answer, and nothing it did not say. */
const later: (() => unknown)[] = []
vi.mock('next/server', async (load) => ({ ...(await load<object>()), after: (work: () => unknown) => { later.push(work) } }))
vi.mock('@/lib/db', () => ({ db: {} }))
const sendPushToProfile = vi.hoisted(() => vi.fn(async () => 0))
const syncBadgeToProfile = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/lib/push', () => ({ sendPushToProfile }))
vi.mock('@/lib/native-push', () => ({ syncBadgeToProfile }))

const rateLimit = vi.hoisted(() => vi.fn(async (..._: unknown[]) => ({ success: true, remaining: 1, limit: 60, resetSec: 60, windowSec: 60 })))
vi.mock('@/lib/ratelimit', () => ({ rateLimit }))

import { POST } from './route'

const SECRET = 'for-tests-'.repeat(4)
const TO = '00000000-0000-4000-8000-00000000abcd'
const call = (body: unknown, headers: Record<string, string> = {}) =>
  POST(new Request('http://127.0.0.1:3001/api/internal/push', {
    method: 'POST', body: JSON.stringify(body),
    headers: { host: '127.0.0.1:3001', 'x-eno-internal': SECRET, 'content-type': 'application/json', ...headers },
  }))
const sent = async () => { for (const work of later.splice(0)) await work() }

beforeEach(() => { later.length = 0; vi.clearAllMocks(); vi.stubEnv('ENO_INTERNAL_SECRET', SECRET) })
afterEach(() => vi.unstubAllEnvs())

describe('POST /api/internal/push', () => {
  it('sends the push after the answer, once, as it was said', async () => {
    const push = { title: { vi: 'a', en: 'b' }, body: 'c', url: '/messages/cabc123', tag: 'convo-cabc123', badge: 0, silent: false, ring: true }
    const delivery = { urgency: 'very-low', ttlSec: 0, topic: 't', skipBadge: true }
    const res = await call({ to: TO, push, delivery })
    expect(await res.json()).toEqual({ ok: true })
    expect(sendPushToProfile).not.toHaveBeenCalled()
    await sent()
    expect(sendPushToProfile.mock.calls).toEqual([[TO, push, delivery]])
    expect(syncBadgeToProfile).not.toHaveBeenCalled()
  })
  it('⛔ opens a thread or a case, and nothing else; its texts and names are short', async () => {
    const takes = async (push: object, delivery?: object) => (await call({ to: TO, push: { title: 'a', ...push }, ...(delivery ? { delivery } : {}) })).status
    for (const push of [{ url: '/disputes/c1' }, { title: 'x'.repeat(200), body: 'x'.repeat(500) }, { tag: 'dispute-c1' }]) expect(await takes(push), JSON.stringify(push)).toBe(200)
    for (const push of [{ url: '/x' }, { url: '//elsewhere.example.test' }, { url: 'https://elsewhere.example.test/messages/c1' }, { url: '/messages/' },
      { url: '/messages/c1/../../x' }, { url: '/messages/c1?x' }, { url: '/messages/c1\n' }, { title: 'x'.repeat(201) }, { title: { vi: 'x'.repeat(201), en: 'a' } }, { body: 'x'.repeat(501) },
      { tag: 'x'.repeat(81) }, { tag: 'a b' }]) expect(await takes(push), JSON.stringify(push)).toBe(400)
    expect(await takes({}, { topic: 'x'.repeat(33) })).toBe(400)
    expect(later).toHaveLength(3)
  })
  it('⛔ a person gets so many in a minute; what is more is refused', async () => {
    rateLimit.mockResolvedValueOnce({ success: false, remaining: 0, limit: 60, resetSec: 9, windowSec: 60 })
    expect((await call({ to: TO, push: { title: 'a' } })).status).toBe(429)
    expect(later).toEqual([])
    for (const body of [{ to: TO }, { to: TO, push: { title: 'a', url: '/disputes/c1' } }]) expect((await call(body)).status).toBe(200)
    expect(rateLimit.mock.calls).toEqual(['chat', 'badge', 'case'].map((kind) => ['internal-push', `${TO}:${kind}`, 60, '1 m']))
  })
  it('without a push only sets the number', async () => {
    expect((await call({ to: TO })).status).toBe(200)
    await sent()
    expect(syncBadgeToProfile.mock.calls).toEqual([[TO]])
    expect(sendPushToProfile).not.toHaveBeenCalled()
  })
  it('⛔ refuses what it does not know, and sends nothing', async () => {
    for (const body of [null, {}, { to: 'x' }, { to: TO, push: {} }, { to: TO, push: { title: 'a', sound: 'x' } }, { to: TO, push: { title: { vi: 'a' } } },
      { to: TO, delivery: { urgency: 'loud' } }, { to: TO, extra: 1 }]) {
      expect((await call(body)).status, JSON.stringify(body)).toBe(400)
    }
    expect((await call({ to: TO, push: { title: 'x'.repeat(70_000) } })).status).toBe(413)
    expect((await call({ to: TO }, { 'x-eno-internal': 'wrong' })).status).toBe(401)
    expect(later).toEqual([])
  })
})

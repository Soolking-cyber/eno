import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/** THE RUST SERVICE'S PUSH: handed over once, sent after the answer, and nothing it did not say. */
const later: (() => unknown)[] = []
vi.mock('next/server', async (load) => ({ ...(await load<object>()), after: (work: () => unknown) => { later.push(work) } }))
vi.mock('@/lib/db', () => ({ db: {} }))
const sendPushToProfile = vi.hoisted(() => vi.fn(async () => 0))
const syncBadgeToProfile = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/lib/push', () => ({ sendPushToProfile }))
vi.mock('@/lib/native-push', () => ({ syncBadgeToProfile }))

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
    const push = { title: { vi: 'a', en: 'b' }, body: 'c', url: '/x', tag: 't', badge: 0, silent: false, ring: true }
    const delivery = { urgency: 'very-low', ttlSec: 0, topic: 't', skipBadge: true }
    const res = await call({ to: TO, push, delivery })
    expect(await res.json()).toEqual({ ok: true })
    expect(sendPushToProfile).not.toHaveBeenCalled()
    await sent()
    expect(sendPushToProfile.mock.calls).toEqual([[TO, push, delivery]])
    expect(syncBadgeToProfile).not.toHaveBeenCalled()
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

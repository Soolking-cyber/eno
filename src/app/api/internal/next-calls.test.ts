import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'

/** WHAT THE RUST SERVICE SENDS, WORD FOR WORD (eno-bridge checks itself against the same file), through the real proxy and the real check of each route. */
vi.mock('next/server', async (load) => ({ ...(await load<object>()), after: () => {} }))
vi.mock('@/lib/db', () => ({ db: { message: { findUnique: async () => null }, conversation: { findUnique: async () => null } } }))
vi.mock('@/lib/ratelimit', () => ({ kv: {}, rateLimit: async () => ({ success: true }) }))
for (const [name, words] of Object.entries({
  'offer-guard': ['recordFixedPriceOfferAttempt'], 'first-lead': ['tellFirstLead'], 'message-follow-up': ['followUps'], 'teachers/notify': ['isQuietGap'],
  push: ['sendPushToProfile'], 'native-push': ['syncBadgeToProfile'],
})) vi.doMock(`@/lib/${name}`, () => Object.fromEntries(words.map((word) => [word, vi.fn()])))

type Call = { door: 'chat' | 'push'; body: object }
const calls: Call[] = JSON.parse(readFileSync(join(process.cwd(), 'rust/contract/fixtures/next-calls.json'), 'utf8'))
const SECRET = 'for-tests-'.repeat(4)
const doors = { chat: () => import('./chat/route'), push: () => import('./push/route') }

afterEach(() => vi.unstubAllEnvs())

describe('the calls of the Rust service', () => {
  it.each(calls.map((call) => [`${call.door} ${Object.keys(call.body)}`, call] as const))('%s', async (_, { door, body }) => {
    for (const [name, value] of [['EDGE_SECRET', 'edge'], ['NEXT_PUBLIC_APP_URL', 'https://eno.vn'], ['ENO_INTERNAL_SECRET', SECRET]]) vi.stubEnv(name, value)
    const { NextRequest } = await import('next/server')
    const { proxy } = await import('@/proxy')
    const { POST } = await doors[door]()
    // The name of the app's container, as the service calls it.
    const send = (more: object) => new NextRequest(`http://eno-vn-app:3001/api/internal/${door}`, {
      method: 'POST', body: JSON.stringify({ ...body, ...more }), headers: { host: 'eno-vn-app:3001', 'content-type': 'application/json', 'x-eno-internal': SECRET },
    })
    const passed = proxy(send({}))
    expect([passed.status, passed.headers.get('x-middleware-next')]).toEqual([200, '1'])
    expect((await POST(send({}))).status).toBe(200)
    expect((await POST(send({ other: 1 }))).status).toBe(400)
  })
})

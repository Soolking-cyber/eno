import { createHmac } from 'node:crypto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ store: new Map<string, unknown>(), staff: true }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logInfo: () => {}, logWarn: () => {}, logError: () => {} }))
vi.mock('@/lib/user-blocks', () => ({ isStaffProfile: async () => h.staff }))
vi.mock('@/lib/ratelimit', () => ({
  kv: { set: async (k: string, v: unknown, o?: { nx?: boolean }) => { if (o?.nx && h.store.has(k)) return null; h.store.set(k, v); return 'OK' } },
}))
const { guestEars, ownEars, signEarsKey } = await import('./own-ears')
const { admit, isGuest, GUEST_MS } = await import('../../../infra/vn-node/guide-ears/admit')

const KEY = 'k'.repeat(40)
const session = () => ({ id: 's1', deadline: Date.now() + 600_000 })
const health = vi.fn(async () => Response.json({ free: 1 }))

beforeEach(() => {
  h.store.clear(); h.staff = true
  health.mockReset().mockImplementation(async () => Response.json({ free: 1 }))
  vi.stubGlobal('fetch', health)
  vi.stubEnv('GUIDE_EARS_URL', 'http://eno-guide-ears:8095'); vi.stubEnv('GUIDE_EARS_KEY', KEY)
})
afterEach(() => { vi.unstubAllGlobals(); vi.unstubAllEnvs() })

describe('own ears: everyone, Soniox behind them', () => {
  it('a signed key and an address on this site', async () => {
    const s = session(), got = await ownEars(s, 'admin')
    expect(got!.url).toMatch(/^wss?:\/\/[^/]+\/api\/guide-ears$/)
    const [by, until, nonce, sig] = got!.apiKey.split('.')
    expect(Number(by)).toBeLessThanOrEqual(Date.now() + 60_000)
    expect(Number(until)).toBe(s.deadline)
    expect(sig).toBe(createHmac('sha256', KEY).update(`${by}.${until}.${nonce}`).digest('hex'))
    // live-stt.ts sends it as a WebSocket subprotocol: RFC 7230 token characters only.
    expect(got!.apiKey).toMatch(/^[0-9a-f.]+$/)
  })
  it('a member gets them too, and an idle window of theirs still closes', async () => {
    expect((await ownEars(session(), 'admin'))!.stay).toBe(true)
    h.staff = false
    expect(await ownEars({ ...session(), id: 's2' }, 'member')).toMatchObject({ apiKey: expect.any(String), stay: false })
  })
  it('a second key of the same session is Soniox’s', async () => {
    expect(await ownEars(session(), 'admin')).not.toBeNull()
    expect(await ownEars(session(), 'admin')).toBeNull()
  })
  it('busy: Soniox', async () => {
    health.mockImplementationOnce(async () => Response.json({ free: 0 }))
    expect(await ownEars(session(), 'admin')).toBeNull()
  })
  it('unwell, silent, unset or somewhere else: Soniox', async () => {
    health.mockImplementationOnce(async () => new Response(null, { status: 503 }))
    expect(await ownEars({ ...session(), id: 'a' }, 'admin')).toBeNull()
    health.mockImplementationOnce(async () => { throw new TypeError('down') })
    expect(await ownEars({ ...session(), id: 'b' }, 'admin')).toBeNull()
    vi.stubEnv('GUIDE_EARS_URL', 'http://evil.example:8095')
    expect(await ownEars({ ...session(), id: 'c' }, 'admin')).toBeNull()
    vi.stubEnv('GUIDE_EARS_URL', '')
    expect(await ownEars({ ...session(), id: 'd' }, 'admin')).toBeNull()
  })
  it('the ears take the site’s own key once, and no other', async () => {
    const now = Date.now(), until = now + 600_000, key = signEarsKey(KEY, now + 60_000, until)
    expect(admit(KEY, key, now)).toBe(until)
    expect(admit(KEY, key, now)).toBeNull()
    expect(admit(KEY, signEarsKey('x'.repeat(40), now + 60_000, until), now)).toBeNull()
    expect(admit(KEY, signEarsKey(KEY, now - 1, until), now)).toBeNull()
    expect(admit(KEY, signEarsKey(KEY, now + 60_000, until).replace(String(until), String(until + 9)), now)).toBeNull()
    for (const bad of [undefined, '', '1.2.3', 'a.b.c.d', `${key}.x`]) expect(admit(KEY, bad, now)).toBeNull()
  })
})

describe('⛔ a visitor without an account: one answer, on eno\'s own ears alone', () => {
  it('a key marked as a guest\'s under the signature, open for 10 s, heard for 12 at most, taken once', async () => {
    health.mockImplementation(async () => Response.json({ free: 2, guests: 1 }))
    const got = (await guestEars())!
    const [by, until, nonce] = got.apiKey.split('.')
    expect(got.url).toMatch(/\/api\/guide-ears$/)
    expect(Number(by)).toBeLessThanOrEqual(Date.now() + 10_000)
    expect(Number(until) - Number(by)).toBe(GUEST_MS)
    expect(isGuest(got.apiKey)).toBe(true)
    expect(got.apiKey).toMatch(/^[0-9a-g.]+$/) // a WebSocket subprotocol
    // The mark cannot be taken off, and a member's key has none.
    expect(admit(KEY, `${by}.${until}.${nonce.slice(1)}.${got.apiKey.split('.')[3]}`)).toBeNull()
    expect(admit(KEY, got.apiKey)).toBe(Number(until))
    expect(admit(KEY, got.apiKey)).toBeNull()
    expect(isGuest((await ownEars({ ...session(), id: 'm' }, 'member'))!.apiKey)).toBe(false)
    for (const bad of [undefined, '', '1.2']) expect(isGuest(bad)).toBe(false)
  })
  it('never the last place, which is a member\'s; never when they are unwell, silent or off', async () => {
    // The last: ears from before guests, without their limits.
    for (const says of [{ free: 1, guests: 0 }, { free: 0, guests: 0 }, { free: 2 }]) { health.mockImplementationOnce(async () => Response.json(says)); expect(await guestEars()).toBeNull() }
    health.mockImplementationOnce(async () => new Response(null, { status: 503 }))
    expect(await guestEars()).toBeNull()
    health.mockImplementationOnce(async () => { throw new TypeError('down') })
    expect(await guestEars()).toBeNull()
    vi.stubEnv('GUIDE_EARS_URL', '')
    expect(await guestEars()).toBeNull()
  })
  it('ears on a developer\'s own machine are asked directly', async () => {
    vi.stubEnv('GUIDE_EARS_URL', 'http://localhost:8097')
    health.mockImplementation(async () => Response.json({ free: 2, guests: 1 }))
    expect((await guestEars())!.url).toBe('ws://localhost:8097/api/guide-ears')
  })
})

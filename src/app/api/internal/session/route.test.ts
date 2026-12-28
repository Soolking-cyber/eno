import 'next/dist/server/node-environment-baseline' // what Next loads first
import { AsyncLocalStorage } from 'node:async_hooks'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * THE SESSION ENDPOINT on the real parts: this app's auth helpers, @supabase/ssr, auth-js and Next's own cookie store, against a
 * stand-in auth server that keeps GoTrue's rules for refresh tokens (one use, the same answer again inside the reuse interval,
 * and the end of the session for a reuse after it). Only the database is a stub.
 */
const h = vi.hoisted(() => {
  process.env.NEXT_PUBLIC_SUPABASE_URL = 'https://sb.eno.test'
  process.env.NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY = 'publishable'
  return {
    request: null as unknown as AsyncLocalStorage<{ headers: Headers; cookies: unknown }>,
    jobs: [] as Array<() => unknown>,
    profiles: new Set<string>(),
    created: [] as string[],
    signIns: [] as unknown[][],
    dbDown: false,
  }
})
vi.mock('next/headers', () => ({ headers: async () => h.request.getStore()!.headers, cookies: async () => h.request.getStore()!.cookies }))
vi.mock('next/server', async (original) => ({ ...(await original<object>()), after: (fn: () => unknown) => { h.jobs.push(fn) } }))
vi.mock('@/lib/db', () => ({
  db: {
    profile: {
      findUnique: async ({ where }: { where: { id: string } }) => {
        if (h.dbDown) throw new Error('database down')
        return h.profiles.has(where.id) ? { id: where.id, trustScore: 100, lastSeenAt: new Date() } : null
      },
    },
    $executeRawUnsafe: async (_sql: string, ...params: unknown[]) => { h.signIns.push(params); return 1 },
  },
}))
vi.mock('@/lib/profile', () => ({ ensureProfile: async (u: { id: string }) => { h.profiles.add(u.id); h.created.push(u.id); return { id: u.id } } }))

import { RequestCookies } from 'next/dist/server/web/spec-extension/cookies'
import { appendMutableCookies, MutableRequestCookiesAdapter } from 'next/dist/server/web/spec-extension/adapters/request-cookies'
import { resetSignInRecordForTests } from '@/lib/sign-in-record'
import { POST } from './route'

h.request = new AsyncLocalStorage()
const SECRET = 'for-tests-'.repeat(4)
const PID = '22222222-2222-4222-8222-222222222222'
const NAME = 'sb-sb-auth-token'
const now = () => Math.floor(Date.now() / 1000)
const b64 = (v: unknown) => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url')

// ── the auth server ──
type Session = { id: string; active: string; parent: string | null; rotatedAt: number; ended: boolean }
let keys: CryptoKeyPair
let kid: string // new with every pair: auth-js remembers a key by its name
let sessions: Session[]
let calls: string[]
let outage: { status: number; paths: string[]; html?: boolean } | null = null
let issued: string[]
const REUSE_MS = 10_000
const user = (big = false) => ({ id: PID, aud: 'authenticated', email: 'person@example.com', app_metadata: {}, user_metadata: big ? { note: 'n'.repeat(5000) } : {}, created_at: '2026-01-01T00:00:00Z' })
let bigUser = false

async function accessToken(sessionId: string, exp: number): Promise<string> {
  const body = `${b64({ alg: 'ES256', kid, typ: 'JWT' })}.${b64({ sub: PID, session_id: sessionId, exp, iat: now(), jti: crypto.randomUUID(), amr: [{ method: 'otp', timestamp: 1_797_000_000 }] })}`
  const sig = await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, keys.privateKey, new TextEncoder().encode(body))
  const jwt = `${body}.${Buffer.from(sig).toString('base64url')}`
  issued.push(jwt)
  return jwt
}
async function tokenBody(s: Session, exp = now() + 3600) {
  return { access_token: await accessToken(s.id, exp), token_type: 'bearer', expires_in: exp - now(), expires_at: exp, refresh_token: s.active, user: user(bigUser) }
}
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', 'x-supabase-api-version': '2024-01-01' } })
const authServer = async (input: unknown, init?: RequestInit): Promise<Response> => {
  const url = new URL(String(input))
  calls.push(url.pathname.replace('/auth/v1', ''))
  if (url.pathname.endsWith('/jwks.json')) return json({ keys: [{ ...(await crypto.subtle.exportKey('jwk', keys.publicKey)), kid, alg: 'ES256' }] })
  if (outage?.html && outage.paths.some((p) => url.pathname.endsWith(p))) return new Response('<html>slow down</html>', { status: outage.status, headers: { 'content-type': 'text/html' } })
  if (outage?.paths.some((p) => url.pathname.endsWith(p))) return json({ code: 'unexpected_failure', message: 'not now' }, outage.status)
  if (url.pathname.endsWith('/token')) {
    const { refresh_token: sent } = JSON.parse(String(init?.body)) as { refresh_token: string }
    const s = sessions.find((x) => x.active === sent || x.parent === sent)
    if (!s || s.ended) return json({ code: 'refresh_token_not_found', message: 'Invalid Refresh Token: Refresh Token Not Found' }, 400)
    if (s.active === sent) { s.parent = sent; s.active = `rt-${crypto.randomUUID()}`; s.rotatedAt = Date.now(); issued.push(s.active) }
    else if (Date.now() - s.rotatedAt > REUSE_MS) { s.ended = true; return json({ code: 'refresh_token_already_used', message: 'Invalid Refresh Token: Already Used' }, 400) }
    return json(await tokenBody(s))
  }
  const jwt = new Headers(init?.headers).get('authorization')!.slice(7)
  const { session_id: id, exp } = JSON.parse(Buffer.from(jwt.split('.')[1], 'base64url').toString()) as { session_id: string; exp: number }
  if (exp <= now()) return json({ code: 'bad_jwt', message: 'token is expired' }, 403)
  if (sessions.find((x) => x.id === id)?.ended) return json({ code: 'session_not_found', message: 'Session from session_id claim in JWT does not exist' }, 403)
  return json(user())
}

// ── the visitor's browser and the Rust service ──
type Jar = Map<string, string>
async function signedIn(expiresIn: number, s: Partial<Session> = {}): Promise<{ jar: Jar; session: Session }> {
  const session: Session = { id: crypto.randomUUID(), active: `rt-${crypto.randomUUID()}`, parent: null, rotatedAt: 0, ended: false, ...s }
  sessions.push(session); issued.push(session.active)
  return { jar: new Map([[NAME, `base64-${b64(await tokenBody(session, now() + expiresIn))}`]]), session }
}
const cookieHeader = (jar: Jar) => [...jar].map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join('; ')
/** What a browser, and the Rust service, make of the answer's Set-Cookie headers. */
const applied = (jar: Jar, res: Response): Jar => {
  const next = new Map(jar)
  for (const line of res.headers.getSetCookie()) {
    const [, name, value] = /^([^=]+)=([^;]*)/.exec(line)!
    if (!value || /max-age=0(?:;|$)/i.test(line)) next.delete(name); else next.set(name, decodeURIComponent(value))
  }
  return next
}
const ask = async (jar: Jar, headers: Record<string, string> = {}): Promise<Response> => {
  const all = new Headers({ host: '127.0.0.1:3001', 'x-eno-internal': SECRET, 'x-eno-visitor-ip': '203.0.113.9', cookie: cookieHeader(jar), ...headers })
  for (const [k, v] of Object.entries(headers)) if (!v) all.delete(k)
  const store = MutableRequestCookiesAdapter.wrap(new RequestCookies(all))
  const req = new Request('http://127.0.0.1:3001/api/internal/session', { method: 'POST', headers: all })
  const res = await h.request.run({ headers: all, cookies: store }, () => POST(req))
  const out = new Headers(res.headers)
  appendMutableCookies(out, store) // as Next does with a route handler's answer
  return new Response(res.body, { status: res.status, headers: out })
}
const flush = async () => { for (const job of h.jobs.splice(0)) await job() }
const refreshes = () => calls.filter((c) => c === '/token').length

const printed: string[] = []
beforeEach(async () => {
  keys = (await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify'])) as CryptoKeyPair
  kid = crypto.randomUUID()
  sessions = []; calls = []; issued = []; outage = null; bigUser = false
  Object.assign(h, { jobs: [], created: [], signIns: [], dbDown: false, profiles: new Set([PID]) })
  resetSignInRecordForTests()
  delete (globalThis as { GLOBAL_JWKS?: unknown }).GLOBAL_JWKS
  vi.stubGlobal('fetch', authServer)
  vi.stubEnv('ENO_INTERNAL_SECRET', SECRET); vi.stubEnv('EDGE_SECRET', 'edge'); vi.stubEnv('SIGN_IN_RECORD', '')
  printed.length = 0
  for (const m of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, m).mockImplementation((...a: unknown[]) => { printed.push(a.map((x) => (x instanceof Error ? `${x.stack}` : JSON.stringify(x) ?? String(x))).join(' ')) })
})
afterEach(() => {
  // ⛔ Whatever the case was: no secret, cookie or token was printed.
  const all = printed.join('\n')
  for (const s of [SECRET, 'base64-', ...issued]) expect(all.includes(s)).toBe(false)
  vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.unstubAllEnvs()
})

describe('a signed-in visitor', () => {
  it('a valid session: the id, no new cookie, the sign-in record with the address the caller gave', async () => {
    const { jar, session } = await signedIn(3600)
    const res = await ask(jar)
    expect([res.status, await res.json(), res.headers.getSetCookie(), res.headers.get('cache-control')]).toEqual([200, { userId: PID }, [], 'private, no-store'])
    expect(refreshes()).toBe(0)
    await flush()
    expect(h.signIns).toEqual([[session.id, PID, new Date(1_797_000_000_000).toISOString(), '203.0.113.9']])
  })

  it('an expired access token: refreshed once, and the new cookies are a session that needs no refresh', async () => {
    const { jar, session } = await signedIn(-60)
    const res = await ask(jar)
    const body = await res.text()
    expect([res.status, body, refreshes()]).toEqual([200, JSON.stringify({ userId: PID }), 1])
    const line = res.headers.getSetCookie()[0]
    expect(line).toMatch(new RegExp(`^${NAME}=base64-.*Path=/`))
    expect(line).toMatch(/SameSite=lax/i)
    expect(line).not.toMatch(/HttpOnly|Domain=/i)
    for (const t of issued) expect(body).not.toContain(t)

    const after = applied(jar, res)
    expect(JSON.parse(Buffer.from(after.get(NAME)!.slice(7), 'base64url').toString()).refresh_token).toBe(session.active)
    expect(await (await ask(after)).json()).toEqual({ userId: PID })
    expect(refreshes()).toBe(1)
  })

  it('a token that runs into the refresh margin during the call: the refresh is sent on', async () => {
    const { jar } = await signedIn(3600)
    const real = Date.now
    // Past the margin once the account has been checked (two GET /user), before the claims are read.
    vi.spyOn(Date, 'now').mockImplementation(() => real() + (calls.filter((c) => c === '/user').length >= 2 ? 3_550_000 : 0))
    const res = await ask(jar)
    vi.mocked(Date.now).mockRestore()
    expect([res.status, refreshes()]).toEqual([200, 1])
    expect(res.headers.getSetCookie()).toHaveLength(1)
  })

  it('a session too long for one cookie: the parts replace the old single cookie, which is cleared', async () => {
    const { jar } = await signedIn(-60)
    bigUser = true
    const after = applied(jar, await ask(jar))
    expect([...after.keys()].sort()).toEqual([`${NAME}.0`, `${NAME}.1`, `${NAME}.2`])
    expect(await (await ask(after)).json()).toEqual({ userId: PID })
    expect(refreshes()).toBe(1)
  })

  it('no profile yet: it is created', async () => {
    h.profiles.clear()
    const { jar } = await signedIn(3600)
    expect(await (await ask(jar)).json()).toEqual({ userId: PID })
    expect(h.created).toEqual([PID])
  })
})

describe('two calls at once with one expired session', () => {
  it('both are signed in, and either answer’s cookies work afterwards', async () => {
    const { jar } = await signedIn(-60)
    const [a, b] = await Promise.all([ask(jar), ask(jar)])
    expect([a.status, b.status]).toEqual([200, 200])
    expect(refreshes()).toBe(2)
    for (const res of [a, b]) expect(await (await ask(applied(jar, res))).json()).toEqual({ userId: PID })
    expect(refreshes()).toBe(2)
  })
})

describe('nobody is signed in', () => {
  it('no cookie at all: null, nothing asked, nothing set', async () => {
    const res = await ask(new Map([['lang', 'vi']]))
    expect([res.status, await res.json(), res.headers.getSetCookie(), calls]).toEqual([200, { userId: null }, [], []])
  })
  it.each([
    ['a refresh token the server does not know', async () => { const s = await signedIn(-60); sessions.length = 0; return s.jar }],
    ['a refresh token used again after the reuse interval', async () => {
      const s = await signedIn(-60)
      Object.assign(s.session, { parent: s.session.active, active: 'rt-newer', rotatedAt: Date.now() - 60_000 })
      return s.jar
    }],
    ['a session ended elsewhere, its access token not expired', async () => (await signedIn(3600, { ended: true })).jar],
  ])('%s: null, and the cookies are cleared', async (_name, make) => {
    const jar = await make()
    const res = await ask(jar)
    expect([res.status, await res.json()]).toEqual([200, { userId: null }])
    expect(applied(jar, res).size).toBe(0)
    await flush()
    expect(h.signIns).toEqual([])
  })
  it('a cookie that is no session: null', async () => {
    expect(await (await ask(new Map([[NAME, 'base64-!!!']]))).json()).toEqual({ userId: null })
  })
})

describe('⛔ "could not ask" is never "signed out"', () => {
  // A 500 on a refresh is retried for 30 s (auth-js), then ends the same way as the 429.
  it.each([[429, 3600], [429, -60], [409, -60], [422, -60], [500, 3600]])('the auth server answers %i, the access token has %i s left: 503, and no cookie is cleared', async (status, left) => {
    const { jar } = await signedIn(left)
    outage = { status, paths: ['/token', '/user'] }
    const res = await ask(jar)
    expect([res.status, await res.json(), res.headers.getSetCookie()]).toEqual([503, { error: 'session_unavailable' }, []])
    outage = null
    expect(await (await ask(jar)).json()).toEqual({ userId: PID })
  })
  it('a proxy answers with a page instead of the auth server: 503, and no cookie is cleared', async () => {
    const { jar } = await signedIn(-60)
    outage = { status: 429, paths: ['/token'], html: true }
    const res = await ask(jar)
    expect([res.status, res.headers.getSetCookie()]).toEqual([503, []])
  })
  it('it refreshes the session and then cannot say whose it is: 503, with the new cookies', async () => {
    const { jar } = await signedIn(-60)
    outage = { status: 500, paths: ['/user'] }
    const res = await ask(jar)
    expect(res.status).toBe(503)
    outage = null
    expect(await (await ask(applied(jar, res))).json()).toEqual({ userId: PID })
    expect(refreshes()).toBe(1)
  })
  it('the database fails after a refresh: 500, and the new cookies are still sent', async () => {
    h.dbDown = true
    const { jar } = await signedIn(-60)
    const res = await ask(jar)
    expect([res.status, res.headers.get('cache-control')]).toEqual([500, 'private, no-store'])
    h.dbDown = false
    expect(await (await ask(applied(jar, res))).json()).toEqual({ userId: PID })
    expect(refreshes()).toBe(1)
  })
})

describe('the native app’s token', () => {
  const withToken = (token: string, more: Record<string, string> = {}) => ask(new Map(), { cookie: '', authorization: `Bearer ${token}`, ...more })
  const token = async (left: number, s: Partial<Session> = {}) => {
    const { session } = await signedIn(3600, s)
    return { session, jwt: await accessToken(session.id, now() + left) }
  }
  it('no profile yet: it is created, no cookie is set, and the sign-in is written down', async () => {
    h.profiles.clear()
    const { session, jwt } = await token(3600)
    const res = await withToken(jwt)
    expect([res.status, await res.json(), res.headers.getSetCookie(), h.created, refreshes()]).toEqual([200, { userId: PID }, [], [PID], 0])
    await flush()
    expect(h.signIns).toEqual([[session.id, PID, new Date(1_797_000_000_000).toISOString(), '203.0.113.9']])
    expect(await (await withToken(jwt)).json()).toEqual({ userId: PID })
    expect(h.created).toEqual([PID])
  })
  it('an expired token and one of an ended session: null, and nothing is made', async () => {
    h.profiles.clear()
    for (const { jwt } of [await token(-60), await token(3600, { ended: true })]) {
      const res = await withToken(jwt)
      expect([res.status, await res.json(), res.headers.getSetCookie()]).toEqual([200, { userId: null }, []])
    }
    expect([h.created, h.signIns, refreshes()]).toEqual([[], [], 0])
  })
  it('the auth server cannot say: 503', async () => {
    const { jwt } = await token(3600)
    outage = { status: 500, paths: ['/user'] }
    expect((await withToken(jwt)).status).toBe(503)
  })
  it('another scheme, no token, or a token beside cookies: 400, and nothing is asked', async () => {
    const { jar } = await signedIn(3600)
    const { jwt } = await token(3600)
    calls = []
    for (const res of [await withToken(jwt, { authorization: 'Basic x' }), await withToken(jwt, { authorization: 'Bearer ' }), await ask(jar, { authorization: `Bearer ${jwt}` })]) expect(res.status).toBe(400)
    expect(calls).toEqual([])
  })
})

describe('⛔ refused before any session is read', () => {
  it('a wrong, missing or unset secret, and a request that came through the public proxy', async () => {
    const { jar } = await signedIn(-60)
    const refused: Record<string, string>[] = [{ 'x-eno-internal': 'wrong' }, { 'x-eno-internal': '' }, { 'x-real-ip': '203.0.113.9' }, { 'x-eno-edge': 'edge', 'cf-connecting-ip': '203.0.113.9' }, { host: 'eno.vn' }]
    for (const headers of refused) expect((await ask(jar, headers)).status, JSON.stringify(headers)).toBe(401)
    vi.stubEnv('ENO_INTERNAL_SECRET', undefined)
    expect((await ask(jar)).status).toBe(401)
    expect(calls).toEqual([])
  })
  it('no visitor address, one that is not an address, or a Bearer token beside the cookies', async () => {
    const { jar } = await signedIn(3600)
    const refused: Record<string, string>[] = [{ 'x-eno-visitor-ip': '' }, { 'x-eno-visitor-ip': 'off-edge' }, { authorization: 'Bearer x' }]
    for (const headers of refused) {
      expect((await ask(jar, headers)).status, JSON.stringify(headers)).toBe(400)
    }
    expect(calls).toEqual([])
  })
})

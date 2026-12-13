import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({
  jobs: [] as Array<() => Promise<void>>,
  headers: new Headers(),
  headersThrow: false,
  exec: vi.fn<(text: string, params?: unknown[]) => Promise<number>>(async () => 1),
}))
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => Promise<void>) => { h.jobs.push(fn) } }))
vi.mock('next/headers', () => ({ headers: async () => { if (h.headersThrow) throw new Error('no request'); return h.headers } }))
vi.mock('./db', () => ({ db: { $queryRawUnsafe: vi.fn(async () => []), $executeRawUnsafe: (t: string, ...p: unknown[]) => h.exec(t, p) } }))
vi.mock('./log', () => ({ logError: vi.fn() }))

import { addressOf, noteSession, noteSignOut, resetSignInRecordForTests, sessionOf, SIGN_IN_RETENTION_DAYS, signInExportOf, sweepSignInRecords } from './sign-in-record'

const SID = '11111111-1111-4111-8111-111111111111'
const PID = '22222222-2222-4222-8222-222222222222'
const claims = (over: Record<string, unknown> = {}) => ({ session_id: SID, sub: PID, iat: 1_797_000_900, amr: [{ method: 'otp', timestamp: 1_797_000_000 }], ...over })
const flush = async () => { const js = h.jobs.splice(0); for (const j of js) await j() }

beforeEach(() => {
  resetSignInRecordForTests()
  h.jobs = []; h.headersThrow = false; h.headers = new Headers({ 'cf-connecting-ip': '203.0.113.9' })
  h.exec.mockReset(); h.exec.mockResolvedValue(1)
  vi.stubEnv('SIGN_IN_RECORD', ''); vi.stubEnv('EDGE_SECRET', '')
})
afterEach(() => { vi.unstubAllEnvs(); vi.useRealTimers() })

describe('which session a verified token names', () => {
  it('takes the earliest sign-in step, never the last refresh; the older string form of amr falls back to iat', () => {
    expect(sessionOf(claims({ amr: [{ method: 'totp', timestamp: 1_797_000_500 }, { method: 'otp', timestamp: 1_797_000_000 }] }))!.signedInAt.getTime()).toBe(1_797_000_000_000)
    expect(sessionOf(claims({ amr: ['otp'] }))!.signedInAt.getTime()).toBe(1_797_000_900_000)
  })
  it.each([[null], [{}], [claims({ session_id: 'x' })], [claims({ sub: undefined })]])('names none for %j', (c) => { expect(sessionOf(c as never)).toBeNull() })
})

describe('noting a signed-in session', () => {
  it('the emergency stop (SIGN_IN_RECORD=0): nothing is read or written', async () => {
    vi.stubEnv('SIGN_IN_RECORD', '0')
    await noteSession(claims()); noteSignOut(claims(), h.headers); await flush()
    expect(h.exec).not.toHaveBeenCalled()
  })
  it('writes once per session, after the response, with the visitor’s address — however many requests arrive together', async () => {
    await Promise.all([noteSession(claims()), noteSession(claims()), noteSession(claims())])
    expect(h.exec).not.toHaveBeenCalled()
    await flush(); await noteSession(claims()); await flush()
    expect(h.exec).toHaveBeenCalledTimes(1)
    expect(h.exec.mock.calls[0][1]).toEqual([SID, PID, new Date(1_797_000_000_000).toISOString(), '203.0.113.9'])
    expect(h.exec.mock.calls[0][0]).toMatch(/ON CONFLICT \(session_id\) DO NOTHING/)
  })
  it('⛔ a request that cannot prove it came through our edge writes nothing, and the next one that can does', async () => {
    vi.stubEnv('EDGE_SECRET', 's3cret')
    await noteSession(claims()); await flush()
    expect(h.exec).not.toHaveBeenCalled()
    h.headers = new Headers({ 'cf-connecting-ip': '2001:db8::7', 'x-eno-edge': 's3cret' })
    await noteSession(claims()); await flush()
    expect(h.exec.mock.calls[0][1]![3]).toBe('2001:db8::7')
  })
  it('⛔ a failed write never reaches the request, pauses every write for a minute, then tries again', async () => {
    vi.useFakeTimers()
    h.exec.mockRejectedValueOnce(new Error('pool exhausted'))
    await noteSession(claims()); await expect(flush()).resolves.toBeUndefined()
    await noteSession(claims()); await noteSession(claims({ session_id: PID })); await flush()
    expect(h.exec).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(60_001)
    await noteSession(claims()); await flush()
    expect(h.exec).toHaveBeenCalledTimes(2)
  })
  it('outside a request it does nothing and does not throw', async () => {
    h.headersThrow = true
    await expect(noteSession(claims())).resolves.toBeUndefined()
    expect(h.jobs).toHaveLength(0)
  })
  it('only a real address is stored', () => {
    expect(addressOf(new Headers({ 'cf-connecting-ip': 'not-an-ip' }))).toBeNull()
    expect(addressOf(new Headers())).toBeNull()
  })
})

describe('signing out, keeping and handing over', () => {
  it('⛔ is an upsert for the token’s own session and account, and the latest sign-out stands', async () => {
    noteSignOut(claims(), h.headers)
    expect(h.exec).not.toHaveBeenCalled() // after the response: nobody waits
    await flush()
    const [sql, params] = h.exec.mock.calls[0]
    expect(params).toEqual([SID, PID, new Date(1_797_000_000_000).toISOString(), '203.0.113.9'])
    expect(sql).toMatch(/DO UPDATE SET signed_out_at = now\(\)/)
    expect(sql).toMatch(/WHERE sign_in_record\.profile_id = EXCLUDED\.profile_id$/)
  })
  it('a database that fails never fails the sign-out', async () => {
    h.exec.mockRejectedValueOnce(new Error('down'))
    expect(() => noteSignOut(claims(), h.headers)).not.toThrow()
    await expect(flush()).resolves.toBeUndefined()
  })
  it('⛔ keeps at least 12 months, counted from the end of the session — never from its start', async () => {
    expect(SIGN_IN_RETENTION_DAYS).toBeGreaterThanOrEqual(366)
    await sweepSignInRecords()
    const [stamp, del] = h.exec.mock.calls.map((c) => c[0])
    expect(stamp).toMatch(/SET ended_seen_at = now\(\)/)
    expect(stamp).toMatch(/WHERE r\.ended_seen_at IS NULL AND NOT EXISTS \(SELECT 1 FROM auth\.sessions/)
    expect(del).toMatch(/^DELETE FROM public\.sign_in_record WHERE ended_seen_at < now\(\) - interval '400 days'$/)
  })
  it('⛔ a database without the table fails the sweep (the cron goes red: /privacy says this runs); the export still hands over the log', async () => {
    const missing = Object.assign(new Error('relation "sign_in_record" does not exist'), { code: '42P01' })
    h.exec.mockRejectedValueOnce(missing)
    await expect(sweepSignInRecords()).rejects.toThrow('does not exist')
    const login = [{ action: 'login', at: new Date(0) }]
    await expect(signInExportOf(PID, { query: (async (q: string) => { if (q.includes('sign_in_record')) throw missing; return login }) as never, exec: async () => 0 })).resolves.toEqual({ sessions: [], log: login })
  })
})

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { handleBeacon, type Gate } from './outcome-capture'
import { buildReachExport } from './outcome-export'
import { purgeExpiredOutcomeSessions, type Sql } from './outcome-store'
import { afterEach } from 'vitest'

const SID = 'a'.repeat(32)
const ok: Gate = { consent: true, bot: false, staff: false }

function fakeSql() {
  const sessions = new Map<string, { t: number; channel: string; family: string; lang: string; market: string }>()
  const actions: unknown[][] = []
  const sql: Sql = {
    async exec(text, p = []) {
      if (text.startsWith('INSERT INTO outcome_session')) { if (sessions.has(p[0] as string)) return 0; sessions.set(p[0] as string, { t: 1000, channel: p[1] as string, family: p[2] as string, lang: p[3] as string, market: p[4] as string }); return 1 }
      if (text.startsWith('DELETE FROM outcome_session')) { sessions.delete(p[0] as string); return 1 }
      if (text.startsWith('INSERT INTO outcome_action')) { actions.push(p); return 1 }
      return 0
    },
    async query(text) {
      if (text.includes('SELECT started_at AS t')) return [] as never[]
      return [] as never[]
    },
  }
  return { sql, sessions, actions }
}

describe('handleBeacon', () => {
  const owns = vi.fn(async () => ({ sellerId: 's' }))
  it('stores only four labels, never the referrer URL or tracking params', async () => {
    const f = fakeSql()
    const r = await handleBeacon(f.sql, { op: 'landing', sid: SID, path: '/vi/listings/x?gclid=SECRET&q=0912345678', lang: 'vi', refHost: 'www.google.com', utmSource: '', adClickId: false }, ok, owns)
    expect(r.status).toBe('recorded')
    expect(JSON.stringify([...f.sessions.values()])).not.toMatch(/SECRET|0912|gclid/)
    expect(f.sessions.get(SID)).toMatchObject({ channel: 'google_organic', family: 'listing', lang: 'vi' })
  })
  it('no consent, bot or staff: nothing stored', async () => {
    for (const g of [{ ...ok, consent: false }, { ...ok, bot: true }, { ...ok, staff: true }]) {
      const f = fakeSql()
      expect((await handleBeacon(f.sql, { op: 'landing', sid: SID, path: '/' }, g, owns)).status).toBe('skipped')
      expect(f.sessions.size).toBe(0)
    }
  })
  it('revoked consent deletes the session even when consent is now off', async () => {
    const f = fakeSql()
    await handleBeacon(f.sql, { op: 'landing', sid: SID, path: '/' }, ok, owns)
    expect((await handleBeacon(f.sql, { op: 'revoke', sid: SID }, { ...ok, consent: false }, owns)).status).toBe('purged')
    expect(f.sessions.size).toBe(0)
  })
  it('a signed-in withdrawal also deletes the sessions of that account (buyer or seller owner), not only this tab', async () => {
    const f = fakeSql()
    const seen: { text: string; p: unknown[] }[] = []
    const sql: Sql = { query: f.sql.query, exec: async (text, p = []) => { seen.push({ text, p }); return f.sql.exec(text, p) } }
    await handleBeacon(sql, { op: 'revoke', sid: SID }, { ...ok, consent: false }, owns, Date.now(), 'profile-1')
    const acct = seen.find((x) => x.text.includes('outcome_action'))
    expect(acct?.p).toEqual(['profile-1'])
    expect(acct?.text).toMatch(/"Seller" WHERE "ownerId" = \$1/)
    expect(acct?.text).toMatch(/"Conversation" WHERE "buyerProfileId" = \$1/)
    seen.length = 0
    await handleBeacon(sql, { op: 'revoke', sid: SID }, { ...ok, consent: false }, owns) // signed out: this tab only
    expect(seen.some((x) => x.text.includes('outcome_action'))).toBe(false)
  })
  it('a signed-in withdrawal from a tab with NO session id still purges the account (no sid needed); signed out it does nothing', async () => {
    const f = fakeSql()
    const seen: { text: string; p: unknown[] }[] = []
    const sql: Sql = { query: f.sql.query, exec: async (text, p = []) => { seen.push({ text, p }); return f.sql.exec(text, p) } }
    expect((await handleBeacon(sql, { op: 'revoke' }, { ...ok, consent: false }, owns, Date.now(), 'profile-1')).status).toBe('purged')
    expect(seen.filter((x) => x.text.includes('outcome_action')).map((x) => x.p)).toEqual([['profile-1']])
    expect(seen.some((x) => /DELETE FROM outcome_session WHERE id = \$1/.test(x.text))).toBe(false)
    seen.length = 0
    expect((await handleBeacon(sql, { op: 'revoke' }, { ...ok, consent: false }, owns)).status).toBe('invalid')
    expect(seen).toEqual([])
  })
  it('a retried landing is not a second session; a bad sid is invalid', async () => {
    const f = fakeSql()
    await handleBeacon(f.sql, { op: 'landing', sid: SID, path: '/' }, ok, owns)
    expect((await handleBeacon(f.sql, { op: 'landing', sid: SID, path: '/' }, ok, owns)).status).toBe('skipped')
    expect((await handleBeacon(f.sql, { op: 'landing', sid: 'x', path: '/' }, ok, owns)).status).toBe('invalid')
  })
})

describe('buildReachExport (fake Sql)', () => {
  const emptySql: Sql = { exec: async () => 0, query: async () => [] as never[] }
  const now = Date.UTC(2026, 11, 12)
  it('rejects bad range / limit / cursor and empty data still answers a versioned doc', async () => {
    expect(await buildReachExport(emptySql, { from: '2026-12-02', minCell: 10, now })).toMatchObject({ ok: false, status: 400 })
    expect(await buildReachExport(emptySql, { limit: '0', minCell: 10, now })).toMatchObject({ ok: false, error: 'bad_limit' })
    expect(await buildReachExport(emptySql, { cursor: 'zzz', minCell: 10, now })).toMatchObject({ ok: false, error: 'bad_cursor' })
    const r = await buildReachExport(emptySql, { minCell: 10, now })
    expect(r.ok && r.body.schemaVersion).toBe('1.0.0')
    expect(r.ok && r.body.coverage.untrackedVisits).toBe('not_counted')
    expect(r.ok && r.body.rows).toEqual([])
  })
  it('a cursor from another snapshot answers 409', async () => {
    const stale = Buffer.from(JSON.stringify({ o: 0, s: 'old' })).toString('base64url')
    expect(await buildReachExport(emptySql, { cursor: stale, minCell: 10, now })).toMatchObject({ ok: false, status: 409 })
  })
})

describe('retention purge', () => {
  afterEach(() => { vi.unstubAllEnvs() })
  it('deletes sessions older than 28 weeks whether or not capture is on (retention outlives the flag)', async () => {
    const seen: string[] = []
    const sql: Sql = { query: async () => [] as never[], exec: async (t) => { seen.push(t); return 3 } }
    expect(await purgeExpiredOutcomeSessions(sql)).toBe(3) // flag unset
    vi.stubEnv('OUTCOME_SESSIONS', '0')
    expect(await purgeExpiredOutcomeSessions(sql)).toBe(3)
    vi.stubEnv('OUTCOME_SESSIONS', '1')
    expect(await purgeExpiredOutcomeSessions(sql)).toBe(3)
    expect(seen[0]).toBe("DELETE FROM outcome_session WHERE started_at < now() - interval '28 weeks'")
    expect(seen).toHaveLength(3)
  })
  it('no-ops when the tables do not exist; any other error still throws', async () => {
    vi.stubEnv('OUTCOME_SESSIONS', '1')
    const missing: Sql = { query: async () => [] as never[], exec: async () => { throw Object.assign(new Error('relation "outcome_session" does not exist'), { meta: { code: '42P01' } }) } }
    expect(await purgeExpiredOutcomeSessions(missing)).toBe(0)
    const broken: Sql = { query: async () => [] as never[], exec: async () => { throw new Error('connection reset') } }
    await expect(purgeExpiredOutcomeSessions(broken)).rejects.toThrow('connection reset')
  })
  it('the daily teacher-draft-retention cron runs it, independently of the other sweeps (source check)', () => {
    const src = readFileSync(join(__dirname, '../app/api/cron/teacher-draft-retention/route.ts'), 'utf8')
    expect(src).toContain('purgeExpiredOutcomeSessions(prismaSql)')
    expect(src).toMatch(/Promise\.allSettled\(\[purgeStaleTeacherDrafts\(\), sweepZalo\(\), purgeExpiredOutcomeSessions/)
  })
})

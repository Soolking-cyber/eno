// REAL-POSTGRES check of the sign-in records (src/lib/sign-in-record.ts). Runs only with ENO_IT_DATABASE_URL pointing at a scratch DB whose
// NAME ends in `_it` (never the :5433 tunnel); otherwise skipped. Applies scripts/sign-in-record-ddl.mjs itself.
//   U=postgresql://postgres@127.0.0.1:5544/eno_growth_it; DATABASE_URL=$U DIRECT_URL=$U ENO_IT_DATABASE_URL=$U bunx --bun vitest run src/lib/sign-in-record.it.test.ts
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import pg from 'pg'
vi.mock('server-only', () => ({}))
import { insertSignIn, insertSignOut, signInExportOf, sweepSignInRecords } from './sign-in-record'
import { isMissingTable } from './user-blocks'
import { prismaSql } from './outcome-store'
import { STEPS } from '../../scripts/sign-in-record-ddl.mjs'

const URL_ = process.env.ENO_IT_DATABASE_URL
const nameOk = (() => { try { return !!URL_ && /_it$/.test(new URL(URL_).pathname.replace(/^\//, '')) && !URL_.includes(':5433') } catch { return false } })()

;(nameOk ? describe : describe.skip)('sign-in records on real Postgres, through Prisma', () => {
  let pool: pg.Pool
  const A = '00000000-0000-4000-8000-00000000aa01', B = '00000000-0000-4000-8000-00000000bb01'
  const S = (n: number) => `00000000-0000-4000-8000-0000000000${String(n).padStart(2, '0')}`
  const ref = (n: number, profileId = A) => ({ sessionId: S(n), profileId, signedInAt: new Date('2026-12-01T00:00:00Z') })
  const row = async (n: number) => (await pool.query(`select *, host(first_seen_ip) fip, host(sign_out_ip) oip from sign_in_record where session_id = $1`, [S(n)])).rows[0]

  beforeAll(async () => {
    pool = new pg.Pool({ connectionString: URL_, max: 2 })
    const cur = (await pool.query('select current_database() as d')).rows[0].d as string
    if (!/_it$/.test(cur)) throw new Error(`refusing to write: database is ${cur}`)
    await pool.query('create schema if not exists auth')
    await pool.query('create table if not exists auth.sessions (id uuid primary key, created_at timestamptz)')
    await pool.query('create table if not exists auth.audit_log_entries (id uuid primary key default gen_random_uuid(), payload json, created_at timestamptz)')
    await pool.query('drop table if exists sign_in_record')
    for (const pass of [1, 2]) for (const s of STEPS) await pool.query(s).catch((e) => { throw new Error(`pass ${pass}: ${e.message}`) }) // idempotent
    await cleanup()
  })
  const cleanup = async () => { await pool.query(`delete from sign_in_record where profile_id in ('${A}','${B}')`); await pool.query(`delete from auth.sessions where id::text like '00000000-0000-4000-8000-0000000000%'`); await pool.query(`delete from auth.audit_log_entries where payload->>'actor_id' in ('${A}','${B}')`) }
  afterAll(async () => { if (pool) { await cleanup(); await pool.end() } })

  it('the auth server’s own sign-in time wins; a repeat write changes nothing; IPv6 is kept', async () => {
    await pool.query(`insert into auth.sessions (id, created_at) values ($1, '2026-11-30T10:00:00Z')`, [S(1)])
    await insertSignIn(prismaSql, ref(1), '2001:db8::7'); await insertSignIn(prismaSql, ref(1), '203.0.113.1')
    const r = await row(1)
    expect(r.signed_in_at.toISOString()).toBe('2026-11-30T10:00:00.000Z'); expect(r.fip).toBe('2001:db8::7'); expect(r.signed_out_at).toBeNull()
    await insertSignIn(prismaSql, ref(2), '203.0.113.2')
    expect((await row(2)).signed_in_at.toISOString()).toBe('2026-12-01T00:00:00.000Z')
  })
  it('a sign-out fills its own row, the latest one standing; one that comes first still makes the row; another account’s token cannot touch it', async () => {
    await insertSignOut(prismaSql, ref(1, B), '198.51.100.9')
    expect((await row(1)).signed_out_at).toBeNull()
    await insertSignOut(prismaSql, ref(1), '203.0.113.5')
    const first = await row(1); expect(first.oip).toBe('203.0.113.5')
    await insertSignOut(prismaSql, ref(1), '203.0.113.6'); expect((await row(1)).oip).toBe('203.0.113.6')
    await insertSignOut(prismaSql, ref(3), null); await insertSignIn(prismaSql, ref(3), '203.0.113.3')
    const r = await row(3); expect(r.signed_out_at).not.toBeNull(); expect(r.fip).toBeNull()
  })
  it('the export gives the person their own rows only', async () => {
    for (const [who, action] of [[A, 'user_signedup'], [A, 'login'], [A, 'token_refreshed'], [A, 'logout'], [B, 'login']]) await pool.query(`insert into auth.audit_log_entries (payload, created_at) values ($1, clock_timestamp())`, [JSON.stringify({ actor_id: who, action, actor_username: 'qa@example.invalid' })])
    const mine = await signInExportOf(A)
    expect(mine.sessions.map((r) => r.ip)).toContain('2001:db8::7'); expect(mine.sessions).toHaveLength(3)
    expect(mine.log!.map((r) => r.action)).toEqual(['user_signedup', 'login', 'logout'])
    const theirs = await signInExportOf(B); expect(theirs.sessions).toEqual([]); expect(theirs.log).toHaveLength(1)
  })
  it('⛔ retention counts from the END: a session first seen long ago and ended yesterday stays; an open one always stays; 401 days after the end it goes', async () => {
    for (const n of [4, 5, 6, 7]) await insertSignIn(prismaSql, ref(n), '203.0.113.4')
    await pool.query(`update sign_in_record set first_seen_at = now() - interval '900 days' where session_id in ($1,$2,$3,$4)`, [S(4), S(5), S(6), S(7)])
    await pool.query(`insert into auth.sessions (id, created_at) values ($1, now() - interval '900 days')`, [S(6)]) // still open
    await pool.query(`update sign_in_record set ended_seen_at = now() - interval '401 days' where session_id = $1`, [S(5)])
    // a sign-out that FAILED 401 days ago, and the session really ended since: kept 400 days from now, not from the failed note
    await pool.query(`update sign_in_record set signed_out_at = now() - interval '401 days' where session_id = $1`, [S(7)])
    // a sign-out that failed: noted 401 days ago, the session still there → not over, so it stays
    await pool.query(`update sign_in_record set signed_out_at = now() - interval '401 days' where session_id = $1`, [S(1)])
    expect(await sweepSignInRecords()).toBe(1)
    expect(await row(5)).toBeUndefined(); expect(await row(1)).toBeDefined()
    expect((await row(4)).ended_seen_at).not.toBeNull() // gone without a sign-out here: stamped today, kept 400 days from now
    expect((await row(6)).ended_seen_at).toBeNull(); expect((await row(1)).ended_seen_at).toBeNull(); expect((await row(7)).ended_seen_at).not.toBeNull()
    expect(await sweepSignInRecords()).toBe(0)
  })
  it('a table that is not there is recognised through Prisma’s own raw-query error', async () => {
    const e = await prismaSql.exec('DELETE FROM public.sign_in_record_not_there').catch((x: unknown) => x)
    expect(isMissingTable(e)).toBe(true)
  })
  it('the API roles have no right on the table', async () => {
    const r = await pool.query(`select relrowsecurity, coalesce(relacl::text,'') acl from pg_class where oid = 'public.sign_in_record'::regclass`)
    expect(r.rows[0].relrowsecurity).toBe(true); expect(r.rows[0].acl).not.toMatch(/anon|authenticated|service_role|[{,]=/)
  })
})

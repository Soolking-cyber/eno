// REAL-POSTGRES integration for the outcome export (task 08). Runs only with ENO_IT_DATABASE_URL pointing at a scratch DB whose
// NAME ends in `_it` (never the :5433 tunnel); otherwise skipped. Needs scripts/outcome-sessions-ddl.mjs applied to it.
//   U=postgresql://postgres@127.0.0.1:5544/eno_growth_it; DATABASE_URL=$U DIRECT_URL=$U ENO_IT_DATABASE_URL=$U bunx --bun vitest run src/lib/outcome-store.it.test.ts
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import pg from 'pg'
import { buildReachExport } from './outcome-export'
import { insertAction, insertSession, purgeExpiredOutcomeSessions, purgeProfileSessions, purgeSession, sessionStartedAt, type Sql } from './outcome-store'
import { weekStartFromKey } from './outcome-cohorts'

const URL_ = process.env.ENO_IT_DATABASE_URL
const nameOk = (() => { try { return !!URL_ && /_it$/.test(new URL(URL_).pathname.replace(/^\//, '')) && !URL_.includes(':5433') } catch { return false } })()
const run = nameOk ? describe : describe.skip

const DAY = 86400000
const HOUR = 3600000
const W1 = weekStartFromKey('2026-11-02') as number
const ts = (ms: number) => new Date(ms)

run('outcome store on real Postgres', () => {
  let pool: pg.Pool
  let sql: Sql
  const P = { seller: '00000000-0000-4000-8000-0000000000a1', b1: '00000000-0000-4000-8000-0000000000b1', b2: '00000000-0000-4000-8000-0000000000b2' }

  beforeAll(async () => {
    pool = new pg.Pool({ connectionString: URL_, max: 2 })
    const cur = (await pool.query('select current_database() as d')).rows[0].d as string
    if (!/_it$/.test(cur)) throw new Error(`refusing to write: database is ${cur}`)
    sql = { query: async (t, p) => (await pool.query(t, p as unknown[])).rows, exec: async (t, p) => (await pool.query(t, p as unknown[])).rowCount ?? 0 }
    await cleanup()
    const cat = (await pool.query('select id from "Category" limit 1')).rows[0]?.id as string
    for (const id of [P.seller, P.b1, P.b2]) await pool.query(`insert into "Profile"(id,"unsubscribeToken","updatedAt") values ($1,$2,now())`, [id, `tok-${id}`])
    await pool.query(`insert into "Seller"(id,name,"ownerId") values ('it-seller','IT seller',$1)`, [P.seller])
    const mkL = (id: string, at: number) => pool.query(
      `insert into "Listing"(id,title,description,price,location,city,images,"categoryId","sellerId",verified,status,"createdAt","updatedAt") values ($1,'t','d',1,'x','HCMC',ARRAY[]::text[],$2,'it-seller',true,'active',$3,now())`, [id, cat, ts(at)])
    await mkL('it-L1', W1 + 2 * DAY)
    await mkL('it-L2', W1 + 3 * DAY) // relist
    await pool.query(`insert into "Conversation"(id,"listingId","buyerProfileId","sellerId","sellerProfileId") values ('it-c1','it-L1',$1,'it-seller',$2),('it-c2','it-L1',$3,'it-seller',$2)`, [P.b1, P.seller, P.b2])
  })

  async function cleanup() {
    await pool.query(`delete from outcome_session where id like 'it%'`)
    await pool.query(`delete from "Message" where id like 'it-%'`)
    await pool.query(`delete from "Conversation" where id like 'it-%'`)
    await pool.query(`delete from "Listing" where id like 'it-%'`)
    await pool.query(`delete from "Seller" where id = 'it-seller'`)
    await pool.query(`delete from "Profile" where id in ('${P.seller}','${P.b1}','${P.b2}')`)
  }
  afterAll(async () => { if (pool) { await cleanup(); await pool.end() } })

  const sess = (id: string, channel: string, at: number) => pool.query(`insert into outcome_session(id,started_at,channel,family,lang,market) values ($1,$2,$3,'listing','en','national')`, [id, ts(at), channel])
  const act = (s: string, kind: string, l: string, at: number, conv: string | null, seller: string | null) =>
    pool.query(`insert into outcome_action(session_id,kind,listing_id,conversation_id,seller_id,initiated_at) values ($1,$2,$3,$4,$5,$6)`, [s, kind, l, conv, seller, ts(at)])
  const msg = (id: string, conv: string, from: string, at: number, body: string) =>
    pool.query(`insert into "Message"(id,"conversationId","senderProfileId",body,kind,"createdAt") values ($1,$2,$3,$4,'text',$5)`, [id, conv, from, body, ts(at)])

  it('retention and account withdrawal delete the right sessions (real SQL)', async () => {
    const old = Date.now() - 29 * 7 * DAY, recent = Date.now() - 27 * 7 * DAY
    await sess('it-ret-old-000000000001', 'unknown', old); await sess('it-ret-new-000000000001', 'unknown', recent)
    await pool.query(`insert into rental_journey_event(session_id,kind) values ('it-ret-old-000000000001','empty_result')`).catch(() => {})
    process.env.OUTCOME_SESSIONS = '1'
    try { await purgeExpiredOutcomeSessions(sql) } finally { delete process.env.OUTCOME_SESSIONS }
    const ids = (await pool.query(`select id from outcome_session where id like 'it-ret-%'`)).rows.map((r) => r.id)
    expect(ids).toEqual(['it-ret-new-000000000001'])
    // Account withdrawal: the buyer's thread session and the seller owner's listing session go; a stranger's stays.
    await sess('it-acct-buyer-0000000001', 'unknown', recent); await sess('it-acct-owner-0000000001', 'unknown', recent); await sess('it-acct-other-0000000001', 'unknown', recent)
    await act('it-acct-buyer-0000000001', 'contact', 'it-L1', recent, 'it-c1', null)
    await act('it-acct-owner-0000000001', 'listing', 'it-L1', recent, null, 'it-seller')
    await act('it-acct-other-0000000001', 'listing', 'it-L1', recent, null, 'someone-else')
    await purgeProfileSessions(sql, P.b1)
    expect((await pool.query(`select id from outcome_session where id like 'it-acct-%' order by id`)).rows.map((r) => r.id)).toEqual(['it-acct-other-0000000001', 'it-acct-owner-0000000001'])
    await purgeProfileSessions(sql, P.seller)
    expect((await pool.query(`select id from outcome_session where id like 'it-acct-%'`)).rows.map((r) => r.id)).toEqual(['it-acct-other-0000000001'])
  })

  it('account ERASURE, through a real Prisma transaction as account-erasure.ts runs it: the shop\'s own records and everyone\'s contacts with the shop go; a withdrawal leaves those contacts', async () => {
    const { db } = await import('./db')
    const recent = Date.now() - DAY
    const erase = (id: string, erasing: boolean) => db.$transaction(async (tx) => {
      const there = await tx.$queryRaw<{ outcomes: boolean }[]>`SELECT to_regclass('public.outcome_action') IS NOT NULL AS outcomes`
      expect(there[0].outcomes).toBe(true)
      await purgeProfileSessions({ query: (q, v = []) => tx.$queryRawUnsafe(q, ...v) as Promise<never[]>, exec: (q, v = []) => tx.$executeRawUnsafe(q, ...v) }, id, erasing)
    })
    const left = async () => (await pool.query(`select id from outcome_session where id like 'it-erase-%' order by id`)).rows.map((r) => r.id)
    await sess('it-erase-buyer1-00000001', 'unknown', recent); await sess('it-erase-buyer2-00000001', 'unknown', recent); await sess('it-erase-owner-000000001', 'unknown', recent); await sess('it-erase-other-000000001', 'unknown', recent)
    await act('it-erase-buyer1-00000001', 'contact', 'it-L1', recent, 'it-c1', null); await act('it-erase-buyer2-00000001', 'contact', 'it-L1', recent, 'it-c2', null)
    await act('it-erase-owner-000000001', 'listing', 'it-L1', recent, null, 'it-seller'); await act('it-erase-other-000000001', 'listing', 'it-L9', recent, null, 'someone-else')
    await erase(P.b1, true)
    expect(await left()).toEqual(['it-erase-buyer2-00000001', 'it-erase-other-000000001', 'it-erase-owner-000000001'])
    await erase(P.seller, false) // Analytics switched off: only the shop's own listing record
    expect(await left()).toEqual(['it-erase-buyer2-00000001', 'it-erase-other-000000001'])
    await erase(P.seller, true)
    expect(await left()).toEqual(['it-erase-other-000000001'])
  })

  it('store helpers: dedupe on retry, started-at lookup, purge cascades', async () => {
    expect(await insertSession(sql, { id: 'it-helper-0000000001', channel: 'unknown', family: 'home', lang: 'en', market: 'national' })).toBe(true)
    expect(await insertSession(sql, { id: 'it-helper-0000000001', channel: 'unknown', family: 'home', lang: 'en', market: 'national' })).toBe(false)
    expect(await sessionStartedAt(sql, 'it-helper-0000000001')).toBeGreaterThan(0)
    await insertAction(sql, { sessionId: 'it-helper-0000000001', kind: 'listing', listingId: 'it-L1', sellerId: 'it-seller' })
    await insertAction(sql, { sessionId: 'it-helper-0000000001', kind: 'listing', listingId: 'it-L1', sellerId: 'it-seller' }) // duplicate
    expect((await pool.query(`select count(*)::int n from outcome_action where session_id='it-helper-0000000001'`)).rows[0].n).toBe(1)
    await purgeSession(sql, 'it-helper-0000000001')
    expect((await pool.query(`select count(*)::int n from outcome_action where session_id='it-helper-0000000001'`)).rows[0].n).toBe(0)
    expect(await sessionStartedAt(sql, 'it-helper-0000000001')).toBeNull()
  })

  it('end to end: dedupe, relisting, late reply to original week, revoked consent, suppression', async () => {
    // 12 google sessions, 6 bing, 1 ai (+ a session that later revokes)
    for (let i = 1; i <= 12; i++) await sess(`it-g${String(i).padStart(2, '0')}-0000000000`, 'google_organic', W1 + HOUR * i)
    for (let i = 1; i <= 6; i++) await sess(`it-b${i}-000000000000`, 'bing_organic', W1 + HOUR * i)
    await sess('it-a1-000000000000', 'ai_referral', W1 + HOUR)
    await sess('it-rev-00000000000', 'google_organic', W1 + HOUR)
    const g = (i: number) => `it-g${String(i).padStart(2, '0')}-0000000000`
    // listing claims: L1 (first), duplicate row via another session, L2 relisting
    await act(g(1), 'listing', 'it-L1', W1 + 2 * HOUR, null, 'it-seller')
    await act(g(2), 'listing', 'it-L1', W1 + 3 * HOUR, null, 'it-seller')
    await act(g(3), 'listing', 'it-L2', W1 + 4 * HOUR, null, 'it-seller')
    // two buyers contact on the last evening of the week (sessions started then), one replies after the week closed
    const late = W1 + 6 * DAY + 22 * HOUR
    await sess(g(13), 'google_organic', late)
    await sess(g(14), 'google_organic', late)
    await act(g(13), 'contact', 'it-L1', late + HOUR, 'it-c1', null)
    await act(g(14), 'contact', 'it-L1', late + HOUR, 'it-c2', null)
    await msg('it-m1', 'it-c1', P.b1, late + HOUR, 'Is this still available?')
    await msg('it-m2', 'it-c2', P.b2, late + HOUR, 'Hello, can I see it?')
    // revoked consent: actions then purge
    await act('it-rev-00000000000', 'contact', 'it-L1', W1 + 2 * HOUR, 'it-c2', null)
    await purgeSession(sql, 'it-rev-00000000000')

    const base = { from: '2026-11-02', to: '2026-11-02', minCell: 5, limit: null, cursor: null }
    const before = await buildReachExport(sql, { ...base, now: late + 2 * HOUR })
    expect(before.ok).toBe(true)
    if (!before.ok) return
    const gRow = before.body.rows.find((r) => r.channel === 'google_organic') as never as Record<string, number>
    expect(gRow.eligibleSessions).toBe(14) // 12 + 2 late; revoked one is gone
    expect(gRow.firstValidListings).toBe(1) // dedupe + relisting
    expect(gRow.pendingConversations).toBe(2)
    expect(gRow.qualifiedConversations).toBe(0)
    expect(gRow.sessionsWithAction).toBe(3) // g1 (first listing) + g13 + g14; g2 duplicate and g3 relist add nothing
    expect(before.body.weeks[0].status).toBe('maturing')

    // seller replies 2 days later, in the NEXT week: credited to the ORIGINAL week
    await msg('it-m3', 'it-c1', P.seller, late + 2 * DAY, 'Yes it is available, come tomorrow.')
    const after = await buildReachExport(sql, { ...base, now: late + 3 * DAY })
    if (!after.ok) throw new Error('export failed')
    const g2 = after.body.rows.find((r) => r.channel === 'google_organic') as never as Record<string, number>
    expect(g2.week ?? after.body.rows[0].week).toBe('2026-11-02')
    expect(g2.qualifiedConversations).toBe(1)
    expect(g2.pendingConversations).toBe(1)
    expect(after.body.snapshot).not.toBe(before.body.snapshot)

    // small-cell suppression with complementary folding: k=5 -> bing(6) published, ai(1) folded with the smallest published (bing)
    const k5 = after.body.rows.map((r) => r.channel)
    expect(k5).toContain('google_organic')
    expect(k5).toContain('other')
    expect(k5).not.toContain('ai_referral')
    expect(k5).not.toContain('bing_organic') // complementary: the lone small cell cannot be recovered by subtraction
    const other = after.body.rows.find((r) => r.channel === 'other') as never as Record<string, number>
    expect(other.eligibleSessions).toBe(7)
    // k=20: nothing publishable on its own -> everything merged into other
    const k20 = await buildReachExport(sql, { ...base, minCell: 20, now: late + 3 * DAY })
    if (!k20.ok) throw new Error('export failed')
    expect(k20.body.rows.every((r) => r.channel === 'other')).toBe(true)
    expect(JSON.stringify(k20.body)).not.toMatch(/it-seller|it-c1|it-L1|0000000000|00000000-0000/) // no ids leak
  })
})

// REAL-POSTGRES integration for the rental journey (task 18). Runs only with ENO_IT_DATABASE_URL pointing at a scratch DB whose NAME ends
// in `_it` (never the :5433 tunnel); otherwise skipped. Needs the QA synthetic rentals (work/eno-scratch/synthetic.sql: ids qa-rj-*),
// scripts/outcome-sessions-ddl.mjs and scripts/rental-journey-ddl.mjs applied.
//   ENO_IT_DATABASE_URL=postgresql://postgres@127.0.0.1:5544/eno_growth_it bunx --bun vitest run src/lib/rental-journey.it.test.ts
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import pg from 'pg'
import type { Sql } from './outcome-store'

const URL_ = process.env.ENO_IT_DATABASE_URL
const nameOk = (() => { try { return !!URL_ && /_it$/.test(new URL(URL_).pathname.replace(/^\//, '')) && !URL_.includes(':5433') } catch { return false } })()
const run = nameOk ? describe : describe.skip

const H = 3_600_000
const P = { seller: '00000000-0000-4000-8000-0000000018a1', b1: '00000000-0000-4000-8000-0000000018b1', b2: '00000000-0000-4000-8000-0000000018b2' }

run('rental journey on real Postgres', () => {
  let pool: pg.Pool
  let sql: Sql
  let probeStock: typeof import('./rental-journey-stock').probeStock
  let rentalJourneyReport: typeof import('./rental-journey-metrics').rentalJourneyReport

  beforeAll(async () => {
    process.env.DATABASE_URL = URL_
    process.env.ENO_DB_POOL_MAX = '2'
    pool = new pg.Pool({ connectionString: URL_, max: 2 })
    const cur = (await pool.query('select current_database() as d')).rows[0].d as string
    if (!/_it$/.test(cur)) throw new Error(`refusing to run: database is ${cur}`)
    const n = (await pool.query(`select count(*)::int n from "Listing" where id like 'qa-rj-%'`)).rows[0].n as number
    if (n < 20) throw new Error('seed the QA synthetic rentals first (work/eno-scratch/synthetic.sql)')
    sql = { query: async (t, p) => (await pool.query(t, p as unknown[])).rows, exec: async (t, p) => (await pool.query(t, p as unknown[])).rowCount ?? 0 }
    ;({ probeStock } = await import('./rental-journey-stock'))
    ;({ rentalJourneyReport } = await import('./rental-journey-metrics'))
    await cleanup()
  })
  async function cleanup() {
    await pool.query(`delete from outcome_session where id like 'itj%'`)
    await pool.query(`delete from "DealConfirmation" where id like 'itj-%'`)
    await pool.query(`delete from "Message" where id like 'itj-%'`)
    await pool.query(`delete from "Conversation" where id like 'itj-%'`)
    await pool.query(`delete from "Profile" where id in ('${P.seller}','${P.b1}','${P.b2}')`)
  }
  afterAll(async () => { if (pool) { await cleanup(); await pool.end() } })

  describe('what is listed now', () => {
    it('one match: only fresh, active homes inside the budget are counted', async () => {
      // D1 1BR within 9.5M: only qa-rj-d1-1br-1 (9.3M). The 9.1M imported row is past its window and the 9.2M one is sold: neither counts.
      const p = await probeStock({ district: 'd1', kind: 'br1', budget: 9_500_000 }, null)
      expect(p.exact).toBe(1)
    })
    it('stale availability: an active imported row past its source window is not a match', async () => {
      const p = await probeStock({ district: 'd1', kind: 'br1', budget: 9_150_000 }, null)
      expect(p.exact).toBe(0)
    })
    it('no match: nearby districts and the budget hint are offered, nothing is silently widened', async () => {
      const p = await probeStock({ district: 'd3', kind: 'br1', budget: 12_000_000 }, null)
      expect(p.exact).toBe(0)
      expect(p.nearby.find((x) => x.slug === 'd1')?.n).toBeGreaterThanOrEqual(8)
      expect(p.nearby.some((x) => x.slug === 'd3')).toBe(false)
      const dear = await probeStock({ district: 'd3', kind: 'br2', budget: 15_000_000 }, null)
      expect(dear.exact).toBe(0)
      expect(dear.cheapest).toBeGreaterThanOrEqual(20_000_000) // the hint: what the cheapest matching home asks
    })
    it('unknown bedroom count: apartments that state none are never counted as a bedroom match, but are reported', async () => {
      const p = await probeStock({ district: 'd1', kind: 'br2', budget: 12_000_000 }, null)
      expect(p.exact).toBe(0)
      expect(p.unknownBedrooms).toBeGreaterThanOrEqual(3) // qa-rj-d1-nobr-1,2 + the QA studio without a count
    })
    it('unknown bedroom count: a listing whose attributes are NULL (not "{}") is counted too (NOT (NULL LIKE ..) is NULL in SQL)', async () => {
      const before = (await probeStock({ district: 'd1', kind: 'br2', budget: 12_000_000 }, null)).unknownBedrooms
      await pool.query(`insert into "Listing" (id,title,description,price,"priceUnit",location,district,city,images,"categoryId","subcategorySlug","listingType","sellerId",verified,status,"searchText",attributes,"areaM2","createdAt","postedAt","updatedAt")
        select 'itj-null-attrs','QA null attributes flat D1','QA synthetic: attributes column is NULL. Not real.',11500000,'VND/month','District 1, Ho Chi Minh City','District 1','Ho Chi Minh City','["/icons/ui/rest/camera.svg"]',(select id from "Category" where slug='rentals'),'apartment-rental','rent','ci-fixture-store',true,'active','qa null attributes flat d1 district 1, ho chi minh city',NULL,40,now()-interval '1 day',now()-interval '1 day',now()
        on conflict (id) do update set attributes = NULL, status = 'active'`)
      try {
        const after = (await probeStock({ district: 'd1', kind: 'br2', budget: 12_000_000 }, null)).unknownBedrooms
        expect(after).toBe(before + 1)
      } finally { await pool.query(`delete from "Listing" where id = 'itj-null-attrs'`) }
    })
    it('wrong district: an unknown slug counts nothing instead of the whole city', async () => {
      const p = await probeStock({ district: 'atlantis', kind: 'br1', budget: 50_000_000 }, null)
      expect(p.exact).toBe(0)
    })
  })

  describe('measurement from records that exist', () => {
    it('qualified, response time, booking, unavailable, duplicate contact (two sessions, one thread) and empty results', async () => {
      const now = Date.now()
      for (const id of [P.seller, P.b1, P.b2]) await pool.query(`insert into "Profile"(id,"unsubscribeToken","updatedAt") values ($1,$2,now())`, [id, `tok-${id}`])
      await pool.query(`insert into "Conversation"(id,"listingId","buyerProfileId","sellerId","sellerProfileId","createdAt") values
        ('itj-c1','qa-rj-d1-1br-1',$1,'ci-fixture-store',$3,$4), ('itj-c2','qa-rj-sold-1',$2,'ci-fixture-store',$3,$4)`, [P.b1, P.b2, P.seller, new Date(now - 2 * 24 * H)])
      const m = (id: string, c: string, from: string, at: number, body: string) => pool.query(`insert into "Message"(id,"conversationId","senderProfileId",body,kind,"createdAt") values ($1,$2,$3,$4,'text',$5)`, [id, c, from, body, new Date(at)])
      const t0 = now - 2 * 24 * H
      await m('itj-m1', 'itj-c1', P.b1, t0, 'Is it still available?')
      await m('itj-m2', 'itj-c1', P.seller, t0 + 3 * H, 'Yes, it is still available. Come on Saturday.')
      await m('itj-m3', 'itj-c2', P.b2, t0, 'Hello, can I see it?')
      await pool.query(`insert into "DealConfirmation"(id,"conversationId","listingId","sellerId","sellerProfileId","buyerProfileId",kind,"confirmedAt","confirmCount","updatedAt") values ('itj-d1','itj-c1','qa-rj-d1-1br-1','ci-fixture-store',$1,$2,'rental',$3,1,now())`, [P.seller, P.b1, new Date(t0 + 20 * H)])
      for (const s of ['itj-s1-0000000000000', 'itj-s2-0000000000000']) {
        await pool.query(`insert into outcome_session(id,started_at,channel,family,lang,market) values ($1,$2,'google_organic','rent','en','hcmc')`, [s, new Date(t0 - H)])
        await pool.query(`insert into outcome_action(session_id,kind,listing_id,conversation_id,initiated_at) values ($1,'contact','qa-rj-d1-1br-1','itj-c1',$2)`, [s, new Date(t0)])
      }
      await pool.query(`insert into rental_journey_event(session_id,kind,district,band,at) values ('itj-s1-0000000000000','empty_result','d1','br1',$1)`, [new Date(t0)])

      const r = await rentalJourneyReport(sql, { from: now - 10 * 24 * H, toExclusive: now + H, now, floor: 1 })
      const d1 = r.cells.find((c) => c.district === 'd1' && c.kind === 'br1')!
      // both threads are D1 1BR homes: c1 qualified (3 h, booked, 2 sessions = 1 duplicate), c2 on a sold home still pending = an unavailable offer
      expect(d1).toMatchObject({ contacts: 2, qualified: 1, pending: 1, answered: 1, medianResponseHours: 3, confirmedBookings: 1, duplicateContacts: 1, unavailableOffers: 1, emptyResults: 1 })
      expect(r.viewings.recorded).toBe(false)
      expect(JSON.stringify(r)).not.toMatch(/itj-|00000000-0000|Is it still|Saturday/)
    })
    it('consent withdrawn: the session and its journey events are deleted', async () => {
      await pool.query(`delete from outcome_session where id = 'itj-s1-0000000000000'`)
      const left = (await pool.query(`select count(*)::int n from rental_journey_event where session_id = 'itj-s1-0000000000000'`)).rows[0].n
      expect(left).toBe(0)
    })
  })
})

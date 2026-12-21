import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'

/**
 * page_visits on a REAL Postgres, through the app's own database client: the unit tests fake it, and the flush's statement only proves itself here.
 *
 *   createdb eno_pv_it && DIRECT_URL=postgresql:///eno_pv_it bun scripts/page-visits-ddl.mjs   # NOLOGIN anon/authenticated/service_role first
 *   PV_IT_DATABASE_URL=postgresql://…/eno_pv_it bunx --bun vitest run src/lib/page-visits/store.it.test.ts
 *
 * ⛔ Guarded by the database's name (src/lib/rum/store.it.test.ts says why): skipped unless the URL names a `*_it` database.
 */
const URL_IT = process.env.PV_IT_DATABASE_URL || ''
const enabled = /\/[a-z0-9_]+_it(\?|$)/.test(URL_IT)

vi.mock('server-only', () => ({}))
const logged = vi.hoisted(() => [] as string[])
vi.mock('@/lib/log', () => ({ logError: (e: unknown) => { logged.push(String((e as Error)?.message ?? e)) } }))

describe.skipIf(!enabled)('page_visits: the real statements on a scratch *_it database', () => {
  let db: typeof import('@/lib/db').db
  let store: typeof import('./store')
  const UA = 'Mozilla/5.0 (iPhone) AppleWebKit Safari/604'
  beforeAll(async () => {
    process.env.DATABASE_URL = URL_IT
    ;({ db } = await import('@/lib/db'))
    const [{ name }] = await db.$queryRaw<Array<{ name: string }>>`select current_database() as name`
    if (!name.endsWith('_it')) throw new Error(`refusing to write to ${name}`)
    store = await import('./store')
    await db.$executeRaw`delete from page_visits`
  })
  afterAll(async () => { await db?.$disconnect() })

  it('adds, reads back, and clears made-up pages only once the table is full', async () => {
    store.recordVisit('/a', '1.1.1.1', UA)
    store.recordVisit('/a', '2.2.2.2', UA)
    store.recordVisit('/b', '1.1.1.1', UA)
    expect(await store.flushVisits()).toBe(2)
    store.recordVisit('/a', '3.3.3.3', UA)
    expect(await store.visitsTo('/a')).toBe(3)
    expect(await store.flushVisits()).toBe(1)
    expect(await store.visitsTo('/a')).toBe(3)

    // Full: the planner's row count says so (what the flush reads), as if 200,000 made-up pages had come.
    await db.$executeRaw`insert into page_visits (page, n, first_day, last_day) values ('/old-once', 1, current_date - 9, current_date - 9), ('/forgotten', 50, current_date - 500, current_date - 401)`
    await db.$executeRaw`update pg_class set reltuples = 200000 where oid = 'public.page_visits'::regclass`
    store.recordVisit('/a', '4.4.4.4', UA)
    store.recordVisit('/new', '4.4.4.4', UA)
    expect(await store.flushVisits(), 'the known page counts, the new one gets no row').toBe(1)
    const left = await db.$queryRaw<Array<{ page: string; n: bigint }>>`select page, n from page_visits order by page`
    expect(left.map((r) => [r.page, Number(r.n)]), 'what was opened today stays').toEqual([['/a', 4], ['/b', 1]])
    expect(logged).toEqual(['page_visits is full: 1 new pages got no row'])
    await db.$executeRaw`insert into page_visits (page, n, first_day, last_day) values ('/forgotten', 50, current_date - 500, current_date - 401), ('/kept', 1, current_date - 500, current_date - 390)`
    await db.$executeRaw`update pg_class set reltuples = 4 where oid = 'public.page_visits'::regclass`
    store.recordVisit('/c', '4.4.4.4', UA)
    expect(await store.flushVisits(Date.now() + 25 * 3_600_000)).toBe(1)
    expect((await db.$queryRaw<Array<{ page: string }>>`select page from page_visits order by page`).map((r) => r.page)).toEqual(['/a', '/b', '/c', '/kept'])
  })
})

import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { COFFEE_ROWS } from '@/lib/coffee-sync'

/**
 * /api/cron/coffee-prices — the sheet decides, the app's edit path writes, and a sheet that did not load changes nothing.
 * The rules themselves are in src/lib/coffee-sync.test.ts; this holds the route's contract with the fetch and the DB mocked.
 */

const [S18] = Object.entries(COFFEE_ROWS)[0]

const h = vi.hoisted(() => ({
  sheet: null as unknown,
  status: 200,
  updates: [] as { id: string; body: Record<string, unknown> }[],
  where: null as unknown,
  lots: [] as { id: string; price: number; status: string }[],
  throwFor: null as string | null,
}))

vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      findMany: vi.fn(async (args: { where: unknown }) => {
        h.where = args.where
        return h.lots
      }),
    },
  },
}))
vi.mock('@/lib/core/listings', () => ({
  updateListingCore: vi.fn(async (id: string, body: Record<string, unknown>) => {
    if (id === h.throwFor) throw new Error('db timeout')
    h.updates.push({ id, body })
    return { ok: true }
  }),
}))
vi.mock('@/lib/log', () => ({ logError: vi.fn() }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))

const { GET } = await import('./route')

const prevSecret = process.env.CRON_SECRET
afterAll(() => {
  if (prevSecret === undefined) delete process.env.CRON_SECRET
  else process.env.CRON_SECRET = prevSecret
  vi.unstubAllGlobals()
})

/** Every pinned row at one sheet price (the real sheet has all sixteen; a missing one is an alert, tested in coffee-sync.test.ts). */
const ROW_IDS = Object.values(COFFEE_ROWS)
const sheetWith = (price: string) => ({
  result: { reducerResults: { collection_group_results: { blockIds: ROW_IDS } } },
  recordMap: { block: Object.fromEntries(ROW_IDS.map((id) => [id, { value: { value: { properties: { title: [[`row ${id}`]], 'M}Bk': [[price]] } } } }])) },
})
const call = (q = '') => GET(new Request(`https://eno.vn/api/cron/coffee-prices${q}`, { headers: { authorization: 'Bearer sekret' } }) as never)

beforeEach(() => {
  process.env.CRON_SECRET = 'sekret'
  h.sheet = sheetWith('81000')
  h.status = 200
  h.updates = []
  h.lots = Object.keys(COFFEE_ROWS).map((id) => ({ id, price: 114_000, status: 'active' }))
  h.throwFor = null
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(h.sheet), { status: h.status })))
})

describe('the daily coffee price sync', () => {
  it('reprices through updateListingCore (the edit path that records the price history), +10%, rounded', async () => {
    const res = await call()
    expect(res.status).toBe(200)
    expect(h.updates).toHaveLength(16)
    expect(h.updates.find((u) => u.id === S18)).toEqual({ id: S18, body: { price: 89_000 } })
    expect((await res.json()).updated.find((u: { listingId: string }) => u.listingId === S18)).toEqual({ listingId: S18, ok: true, from: 114_000, to: 89_000 })
  })

  it('reads only eno Trading’s pinned lots', async () => {
    await call()
    expect(h.where).toMatchObject({ id: { in: Object.keys(COFFEE_ROWS) }, sellerId: expect.any(String), priceUnit: 'VND/kg' })
  })

  it('?dry=1 answers the plan and writes nothing', async () => {
    const res = await call('?dry=1')
    expect((await res.json()).plan.find((p: { listingId: string }) => p.listingId === S18)).toMatchObject({ action: 'update', to: 89_000 })
    expect(h.updates).toEqual([])
  })

  it('⛔ a sheet that failed to load or does not parse changes nothing (502)', async () => {
    h.status = 500
    expect((await call()).status).toBe(502)
    h.status = 200
    h.sheet = { isNotionError: true }
    expect((await call()).status).toBe(502)
    expect(h.updates).toEqual([])
  })

  it('⛔ a skip a person should see fails the run (500), so the timer unit shows it', async () => {
    h.sheet = sheetWith('8100') // a mistyped price: a 90% drop is refused as implausible
    const res = await call()
    expect(res.status).toBe(500)
    expect((await res.json()).skipped.find((p: { listingId: string }) => p.listingId === S18)).toMatchObject({ reason: 'implausible-move' })
    expect(h.updates).toEqual([])
  })

  it('a hidden or sold lot is skipped quietly, never repriced', async () => {
    h.lots = h.lots.map((l) => (l.id === S18 ? { ...l, status: 'hidden' } : l))
    const res = await call()
    expect(res.status).toBe(200)
    expect(h.updates.map((u) => u.id)).not.toContain(S18)
    expect((await res.json()).skipped).toContainEqual({ listingId: S18, action: 'skip', reason: 'not-live' })
  })

  it('one lot that throws is recorded and the rest still move (500 so the unit shows it)', async () => {
    h.throwFor = S18
    const res = await call()
    expect(res.status).toBe(500)
    expect(h.updates).toHaveLength(15)
    expect((await res.json()).updated).toContainEqual({ listingId: S18, ok: false, error: 'internal_error' })
  })

  it('refuses without the cron secret', async () => {
    const res = await GET(new Request('https://eno.vn/api/cron/coffee-prices') as never)
    expect(res.status).toBe(401)
    expect(h.updates).toEqual([])
  })
})

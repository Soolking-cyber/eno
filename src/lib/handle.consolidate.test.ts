import { beforeEach, describe, expect, it, vi } from 'vitest'

// consolidateSellerHandle: the personal name goes only once the shop holds one (the database mocked).
type Row = { handle: string; profileId: string | null; sellerId: string | null }
const h = vi.hoisted(() => ({ rows: [] as Row[], createFails: false }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('./db', () => {
  const find = (w: Partial<Row>) => h.rows.find((r) => Object.entries(w).every(([k, v]) => r[k as keyof Row] === v)) ?? null
  const db = {
    handle: {
      findUnique: async ({ where }: { where: Partial<Row> }) => find(where),
      delete: async ({ where }: { where: Partial<Row> }) => { h.rows = h.rows.filter((r) => r !== find(where)) },
      create: async ({ data }: { data: Partial<Row> }) => {
        if (h.createFails) throw new Error('connection lost')
        h.rows.push({ profileId: null, sellerId: null, ...data } as Row)
      },
    },
    $queryRaw: async () => [],
    $executeRaw: async () => 0,
    $transaction: async (fn: (tx: unknown) => Promise<unknown>) => fn(db),
  }
  return { db }
})

const { consolidateSellerHandle } = await import('./handle')

beforeEach(() => {
  h.rows = [{ handle: 'alex_doe', profileId: 'p1', sellerId: null }]
  h.createFails = false
  vi.spyOn(console, 'error').mockImplementation(() => {})
})

describe('consolidateSellerHandle', () => {
  it('the shop gets its name and the personal one is freed', async () => {
    await consolidateSellerHandle('s1', 'Bike Shop', 'p1')
    expect(h.rows).toEqual([{ handle: 'bike-shop', profileId: null, sellerId: 's1' }])
  })
  it('a claim that fails leaves the account its personal name', async () => {
    h.createFails = true
    await consolidateSellerHandle('s1', 'Bike Shop', 'p1')
    expect(h.rows).toEqual([{ handle: 'alex_doe', profileId: 'p1', sellerId: null }])
  })
})

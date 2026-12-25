import { beforeEach, describe, expect, it, vi } from 'vitest'

// sweepStale with the database mocked: what one failing call does to the others (the SQL itself: session.pg.test.ts).
const h = vi.hoisted(() => ({ ids: [] as string[], broken: new Set<string>(), logged: 0 }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logError: () => { h.logged++ } }))
vi.mock('./events', () => ({ boxEvent: () => ({}), broadcast: async () => {}, callTopic: () => 't', ringTopic: () => 'r' }))
vi.mock('@/lib/db', () => {
  const tx = {
    $queryRaw: async (_sql: TemplateStringsArray, ...values: unknown[]) => {
      const id = values.find((v) => h.ids.includes(v as string)) as string
      if (h.broken.has(id)) throw new Error(`deadlock on ${id}`)
      return [{ id, state: 'connected', conversation_id: 'c', callee_id: null, accepted_at: null }]
    },
    $executeRaw: async () => 1,
  }
  return {
    db: {
      $queryRaw: async () => h.ids.map((id) => ({ id, state: 'connected', capped: false, unconnected: false })),
      $transaction: async (fn: (t: typeof tx) => Promise<unknown>) => fn(tx),
    },
  }
})

const { sweepStale } = await import('./session')

beforeEach(() => { h.ids = ['a', 'b', 'c']; h.broken = new Set(); h.logged = 0 })

describe('sweepStale — one call that fails to end', () => {
  it('returns every other ended call, so each gets its clean-up', async () => {
    h.broken = new Set(['b'])
    expect((await sweepStale()).map((x) => [x.row.id, x.reason])).toEqual([['a', 'lost'], ['c', 'lost']])
    expect(h.logged).toBe(1)
  })
  it('still throws when no call ended', async () => {
    h.broken = new Set(['a', 'b', 'c'])
    await expect(sweepStale()).rejects.toThrow('deadlock on a')
  })
})

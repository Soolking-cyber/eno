import { beforeEach, describe, expect, it, vi } from 'vitest'

// A lift or an expiry ends an action in ONE transaction: its listings back, the row closed, the profile in good standing.
// The fake database rolls back like the real one, so a failure half-way must leave everything as it was — and repeatable.
type Row = Record<string, any>
const h = vi.hoisted(() => ({ profiles: {} as Record<string, string>, actions: [] as Row[], live: [] as string[], anchorsFreed: 0, releaseFails: false, failFor: null as string | null, onTx: null as null | (() => void) }))

vi.mock('./compliance/seller-publish-gate', () => ({ partitionByIdentityGate: async (ids: string[]) => (h.releaseFails ? { allowed: [], held: ids } : { allowed: ids, held: [] }), settleHolds: async () => { if (h.releaseFails) throw new Error('connection lost'); return 0 } }))
vi.mock('./edition-scope', () => ({ deskSellerIds: async () => [] }))
vi.mock('./core/licence-check', () => ({ licenceBlockedIds: async () => new Set<string>() }))
vi.mock('./listing-photo-hooks', () => ({ photoPassSoon: () => {} }))
vi.mock('./push', () => ({ sendPushToProfile: async () => 0 }))
vi.mock('next/server', () => ({ after: () => {} }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: () => {} }))
vi.mock('./db', () => {
  const db: Row = {
    enforcementAction: {
      findUnique: async (a: Row) => ({ ...h.actions.find((r) => r.id === a.where.id)! }),
      findMany: async () => h.actions.filter((r) => r.status === 'active').map((r) => ({ ...r })),
      update: async (a: Row) => { Object.assign(h.actions.find((r) => r.id === a.where.id)!, a.data); return {} },
      updateMany: async (a: Row) => {
        const w = a.where
        const hit = h.actions.filter((r) => (!w.id || (w.id.in ? w.id.in.includes(r.id) : r.id === w.id)) && (!w.status || r.status === w.status) && (!('pulledListingIds' in w) || r.pulledListingIds === w.pulledListingIds))
        for (const r of hit) Object.assign(r, a.data)
        return { count: hit.length }
      },
    },
    listing: {
      updateMany: async (a: Row) => {
        const ids: string[] = a.where.id.in
        if (h.failFor && ids.includes(h.failFor)) throw new Error('connection lost')
        h.live.push(...ids)
        return { count: ids.length }
      },
      updateManyAndReturn: async (a: Row) => a.where.id.in.map((id: string) => ({ id })),
      findMany: async () => [],
    },
    profile: { updateMany: async (a: Row) => { h.profiles[a.where.id] = a.data.enforcementState; return { count: 1 } } },
    seller: { findMany: async () => [] },
    bannedIdentity: { deleteMany: async () => { h.anchorsFreed += 1; return { count: 1 } } },
  }
  db.$transaction = async (fn: (tx: Row) => unknown) => {
    h.onTx?.()
    const before = structuredClone({ profiles: h.profiles, actions: h.actions, live: h.live })
    try { return await fn(db) } catch (e) { Object.assign(h, before); throw e }
  }
  return { db }
})

const { liftAction, expireEnforcement } = await import('./enforcement')
const act = (id: string, listing: string) => ({ id, profileId: `p-${id}`, state: 'held', reason: 'admin_manual', status: 'active', pulledListingIds: JSON.stringify([listing]), appealedAt: null, appealOutcome: null })
const status = (id: string) => h.actions.find((a) => a.id === id)!.status

beforeEach(() => {
  h.actions = [act('a1', 'l1'), act('a2', 'l2')]
  h.profiles = { 'p-a1': 'held', 'p-a2': 'held' }
  h.live = []
  h.anchorsFreed = 0
  h.releaseFails = false
  h.failFor = null
  h.onTx = null
  vi.spyOn(console, 'error').mockImplementation(() => {})
})

describe('ending an action', () => {
  it('⛔ a lift whose restore fails leaves the action active, and the same lift works the second time', async () => {
    h.failFor = 'l1'
    await expect(liftAction('a1', { to: 'lifted', by: 'mod@eno.vn' })).rejects.toThrow('connection lost') // never "not active"
    expect([status('a1'), h.profiles['p-a1'], h.live]).toEqual(['active', 'held', []])
    h.failFor = null
    expect(await liftAction('a1', { to: 'lifted', by: 'mod@eno.vn' })).toBe(true)
    expect([status('a1'), h.profiles['p-a1'], h.live]).toEqual(['lifted', 'good_standing', ['l1']])
  })

  it('⛔ an expiry whose restore fails stays due for the next run; the others still expire', async () => {
    h.failFor = 'l1'
    expect(await expireEnforcement()).toBe(1)
    expect([status('a1'), h.profiles['p-a1']]).toEqual(['active', 'held'])
    expect([status('a2'), h.profiles['p-a2'], h.live]).toEqual(['expired', 'good_standing', ['l2']])
    h.failFor = null
    expect(await expireEnforcement()).toBe(1)
    expect(h.live).toEqual(['l2', 'l1'])
  })

  it('⛔ a listing a moderator took out of the restore list after the read is not restored', async () => {
    const a1 = h.actions[0]
    a1.pulledListingIds = JSON.stringify(['l1', 'reported'])
    h.onTx = () => { h.onTx = null; a1.pulledListingIds = JSON.stringify(['l1']) }
    expect(await liftAction('a1', { to: 'lifted', by: 'mod@eno.vn' })).toBe(true)
    expect([status('a1'), h.live]).toEqual(['lifted', ['l1']])
  })

  it('…a list that never settles is an error, and an action somebody else ended is "not active"', async () => {
    let n = 0
    h.onTx = () => { h.actions[0].pulledListingIds = JSON.stringify([`x${n++}`]) }
    await expect(liftAction('a1', { to: 'lifted', by: 'mod@eno.vn' })).rejects.toThrow('kept changing')
    expect([status('a1'), h.live]).toEqual(['active', []])
    h.onTx = () => { h.actions[1].status = 'lifted' }
    expect(await liftAction('a2', { to: 'lifted', by: 'mod@eno.vn' })).toBe(false)
    expect(h.live).toEqual([])
  })

  it('a failure AFTER the commit is not reported as "not closed": the ban anchors are still freed', async () => {
    h.actions[0].state = 'suspended'
    h.releaseFails = true
    const held: number[] = []
    expect(await liftAction('a1', { to: 'lifted', by: 'mod@eno.vn', onHeld: (n) => held.push(n) })).toBe(true)
    expect([status('a1'), h.anchorsFreed, held]).toEqual(['lifted', 1, [1]])
  })
})

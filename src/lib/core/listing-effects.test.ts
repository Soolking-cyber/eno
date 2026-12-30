import { beforeEach, expect, it, vi } from 'vitest'

const { h, say } = vi.hoisted(() => {
  const h = { notes: new Map<number, unknown>(), said: [] as unknown[][], afters: [] as Array<() => unknown>, status: 'sold', broken: '', away: false, table: true, busy: false, letGo: () => {}, told: new Set<number>(), fresh: new Set<number>() }
  return { h, say: (what: string) => async (...args: unknown[]) => { h.said.push([what, ...args]) } }
})
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('@/lib/ratelimit', () => ({ kv: {
  set: async (_: string, __: unknown, o: { nx?: boolean }) => { if (o.nx && h.busy) return null; h.busy = true; return 'OK' },
  del: async () => { h.busy = false; h.letGo() },
} }))
// The statements themselves are Postgres's to judge; this one knows them by a word of theirs.
vi.mock('@/lib/db', () => ({ db: {
  $queryRaw: async (sql: TemplateStringsArray, ...args: unknown[]) => {
    const said = sql.join('?')
    const rows = [...h.notes].map(([id, note]) => ({ id, note, listing: (note as { id: string }).id, fresh: h.fresh.has(id), told: h.told.has(id) }))
    if (said.includes('to_regclass')) return [{ yes: h.table }]
    if (said.includes('NOT fresh')) return rows.filter((n) => !n.fresh && n.id > (args[0] as number)).slice(0, 500)
    if (said.includes('WHERE (fresh OR')) return rows.filter((n) => n.fresh && (args[0] || !n.told) && !(args[1] as number[]).includes(n.id)).slice(0, 500)
    if (said.includes('AS late')) return [{ late: h.notes.size > 0 }]
    const [id, listing] = args as [number, string]
    const ofIt = rows.filter((n) => n.listing === listing)
    const last = ofIt.at(-1)?.note as { kind: string; status?: string }
    return h.status ? [{ same: !ofIt.some((n) => n.id > id && n.told) && (last.kind === 'deleted' ? 'removed' : last.status) === h.status }] : []
  },
  $executeRaw: async (sql: TemplateStringsArray, id: number & number[]) => {
    const said = sql.join('?')
    if (said.includes('SET fresh')) return void id.forEach((one) => h.fresh.add(one))
    if (said.includes('SET told')) return Number(!h.told.has(id) && !!h.told.add(id))
    if (said.includes('SET note')) return 0
    return said.includes("->>'away'") ? 0 : Number(h.told.has(id) && h.notes.delete(id))
  },
} }))
vi.mock('@/lib/brand', () => ({ bumpBrandCount: say('brand') }))
vi.mock('@/lib/listing-index', () => {
  const orThrow = (what: string) => async (id: string) => { if (h.away) throw new Error('away'); h.said.push([what, id]) }
  return { reindexListing: say('index'), removeFromIndex: say('unindex'), reindexListingOrThrow: orThrow('index'), removeFromIndexOrThrow: orThrow('unindex') }
})
vi.mock('@/lib/log', () => ({ logError: (_: unknown, about: { op: string }) => { h.said.push(['error', about.op]) } }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { if (path === h.broken) throw new Error('broken'); h.said.push(['page', path]) } }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: say('webhook') }))

import { catchUpOnNotes, listingChanged, takeListingNotes, type ListingChange } from './listing-effects'

const later = async () => { for (const run of h.afters.splice(0)) await run() }
const all = () => h.said.splice(0)
beforeEach(() => { h.notes.clear(); Object.assign(h, { said: [], afters: [], status: 'sold', broken: '', away: false, table: true, busy: false, letGo: () => {}, told: new Set(), fresh: new Set() }) })

const DOWN = [['page', '/listings/l1'], ['page', '/'], ['index', 'l1'], ['webhook', 'listing.status_changed', 'l1', undefined, { status: 'sold' }]]
const CHANGES: Array<[string, ListingChange, unknown[][]]> = [
  ['a listing buyers could see', { kind: 'down', id: 'l1', status: 'sold', wasActive: true }, DOWN],
  ['one they could not see', { kind: 'down', id: 'l1', status: 'sold', wasActive: false }, DOWN.filter(([, path]) => path !== '/')],
  ['the same status again: no webhook', { kind: 'again', id: 'l1' }, [['page', '/listings/l1'], ['index', 'l1']]],
  ['a deleted one names its shop, and counts its brand down', { kind: 'deleted', id: 'l1', sellerId: 's1', brandSlug: 'acme' },
    [['page', '/listings/l1'], ['page', '/'], ['unindex', 'l1'], ['brand', 'acme', -1], ['webhook', 'listing.deleted', 'l1', 's1']]],
  ['a deleted one without a brand', { kind: 'deleted', id: 'l1', sellerId: 's1', brandSlug: null },
    [['page', '/listings/l1'], ['page', '/'], ['unindex', 'l1'], ['webhook', 'listing.deleted', 'l1', 's1']]],
]

it.each(CHANGES)('%s: the same after a write here and from a note', async (_, change, expected) => {
  listingChanged(change)
  await later()
  expect(all()).toEqual(expected)
  h.notes.set(1, change)
  expect(await takeListingNotes()).toBe(1)
  await later()
  expect(all().sort()).toEqual([...expected].sort())
  expect(h.notes.size).toBe(0)
})

it('keeps the note until all is done, and tells the shop once although two runs met', async () => {
  h.notes.set(1, CHANGES[0][1])
  await takeListingNotes()
  expect(h.notes.size).toBe(1) // a server that ends here leaves it to the next run
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook')).toHaveLength(1)
})

it('tells the shop although the index cannot be mended; only the hourly job tries that again, and nothing else', async () => {
  h.notes.set(1, CHANGES[0][1])
  h.away = true
  await takeListingNotes()
  await later()
  expect(all()).toEqual([['page', '/listings/l1'], ['page', '/'], DOWN[3], ['error', 'listings.note']])
  h.away = false
  expect(await takeListingNotes()).toBe(0)
  expect(await catchUpOnNotes()).toBe(true)
  expect(all()).toEqual([['index', 'l1']])
  expect(h.notes.size).toBe(0)
})

it.each([['active', []], ['removed', []], ['', []], ['hidden', ['sold', 'hidden']]])('sold and then hidden, when the listing is %s by now', async (status, told) => {
  const down = (to: string) => ({ kind: 'down', id: 'l1', status: to, wasActive: false })
  h.notes = new Map([[1, down('sold')], [2, down('hidden')]])
  h.status = status
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook').map((said) => said[4])).toEqual(told.map((to) => ({ status: to })))
  expect(h.notes.size).toBe(0)
})

it('leaves a note whose page was not refreshed, or that it cannot read, says so, and goes on', async () => {
  h.notes = new Map<number, unknown>([[1, { kind: 'again', id: 'l1' }], [2, { kind: 'up', id: 'l2' }], [3, { kind: 'again', id: 'l3' }]])
  h.broken = '/listings/l1'
  expect(await takeListingNotes()).toBe(1)
  await later()
  expect(all()).toEqual([['error', 'listings.note'], ['error', 'listings.note'], ['page', '/listings/l3'], ['index', 'l3']])
  expect([...h.notes.keys()]).toEqual([1, 2])
})

it('has nothing to take before the table is there', async () => {
  h.notes.set(1, CHANGES[0][1])
  h.table = false
  expect(await takeListingNotes()).toBe(0)
  expect(h.afters).toHaveLength(0)
})

it('says so when something is left over', async () => {
  h.notes.set(1, CHANGES[0][1])
  h.fresh.add(1)
  h.away = true
  expect(await catchUpOnNotes()).toBe(false)
  h.away = false
  expect(await catchUpOnNotes()).toBe(true)
})

it('goes on until there is none, and leaves an index that is away alone', async () => {
  const many = (id: number): [number, unknown] => [id, { kind: 'down', id: `l${id}`, status: 'sold', wasActive: false }]
  h.notes = new Map(Array.from({ length: 1201 }, (_, i) => many(i + 1)))
  h.away = true
  expect(await takeListingNotes()).toBe(1201)
  await later()
  const said = all()
  expect(said.filter(([what]) => what === 'webhook')).toHaveLength(1201)
  expect(said.filter(([what]) => what === 'error').length).toBeLessThanOrEqual(22)
  expect(h.notes.size).toBe(1201)
})

it('one run at a time, and it looks again for what came while it let go', async () => {
  h.busy = true
  h.notes.set(1, CHANGES[0][1])
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook')).toHaveLength(0)
  h.busy = false
  h.letGo = () => {
    h.letGo = () => {}
    h.notes.set(3, { kind: 'down', id: 'l3', status: 'sold', wasActive: false })
    h.fresh.add(3)
  }
  h.notes.set(2, { kind: 'again', id: 'l2' })
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook').map((said) => said[2])).toEqual(['l1', 'l3'])
  expect(h.notes.size).toBe(0)
})

it('does not tell a change after a later one', async () => {
  h.notes = new Map([[1, { kind: 'down', id: 'l1', status: 'sold', wasActive: false }], [2, { kind: 'down', id: 'l1', status: 'hidden', wasActive: false }]])
  h.status = 'hidden'
  h.fresh.add(2)
  h.told.add(2)
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook')).toEqual([])
})

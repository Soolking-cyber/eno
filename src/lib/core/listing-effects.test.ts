import { beforeEach, expect, it, vi } from 'vitest'

const { h, say } = vi.hoisted(() => {
  const h = { notes: new Map<string, unknown>(), said: [] as unknown[][], afters: [] as Array<() => unknown>, status: 'sold', broken: '', away: false, table: true, told: new Set<string>() }
  return { h, say: (what: string) => async (...args: unknown[]) => { h.said.push([what, ...args]) } }
})
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('@/lib/db', () => ({ db: {
  $queryRaw: async (sql: TemplateStringsArray, again: boolean) => (sql[0].includes('to_regclass') ? [{ yes: h.table }]
    : [...h.notes].map(([id, note]) => ({ id, note, told: h.told.has(id) })).filter((n) => again || !n.told)),
  $executeRaw: async (sql: TemplateStringsArray, id: string) => {
    if (sql[0].includes('SET told')) return Number(!h.told.has(id) && !!h.told.add(id))
    return sql[0].includes('written <') ? 0 : Number(h.notes.delete(id))
  },
  listing: { findUnique: async () => (h.status ? { status: h.status } : null) },
} }))
vi.mock('@/lib/brand', () => ({ bumpBrandCount: say('brand') }))
vi.mock('@/lib/listing-index', () => {
  const orThrow = (what: string) => async (id: string) => { if (h.away) throw new Error('away'); h.said.push([what, id]) }
  return { reindexListing: say('index'), removeFromIndex: say('unindex'), reindexListingOrThrow: orThrow('index'), removeFromIndexOrThrow: orThrow('unindex') }
})
vi.mock('@/lib/log', () => ({ logError: (_: unknown, about: { op: string }) => { h.said.push(['error', about.op]) } }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { if (path === h.broken) throw new Error('broken'); h.said.push(['page', path]) } }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: say('webhook') }))

import { listingChanged, takeListingNotes, type ListingChange } from './listing-effects'

const later = async () => { for (const run of h.afters.splice(0)) await run() }
const all = () => h.said.splice(0)
beforeEach(() => { h.notes.clear(); Object.assign(h, { said: [], afters: [], status: 'sold', broken: '', away: false, table: true, told: new Set() }) })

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
  h.notes.set('1', change)
  expect(await takeListingNotes()).toBe(1)
  await later()
  expect(all().sort()).toEqual([...expected].sort())
  expect(h.notes.size).toBe(0)
})

it('keeps the note until all is done, and tells the shop once although two runs met', async () => {
  h.notes.set('1', CHANGES[0][1])
  await takeListingNotes()
  expect(h.notes.size).toBe(1) // a server that ends here leaves it to the next run
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook')).toHaveLength(1)
})

it('tells the shop although the index cannot be mended; only the hourly job tries that again, and nothing else', async () => {
  h.notes.set('1', CHANGES[0][1])
  h.away = true
  await takeListingNotes()
  await later()
  expect(all()).toEqual([['page', '/listings/l1'], ['page', '/'], DOWN[3], ['error', 'listings.note']])
  h.away = false
  expect(await takeListingNotes()).toBe(0)
  expect(await takeListingNotes({ again: true })).toBe(1)
  await later()
  expect(all()).toEqual([['index', 'l1']])
  expect(h.notes.size).toBe(0)
})

it.each([['active', []], ['removed', []], ['', []], ['hidden', ['hidden']]])('a note that comes late, when the listing is %s by now', async (status, told) => {
  const down = (to: string) => ({ kind: 'down', id: 'l1', status: to, wasActive: false })
  h.notes = new Map([['1', down('sold')], ['2', down('hidden')]])
  h.status = status
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook').map((said) => said[4])).toEqual(told.map((to) => ({ status: to })))
  expect(h.notes.size).toBe(0)
})

it('leaves a note whose page was not refreshed, or that it cannot read, says so, and goes on', async () => {
  h.notes = new Map<string, unknown>([['1', { kind: 'again', id: 'l1' }], ['2', { kind: 'up', id: 'l2' }], ['3', { kind: 'again', id: 'l3' }]])
  h.broken = '/listings/l1'
  expect(await takeListingNotes()).toBe(3)
  await later()
  expect(all()).toEqual([['error', 'listings.note'], ['error', 'listings.note'], ['page', '/listings/l3'], ['index', 'l3']])
  expect([...h.notes.keys()]).toEqual(['1', '2'])
})

it('has nothing to take before the table is there', async () => {
  h.notes.set('1', CHANGES[0][1])
  h.table = false
  expect(await takeListingNotes()).toBe(0)
  expect(h.afters).toHaveLength(0)
})

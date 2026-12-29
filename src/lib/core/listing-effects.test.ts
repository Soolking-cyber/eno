import { beforeEach, expect, it, vi } from 'vitest'

const { h, say } = vi.hoisted(() => {
  const h = { notes: new Map<string, unknown>(), said: [] as unknown[][], afters: [] as Array<() => unknown>, onSale: '', broken: '', away: false }
  return { h, say: (what: string) => async (...args: unknown[]) => { h.said.push([what, ...args]) } }
})
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('@/lib/db', () => ({ db: {
  $queryRaw: async () => [...h.notes].map(([key, value]) => ({ key, value })),
  $executeRaw: async (_: unknown, key: string) => Number(h.notes.delete(key)),
  listing: { findUnique: async ({ where }: { where: { id: string } }) => ({ status: where.id === h.onSale ? 'active' : 'x' }) },
} }))
vi.mock('@/lib/brand', () => ({ bumpBrandCount: say('brand') }))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async (id: string) => { if (h.away) throw new Error('away'); h.said.push(['index', id]) }, removeFromIndex: say('unindex') }))
vi.mock('@/lib/log', () => ({ logError: (_: unknown, about: { op: string }) => { h.said.push(['error', about.op]) } }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { if (path === h.broken) throw new Error('broken'); h.said.push(['page', path]) } }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: say('webhook') }))

import { listingChanged, takeListingNotes, type ListingChange } from './listing-effects'

const later = async () => { for (const run of h.afters.splice(0)) await run() }
const all = () => h.said.splice(0)
beforeEach(() => { h.notes.clear(); Object.assign(h, { said: [], afters: [], onSale: '', broken: '', away: false }) })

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
  h.notes.set('listing-note:1', change)
  expect(await takeListingNotes()).toBe(1)
  await later()
  expect(all()).toEqual(expected)
  expect(h.notes.size).toBe(0)
})

it('keeps the note until the pages and the index are done, and tells the shop once although two runs met', async () => {
  h.notes.set('listing-note:1', CHANGES[0][1])
  await takeListingNotes()
  expect(h.notes.size).toBe(1) // a server that ends here leaves it to the next run
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook')).toHaveLength(1)
})

it('keeps the note, and says nothing yet, while the index cannot be mended', async () => {
  h.notes.set('listing-note:1', CHANGES[0][1])
  h.away = true
  await takeListingNotes()
  await later()
  expect(all()).toEqual([['page', '/listings/l1'], ['page', '/'], ['error', 'listings.note']])
  expect(h.notes.size).toBe(1)
})

it('tells the shop in the order of the changes, and nothing of one that is on sale again', async () => {
  const down = (id: string, status: string) => ({ kind: 'down', id, status, wasActive: false })
  h.notes = new Map([['1', down('l1', 'sold')], ['2', down('l2', 'hidden')], ['3', down('l1', 'hidden')]])
  h.onSale = 'l2'
  await takeListingNotes()
  await later()
  expect(all().filter(([what]) => what === 'webhook').map((said) => [said[2], said[4]])).toEqual([['l1', { status: 'sold' }], ['l1', { status: 'hidden' }]])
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

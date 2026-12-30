// @vitest-environment node
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * THE NOTES OF THE RUST SERVICE, TAKEN FROM A REAL POSTGRES. listing-effects.test.ts has a stand-in for the database, which cannot judge the
 * statements. The table is that of scripts/rust-login-own-listings.sql, so this runs where the database tests of the Rust service do (rust.yml).
 * ⛔ It writes: only with RACE_DB_TESTS=1, on loopback, and never on port 5433, the tunnel to production.
 */
const url = (() => { try { return new URL(process.env.DATABASE_URL || '') } catch { return null } })()
const live = process.env.RACE_DB_TESTS === '1' && ['127.0.0.1', 'localhost', '::1'].includes(url?.hostname ?? '') && url?.port !== '5433'

const h = vi.hoisted(() => ({ said: [] as unknown[][], afters: [] as Array<() => unknown>, away: false, broken: true }))
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('@/lib/brand', () => ({ bumpBrandCount: async (slug: string, by: number) => { h.said.push(['brand', slug, by]) } }))
vi.mock('@/lib/listing-index', () => {
  const mend = (what: string) => async (id: string) => { if (h.away) throw new Error('away'); h.said.push([what, id]) }
  return { reindexListing: mend('index'), removeFromIndex: mend('unindex'), reindexListingOrThrow: mend('index'), removeFromIndexOrThrow: mend('unindex') }
})
vi.mock('@/lib/log', () => ({ logError: (e: Error) => { h.said.push(['error', e.message]) } }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { if (h.broken && path.includes('broken')) throw new Error('broken'); h.said.push(['page', path]) } }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: async (event: string, id: string, _shop?: string, more?: { status: string }) => { h.said.push(['webhook', event, id, more?.status]) } }))

describe.skipIf(!live)('listing notes on a real Postgres', () => {
  const ID = 'note-probe-1'
  const load = async () => ({ db: (await import('@/lib/db')).db, ...(await import('./listing-effects')) })
  const later = async () => { while (h.afters.length) await h.afters.shift()!() }
  const all = () => h.said.splice(0)

  const clear = async () => {
    const { db } = await load()
    await db.$executeRaw`DELETE FROM public.listing_note`
    await db.$executeRaw`DELETE FROM "Listing" WHERE id LIKE 'note-probe-%'`
    await db.$executeRaw`DELETE FROM "Seller" WHERE id = 'note-probe'`
    await db.$executeRaw`SELECT kv_del('listing-notes:run')`
  }
  /** `age`: how old, in days. `since`: for how many days it has failed so far, by the mark of that failure. */
  const note = async (body: Record<string, unknown>, { age = 0, fresh = false, told = false } = {}, since: Record<string, number> = {}) => {
    const { db } = await load()
    await db.$executeRaw`INSERT INTO public.listing_note (note, written, fresh, told)
      VALUES (${JSON.stringify({ ...body, ...Object.fromEntries(Object.entries(since).map(([mark, days]) => [mark, new Date(Date.now() - days * 86_400_000)])) })}::jsonb, now() - ${age}::float8 * interval '1 day', ${fresh}, ${told})`
  }
  const left = async () => {
    const { db } = await load()
    return db.$queryRaw<Array<{ id: string; fresh: boolean; told: boolean }>>`SELECT note->>'id' AS id, fresh, told FROM public.listing_note ORDER BY public.listing_note.id`
  }
  const down = (status: string, id = ID) => ({ kind: 'down', id, status, wasActive: true })

  beforeEach(async () => {
    await clear()
    Object.assign(h, { said: [], afters: [], away: false, broken: true })
    const { db } = await load()
    const category = await db.category.findFirstOrThrow({ select: { id: true } })
    await db.seller.create({ data: { id: 'note-probe', name: 'Note probe' } })
    // edition-lint-allow: a made-up row of a throwaway database.
    await db.listing.create({ data: { id: ID, title: 'x', description: 'x', price: 1, location: 'x', city: 'x', images: '[]', categoryId: category.id, sellerId: 'note-probe', status: 'hidden', condition: 'used' } })
  })
  afterAll(clear)

  it('takes, tells and mends: pages, one webhook for each change that is still true, the index, and no note is left', async () => {
    const { takeListingNotes } = await load()
    await note(down('sold'))
    await note(down('hidden'))
    await note({ kind: 'again', id: ID })
    await note({ kind: 'deleted', id: 'note-probe-gone', sellerId: 'note-probe', brandSlug: 'acme' })
    expect(await takeListingNotes()).toBe(4)
    expect((await left()).map((n) => n.fresh)).toEqual([false, false, false, false])
    await later()
    const said = all()
    expect(said.filter(([what]) => what === 'page').map(([, path]) => path)).toEqual([`/listings/${ID}`, '/', `/listings/${ID}`, '/', `/listings/${ID}`, '/listings/note-probe-gone', '/'])
    expect(said.filter(([what, , id]) => what === 'webhook' && id === ID)).toEqual([['webhook', 'listing.status_changed', ID, 'sold'], ['webhook', 'listing.status_changed', ID, 'hidden']])
    expect(said).toContainEqual(['webhook', 'listing.deleted', 'note-probe-gone', undefined])
    expect(said).toContainEqual(['brand', 'acme', -1])
    expect(said.filter(([what]) => what === 'index' || what === 'unindex').map((one) => one.join(' ')).sort()).toEqual([`index ${ID}`, `index ${ID}`, `index ${ID}`, 'unindex note-probe-gone'])
    expect(said.filter(([what]) => what === 'error')).toEqual([])
    expect(await left()).toEqual([])
  })

  it('does not tell what Next has changed since', async () => {
    const { takeListingNotes } = await load()
    await note(down('sold')) // it is hidden by now, and no note says so
    await takeListingNotes()
    await later()
    expect(all().filter(([what]) => what === 'webhook')).toEqual([])
    expect(await left()).toEqual([])
  })

  it('keeps what the index did not take, told once, until the hourly job mends it', async () => {
    const { takeListingNotes, catchUpOnNotes } = await load()
    h.away = true
    await note(down('hidden'))
    await takeListingNotes()
    await later()
    expect(all().filter(([what]) => what === 'webhook')).toHaveLength(1)
    expect(await left()).toEqual([{ id: ID, fresh: true, told: true }])
    h.away = false
    expect(await catchUpOnNotes()).toBe(true)
    await later()
    expect(all()).toEqual([['index', ID]])
    expect(await left()).toEqual([])
  })

  it('gives a note up when the index has refused it for a week, not when the note is a week old', async () => {
    const { catchUpOnNotes, db } = await load()
    // The job was away for a week, and the index is back: all is done, nothing is given up.
    await note(down('hidden'), { age: 8, fresh: true, told: true }, { away: 8 })
    expect(await catchUpOnNotes()).toBe(true)
    await later()
    expect(all()).toEqual([['index', ID]])
    h.away = true
    await note(down('hidden'), { age: 8, fresh: true, told: true }, { away: 8 })
    await note(down('hidden', 'note-probe-2'), { age: 9, fresh: true, told: true }) // its first refusal
    await note(down('hidden', 'note-probe-3'), { age: 9 }, { away: 8 }) // its pages come first
    expect(await catchUpOnNotes()).toBe(false)
    expect((await left()).map((n) => n.id)).toEqual(['note-probe-2', 'note-probe-3'])
    const [first] = await db.$queryRaw<Array<{ days: number }>>`SELECT extract(epoch FROM now() - (note->>'away')::timestamptz)::float8 / 86400 AS days FROM public.listing_note WHERE note->>'id' = 'note-probe-2'`
    expect(first.days).toBeLessThan(0.01)
    await later()
    expect(await left()).toEqual([{ id: 'note-probe-2', fresh: true, told: true }, { id: 'note-probe-3', fresh: true, told: true }])
  })

  it('gives up only what the index was asked for: after three failures the others wait', async () => {
    const { catchUpOnNotes } = await load()
    h.away = true
    for (let n = 0; n < 45; n++) await note(down('hidden', `note-probe-${n}`), { age: 8, fresh: true, told: true }, { away: 8 }) // twenty at once
    expect(await catchUpOnNotes()).toBe(false)
    expect(await left()).toHaveLength(25)
  })

  it('never gives up a page: after a week the index and the shop are told, and every run tries the pages again', async () => {
    const { catchUpOnNotes, db } = await load()
    const gone = { kind: 'deleted', id: 'note-probe-broken', sellerId: 'note-probe', brandSlug: null }
    const run = async () => { const green = await catchUpOnNotes(); await later(); return { green, said: all().map((one) => one.slice(0, 2).join(' ')) } }
    await note(gone, { age: 30 })
    expect(await run()).toEqual({ green: false, said: ['error broken'] }) // old, but it failed for the first time
    await db.$executeRaw`UPDATE public.listing_note SET note = note || jsonb_build_object('stuck', now() - interval '8 days')`
    h.away = true
    expect((await run()).green).toBe(false) // the index still shows it
    h.away = false
    const told = await run()
    expect(told.green).toBe(true)
    expect(told.said).toEqual(['unindex note-probe-broken', 'error broken'])
    expect(await run()).toEqual({ green: true, said: ['error broken'] }) // the index and the shop once
    expect(await left()).toEqual([{ id: 'note-probe-broken', fresh: false, told: true }])
    h.broken = false
    expect((await run()).said).toEqual(expect.arrayContaining(['page /listings/note-probe-broken', 'page /']))
    await run()
    expect(await left()).toEqual([])
  })

  it('keeps a note that cannot be read, says so in every run, and a later release that can read it takes it', async () => {
    const { catchUpOnNotes, db } = await load()
    await note({ kind: 'up', id: ID }, { age: 9 })
    expect(await catchUpOnNotes()).toBe(false)
    await db.$executeRaw`UPDATE public.listing_note SET note = note || jsonb_build_object('unread', now() - interval '8 days')`
    all()
    expect(await catchUpOnNotes()).toBe(true)
    await later()
    expect(all().map(([what]) => what)).toEqual(['error'])
    expect(await left()).toEqual([{ id: ID, fresh: false, told: false }])
    await db.$executeRaw`UPDATE public.listing_note SET note = note || '{"kind":"again"}'`
    await catchUpOnNotes()
    await later()
    expect(all()).toContainEqual(['page', `/listings/${ID}`])
    expect(await left()).toEqual([])
  })

  it('gives up nothing that it could not try, because another run is at work', async () => {
    const { catchUpOnNotes, db } = await load()
    await note(down('hidden'), { age: 8, fresh: true, told: true }, { away: 8 })
    await db.$executeRaw`SELECT kv_set('listing-notes:run', '1'::jsonb, 60, false)`
    expect(await catchUpOnNotes()).toBe(false)
    expect(await left()).toHaveLength(1)
    expect(all()).toEqual([])
  })
})

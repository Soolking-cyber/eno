// @vitest-environment node
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * THE NOTES OF THE RUST SERVICE, TAKEN FROM A REAL POSTGRES. listing-effects.test.ts has a stand-in for the database, which cannot judge the
 * statements. The table is that of scripts/rust-login-own-listings.sql, so this runs where the database tests of the Rust service do (rust.yml).
 * ⛔ It writes: only with RACE_DB_TESTS=1, on loopback, and never on port 5433, the tunnel to production.
 */
const url = (() => { try { return new URL(process.env.DATABASE_URL || '') } catch { return null } })()
const live = process.env.RACE_DB_TESTS === '1' && ['127.0.0.1', 'localhost', '::1'].includes(url?.hostname ?? '') && url?.port !== '5433'

const h = vi.hoisted(() => ({ said: [] as unknown[][], afters: [] as Array<() => unknown>, away: false }))
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('@/lib/brand', () => ({ bumpBrandCount: async (slug: string, by: number) => { h.said.push(['brand', slug, by]) } }))
vi.mock('@/lib/listing-index', () => {
  const mend = (what: string) => async (id: string) => { if (h.away) throw new Error('away'); h.said.push([what, id]) }
  return { reindexListing: mend('index'), removeFromIndex: mend('unindex'), reindexListingOrThrow: mend('index'), removeFromIndexOrThrow: mend('unindex') }
})
vi.mock('@/lib/log', () => ({ logError: (e: Error) => { h.said.push(['error', e.message]) }, logWarn: (text: string) => { h.said.push(['warn', text]) } }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { if (path.includes('broken')) throw new Error('broken'); h.said.push(['page', path]) } }))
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
  /** `age`: how old, in days. */
  const note = async (body: Record<string, unknown>, { age = 0, fresh = false, told = false } = {}) => {
    const { db } = await load()
    await db.$executeRaw`INSERT INTO public.listing_note (note, written, fresh, told)
      VALUES (${JSON.stringify(body)}::jsonb, now() - ${age}::float8 * interval '1 day', ${fresh}, ${told})`
  }
  const left = async () => {
    const { db } = await load()
    return db.$queryRaw<Array<{ id: string; fresh: boolean; told: boolean }>>`SELECT note->>'id' AS id, fresh, told FROM public.listing_note ORDER BY public.listing_note.id`
  }
  const down = (status: string, id = ID) => ({ kind: 'down', id, status, wasActive: true })

  beforeEach(async () => {
    await clear()
    Object.assign(h, { said: [], afters: [], away: false })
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

  it('tries a week-old note once more before it gives it up, and never gives up one whose pages are not refreshed', async () => {
    const { catchUpOnNotes } = await load()
    // The index is back: both are done, nothing is given up.
    await note(down('hidden'), { age: 8, fresh: true, told: true })
    expect(await catchUpOnNotes()).toBe(true)
    await later()
    expect(all()).toEqual([['index', ID]])
    // It is away: the old one is given up, a younger one stays, and one that nobody came for has its pages refreshed.
    h.away = true
    await note(down('hidden'), { age: 8, fresh: true, told: true })
    await note(down('hidden', 'note-probe-2'), { age: 6, fresh: true, told: true })
    await note(down('hidden', 'note-probe-3'), { age: 8 })
    expect(await catchUpOnNotes()).toBe(false)
    expect(all().filter(([what]) => what === 'page').map(([, path]) => path)).toEqual(['/listings/note-probe-3', '/']) // the others' are done
    expect((await left()).map((n) => n.id)).toEqual(['note-probe-2', 'note-probe-3'])
    await later()
    expect(await left()).toEqual([{ id: 'note-probe-2', fresh: true, told: true }, { id: 'note-probe-3', fresh: true, told: true }])
  })
  it('gives up only what the index was asked for: after three failures the others wait', async () => {
    const { catchUpOnNotes } = await load()
    h.away = true
    for (let n = 0; n < 45; n++) await note(down('hidden', `note-probe-${n}`), { age: 8, fresh: true, told: true }) // twenty at once
    expect(await catchUpOnNotes()).toBe(false)
    expect(await left()).toHaveLength(25)
  })

  it('sets aside what cannot be read after a week, says so once, and is green again', async () => {
    const { catchUpOnNotes, takeListingNotes, db } = await load()
    await note({ kind: 'up', id: ID }, { age: 8 })
    await note({ kind: 'up', id: ID }, { age: 6 })
    expect(await catchUpOnNotes()).toBe(false) // the younger one is still tried
    const warned = all().filter(([what]) => what === 'warn')
    expect(warned).toEqual([['warn', expect.stringContaining('1 listing notes set aside')]])
    await db.$executeRaw`DELETE FROM public.listing_note WHERE written > now() - interval '7 days'`
    expect(await catchUpOnNotes()).toBe(true)
    expect(await takeListingNotes()).toBe(0)
    await later()
    expect(all()).toEqual([])
    const kept = await db.$queryRaw<Array<{ id: string }>>`SELECT note->'aside'->>'id' AS id FROM public.listing_note`
    expect(kept.map((n) => n.id)).toEqual([ID])
  })

  it('tells the index of a listing whose pages could not be refreshed for a week', async () => {
    const { catchUpOnNotes, db } = await load()
    await note(down('hidden', 'note-probe-broken'), { age: 8 })
    await note(down('hidden', 'note-probe-broken'), { age: 6 })
    expect(await catchUpOnNotes()).toBe(false)
    expect(all().filter(([what]) => what === 'warn')).toHaveLength(1)
    await catchUpOnNotes()
    await later()
    expect(all().map(([what, id]) => `${what} ${id}`)).toContain('index note-probe-broken')
    const left = await db.$queryRaw<Array<{ fresh: boolean }>>`SELECT fresh FROM public.listing_note`
    expect(left).toEqual([{ fresh: false }]) // the younger one waits for its pages
  })

  it('gives up nothing that it could not try, because another run is at work', async () => {
    const { catchUpOnNotes, db } = await load()
    await note(down('hidden'), { age: 8, fresh: true, told: true })
    await db.$executeRaw`SELECT kv_set('listing-notes:run', '1'::jsonb, 60, false)`
    expect(await catchUpOnNotes()).toBe(false)
    expect(await left()).toHaveLength(1)
    expect(all()).toEqual([])
  })
})

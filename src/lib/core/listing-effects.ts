import 'server-only'
import { after } from 'next/server'
import { z } from 'zod'
import { bumpBrandCount } from '@/lib/brand'
import { db } from '@/lib/db'
import { reindexListing, reindexListingOrThrow, removeFromIndex, removeFromIndexOrThrow } from '@/lib/listing-index'
import { logError } from '@/lib/log'
import { kv } from '@/lib/ratelimit'
import { revalidatePublicPath } from '@/lib/revalidate-lang'
import { dispatchListingEvent } from '@/lib/webhooks'

/**
 * WHAT FOLLOWS WHEN A LISTING CHANGES ITS STATUS OR IS DELETED, once it is saved: its page and the home page, the search index, the shop's
 * webhooks. The cores of src/lib/core/listings.ts call listingChanged() after their own writes; for a write of the Rust service,
 * takeListingNotes() below does the same work. (A teacher's profile has more to follow: deleteListingCore.)
 */
const listingChange = z.discriminatedUnion('kind', [
  /** A new status. `wasActive`: buyers could see it and no longer can, so the home page's cached lanes go too. */
  z.object({ kind: z.literal('down'), id: z.string(), status: z.string(), wasActive: z.boolean() }),
  /** Nothing changed, but a re-send is also how a caller mends a page or an index entry that an earlier one left behind. */
  z.object({ kind: z.literal('again'), id: z.string() }),
  z.object({ kind: z.literal('deleted'), id: z.string(), sellerId: z.string(), brandSlug: z.string().nullable() }),
])
export type ListingChange = z.infer<typeof listingChange>

function refreshPages(c: ListingChange): void {
  revalidatePublicPath(`/listings/${c.id}`)
  if (c.kind === 'deleted' || (c.kind === 'down' && c.wasActive)) revalidatePublicPath('/')
}

/** Once for each change: a second count or webhook would be wrong. */
async function countAndTell(c: ListingChange): Promise<void> {
  if (c.kind === 'deleted') {
    await Promise.all([c.brandSlug ? bumpBrandCount(c.brandSlug, -1) : null, dispatchListingEvent('listing.deleted', c.id, c.sellerId)]) // it is gone: its shop is named here
  } else if (c.kind === 'down') {
    await dispatchListingEvent('listing.status_changed', c.id, undefined, { status: c.status })
  }
}

export function listingChanged(c: ListingChange): void {
  refreshPages(c)
  after(() => (c.kind === 'deleted' ? removeFromIndex(c.id) : reindexListing(c.id)))
  after(() => countAndTell(c))
}

const NOTES_AT_ONCE = 500
const RUN_KEY = 'listing-notes:run'
/** Of a run that died; one at work renews it. Two at once would only be wasteful: `told` decides who tells the shop. */
const RUN_S = 60

/**
 * The notes of the Rust service: scripts/rust-login-own-listings.sql writes one in the same transaction as the listing, so there is no
 * change without its note, however either server ends. Only inside a request. Answers how many were new.
 * ⛔ PAGES, THEN THE SHOP, THEN THE INDEX. Whoever sets `told` tells the shop, so a webhook leaves once and never waits for the index. The note
 * goes when the index is mended; until then catchUpOnNotes() tries that part, and nothing else.
 */
export async function takeListingNotes(): Promise<number> {
  return refreshNew()
}

/** Refreshes the pages of every note that waits for it. Answers for how many it went well. */
async function refreshNew(): Promise<number> {
  const fresh: bigint[] = []
  const stuck: bigint[] = []
  const unread: bigint[] = []
  if (!(await noteTable())) return 0
  for (let last = BigInt(0), taken = NOTES_AT_ONCE; taken === NOTES_AT_ONCE; ) {
    const rows = await db.$queryRaw<Array<{ id: bigint; note: unknown }>>`
      SELECT id, note FROM public.listing_note WHERE NOT fresh AND id > ${last} ORDER BY id LIMIT ${NOTES_AT_ONCE}`
    for (const { id, note } of rows) {
      last = id
      const read = listingChange.safeParse(note)
      try {
        if (!read.success) throw read.error
        refreshPages(read.data)
        fresh.push(id)
      } catch (e) {
        ;(read.success ? stuck : unread).push(id)
        logError(e, { op: 'listings.note', note: String(id) }) // it stays, and every run tries it and says so again: a later release may read it
      }
    }
    taken = rows.length
  }
  if (fresh.length) after(async () => {
    await db.$executeRaw`UPDATE public.listing_note SET fresh = true WHERE id = ANY(${fresh}::bigint[])`
    await finishNotes(false)
  })
  // Since when, for catchUpOnNotes(): by this and not by the note's age, for the job itself may have been away.
  if (stuck.length) await db.$executeRaw`UPDATE public.listing_note SET note = note || jsonb_build_object('stuck', now())
    WHERE id = ANY(${stuck}::bigint[]) AND note->'stuck' IS NULL`
  if (unread.length) await db.$executeRaw`UPDATE public.listing_note SET note = note || jsonb_build_object('unread', now())
    WHERE id = ANY(${unread}::bigint[]) AND note->'unread' IS NULL AND jsonb_typeof(note) = 'object'`
  return fresh.length
}

/**
 * The hourly job: what an earlier run left behind, and then what nobody came for. Answers false when something is still left. A note is given up
 * only when its pages are done and the index has refused it for a week, since the first refusal.
 * ⛔ NEVER ONE WHOSE PAGES ARE NOT REFRESHED: a listing that was sold or deleted would stay in the cache. Its row stays and every run tries the pages
 * again, also for a note that cannot be read, which a later release may read. After a week of that the index and the shop are told without waiting
 * for the pages, and once they are told the job no longer counts it as late; the log says it every hour.
 */
export async function catchUpOnNotes(): Promise<boolean> {
  if (!(await noteTable())) return true
  const tried = await finishNotes(true, Date.now() + 60_000)
  const given = await db.$executeRaw`DELETE FROM public.listing_note WHERE fresh AND (note->>'away')::timestamptz < now() - interval '7 days' AND id = ANY(${tried}::bigint[])`
  if (given) logError(new Error(`${given} listing notes given up after a week`), { op: 'listings.note' })
  after(() => finishNotes(false)) // it may have stopped before the webhooks of a run that found it at work
  await refreshNew()
  const [{ late }] = await db.$queryRaw<Array<{ late: boolean }>>`
    SELECT EXISTS (SELECT 1 FROM public.listing_note WHERE written < now() - interval '30 minutes' AND (fresh OR written < now() - interval '90 minutes')
      AND (fresh OR (coalesce(CASE WHEN note->'indexed' IS NOT NULL THEN note->>'stuck' END, note->>'unread')::timestamptz < now() - interval '7 days') IS NOT TRUE)) AS late`
  return !given && !late
}

/** It comes with the functions that write to it: until then there is nothing to take. */
async function noteTable(): Promise<boolean> {
  const [there] = await db.$queryRaw<Array<{ yes: boolean }>>`SELECT to_regclass('public.listing_note') IS NOT NULL AS yes`
  return !!there?.yes
}

type Note = { id: bigint; listing: string; note: unknown; told: boolean }

/**
 * Until there is none left that this run has not tried; one run at a time. Whoever finds another at work may go, because the other looks once
 * more after it has let go. Answers for which notes the index was asked.
 */
async function finishNotes(all: boolean, until = Infinity): Promise<bigint[]> {
  const tried: bigint[] = []
  const asked: bigint[] = []
  const left = () => db.$queryRaw<Note[]>`
    SELECT id, note->>'id' AS listing, note, told FROM public.listing_note
    WHERE (fresh OR (note->'indexed' IS NULL AND (note->>'stuck')::timestamptz < now() - interval '7 days'))
      AND (${all} OR NOT told) AND id <> ALL(${tried}::bigint[]) ORDER BY id LIMIT ${NOTES_AT_ONCE}`
  let failures = 0 // of the index, in a row: it is away, and the webhooks of the others do not wait for it
  while (Date.now() < until && (await left()).length) {
    if (!(await kv.set(RUN_KEY, 1, { nx: true, ex: RUN_S }))) return asked
    try {
      for (let notes = await left(); notes.length && Date.now() < until; notes = await left()) {
        tried.push(...notes.map((n) => n.id))
        await inTurn(notes, until, async (n) => { if (!n.told) await attempt(n, tellOnce) })
        await inTurn(notes, until, async (n) => {
          if (failures >= 3) return
          asked.push(n.id)
          const mended = await attempt(n, mendIndex)
          failures = mended ? 0 : failures + 1
          if (!mended) await db.$executeRaw`UPDATE public.listing_note SET note = note || jsonb_build_object('away', now()) WHERE id = ${n.id} AND note->'away' IS NULL`
        })
      }
    } finally {
      await kv.del(RUN_KEY)
    }
  }
  return asked
}

/** Twenty listings at once, so that one slow webhook does not hold up the rest; the notes of one listing in their order. */
async function inTurn(notes: Note[], until: number, what: (n: Note) => Promise<void>): Promise<void> {
  const listings = [...Map.groupBy(notes, (n) => n.listing).values()]
  for (let i = 0; i < listings.length && Date.now() < until; i += 20) {
    await kv.set(RUN_KEY, 1, { ex: RUN_S })
    await Promise.all(listings.slice(i, i + 20).map(async (ofOne) => { for (const n of ofOne) await what(n) }))
  }
}

async function attempt(n: Note, what: (id: bigint, c: ListingChange) => Promise<unknown>): Promise<boolean> {
  try {
    await what(n.id, listingChange.parse(n.note))
    return true
  } catch (e) {
    logError(e, { op: 'listings.note', note: String(n.id) })
    return false
  }
}

async function tellOnce(id: bigint, c: ListingChange): Promise<void> {
  // A note that comes late must not be the last word about a listing that Next has changed since: that change told the shop itself. So the
  // last note about the listing has to say what it is now; then every one before it is told too, in order, and none after a later one.
  // edition-lint-allow: the id of a note about a listing that changed; nothing is rendered.
  const [now] = c.kind === 'down' ? await db.$queryRaw<Array<{ same: boolean }>>`
    SELECT l.status = (SELECT CASE n.note->>'kind' WHEN 'deleted' THEN 'removed' ELSE n.note->>'status' END FROM public.listing_note n
      WHERE n.note->>'id' = l.id AND n.note->>'kind' <> 'again' ORDER BY n.id DESC LIMIT 1) AND NOT EXISTS (
      SELECT 1 FROM public.listing_note n WHERE n.note->>'id' = l.id AND n.note->>'kind' <> 'again' AND n.id > ${id} AND n.told) AS same
    FROM "Listing" l WHERE l.id = ${c.id}` : [{ same: true }]
  if (!(await db.$executeRaw`UPDATE public.listing_note SET told = true WHERE id = ${id} AND NOT told`)) return // told already
  if (now?.same) await countAndTell(c)
}

async function mendIndex(id: bigint, c: ListingChange): Promise<void> {
  await (c.kind === 'deleted' ? removeFromIndexOrThrow : reindexListingOrThrow)(c.id)
  await db.$executeRaw`DELETE FROM public.listing_note WHERE id = ${id} AND told AND fresh`
  // Its pages still wait, so it stays; nobody else is told again before they are done.
  await db.$executeRaw`UPDATE public.listing_note SET note = (note - 'away') || jsonb_build_object('indexed', true) WHERE id = ${id} AND told AND NOT fresh`
}

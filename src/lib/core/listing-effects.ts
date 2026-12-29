import 'server-only'
import { after } from 'next/server'
import { z } from 'zod'
import { bumpBrandCount } from '@/lib/brand'
import { db } from '@/lib/db'
import { reindexListing, reindexListingOrThrow, removeFromIndex, removeFromIndexOrThrow } from '@/lib/listing-index'
import { logError } from '@/lib/log'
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

/**
 * The notes of the Rust service: scripts/rust-login-partner-listings.sql writes one in the same transaction as the listing, so there is no
 * change without its note, however either server ends. Only inside a request. Answers how many there were.
 * ⛔ PAGES, THEN THE SHOP, THEN THE INDEX. Whoever sets `told` tells the shop, so a webhook leaves once and never waits for the index. The note
 * goes when the index is mended; until then `again`, the hourly job, tries that part, and nothing else, for a week.
 */
export async function takeListingNotes({ again = false } = {}): Promise<number> {
  // The table comes with the functions that write to it: until then there is nothing to take.
  const [there] = await db.$queryRaw<Array<{ yes: boolean }>>`SELECT to_regclass('public.listing_note') IS NOT NULL AS yes`
  if (!there?.yes) return 0
  if (again) {
    const given = await db.$executeRaw`DELETE FROM public.listing_note WHERE written < now() - interval '7 days'`
    if (given) logError(new Error(`${given} listing notes given up after a week`), { op: 'listings.note' })
  }
  const rows = await db.$queryRaw<Array<{ id: bigint; note: unknown; told: boolean }>>`
    SELECT id, note, told FROM public.listing_note WHERE ${again} OR NOT told ORDER BY told, id LIMIT ${NOTES_AT_ONCE}`
  const notes = rows.flatMap(({ id, note, told }) => {
    try {
      const change = listingChange.parse(note)
      if (!told) refreshPages(change)
      return [{ id, change, told }]
    } catch (e) {
      logError(e, { op: 'listings.note' }) // it stays, and the next run says so again
      return []
    }
  })
  if (notes.length) after(() => finishNotes(notes))
  return rows.length
}

type Note = { id: bigint; change: ListingChange; told: boolean }

/** The notes for which `what` went well. The others stay for the next run. */
async function each(notes: Note[], what: (n: Note) => Promise<unknown>): Promise<Note[]> {
  const done: Note[] = []
  for (const n of notes) {
    try {
      await what(n)
      done.push(n)
    } catch (e) {
      logError(e, { op: 'listings.note', listingId: n.change.id })
    }
  }
  return done
}

async function finishNotes(notes: Note[]): Promise<void> {
  const told = await each(notes, async ({ id, change, told }) => {
    if (told) return
    // One that comes late must not be the last word about a listing that has changed again: that change tells the shop itself.
    // edition-lint-allow: the id of a note about a listing that changed; nothing is rendered.
    const now = change.kind === 'down' && (await db.listing.findUnique({ where: { id: change.id }, select: { status: true } }))
    if (!(await db.$executeRaw`UPDATE public.listing_note SET told = true WHERE id = ${id} AND NOT told`)) return // another run was first
    if (change.kind !== 'down' || (now && now.status === change.status)) await countAndTell(change)
  })
  await each(told, async ({ id, change }) => {
    await (change.kind === 'deleted' ? removeFromIndexOrThrow : reindexListingOrThrow)(change.id)
    await db.$executeRaw`DELETE FROM public.listing_note WHERE id = ${id}`
  })
}

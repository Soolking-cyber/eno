import 'server-only'
import { after } from 'next/server'
import { z } from 'zod'
import { bumpBrandCount } from '@/lib/brand'
import { db } from '@/lib/db'
import { reindexListing, removeFromIndex } from '@/lib/listing-index'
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

const mendIndex = (c: ListingChange) => (c.kind === 'deleted' ? removeFromIndex(c.id) : reindexListing(c.id))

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
  after(() => mendIndex(c))
  after(() => countAndTell(c))
}

const NOTES_AT_ONCE = 500

/**
 * The notes of the Rust service: scripts/rust-login-partner-listings.sql writes one in the same transaction as the listing, so there is no
 * change without its note, however either server ends. Only inside a request. Answers how many there were.
 * ⛔ PAGES AND INDEX FIRST, THEN THE NOTE GOES, THEN THE WEBHOOK. A note that is still there is done again, which is harmless for the first two;
 * whoever removes it tells the shop, so a webhook leaves once, and in one run in the order of the changes.
 */
export async function takeListingNotes(): Promise<number> {
  const rows = await db.$queryRaw<Array<{ key: string; value: unknown }>>`
    SELECT key, value FROM public.kv_store WHERE key LIKE 'listing-note:%' ORDER BY expires_at LIMIT ${NOTES_AT_ONCE}`
  const notes = rows.flatMap(({ key, value }) => {
    try {
      const change = listingChange.parse(value)
      refreshPages(change)
      return [{ key, change }]
    } catch (e) {
      logError(e, { op: 'listings.note' }) // it stays, and the next run says so again
      return []
    }
  })
  if (notes.length) after(() => finishNotes(notes))
  return rows.length
}

type Note = { key: string; change: ListingChange }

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
  const mended = await each(notes, (n) => mendIndex(n.change))
  await each(mended, async ({ key, change }) => {
    // One that comes late must not say `hidden` of a listing that is on sale again: that change has told the shop itself.
    // edition-lint-allow: the id of a note about a listing that changed; nothing is rendered.
    const now = change.kind === 'down' ? await db.listing.findUnique({ where: { id: change.id }, select: { status: true } }) : null
    if (!(await db.$executeRaw`DELETE FROM public.kv_store WHERE key = ${key}`)) return // another run was first
    if (now?.status !== 'active') await countAndTell(change)
  })
}

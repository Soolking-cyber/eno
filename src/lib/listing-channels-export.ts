import 'server-only'
import { listingChannels, type ChannelRow, type ListingChannels } from '@/lib/listing-channels'

/**
 * THE LISTING-CHANNEL EXCHANGE FOR REACH (task 17; a sibling of the outcome export, task 08a). Schema 1.0.0.
 * Per listing: id, public URL, status, revision (a digest), revision time and the five channels' eligibility. Nothing about the seller
 * (no name, phone, email, account id, contact) and no counts that identify a person. Only listings anyone can already read on the site.
 * Pure over a `fetch` seam; the route supplies the database read, the tests supply rows.
 */
export const LISTING_CHANNELS_SCHEMA = '1.0.0'
export const LISTING_CHANNELS_MAX_LIMIT = 200

export type ChannelCursor = { t: number; id: string }
export const encodeCursor = (c: ChannelCursor) => Buffer.from(JSON.stringify([c.t, c.id])).toString('base64url')
export function decodeCursor(raw: string | null): ChannelCursor | null | 'bad' {
  if (!raw) return null
  try {
    const [t, id] = JSON.parse(Buffer.from(raw, 'base64url').toString('utf8')) as [unknown, unknown]
    return typeof t === 'number' && Number.isFinite(t) && typeof id === 'string' && id.length <= 64 ? { t, id } : 'bad'
  } catch { return 'bad' }
}

export type ListingChannelsBody = {
  schemaVersion: typeof LISTING_CHANNELS_SCHEMA
  generatedAt: string
  /** What `eligible` means, once, so no reader takes it for acceptance or for visibility in an answer. */
  definitions: { eligible: string; offered: string; revision: string; notAcceptance: string }
  listings: ListingChannels[]
  page: { limit: number; nextCursor: string | null }
}

export type FetchRows = (after: ChannelCursor | null, since: number | null, take: number) => Promise<ChannelRow[]>

export async function buildListingChannelsExport(
  fetchRows: FetchRows,
  q: { limit: string | null; cursor: string | null; since: string | null; now: number },
): Promise<{ ok: true; body: ListingChannelsBody } | { ok: false; status: 400; error: string }> {
  const cursor = decodeCursor(q.cursor)
  if (cursor === 'bad') return { ok: false, status: 400, error: 'bad_cursor' }
  let limit = 100
  if (q.limit !== null) {
    if (!/^\d{1,4}$/.test(q.limit) || Number(q.limit) < 1) return { ok: false, status: 400, error: 'bad_limit' }
    limit = Math.min(Number(q.limit), LISTING_CHANNELS_MAX_LIMIT)
  }
  let since: number | null = null
  if (q.since) {
    since = Date.parse(q.since)
    if (!Number.isFinite(since)) return { ok: false, status: 400, error: 'bad_since' }
  }
  const rows = await fetchRows(cursor, since, limit + 1)
  const more = rows.length > limit
  const page = rows.slice(0, limit)
  const last = page[page.length - 1]
  return {
    ok: true,
    body: {
      schemaVersion: LISTING_CHANNELS_SCHEMA,
      generatedAt: new Date(q.now).toISOString(),
      definitions: {
        eligible: 'eno.vn would include the listing in that channel under its own rules, right now',
        offered: 'the channel presents the unit as available right now; false for a sold or withdrawn unit',
        revision: 'a digest of the title, price, currency, unit, condition, status, category, photo count and description',
        notAcceptance: 'eligible never means a destination accepted the item or shows it, and a fetch never means it appears in an answer',
      },
      listings: page.map(listingChannels),
      page: { limit, nextCursor: more && last ? encodeCursor({ t: new Date(last.updatedAt).getTime(), id: last.id }) : null },
    },
  }
}

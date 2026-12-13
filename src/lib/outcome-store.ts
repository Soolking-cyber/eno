// SQL for outcome sessions (task 08). Raw SQL on two NEW tables (scripts/outcome-sessions-ddl.mjs); no Prisma model, no schema.prisma edit.
// Capture side: insertSession / insertAction / purgeSession. Export side: loadCohortInput. The `Sql` seam lets tests use a fake.
import { db } from './db'
import type { CohortInput, ConversationClaim, ListingClaim, SessionRow } from './outcome-cohorts'
import type { ListingEvent, MessageEvent, SellerReply, ListingState } from './outcome-contract'

export type Sql = {
  query<T = Record<string, unknown>>(text: string, params?: unknown[]): Promise<T[]>
  exec(text: string, params?: unknown[]): Promise<number>
}

export const prismaSql: Sql = {
  query: (text, params = []) => db.$queryRawUnsafe(text, ...params) as Promise<never[]>,
  exec: (text, params = []) => db.$executeRawUnsafe(text, ...params),
}

export const SID_RE = /^[A-Za-z0-9_-]{16,40}$/

export async function insertSession(sql: Sql, s: { id: string; channel: string; family: string; lang: string; market: string }): Promise<boolean> {
  const n = await sql.exec(
    `INSERT INTO outcome_session (id, channel, family, lang, market) VALUES ($1,$2,$3,$4,$5) ON CONFLICT (id) DO NOTHING`,
    [s.id, s.channel, s.family, s.lang, s.market],
  )
  return n > 0
}

/** Withdrawn consent: the session and (cascade) its actions are DELETED, not flagged. */
export async function purgeSession(sql: Sql, id: string): Promise<void> {
  await sql.exec(`DELETE FROM outcome_session WHERE id = $1`, [id])
}

/**
 * Account-level withdrawal: also delete every session that owns an action tied to this profile (as the thread's buyer or the seller's owner).
 * `erasing` (account deletion) also takes other people's records of a contact with this person's shop: the shop's threads go with the
 * account, and a record left with a dead thread id could never be found again, not even when its buyer deletes their own account.
 */
export async function purgeProfileSessions(sql: Sql, profileId: string, erasing = false): Promise<void> {
  await sql.exec(
    `DELETE FROM outcome_session WHERE id IN (
       SELECT a.session_id FROM outcome_action a
       WHERE a.seller_id IN (SELECT id FROM "Seller" WHERE "ownerId" = $1::uuid)
          OR a.conversation_id IN (SELECT id FROM "Conversation" WHERE "buyerProfileId" = $1::uuid)${erasing ? `
          OR a.conversation_id IN (SELECT c.id FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE s."ownerId" = $1::uuid)` : ''})`,
    [profileId],
  )
}

/** Retention: sessions (and by cascade their actions and journey events) older than 28 weeks are deleted. Runs whether or not capture is on; a no-op when the tables do not exist. */
export const OUTCOME_RETENTION_WEEKS = 28
export async function purgeExpiredOutcomeSessions(sql: Sql): Promise<number> {
  // ⛔ NOT behind OUTCOME_SESSIONS: retention must keep running after capture is switched off, or rows outlive the stated 28 weeks.
  try {
    return await sql.exec(`DELETE FROM outcome_session WHERE started_at < now() - interval '${OUTCOME_RETENTION_WEEKS} weeks'`)
  } catch (e) {
    if ((e as { meta?: { code?: string }; code?: string })?.meta?.code === '42P01' || /outcome_session.*does not exist|relation .* does not exist/i.test(String((e as Error)?.message))) return 0
    throw e
  }
}

export async function sessionStartedAt(sql: Sql, id: string): Promise<number | null> {
  const r = await sql.query<{ t: Date }>(`SELECT started_at AS t FROM outcome_session WHERE id = $1`, [id])
  return r[0] ? new Date(r[0].t).getTime() : null
}

export async function insertAction(sql: Sql, a: { sessionId: string; kind: 'listing' | 'contact'; listingId: string; conversationId?: string | null; sellerId?: string | null }): Promise<void> {
  await sql.exec(
    `INSERT INTO outcome_action (session_id, kind, listing_id, conversation_id, seller_id) VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING`,
    [a.sessionId, a.kind, a.listingId, a.conversationId ?? null, a.sellerId ?? null],
  )
}

const MAX_ROWS = 200_000

function listingState(verified: boolean, status: string): ListingState {
  if (status === 'removed') return 'removed'
  if (!verified) return 'held'
  if (status === 'active' || status === 'sold' || status === 'expired' || status === 'stale') return 'public'
  return 'held' // hidden / unknown: cannot prove it was ever public: not counted
}

/** Load everything aggregateCells needs for sessions started in [from, toExclusive). Bounded; read-only. */
export async function loadCohortInput(sql: Sql, range: { from: number; toExclusive: number; now: number }): Promise<CohortInput> {
  const sRows = await sql.query<{ id: string; t: Date; channel: string; family: string; lang: string; market: string }>(
    `SELECT id, started_at AS t, channel, family, lang, market FROM outcome_session WHERE started_at >= $1 AND started_at < $2 ORDER BY started_at LIMIT ${MAX_ROWS}`,
    [new Date(range.from), new Date(range.toExclusive)],
  )
  const sessions: SessionRow[] = sRows.map((r) => ({ id: r.id, startedAt: new Date(r.t).getTime(), channel: r.channel, family: r.family, lang: r.lang, market: r.market }))
  if (!sessions.length) return { sessions, listingClaims: [], sellerListings: [], conversationClaims: [], now: range.now }
  const ids = sessions.map((s) => s.id)

  const aRows = await sql.query<{ session_id: string; kind: string; listing_id: string; conversation_id: string | null; seller_id: string | null; t: Date }>(
    `SELECT session_id, kind, listing_id, conversation_id, seller_id, initiated_at AS t FROM outcome_action WHERE session_id = ANY($1::text[]) LIMIT ${MAX_ROWS}`,
    [ids],
  )
  const listingClaims: ListingClaim[] = aRows.filter((a) => a.kind === 'listing' && a.seller_id).map((a) => ({ sessionId: a.session_id, initiatedAt: new Date(a.t).getTime(), listingId: a.listing_id, sellerId: a.seller_id as string }))

  // Seller history for "first": all listings of the claiming sellers.
  const sellerIds = [...new Set(listingClaims.map((c) => c.sellerId))]
  const sellerListings: ListingEvent[] = []
  if (sellerIds.length) {
    const l = await sql.query<{ id: string; sellerId: string; createdAt: Date; verified: boolean; status: string }>(
      `SELECT id, "sellerId", "createdAt", verified, status FROM "Listing" WHERE "sellerId" = ANY($1::text[]) LIMIT ${MAX_ROWS}`,
      [sellerIds],
    )
    for (const r of l) sellerListings.push({ sellerId: r.sellerId, listingId: r.id, publicAt: new Date(r.createdAt).getTime(), state: listingState(r.verified, r.status) })
  }

  // Conversations: the buyer-listing thread, its messages, the seller's replies.
  const convClaims = aRows.filter((a) => a.kind === 'contact' && a.conversation_id)
  const conversationClaims: ConversationClaim[] = []
  if (convClaims.length) {
    const cids = [...new Set(convClaims.map((a) => a.conversation_id as string))]
    const convs = await sql.query<{ id: string; listingId: string; buyerProfileId: string; sellerId: string; sellerProfileId: string | null; ownerId: string | null }>(
      `SELECT c.id, c."listingId", c."buyerProfileId", c."sellerId", c."sellerProfileId", s."ownerId" FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE c.id = ANY($1::text[])`,
      [cids],
    )
    const msgs = await sql.query<{ id: string; conversationId: string; senderProfileId: string; body: string; kind: string; createdAt: Date }>(
      `SELECT id, "conversationId", "senderProfileId", body, kind, "createdAt" FROM "Message" WHERE "conversationId" = ANY($1::text[]) AND "deletedAt" IS NULL ORDER BY "createdAt" LIMIT ${MAX_ROWS}`,
      [cids],
    )
    const byConv = new Map<string, typeof msgs>()
    for (const m of msgs) { if (!byConv.has(m.conversationId)) byConv.set(m.conversationId, []); byConv.get(m.conversationId)!.push(m) }
    const convById = new Map(convs.map((c) => [c.id, c]))
    for (const a of convClaims) {
      const c = convById.get(a.conversation_id as string)
      if (!c || !c.listingId) continue
      const seller = c.sellerProfileId ?? c.ownerId
      const all = byConv.get(c.id) ?? []
      const messages: MessageEvent[] = all
        .filter((m) => m.senderProfileId === c.buyerProfileId)
        .map((m) => ({ messageId: m.id, conversationId: c.id, buyerId: c.buyerProfileId, sellerId: c.ownerId ?? c.sellerId, listingId: c.listingId, deliveredAt: new Date(m.createdAt).getTime() }))
      if (!messages.length) messages.push({ messageId: `none:${c.id}`, buyerId: c.buyerProfileId, sellerId: c.ownerId ?? c.sellerId, listingId: c.listingId, deliveredAt: null })
      const replies: SellerReply[] = all
        .filter((m) => seller && m.senderProfileId === seller)
        .map((m) => ({ at: new Date(m.createdAt).getTime(), body: m.body, kind: m.kind }))
      conversationClaims.push({ sessionId: a.session_id, initiatedAt: new Date(a.t).getTime(), messages, replies, qualification: null })
    }
  }
  return { sessions, listingClaims, sellerListings, conversationClaims, now: range.now }
}

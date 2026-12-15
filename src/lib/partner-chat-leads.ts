import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { ENO_OWN_STORE, partnerInboxSellers } from '@/lib/partner-inbox'
import { blockedConversationIds } from '@/lib/user-blocks'

/**
 * THE PARTNER LEADS EXPORT FOR REACH (owner, 2026-12-15: "reach app needs to track the partner leads whenever someone texts our
 * partners the reach app should get the user info and create trello like page where our admins could track progress …").
 *
 * One row per ENQUIRY a person makes to a partner shop (the roster of partner-inbox.ts, eno's own store left out: it earns no
 * commission): their first message in a chat, and again whenever they write after 30 days of quiet in it (a chat is one per listing
 * and person, so someone coming back months later is a new enquiry — opus review 2026-12-15). Who wrote (name, email, the verified
 * phone if the account has one, language), to which shop, about which listing, and when. Reach (eno's own staff tool) files them as
 * leads its team follows up. The key is the chat's id for its first enquiry and `<chat id>:<id of its first message>` after that
 * (a message id, never a count, so a later deletion cannot make one return's key another's — opus gate 2026-12-15). A message
 * deleted from the middle of a chat can still make a long gap that reads as a return: at worst one extra card on the board.
 * ⛔ NEVER MESSAGE TEXT, AND NO LINK INTO THE CHAT: the owner's 2026-11-12 "Counter only, no reading" still stands for the chats
 * themselves (several of these shops are eno-held logins); the team follows up with the shop and the person. ⛔ /privacy says exactly this ("Enquiries to partner shops"),
 * and how long Reach keeps it; a field added here is a /privacy change first.
 * Left out: chats the shop's owner blocked (the shop's own inbox hides them — unread.ts), people who blocked the shop or its owner
 * (SellerBlock / ForumUserBlock), and anyone who owns a rostered shop or
 * writes from an eno address (eno's staff trying a chat out).
 *
 * Paged by (first message time, key). A message's time is set before it commits, so a row can appear just behind a page already
 * read: Reach re-reads the last 10 minutes on every run and files each key once (app/api/_partner-leads.ts in Reach).
 * ⛔ NOTHING BEFORE PARTNER_LEADS_FROM (the route's): people who wrote before /privacy said this are never exported.
 */
export type PartnerLead = {
  /** The enquiry's key: the chat's id, then `<chat id>:<message id>` for each return after 30 days of quiet. */
  conversationId: string
  firstAt: string
  shop: { handle: string; sellerId: string; name: string }
  buyer: { id: string; name: string | null; email: string | null; phone: string | null; locale: string | null }
  listing: { id: string; title: string; url: string } | null
}

export const MAX_PAGE = 200
/** A person writing again after this much quiet in the same chat is a new enquiry. */
export const QUIET_DAYS = 30
/**
 * The earliest enquiry ever exported, whatever PARTNER_LEADS_FROM says (opus gate 2026-12-15). The owner chose a backfill of the
 * last 30 days on 2026-12-15 ("4 backfill"), when /privacy's "Enquiries to partner shops" was due to go live; Reach is eno's own
 * tool (owner: "same company"). A FIXED date, deliberately not derived from PRIVACY_TEXT_PUBLISHED: a later privacy change must
 * not move it, and a deploy that slips a day or two does not re-date it. ⛔ Moving it earlier is the owner's call.
 */
export const NOTICE_FROM = new Date('2026-11-15T00:00:00+07:00')
const STAFF_EMAIL = /@eno\.(vn|forum)$/i

type Row = {
  id: string; chat_id: string; first_at: string; seller_id: string; listing_id: string | null; title: string | null
  buyer_id: string; display_name: string | null; email: string | null; phone: string | null; locale: string | null
}

const origin = () => (process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn').replace(/\/$/, '')

export async function partnerLeadsAfter(after: Date, afterId: string, limit: number): Promise<{ leads: PartnerLead[]; next: { after: string; afterId: string } | null }> {
  const sellers = (await partnerInboxSellers()).filter((s) => s.handle?.handle !== ENO_OWN_STORE)
  if (!sellers.length) return { leads: [], next: null }
  const owners = sellers.map((s) => s.ownerId).filter((x): x is string => !!x)
  const blocked = (await Promise.all(owners.map((o) => blockedConversationIds(o)))).flat()
  const take = Math.max(1, Math.min(MAX_PAGE, Math.floor(limit) || MAX_PAGE))
  // Timestamps are stored as UTC wall time (timestamp(3) without zone): they come out as UTC text, and the cursor goes back in as that
  // same text (a zone in the input is ignored for a timestamp without zone), so a page boundary is exact to the millisecond.
  const rows = await db.$queryRaw<Row[]>(Prisma.sql`
    WITH msgs AS (
      SELECT c.id AS chat_id, m.id AS msg_id, m."createdAt" AS at, lag(m."createdAt") OVER (PARTITION BY c.id ORDER BY m."createdAt", m.id) AS prev
        FROM "Conversation" c
        JOIN "Message" m ON m."conversationId" = c.id AND m."senderProfileId" = c."buyerProfileId"
       WHERE c."sellerId" = ANY(${sellers.map((s) => s.id)}::text[])
    ), starts AS (
      SELECT chat_id, msg_id, at AS first_at, row_number() OVER (PARTITION BY chat_id ORDER BY at, msg_id) AS n
        FROM msgs WHERE prev IS NULL OR at - prev > make_interval(days => ${QUIET_DAYS}::int)
    ), f AS (
      SELECT CASE WHEN n = 1 THEN chat_id ELSE chat_id || ':' || msg_id END AS id, chat_id, first_at FROM starts
    )
    SELECT f.id, f.chat_id, to_char(f.first_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS first_at, c."sellerId" AS seller_id, c."listingId" AS listing_id, l.title,
           p.id::text AS buyer_id, p."displayName" AS display_name, p.email, p.phone, p.locale
      FROM f
      JOIN "Conversation" c ON c.id = f.chat_id
      JOIN "Profile" p ON p.id = c."buyerProfileId"
      LEFT JOIN "Listing" l ON l.id = c."listingId"
     WHERE (f.first_at, f.id) > (${after.toISOString()}::timestamp, ${afterId}::text)
       AND NOT (c.id = ANY(${blocked}::text[]))
       -- …and anyone who blocked the shop or its owner: the team must not chase a person who said no (opus gate 2026-12-15)
       AND NOT EXISTS (SELECT 1 FROM "SellerBlock" sb WHERE sb."blockerProfileId" = c."buyerProfileId" AND sb."sellerId" = c."sellerId")
       AND NOT EXISTS (SELECT 1 FROM "ForumUserBlock" ub WHERE ub."blockerProfileId" = c."buyerProfileId" AND ub."blockedProfileId" = c."sellerProfileId")
       AND NOT (p.id = ANY(${owners}::uuid[]))
       AND (p.email IS NULL OR p.email !~* ${STAFF_EMAIL.source})
     ORDER BY f.first_at, f.id
     LIMIT ${take}`)
  const shop = new Map(sellers.map((s) => [s.id, { handle: s.handle?.handle ?? '', sellerId: s.id, name: s.name }]))
  const base = origin()
  const leads = rows.map((r): PartnerLead => ({
    conversationId: r.id,
    firstAt: r.first_at,
    shop: shop.get(r.seller_id)!,
    buyer: { id: r.buyer_id, name: r.display_name, email: r.email, phone: r.phone, locale: r.locale },
    listing: r.listing_id ? { id: r.listing_id, title: r.title ?? '', url: `${base}/listings/${r.listing_id}` } : null,
  }))
  const last = rows[rows.length - 1]
  return { leads, next: rows.length === take && last ? { after: last.first_at, afterId: last.id } : null }
}

/** Which of these accounts no longer exist (deleted): Reach then removes what it holds about them (/privacy's promise). */
export async function goneBuyers(ids: string[]): Promise<string[]> {
  const asked = askedIds(ids)
  if (!asked.length) return []
  const found = await db.profile.findMany({ where: { id: { in: asked } }, select: { id: true } })
  const alive = new Set(found.map((p) => p.id.toLowerCase()))
  return asked.filter((x) => !alive.has(x))
}

const askedIds = (ids: string[]) => {
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
  return [...new Set(ids.filter((x) => typeof x === 'string' && uuid.test(x)).map((x) => x.toLowerCase()))].slice(0, 5000)
}

/**
 * Which of these people have since blocked a partner shop or its owner, or been blocked by the shop's owner: Reach drops their lead
 * for that shop, as it does for a
 * deleted account — the team never chases someone who said no after the lead was taken (opus gate 2026-12-15). New enquiries from
 * them are never exported in the first place (the query above).
 */
export async function blockedPairs(ids: string[]): Promise<{ buyerId: string; sellerId: string }[]> {
  const asked = askedIds(ids)
  if (!asked.length) return []
  const sellers = (await partnerInboxSellers()).filter((s) => s.handle?.handle !== ENO_OWN_STORE)
  if (!sellers.length) return []
  const byOwner = new Map<string, string[]>()
  for (const s of sellers) if (s.ownerId) byOwner.set(s.ownerId, [...(byOwner.get(s.ownerId) ?? []), s.id])
  const owners = [...byOwner.keys()]
  const [shops, people] = await Promise.all([
    db.sellerBlock.findMany({ where: { blockerProfileId: { in: asked }, sellerId: { in: sellers.map((s) => s.id) } }, select: { blockerProfileId: true, sellerId: true } }),
    owners.length
      ? db.forumUserBlock.findMany({
          where: { OR: [{ blockerProfileId: { in: asked }, blockedProfileId: { in: owners } }, { blockerProfileId: { in: owners }, blockedProfileId: { in: asked } }] },
          select: { blockerProfileId: true, blockedProfileId: true },
        })
      : Promise.resolve([]),
  ])
  const out = new Map<string, { buyerId: string; sellerId: string }>()
  for (const b of shops) out.set(`${b.blockerProfileId}|${b.sellerId}`, { buyerId: b.blockerProfileId.toLowerCase(), sellerId: b.sellerId })
  for (const b of people) {
    // Either way round: the person blocked the owner, or the owner blocked the person.
    const [buyer, owner] = byOwner.has(b.blockedProfileId) ? [b.blockerProfileId, b.blockedProfileId] : [b.blockedProfileId, b.blockerProfileId]
    for (const sellerId of byOwner.get(owner) ?? []) out.set(`${buyer}|${sellerId}`, { buyerId: buyer.toLowerCase(), sellerId })
  }
  return [...out.values()]
}

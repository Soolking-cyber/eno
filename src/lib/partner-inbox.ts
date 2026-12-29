import { db } from '@/lib/db'
import { enoRunPartnerWhere, isEnoRunPartner } from '@/lib/eno-run-partners'
import { liveForSeller } from '@/lib/unread'
import { blockedConversationIds } from '@/lib/user-blocks'

/**
 * ⚠️ 2026-12-15 THE OWNER WIDENED THIS FOR LEADS ("reach app should get the user info"): who wrote to which shop, about which listing,
 * now leaves through src/lib/partner-chat-leads.ts (its own token and switch, and its own /privacy paragraph). THIS module still sends
 * a number only, and still no message text leaves either.
 *
 * THE PARTNER SHOPS' UNREAD CHATS — COUNTED, NEVER READ (owner, 2026-11-12: "if customer messages any of the shops it gets
 * notified so admins can check inbox messages for all partner shops from one place"; asked whether eno's team may read those
 * chats, the owner chose "Counter only, no reading").
 *
 * Per partner shop: how many of its conversations hold messages the shop has not read, and how many messages that is — the
 * shop's own unread counters (Conversation.sellerUnread), exactly as its inbox shows them. ⛔ NO MESSAGE TEXT, NO CUSTOMER, NO
 * CONVERSATION ID, NO TIME ever leaves this module: the partner reads and answers in its own account; the team only sees that
 * a shop has chats to answer. A per-shop count identifies no customer and discloses no message, which is why it needed no
 * /privacy change (owner's choice; codex plan review 2026-11-12 asked, answered here).
 * ⚠️ "Unread", not "unanswered": opening a chat clears its count without a reply (conversations/[id] GET), and a recalled
 * message leaves the counter as it was (the inbox's own rule).
 *
 * ⛔ THE ROSTER IS THE OWNER'S FIVE SHOPS, BY HANDLE — the identity the partner strip (partner-strip.ts) and the import scripts
 * (import-blvck.ts, import-saigonmoving.ts) already use. Not `officialPartner`: that flag also covers other partners (CellphoneS
 * — scripts/set-official-partner.mjs), and the owner named these five. A handle that no longer resolves drops its row (the page
 * lists what it found, so a missing shop shows as missing).
 * ⛔ A HANDLE CAN BE RENAMED AND RE-CLAIMED (POST /api/handle; handle.ts claimHandle frees the old one — opus review 2026-11-12):
 * so a partner handle counts only on an `officialPartner` seller, a flag eno alone sets — an impostor that takes a freed "goplus"
 * is never counted. ENO Trading is eno's own account (its handle changes only if eno changes it).
 */
export const PARTNER_INBOX_HANDLES = [
  'goplus', 'blvck', 'saigonmoving', 'vietkite', 'eno-trading',
  // The car rental partners (owner, 2026-11-17; src/lib/car-partners.ts): official, chat-only, eno-held logins. Counted here by
  // handle like the owned partners above — NOT pinned in eno-run-partners.ts, whose pair also opens the AccessTrade paths.
  'karplus', 'carbi', 'ankhanhtravel', 'quehuong',
  // The work permit + TRC partner (owner, 2026-11-18): official, chat-only, an eno-held login like the car partners.
  'evisasaigon',
  // The rental agency partner (owner, 2026-11-18; scripts/import-saigoncribs.ts): official, chat-only, an eno-held login.
  'saigoncribs',
  // The motorbike rental partners (owner, 2026-11-22; src/lib/moto-partners.ts): official, chat-only, eno-held logins.
  'theextramile', 'saigonscootercentre',
  // …and HIMOTO in Hà Nội (owner, 2026-11-30), the same shape.
  'himoto',
  // …and Dung Motorbikes in District 4 (owner, 2026-12-25), the same shape.
  'dungmotorbikes',
  // …and Xe Tốt Xuân Hạnh in Phú Nhuận (owner, 2026-12-29), the same shape.
  'xetotxuanhanh',
  // …and Phuong Nam Motobike in Hà Nội (owner, 2026-12-29): official, chat-only, on the shop's OWN account.
  'phuong-nam-motobike',
  // The housing agencies (owner, 2026-11-22; src/lib/housing-partners.ts): official, chat-only, eno-held logins.
  'alphahousing', 'housingsaigon',
  // Central Vietnam Realty (owner, 2026-11-23; src/lib/housing-partners.ts): official, chat-only, an eno-held login.
  'cvr',
  // HAGA Smartech (owner, 2026-11-25; src/lib/haga-partner.ts): repairs and used devices, official, chat-only, an eno-held login.
  'hagasmartech',
  // Ô Tô Lướt Sài Gòn (owner, 2026-12-07; src/lib/otoluot-partner.ts): a used-car showroom, official, chat-only, an eno-held login.
  'otoluotsaigon',
  // JHouse (owner, 2026-11-25; src/lib/housing-partners.ts): official, chat-only, an eno-held login.
  'jhouse',
  // FPT Telecom (owner, 2026-11-27; src/lib/fpt-internet-partner.ts): home internet, official, chat-only, an eno-held login —
  // eno's staff answer here and hand the lead to FPT.
  'fpttelecom',
  // Premier Realty (owner, 2026-12-24; src/lib/premier-realty.ts): apartments for sale, official, chat-only, an eno-held login.
  'premierrealty',
] as const
export const ENO_OWN_STORE = 'eno-trading'

export type PartnerInboxShop = {
  sellerId: string
  name: string
  handle: string
  /** Conversations holding at least one message the shop has not read. */
  unreadChats: number
  /** The shop's unread messages across them (the inbox's own counter). */
  unreadMessages: number
}

export type PartnerInbox = { shops: PartnerInboxShop[]; unreadChats: number; unreadMessages: number }

/**
 * Whether a storefront is on this roster: a rostered handle that is an official partner (or eno's own store), or a pinned
 * eno-run pair. THE ONE PREDICATE — the counts below and the partner welcome (src/lib/partner-welcome.ts) both read it, so
 * "the shops eno's admins answer" never means two different lists.
 */
export function isPartnerInboxSeller(
  s: { id: string; ownerId: string | null; officialPartner: boolean; handle: { handle: string } | null } | null | undefined,
): boolean {
  if (!s) return false
  const h = s.handle?.handle
  const rostered = !!h && (PARTNER_INBOX_HANDLES as readonly string[]).includes(h)
  return (rostered && (s.officialPartner || h === ENO_OWN_STORE)) || isEnoRunPartner(s)
}

/** The roster's storefronts as they stand (isPartnerInboxSeller): the counts below and the chat-leads export (partner-chat-leads.ts) read this. */
export async function partnerInboxSellers() {
  // edition-lint-allow: the owner's partner shops, shown to admins only — never offered to anyone.
  const found = await db.seller.findMany({
    // …and the storefronts eno itself runs (CellphoneS, Điện Thoại Vui — owner 2026-11-14: "make sure the are added to …
    // inbox message checker"), by their PINNED (seller, owner) pair (src/lib/eno-run-partners.ts), never by a handle.
    where: { OR: [{ handle: { handle: { in: [...PARTNER_INBOX_HANDLES] } } }, ...enoRunPartnerWhere()] },
    select: { id: true, name: true, ownerId: true, officialPartner: true, handle: { select: { handle: true } } },
  })
  return found.filter(isPartnerInboxSeller)
}

export async function partnerInboxCounts(): Promise<PartnerInbox> {
  const sellers = await partnerInboxSellers()
  const shops = await Promise.all(sellers.map(async (s): Promise<PartnerInboxShop> => {
    // The shop's own inbox hides threads with people its owner blocked (unread.ts, App Store gate `ugc-safety`): so does this.
    const hiddenByBlock = s.ownerId ? await blockedConversationIds(s.ownerId) : []
    const where = { AND: [{ sellerId: s.id, sellerUnread: { gt: 0 } }, liveForSeller(), hiddenByBlock.length ? { id: { notIn: hiddenByBlock } } : {}] }
    const agg = await db.conversation.aggregate({ where, _count: { _all: true }, _sum: { sellerUnread: true } })
    return { sellerId: s.id, name: s.name, handle: s.handle?.handle ?? '', unreadChats: agg._count._all, unreadMessages: agg._sum.sellerUnread ?? 0 }
  }))
  // The owner's order (the roster's), so the page reads the same on every load; the counts carry the urgency.
  // The eno-run partners (no roster handle) come after the five, in the pinned order.
  const rank = (s: PartnerInboxShop) => { const i = PARTNER_INBOX_HANDLES.indexOf(s.handle as never); return i >= 0 ? i : PARTNER_INBOX_HANDLES.length }
  shops.sort((a, b) => rank(a) - rank(b))
  return {
    shops,
    unreadChats: shops.reduce((n, s) => n + s.unreadChats, 0),
    unreadMessages: shops.reduce((n, s) => n + s.unreadMessages, 0),
  }
}

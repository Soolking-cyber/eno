import 'server-only'
import crypto from 'crypto'
import { after } from 'next/server'
import { z } from 'zod'
import { db } from '@/lib/db'
import { Prisma, type ProductOrder } from '@/generated/prisma/client'
import { rateLimit } from '@/lib/ratelimit'
import { sendPushToProfile } from '@/lib/push'
import { SITE_NAME } from '@/lib/edition'
import { logError } from '@/lib/log'
import { adminEmails } from '@/lib/admin'
import { sendMail } from '@/lib/mail'
import { formatMoneyFull } from '@/lib/vnd'
import { normalizePhone } from '@/lib/phone'
import { bankConfig, bankQr } from '@/lib/ads/bank-config'
import { partnerReturnPolicy } from '@/lib/partner-return-policies'
import { BUY_NOW_SHOPS, buyNowEligible, orderPagePath, priceVnd } from './eligibility'
import { TRANSITIONS, type AdminAction } from './transitions'

export { ADMIN_ACTIONS, type AdminAction } from './transitions'

// ── "Buy now" orders (owner, 2026-12-01) ─────────────────────────────────────────────────────────────────────────────────
//
// A SIGNED-IN buyer picks a partner shop's product (eligibility.ts), gives a name, phone and delivery address, and gets a
// VietQR for the exact amount with the order's reference as the memo. The money goes to the RECEIVER snapshotted on the order
// — today ENO's own ACB account (the ads account, bank-config.ts bankConfig; owner: "currently set our acb as receiver for each
// product, later on each store will set up their bank"). An admin matches the transfer on the statement by its reference AND
// the payer's name and presses Mark paid (Admin › Orders); staff call the buyer, buy the item from the store for them (Mark
// ordered), the store delivers (shipped, delivered). Cancelled after payment → refunded in full to the account it came from.
//
// ⛔ SIGNED IN, NEVER A GUEST (plan review, 2026-12-01): a guest order page needs a secret in its URL (which analytics would
// carry off), lets anyone who types a victim's phone reach their order, and turns an unauthenticated form into an alert and
// email relay. An order belongs to one Profile; only that buyer and eno's admins can open it.
// ⛔ MONEY RULES
//   · The amount on the QR is the ORDER's amountVnd, fixed at creation from the listing's price then (and refused when it no
//     longer matches the price the buyer was shown) — never re-read later.
//   · The QR is drawn only while the order waits for a transfer (and not past expiresAt): a cancelled or lapsed order shows no
//     QR. A transfer that still arrives is matched by hand: Mark paid works on a lapsed or buyer-cancelled order too, so money
//     is never stranded.
//   · Every state change is a CONDITIONAL update (`where status = <from>`): two admins, or an admin and the buyer, never both win.
//   · Mark paid needs the payer's name as the statement shows it, and Refunded goes only to the account the money came from
//     (triangulation fraud: a scammer orders to his own address and has a victim pay the reference — the name mismatch is the
//     tell, and a refund to a new account would launder it).

/** The order reference: "ENODH" (đơn hàng) + 6 symbols. Distinct from the ads' "ENOAD" even when a bank strips the space. */
export const ORDER_REFERENCE_RE = /^ENODH [A-HJ-NP-Z2-9]{6}$/
const REF_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789'
/** How long an order waits for its transfer. */
export const ORDER_PAY_HOURS = 48
/** Orders per buyer per day, and unpaid ones open at once. */
const ORDERS_PER_DAY = 5
const OPEN_PER_BUYER = 3

export type OrderStatus = 'awaiting_transfer' | 'expired' | 'paid' | 'ordered' | 'shipped' | 'delivered' | 'cancelled' | 'refunded'
export type OrderSource = 'web' | 'mcp'

/** What a buyer gives on the checkout form. */
export const buyerSchema = z.object({
  name: z.string().trim().min(2).max(80),
  phone: z.string().trim().min(8).max(20),
  address: z.string().trim().min(8).max(300),
  note: z.string().trim().max(300).optional(),
})
export type BuyerInput = z.infer<typeof buyerSchema>

/** A Vietnamese phone number in E.164 (+84 and 9–10 digits), or null. */
export function buyerPhone(raw: string): string | null {
  const e164 = normalizePhone(raw)
  return /^\+84\d{9,10}$/.test(e164) ? e164 : null
}

function newReference(): string {
  let out = ''
  for (const b of crypto.randomBytes(6)) out += REF_ALPHABET[b & 31]
  return `ENODH ${out}`
}

type Row = Prisma.ProductOrderGetPayload<object>

/** The status a reader sees: a waiting order past its time is "expired" (computed, never written — nothing sweeps). */
export function orderStatus(o: Pick<Row, 'status' | 'expiresAt'>, now: Date = new Date()): OrderStatus {
  if (o.status === 'awaiting_transfer' && o.expiresAt.getTime() <= now.getTime()) return 'expired'
  return o.status as OrderStatus
}

export type OrderView = {
  id: string
  reference: string
  status: OrderStatus
  title: string
  image: string | null
  listing_id: string
  store: string
  return_policy_url: string | null
  amount_vnd: number
  created_at: string
  expires_at: string
  payer_paid_at: string | null
  /** Only while the order waits for its transfer. */
  pay: { bank: string; account_name: string; account_number: string; reference: string; qr_svg: string | null } | null
  delivery: { name: string; phone: string; address: string; note: string | null }
  timeline: { paid_at: string | null; ordered_at: string | null; shipped_at: string | null; delivered_at: string | null; cancelled_at: string | null; refunded_at: string | null }
}

const iso = (d: Date | null | undefined): string | null => (d ? d.toISOString() : null)
const storeOf = (sellerId: string): string => BUY_NOW_SHOPS[sellerId] ?? partnerReturnPolicy(sellerId)?.name ?? ''

function bankName(bin: string): string {
  const cfg = bankConfig()
  if (cfg && cfg.bin === bin) return cfg.bankName
  return bin === '970416' ? 'ACB' : bin
}

export function orderView(o: Row, now: Date = new Date()): OrderView {
  const status = orderStatus(o, now)
  const bank = bankName(o.receiverBin)
  const qr = status === 'awaiting_transfer'
    ? bankQr({ bin: o.receiverBin, bankName: bank, account: o.receiverAccount, accountName: o.receiverName }, o.amountVnd, o.reference)
    : null
  return {
    id: o.id,
    reference: o.reference,
    status,
    title: o.title,
    image: o.imageUrl,
    listing_id: o.listingId,
    store: storeOf(o.sellerId),
    return_policy_url: partnerReturnPolicy(o.sellerId)?.url ?? null,
    amount_vnd: o.amountVnd,
    created_at: o.createdAt.toISOString(),
    expires_at: o.expiresAt.toISOString(),
    payer_paid_at: iso(o.payerPaidAt),
    pay: status === 'awaiting_transfer'
      ? { bank, account_name: o.receiverName, account_number: o.receiverAccount, reference: o.reference, qr_svg: qr?.svg ?? null }
      : null,
    delivery: { name: o.buyerName, phone: o.buyerPhone, address: o.address, note: o.note },
    timeline: { paid_at: iso(o.paidAt), ordered_at: iso(o.orderedAt), shipped_at: iso(o.shippedAt), delivered_at: iso(o.deliveredAt), cancelled_at: iso(o.cancelledAt), refunded_at: iso(o.refundedAt) },
  }
}

/**
 * Who receives the transfer for this shop's goods. Today ENO's own ACB account for every partner shop (owner, 2026-12-01);
 * when a store sets up its own bank, its account goes here and the QR names it instead. Null: nothing can be sold.
 */
export function checkoutReceiver(_sellerId: string): { bin: string; account: string; name: string } | null {
  const cfg = bankConfig()
  return cfg ? { bin: cfg.bin, account: cfg.account, name: cfg.accountName } : null
}

/** What the checkout page shows before an order exists: the item as it can be bought now. */
export type BuyNowItem = { listing_id: string; title: string; image: string | null; amount_vnd: number; store: string; return_policy_url: string | null }

const LISTING_SELECT = {
  id: true, title: true, price: true, currency: true, images: true, listingType: true, verified: true, status: true, sellerId: true,
  affiliateUrl: true, category: { select: { slug: true } },
} as const

async function buyableListing(listingId: string) {
  if (!listingId || listingId.length > 64) return null
  // edition-lint-allow: one listing by id, to price and snapshot an order for it; the eligibility rule decides the rest.
  const l = await db.listing.findUnique({ where: { id: listingId }, select: LISTING_SELECT })
  if (!l || !buyNowEligible({ ...l, categorySlug: l.category?.slug })) return null
  let image: string | null = null
  try { image = (JSON.parse(l.images || '[]') as unknown[]).find((u): u is string => typeof u === 'string') ?? null } catch { image = null }
  return { id: l.id, title: l.title, image, amount: priceVnd(l.price), sellerId: l.sellerId }
}

/** The item as it can be bought now, or null (not a Buy now listing, or no longer live). */
export async function buyNowItem(listingId: string): Promise<BuyNowItem | null> {
  const l = await buyableListing(listingId)
  if (!l || !checkoutReceiver(l.sellerId)) return null
  return { listing_id: l.id, title: l.title, image: l.image, amount_vnd: l.amount, store: storeOf(l.sellerId), return_policy_url: partnerReturnPolicy(l.sellerId)?.url ?? null }
}

export type OrderRefusal = 'not_buyable' | 'unavailable' | 'rate_limited' | 'bad_phone' | 'too_many_open' | 'price_changed'
export type CreateResult = { ok: true; order: OrderView; existing?: boolean } | { ok: false; code: OrderRefusal; amount_vnd?: number }

/** Make an order for the signed-in buyer. `expectedVnd` is the price the checkout page showed them. */
export async function createProductOrder(p: {
  profileId: string
  listingId: string
  expectedVnd: number
  buyer: BuyerInput
  source: OrderSource
  lang?: 'en' | 'vi'
  now?: Date
}): Promise<CreateResult> {
  const now = p.now ?? new Date()
  const phone = buyerPhone(p.buyer.phone)
  if (!phone) return { ok: false, code: 'bad_phone' }
  const listing = await buyableListing(p.listingId)
  if (!listing) return { ok: false, code: 'not_buyable' }
  if (listing.amount !== p.expectedVnd) return { ok: false, code: 'price_changed', amount_vnd: listing.amount }
  const receiver = checkoutReceiver(listing.sellerId)
  if (!receiver) return { ok: false, code: 'unavailable' }

  const data = {
    buyerProfileId: p.profileId,
    listingId: listing.id,
    sellerId: listing.sellerId,
    title: listing.title.slice(0, 300),
    imageUrl: listing.image,
    amountVnd: listing.amount,
    buyerName: p.buyer.name,
    buyerPhone: phone,
    address: p.buyer.address,
    note: p.buyer.note || null,
    receiverBin: receiver.bin,
    receiverAccount: receiver.account,
    receiverName: receiver.name,
    status: 'awaiting_transfer',
    source: p.source,
    lang: p.lang === 'vi' ? 'vi' : 'en',
    expiresAt: new Date(now.getTime() + ORDER_PAY_HOURS * 3600_000),
  }
  // ⛔ ONE BUYER'S ORDERS ARE PLACED ONE AT A TIME (gate 2026-12-01): the duplicate check and the open-order cap read, then
  // create, so two requests at once (two tabs, a chat agent's retry) both passed them. A transaction-scoped advisory lock on
  // the buyer — the idiom of messages.ts / dispute.ts — makes the second request see the first's order.
  const res = await db.$transaction(async (tx): Promise<CreateResult & { row?: ProductOrder; fresh?: boolean }> => {
    await tx.$executeRaw`SELECT pg_advisory_xact_lock(hashtext(${`buy-order:${p.profileId}`}))`
    // The same buyer pressing again (a double tap, a second tab, back and forward): their own open order for this item —
    // with the name, phone, address and note they sent THIS time, while they have not said they paid (gate 2026-12-01: a
    // corrected address was silently dropped).
    // edition-lint-allow: the signed-in buyer's own orders.
    let open = await tx.productOrder.findMany({ where: { buyerProfileId: p.profileId, status: 'awaiting_transfer', expiresAt: { gt: now } }, orderBy: { createdAt: 'desc' } })
    // The same item at another price (the shop moved it since): an order the buyer says they paid stands — the admin sees the
    // price now before buying — and one they have not is cancelled, so two QR codes for one item are never both payable
    // (gate 2026-12-01). A transfer to the cancelled one is still matched and refunded (adminOrderAction).
    const paidAtOldPrice = open.find((o) => o.listingId === listing.id && o.amountVnd !== listing.amount && o.payerPaidAt)
    const same = open.find((o) => o.listingId === listing.id && o.amountVnd === listing.amount) ?? paidAtOldPrice
    if (!same) {
      const stale = open.filter((o) => o.listingId === listing.id && !o.payerPaidAt).map((o) => o.id)
      if (stale.length) {
        await tx.productOrder.updateMany({
          where: { id: { in: stale }, status: 'awaiting_transfer', payerPaidAt: null },
          data: { status: 'cancelled', cancelledAt: now, cancelReason: 'price_changed' },
        })
        open = open.filter((o) => !stale.includes(o.id))
      }
    }
    if (same) {
      const details = { buyerName: data.buyerName, buyerPhone: data.buyerPhone, address: data.address, note: data.note }
      if (!same.payerPaidAt && Object.entries(details).some(([k, v]) => same[k as keyof typeof details] !== v)) {
        await tx.productOrder.updateMany({ where: { id: same.id, payerPaidAt: null }, data: details })
      }
      // edition-lint-allow: the order just matched, the buyer's own.
      const row = (await tx.productOrder.findUnique({ where: { id: same.id } })) ?? same
      return { ok: true, order: orderView(row, now), existing: true }
    }
    if (open.length >= OPEN_PER_BUYER) return { ok: false, code: 'too_many_open' }
    const limit = await rateLimit('buy-order', p.profileId, ORDERS_PER_DAY, '1 d', { strict: true })
    if (!limit.success) return { ok: false, code: 'rate_limited' }
    // A reference collision (32^6 ≈ 1.07 billion) is a unique-key failure and a fresh draw, never two orders on one memo — a
    // pre-check, since a failed INSERT would abort the transaction.
    for (let attempt = 0; attempt < 5; attempt++) {
      const reference = newReference()
      // edition-lint-allow: is this memo taken?
      if (await tx.productOrder.findUnique({ where: { reference }, select: { id: true } })) continue
      const row = await tx.productOrder.create({ data: { ...data, reference } })
      return { ok: true, order: orderView(row, now), row, fresh: true }
    }
    throw new Error('product order: no free reference after 5 draws')
  })
  if (res.ok && res.fresh && res.row) {
    notifyAdmins('new', res.row)
    notifyBuyer('created', res.row)
  }
  if (!res.ok) return res
  return res.existing ? { ok: true, order: res.order, existing: true } : { ok: true, order: res.order }
}

/** One of the buyer's own orders, or null (not theirs and unknown look the same). */
export async function buyerOrder(id: string, profileId: string, now: Date = new Date()): Promise<OrderView | null> {
  if (!id || id.length > 40) return null
  // edition-lint-allow: one order, returned only to the buyer who placed it.
  const row = await db.productOrder.findFirst({ where: { id, buyerProfileId: profileId } })
  return row ? orderView(row, now) : null
}

/** The buyer's orders, newest first. */
export async function buyerOrders(profileId: string, now: Date = new Date()): Promise<OrderView[]> {
  // edition-lint-allow: the signed-in buyer's own orders.
  const rows = await db.productOrder.findMany({ where: { buyerProfileId: profileId }, orderBy: { createdAt: 'desc' }, take: 50 })
  return rows.map((r) => orderView(r, now))
}

export type BuyerActionResult = { ok: true; order: OrderView; already?: boolean } | { ok: false; code: 'not_found' | 'order_closed' }

/** "I've paid": recorded for the admins, who check the statement. Changes no status; a second press is `already`. */
export async function markPayerPaid(id: string, profileId: string, now: Date = new Date()): Promise<BuyerActionResult> {
  // edition-lint-allow: one of the signed-in buyer's own orders.
  const row = await db.productOrder.findFirst({ where: { id, buyerProfileId: profileId } })
  if (!row) return { ok: false, code: 'not_found' }
  // A LAPSED order still takes "I've paid" (gate 2026-12-01): a transfer made at 47 h and reported at 49 h must reach the
  // admins, who match it — the admin list keeps an awaiting order the buyer says they paid, however old.
  // A CANCELLED order does not (gate round 4): a claim there had no step to close it. A transfer to one is matched from the
  // bank statement by its reference and refunded (adminOrderAction 'paid' keeps it cancelled); a false claim on a lapsed
  // order is closed by an admin's Cancel, with its reason.
  if (row.status !== 'awaiting_transfer') return { ok: false, code: 'order_closed' }
  const n = await db.productOrder.updateMany({ where: { id, status: 'awaiting_transfer', payerPaidAt: null }, data: { payerPaidAt: now } })
  const fresh = await db.productOrder.findUnique({ where: { id } })
  if (!fresh) return { ok: false, code: 'not_found' }
  // Nothing recorded (the order closed between the read and the write): say so, never a silent "ok".
  if (n.count === 0 && !fresh.payerPaidAt && !fresh.paidAt) return { ok: false, code: 'order_closed' }
  if (n.count === 1) notifyAdmins('paid', fresh)
  return { ok: true, order: orderView(fresh, now), already: n.count === 0 }
}

/** The buyer cancels an order they have not said they paid (after "I've paid" the money may be on its way: they ask us). */
export async function buyerCancel(id: string, profileId: string, now: Date = new Date()): Promise<BuyerActionResult> {
  // edition-lint-allow: one of the signed-in buyer's own orders.
  const row = await db.productOrder.findFirst({ where: { id, buyerProfileId: profileId } })
  if (!row) return { ok: false, code: 'not_found' }
  const n = await db.productOrder.updateMany({
    where: { id, status: 'awaiting_transfer', payerPaidAt: null },
    data: { status: 'cancelled', cancelledAt: now, cancelReason: 'cancelled_by_buyer' },
  })
  const fresh = await db.productOrder.findUnique({ where: { id } })
  if (!fresh) return { ok: false, code: 'not_found' }
  if (n.count === 0 && !(fresh.status === 'cancelled' && fresh.cancelReason === 'cancelled_by_buyer')) return { ok: false, code: 'order_closed' }
  return { ok: true, order: orderView(fresh, now), already: n.count === 0 }
}

// ── Admin › Orders ─────────────────────────────────────────────────────────────────────────────────────────────────────

export type AdminActionResult = { ok: true; status: string } | { ok: false; code: 'not_found' | 'bad_transition' | 'not_paid' | 'note_required' }

export async function adminOrderAction(id: string, action: AdminAction, admin: string, note: string | undefined, now: Date = new Date()): Promise<AdminActionResult> {
  const t = TRANSITIONS[action]
  const text = (note ?? '').trim().slice(0, 300)
  if (t.needs && text.length < 2) return { ok: false, code: 'note_required' }
  // edition-lint-allow: eno's admin acting on one order (Admin › Orders); the route checks the admin.
  const row = await db.productOrder.findUnique({ where: { id } })
  if (!row) return { ok: false, code: 'not_found' }
  if (!t.from.includes(row.status)) return { ok: false, code: 'bad_transition' }
  // A cancelled order is paid only once (a refund already owed is not paid again), and only a paid one is refunded.
  if (action === 'paid' && row.status === 'cancelled' && row.paidAt) return { ok: false, code: 'bad_transition' }
  if (action === 'refunded' && !row.paidAt) return { ok: false, code: 'not_paid' }
  // ⛔ A TRANSFER FOR AN ORDER ALREADY CANCELLED (by the buyer, or lapsed and cancelled) IS RECORDED, NOT ACTED ON (gate
  // 2026-12-01): the order stays cancelled with the payment stamped, so the panel offers Refunded — never "Bought from store"
  // for an item the buyer called off.
  const keepCancelled = action === 'paid' && row.status === 'cancelled'
  const to = keepCancelled ? 'cancelled' : t.to
  const log = `${now.toISOString()} ${admin}: ${action}${keepCancelled ? ' (order cancelled: refund owed)' : ''}${text ? ` — ${text}` : ''}`
  const data: Prisma.ProductOrderUpdateManyMutationInput = {
    status: to,
    [t.stamp]: now,
    adminNote: row.adminNote ? `${row.adminNote}\n${log}`.slice(-8000) : log,
    ...(action === 'cancel' ? { cancelReason: text } : {}),
  }
  const n = await db.productOrder.updateMany({ where: { id, status: row.status }, data })
  if (n.count !== 1) return { ok: false, code: 'bad_transition' }
  const fresh = await db.productOrder.findUnique({ where: { id } })
  const event = keepCancelled ? 'refund_due' : ({ paid: 'confirmed', shipped: 'shipped', cancel: 'cancelled', refunded: 'refunded' } as Partial<Record<AdminAction, BuyerEvent>>)[action]
  if (fresh && event) notifyBuyer(event, fresh)
  return { ok: true, status: to }
}

export type AdminOrderRow = {
  id: string; reference: string; status: OrderStatus; storedStatus: string; title: string; listingId: string; store: string
  amountVnd: number; buyerName: string; buyerPhone: string; buyerEmail: string | null; address: string; note: string | null
  source: string; createdAt: string; expiresAt: string; payerPaidAt: string | null; paidAt: string | null; adminNote: string | null
  receiver: string
  /** The listing now, for the check before staff buy it: still live, and at the price the buyer paid? */
  listingNow: { live: boolean; amountVnd: number } | null
}

/** The orders an admin works through: every one with a step still owed — bought, shipped, a refund not yet sent, a buyer who
 *  says they paid — however old, and the rest of the last 60 days (lapsed ones too: a late transfer is still matched). */
export async function adminOrders(now: Date = new Date()): Promise<AdminOrderRow[]> {
  const since = new Date(now.getTime() - 60 * 86400_000)
  // edition-lint-allow: Admin › Orders, eno's admins only (the page checks the admin).
  const rows = await db.productOrder.findMany({
    where: {
      OR: [
        { status: { in: ['paid', 'ordered', 'shipped'] } },
        { status: 'cancelled', paidAt: { not: null }, refundedAt: null },
        { status: 'awaiting_transfer', payerPaidAt: { not: null } },
        { updatedAt: { gte: since } },
      ],
    },
    orderBy: { createdAt: 'desc' },
    take: 300,
  })
  if (!rows.length) return []
  const listingIds = [...new Set(rows.map((r) => r.listingId))]
  const profileIds = [...new Set(rows.map((r) => r.buyerProfileId))]
  const [listings, profiles] = await Promise.all([
    // edition-lint-allow: the ordered listings' current state, for the admin's check before buying.
    db.listing.findMany({ where: { id: { in: listingIds } }, select: LISTING_SELECT }),
    // edition-lint-allow: the buyers' sign-in emails, for the admin to reach them.
    db.profile.findMany({ where: { id: { in: profileIds } }, select: { id: true, email: true } }),
  ])
  const byListing = new Map(listings.map((l) => [l.id, l]))
  const emails = new Map(profiles.map((p) => [p.id, p.email]))
  return rows.map((r) => {
    const l = byListing.get(r.listingId)
    return {
      id: r.id, reference: r.reference, status: orderStatus(r, now), storedStatus: r.status, title: r.title, listingId: r.listingId,
      store: storeOf(r.sellerId), amountVnd: r.amountVnd, buyerName: r.buyerName, buyerPhone: r.buyerPhone,
      buyerEmail: emails.get(r.buyerProfileId) ?? null, address: r.address, note: r.note, source: r.source,
      createdAt: r.createdAt.toISOString(), expiresAt: r.expiresAt.toISOString(), payerPaidAt: iso(r.payerPaidAt), paidAt: iso(r.paidAt),
      adminNote: r.adminNote, receiver: `${bankName(r.receiverBin)} ${r.receiverAccount}`,
      listingNow: l ? { live: buyNowEligible({ ...l, categorySlug: l.category?.slug }), amountVnd: priceVnd(l.price) } : null,
    }
  })
}

// ── Alerts ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

/** Where an admin works the orders: Admin › Catalogue › Orders (buy-orders.tsx). */
export const ADMIN_ORDERS_URL = '/admin/catalogue?tab=orders'
const appOrigin = (): string => (process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn').replace(/\/$/, '')
const esc = (t: string): string => t.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
const run = (op: string, f: () => Promise<void>): void => {
  const send = async () => { try { await f() } catch (e) { logError(e, { op }) } }
  // after() when a request scope exists; straight away otherwise (tests, scripts).
  try { after(send) } catch { void send() }
}

/** The admins' alert, in English (admin chrome is never localized). */
export function adminOrderAlert(kind: 'new' | 'paid', o: Pick<Row, 'reference' | 'amountVnd' | 'title' | 'receiverBin' | 'sellerId'>): { title: string; body: string } {
  const amount = formatMoneyFull(o.amountVnd, '₫')
  const bank = bankName(o.receiverBin)
  const what = `${amount} · ${o.title.slice(0, 80)} (${storeOf(o.sellerId)})`
  return kind === 'new'
    ? { title: `New Buy now order ${o.reference}`, body: `${what}. When the transfer is in ${bank}, check the payer's name and press Mark paid.` }
    : { title: `Buyer says they paid ${o.reference}`, body: `${what}. Check ${bank} for "${o.reference}" and the payer's name, then press Mark paid.` }
}

/** Every admin hears of every order: a bell and a push per admin profile, an email per admin address. Best effort. */
function notifyAdmins(kind: 'new' | 'paid', o: Row): void {
  run('checkout.notifyAdmins', async () => {
    const emails = adminEmails()
    if (!emails.length) return
    const { title, body } = adminOrderAlert(kind, o)
    // edition-lint-allow: eno's own admin profiles (ADMIN_EMAILS), their ids only, to deliver an admin alert.
    const admins = await db.profile.findMany({ where: { OR: emails.map((e) => ({ email: { equals: e, mode: 'insensitive' as const } })) }, select: { id: true } })
    for (const a of admins) {
      await db.notification.create({ data: { recipientId: a.id, type: 'system', title, body, actorName: SITE_NAME, url: ADMIN_ORDERS_URL } })
        .catch((e: unknown) => logError(e, { op: 'checkout.adminBell' }))
      await sendPushToProfile(a.id, { title, body, url: ADMIN_ORDERS_URL, tag: `buy-order-${kind}-${o.id}` }).catch((e: unknown) => logError(e, { op: 'checkout.adminPush' }))
    }
    const link = `${appOrigin()}${ADMIN_ORDERS_URL}`
    await Promise.all(emails.map((to) => sendMail({ to, subject: title, text: `${body}\n\n${link}`, html: `<p>${esc(body)}</p><p><a href="${esc(link)}">Open Admin › Orders</a></p>` })))
  })
}

type BuyerEvent = 'created' | 'confirmed' | 'refund_due' | 'shipped' | 'cancelled' | 'refunded'
/** The buyer's notices. Only fixed words, the reference, the amount and the listing's title: nothing a buyer typed. */
export const BUYER_NOTICE: Record<BuyerEvent, { en: [string, string]; vi: [string, string] }> = {
  created: {
    en: ['Order {ref}: pay by bank transfer', 'Pay {amount} with the transfer note {ref} within 48 hours: the QR code is on your order page. We buy {title} from the store as soon as the money arrives.'],
    vi: ['Đơn {ref}: thanh toán bằng chuyển khoản', 'Chuyển {amount} với nội dung {ref} trong 48 giờ: mã QR có trên trang đơn hàng. Chúng tôi mua {title} từ cửa hàng ngay khi nhận được tiền.'],
  },
  confirmed: {
    en: ['Payment received: order {ref}', 'We received {amount} for {title}. We will call you to confirm, buy it from the store and tell you when it ships.'],
    vi: ['Đã nhận thanh toán: đơn {ref}', 'Chúng tôi đã nhận {amount} cho {title}. Chúng tôi sẽ gọi bạn để xác nhận, mua hàng từ cửa hàng và báo khi hàng được gửi đi.'],
  },
  refund_due: {
    en: ['Payment received: order {ref} is cancelled', 'We received {amount} for {title}, but the order was cancelled. We refund the full amount to the account you paid from within 7 working days.'],
    vi: ['Đã nhận thanh toán: đơn {ref} đã huỷ', 'Chúng tôi đã nhận {amount} cho {title}, nhưng đơn đã bị huỷ. Chúng tôi hoàn lại toàn bộ số tiền vào tài khoản bạn đã chuyển trong vòng 7 ngày làm việc.'],
  },
  shipped: {
    en: ['Order {ref} is on its way', '{title} has left the store and is on its way to you.'],
    vi: ['Đơn {ref} đang được giao', '{title} đã rời cửa hàng và đang trên đường đến bạn.'],
  },
  cancelled: {
    en: ['Order {ref} cancelled', 'Your order of {title} was cancelled. If you paid, we refund the full {amount} to the account you paid from.'],
    vi: ['Đơn {ref} đã huỷ', 'Đơn {title} của bạn đã bị huỷ. Nếu bạn đã thanh toán, chúng tôi hoàn lại toàn bộ {amount} vào tài khoản bạn đã chuyển.'],
  },
  refunded: {
    en: ['Refund sent: order {ref}', 'We sent your refund of {amount} for {title} to the account you paid from.'],
    vi: ['Đã hoàn tiền: đơn {ref}', 'Chúng tôi đã hoàn {amount} cho {title} vào tài khoản bạn đã chuyển.'],
  },
}

/** The buyer's bell, push and email (their sign-in address): best effort, never undoing the order. */
function notifyBuyer(event: BuyerEvent, o: Row): void {
  run('checkout.notifyBuyer', async () => {
    const lang = o.lang === 'vi' ? 'vi' : 'en'
    const [subjectT, bodyT] = BUYER_NOTICE[event][lang]
    const fill = (t: string) => t.replace(/\{ref\}/g, o.reference).replace(/\{title\}/g, o.title.slice(0, 120)).replace(/\{amount\}/g, formatMoneyFull(o.amountVnd, '₫', lang))
    const title = fill(subjectT)
    const body = fill(bodyT)
    const url = orderPagePath(o.id)
    await db.notification.create({ data: { recipientId: o.buyerProfileId, type: 'system', title, body, actorName: SITE_NAME, url } })
      .catch((e: unknown) => logError(e, { op: 'checkout.buyerBell' }))
    await sendPushToProfile(o.buyerProfileId, { title, body, url, tag: `buy-order-${o.id}` }).catch((e: unknown) => logError(e, { op: 'checkout.buyerPush' }))
    // edition-lint-allow: the buyer's own sign-in address, to send them their order's notice.
    const p = await db.profile.findUnique({ where: { id: o.buyerProfileId }, select: { email: true } })
    if (!p?.email) return
    const link = `${appOrigin()}${url}`
    const linkText = lang === 'vi' ? 'Mở đơn hàng' : 'Open your order'
    await sendMail({ to: p.email, subject: title, text: `${body}\n\n${link}`, html: `<p>${esc(body)}</p><p><a href="${esc(link)}">${linkText}</a></p>` })
  })
}

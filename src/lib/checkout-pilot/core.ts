import 'server-only'
import crypto from 'crypto'
import { db } from '@/lib/db'
import { kv } from '@/lib/ratelimit'
import { appendAudit } from '@/lib/compliance/audit'
import { scopedListingWhere } from '@/lib/edition-scope'
import { OAUTH_ISSUER } from '@/lib/api/oauth'
import { bankConfig, bankQr } from '@/lib/ads/bank-config'

/**
 * ── CHECKOUT PILOT: ONE SHOP, eno's OWN QR, ADMINS ONLY (owner 2026-12-04: "build a pilot 1 shop with our qr i will connect
 * chatgpt and try to checkout") ──────────────────────────────────────────────────────────────────────────────────────────
 *
 * An AI assistant finds an item, starts a checkout and hands the person a link on eno.vn (`continue_url`), where the VietQR is
 * shown; a person marks the transfer paid, and the assistant reads `completed`. Shapes follow OpenAI's "Build a plugin"
 * commerce guide. No QR and no payment detail ever goes through the assistant.
 *
 * ⛔ THIS IS A TEST FOR eno's STAFF, NOT A FEATURE. eno.vn takes no payments from users until the owner says "payment enable"
 *   (Quy chế Art. 3: no online ordering, no online payment). So every door is ADMIN_EMAILS only (allowed() below; the page and
 *   its API use getAdmin()), nothing lists this address, and no name, phone or address is asked for or stored. Opening it to
 *   anyone else is a legal change (Ministry registration, Quy chế), never an edit here.
 * ⛔ THE SHOP IS eno's OWN COMPANY, so the account on the QR belongs to the seller of the item: no one else's money is ever
 *   collected. Never put a partner's shop id here.
 * ⛔ NO TABLE, NO DDL: kv records with a one-year life. One immutable session; one SLOT (kv NX) that either the QR or a cancel
 *   takes, so the two can never both win; `said` and `paid` are facts of their own. Paid is final and always wins.
 *   ⚠️ kv is an UNLOGGED table: a Postgres crash empties it and the checkout then reads `not_found`. That is why showing a QR
 *   and marking paid each first write one lasting row in the compliance log (recordOnce): money on its way, or here, is
 *   never known to kv alone. Nothing lapses under a payer who pressed "I've paid" (status `checking`) within that year.
 */
export const PILOT_SHOP_ID = 'cmtqqpv8o000701nczrax1euz'
export const PILOT_SHOP_NAME = 'ENO COMPANY LIMITED'
/** A real transfer can be tried without buying a motorbike. Not a listing: it exists nowhere else on the site. */
export const TEST_ITEM = { id: 'test-item', title: 'Checkout test item', priceVnd: 10_000 } as const
export const MAX_QUANTITY = 3
export const MAX_TOTAL_VND = 500_000_000
export const PAY_HOURS = 48
/** An unpaid checkout older than this shows no QR, so a QR never outlives its record. */
export const OPEN_DAYS = 7
/** One life for every record, far past any step (a QR appears within OPEN_DAYS and lapses in PAY_HOURS), so none is ever renewed
 *  and the session, written first, goes first: no fact outlives it, none is lost before it. */
const TTL_SEC = 365 * 86_400
const ID_RE = /^pcx_[A-Za-z0-9_-]{22}$/
const REF_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789'
/** "ENOPL" + 6 symbols: never mistaken for an ad's "ENOAD" or a Buy now order's "ENODH" on the bank statement. */
export const PILOT_REFERENCE_RE = /^ENOPL [A-HJ-NP-Z2-9]{6}$/

export class PilotError extends Error {
  constructor(readonly code: 'item_unavailable' | 'too_expensive' | 'not_found' | 'changed' | 'rate_limited' | 'bank_unavailable' | 'cancelled' | 'already_started' | 'not_started' | 'expired', message: string) { super(message) }
}

/** The one gate: is this account one of eno's admins? A database error throws (the caller answers 5xx). */
export async function allowed(profileId: string | null | undefined): Promise<boolean> {
  if (!profileId) return false
  const p = await db.profile.findUnique({ where: { id: profileId }, select: { email: true } })
  // Loaded here: admin.ts brings the session and Supabase modules (the same reason as ads/creative-gate.ts).
  const { isAdminEmail } = await import('@/lib/admin')
  return isAdminEmail(p?.email)
}

// ── What the pilot sells ───────────────────────────────────────────────────────────────────────────────────────────

export type PilotItem = { id: string; title: string; priceVnd: number; image: string | null; url: string | null }

function firstImage(raw: string): string | null {
  try { const v: unknown = JSON.parse(raw); return Array.isArray(v) && typeof v[0] === 'string' ? v[0] : null } catch { return null }
}

const testItem = (): PilotItem => ({ id: TEST_ITEM.id, title: TEST_ITEM.title, priceVnd: TEST_ITEM.priceVnd, image: null, url: null })

async function shopItems(where: { id?: string } = {}): Promise<PilotItem[]> {
  const rows = await db.listing.findMany({
    where: await scopedListingWhere({ ...where, sellerId: PILOT_SHOP_ID, verified: true, status: 'active', listingType: 'sell', affiliateUrl: null, currency: { in: ['₫', 'VND'] } }),
    select: { id: true, title: true, price: true, images: true },
    orderBy: { price: 'asc' },
    take: 50,
  })
  return rows
    .map((r) => ({ id: r.id, title: r.title, priceVnd: Math.round(r.price), image: firstImage(r.images), url: `${OAUTH_ISSUER}/listings/${encodeURIComponent(r.id)}` }))
    .filter((r) => r.priceVnd > 0 && r.priceVnd <= MAX_TOTAL_VND)
}

export async function pilotItems(query?: string): Promise<PilotItem[]> {
  const words = (query ?? '').toLowerCase().split(/\s+/).filter(Boolean)
  const all = [testItem(), ...(await shopItems())]
  return words.length ? all.filter((i) => words.some((w) => i.title.toLowerCase().includes(w))) : all
}

async function pilotItem(id: string): Promise<PilotItem | null> {
  if (id === TEST_ITEM.id) return testItem()
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(id)) return null
  return (await shopItems({ id }))[0] ?? null
}

// ── The checkout ───────────────────────────────────────────────────────────────────────────────────────────────────

export type PilotSession = { v: 1; id: string; profileId: string; item: PilotItem; quantity: number; totalVnd: number; reference: string; createdAt: string }
type Slot = { kind: 'qr' | 'cancel'; at: string }
type Fact = { at: string; by: string }
export type PilotState = { session: PilotSession; slot: Slot | null; said: Fact | null; paid: Fact | null }
export type PilotStatus = 'open' | 'awaiting_transfer' | 'checking' | 'expired' | 'paid' | 'cancelled'

const key = (id: string, part?: 'slot' | 'said' | 'paid') => `pilot:chk:${id}${part ? `:${part}` : ''}`
export const continueUrl = (id: string) => `${OAUTH_ISSUER}/admin/checkout-pilot/${id}`
const payBy = (slot: Slot) => new Date(Date.parse(slot.at) + PAY_HOURS * 3_600_000)

function newReference(): string {
  let out = ''
  for (const b of crypto.randomBytes(6)) out += REF_ALPHABET[b & 31]
  return `ENOPL ${out}`
}

/** A reference no other pilot checkout holds: two orders with one transfer note could not be told apart on the statement. */
async function claimReference(id: string): Promise<string> {
  for (let i = 0; i < 5; i++) {
    const r = newReference()
    if ((await kv.set(`pilot:ref:${r}`, id, { nx: true, ex: TTL_SEC })) === 'OK') return r
  }
  throw new Error('pilot: no free transfer reference')
}

/** Paid first: money that landed is never hidden by a lapse. `cancelled` only when Cancel took the slot, so no QR was shown.
 *  `checking`: the payer says they paid, so it never lapses and never shows the QR again: nobody is asked to pay twice. */
export function statusOf(s: PilotState, now: Date): PilotStatus {
  if (s.paid) return 'paid'
  if (!s.slot) return Date.parse(s.session.createdAt) + OPEN_DAYS * 86_400_000 <= now.getTime() ? 'expired' : 'open'
  if (s.slot.kind === 'cancel') return 'cancelled'
  if (s.said) return 'checking'
  return payBy(s.slot).getTime() <= now.getTime() ? 'expired' : 'awaiting_transfer'
}

/** A write that must land: kv answers 'OK' or the caller fails, never a checkout that was not stored. */
async function put(k: string, v: unknown): Promise<void> {
  if ((await kv.set(k, v, { ex: TTL_SEC })) !== 'OK') throw new Error('pilot: the checkout could not be stored')
}

/** One lasting row per checkout and act, whoever presses twice: the lock serialises, the read inside it decides. */
async function recordOnce(action: 'checkout_pilot.qr_requested' | 'checkout_pilot.paid', s: PilotSession, by: string): Promise<void> {
  await db.$transaction(async (tx) => {
    await tx.$executeRaw`SELECT pg_advisory_xact_lock(hashtext(${`checkout_pilot:${s.id}`}))`
    const had = await tx.complianceAudit.findFirst({
      where: { action, subjectType: 'seller', subjectId: PILOT_SHOP_ID, detail: { path: ['checkoutId'], equals: s.id } }, select: { id: true },
    })
    if (had) return
    await appendAudit(tx, {
      actorType: 'admin', actorId: by, action, subjectType: 'seller', subjectId: PILOT_SHOP_ID,
      detail: { checkoutId: s.id, reference: s.reference, totalVnd: s.totalVnd, itemId: s.item.id, title: s.item.title, quantity: s.quantity },
    })
  })
}

export async function load(id: string): Promise<PilotState | null> {
  if (!ID_RE.test(id)) return null
  const got = await kv.mget([key(id), key(id, 'slot'), key(id, 'said'), key(id, 'paid')])
  const session = got.get(key(id)) as PilotSession | undefined
  if (!session || session.v !== 1) return null
  return { session, slot: (got.get(key(id, 'slot')) as Slot) ?? null, said: (got.get(key(id, 'said')) as Fact) ?? null, paid: (got.get(key(id, 'paid')) as Fact) ?? null }
}

export async function create(profileId: string, itemId: string, quantity: number, now = new Date()): Promise<PilotState> {
  const item = await pilotItem(itemId)
  if (!item) throw new PilotError('item_unavailable', 'That item is not on sale in this shop. Use an item_id from search_products.')
  const totalVnd = item.priceVnd * quantity
  if (totalVnd > MAX_TOTAL_VND) throw new PilotError('too_expensive', `A checkout here is at most ${MAX_TOTAL_VND} VND.`)
  const id = `pcx_${crypto.randomBytes(16).toString('base64url')}`
  const session: PilotSession = { v: 1, id, profileId, item, quantity, totalVnd, reference: await claimReference(id), createdAt: now.toISOString() }
  await put(key(session.id), session)
  return { session, slot: null, said: null, paid: null }
}

/** "Pay by bank transfer": takes the slot for the QR. The item must still be on sale at the price this checkout was made for. */
export async function startPayment(id: string, by: string, now = new Date()): Promise<PilotState> {
  const s = await mustLoad(id)
  if (s.slot?.kind === 'cancel') throw new PilotError('cancelled', 'This checkout was cancelled.')
  if (s.slot || s.paid) return s
  if (statusOf(s, now) === 'expired') throw new PilotError('expired', 'This checkout is too old. Start a new one.')
  if (!bankConfig()) throw new PilotError('bank_unavailable', 'Bank transfer is not set up on this server.')
  const item = await pilotItem(s.session.item.id)
  if (!item || item.priceVnd !== s.session.item.priceVnd) throw new PilotError('changed', 'The item or its price changed. Start a new checkout.')
  await recordOnce('checkout_pilot.qr_requested', s.session, by)
  await kv.set(key(id, 'slot'), { kind: 'qr', at: now.toISOString() } satisfies Slot, { nx: true, ex: TTL_SEC })
  const after = await mustLoad(id)
  if (!after.slot) throw new Error('pilot: the payment could not be started')
  if (after.slot.kind !== 'qr') throw new PilotError('cancelled', 'This checkout was cancelled.')
  return after
}

/** Cancel, only while no QR has been shown: after that the order just lapses, so a transfer already sent is never under a dead order. */
export async function cancel(id: string, now = new Date()): Promise<PilotState> {
  const s = await mustLoad(id)
  if (s.paid || s.slot?.kind === 'qr') throw new PilotError('already_started', 'Payment has started, so it cannot be cancelled. Unpaid, it lapses by itself.')
  if (!s.slot) await kv.set(key(id, 'slot'), { kind: 'cancel', at: now.toISOString() } satisfies Slot, { nx: true, ex: TTL_SEC })
  const after = await mustLoad(id)
  if (!after.slot) throw new Error('pilot: the cancel could not be stored')
  if (after.slot.kind !== 'cancel') throw new PilotError('already_started', 'Payment has started, so it cannot be cancelled. Unpaid, it lapses by itself.')
  return after
}

/** "I've paid": the payer's word only, shown to whoever checks the bank statement. */
export async function sayPaid(id: string, by: string, now = new Date()): Promise<PilotState> {
  const s = await mustLoad(id)
  if (s.slot?.kind !== 'qr') throw new PilotError('not_started', 'No payment has been started.')
  if (s.paid || s.said) return s
  if (statusOf(s, now) === 'expired') throw new PilotError('expired', 'This payment lapsed.')
  await kv.set(key(id, 'said'), { at: now.toISOString(), by } satisfies Fact, { nx: true, ex: TTL_SEC })
  const after = await mustLoad(id)
  if (!after.said) throw new Error('pilot: "I\'ve paid" could not be stored')
  return after
}

/** Mark paid: an admin saw the transfer on the statement. Allowed on a lapsed one too (money that arrived late). */
export async function markPaid(id: string, by: string, now = new Date()): Promise<PilotState> {
  const s = await mustLoad(id)
  if (s.slot?.kind !== 'qr') throw new PilotError('not_started', 'No QR was ever shown for this checkout.')
  if (s.paid) return s
  await recordOnce('checkout_pilot.paid', s.session, by)
  await kv.set(key(id, 'paid'), { at: now.toISOString(), by } satisfies Fact, { nx: true, ex: TTL_SEC })
  const after = await mustLoad(id)
  if (!after.paid) throw new Error('pilot: the paid mark could not be stored')
  return after
}

async function mustLoad(id: string): Promise<PilotState> {
  const s = await load(id)
  if (!s) throw new PilotError('not_found', 'No such checkout, or it is too old.')
  return s
}

// ── What each side reads ───────────────────────────────────────────────────────────────────────────────────────────

/** The assistant's view (OpenAI's create_checkout shape; amounts are whole đồng, VND has no smaller unit). No bank detail, no QR. */
export function assistantView(s: PilotState, now = new Date()) {
  const { session } = s
  const status = statusOf(s, now)
  const totals = [{ type: 'subtotal', amount: session.totalVnd }, { type: 'total', amount: session.totalVnd }]
  const say = (code: string, content: string) => [{ type: 'error', code, severity: 'requires_buyer_input', content }]
  return {
    id: session.id,
    status: status === 'paid' ? 'completed' : status === 'cancelled' ? 'canceled' : 'requires_escalation',
    merchant: PILOT_SHOP_NAME,
    currency: 'VND',
    line_items: [{ id: 'line_1', item: { id: session.item.id, title: session.item.title, price: session.item.priceVnd, ...(session.item.image ? { image_url: session.item.image } : {}) }, quantity: session.quantity, totals: [{ type: 'subtotal', amount: session.totalVnd }] }],
    totals,
    messages: status === 'open' ? say('buyer_handoff', 'Give the person the continue_url. They check the order there, press Pay by bank transfer and scan the QR with their own bank app.')
      : status === 'awaiting_transfer' ? say('awaiting_transfer', 'The QR is on the continue_url page. Nothing is paid until eno.vn confirms the transfer arrived: call get_checkout again later.')
      : status === 'checking' ? say('checking_transfer', 'The person says they paid. eno.vn is checking that the money arrived. Do not ask them to pay again: call get_checkout later.')
      : status === 'expired' ? say('payment_lapsed', 'The payment lapsed. If the person already paid, they must not pay again: eno.vn can still confirm it. Otherwise start a new checkout.')
      : [],
    ...(status === 'paid' ? { order: { id: session.id, reference: session.reference, paid_at: s.paid!.at } } : {}),
    ...(status === 'open' || status === 'awaiting_transfer' ? { continue_url: continueUrl(session.id) } : {}),
  }
}

/** The page's view (admins only): the QR and the bank details, only while the transfer is awaited. */
export function pageView(s: PilotState, now = new Date()) {
  const status = statusOf(s, now)
  const cfg = status === 'awaiting_transfer' ? bankConfig() : null
  const qr = cfg ? bankQr(cfg, s.session.totalVnd, s.session.reference) : null
  return {
    id: s.session.id, status, shop: PILOT_SHOP_NAME, title: s.session.item.title, image: s.session.item.image, url: s.session.item.url,
    quantity: s.session.quantity, totalVnd: s.session.totalVnd, reference: s.session.reference, qrShown: s.slot?.kind === 'qr', bankReady: !!bankConfig(),
    payBy: s.slot?.kind === 'qr' ? payBy(s.slot).toISOString() : null,
    pay: cfg && qr ? { bank: cfg.bankName, accountName: cfg.accountName, accountNumber: cfg.account, qrSvg: qr.svg } : null,
  }
}
export type PilotPageView = ReturnType<typeof pageView>

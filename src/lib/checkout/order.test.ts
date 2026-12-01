import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * "Buy now" orders (src/lib/checkout/order.ts, owner 2026-12-01). ProductOrder is an in-memory stand-in honouring the guarded
 * writes and the reference unique key. ⛔ No real bank account anywhere: the account here is 0000000000.
 */
vi.mock('server-only', () => ({}))
type Row = Record<string, any>
const h = vi.hoisted(() => ({
  orders: [] as Row[],
  listings: {} as Record<string, Row>,
  profiles: { p_admin: { email: 'owner@eno.vn' }, p_buyer: { email: 'buyer@example.com' }, p_other: { email: 'other@example.com' } } as Record<string, { email: string }>,
  notifications: [] as Row[],
  pushes: [] as Row[],
  mails: [] as Row[],
  rate: new Map<string, number>(),
  deferred: [] as Promise<unknown>[],
  locks: 0,
  /** Pre-checks of a drawn reference that report it taken before the real lookup runs. */
  refTaken: 0,
  refChecks: 0,
  forceRef: null as string | null,
}))

const cmp = (a: unknown, b: unknown) => (a instanceof Date ? a.getTime() : (a as number)) - (b instanceof Date ? b.getTime() : (b as number))
function matches(row: Row, where: Row | undefined): boolean {
  if (!where) return true
  return Object.entries(where).every(([k, v]) => {
    if (k === 'OR') return (v as Row[]).some((w) => matches(row, w))
    if (v && typeof v === 'object' && !(v instanceof Date)) {
      if ('in' in v) return (v.in as unknown[]).includes(row[k])
      return Object.entries(v).every(([op, x]) => {
        if (row[k] == null) return false
        if (op === 'gt') return cmp(row[k], x) > 0
        if (op === 'gte') return cmp(row[k], x) >= 0
        if (op === 'not') return row[k] !== x
        throw new Error(`op ${op}`)
      })
    }
    return row[k] === v
  })
}

vi.mock('@/lib/db', () => {
  const productOrder = {
    findUnique: async ({ where }: { where: Row }) => {
      if (where.reference !== undefined) {
        h.refChecks++
        if (h.refTaken > 0) { h.refTaken--; return { id: 'taken' } }
        const t = h.orders.find((x) => x.reference === where.reference)
        return t ? { id: t.id } : null
      }
      const o = h.orders.find((x) => x.id === where.id)
      return o ? { ...o } : null
    },
    findFirst: async ({ where }: { where: Row }) => { const o = h.orders.find((x) => matches(x, where)); return o ? { ...o } : null },
    findMany: async ({ where }: { where: Row }) => h.orders.filter((o) => matches(o, where)).map((o) => ({ ...o })).sort((a, b) => b.createdAt - a.createdAt),
    count: async ({ where }: { where: Row }) => h.orders.filter((o) => matches(o, where)).length,
    create: async ({ data }: { data: Row }) => {
      const reference = h.forceRef ?? data.reference
      h.forceRef = null
      if (h.orders.some((o) => o.reference === reference)) {
        const { Prisma } = await import('@/generated/prisma/client')
        throw new Prisma.PrismaClientKnownRequestError('dup', { code: 'P2002', clientVersion: 'x' })
      }
      const row = {
        id: `o${h.orders.length + 1}`, createdAt: new Date(Date.now() + h.orders.length), updatedAt: new Date(), payerPaidAt: null, paidAt: null,
        orderedAt: null, shippedAt: null, deliveredAt: null, cancelledAt: null, refundedAt: null, cancelReason: null, adminNote: null, ...data, reference,
      }
      h.orders.push(row)
      return { ...row }
    },
    updateMany: async ({ where, data }: { where: Row; data: Row }) => {
      const rows = h.orders.filter((o) => matches(o, where))
      rows.forEach((r) => Object.assign(r, data, { updatedAt: new Date() }))
      return { count: rows.length }
    },
  }
  let lock: Promise<unknown> = Promise.resolve()
  const db = {
    productOrder,
    /** One at a time, standing in for pg_advisory_xact_lock on the buyer (every test here has one buyer at a time). */
    $transaction: async (fn: (tx: unknown) => Promise<unknown>) => {
      const prev = lock
      let release!: () => void
      lock = new Promise<void>((r) => { release = r })
      await prev
      h.locks++
      try { return await fn(db) } finally { release() }
    },
    $executeRaw: async () => 1,
    listing: {
      findUnique: async ({ where }: { where: Row }) => h.listings[where.id] ?? null,
      findMany: async ({ where }: { where: Row }) => Object.values(h.listings).filter((l) => matches(l, where)),
    },
    profile: {
      findUnique: async ({ where }: { where: Row }) => h.profiles[where.id] ?? null,
      findMany: async ({ where }: { where: Row }) => {
        if (where.OR) return Object.entries(h.profiles).filter(([, p]) => (where.OR as { email: { equals: string } }[]).some((w) => w.email.equals.toLowerCase() === p.email.toLowerCase())).map(([id]) => ({ id }))
        return (where.id.in as string[]).filter((id) => h.profiles[id]).map((id) => ({ id, email: h.profiles[id]!.email }))
      },
    },
    notification: { create: async ({ data }: { data: Row }) => { h.notifications.push(data); return data } },
  }
  return { db }
})
vi.mock('@/lib/admin', () => ({ adminEmails: () => (process.env.ADMIN_EMAILS ?? '').split(',').filter(Boolean) }))
vi.mock('@/lib/mail', () => ({ sendMail: async (m: Row) => { h.mails.push(m); return true } }))
vi.mock('@/lib/log', () => ({ logError: () => {}, logWarn: () => {}, logInfo: () => {} }))
vi.mock('@/lib/ratelimit', () => ({
  rateLimit: async (name: string, key: string, limit: number) => {
    const n = (h.rate.get(`${name}:${key}`) ?? 0) + 1
    h.rate.set(`${name}:${key}`, n)
    return { success: n <= limit }
  },
}))
vi.mock('@/lib/push', () => ({ sendPushToProfile: async (id: string, p: Row) => { h.pushes.push({ id, ...p }); return 1 } }))
vi.mock('next/server', () => ({ after: (fn: () => Promise<unknown>) => { h.deferred.push(fn()) } }))

const { createProductOrder, buyerOrder, buyerOrders, markPayerPaid, buyerCancel, adminOrderAction, adminOrders, buyNowItem, orderStatus, ORDER_REFERENCE_RE, ADMIN_ORDERS_URL, BUYER_NOTICE } = await import('./order')
const { actionsFor } = await import('./transitions')
const { verifyVietQrPayload } = await import('@/lib/payments/vietqr')

const FAKE_ACCOUNT = '0000000000'
const NOW = new Date('2026-12-01T03:00:00Z')
const HOUR = 3_600_000
const HOANG_HA = 'cmwgyb5m10000rjq4xxjkwwaz'
const BUYER = { name: 'Nguyen Van A', phone: '0901 234 567', address: '12 Nguyen Hue, Quan 1, HCMC' }
const settle = async () => { await Promise.all(h.deferred); h.deferred = [] }
const listing = (o: Row = {}): Row => ({
  id: 'l1', title: 'iPhone 17 256GB', price: 25_990_000, currency: '₫', images: '["https://cdn.example/1.jpg"]', listingType: 'sell', verified: true,
  status: 'active', sellerId: HOANG_HA, affiliateUrl: null, category: { slug: 'electronics' }, ...o,
})
const order = (o: Partial<Parameters<typeof createProductOrder>[0]> = {}) =>
  createProductOrder({ profileId: 'p_buyer', listingId: 'l1', expectedVnd: 25_990_000, buyer: BUYER, source: 'web', lang: 'en', now: NOW, ...o })

beforeEach(() => {
  vi.stubEnv('ADS_BANK_ACCOUNT', FAKE_ACCOUNT)
  vi.stubEnv('ADS_BANK_ACCOUNT_NAME', 'CONG TY TNHH ENO')
  vi.stubEnv('ADS_BANK_BIN', '')
  vi.stubEnv('ADMIN_EMAILS', 'owner@eno.vn')
  h.orders = []
  h.listings = { l1: listing() }
  h.notifications = []
  h.pushes = []
  h.mails = []
  h.rate = new Map()
  h.deferred = []
  h.locks = 0
  h.refTaken = 0
  h.refChecks = 0
})

describe('createProductOrder', () => {
  it('makes an order at the listing price, to the configured account, with a VietQR for that amount and reference', async () => {
    const r = await order()
    expect(r.ok).toBe(true)
    if (!r.ok) return
    expect(r.order.reference).toMatch(ORDER_REFERENCE_RE)
    expect(r.order.amount_vnd).toBe(25_990_000)
    expect(r.order.status).toBe('awaiting_transfer')
    expect(r.order.store).toBe('Hoàng Hà Mobile')
    expect(r.order.pay).toMatchObject({ bank: 'ACB', account_name: 'CONG TY TNHH ENO', account_number: FAKE_ACCOUNT, reference: r.order.reference })
    expect(r.order.pay?.qr_svg).toContain('<svg')
    expect(r.order.delivery.phone).toBe('+84901234567')
    expect(new Date(r.order.expires_at).getTime() - NOW.getTime()).toBe(48 * HOUR)
    expect(h.orders[0]).toMatchObject({ buyerProfileId: 'p_buyer', receiverBin: '970416', receiverAccount: FAKE_ACCOUNT, source: 'web' })
  })

  it('the QR payload carries the exact amount and the reference as its memo', async () => {
    const { bankQr } = await import('@/lib/ads/bank-config')
    const r = await order()
    if (!r.ok) throw new Error('no order')
    const qr = bankQr({ bin: '970416', bankName: 'ACB', account: FAKE_ACCOUNT, accountName: 'CONG TY TNHH ENO' }, r.order.amount_vnd, r.order.reference)!
    expect(verifyVietQrPayload(qr.payload)).toBe(true)
    expect(qr.payload).toContain(String(r.order.amount_vnd))
    expect(qr.payload).toContain(r.order.reference)
  })

  it('refuses a price that moved since the checkout showed it, answering the new one — never charging it silently', async () => {
    const r = await order({ expectedVnd: 24_990_000 })
    expect(r).toEqual({ ok: false, code: 'price_changed', amount_vnd: 25_990_000 })
    expect(h.orders).toHaveLength(0)
  })

  it('refuses a listing Buy now does not cover: rentals, another shop, under 500,000 đ, not live, another category', async () => {
    for (const l of [listing({ listingType: 'rent' }), listing({ sellerId: 'someone-else' }), listing({ price: 499_000 }), listing({ status: 'hidden' }), listing({ verified: false }), listing({ category: { slug: 'vehicles' } }), listing({ currency: '$' })]) {
      h.listings = { l1: l }
      expect(await order({ expectedVnd: Math.round(l.price) })).toEqual({ ok: false, code: 'not_buyable' })
    }
  })

  it('refuses when the receiving account is not configured', async () => {
    vi.stubEnv('ADS_BANK_ACCOUNT', '')
    expect(await order()).toEqual({ ok: false, code: 'unavailable' })
    expect(await buyNowItem('l1')).toBeNull()
  })

  it('refuses a phone that is not Vietnamese', async () => {
    expect(await order({ buyer: { ...BUYER, phone: '+44 20 7946 0958' } })).toEqual({ ok: false, code: 'bad_phone' })
  })

  it('the same buyer pressing again gets their open order back, not a second one', async () => {
    const a = await order()
    const b = await order()
    expect(a.ok && b.ok && b.existing).toBe(true)
    if (a.ok && b.ok) expect(b.order.id).toBe(a.order.id)
    expect(h.orders).toHaveLength(1)
  })

  it('pressing again with a corrected address updates the open order — until the buyer says they paid', async () => {
    const a = await order()
    if (!a.ok) throw new Error('no order')
    const b = await order({ buyer: { ...BUYER, address: '99 Le Loi, Quan 1, HCMC', note: 'call first' } })
    expect(b.ok && b.existing).toBe(true)
    expect(h.orders[0]).toMatchObject({ address: '99 Le Loi, Quan 1, HCMC', note: 'call first' })
    if (b.ok) expect(b.order.id).toBe(a.order.id)
    await markPayerPaid(a.order.id, 'p_buyer', NOW)
    await order({ buyer: { ...BUYER, address: '1 Somewhere Else, HCMC' } })
    expect(h.orders[0]!.address).toBe('99 Le Loi, Quan 1, HCMC')
  })

  it('a moved price cancels the buyer\'s unpaid order for the item — never two payable QR codes; one they said they paid stands', async () => {
    const a = await order()
    if (!a.ok) throw new Error('no order')
    h.listings.l1 = listing({ price: 24_990_000 })
    const b = await order({ expectedVnd: 24_990_000 })
    if (!b.ok) throw new Error('no order')
    expect(b.order.id).not.toBe(a.order.id)
    expect(h.orders.find((o) => o.id === a.order.id)).toMatchObject({ status: 'cancelled', cancelReason: 'price_changed' })
    await markPayerPaid(b.order.id, 'p_buyer', NOW)
    h.listings.l1 = listing({ price: 23_990_000 })
    const c = await order({ expectedVnd: 23_990_000 })
    expect(c.ok && c.existing && c.order.id === b.order.id).toBe(true)
    expect(h.orders.filter((o) => o.status === 'awaiting_transfer')).toHaveLength(1)
  })

  it('a cancelled order does not take "I\'ve paid": its transfer is matched from the statement and refunded', async () => {
    const a = await order()
    if (!a.ok) throw new Error('no order')
    await buyerCancel(a.order.id, 'p_buyer', NOW)
    expect(await markPayerPaid(a.order.id, 'p_buyer', NOW)).toEqual({ ok: false, code: 'order_closed' })
  })

  it('a false "I\'ve paid" on a lapsed order is closed by an admin\'s Cancel, and leaves the list in time', async () => {
    const a = await order()
    if (!a.ok) throw new Error('no order')
    const late = new Date(NOW.getTime() + 49 * HOUR)
    await markPayerPaid(a.order.id, 'p_buyer', late)
    expect(await adminOrderAction(a.order.id, 'cancel', 'owner@eno.vn', 'no transfer found', late)).toEqual({ ok: true, status: 'cancelled' })
    h.orders[0]!.updatedAt = new Date(NOW.getTime() - 90 * 86400_000)
    expect((await adminOrders(late)).map((r) => r.id)).not.toContain(a.order.id)
  })

  it('goods refused at the door: Cancel from shipped, then the full refund', async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    for (const [a, n] of [['paid', 'NGUYEN VAN A'], ['ordered', 'HH-1'], ['shipped', '']] as const) await adminOrderAction(r.order.id, a, 'owner@eno.vn', n, NOW)
    expect(await adminOrderAction(r.order.id, 'cancel', 'owner@eno.vn', 'refused at the door', NOW)).toEqual({ ok: true, status: 'cancelled' })
    expect(await adminOrderAction(r.order.id, 'refunded', 'owner@eno.vn', 'FT-9', NOW)).toEqual({ ok: true, status: 'refunded' })
  })

  it('a lapsed order still takes "I\'ve paid", and the admins hear of it', async () => {
    const a = await order()
    if (!a.ok) throw new Error('no order')
    await settle(); h.mails = []
    const late = new Date(NOW.getTime() + 49 * HOUR)
    const r = await markPayerPaid(a.order.id, 'p_buyer', late)
    expect(r.ok).toBe(true)
    await settle()
    expect(h.mails.some((m) => m.to === 'owner@eno.vn')).toBe(true)
    await buyerCancel(a.order.id, 'p_buyer', late)
    expect(h.orders[0]!.status).toBe('awaiting_transfer')
  })

  it('caps unpaid orders a buyer holds at once, and orders per day', async () => {
    for (const id of ['l2', 'l3', 'l4']) h.listings[id] = listing({ id })
    for (const id of ['l1', 'l2', 'l3']) expect((await order({ listingId: id })).ok).toBe(true)
    expect(await order({ listingId: 'l4' })).toEqual({ ok: false, code: 'too_many_open' })
    for (const o of h.orders) o.status = 'cancelled'
    expect((await order({ listingId: 'l4' })).ok).toBe(true)
    h.orders.forEach((o) => { o.status = 'cancelled' })
    h.listings.l5 = listing({ id: 'l5' })
    expect((await order({ listingId: 'l5' })).ok).toBe(true)
    h.orders.forEach((o) => { o.status = 'cancelled' })
    h.listings.l6 = listing({ id: 'l6' })
    expect(await order({ listingId: 'l6' })).toEqual({ ok: false, code: 'rate_limited' })
  })

  it('draws a fresh reference when the drawn one is taken (checked first: a failed INSERT would abort the transaction)', async () => {
    h.refTaken = 2
    const a = await order()
    expect(a.ok).toBe(true)
    expect(h.refChecks).toBe(3)
    if (a.ok) expect(a.order.reference).toMatch(ORDER_REFERENCE_RE)
  })

  it('two presses at the same moment make one order: the buyer\'s orders are placed one at a time', async () => {
    const [a, b] = await Promise.all([order(), order()])
    expect(h.orders).toHaveLength(1)
    expect(h.locks).toBe(2)
    if (a.ok && b.ok) expect(b.order.id).toBe(a.order.id)
    for (const id of ['l2', 'l3', 'l4', 'l5']) h.listings[id] = listing({ id })
    const many = await Promise.all(['l2', 'l3', 'l4', 'l5'].map((id) => order({ listingId: id })))
    expect(many.filter((r) => r.ok)).toHaveLength(2) // l1 + two more = OPEN_PER_BUYER 3
    expect(many.filter((r) => !r.ok && r.code === 'too_many_open')).toHaveLength(2)
  })

  it('tells the admins (bell, push, email) and the buyer (bell, push, email to their sign-in address) — no buyer-typed text in either', async () => {
    await order({ buyer: { ...BUYER, note: '<a href="https://evil.example">click</a>' } })
    await settle()
    const ref = h.orders[0]!.reference
    expect(h.notifications.some((n) => n.recipientId === 'p_admin' && n.url === ADMIN_ORDERS_URL && n.title.includes(ref))).toBe(true)
    expect(h.mails.some((m) => m.to === 'owner@eno.vn' && m.subject.includes(ref))).toBe(true)
    const buyerMail = h.mails.find((m) => m.to === 'buyer@example.com')
    expect(buyerMail?.subject).toContain(ref)
    expect(buyerMail?.html).toContain(`/orders/${h.orders[0]!.id}`)
    expect(JSON.stringify(h.mails)).not.toContain('evil.example')
    expect(h.notifications.some((n) => n.recipientId === 'p_buyer' && n.url === `/orders/${h.orders[0]!.id}`)).toBe(true)
  })
})

describe('the buyer’s order page and steps', () => {
  it('only the buyer opens it; anyone else gets null, like an unknown id', async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    expect((await buyerOrder(r.order.id, 'p_buyer', NOW))?.id).toBe(r.order.id)
    expect(await buyerOrder(r.order.id, 'p_other', NOW)).toBeNull()
    expect(await buyerOrder('nope', 'p_buyer', NOW)).toBeNull()
    expect((await buyerOrders('p_other', NOW))).toHaveLength(0)
  })

  it('a lapsed order shows no QR and reads "expired"', async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    const later = new Date(NOW.getTime() + 49 * HOUR)
    const v = await buyerOrder(r.order.id, 'p_buyer', later)
    expect(v?.status).toBe('expired')
    expect(v?.pay).toBeNull()
  })

  it('"I\'ve paid" alerts the admins once; a second press is `already`', async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    await settle(); h.mails = []
    const a = await markPayerPaid(r.order.id, 'p_buyer', NOW)
    const b = await markPayerPaid(r.order.id, 'p_buyer', NOW)
    await settle()
    expect(a.ok && !a.already).toBe(true)
    expect(b.ok && b.already).toBe(true)
    expect(h.mails.filter((m) => m.to === 'owner@eno.vn')).toHaveLength(1)
    expect(await markPayerPaid(r.order.id, 'p_other', NOW)).toEqual({ ok: false, code: 'not_found' })
  })

  it('cancel works before "I\'ve paid", not after, and never on someone else\'s order', async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    expect(await buyerCancel(r.order.id, 'p_other', NOW)).toEqual({ ok: false, code: 'not_found' })
    await markPayerPaid(r.order.id, 'p_buyer', NOW)
    expect(await buyerCancel(r.order.id, 'p_buyer', NOW)).toEqual({ ok: false, code: 'order_closed' })
    h.listings.l2 = listing({ id: 'l2' })
    const s = await order({ listingId: 'l2' })
    if (!s.ok) throw new Error('no order')
    const c = await buyerCancel(s.order.id, 'p_buyer', NOW)
    expect(c.ok && c.order.status).toBe('cancelled')
    expect(c.ok && c.order.pay).toBeNull()
  })
})

describe('Admin › Orders', () => {
  const paidOrder = async () => {
    const r = await order()
    if (!r.ok) throw new Error('no order')
    return r.order.id
  }

  it('walks paid → ordered → shipped → delivered, each step needing its note where it has one', async () => {
    const id = await paidOrder()
    expect(await adminOrderAction(id, 'paid', 'owner@eno.vn', '', NOW)).toEqual({ ok: false, code: 'note_required' })
    expect(await adminOrderAction(id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)).toEqual({ ok: true, status: 'paid' })
    expect(await adminOrderAction(id, 'shipped', 'owner@eno.vn', '', NOW)).toEqual({ ok: false, code: 'bad_transition' })
    expect(await adminOrderAction(id, 'ordered', 'owner@eno.vn', 'HH-12345', NOW)).toEqual({ ok: true, status: 'ordered' })
    expect(await adminOrderAction(id, 'shipped', 'owner@eno.vn', '', NOW)).toEqual({ ok: true, status: 'shipped' })
    expect(await adminOrderAction(id, 'delivered', 'owner@eno.vn', '', NOW)).toEqual({ ok: true, status: 'delivered' })
    const row = h.orders.find((o) => o.id === id)!
    expect(row.adminNote).toContain('paid — NGUYEN VAN A')
    expect(row.adminNote).toContain('ordered — HH-12345')
    expect(row.paidAt).toEqual(NOW)
  })

  it('a second press of the same step is refused, not repeated', async () => {
    const id = await paidOrder()
    await adminOrderAction(id, 'paid', 'a@eno.vn', 'NGUYEN VAN A', NOW)
    expect(await adminOrderAction(id, 'paid', 'b@eno.vn', 'NGUYEN VAN A', NOW)).toEqual({ ok: false, code: 'bad_transition' })
  })

  it('a transfer that lands on a buyer-cancelled order is recorded and refunded — the order stays cancelled, never bought', async () => {
    const id = await paidOrder()
    await buyerCancel(id, 'p_buyer', NOW)
    await settle(); h.mails = []
    expect(await adminOrderAction(id, 'refunded', 'owner@eno.vn', 'FT123', NOW)).toEqual({ ok: false, code: 'not_paid' })
    expect(await adminOrderAction(id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)).toEqual({ ok: true, status: 'cancelled' })
    const row = h.orders.find((o) => o.id === id)!
    expect(row.paidAt).toEqual(NOW)
    expect(row.adminNote).toContain('refund owed')
    expect(actionsFor(String(row.status), true)).toEqual(['refunded'])
    expect(await adminOrderAction(id, 'ordered', 'owner@eno.vn', 'HH-1', NOW)).toEqual({ ok: false, code: 'bad_transition' })
    expect(await adminOrderAction(id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)).toEqual({ ok: false, code: 'bad_transition' })
    await settle()
    expect(h.mails.find((x) => x.to === 'buyer@example.com')?.subject).toBe(BUYER_NOTICE.refund_due.en[0].replace('{ref}', String(row.reference)))
    expect(await adminOrderAction(id, 'refunded', 'owner@eno.vn', 'FT123', NOW)).toEqual({ ok: true, status: 'refunded' })
  })

  it('a paid order that is cancelled is refunded, once', async () => {
    const id = await paidOrder()
    await adminOrderAction(id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)
    expect(await adminOrderAction(id, 'cancel', 'owner@eno.vn', 'out of stock', NOW)).toEqual({ ok: true, status: 'cancelled' })
    expect(await adminOrderAction(id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)).toEqual({ ok: false, code: 'bad_transition' })
    expect(await adminOrderAction(id, 'refunded', 'owner@eno.vn', 'FT123', NOW)).toEqual({ ok: true, status: 'refunded' })
    expect(await adminOrderAction(id, 'refunded', 'owner@eno.vn', 'FT123', NOW)).toEqual({ ok: false, code: 'bad_transition' })
    expect(h.orders.find((o) => o.id === id)!.cancelReason).toBe('out of stock')
  })

  it('an order with a step still owed stays on the admin list however old; a finished one leaves after 60 days', async () => {
    const owed = await paidOrder()
    await buyerCancel(owed, 'p_buyer', NOW)
    await adminOrderAction(owed, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)
    h.listings.l2 = listing({ id: 'l2' })
    const claimed = await order({ listingId: 'l2' })
    if (!claimed.ok) throw new Error('no order')
    await markPayerPaid(claimed.order.id, 'p_buyer', NOW)
    h.listings.l3 = listing({ id: 'l3' })
    const done = await order({ listingId: 'l3' })
    if (!done.ok) throw new Error('no order')
    await buyerCancel(done.order.id, 'p_buyer', NOW)
    const old = new Date(NOW.getTime() - 90 * 86400_000)
    for (const o of h.orders) o.updatedAt = old
    const ids = (await adminOrders(NOW)).map((r) => r.id)
    expect(ids).toContain(owed)
    expect(ids).toContain(claimed.order.id)
    expect(ids).not.toContain(done.order.id)
  })

  it('the buttons offer exactly the steps the server accepts', () => {
    expect(actionsFor('awaiting_transfer', false)).toEqual(['paid', 'cancel'])
    expect(actionsFor('paid', true)).toEqual(['ordered', 'cancel'])
    expect(actionsFor('ordered', true)).toEqual(['shipped', 'cancel'])
    expect(actionsFor('shipped', true)).toEqual(['delivered', 'cancel'])
    expect(actionsFor('delivered', true)).toEqual([]) // final: a later return is passed on by staff by hand
    expect(actionsFor('cancelled', false)).toEqual(['paid'])
    expect(actionsFor('cancelled', true)).toEqual(['refunded']) // also a cancelled order whose late transfer was recorded
    expect(actionsFor('refunded', true)).toEqual([])
  })

  it('lists orders with the buyer\'s email and the listing as it is now (price moved → shown)', async () => {
    const id = await paidOrder()
    h.listings.l1 = listing({ price: 24_990_000 })
    const rows = await adminOrders(NOW)
    const r = rows.find((x) => x.id === id)!
    expect(r).toMatchObject({ buyerEmail: 'buyer@example.com', store: 'Hoàng Hà Mobile', amountVnd: 25_990_000, listingNow: { live: true, amountVnd: 24_990_000 } })
  })

  it('a confirmed payment tells the buyer, in their language', async () => {
    const r = await order({ lang: 'vi' })
    if (!r.ok) throw new Error('no order')
    await settle(); h.mails = []
    await adminOrderAction(r.order.id, 'paid', 'owner@eno.vn', 'NGUYEN VAN A', NOW)
    await settle()
    const m = h.mails.find((x) => x.to === 'buyer@example.com')
    expect(m?.subject).toBe(BUYER_NOTICE.confirmed.vi[0].replace('{ref}', r.order.reference))
  })
})

describe('orderStatus', () => {
  it('awaiting past its time reads expired; every stored status otherwise reads as stored', () => {
    const at = new Date(NOW.getTime() + HOUR)
    expect(orderStatus({ status: 'awaiting_transfer', expiresAt: at }, NOW)).toBe('awaiting_transfer')
    expect(orderStatus({ status: 'awaiting_transfer', expiresAt: NOW }, NOW)).toBe('expired')
    expect(orderStatus({ status: 'paid', expiresAt: NOW }, new Date(NOW.getTime() + 99 * HOUR))).toBe('paid')
  })
})

import { beforeEach, describe, expect, it, vi } from 'vitest'

// The checkout pilot's rules (core.ts): who may use it, what is on sale, and that no money state is lost or contradicted.
const h = vi.hoisted(() => ({
  kv: new Map<string, unknown>(), audits: [] as Record<string, unknown>[], listings: [] as Record<string, unknown>[], email: 'boss@eno.vn' as string | null,
  auditFails: false, bank: true, wheres: [] as unknown[], lock: Promise.resolve() as Promise<void>, sets: [] as [string, number | undefined][],
}))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/ratelimit', () => ({
  kv: {
    set: async (k: string, v: unknown, o?: { nx?: boolean; ex?: number }) => { h.sets.push([k, o?.ex]); if (o?.nx && h.kv.has(k)) return null; h.kv.set(k, JSON.parse(JSON.stringify(v))); return 'OK' },
    mget: async (keys: string[]) => new Map(keys.filter((k) => h.kv.has(k)).map((k) => [k, h.kv.get(k)])),
  },
  rateLimit: async () => ({ success: true }),
}))
vi.mock('@/lib/db', () => ({
  db: {
    profile: { findUnique: async () => ({ email: h.email }) },
    listing: { findMany: async (a: { where: { id?: string } }) => { h.wheres.push(a.where); return h.listings.filter((l) => !a.where.id || l.id === a.where.id) } },
    // The advisory lock for real: whoever takes it waits for the transaction holding it. Code that skips it runs side by side.
    $transaction: async (f: (tx: unknown) => Promise<unknown>) => {
      let release = () => {}
      try {
        return await f({
          $executeRaw: async () => { const before = h.lock; h.lock = new Promise<void>((r) => { release = r }); await before; return 1 },
          complianceAudit: { findFirst: async (a: { where: { action: string; detail: { equals: string } } }) => h.audits.find((x) => x.action === a.where.action && (x.detail as { checkoutId: string }).checkoutId === a.where.detail.equals) ?? null },
        })
      } finally { release() }
    },
  },
}))
vi.mock('@/lib/compliance/audit', () => ({ appendAudit: async (_t: unknown, i: Record<string, unknown>) => { if (h.auditFails) throw new Error('db down'); h.audits.push(i) } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => w }))
vi.mock('@/lib/admin', () => ({ isAdminEmail: (e: string | null) => e === 'boss@eno.vn' }))
vi.mock('@/lib/ads/bank-config', () => ({
  bankConfig: () => (h.bank ? { bankName: 'ACB', account: '123', accountName: 'ENO COMPANY LIMITED', bin: '970416' } : null),
  bankQr: () => ({ payload: 'x', svg: '<svg/>' }),
}))

const core = await import('./core')
const bike = { id: 'bike', title: 'Yamaha Exciter', price: 22_000_000, images: '["https://x/y.jpg"]' }
const T0 = new Date('2026-12-04T03:00:00Z')
const later = (hours: number) => new Date(T0.getTime() + hours * 3_600_000)
const code = async (p: Promise<unknown>) => { try { await p } catch (e) { return (e as { code?: string }).code ?? 'threw' } return 'ok' }

beforeEach(() => { h.kv.clear(); h.audits = []; h.listings = [bike]; h.email = 'boss@eno.vn'; h.auditFails = false; h.bank = true; h.wheres = []; h.sets = [] })

describe('who', () => {
  it('is an admin email only', async () => {
    expect(await core.allowed('p1')).toBe(true)
    h.email = 'someone@example.com'
    expect(await core.allowed('p1')).toBe(false)
    expect(await core.allowed(null)).toBe(false)
    h.email = null
    expect(await core.allowed('p1')).toBe(false)
  })
})

describe('what is on sale', () => {
  it('reads one shop, public sell rows only, and adds the test item', async () => {
    const items = await core.pilotItems()
    expect(items.map((i) => i.id)).toEqual(['test-item', 'bike'])
    expect(h.wheres[0]).toMatchObject({ sellerId: core.PILOT_SHOP_ID, verified: true, status: 'active', listingType: 'sell', affiliateUrl: null })
    expect((await core.pilotItems('exciter')).map((i) => i.id)).toEqual(['bike'])
  })
  it('refuses an unknown item and a total over the limit', async () => {
    expect(await code(core.create('p1', 'nope', 1))).toBe('item_unavailable')
    expect(await code(core.create('p1', "x' OR 1", 1))).toBe('item_unavailable')
    h.listings = [{ ...bike, price: 400_000_000 }]
    expect(await code(core.create('p1', 'bike', 2))).toBe('too_expensive')
    h.listings = [{ ...bike, price: 0 }]
    expect(await code(core.create('p1', 'bike', 1))).toBe('item_unavailable')
  })
})

describe('the checkout', () => {
  it('opens with a link, shows the QR only while awaited, and completes only when marked paid', async () => {
    const { session } = await core.create('p1', 'bike', 2, T0)
    expect(session.totalVnd).toBe(44_000_000)
    expect(session.reference).toMatch(core.PILOT_REFERENCE_RE)
    const open = core.assistantView((await core.load(session.id))!, T0)
    expect(open).toMatchObject({ status: 'requires_escalation', currency: 'VND', totals: [{ type: 'subtotal', amount: 44_000_000 }, { type: 'total', amount: 44_000_000 }] })
    expect(open.continue_url).toContain(`/admin/checkout-pilot/${session.id}`)
    expect(core.pageView((await core.load(session.id))!, T0).pay).toBeNull()

    const awaiting = await core.startPayment(session.id, 'boss@eno.vn', T0)
    expect(core.pageView(awaiting, T0).pay).toMatchObject({ qrSvg: '<svg/>', accountNumber: '123' })
    expect(JSON.stringify(core.assistantView(awaiting, T0))).not.toContain('123')

    const paid = await core.markPaid(session.id, 'boss@eno.vn', later(1))
    expect(core.assistantView(paid, later(1))).toMatchObject({ status: 'completed', order: { reference: session.reference } })
    expect(core.assistantView(paid, later(1)).continue_url).toBeUndefined()
    expect(core.pageView(paid, later(1)).pay).toBeNull()
    expect(h.audits).toEqual([expect.objectContaining({ action: 'checkout_pilot.qr_requested' }), expect.objectContaining({ action: 'checkout_pilot.paid', detail: expect.objectContaining({ reference: session.reference, totalVnd: 44_000_000 }) })])
  })
  it('writes the lasting record before the paid mark, and only once', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    await core.startPayment(session.id, 'boss@eno.vn', T0)
    h.auditFails = true
    expect(await code(core.markPaid(session.id, 'boss@eno.vn', T0))).toBe('threw')
    expect(core.statusOf((await core.load(session.id))!, T0)).toBe('awaiting_transfer')
    h.auditFails = false
    await Promise.all([core.markPaid(session.id, 'boss@eno.vn', T0), core.markPaid(session.id, 'boss@eno.vn', T0)])
    h.kv.delete(`pilot:chk:${session.id}:paid`) // the mark was lost after the record: pressing again adds no second row
    await core.markPaid(session.id, 'boss@eno.vn', T0)
    expect(h.audits.map((a) => a.action)).toEqual(['checkout_pilot.qr_requested', 'checkout_pilot.paid'])
  })
  it('lapses, hides the QR, and can still be marked paid when the money came late', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    await core.startPayment(session.id, 'boss@eno.vn', T0)
    const s = (await core.load(session.id))!
    expect(core.statusOf(s, later(core.PAY_HOURS + 1))).toBe('expired')
    expect(core.pageView(s, later(core.PAY_HOURS + 1)).pay).toBeNull()
    expect(await code(core.sayPaid(session.id, 'x', later(core.PAY_HOURS + 1)))).toBe('expired')
    expect(core.statusOf(await core.markPaid(session.id, 'boss@eno.vn', later(60)), later(60))).toBe('paid')
  })
  it('never lapses on, or asks again from, a payer who said they paid', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    await core.startPayment(session.id, 'boss@eno.vn', T0)
    const said = await core.sayPaid(session.id, 'boss@eno.vn', later(1))
    for (const at of [later(1), later(500)]) {
      expect(core.statusOf(said, at)).toBe('checking')
      expect(core.pageView(said, at).pay).toBeNull()
      expect(core.assistantView(said, at)).toMatchObject({ status: 'requires_escalation', messages: [{ code: 'checking_transfer' }] })
      expect(core.assistantView(said, at).continue_url).toBeUndefined()
    }
    const paid = await core.markPaid(session.id, 'boss@eno.vn', later(500))
    expect(core.statusOf(paid, later(500))).toBe('paid')
    expect(await core.sayPaid(session.id, 'boss@eno.vn', later(600))).toEqual(paid) // a late second press changes nothing
  })
  it('keeps every record for the same year, and renews none', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    await core.startPayment(session.id, 'boss@eno.vn', T0)
    await core.sayPaid(session.id, 'boss@eno.vn', later(1))
    await core.markPaid(session.id, 'boss@eno.vn', later(2))
    const own = h.sets.filter(([k]) => k.startsWith(`pilot:chk:${session.id}`))
    expect(own.map(([k]) => k.split(':')[3] ?? 'session')).toEqual(['session', 'slot', 'said', 'paid'])
    expect(new Set(own.map(([, ex]) => ex))).toEqual(new Set([365 * 86_400]))
  })
  it('shows no QR for a checkout older than a week, nor when its lasting record fails', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    expect(await code(core.startPayment(session.id, 'boss@eno.vn', later(core.OPEN_DAYS * 24 + 1)))).toBe('expired')
    h.auditFails = true
    expect(await code(core.startPayment(session.id, 'boss@eno.vn', T0))).toBe('threw')
    expect(core.statusOf((await core.load(session.id))!, T0)).toBe('open')
  })
  it('lets the QR or a cancel win, never both', async () => {
    const a = (await core.create('p1', 'bike', 1, T0)).session
    await core.cancel(a.id, T0)
    expect(await code(core.startPayment(a.id, 'boss@eno.vn', T0))).toBe('cancelled')
    expect(await code(core.markPaid(a.id, 'boss@eno.vn', T0))).toBe('not_started')
    const b = (await core.create('p1', 'bike', 1, T0)).session
    await core.startPayment(b.id, 'boss@eno.vn', T0)
    expect(await code(core.cancel(b.id, T0))).toBe('already_started')
  })
  it('will not show a QR for a price that moved, an item that went, or with no bank set up', async () => {
    const { session } = await core.create('p1', 'bike', 1, T0)
    h.bank = false
    expect(await code(core.startPayment(session.id, 'boss@eno.vn', T0))).toBe('bank_unavailable')
    h.bank = true
    h.listings = [{ ...bike, price: 23_000_000 }]
    expect(await code(core.startPayment(session.id, 'boss@eno.vn', T0))).toBe('changed')
    h.listings = []
    expect(await code(core.startPayment(session.id, 'boss@eno.vn', T0))).toBe('changed')
  })
  it('answers not_found for a bad or unknown id', async () => {
    for (const id of ['', 'pcx_short', '../../x', `pcx_${'a'.repeat(22)}`]) expect(await code(core.startPayment(id, 'boss@eno.vn'))).toBe('not_found')
  })
})

describe('the tools', () => {
  it('show and cancel a checkout only for the person who made it', async () => {
    const { PILOT_TOOLS_BY_NAME, pilotToolDescriptors } = await import('./tools')
    expect(pilotToolDescriptors().map((t) => t.name)).toEqual(['search_products', 'create_checkout', 'get_checkout', 'cancel_checkout'])
    const made = (await PILOT_TOOLS_BY_NAME.get('create_checkout')!.handler('p1', { item_id: 'test-item', quantity: 1 })) as { id: string }
    expect(await code(PILOT_TOOLS_BY_NAME.get('get_checkout')!.handler('p2', { checkout_id: made.id }))).toBe('not_found')
    expect(await code(PILOT_TOOLS_BY_NAME.get('cancel_checkout')!.handler('p2', { checkout_id: made.id }))).toBe('not_found')
    expect(await PILOT_TOOLS_BY_NAME.get('get_checkout')!.handler('p1', { checkout_id: made.id })).toMatchObject({ status: 'requires_escalation' })
  })
})

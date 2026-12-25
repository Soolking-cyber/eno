import { beforeEach, describe, expect, it, vi } from 'vitest'

/** POST /api/conversations/[id]/messages — whatever fails between the send claim and the commit frees the claim. */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ kv: new Map<string, unknown>(), fail: '', inserted: 0, listingType: 'sell', negotiable: true }))
const boom = (at: string) => { if (h.fail === at) throw new Error(`${at} down`) }

vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => 'buyer-1', getAdmin: async () => null, isAdminEmail: () => false }))
vi.mock('@/lib/ratelimit', () => ({
  rateLimit: async () => ({ success: true, resetSec: 0 }),
  kv: {
    set: async (k: string, v: unknown, o?: Row) => { if (o?.nx && h.kv.has(k)) return null; h.kv.set(k, v); return 'OK' },
    get: async (k: string) => h.kv.get(k) ?? null,
    del: async (k: string) => { h.kv.delete(k); return 1 },
  },
}))
vi.mock('@/lib/enforcement', () => ({ messagingGate: async () => null }))
vi.mock('@/lib/offer-guard', () => ({ recordFixedPriceOfferAttempt: async () => boom('offer-guard') }))
vi.mock('@/lib/user-blocks', () => ({ isBlockedBetween: async () => { boom('blocks'); return false } }))
vi.mock('@/lib/ugc-filter', () => ({ refuseObjectionable: async () => { boom('filter'); return false } }))
vi.mock('@/lib/review-seat-listings', () => ({ reviewSeatMeetsTeacher: async () => { boom('seat'); return false } }))
vi.mock('@/lib/teachers/dm-quota', () => ({ mayWriteToTeacher: async () => { boom('teacher-quota'); return true }, sendToTeacherGuarded: async (_t: Row, f: (a: unknown[]) => unknown) => ({ sent: true, value: await f([]) }) }))
vi.mock('@/lib/messages', () => ({ insertMessage: async () => { boom('insert'); h.inserted += 1; return { id: `m${h.inserted}` } } }))
vi.mock('@/lib/partner-welcome', () => ({ maybeSendPartnerWelcome: async () => {} }))
vi.mock('@/lib/support-thread', () => ({ SUPPORT_SELLER_ID: 'support' }))
vi.mock('@/lib/whatsapp-bridge', () => ({ whatsappRecipientFor: async () => null }))
vi.mock('@/lib/whatsapp', () => ({ sendWhatsAppText: async () => ({ ok: true }) }))
vi.mock('next/server', async (orig) => ({ ...(await orig<Record<string, unknown>>()), after: () => boom('after') }))
vi.mock('@/lib/db', () => ({
  db: { conversation: { findUnique: async () => { boom('thread'); return { id: 'c1', buyerProfileId: 'buyer-1', sellerProfileId: 'seller-1', sellerId: 's1', lastMessageAt: null, listing: { id: 'L1', negotiable: h.negotiable, status: 'active', listingType: h.listingType } } } } },
}))

const { POST } = await import('./route')
const send = async (body: Row = {}) => (await POST(new Request('https://eno.vn/api/conversations/c1/messages', { method: 'POST', body: JSON.stringify({ body: 'hi', clientId: 'x1', ...body }) }) as never, { params: Promise.resolve({ id: 'c1' }) } as never)).status

beforeEach(() => { h.kv.clear(); h.fail = ''; h.inserted = 0; h.listingType = 'sell'; h.negotiable = true; vi.spyOn(console, 'error').mockImplementation(() => {}) })

describe('the send claim', () => {
  it.each(['thread', 'blocks', 'seat', 'filter', 'insert'])('⛔ a failure in "%s" frees it: the same retry is sent', async (at) => {
    h.fail = at
    expect(await send()).toBe(500)
    h.fail = ''
    expect(await send()).toBe(200)
    expect(h.inserted).toBe(1)
  })

  it('⛔ …in the teacher quota and in the fixed-price record too', async () => {
    h.listingType = 'teacher'; h.fail = 'teacher-quota'
    expect(await send()).toBe(500)
    expect(h.kv.size).toBe(0)
    h.listingType = 'sell'; h.negotiable = false; h.fail = 'offer-guard'
    expect(await send({ offerAmount: 5 })).toBe(500)
    expect(h.kv.size).toBe(0)
  })

  it('⛔ a failure AFTER the commit keeps it: the retry gets the stored message, never a second one', async () => {
    h.fail = 'after'
    expect(await send()).toBe(500)
    h.fail = ''
    expect(await send()).toBe(200)
    expect(h.inserted).toBe(1)
  })
})

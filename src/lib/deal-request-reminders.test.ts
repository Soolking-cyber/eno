import { beforeEach, describe, expect, it, vi } from 'vitest'

// The seller's reminder about a buyer's "I bought this" (B, 2026-12-08): once per request, never into a closed chat, and the
// bell row carries no stored text (the bell words 'deal_request' / 'deal_request_reminder' itself).

type Row = Record<string, any>
const h = vi.hoisted(() => ({
  rows: [] as Row[],
  notifications: [] as Row[],
  pushes: [] as Row[],
  listing: { complianceStatus: null, verified: true, verificationNotes: null } as Row | null,
  blocked: false,
  findManyWhere: null as Row | null,
}))

vi.mock('server-only', () => ({}))
vi.mock('@/lib/push', () => ({ sendPushToProfile: async (id: string, p: Row) => { h.pushes.push({ id, ...p }); return 1 } }))
vi.mock('@/lib/user-blocks', () => ({ isBlockedBetween: async () => h.blocked }))
vi.mock('@/lib/db', () => ({
  db: {
    dealConfirmation: { findMany: async ({ where }: Row) => { h.findManyWhere = where; return h.rows } },
    notification: {
      findFirst: async ({ where }: Row) => h.notifications.find((n) => n.type === where.type && n.conversationId === where.conversationId && n.createdAt >= where.createdAt.gte) ?? null,
      create: async ({ data }: Row) => { h.notifications.push({ ...data, createdAt: new Date() }); return {} },
    },
    profile: { findUnique: async () => ({ locale: 'vi' }) },
    listing: { findUnique: async () => h.listing },
  },
}))

const { sendDealRequestReminders, notifyDealRequest } = await import('./deal-request-reminders')

const now = new Date('2026-12-10T03:00:00Z')
const row = (over: Row = {}): Row => ({ conversationId: 'c1', listingId: 'L1', sellerProfileId: 's', buyerProfileId: 'b', kind: 'purchase', updatedAt: new Date('2026-12-07T03:00:00Z'), ...over })

beforeEach(() => {
  h.rows = [row()]; h.notifications = []; h.pushes = []; h.blocked = false
  h.listing = { complianceStatus: null, verified: true, verificationNotes: null }
})

describe('the deal-request reminder', () => {
  it('asks only for requests waiting 48 h to 14 days with nothing standing on them', async () => {
    await sendDealRequestReminders(now)
    expect(h.findManyWhere).toMatchObject({ confirmedAt: null, revokedAt: null, declinedAt: null, reviewId: null })
    expect(h.findManyWhere!.updatedAt.lte.toISOString()).toBe('2026-12-08T03:00:00.000Z')
    expect(h.findManyWhere!.updatedAt.gte.toISOString()).toBe('2026-11-26T03:00:00.000Z')
  })

  it('one bell row (its own type, no stored body) and one push in the seller\'s language — then never again for that request', async () => {
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 1, pushed: 1 })
    expect(h.notifications).toHaveLength(1)
    expect(h.notifications[0]).toMatchObject({ recipientId: 's', type: 'deal_request_reminder', body: null, conversationId: 'c1' })
    expect(h.pushes[0]).toMatchObject({ title: 'Người mua vẫn đang chờ bạn xác nhận', url: '/messages/c1' })
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 0, pushed: 0 })
  })

  it('the immediate notice does not count as the reminder (its own type)', async () => {
    await notifyDealRequest(row() as Parameters<typeof notifyDealRequest>[0], false)
    expect(h.notifications[0]).toMatchObject({ type: 'deal_request', body: null })
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 1, pushed: 1 })
  })

  it('never into a closed chat: a block, a takedown, a licence hold', async () => {
    h.blocked = true
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 0, pushed: 0 })
    h.blocked = false; h.listing = { complianceStatus: 'taken_down', verified: true, verificationNotes: null }
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 0, pushed: 0 })
    h.listing = { complianceStatus: null, verified: false, verificationNotes: 'licence:held' }
    expect(await sendDealRequestReminders(now)).toEqual({ reminded: 0, pushed: 0 })
    expect(h.notifications).toEqual([])
  })
})

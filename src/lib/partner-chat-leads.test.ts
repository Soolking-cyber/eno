import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * The partner leads export (src/lib/partner-chat-leads.ts). A fake database records the one query, so the tests prove who is asked
 * about, what is left out, and that no message text is ever selected.
 */
type Q = { strings: readonly string[]; values: unknown[] }
const T = { sellers: [] as any[], rows: [] as any[], blocked: new Map<string, string[]>(), profiles: [] as { id: string }[], asked: [] as Q[],
  shopBlocks: [] as { blockerProfileId: string; sellerId: string }[], personBlocks: [] as { blockerProfileId: string; blockedProfileId: string }[] }

vi.mock('@/lib/partner-inbox', () => ({ ENO_OWN_STORE: 'eno-trading', partnerInboxSellers: vi.fn(async () => T.sellers) }))
vi.mock('@/lib/user-blocks', () => ({ blockedConversationIds: vi.fn(async (me: string) => T.blocked.get(me) ?? []) }))
vi.mock('@/lib/db', () => ({
  db: {
    $queryRaw: vi.fn(async (q: Q) => { T.asked.push(q); return T.rows }),
    profile: { findMany: vi.fn(async ({ where }: any) => T.profiles.filter((p) => where.id.in.includes(p.id))) },
    sellerBlock: { findMany: vi.fn(async ({ where }: any) => T.shopBlocks.filter((b) => where.blockerProfileId.in.includes(b.blockerProfileId) && where.sellerId.in.includes(b.sellerId))) },
    forumUserBlock: { findMany: vi.fn(async ({ where }: any) => T.personBlocks.filter((b) => where.OR.some((w: any) => w.blockerProfileId.in.includes(b.blockerProfileId) && w.blockedProfileId.in.includes(b.blockedProfileId)))) },
  },
}))

const { partnerLeadsAfter, goneBuyers, blockedPairs } = await import('./partner-chat-leads')

const shop = (id: string, handle: string, ownerId: string | null = null) => ({ id, name: handle.toUpperCase(), ownerId, officialPartner: true, handle: { handle } })
const sql = (q: Q) => q.strings.join('?')
const row = (id: string, at: string, sellerId = 's1') => ({ id, chat_id: id.split(':')[0], first_at: at, seller_id: sellerId, listing_id: 'L1', title: 'Flat', buyer_id: 'b-1', display_name: 'Lan', email: 'lan@x.vn', phone: '+849', locale: 'vi' })

beforeEach(() => {
  T.sellers = [shop('s1', 'goplus', 'o-1'), shop('s2', 'eno-trading', 'o-2'), shop('s3', 'karplus')]
  T.rows = []
  T.blocked = new Map([['o-1', ['c-blocked']]])
  T.asked = []
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn/')
})

describe('partnerLeadsAfter', () => {
  it('asks only about partner shops (never eno’s own store), leaves out blocked chats and the shops’ owners, and never selects a message', async () => {
    await partnerLeadsAfter(new Date('2026-12-01T00:00:00Z'), 'c0', 50)
    expect(T.asked).toHaveLength(1)
    const q = T.asked[0]!
    expect(q.values).toContainEqual(['s1', 's3'])
    expect(q.values).toContainEqual(['c-blocked'])
    expect(q.values).toContainEqual(['o-1'])
    expect(q.values).toContain('2026-12-01T00:00:00.000Z')
    expect(q.values).toContain('c0')
    expect(q.values).toContain(50)
    expect(sql(q)).not.toMatch(/\bbody\b|lastMessageText|metaJson/)
    // a chat counts from the person's own first message, and eno's staff addresses are left out
    expect(sql(q)).toMatch(/"senderProfileId" = c\."buyerProfileId"/)
    expect(sql(q)).toMatch(/prev IS NULL OR at - prev > make_interval\(days => \?::int\)/)
    expect(sql(q)).toMatch(/ELSE chat_id \|\| ':' \|\| msg_id END/)
    // people who blocked the shop or its owner are never leads
    expect(sql(q)).toMatch(/NOT EXISTS \(SELECT 1 FROM "SellerBlock" sb WHERE sb\."blockerProfileId" = c\."buyerProfileId" AND sb\."sellerId" = c\."sellerId"\)/)
    expect(sql(q)).toMatch(/NOT EXISTS \(SELECT 1 FROM "ForumUserBlock" ub WHERE ub\."blockerProfileId" = c\."buyerProfileId" AND ub\."blockedProfileId" = c\."sellerProfileId"\)/)
    expect(q.values).toContain(30)
    expect(q.values).toContain('@eno\\.(vn|forum)$')
  })

  it('maps each row to a lead with its shop, listing and chat links; a full page gives the next cursor', async () => {
    T.rows = [row('c1', '2026-12-02T01:02:03.004Z'), row('c2', '2026-12-02T01:02:03.004Z', 's3')]
    const r = await partnerLeadsAfter(new Date(0), '', 2)
    expect(r.leads[0]).toEqual({
      conversationId: 'c1', firstAt: '2026-12-02T01:02:03.004Z',
      shop: { handle: 'goplus', sellerId: 's1', name: 'GOPLUS' },
      buyer: { id: 'b-1', name: 'Lan', email: 'lan@x.vn', phone: '+849', locale: 'vi' },
      listing: { id: 'L1', title: 'Flat', url: 'https://eno.vn/listings/L1' },
    })
    expect(JSON.stringify(r.leads)).not.toMatch(/messages\//)
    expect(r.leads[1]!.shop.handle).toBe('karplus')
    // a person back after 30 days of quiet: its own key (the chat and the first message of the return)
    T.rows = [row('c1:m9', '2026-12-09T00:00:00.000Z')]
    const back = await partnerLeadsAfter(new Date(0), '', 5)
    expect(back.leads[0]!.conversationId).toBe('c1:m9')
    T.rows = [row('c1', '2026-12-02T01:02:03.004Z'), row('c2', '2026-12-02T01:02:03.004Z', 's3')]
    expect(r.next).toEqual({ after: '2026-12-02T01:02:03.004Z', afterId: 'c2' })
    T.rows = [row('c3', '2026-12-03T00:00:00.000Z')]
    expect((await partnerLeadsAfter(new Date(0), '', 2)).next).toBeNull()
  })

  it('caps the page at 200, and asks nothing when no partner shop resolves', async () => {
    await partnerLeadsAfter(new Date(0), '', 10_000)
    expect(T.asked[0]!.values).toContain(200)
    T.sellers = [shop('s2', 'eno-trading')]
    T.asked = []
    expect(await partnerLeadsAfter(new Date(0), '', 5)).toEqual({ leads: [], next: null })
    expect(T.asked).toHaveLength(0)
  })
})

describe('goneBuyers', () => {
  it('names the asked accounts that no longer exist, ignoring anything that is not an account id', async () => {
    const a = '11111111-1111-4111-8111-111111111111'
    const b = '22222222-2222-4222-8222-222222222222'
    T.profiles = [{ id: a }]
    expect(await goneBuyers([a, b, b.toUpperCase(), 'nope'])).toEqual([b])
    expect(await goneBuyers([])).toEqual([])
  })
})

describe('blockedPairs', () => {
  it('names who has since blocked a partner shop or its owner, or was blocked by the owner, per shop; never eno’s own store; ignores anyone not asked about', async () => {
    const a = '11111111-1111-4111-8111-111111111111'
    const b = '22222222-2222-4222-8222-222222222222'
    const c = '33333333-3333-4333-8333-333333333333'
    const d = '44444444-4444-4444-8444-444444444444'
    T.sellers = [shop('s1', 'goplus', 'o1'), shop('s2', 'karplus', 'o2'), shop('s3', 'carbi', 'o2'), shop('s9', 'eno-trading', 'o9')]
    T.shopBlocks = [{ blockerProfileId: a, sellerId: 's1' }, { blockerProfileId: a, sellerId: 's9' }, { blockerProfileId: c, sellerId: 's1' }]
    T.personBlocks = [{ blockerProfileId: b, blockedProfileId: 'o2' }, { blockerProfileId: 'o1', blockedProfileId: d }]
    const got = await blockedPairs([a, b, d, 'nope'])
    expect(got.sort((x, y) => (x.buyerId + x.sellerId).localeCompare(y.buyerId + y.sellerId))).toEqual([
      { buyerId: a, sellerId: 's1' }, { buyerId: b, sellerId: 's2' }, { buyerId: b, sellerId: 's3' }, { buyerId: d, sellerId: 's1' },
    ])
    expect(await blockedPairs([])).toEqual([])
  })
})

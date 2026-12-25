import { describe, expect, it, vi, beforeEach } from 'vitest'

/** The chat tools' own rules (messaging-tools.ts): disclosure, no contact/payment details, offers, budgets, scope of threads. */
const h = vi.hoisted(() => ({
  thread: null as Record<string, unknown> | null,
  sent: [] as { path: string; body: unknown; agent: unknown }[],
  email: 'buyer@example.com',
  emails: {} as Record<string, string>,
  convo: { buyerProfileId: 'p1', sellerProfileId: 'p9', seller: { ownerId: 'p9' } } as Record<string, unknown> | null,
  listing: { price: 5_000_000, listingType: 'sell', negotiable: true, sellerId: 's9', seller: { ownerId: 'p9' } } as Record<string, unknown> | null,
  existing: null as { id: string } | null,
  sameListing: null as { id: string } | null,
  limited: new Set<string>(),
}))

vi.mock('@/lib/ratelimit', () => ({
  rateLimit: async (bucket: string) => ({ success: !h.limited.has(bucket), limit: 1, remaining: 0, resetSec: 600 }),
}))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/log', () => ({ logInfo: () => {}, logError: () => {}, logWarn: () => {} }))
vi.mock('@/lib/db', () => ({
  db: {
    profile: { findUnique: async ({ where }: { where: { id: string } }) => ({ email: where.id === 'p1' ? h.email : (h.emails[where.id] ?? 'seller@example.com') }) },
    listing: { findFirst: async () => h.listing, findUnique: async () => ({ listingType: h.listing?.listingType ?? 'sell' }) },
    conversation: { findUnique: async () => h.convo, findMany: async () => [], findFirst: async ({ where }: { where: { listingId?: unknown } }) => (typeof where.listingId === 'string' ? h.sameListing : h.existing) },
  },
}))
const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status, headers: { 'content-type': 'application/json' } })
async function record(path: string, req: Request) {
  const { agentOf } = await import('@/lib/api/agent-actor')
  h.sent.push({ path, body: req.method === 'POST' ? await req.json() : null, agent: agentOf(req) })
}
vi.mock('@/app/api/conversations/route', () => ({
  GET: async () => json({ conversations: [] }),
  POST: async (req: Request) => { await record('start', req); return json({ id: 'cv1', created: true }) },
}))
vi.mock('@/app/api/conversations/[id]/route', () => ({
  GET: async (req: Request) => { await record('thread', req); return json(h.thread) },
}))
vi.mock('@/app/api/conversations/[id]/messages/route', () => ({
  POST: async (req: Request) => { await record('send', req); return json({ id: 'm9', kind: 'text' }) },
}))
vi.mock('@/app/api/conversations/[id]/offer/route', () => ({
  POST: async (req: Request) => { await record('offer', req); return json({ ok: true }) },
}))

import { MESSAGING_TOOLS, AI_PREFIX, agentTextProblem, offerProblem } from './messaging-tools'
import { ToolError } from './tool-types'
import { OAUTH_ISSUER } from '@/lib/api/oauth'

const AUTH = { keyId: 'k1', sellerId: 's1', profileId: 'p1', scopes: new Set(['messages:read', 'messages:write']) } as never
const tool = (n: string) => MESSAGING_TOOLS.find((t) => t.name === n)!
const call = (n: string, args: Record<string, unknown>) => tool(n).handler(AUTH, args)
const code = async (p: Promise<unknown>) => { try { await p; return 'ok' } catch (e) { return e instanceof ToolError ? e.code : String(e) } }

const msg = (id: string, mine: boolean, body: string, kind = 'text') => ({ id, mine, body, kind, createdAt: '2026-11-17T00:00:00.000Z', offerAmount: null, offerStatus: null })
const THREAD = (over: Record<string, unknown> = {}) => ({
  id: 'cv1', kind: 'listing', iAmSeller: false, teacher: null, counterpart: { name: 'Shop' },
  listing: { id: 'l1', title: 'Honda Vision', price: 18_000_000, priceUnit: null, negotiable: true },
  messages: [msg('m1', false, 'Hello')], ...over,
})

beforeEach(() => {
  h.sent = []; h.thread = THREAD(); h.email = 'buyer@example.com'; h.limited = new Set(); h.emails = {}
  h.convo = { buyerProfileId: 'p1', sellerProfileId: 'p9', seller: { ownerId: 'p9' } }
  h.listing = { price: 5_000_000, listingType: 'sell', negotiable: true, sellerId: 's9', seller: { ownerId: 'p9' } }
  h.existing = null
  h.sameListing = null
})

describe('agentTextProblem', () => {
  it('refuses phones, emails, outside links and account numbers; lets prices and eno links through', () => {
    expect(agentTextProblem('Call me on 0901 234 567')).toMatch(/phone/)
    expect(agentTextProblem('mail me: a.b@gmail.com')).toMatch(/email/)
    expect(agentTextProblem('add me on Zalo')).toMatch(/another app/)
    expect(agentTextProblem('dm @seller_hcm')).toMatch(/another app/)
    expect(agentTextProblem('STK １９０３４５６７８９１２')).not.toBeNull() // full-width digits
    expect(agentTextProblem('STK 1903\u200b4567\u200b8912')).not.toBeNull() // zero-width splits
    expect(agentTextProblem('see https://other.example/pay')).toMatch(/link/)
    expect(agentTextProblem('pay at bit.ly/xyz')).toMatch(/link/)
    // The host is the one a browser opens.
    const own = new URL(OAUTH_ISSUER).hostname
    expect(agentTextProblem(`see https://other.example\\.${own}/pay`)).toMatch(/link/)
    expect(agentTextProblem(`see https://${own}:x@192.0.2.1/pay`)).toMatch(/link/)
    expect(agentTextProblem(`see www.${own}/listings/x?a=1#b and https://${own}`)).toBeNull()
    expect(agentTextProblem('Chuyển khoản STK 1903 4567 8910 12 Techcombank')).toMatch(/long number/)
    expect(agentTextProblem('Would you take 35.000.000 đ? It is listed at 38,000,000.')).toBeNull()
    expect(agentTextProblem(`Is ${OAUTH_ISSUER}/listings/cmumdd7j604h49tq4ipbjg8w8 still available?`)).toBeNull() // this site's own links
    expect(agentTextProblem('2 bedrooms, 75 m2, floor 12')).toBeNull()
    expect(agentTextProblem('Between 35.000.000 - 36.000.000 đ?')).toBeNull() // a range is two prices
    expect(agentTextProblem('STK: 1903-4567-8910')).toMatch(/long number|bank account/)
    expect(agentTextProblem('STK 190.345.678.912 Techcombank')).toMatch(/bank account/) // dots do not make it a price
    expect(agentTextProblem('gọi 091.234.567.8')).not.toBeNull() // a leading 0 is never a price
    expect(agentTextProblem('Giá 1.250.000.000 đ, thương lượng')).toBeNull() // a 1.25 billion flat is a price
  })
})

describe('offerProblem', () => {
  it('wants whole VND near the asking price', () => {
    expect(offerProblem(3.5, 4_000_000)).toMatch(/3500000/) // "3.5 million" as 3.5
    expect(offerProblem(3_500_000, 4_000_000)).toBeNull()
    expect(offerProblem(500_000, 4_000_000)).toMatch(/under 20%/)
    expect(offerProblem(7_000_000, 4_000_000)).toMatch(/over 110%/) // a buyer's agent never overpays much
    expect(offerProblem(5_000_000, 4_000_000, 'seller')).toBeNull()
    expect(offerProblem(2_500_000, 4_000_000, 'seller')).toMatch(/under 70%/) // a seller's agent never undercuts much
    expect(offerProblem(20_000, null)).toMatch(/no asking price/) // nothing to anchor a binding offer to
  })
})

describe('offers have their own tool (Manufact policy review 2026-12-01: a binding offer needs its own confirmation)', () => {
  it('contact_seller and send_message take no amount and need a message; make_offer is destructive and needs one place', async () => {
    const { MESSAGING_TOOLS } = await import('./messaging-tools')
    const by = (n: string) => MESSAGING_TOOLS.find((t) => t.name === n)!
    for (const n of ['contact_seller', 'send_message']) {
      expect(Object.keys((by(n).input as unknown as { shape: Record<string, unknown> }).shape), n).not.toContain('offer_amount')
      expect(JSON.stringify(by(n).input), n).not.toMatch(/amount/)
    }
    expect(by('make_offer').annotations).toMatchObject({ readOnlyHint: false, destructiveHint: true, idempotentHint: false })
    expect(by('make_offer').description).toMatch(/binds them if the other side accepts/)
    expect(await code(call('send_message', { conversation_id: 'cv1' }))).toBe('empty')
    expect(await code(call('contact_seller', { listing_id: 'l1' }))).toBe('empty')
    expect(await code(call('make_offer', { amount: 4_500_000 }))).toBe('invalid_input')
    expect(await code(call('make_offer', { amount: 4_500_000, conversation_id: 'cv1', listing_id: 'l1' }))).toBe('invalid_input')
    expect(await code(call('make_offer', { conversation_id: 'cv1' }))).toBe('invalid_input')
    expect(h.sent.filter((s) => s.path !== 'thread')).toEqual([])
  })

  it('make_offer in a conversation sends the offer with its note, and answers its message id', async () => {
    const out = await call('make_offer', { conversation_id: 'cv1', amount: 4_500_000, message: 'Could you do this?' }) as Record<string, unknown>
    expect(h.sent.find((s) => s.path === 'send')!.body).toEqual({ body: `${AI_PREFIX}Could you do this?`, offerAmount: 4_500_000 })
    expect(out).toMatchObject({ conversation_id: 'cv1', created: false })
    expect(typeof out.message_id).toBe('string')
  })
})

describe('the chat tools', () => {
  it('mark every message as an AI\'s, and act as the person through the route', async () => {
    await call('send_message', { conversation_id: 'cv1', message: 'Is it still available?' })
    const send = h.sent.find((s) => s.path === 'send')!
    expect(send.body).toEqual({ body: `${AI_PREFIX}Is it still available?` })
    expect(send.agent).toEqual({ profileId: 'p1', keyId: 'k1' })
    h.sent = []
    await call('make_offer', { listing_id: 'l1', amount: 4_500_000 })
    // The text opens the thread; the offer goes through the thread's send, so the offer row itself carries "🤖 AI".
    expect(h.sent.find((s) => s.path === 'start')!.body).toEqual({ listingId: 'l1', message: '🤖 AI' })
    expect(h.sent.find((s) => s.path === 'send')!.body).toEqual({ body: '🤖 AI', offerAmount: 4_500_000 })
  })

  it('read with peek, and refuse threads agents are kept out of', async () => {
    await call('get_conversation', { conversation_id: 'cv1' })
    expect(h.sent[0]).toMatchObject({ path: 'thread', agent: { profileId: 'p1' } })
    for (const over of [{ teacher: { shared: false } }, { desk: 'rental' }, { kind: 'visa' }, { listing: null }]) {
      h.thread = THREAD(over)
      expect(await code(call('get_conversation', { conversation_id: 'cv1' }))).toBe('not_available_to_agents')
    }
  })

  it('say takes_offers by the same rule contact_seller enforces: never on a wanted ad or a job, whatever negotiable says', async () => {
    const takes = async () => ((await call('get_conversation', { conversation_id: 'cv1' })) as { listing: { takes_offers: boolean } }).listing.takes_offers
    expect(await takes()).toBe(true)
    for (const listingType of ['wanted', 'job']) { h.listing = { ...h.listing, listingType }; expect(await takes()).toBe(false) }
    h.listing = { ...h.listing, listingType: 'sell' }; h.thread = THREAD({ listing: { id: 'l1', title: 'x', price: 1, negotiable: false } })
    expect(await takes()).toBe(false)
  })

  it('refuse contact and payment details before anything is sent', async () => {
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'Zalo me 0912345678' }))).toBe('contact_details')
    expect(h.sent).toEqual([])
  })

  it('stop after three unanswered agent messages in a row', async () => {
    h.thread = THREAD({ messages: [msg('m1', false, 'Hi'), msg('m2', true, `${AI_PREFIX}a`), msg('m3', true, `${AI_PREFIX}b`), msg('m4', true, `${AI_PREFIX}c`)] })
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'd' }))).toBe('waiting_for_reply')
    h.thread = THREAD({ messages: [msg('m2', true, `${AI_PREFIX}a`), msg('m3', true, `${AI_PREFIX}b`), msg('m5', false, 'ok')] })
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'd' }))).toBe('ok')
  })

  it('refuse offers on a fixed-price listing before the route (no trust docked), and a teacher profile', async () => {
    h.thread = THREAD({ listing: { id: 'l1', title: 'x', price: 1_000_000, negotiable: false } })
    expect(await code(call('make_offer', { conversation_id: 'cv1', amount: 900_000 }))).toBe('not_negotiable')
    h.listing = { price: 5_000_000, listingType: 'sell', negotiable: false, sellerId: 's9', seller: { ownerId: 'p9' } }
    expect(await code(call('make_offer', { listing_id: 'l1', amount: 4_000_000 }))).toBe('not_negotiable')
    h.listing = { price: 0, listingType: 'teacher', negotiable: false, sellerId: 's9', seller: { ownerId: 'p9' } }
    expect(await code(call('contact_seller', { listing_id: 'l1', message: 'Hello' }))).toBe('not_available_to_agents')
    expect(h.sent.filter((s) => s.path !== 'thread')).toEqual([])
  })

  it('make_offer on a listing the person already talks about sends ONE message, offer and note together', async () => {
    h.sameListing = { id: 'cv1' }
    await call('make_offer', { listing_id: 'l1', message: 'Would you take this?', amount: 4_500_000 })
    expect(h.sent.filter((s) => s.path === 'start')).toEqual([])
    expect(h.sent.filter((s) => s.path === 'send').map((s) => s.body)).toEqual([{ body: `${AI_PREFIX}Would you take this?`, offerAmount: 4_500_000 }])
  })

  it('contact_seller into a thread the person already has with that seller keeps that thread\'s caps', async () => {
    h.existing = { id: 'cv1' }
    h.thread = THREAD({ messages: [msg('m2', true, `${AI_PREFIX}a`), msg('m3', true, `${AI_PREFIX}b`), msg('m4', true, `${AI_PREFIX}c`)] })
    expect(await code(call('contact_seller', { listing_id: 'l1', message: 'hello again' }))).toBe('waiting_for_reply')
    expect(h.sent.filter((s) => s.path === 'start')).toEqual([])
    h.listing = { price: 5_000_000, listingType: 'sell', negotiable: true, sellerId: 's9', seller: { ownerId: null } }
    expect(await code(call('contact_seller', { listing_id: 'l1', message: 'hi' }))).toBe('not_available_to_agents')
  })

  it('a store-review test account writes only to another seat, never a real person; and the per-person budgets hold', async () => {
    h.email = 'ai-review@eno.vn'
    // To a real person: refused before anything is sent, on every write path.
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'hi' }))).toBe('test_account')
    expect(await code(call('make_offer', { conversation_id: 'cv1', amount: 17_000_000 }))).toBe('test_account')
    expect(await code(call('decline_offer', { conversation_id: 'cv1', message_id: 'm1' }))).toBe('test_account')
    expect(await code(call('contact_seller', { listing_id: 'l1', message: 'hi' }))).toBe('test_account')
    expect(await code(call('make_offer', { listing_id: 'l1', amount: 4_500_000 }))).toBe('test_account')
    expect(h.sent.filter((s) => s.path !== 'thread')).toEqual([])
    // An ownerless side is no seat either.
    h.convo = { buyerProfileId: 'p1', sellerProfileId: null, seller: { ownerId: null } }
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'hi' }))).toBe('test_account')
    // A thread whose recorded seller is a seat but whose storefront now belongs to a real person: refused.
    h.emails = { p9: 'ai-review-2@eno.vn' }
    h.convo = { buyerProfileId: 'p1', sellerProfileId: 'p9', seller: { ownerId: 'p8' } }
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'hi' }))).toBe('test_account')
    // To the other seat (the seeded demo thread): allowed, from either side; the address match ignores case and spacing.
    h.emails = { p9: 'AI-Review-2@eno.vn ' }
    h.convo = { buyerProfileId: 'p1', sellerProfileId: 'p9', seller: { ownerId: 'p9' } }
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'hi' }))).toBe('ok')
    expect(await code(call('make_offer', { conversation_id: 'cv1', amount: 17_000_000 }))).toBe('ok')
    h.convo = { buyerProfileId: 'p9', sellerProfileId: 'p1', seller: { ownerId: 'p1' } }
    h.thread = THREAD({ iAmSeller: true })
    expect(await code(call('send_message', { conversation_id: 'cv1', message: 'yes' }))).toBe('ok')
    h.emails = {}
    h.convo = { buyerProfileId: 'p1', sellerProfileId: 'p9', seller: { ownerId: 'p9' } }
    h.email = 'buyer@example.com'
    h.limited.add('agent-thread-new')
    expect(await code(call('contact_seller', { listing_id: 'l1', message: 'hi' }))).toBe('rate_limited')
  })

  it('decline only: the route call says decline, and inputs are checked', async () => {
    await call('decline_offer', { conversation_id: 'cv1', message_id: 'm2' })
    expect(h.sent.find((s) => s.path === 'offer')!.body).toEqual({ messageId: 'm2', action: 'decline' })
    expect(await code(call('decline_offer', { conversation_id: '../x', message_id: 'm2' }))).toBe('invalid_input')
    expect(MESSAGING_TOOLS.map((t) => t.name)).not.toContain('accept_offer')
  })
})

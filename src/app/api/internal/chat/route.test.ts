import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/** WHAT FOLLOWS A MESSAGE OF THE RUST SERVICE: read from the row, once, after the answer. */
const later: (() => unknown)[] = []
vi.mock('next/server', async (load) => ({ ...(await load<object>()), after: (work: () => unknown) => { later.push(work) } }))
const findUnique = vi.hoisted(() => vi.fn())
const thread = vi.hoisted(() => vi.fn())
vi.mock('@/lib/db', () => ({ db: { message: { findUnique }, conversation: { findUnique: thread } } }))
const claimed = vi.hoisted(() => new Set<string>())
vi.mock('@/lib/ratelimit', () => ({ kv: { set: async (key: string) => (claimed.has(key) ? null : (claimed.add(key), 'OK')) } }))
const recordFixedPriceOfferAttempt = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/lib/offer-guard', () => ({ recordFixedPriceOfferAttempt }))
const maybeSendPartnerWelcome = vi.hoisted(() => vi.fn(async () => 'skipped'))
vi.mock('@/lib/partner-welcome', () => ({ maybeSendPartnerWelcome }))
const notifyTeacherOfSchoolMessage = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/lib/teachers/notify', () => ({ notifyTeacherOfSchoolMessage, isQuietGap: (at: string) => Date.now() - new Date(at).getTime() > 6 * 3_600_000 }))
const whatsappRecipientFor = vi.hoisted(() => vi.fn(async () => '84900000000'))
vi.mock('@/lib/whatsapp-bridge', () => ({ whatsappRecipientFor }))
const sendWhatsAppText = vi.hoisted(() => vi.fn(async () => ({ ok: true })))
vi.mock('@/lib/whatsapp', () => ({ sendWhatsAppText }))

const tellFirstLead = vi.hoisted(() => vi.fn(async () => {}))
vi.mock('@/lib/first-lead', () => ({ tellFirstLead }))

import { LISTING_REMOVED } from '@/lib/listing-removed'
import { POST } from './route'

const SECRET = 'for-tests-'.repeat(4)
const BUYER = '00000000-0000-4000-8000-0000000000b1'
const SELLER = '00000000-0000-4000-8000-0000000000b2'
const DAY_AGO = new Date(Date.now() - 86_400_000).toISOString()
const call = (body: unknown, secret = SECRET) =>
  POST(new Request('http://127.0.0.1:3001/api/internal/chat', {
    method: 'POST', body: JSON.stringify(body),
    headers: { host: '127.0.0.1:3001', 'x-eno-internal': secret, 'content-type': 'application/json' },
  }))
const row = (more: object = {}, listing: object | null = { id: 'l1', listingType: 'teacher', status: 'active' }) => ({
  body: 'hello', kind: 'text', createdAt: new Date(), senderProfileId: BUYER,
  conversation: { id: 'c1', buyerProfileId: BUYER, sellerProfileId: SELLER, listing }, ...more,
})
const all = [maybeSendPartnerWelcome, notifyTeacherOfSchoolMessage, sendWhatsAppText]
const run = async () => { for (const work of later.splice(0)) await work(); return all.map((one) => one.mock.calls.length) }

beforeEach(() => { later.length = 0; claimed.clear(); vi.clearAllMocks(); vi.stubEnv('ENO_INTERNAL_SECRET', SECRET) })
afterEach(() => vi.unstubAllEnvs())

describe('POST /api/internal/chat', () => {
  it('a buyer’s message: the welcome, and the bell of a teacher whose thread was quiet; asked twice, once', async () => {
    findUnique.mockResolvedValue(row())
    expect(await (await call({ sent: 'm1', before: DAY_AGO })).json()).toEqual({ ok: true })
    expect(all.every((one) => one.mock.calls.length === 0)).toBe(true)
    expect(await run()).toEqual([1, 1, 0])
    expect(notifyTeacherOfSchoolMessage).toHaveBeenCalledWith({ teacherProfileId: SELLER, conversationId: 'c1', listingId: 'l1' })
    expect((await call({ sent: 'm1', before: DAY_AGO })).status).toBe(200)
    expect(await run()).toEqual([1, 1, 0])
  })
  it.each([
    ['a thread that is not quiet', row(), new Date().toISOString(), [1, 0, 0]],
    ['a hidden teacher', row({}, { id: 'l1', listingType: 'teacher', status: 'hidden' }), DAY_AGO, [1, 0, 0]],
    ['a thing for sale', row({}, { id: 'l1', listingType: 'sell', status: 'active' }), DAY_AGO, [1, 0, 0]],
    ['an answer of the other side', row({ senderProfileId: SELLER }), DAY_AGO, [0, 0, 1]],
    ['an answer without words', row({ senderProfileId: SELLER, kind: 'offer', body: '' }), DAY_AGO, [0, 0, 0]],
    ['a card', row({ kind: 'visa_step' }), DAY_AGO, [0, 0, 0]],
    ['an old message', row({ createdAt: new Date(Date.now() - 600_000) }), DAY_AGO, [0, 0, 0]],
    ['no message', null, DAY_AGO, [0, 0, 0]],
  ])('%s', async (_, message, before, expected) => {
    findUnique.mockResolvedValue(message)
    expect((await call({ sent: 'm1', before })).status).toBe(200)
    expect(await run()).toEqual(expected)
  })
  it('a new thread: the seller hears of it, asked twice, once', async () => {
    thread.mockResolvedValue({ createdAt: new Date(), sellerProfileId: SELLER, listing: { id: 'l1', title: 'A chair', listingType: 'sell' } })
    expect((await call({ began: 'c1' })).status).toBe(200)
    expect(tellFirstLead).not.toHaveBeenCalled()
    await run()
    expect((await call({ began: 'c1' })).status).toBe(200)
    await run()
    expect(tellFirstLead.mock.calls).toEqual([[{ conversationId: 'c1', listingId: 'l1', listingTitle: 'A chair', sellerProfileId: SELLER }]])
  })
  it.each([
    ['no thread', null],
    ['an old one', { createdAt: new Date(Date.now() - 600_000), sellerProfileId: SELLER, listing: { id: 'l1', title: 'x', listingType: 'sell' } }],
    ['a shop without an owner', { createdAt: new Date(), sellerProfileId: null, listing: { id: 'l1', title: 'x', listingType: 'sell' } }],
    ['a thread without a listing', { createdAt: new Date(), sellerProfileId: SELLER, listing: null }],
    ['a teacher', { createdAt: new Date(), sellerProfileId: SELLER, listing: { id: 'l1', title: 'x', listingType: 'teacher' } }],
  ])('tells nobody of %s', async (_, row) => {
    thread.mockResolvedValue(row)
    expect((await call({ began: 'c1' })).status).toBe(200)
    await run()
    expect(tellFirstLead).not.toHaveBeenCalled()
  })
  it('sends the words of the row to the number that wrote in', async () => {
    findUnique.mockResolvedValue(row({ senderProfileId: SELLER, body: 'our answer' }, null))
    await call({ sent: 'm1', before: DAY_AGO })
    await run()
    expect(sendWhatsAppText.mock.calls).toEqual([['84900000000', 'our answer']])
  })
  it.each([
    ['the buyer of a fixed price', { buyerProfileId: BUYER, listing: { negotiable: false, listingType: 'sell', status: 'active' } }, [[BUYER]]],
    ['somebody else', { buyerProfileId: SELLER, listing: { negotiable: false, listingType: 'sell', status: 'active' } }, []],
    ['a price to talk about', { buyerProfileId: BUYER, listing: { negotiable: true, listingType: 'sell', status: 'active' } }, []],
    ['a job', { buyerProfileId: BUYER, listing: { negotiable: false, listingType: 'job', status: 'active' } }, []],
    ['a removed listing', { buyerProfileId: BUYER, listing: { negotiable: false, listingType: 'sell', status: LISTING_REMOVED } }, []],
    ['no listing', { buyerProfileId: BUYER, listing: null }, []],
    ['no thread', null, []],
  ])('a refused offer is counted before the answer, and only where it can be true: %s', async (_, row, counted) => {
    thread.mockResolvedValue(row)
    expect((await call({ fixedPriceOfferBy: BUYER, in: 'c1' })).status).toBe(200)
    expect(thread.mock.calls[0][0].where).toEqual({ id: 'c1' })
    expect(recordFixedPriceOfferAttempt.mock.calls).toEqual(counted)
  })
  it('⛔ takes nothing else, and nobody else', async () => {
    for (const body of [{}, { sent: 'm1' }, { sent: '../x', before: DAY_AGO }, { fixedPriceOfferBy: BUYER }, { fixedPriceOfferBy: 'x', in: 'c1' }, { fixedPriceOfferBy: BUYER, in: '../x' }, { fixedPriceOfferBy: BUYER, in: 'c1', sent: 'm1' }, { sent: 'm1', before: DAY_AGO, text: 'x' }]) expect((await call(body)).status).toBe(400)
    expect((await call({ fixedPriceOfferBy: BUYER, in: 'c1' }, 'x'.repeat(40))).status).not.toBe(200)
    expect(recordFixedPriceOfferAttempt).not.toHaveBeenCalled()
  })
})

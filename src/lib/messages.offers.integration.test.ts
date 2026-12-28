import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { randomUUID } from 'node:crypto'

/**
 * TWO OFFERS SENT AT ONCE, ON A REAL POSTGRES: one stays open and the others are countered, as when they are sent
 * one after the other. A fake database cannot show this — it is what READ COMMITTED lets each transaction see.
 *
 * OPT-IN, and only against a SCRATCH database whose NAME ends in `_it` (the reasons: teachers/dm-guard.integration.test.ts):
 *   OFFERS_IT=1 DATABASE_URL=postgresql://<you>@localhost:5432/offers_it bunx --bun vitest run src/lib/messages.offers.integration.test.ts
 */
const DB_NAME = /^postgres(?:ql)?:\/\/[^/]+\/([^/?#]+)/.exec(process.env.DATABASE_URL ?? '')?.[1] ?? ''
const RUN = process.env.OFFERS_IT === '1' && /_it$/.test(DB_NAME)

vi.mock('server-only', () => ({}))
vi.mock('next/server', async (orig) => ({ ...(await orig<Record<string, unknown>>()), after: () => {} }))

describe.skipIf(!RUN)('offers sent at the same moment', () => {
  let db: typeof import('@/lib/db').db
  let m: typeof import('@/lib/messages')
  const buyer = randomUUID()
  const owner = randomUUID()
  let sellerId = ''

  beforeAll(async () => {
    ;({ db } = await import('@/lib/db'))
    const [{ name }] = await db.$queryRaw<Array<{ name: string }>>`select current_database() as name`
    if (!/_it$/.test(name)) throw new Error(`refusing to write: connected to "${name}", not a scratch *_it database`)
    m = await import('@/lib/messages')
    await db.profile.createMany({ data: [{ id: buyer }, { id: owner }] })
    sellerId = (await db.seller.create({ data: { name: 'IT shop' }, select: { id: true } })).id
  }, 60_000)
  afterAll(async () => { await db?.$disconnect() })

  const thread = async () => {
    const c = await db.conversation.create({ data: { buyerProfileId: buyer, sellerId, sellerProfileId: owner }, select: { id: true } })
    return { id: c.id, buyerProfileId: buyer, sellerProfileId: owner, listingId: null, sellerId }
  }
  const pending = (conversationId: string) => db.message.count({ where: { conversationId, kind: 'offer', offerStatus: 'pending' } })

  it('leave one open, whoever sends them', async () => {
    for (let round = 0; round < 20; round++) {
      const convo = await thread()
      await Promise.all([1, 2, 3, 4].map((i) => m.insertMessage(convo, i % 2 ? buyer : owner, '', { kind: 'offer', offerAmount: i * 100_000 })))
      expect(await pending(convo.id)).toBe(1)
    }
  }, 60_000)

  it('and an answer given meanwhile neither fails nor leaves two open', async () => {
    for (let round = 0; round < 20; round++) {
      const convo = await thread()
      const first = await m.insertMessage(convo, buyer, '', { kind: 'offer', offerAmount: 100_000 })
      await Promise.all([
        m.insertMessage(convo, buyer, '', { kind: 'offer', offerAmount: 200_000 }),
        m.actOnOffer(convo, owner, first.id, round % 2 ? 'accept' : 'decline'),
        m.insertMessage(convo, owner, '', { kind: 'offer', offerAmount: 300_000 }),
      ])
      expect(await pending(convo.id)).toBe(1)
    }
  }, 60_000)
})

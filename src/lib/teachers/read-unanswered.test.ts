import { describe, expect, it, vi } from 'vitest'

// "Did you mean to reply?" (2026-12-22): who gets it, once, and never after the unread emails' last one.
vi.mock('server-only', () => ({}))
vi.mock('@/lib/unread', () => ({ liveForSeller: () => ({}) }))
vi.mock('@/lib/user-blocks', () => ({ blockedConversationIds: async () => ['blocked'] }))
vi.mock('@/lib/db', () => ({ db: {} }))
const { loadReadThreads, planReadEmails, claimReadEmail, readKind, readThreadDue } = await import('./read-unanswered')
const { episodeOf, planMessageEmails, kindFor } = await import('./message-emails')

const H = 3_600_000
/** 12:00 in Vietnam: outside the quiet hours. */
const NOW = Date.parse('2026-12-22T05:00:00Z')
const ago = (h: number) => new Date(NOW - h * H)
const thread = (o: object = {}) => ({ conversationId: 'c1', teacherProfileId: 't1', messageAt: ago(50), row: null, ...o })

describe('readThreadDue', () => {
  it('two days after the message, for a week', () => {
    expect([47, 49, 24 * 6, 24 * 8].map((h) => readThreadDue(thread({ messageAt: ago(h) }), NOW))).toEqual([false, true, true, false])
  })
  it('⛔ once per thread', () => {
    expect(readThreadDue(thread({ row: { emailedAt: ago(30), kind: readKind(ago(100)) } }), NOW)).toBe(false)
  })
  it('⛔ never after the third unread email about it — that one said it was the last', () => {
    expect(readThreadDue(thread({ messageAt: ago(100), row: { emailedAt: ago(27), kind: kindFor(3, ago(100)) } }), NOW)).toBe(false)
    expect(readThreadDue(thread({ messageAt: ago(50), row: { emailedAt: ago(60), kind: kindFor(3, ago(140)) } }), NOW)).toBe(true)
  })
  it('a day after any other email about the thread', () => {
    expect(readThreadDue(thread({ row: { emailedAt: ago(20), kind: kindFor(2, ago(50)) } }), NOW)).toBe(false)
    expect(readThreadDue(thread({ row: { emailedAt: ago(26), kind: kindFor(2, ago(50)) } }), NOW)).toBe(true)
  })
})

describe('planReadEmails', () => {
  it('one email per teacher; an unsubscribe, a recent email and the quiet hours hold', () => {
    const two = [thread(), thread({ conversationId: 'c2' })]
    expect(planReadEmails(two, new Map(), new Map(), NOW)).toMatchObject([{ teacherProfileId: 't1', due: [{ conversationId: 'c1' }, { conversationId: 'c2' }] }])
    expect(planReadEmails(two, new Map([['t1', { lastEmailAt: null, optedOutAt: ago(1) }]]), new Map(), NOW)).toEqual([])
    expect(planReadEmails(two, new Map([['t1', { lastEmailAt: ago(0.5), optedOutAt: null }]]), new Map(), NOW)).toEqual([])
    expect(planReadEmails([thread({ messageAt: ago(40) })], new Map(), new Map(), NOW + 11 * H)).toEqual([]) // 23:00 in Vietnam
  })
})

describe('loadReadThreads', () => {
  const row = (id: string, o: { sender?: string; reactions?: { profileId: string }[] } = {}) => ({
    id, buyerProfileId: 'b', sellerProfileId: 't1', teacherMessageEmail: null,
    messages: [{ senderProfileId: o.sender ?? 'b', createdAt: ago(50), reactions: o.reactions ?? [] }],
  })
  it('leaves out an answered chat (one that ended on the school’s “thanks” too), a reacted-to and a blocked one', async () => {
    const client = { conversation: { findMany: async () => [row('ok'), row('answered', { sender: 't1' }), row('reacted', { reactions: [{ profileId: 't1' }] }), row('blocked'), row('thanked')] }, message: { groupBy: async () => [{ conversationId: 'thanked', senderProfileId: 't1' }, { conversationId: 'ok', senderProfileId: 'b' }] } }
    expect((await loadReadThreads(client as never, NOW)).map((t) => t.conversationId)).toEqual(['ok'])
  })
})

describe('claimReadEmail', () => {
  const claim = async (now: object[], moved = 1) => {
    const writes: unknown[] = []
    const tx = {
      conversation: { findMany: async () => now }, message: { groupBy: async () => [] },
      teacherMessageEmailState: { create: async (a: unknown) => { writes.push(a) }, updateMany: async () => ({ count: 1 }) },
      teacherMessageEmailThread: { create: async (a: unknown) => { writes.push(a) }, updateMany: async (a: unknown) => { writes.push(a); return { count: moved } } },
    }
    const e = { teacherProfileId: 't1', due: [{ conversationId: 'c1', messageAt: ago(50), prev: null }], hadState: false, prevLastEmailAt: null }
    return { got: await claimReadEmail({ $transaction: (f: (t: unknown) => unknown) => f(tx) } as never, e, new Date(NOW)), writes }
  }
  const standing = (at: Date) => [{ id: 'c1', buyerProfileId: 'b', sellerProfileId: 't1', teacherMessageEmail: null, messages: [{ senderProfileId: 'b', createdAt: at, reactions: [] }] }]
  it('records the thread with the message it is about', async () => {
    const { got, writes } = await claim(standing(ago(50)))
    expect(got?.applied).toHaveLength(1)
    expect(writes[1]).toEqual({ data: { conversationId: 'c1', profileId: 't1', emailedAt: new Date(NOW), kind: readKind(ago(50)) } })
  })
  it('⛔ answered, or a newer message, since the plan → no email', async () => {
    expect((await claim([])).got).toBeNull()
    expect((await claim(standing(ago(1)))).got).toBeNull()
  })
})

describe('beside the unread emails', () => {
  it('a new message after the reminder starts an ordinary episode', () => {
    const w = [{ createdAt: ago(2), deletedAt: null }]
    expect(episodeOf(w, { emailedAt: ago(30), kind: readKind(ago(80)) }, NOW)).toEqual({ anchor: ago(2), stage: 0 })
  })
  it('⛔ a seller gets two emails, never a third; a teacher keeps three', () => {
    const t = (h: number) => [{ conversationId: 'c1', teacherProfileId: 's1', unread: 1, window: [{ createdAt: ago(h), deletedAt: null }] }]
    const stages = (h: number, row: object | null, who?: 'seller') =>
      planMessageEmails(t(h), new Map(row ? [['c1', row as never]] : []), new Map(), new Map(), NOW, who).flatMap((p) => p.due.map((d) => d.stage))
    expect(stages(2, null, 'seller')).toEqual([1])
    expect(stages(26, { emailedAt: ago(25), kind: kindFor(1, ago(26)) }, 'seller')).toEqual([2])
    expect(stages(80, { emailedAt: ago(50), kind: kindFor(2, ago(80)) }, 'seller')).toEqual([])
    expect(stages(80, null, 'seller')).toEqual([2])
    expect(stages(80, { emailedAt: ago(50), kind: kindFor(2, ago(80)) })).toEqual([3])
  })
})

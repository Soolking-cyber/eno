import { describe, expect, it } from 'vitest'
import {
  ACTION_CREDIT_WINDOW_MS, aggregateCells, buildExport, decodeCursor, encodeCursor, minCellFromEnv, resolveRange, suppress, weekKey, weekStartMs, weekStartFromKey,
  type Cell, type CohortInput, type SessionRow,
} from './outcome-cohorts'
import type { ListingEvent, MessageEvent, SellerReply } from './outcome-contract'

const DAY = 86400000
const W1 = weekStartFromKey('2026-11-02') as number // a Monday
const NOW = W1 + 40 * DAY

const sess = (id: string, atOffset = 1000, o: Partial<SessionRow> = {}): SessionRow => ({ id, startedAt: W1 + atOffset, channel: 'google_organic', family: 'listing', lang: 'en', market: 'national', ...o })
const empty = (): CohortInput => ({ sessions: [], listingClaims: [], sellerListings: [], conversationClaims: [], now: NOW })
const msg = (buyer: string, listing: string, at: number, extra: Partial<MessageEvent> = {}): MessageEvent => ({ messageId: `m-${buyer}-${listing}-${at}`, buyerId: buyer, sellerId: 'sellerP', listingId: listing, deliveredAt: at, ...extra })
const long: SellerReply = { at: 0, body: 'Yes it is still available, come see it', kind: 'text' }

describe('weeks', () => {
  it('Monday 00:00 UTC+7 boundaries', () => {
    expect(weekKey(W1)).toBe('2026-11-02')
    expect(weekKey(W1 - 1)).toBe('2026-10-26')
    expect(weekKey(weekStartMs(W1 + 3 * DAY))).toBe('2026-11-02')
    expect(weekStartFromKey('2026-11-03')).toBeNull() // a Tuesday
  })
})

describe('aggregateCells', () => {
  it('counts sessions and a first valid listing once; relisting is not a second first', () => {
    const input = empty()
    input.sessions = [sess('s1'), sess('s2', 2000)]
    const l = (id: string, at: number, state: ListingEvent['state'] = 'public'): ListingEvent => ({ sellerId: 'sel1', listingId: id, publicAt: at, state })
    input.sellerListings = [l('L1', W1 + 5000), l('L2', W1 + 9000)] // relist later
    input.listingClaims = [
      { sessionId: 's1', initiatedAt: W1 + 5000, listingId: 'L1', sellerId: 'sel1' },
      { sessionId: 's2', initiatedAt: W1 + 9000, listingId: 'L2', sellerId: 'sel1' }, // relisting in another session
      { sessionId: 's1', initiatedAt: W1 + 5100, listingId: 'L1', sellerId: 'sel1' }, // duplicate row / retry
    ]
    const [c] = aggregateCells(input)
    expect(c.eligibleSessions).toBe(2)
    expect(c.firstValidListings).toBe(1)
    expect(c.sessionsWithAction).toBe(1)
  })

  it('a held first attempt does not count, the later public one does', () => {
    const input = empty()
    input.sessions = [sess('s1')]
    input.sellerListings = [{ sellerId: 'a', listingId: 'H', publicAt: W1 + 10, state: 'held' }, { sellerId: 'a', listingId: 'P', publicAt: W1 + 20, state: 'public' }]
    input.listingClaims = [{ sessionId: 's1', initiatedAt: W1 + 1030, listingId: 'H', sellerId: 'a' }, { sessionId: 's1', initiatedAt: W1 + 1040, listingId: 'P', sellerId: 'a' }]
    expect(aggregateCells(input)[0].firstValidListings).toBe(1)
  })

  it('late reply after the week closed is credited to the ORIGINAL week; pending stays separate', () => {
    const t0 = W1 + 6 * DAY + 23 * 3600000 // late Sunday
    const input = empty()
    input.sessions = [sess('s1', t0 - W1 - 1000), sess('s2', t0 - W1 - 500)]
    input.now = t0 + 3 * DAY // next week already
    input.conversationClaims = [
      { sessionId: 's1', initiatedAt: t0, messages: [msg('b1', 'L', t0)], replies: [{ ...long, at: t0 + 2 * DAY }] },
      { sessionId: 's2', initiatedAt: t0, messages: [msg('b2', 'L', t0)], replies: [] },
    ]
    const cells = aggregateCells(input)
    expect(cells).toHaveLength(1)
    expect(cells[0].week).toBe('2026-11-02')
    expect(cells[0].qualifiedConversations).toBe(1)
    expect(cells[0].pendingConversations).toBe(1)
    expect(cells[0].sessionsWithAction).toBe(2)
    // later: the second gets a reply inside the window -> same original week updates
    input.conversationClaims[1].replies = [{ ...long, at: t0 + 6 * DAY }]
    input.now = t0 + 8 * DAY
    expect(aggregateCells(input)[0].qualifiedConversations).toBe(2)
    expect(aggregateCells(input)[0].pendingConversations).toBe(0)
  })

  it('window passed with no reply is expired, not pending', () => {
    const input = empty()
    input.sessions = [sess('s1')]
    input.now = W1 + 20 * DAY
    input.conversationClaims = [{ sessionId: 's1', initiatedAt: W1 + 2000, messages: [msg('b', 'L', W1 + 2000)], replies: [] }]
    const c = aggregateCells(input)[0]
    expect(c.expiredConversations).toBe(1)
    expect(c.pendingConversations).toBe(0)
  })

  it('same buyer-listing pair from two sessions or retries counts once (earliest session)', () => {
    const input = empty()
    input.sessions = [sess('s1', 1000, { channel: 'bing_organic' }), sess('s2', 2000)]
    const m = [msg('b', 'L', W1 + 3000)]
    input.conversationClaims = [
      { sessionId: 's2', initiatedAt: W1 + 3000, messages: m, replies: [{ ...long, at: W1 + 4000 }] },
      { sessionId: 's1', initiatedAt: W1 + 3500, messages: m, replies: [{ ...long, at: W1 + 4000 }] },
      { sessionId: 's1', initiatedAt: W1 + 3500, messages: m, replies: [{ ...long, at: W1 + 4000 }] },
    ]
    const cells = aggregateCells(input)
    expect(cells.reduce((a, c) => a + c.qualifiedConversations, 0)).toBe(1)
    expect(cells.find((c) => c.channel === 'bing_organic')!.qualifiedConversations).toBe(1)
  })

  it('excluded actors, self-contact, thin replies and undelivered messages never count', () => {
    const input = empty()
    input.sessions = [sess('s1'), sess('s2', 1100), sess('s3', 1200)]
    input.conversationClaims = [
      { sessionId: 's1', initiatedAt: W1 + 3000, messages: [msg('x', 'L1', W1 + 3000, { sellerId: 'x' })], replies: [{ ...long, at: W1 + 3500 }] },
      { sessionId: 's2', initiatedAt: W1 + 3000, messages: [msg('y', 'L2', W1 + 3000, { isStaff: true })], replies: [] },
      { sessionId: 's3', initiatedAt: W1 + 3000, messages: [msg('z', 'L3', W1 + 3000, { deliveredAt: null })], replies: [] },
    ]
    const c = aggregateCells(input)[0]
    expect(c.sessionsWithAction).toBe(0)
    expect(c.qualifiedConversations + c.pendingConversations + c.expiredConversations).toBe(0)
  })

  it('an action outside the 24h credit window is not that session\'s', () => {
    const input = empty()
    input.sessions = [sess('s1')]
    input.sellerListings = [{ sellerId: 'a', listingId: 'P', publicAt: W1, state: 'public' }]
    input.listingClaims = [{ sessionId: 's1', initiatedAt: W1 + 1000 + ACTION_CREDIT_WINDOW_MS + 1, listingId: 'P', sellerId: 'a' }]
    expect(aggregateCells(input)[0].firstValidListings).toBe(0)
  })

  it('missing / revoked consent and duplicate session rows', () => {
    const input = empty()
    input.sessions = [
      sess('ok', 1000, { consent: { state: 'granted', grantedAt: W1 - DAY } }),
      sess('ok', 1000), // duplicate import row
      sess('declined', 1000, { consent: { state: 'declined' } }),
      sess('unanswered', 1000, { consent: { state: 'unanswered' } }),
      sess('revoked', 1000, { consent: { state: 'revoked', grantedAt: W1 - DAY, revokedAt: W1 } }),
    ]
    expect(aggregateCells(input)[0].eligibleSessions).toBe(1)
  })
})

describe('suppress', () => {
  const cell = (channel: string, n: number, extra: Partial<Cell> = {}): Cell => ({ week: '2026-11-02', channel, family: 'listing', lang: 'en', market: 'national', eligibleSessions: n, sessionsWithAction: 0, firstValidListings: 0, qualifiedConversations: 0, pendingConversations: 0, expiredConversations: 0, ...extra })

  it('folds small cells into other and publishes it only when large enough', () => {
    const [w] = suppress([cell('a', 50), cell('b', 3), cell('c', 4), cell('d', 5)], 10)
    expect(w.cells.map((c) => c.channel)).toEqual(['a'])
    expect(w.other?.eligibleSessions).toBe(12)
    expect(w.other?.mergedCells).toBe(3)
    expect(w.complete).toBe(true)
  })
  it('complementary: a lone small cell would be recovered by subtraction, so the smallest published cell joins it', () => {
    const [w] = suppress([cell('a', 50), cell('b', 30), cell('c', 12), cell('d', 3)], 10)
    expect(w.cells.map((c) => c.channel).sort()).toEqual(['a', 'b'])
    expect(w.other?.mergedCells).toBe(2)
    expect(w.other?.eligibleSessions).toBe(15)
  })
  it('bucket still under k keeps absorbing; if impossible the week withholds', () => {
    const [w] = suppress([cell('a', 12), cell('b', 2)], 10)
    expect(w.cells).toHaveLength(0)
    expect(w.other?.eligibleSessions).toBe(14)
    const [tiny] = suppress([cell('a', 3), cell('b', 2)], 10)
    expect(tiny.other).toBeNull()
    expect(tiny.cells).toHaveLength(0)
    expect(tiny.complete).toBe(false)
    expect(tiny.withheldSmallWeek).toBe(true)
  })
  it('all cells large: nothing folded', () => {
    const [w] = suppress([cell('a', 10), cell('b', 11)], 10)
    expect(w.other).toBeNull()
    expect(w.cells).toHaveLength(2)
  })
  it('the exported document never contains a suppressed cell and is stable (same data, same snapshot)', () => {
    const pubs = suppress([cell('a', 50), cell('SECRET_SMALL', 3), cell('c', 4), cell('d', 5)], 10)
    const args = { publications: pubs, weekKeys: ['2026-11-02'], from: W1, toExclusive: W1 + 7 * DAY, k: 10, now: NOW }
    const a = buildExport(args)
    const b = buildExport({ ...args, now: NOW + 5000 })
    expect(JSON.stringify(a)).not.toContain('SECRET_SMALL')
    expect(a.snapshot).toBe(b.snapshot)
    expect(a.weeks[0].trackedSessions).toBe(62)
    expect(buildExport({ ...args, publications: suppress([cell('a', 51)], 10) }).snapshot).not.toBe(a.snapshot)
  })
})

describe('config, range and cursor', () => {
  it('min cell default 10, configurable, never below the floor', () => {
    expect(minCellFromEnv(undefined)).toBe(10)
    expect(minCellFromEnv('25')).toBe(25)
    expect(minCellFromEnv('2')).toBe(10)
    expect(minCellFromEnv('abc')).toBe(10)
  })
  it('bounded date range', () => {
    expect(resolveRange({ from: '2026-11-02', to: '2026-11-09' }, NOW)).toMatchObject({ ok: true, weekKeys: ['2026-11-02', '2026-11-09'] })
    expect(resolveRange({ from: '2026-11-03' }, NOW)).toEqual({ ok: false, error: 'bad_week' })
    expect(resolveRange({ from: '2025-01-06', to: '2026-11-09' }, NOW)).toEqual({ ok: false, error: 'range_too_long' })
    expect(resolveRange({ from: '2027-01-04', to: '2027-01-04' }, NOW)).toEqual({ ok: false, error: 'future_week' })
    expect(resolveRange({}, NOW)).toMatchObject({ ok: true })
  })
  it('cursor round trip and garbage', () => {
    expect(decodeCursor(encodeCursor(40, 'abc'))).toEqual({ offset: 40, snapshot: 'abc' })
    expect(decodeCursor('not-a-cursor')).toBeNull()
  })
})

import { describe, expect, it } from 'vitest'
import { handleJourneyBeacon } from './rental-journey-capture'
import { summariseJourney, type JourneyConv } from './rental-journey-metrics'
import type { MessageEvent, SellerReply } from './outcome-contract'
import type { Sql } from './outcome-store'

const H = 3_600_000
const D = 24 * H
const T0 = Date.parse('2026-11-03T03:00:00Z') // a Monday morning in HCMC
const msg = (buyer: string, listing: string, at: number | null, id = `${buyer}-${listing}-${at}`): MessageEvent => ({ messageId: id, buyerId: buyer, sellerId: 'seller', listingId: listing, deliveredAt: at })
const reply = (at: number, body = 'Yes, it is still available. Come on Saturday.'): SellerReply => ({ at, body, kind: 'text' })
const conv = (o: Partial<JourneyConv> & { buyer: string; listing: string; at: number | null }): JourneyConv => ({
  conversationId: `c-${o.buyer}-${o.listing}`, buyerId: o.buyer, listingId: o.listing, sellerId: 's', district: 'd1', kind: 'br1', listingStatus: 'active',
  messages: [msg(o.buyer, o.listing, o.at)], replies: [], confirmedBooking: false, contactSessions: 1, ...o,
})
const opts = { now: T0 + 30 * D, floor: 1, sessionsCaptured: true }
const only = (r: ReturnType<typeof summariseJourney>) => (r.cells.length === 1 ? r.cells[0] : null)

describe('rental journey measurement', () => {
  it('a qualified conversation with its response time, a booking and no viewing record', () => {
    const r = summariseJourney([conv({ buyer: 'b1', listing: 'L1', at: T0, replies: [reply(T0 + 5 * H)], confirmedBooking: true })], [], opts)
    const c = only(r)!
    expect(c).toMatchObject({ contacts: 1, qualified: 1, pending: 0, expired: 0, answered: 1, medianResponseHours: 5, confirmedBookings: 1, week: '2026-11-02' })
    expect(r.viewings.recorded).toBe(false) // no record exists: never a 0
  })
  it('a duplicate contact is ignored and its qualification is credited to the ORIGINAL week', () => {
    const first = conv({ buyer: 'b1', listing: 'L1', at: T0, replies: [] })
    // the same pair claimed again two weeks later, answered then: still ONE contact, counted in the first week, once
    const again = conv({ buyer: 'b1', listing: 'L1', at: T0 + 14 * D, conversationId: 'c-dup', replies: [reply(T0 + 14 * D + H)], contactSessions: 1 })
    const r = summariseJourney([again, first], [], { ...opts, now: T0 + 30 * D })
    const c = only(r)!
    expect(c.week).toBe('2026-11-02')
    expect(c.contacts).toBe(1)
    expect(c.duplicateContacts).toBe(1)
    // the duplicate's qualification is credited to the original cohort, once
    expect(c).toMatchObject({ qualified: 1, pending: 0, expired: 0 })
  })
  it('a late reply (next Monday) qualifies the original week even though it arrives in the next week', () => {
    const r = summariseJourney([conv({ buyer: 'b1', listing: 'L1', at: T0 + 5 * D + 10 * H, replies: [reply(T0 + 6 * D + 11 * H)] })], [], { ...opts, now: T0 + 8 * D })
    expect(only(r)).toMatchObject({ week: '2026-11-02', qualified: 1 })
  })
  it('pending is not a miss and expired is not qualified', () => {
    const r = summariseJourney([conv({ buyer: 'b1', listing: 'L1', at: T0 }), conv({ buyer: 'b2', listing: 'L2', at: T0 })], [], { ...opts, now: T0 + 2 * D })
    expect(only(r)).toMatchObject({ contacts: 2, pending: 2, qualified: 0, expired: 0 })
    const late = summariseJourney([conv({ buyer: 'b1', listing: 'L1', at: T0 })], [], { ...opts, now: T0 + 9 * D })
    expect(only(late)).toMatchObject({ pending: 0, expired: 1 })
  })
  it('an unavailable offer: the listing is gone and the thread never qualified', () => {
    const r = summariseJourney([conv({ buyer: 'b1', listing: 'L1', at: T0, listingStatus: 'expired' }), conv({ buyer: 'b2', listing: 'L2', at: T0, listingStatus: 'expired', replies: [reply(T0 + H)] })], [], opts)
    expect(only(r)).toMatchObject({ contacts: 2, unavailableOffers: 1, qualified: 1 })
  })
  it('self-contact, an undelivered message and a never-sent thread are not contacts', () => {
    const r = summariseJourney([conv({ buyer: 's9', listing: 'L1', at: T0, messages: [{ ...msg('s9', 'L1', T0), sellerId: 's9' }] }), conv({ buyer: 'b3', listing: 'L3', at: null })], [], opts)
    expect(r.cells).toEqual([])
    expect(r.otherByWeek).toEqual([])
  })
  it('empty results come only from consented-session events, and are null when that table is absent', () => {
    const c = conv({ buyer: 'b1', listing: 'L1', at: T0 })
    expect(only(summariseJourney([c], [{ week: '2026-11-02', district: 'd1', kind: 'br1', n: 4 }], opts))!.emptyResults).toBe(4)
    expect(only(summariseJourney([c], null, opts))!.emptyResults).toBeNull()
    expect(only(summariseJourney([c], [], { ...opts, sessionsCaptured: false }))!.duplicateContacts).toBeNull()
  })
  it('small cells fold into other, and one lone small cell takes the smallest published cell with it', () => {
    const big = Array.from({ length: 6 }, (_, i) => conv({ buyer: `a${i}`, listing: `A${i}`, at: T0, district: 'd1' }))
    const mid = Array.from({ length: 5 }, (_, i) => conv({ buyer: `m${i}`, listing: `M${i}`, at: T0, district: 'd3' }))
    const lone = conv({ buyer: 'z', listing: 'Z', at: T0, district: 'd9' })
    const r = summariseJourney([...big, ...mid, lone], [], { ...opts, floor: 5 })
    expect(r.cells.map((c) => c.district)).toEqual(['d1'])
    expect(r.otherByWeek).toHaveLength(1)
    expect(r.otherByWeek[0]).toMatchObject({ week: '2026-11-02', contacts: 6, mergedCells: 2 }) // d9 (1) + d3 (5)
    expect(JSON.stringify(r)).not.toMatch(/buyerId|listingId|conversationId|"a0"|"seller"/)
  })
  it('a lone small cell with nothing to fold into is WITHHELD, not published as other (contacts 1 / mergedCells 1)', () => {
    const lone = conv({ buyer: 'z', listing: 'Z', at: T0, district: 'd9' })
    const r = summariseJourney([lone], [], { ...opts, floor: 5 })
    expect(r.cells).toEqual([])
    expect(r.otherByWeek).toEqual([])
    expect(r.withheldWeeks).toEqual(['2026-11-02'])
    expect(r.notes.join(' ')).toMatch(/withheld/)
  })
  it('a cell with only empty results (0 contacts) does not make a lone one-contact cell look safe', () => {
    const lone = conv({ buyer: 'z', listing: 'Z', at: T0, district: 'd9' })
    const r = summariseJourney([lone], [{ week: '2026-11-02', district: 'd5', kind: 'br1', n: 3 }], { ...opts, floor: 5 })
    expect(r.otherByWeek).toEqual([])
    expect(r.cells).toEqual([])
  })
  it('suppression is PER WEEK: the report for a week does not change with the requested window, so overlapping windows cannot be differenced', () => {
    const W2 = T0 + 7 * D
    const mk = (n: number, at: number, d: string, p: string) => Array.from({ length: n }, (_, i) => conv({ buyer: `${p}${i}`, listing: `${p}L${i}`, at, district: d }))
    // week 1: d1 big (6), d3 mid (5), d9 lone (1). week 2: d1 big (6), d9 lone (1) and d3 (2).
    const w1 = [...mk(6, T0, 'd1', 'a'), ...mk(5, T0, 'd3', 'b'), ...mk(1, T0, 'd9', 'c')]
    const w2 = [...mk(6, W2, 'd1', 'e'), ...mk(2, W2, 'd3', 'f'), ...mk(1, W2, 'd9', 'g')]
    const o = { ...opts, floor: 5, now: W2 + 30 * D }
    const only1 = summariseJourney(w1, [], o)
    const both = summariseJourney([...w1, ...w2], [], o)
    // week 1 reads the same alone and inside a longer window
    expect(both.otherByWeek.find((x) => x.week === '2026-11-02')).toEqual(only1.otherByWeek[0])
    expect(both.cells.filter((c) => c.week === '2026-11-02')).toEqual(only1.cells)
    // week 2's two small cells (2 + 1 = 3 < 5) take d1's cell with them: the bucket is its own week's
    expect(both.otherByWeek.find((x) => x.week === '2026-11-09')).toMatchObject({ contacts: 9, mergedCells: 3 })
    // a week whose small cells cannot be made safe is withheld by name, not folded into another week
    const lone = summariseJourney([...w1, ...mk(1, W2, 'd9', 'h')], [], o)
    expect(lone.withheldWeeks).toEqual(['2026-11-09'])
    expect(lone.otherByWeek.map((x) => x.week)).toEqual(['2026-11-02'])
    expect(both.other).toBeNull()
    expect(both.version).toBe('1.1.0')
  })
})

describe('journey beacon', () => {
  const sid = 'abcdef0123456789abcd'
  const fake = (started: number | null) => {
    const calls: unknown[][] = []
    const sql: Sql = {
      query: async () => (started == null ? [] : [{ t: new Date(started) }]) as never,
      exec: async (_t, p) => { calls.push(p ?? []); return 1 },
    }
    return { sql, calls }
  }
  const ok = { consent: true, bot: false, staff: false }
  const now = Date.parse('2026-12-12T10:00:00Z')
  it('records an empty result for a consented session', async () => {
    const f = fake(now - H)
    expect(await handleJourneyBeacon(f.sql, { sid, kind: 'empty_result', district: 'd1', band: 'br1' }, ok, now)).toEqual({ status: 'recorded' })
    expect(f.calls[0]).toEqual([sid, 'empty_result', 'd1', 'br1'])
  })
  it('stores nothing without consent, for a bot, staff, or a session that does not exist', async () => {
    for (const [g, started] of [[{ ...ok, consent: false }, now - H], [{ ...ok, bot: true }, now - H], [{ ...ok, staff: true }, now - H], [ok, null]] as const) {
      const f = fake(started)
      expect((await handleJourneyBeacon(f.sql, { sid, kind: 'empty_result', district: 'd1', band: 'br1' }, g, now)).status).toBe('skipped')
      expect(f.calls).toEqual([])
    }
  })
  it('refuses an unknown kind, district or band and a bad id', async () => {
    const f = fake(now - H)
    for (const b of [{ sid, kind: 'x' }, { sid, kind: 'empty_result', district: 'free text' }, { sid, kind: 'empty_result', band: 'br9' }, { sid: 'short', kind: 'empty_result' }]) {
      expect((await handleJourneyBeacon(f.sql, b, ok, now)).status).toBe('invalid')
    }
    expect(f.calls).toEqual([])
  })
})

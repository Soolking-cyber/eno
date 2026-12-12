import { describe, expect, it } from 'vitest'
import {
  OUTCOME_CONTRACT_VERSION, QUALIFICATION_WINDOW_MS as W, GA_EVENT_SUCCESS_STATES,
  consentDecision, consentHeldAt, actorExclusion, classifyListingEvent, firstValidListingBySeller,
  classifyConversation, summariseConversations, isSubstantiveReply, buildAttribution, sanitizeLabel,
  redactSearchEvent, type MessageEvent, type ListingEvent,
} from './outcome-contract'

const T0 = Date.UTC(2026, 11, 1)
const msg = (o: Partial<MessageEvent> = {}): MessageEvent => ({ messageId: 'm1', buyerId: 'b', sellerId: 's', listingId: 'l', deliveredAt: T0, ...o })
const reply = { at: T0 + 1000, body: 'Yes it is still available, come see it tomorrow', kind: 'text' }
const listing = (o: Partial<ListingEvent> = {}): ListingEvent => ({ sellerId: 's1', listingId: 'a', publicAt: T0, state: 'public', ...o })
const BOT = 'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)'

describe('contract', () => {
  it('is versioned and maps the four GA events', () => {
    expect(OUTCOME_CONTRACT_VERSION).toBe('1.0.0')
    expect(Object.keys(GA_EVENT_SUCCESS_STATES).sort()).toEqual(['generate_lead', 'post_listing', 'search', 'view_item'])
  })
})

describe('consent', () => {
  it('granted allows, declined/revoked/unanswered never', () => {
    expect(consentDecision({ state: 'granted' }).sendAnalytics).toBe(true)
    for (const state of ['declined', 'revoked', 'unanswered'] as const) {
      const d = consentDecision({ state })
      expect(d).toEqual({ sendAnalytics: false, persistFirstTouch: false, purgeFirstTouch: true, attributable: false })
    }
    expect(consentDecision(null).sendAnalytics).toBe(false)
  })
  it('revocation closes the window at revokedAt, not retroactively before it', () => {
    const c = { state: 'revoked' as const, grantedAt: 100, revokedAt: 200 }
    expect(consentHeldAt(c, 99)).toBe(false)
    expect(consentHeldAt(c, 100)).toBe(true)
    expect(consentHeldAt(c, 199)).toBe(true)
    expect(consentHeldAt(c, 200)).toBe(false)
    expect(consentHeldAt({ state: 'declined' }, 5)).toBe(false)
    expect(consentHeldAt({ state: 'revoked', grantedAt: 100 }, 150)).toBe(false)
  })
  it('a re-grant after a revoke counts only from the new grant', () => {
    const c = { state: 'granted' as const, grantedAt: 300, revokedAt: 200 }
    expect(consentHeldAt(c, 250)).toBe(false)
    expect(consentHeldAt(c, 300)).toBe(true)
  })
})

describe('exclusions', () => {
  it('staff, test, bot, spam each excluded', () => {
    expect(actorExclusion({ isStaff: true })).toBe('staff')
    expect(actorExclusion({ isTest: true })).toBe('test')
    expect(actorExclusion({ userAgent: BOT })).toBe('bot')
    expect(actorExclusion({ isSpam: true })).toBe('spam')
    expect(actorExclusion({ userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0) Safari/604.1' })).toBeNull()
  })
})

describe('first valid public listing', () => {
  it('counts public, drops held/rejected/removed/draft', () => {
    expect(classifyListingEvent(listing()).counted).toBe(true)
    expect(classifyListingEvent(listing({ state: 'held' })).reason).toBe('not_public')
    expect(classifyListingEvent(listing({ state: 'draft' })).reason).toBe('not_public')
    expect(classifyListingEvent(listing({ state: 'rejected' })).reason).toBe('rejected_item')
    expect(classifyListingEvent(listing({ state: 'removed' })).reason).toBe('rejected_item')
    expect(classifyListingEvent(listing({ isStaff: true })).reason).toBe('staff')
    expect(classifyListingEvent(listing({ userAgent: BOT })).reason).toBe('bot')
  })
  it('one per seller, earliest, order independent; held first listing does not use up the slot', () => {
    const evs = [listing({ listingId: 'c', publicAt: T0 + 50 }), listing({ listingId: 'b', publicAt: T0 + 10 }), listing({ listingId: 'h', publicAt: T0 - 5, state: 'held' }), listing({ sellerId: 's2', listingId: 'z' })]
    const r = firstValidListingBySeller(evs)
    expect(r.firsts.map((e) => e.listingId).sort()).toEqual(['b', 'z'])
    expect(firstValidListingBySeller([...evs].reverse()).firsts.map((e) => e.listingId).sort()).toEqual(['b', 'z'])
  })
  it('retries (same attemptKey) and relisting never add a second', () => {
    const r = firstValidListingBySeller([listing({ listingId: 'a', attemptKey: 'k' }), listing({ listingId: 'a2', publicAt: T0 + 1, attemptKey: 'k' })])
    expect(r.firsts).toHaveLength(1)
    expect(r.dropped.some((d) => d.reason === 'retry')).toBe(true)
  })
})

describe('qualified conversation', () => {
  const at = (messages: MessageEvent[], replies: any[], now: number, qualification?: any) => classifyConversation({ messages, replies, now, qualification })
  it('no delivered message = no contact (retry of an undelivered send)', () => {
    expect(at([msg({ deliveredAt: null })], [reply], T0).status).toBe('no_contact')
    expect(at([], [], T0).status).toBe('no_contact')
  })
  it('delivered with no reply is pending, then expired after the window', () => {
    expect(at([msg()], [], T0 + 5).status).toBe('pending')
    expect(at([msg()], [], T0 + W).status).toBe('pending')
    expect(at([msg()], [], T0 + W + 1).status).toBe('expired')
  })
  it('substantive reply qualifies; window edges inclusive at +7d, out at +7d+1ms', () => {
    const r = (t: number) => ({ ...reply, at: t })
    expect(at([msg()], [r(T0 + W)], T0 + W + 99).status).toBe('qualified')
    expect(at([msg()], [r(T0 + W + 1)], T0 + W + 99).status).toBe('expired')
    expect(at([msg()], [r(T0)], T0).status).toBe('qualified')
    expect(at([msg()], [r(T0 - 1)], T0).status).toBe('pending')
  })
  it('thin, automated, system replies do not qualify; offers do', () => {
    expect(isSubstantiveReply({ at: 1, body: 'ok!!!!!!!!!!!!' })).toBe(false)
    expect(isSubstantiveReply({ at: 1, body: 'Is still available, thanks', automated: true })).toBe(false)
    expect(isSubstantiveReply({ at: 1, kind: 'system', body: 'a long enough system line' })).toBe(false)
    expect(isSubstantiveReply({ at: 1, kind: 'offer' })).toBe(true)
    expect(isSubstantiveReply({ at: 1, body: 'Còn hàng bạn nhé, mai xem' })).toBe(true)
    expect(at([msg()], [{ at: T0 + 5, body: 'ok' }], T0 + 10).status).toBe('pending')
  })
  it('confirmed qualification works without a reply, but only in-window', () => {
    expect(at([msg()], [], T0 + 10, { at: T0 + 5 }).status).toBe('qualified')
    expect(at([msg()], [], T0 + W + 10, { at: T0 + W + 1 }).status).toBe('expired')
  })
  it('self-contact, staff, bot, test, spam and rejected items are excluded', () => {
    expect(at([msg({ buyerId: 's' })], [reply], T0).reason).toBe('self_contact')
    expect(at([msg({ isStaff: true })], [reply], T0).reason).toBe('staff')
    expect(at([msg({ userAgent: BOT })], [reply], T0).reason).toBe('bot')
    expect(at([msg({ isTest: true })], [reply], T0).reason).toBe('test')
    expect(at([msg({ isSpam: true })], [reply], T0).reason).toBe('spam')
    expect(at([msg({ listingState: 'rejected' })], [reply], T0)).toMatchObject({ status: 'excluded', reason: 'rejected_item' })
  })
  it('retries repeat a messageId and never move the anchor', () => {
    const v = at([msg({ deliveredAt: T0 }), msg({ deliveredAt: T0 + 3 * 86400000 })], [], T0 + W + 1)
    expect(v.anchorAt).toBe(T0)
    expect(v.status).toBe('expired')
  })
  it('summary dedups to one qualification per pair and keeps pending distinct', () => {
    const q1 = at([msg()], [reply], T0 + 9)
    const q2 = at([msg({ messageId: 'm2' })], [{ ...reply, at: T0 + 500 }], T0 + 9)
    const pend = at([msg({ buyerId: 'b2', listingId: 'l2' })], [], T0 + 9)
    const exp = at([msg({ buyerId: 'b3' })], [], T0 + W + 9)
    const bad = at([msg({ buyerId: 's' })], [reply], T0)
    const r = summariseConversations([q1, q2, pend, pend, exp, bad])
    expect(r.qualified).toHaveLength(1)
    expect(r.qualified[0].qualifiedAt).toBe(T0 + 500)
    expect(r.pending).toHaveLength(1)
    expect(r.expired).toHaveLength(1)
    expect(r.excluded).toHaveLength(1)
  })
})

describe('attribution', () => {
  const ft = { source: 'Google', medium: 'organic', landingAt: '2026-11-01T00:00:00Z' }
  const ss = { source: 'facebook', medium: 'social' }
  const granted = { state: 'granted' as const, grantedAt: T0 - 1000 }
  it('keeps first touch and session separate', () => {
    const a = buildAttribution({ firstTouch: ft, session: ss, consent: granted, at: T0 })
    expect(a.firstTouch?.source).toBe('google')
    expect(a.session?.source).toBe('facebook')
  })
  it('nothing without consent: declined, revoked before the outcome, unanswered', () => {
    for (const consent of [{ state: 'declined' as const }, { state: 'revoked' as const, grantedAt: 1, revokedAt: T0 - 1 }, { state: 'unanswered' as const }, null]) {
      expect(buildAttribution({ firstTouch: ft, session: ss, consent, at: T0 })).toEqual({ firstTouch: null, session: null })
    }
  })
  it('strips personal identifiers from labels', () => {
    expect(sanitizeLabel('a@b.com')).toBeUndefined()
    expect(sanitizeLabel('0901 234 567')).toBeUndefined()
    expect(sanitizeLabel('x?gclid=abc')).toBeUndefined()
    expect(sanitizeLabel('  Newsletter ')).toBe('newsletter')
    expect(buildAttribution({ firstTouch: { source: 'me@x.vn', medium: 'email' }, consent: granted, at: T0 }).firstTouch).toBeNull()
  })
})

describe('search privacy', () => {
  it('never returns the term', () => {
    const r = redactSearchEvent({ term: 'nguyen van a 0901234567', results: 12, category: 'x' })
    expect(JSON.stringify(r)).not.toContain('nguyen')
    expect(r).toMatchObject({ hadTerm: true, resultsBucket: '10+' })
    expect(redactSearchEvent({ term: ' ', results: 0 })).toMatchObject({ hadTerm: false, resultsBucket: '0' })
    expect(redactSearchEvent({ term: 'a', results: 3 }).resultsBucket).toBe('1-9')
    expect(redactSearchEvent({}).resultsBucket).toBe('unknown')
  })
})

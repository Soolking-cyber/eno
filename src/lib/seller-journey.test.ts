import { describe, expect, it } from 'vitest'
import { journeyMetrics, type JourneyEvent } from './seller-journey'

const H = 3600_000
const T0 = Date.parse('2026-12-10T02:00:00Z')
const ev = (journeyId: string, sellerId: string, at: number, kind: JourneyEvent['kind'], extra: Partial<JourneyEvent> = {}): JourneyEvent => ({ journeyId, sellerId, at, kind, ...extra })

describe('seller journey metrics (local test listings)', () => {
  it('reports completion with quality: rejection, duplicate and abandonment beside time to completion', () => {
    const events: JourneyEvent[] = [
      // j1: submitted, moderation held it, corrected, double tap, then published after 40 minutes
      ev('j1', 's1', T0, 'started'), ev('j1', 's1', T0 + 5 * 60_000, 'submitted', { listingId: 'L1', attemptKey: 'a1' }), ev('j1', 's1', T0 + 6 * 60_000, 'held', { listingId: 'L1', attemptKey: 'a1' }),
      ev('j1', 's1', T0 + 20 * 60_000, 'submitted', { listingId: 'L1', attemptKey: 'a2' }), ev('j1', 's1', T0 + 20 * 60_000 + 500, 'duplicate_blocked', { attemptKey: 'a2' }),
      ev('j1', 's1', T0 + 40 * 60_000, 'published', { listingId: 'L1', attemptKey: 'a2' }),
      // j2: a second journey of the same seller publishes another: not a second first publication
      ev('j2', 's1', T0 + 2 * H, 'started'), ev('j2', 's1', T0 + 2 * H + 60_000, 'submitted', { listingId: 'L2', attemptKey: 'b1' }), ev('j2', 's1', T0 + 2 * H + 120_000, 'published', { listingId: 'L2', attemptKey: 'b1' }),
      // j3: refused, never came back
      ev('j3', 's2', T0, 'started'), ev('j3', 's2', T0 + 60_000, 'submitted', { attemptKey: 'c1' }), ev('j3', 's2', T0 + 61_000, 'rejected', { attemptKey: 'c1' }),
      // j4: opened the calculator and left
      ev('j4', 's3', T0, 'started'),
      // j5: still within the abandonment window
      ev('j5', 's4', T0 + 47 * H, 'started'),
    ]
    const m = journeyMetrics(events, T0 + 48 * H)
    expect(m.started).toBe(5)
    expect(m.submitted).toBe(3)
    expect(m.validPublications).toBe(1)
    expect(m.firstValidPublications).toEqual([{ sellerId: 's1', listingId: 'L1', at: T0 + 40 * 60_000 }])
    expect(m.timeToCompletionMs.j1).toBe(40 * 60_000)
    expect(m.timeToCompletionMs.j2).toBeNull() // a later listing is not the seller's first
    expect(m.medianTimeToCompletionMs).toBe(40 * 60_000)
    expect(m.rejectionRate).toEqual({ num: 1, den: 3, rate: 1 / 3 })
    expect(m.duplicateRate).toEqual({ num: 1, den: 5, rate: 0.2 }) // 4 submitted + 1 duplicate-blocked
    expect(m.abandonmentRate).toEqual({ num: 3, den: 5, rate: 0.6 }) // j2 (not its first), j3, j4; j5 is still inside the window
  })
  it('the same publish retried (same attempt key) counts once; held and staff never count', () => {
    const m = journeyMetrics([
      ev('a', 's1', T0, 'started'), ev('a', 's1', T0 + 1000, 'published', { listingId: 'L1', attemptKey: 'k' }), ev('a', 's1', T0 + 2000, 'published', { listingId: 'L1b', attemptKey: 'k' }),
      ev('b', 's2', T0, 'started'), ev('b', 's2', T0 + 1000, 'held', { listingId: 'L2' }),
      ev('c', 's3', T0, 'started'), ev('c', 's3', T0 + 1000, 'published', { listingId: 'L3', isStaff: true }),
    ], T0 + 100 * H)
    expect(m.validPublications).toBe(1)
    expect(m.firstValidPublications[0].sellerId).toBe('s1')
  })
  it('a zero denominator is null, never 0%', () => {
    const m = journeyMetrics([], T0)
    expect(m.rejectionRate.rate).toBeNull()
    expect(m.duplicateRate.rate).toBeNull()
    expect(m.abandonmentRate.rate).toBeNull()
    expect(m.medianTimeToCompletionMs).toBeNull()
  })
})

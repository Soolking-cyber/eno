import { describe, expect, it } from 'vitest'
import { APPLY_BY_MAX_DAYS, applyByDetail, applyByOf, applyByProblem, applyByWindow, isIsoDay, nativeFormClient, storedApplyBy, validThroughOf, vnDay } from './apply-by'
import { vnToday } from './job-listing'

// A job's "Apply by" day (owner, 2026-12-09): one window, one Vietnamese day, read by the wizard, the server and the markup.

/** 2026-12-09 16:59:59 UTC = 23:59:59 in Saigon, the last second of the 9th there. */
const LAST_SECOND_9TH = Date.parse('2026-12-09T16:59:59Z')
/** One second later it is the 10th in Saigon, still the 9th in UTC. */
const FIRST_SECOND_10TH = Date.parse('2026-12-09T17:00:00Z')

describe('the Vietnamese day', () => {
  it('turns at midnight in Saigon (UTC+7), not at midnight UTC', () => {
    expect(vnDay(LAST_SECOND_9TH)).toBe('2026-12-09')
    expect(vnDay(FIRST_SECOND_10TH)).toBe('2026-12-10')
  })

  it('is the same day job-listing.ts vnToday reads through Intl', () => {
    for (const t of [LAST_SECOND_9TH, FIRST_SECOND_10TH, Date.parse('2027-02-28T18:30:00Z'), Date.parse('2028-02-29T00:00:00Z')]) {
      expect(vnDay(t)).toBe(vnToday(t))
    }
  })
})

describe('the window: tomorrow to 180 days ahead, in Vietnam', () => {
  it('counts from the Vietnamese day', () => {
    expect(applyByWindow(LAST_SECOND_9TH)).toEqual({ min: '2026-12-10', max: '2027-06-07' })
    expect(applyByWindow(FIRST_SECOND_10TH)).toEqual({ min: '2026-12-11', max: '2027-06-08' })
    expect(APPLY_BY_MAX_DAYS).toBe(180)
    expect(applyByDetail(LAST_SECOND_9TH)).toBe('2026-12-10..2027-06-07')
  })
})

describe('isIsoDay', () => {
  it('takes a real calendar day written YYYY-MM-DD, nothing else', () => {
    for (const ok of ['2026-12-31', '2028-02-29', '2027-01-01']) expect(isIsoDay(ok), ok).toBe(true)
    for (const bad of ['2026-02-31', '2027-02-29', '2026-13-01', '2026-12-1', '31/12/2026', '2026-12-31T00:00', ' 2026-12-31', '', null, undefined, 20261231, ['2026-12-31']]) {
      expect(isIsoDay(bad), String(bad)).toBe(false)
    }
  })
})

describe('applyByProblem', () => {
  const now = LAST_SECOND_9TH

  it('required (the wizard\'s routes): none is apply_by_required', () => {
    for (const none of [undefined, null, '']) expect(applyByProblem(none, now, { required: true })).toBe('apply_by_required')
  })

  it('optional (every other path): none is fine', () => {
    for (const none of [undefined, null, '']) expect(applyByProblem(none, now, { required: false })).toBeNull()
  })

  it('a sent day must be real and inside the window, either way', () => {
    for (const required of [true, false]) {
      expect(applyByProblem('2026-12-10', now, { required })).toBeNull() // tomorrow
      expect(applyByProblem('2027-06-07', now, { required })).toBeNull() // the 180th day
      expect(applyByProblem('2026-12-09', now, { required })).toBe('apply_by_invalid') // today
      expect(applyByProblem('2026-11-30', now, { required })).toBe('apply_by_invalid') // past
      expect(applyByProblem('2027-06-08', now, { required })).toBe('apply_by_invalid') // the 181st day
      expect(applyByProblem('2026-02-31', now, { required })).toBe('apply_by_invalid')
      expect(applyByProblem('10/12/2026', now, { required })).toBe('apply_by_invalid')
      expect(applyByProblem(20261231, now, { required })).toBe('apply_by_invalid')
    }
  })

  it('the window moves with the Vietnamese day: a second after midnight in Saigon, the 10th is today', () => {
    expect(applyByProblem('2026-12-10', FIRST_SECOND_10TH, { required: true })).toBe('apply_by_invalid')
    expect(applyByProblem('2027-06-08', FIRST_SECOND_10TH, { required: true })).toBeNull()
  })

  it('the day the row already stores may come back unchanged, even past (an API read-modify-write) — but never a malformed one', () => {
    expect(applyByProblem('2026-11-30', now, { required: false, stored: '2026-11-30' })).toBeNull()
    expect(applyByProblem('2026-11-29', now, { required: false, stored: '2026-11-30' })).toBe('apply_by_invalid')
    expect(applyByProblem('2026-02-31', now, { required: false, stored: '2026-02-31' })).toBe('apply_by_invalid')
  })
})

describe('reading the value', () => {
  it('applyByOf reads a body\'s attributes as sent; storedApplyBy reads the JSON column', () => {
    expect(applyByOf({ applyBy: '2026-12-31', jobtype: 'fulltime' })).toBe('2026-12-31')
    expect(applyByOf({ applyBy: 5 })).toBe(5)
    for (const none of [undefined, null, 'x', ['2026-12-31'], {}]) expect(applyByOf(none)).toBeUndefined()
    expect(storedApplyBy('{"applyBy":"2026-12-31"}')).toBe('2026-12-31')
    for (const none of [null, undefined, '', 'not json', '[1]', '{}']) expect(storedApplyBy(none)).toBeUndefined()
  })
})

describe('validThroughOf', () => {
  it('is the end of the day in Vietnam, or nothing', () => {
    expect(validThroughOf('2026-12-31')).toBe('2026-12-31T23:59:59+07:00')
    expect(Date.parse(validThroughOf('2026-12-31')!)).toBe(Date.parse('2026-12-31T16:59:59Z'))
    for (const bad of ['2026-02-31', '', null, undefined, 1]) expect(validThroughOf(bad)).toBeNull()
  })
})

describe('nativeFormClient', () => {
  it('names the apps\' own post forms, never the Capacitor shells that run the web wizard, nor a browser', () => {
    expect(nativeFormClient('EnoNativeApp/1 ios-native')).toBe(true)
    expect(nativeFormClient('EnoNativeApp/1 android-native')).toBe(true)
    expect(nativeFormClient('Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 EnoNativeApp/1')).toBe(false)
    expect(nativeFormClient('Mozilla/5.0 (Linux; Android 15; Pixel 9; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/140.0.0.0 Mobile Safari/537.36 EnoNativeApp/1')).toBe(false)
    expect(nativeFormClient('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36')).toBe(false)
    expect(nativeFormClient(null)).toBe(false)
    expect(nativeFormClient(undefined)).toBe(false)
  })
})

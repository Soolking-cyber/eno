import { describe, expect, it } from 'vitest'
import { ADSENSE_COPY_VERSION, ADSENSE_SLOTS, copyRecordNamesAds, adsenseTestMode, feedAdAfter } from './adsense'
import { CONSENT_COPY_VERSION } from './consent-value'
import { CLARITY_COPY_VERSION } from './clarity'

describe('the AdSense consent gate (owner 2026-11-29: "Only with Advertising consent")', () => {
  const ts = 1_795_900_000
  it('opens only for THIS answer given to a card that names ads', () => {
    expect(copyRecordNamesAds(`${ts}.${ADSENSE_COPY_VERSION}`, ts, CONSENT_COPY_VERSION)).toBe(true)
    expect(copyRecordNamesAds(`${ts}.2026-11-29d`, ts, CONSENT_COPY_VERSION)).toBe(false) // "ad measurement" card
    expect(copyRecordNamesAds(`${ts}.${ADSENSE_COPY_VERSION}`, ts + 1, CONSENT_COPY_VERSION)).toBe(false) // another answer's
    expect(copyRecordNamesAds(null, ts, CONSENT_COPY_VERSION)).toBe(false)
    expect(copyRecordNamesAds('garbage', ts, CONSENT_COPY_VERSION)).toBe(false)
    expect(copyRecordNamesAds(`${ts}.2099-01-01`, ts, CONSENT_COPY_VERSION)).toBe(false) // a card this build never showed
  })
  it('the live card is the one that names ads, and it is not older than the Clarity card (one record serves both)', () => {
    expect(CONSENT_COPY_VERSION >= ADSENSE_COPY_VERSION).toBe(true)
    expect(ADSENSE_COPY_VERSION >= CLARITY_COPY_VERSION).toBe(true)
  })
})

describe('feed ad rows sit after whole pages (E-ORPHAN)', () => {
  it('after the twelfth card and every twelve after it', () => {
    const at = Array.from({ length: 60 }, (_, i) => feedAdAfter(i, 11, 12)).map((p, i) => (p === null ? null : [i, p]))
    expect(at.filter(Boolean)).toEqual([[11, 0], [23, 1], [35, 2], [47, 3], [59, 4]])
  })
  it('after the eleventh when a creative ad takes the first cell', () => {
    expect(feedAdAfter(10, 10, 12)).toBe(0)
    expect(feedAdAfter(22, 10, 12)).toBe(1)
    expect(feedAdAfter(11, 10, 12)).toBeNull()
  })
})

describe('test ads everywhere but eno.vn', () => {
  it('a production build previewed on localhost never asks for live ads', () => {
    expect(adsenseTestMode('localhost')).toBe(true)
    expect(adsenseTestMode('127.0.0.1')).toBe(true)
    expect(adsenseTestMode('eno.vn')).toBe(false)
    expect(adsenseTestMode('www.eno.vn')).toBe(false)
  })
  it('two units, the ones created in the account', () => {
    expect(ADSENSE_SLOTS).toEqual({ feed: '9590054053', inline: '2167246647' })
  })
})

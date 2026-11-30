import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { APP_ADS_UA_RE, appShowsAds, ADSENSE_COPY_VERSION, ADSENSE_LIVE_S, ADSENSE_SLOTS, adsReaskDue, copyRecordNamesAds, adsenseTestMode, feedAdAfter } from './adsense'
import { CONSENT_COPY_VERSION } from './consent-value'
import { CLARITY_COPY_VERSION } from './clarity'

describe('the personalisation gate (owner 2026-11-30: ads for everyone; personalised only with this Advertising "yes")', () => {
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

describe('the one-time re-ask (owner 2026-11-30: "re-ask everyone and start serving")', () => {
  const before = ADSENSE_LIVE_S - 86_400
  const after = ADSENSE_LIVE_S + 3_600
  it('reopens the card for every answer given before Google\'s ads were named on it — refusals and legacy answers too', () => {
    expect(adsReaskDue(before, `${before}.2026-11-29d`, CONSENT_COPY_VERSION)).toBe(true)
    expect(adsReaskDue(before, null, CONSENT_COPY_VERSION)).toBe(true)
    expect(adsReaskDue(null, null, CONSENT_COPY_VERSION)).toBe(true) // a v1 'essential' (no time)
  })
  it('never twice: an answer to a card naming ads, or one given after go-live, stands', () => {
    expect(adsReaskDue(after, `${after}.${ADSENSE_COPY_VERSION}`, CONSENT_COPY_VERSION)).toBe(false)
    expect(adsReaskDue(after, null, CONSENT_COPY_VERSION)).toBe(false) // answered on a storefront subdomain (record is per origin)
    // A device clock running behind: the answer looks old, but the record shows it was given to the card naming ads.
    expect(adsReaskDue(before, `${before}.${ADSENSE_COPY_VERSION}`, CONSENT_COPY_VERSION)).toBe(false)
  })
  it('go-live is 00:00 ICT on 2026-11-30', () => {
    expect(new Date(ADSENSE_LIVE_S * 1000).toISOString()).toBe('2026-11-29T17:00:00.000Z')
  })
})

describe('the apps (owner 2026-11-30: "Same slots as website")', () => {
  it('only a build registered with Google\'s WebView API for Ads, and never a sheet inside it', () => {
    expect(appShowsAds('Mozilla/5.0 (iPhone) EnoNativeApp/1 EnoVoice/1 EnoAds/1', false)).toBe(true)
    expect(appShowsAds('Mozilla/5.0 (iPhone) EnoNativeApp/1 EnoVoice/1 EnoAds/1', true)).toBe(false)
    expect(appShowsAds('Mozilla/5.0 (iPhone) EnoNativeApp/1 EnoVoice/1', false)).toBe(false) // older builds
    expect(appShowsAds('Mozilla/5.0 EnoAds/x', false)).toBe(false)
  })
  it('⛔ the pre-paint head script tests the SAME pattern (CSS never shows a box JS will not fill)', () => {
    const layout = readFileSync('src/app/[lang]/layout.tsx', 'utf8')
    const inTemplate = APP_ADS_UA_RE.source.replace(/\\/g, '\\\\') // backslashes are doubled inside the template literal
    expect(layout).toContain(`if(/${inTemplate}/.test(navigator.userAgent))dc.add('native-ads');`)
  })
})

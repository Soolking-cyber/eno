import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import {
  APP_ADS_UA_RE, appShowsAds, ADSENSE_COPY_VERSION, ADSENSE_LIVE_S, ADSENSE_NATIVE, ADSENSE_SLOTS, adsReaskDue, copyRecordNamesAds, adsenseTestMode,
  feedNativeLayout, isAdLabTool, listAdAfter, type FeedNativeLayout, rowBannerSize } from './adsense'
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

// ─── The grid's in-feed blocks (owner 2026-12-03: "double the frequency of adds") ───
// The explorer's grid, as a sequence: [creative?] + products 0..shelfAfter, then a FULL-WIDTH row (Google's native row, the
// teacher shelf, the guest row), then products shelfAfter+1.., with an ad card after each `adsAfter` product.
// `start` = shelfAfter + 1.
type Item = { kind: 'product'; i: number } | { kind: 'creative' } | { kind: 'row' } | { kind: 'card'; block: number }
function gridSequence(layout: FeedNativeLayout, shelfAfter: number, creative: boolean): Item[] {
  const seq: Item[] = creative ? [{ kind: 'creative' }] : []
  const after = new Map(layout.adsAfter.map((at, block) => [at, block]))
  for (let i = 0; i < layout.drawn; i++) {
    seq.push({ kind: 'product', i })
    if (i === shelfAfter) seq.push({ kind: 'row' })
    if (after.has(i)) seq.push({ kind: 'card', block: after.get(i)! })
  }
  return seq
}
/** Lay the sequence out in `cols` columns (CSS grid auto-placement, no dense packing). A card is the whole row up to three
 *  columns and two cells of four (`col-span-full lg:col-span-2`); a row spans the grid. Returns each row's filled cells. */
function layOut(seq: Item[], cols: number) {
  const rows: number[] = []
  let cur = 0
  const flush = () => { if (cur > 0) { rows.push(cur); cur = 0 } }
  for (const it of seq) {
    const span = it.kind === 'row' ? cols : it.kind === 'card' ? (cols <= 3 ? cols : 2) : 1
    if (cur + span > cols) flush() // auto-placement moves an item that does not fit to the next row, leaving a hole
    cur += span
    if (cur === cols) flush()
  }
  const trailing = cur
  flush()
  return { rows, trailing }
}

describe('feedNativeLayout — the grid\'s in-feed blocks', () => {
  const S = 12 // shelfAfter 11 (no creative): page one 0..11, blocks from 12
  it('page one is drawn as it was and carries no card', () => {
    for (const n of [0, 1, 11, 12]) {
      expect(feedNativeLayout(n, true, S)).toEqual({ drawn: n, adsAfter: [] })
      expect(feedNativeLayout(n, false, S)).toEqual({ drawn: n, adsAfter: [] })
    }
  })
  it('⛔ E-ORPHAN: while more pages come, only complete blocks — and a page of twelve is exactly two', () => {
    expect(feedNativeLayout(13, true, S)).toEqual({ drawn: 12, adsAfter: [] })
    expect(feedNativeLayout(18, true, S)).toEqual({ drawn: 18, adsAfter: [17] })
    expect(feedNativeLayout(24, true, S)).toEqual({ drawn: 24, adsAfter: [17, 23] })
    expect(feedNativeLayout(25, true, S)).toEqual({ drawn: 24, adsAfter: [17, 23] }) // page 1 with a listing ad: 13 + 12
    expect(feedNativeLayout(36, true, S)).toEqual({ drawn: 36, adsAfter: [17, 23, 29, 35] })
    for (const n of [24, 36, 48, 60, 72, 84, 96]) expect(feedNativeLayout(n, true, S).drawn).toBe(n)
  })
  it('at the end of the feed everything is drawn; a last partial run gets no card', () => {
    expect(feedNativeLayout(17, false, S)).toEqual({ drawn: 17, adsAfter: [] })
    expect(feedNativeLayout(18, false, S)).toEqual({ drawn: 18, adsAfter: [17] })
    expect(feedNativeLayout(23, false, S)).toEqual({ drawn: 23, adsAfter: [17] })
  })
  it('a creative ad on page one moves the start one product earlier (shelfAfter 10 → start 11)', () => {
    expect(feedNativeLayout(23, true, 11)).toEqual({ drawn: 23, adsAfter: [16, 22] })
  })
  it('never negative or fractional', () => {
    expect(feedNativeLayout(-3, true, S)).toEqual({ drawn: 0, adsAfter: [] })
    expect(feedNativeLayout(18.9, true, S).drawn).toBe(18)
  })

  // Every count from 0 to 200, both page-one shapes, more coming or not, at 1 (the rentals phone), 2, 3 and 4 columns.
  const shapes = [{ shelfAfter: 11, creative: false }, { shelfAfter: 10, creative: true }]
  for (const { shelfAfter, creative } of shapes) {
    const start = shelfAfter + 1
    describe(`page one ${creative ? 'with a creative cell (shelfAfter 10)' : 'of twelve products (shelfAfter 11)'}`, () => {
      it('⛔ every row is full at 1, 2, 3 and 4 columns while more pages come', () => {
        for (let n = start; n <= 200; n++) {
          const l = feedNativeLayout(n, true, start)
          for (const cols of [1, 2, 3, 4]) {
            const { rows, trailing } = layOut(gridSequence(l, shelfAfter, creative), cols)
            expect(rows.every((r) => r === cols), `n=${n} cols=${cols} rows=${rows}`).toBe(true)
            expect(trailing, `n=${n} cols=${cols}`).toBe(0) // the next page's reserved cells append after a full row
          }
        }
      })
      it('at the end of the feed only the very last row may be short', () => {
        for (let n = start; n <= 200; n++) {
          const l = feedNativeLayout(n, false, start)
          for (const cols of [2, 3, 4]) {
            const { rows } = layOut(gridSequence(l, shelfAfter, creative), cols)
            expect(rows.slice(0, -1).every((r) => r === cols), `n=${n} cols=${cols} rows=${rows}`).toBe(true)
          }
        }
      })
      it('⛔ at least six products between two of Google\'s ads (a phone page stays under 30 % ads)', () => {
        for (const more of [true, false]) {
          for (let n = 0; n <= 200; n++) {
            let since: number | null = null
            for (const it of gridSequence(feedNativeLayout(n, more, start), shelfAfter, creative)) {
              if (it.kind === 'row' || it.kind === 'card') {
                if (since !== null) expect(since, `n=${n}`).toBeGreaterThanOrEqual(6)
                since = 0
              } else if (it.kind === 'product' && since !== null) since++
            }
          }
        }
      })
      it('the cards are numbered 0, 1, 2… and only ever appended (keys stay stable as pages arrive)', () => {
        let prev: number[] = []
        for (let n = 0; n <= 200; n += 12) {
          const now = feedNativeLayout(n, true, start).adsAfter
          expect(now.slice(0, prev.length)).toEqual(prev)
          prev = now
        }
      })
    })
  }
})

describe('the list view: a native row after every six rows (even: the desktop list has two columns)', () => {
  it('after rows 6, 12, 18…', () => {
    const at = Array.from({ length: 23 }, (_, i) => [i, listAdAfter(i)] as const).filter(([, n]) => n !== null)
    expect(at).toEqual([[5, 0], [11, 1], [17, 2]])
  })
})

describe('lab tools never ask Google for an ad', () => {
  it('Lighthouse, PageSpeed, WebPageTest and GTmetrix', () => {
    expect(isAdLabTool('Mozilla/5.0 (Linux; Android 11; moto g power (2022)) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0.0.0 Mobile Safari/537.36 Chrome-Lighthouse')).toBe(true)
    expect(isAdLabTool('Mozilla/5.0 (X11; Linux x86_64) Google Page Speed Insights')).toBe(true)
    expect(isAdLabTool('Mozilla/5.0 (Windows NT 10.0) Chrome/120 Safari/537.36 PTST/240101.000000')).toBe(true)
    expect(isAdLabTool('Mozilla/5.0 (X11; Linux x86_64) Chrome/120 Safari/537.36 GTmetrix')).toBe(true)
    expect(isAdLabTool('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Version/18.0 Mobile/15E148 Safari/604.1')).toBe(false)
  })
})

describe('test ads everywhere but eno.vn', () => {
  it('a production build previewed on localhost never asks for live ads', () => {
    expect(adsenseTestMode('localhost')).toBe(true)
    expect(adsenseTestMode('127.0.0.1')).toBe(true)
    expect(adsenseTestMode('eno.vn')).toBe(false)
    expect(adsenseTestMode('www.eno.vn')).toBe(false)
  })
  it('the units created in the account: the two display units (inline, feed row) and the two in-feed (native) ones', () => {
    expect(ADSENSE_SLOTS).toEqual({ inline: '2167246647', row: '9590054053' })
    expect(ADSENSE_NATIVE).toEqual({ light: '8537962304', dark: '5632597367', layoutKey: '-bc+bx-47-9q+xs' })
  })
})

describe('rowBannerSize (owner 2026-11-30: "your ads are not showing properly" — a row clipped the in-feed card)', () => {
  it('the widest standard banner the row box holds, at its fixed size', () => {
    expect(rowBannerSize(1456, 98)).toEqual({ w: 728, h: 90 }) // a desktop feed: never 970×90 (it went unfilled)
    expect(rowBannerSize(900, 98)).toEqual({ w: 728, h: 90 })
    expect(rowBannerSize(700, 98)).toEqual({ w: 468, h: 60 }) // a tablet between sm and 728px
    expect(rowBannerSize(370, 110)).toEqual({ w: 320, h: 100 }) // a phone row
    expect(rowBannerSize(320, 100)).toEqual({ w: 320, h: 100 }) // exactly fits
  })
  it('never taller than the box: a short box skips the sizes that would spill', () => {
    expect(rowBannerSize(1456, 80)).toEqual({ w: 468, h: 60 })
    expect(rowBannerSize(1456, 50)).toBeNull()
  })
  it('narrower than a 320px banner: none (eno\'s panel)', () => {
    expect(rowBannerSize(319, 110)).toBeNull()
    expect(rowBannerSize(0, 0)).toBeNull()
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

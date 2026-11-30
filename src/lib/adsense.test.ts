import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import {
  APP_ADS_UA_RE, appShowsAds, ADSENSE_COPY_VERSION, ADSENSE_LIVE_S, NO_ADS_COPY_VERSION, NO_ADS_LIVE_S, noAdsReaskDue, ADSENSE_NATIVE, ADSENSE_SLOTS, adsReaskDue, copyRecordNamesAds, adsenseTestMode,
  feedNativeLayout, isAdLabTool, listAdAfter, NATIVE_BLOCK_CELLS, NATIVE_BLOCK_PRODUCTS, type FeedNativeLayout, rowBannerSize } from './adsense'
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

// ─── The grid's in-feed blocks (owner 2026-11-30: "no more than 1 ad per 10 products scrolled", a 2-card-wide native card) ───
// The explorer's grid, as a sequence: [creative?] + products 0..shelfAfter, then a FULL-WIDTH row (Google's native row, the
// teacher shelf, the guest row), then products shelfAfter+1.., with a TWO-CELL ad card before each `adsBefore` product.
// `start` = shelfAfter + 1 + FIRST_PAGE_SIZE.
type Item = { kind: 'product'; i: number } | { kind: 'creative' } | { kind: 'row' } | { kind: 'card'; block: number }
function gridSequence(layout: FeedNativeLayout, shelfAfter: number, creative: boolean): Item[] {
  const seq: Item[] = creative ? [{ kind: 'creative' }] : []
  const before = new Map(layout.adsBefore.map((at, block) => [at, block]))
  for (let i = 0; i < layout.drawn; i++) {
    if (before.has(i)) seq.push({ kind: 'card', block: before.get(i)! })
    seq.push({ kind: 'product', i })
    if (i === shelfAfter) seq.push({ kind: 'row' })
  }
  return seq
}
/** Lay the sequence out in `cols` columns (CSS grid auto-placement, no dense packing). A card is two cells, or the whole row
 *  of a two-column grid (`col-span-full sm:col-span-2`); a row spans the grid. Returns each row's filled cells, and where
 *  every card landed. */
function layOut(seq: Item[], cols: number) {
  const rows: number[] = []
  let cur = 0
  const cardCols: number[] = []
  const flush = () => { if (cur > 0) { rows.push(cur); cur = 0 } }
  for (const it of seq) {
    const span = it.kind === 'row' ? cols : it.kind === 'card' ? Math.min(2, cols) : 1
    if (it.kind === 'row') { flush(); rows.push(cols); continue }
    if (cur + span > cols) flush() // auto-placement moves an item that does not fit to the next row, leaving a hole
    if (it.kind === 'card') cardCols.push(cur)
    cur += span
    if (cur === cols) flush()
  }
  const trailing = cur
  flush()
  return { rows, trailing, cardCols }
}

describe('feedNativeLayout — the grid\'s in-feed blocks (owner 2026-11-30)', () => {
  const S = 24 // shelfAfter 11 (no creative): page one 0..11, page two 12..23, blocks from 24
  it('a block is twelve cells: a two-cell card and ten products', () => {
    expect(NATIVE_BLOCK_CELLS).toBe(12)
    expect(NATIVE_BLOCK_PRODUCTS).toBe(10)
    expect(2 + NATIVE_BLOCK_PRODUCTS).toBe(NATIVE_BLOCK_CELLS)
  })
  it('before `start` (pages one and two) everything is drawn and no card appears', () => {
    for (const n of [0, 1, 12, 13, 20, 24]) {
      expect(feedNativeLayout(n, true, S)).toEqual({ drawn: n, adsBefore: [], cells: n })
      expect(feedNativeLayout(n, false, S)).toEqual({ drawn: n, adsBefore: [], cells: n })
    }
  })
  it('⛔ E-ORPHAN: while more pages come, only complete blocks — the rest wait', () => {
    expect(feedNativeLayout(25, true, S)).toEqual({ drawn: 24, adsBefore: [], cells: 24 }) // page 1 with a listing ad: 13 + 12
    expect(feedNativeLayout(33, true, S)).toEqual({ drawn: 24, adsBefore: [], cells: 24 })
    expect(feedNativeLayout(34, true, S)).toEqual({ drawn: 34, adsBefore: [24], cells: 36 })
    expect(feedNativeLayout(36, true, S)).toEqual({ drawn: 34, adsBefore: [24], cells: 36 }) // page 3: 2 held
    expect(feedNativeLayout(48, true, S)).toEqual({ drawn: 44, adsBefore: [24, 34], cells: 48 }) // page 4: 4 held
    expect(feedNativeLayout(60, true, S)).toEqual({ drawn: 54, adsBefore: [24, 34, 44], cells: 60 }) // 6 held
    expect(feedNativeLayout(72, true, S)).toEqual({ drawn: 64, adsBefore: [24, 34, 44, 54], cells: 72 }) // 8 held
    expect(feedNativeLayout(84, true, S)).toEqual({ drawn: 84, adsBefore: [24, 34, 44, 54, 64, 74], cells: 96 }) // 0 held
  })
  it('counts that are multiples of 12: what each page boundary draws and holds', () => {
    const held = [36, 48, 60, 72, 84, 96, 108, 120].map((n) => n - feedNativeLayout(n, true, S).drawn)
    expect(held).toEqual([2, 4, 6, 8, 0, 2, 4, 6])
    for (const n of [36, 48, 60, 72, 84, 96, 108, 120]) expect(n - feedNativeLayout(n, true, S).drawn).toBeLessThan(NATIVE_BLOCK_PRODUCTS)
  })
  it('at the end of the feed everything is drawn; a last partial run gets no card of its own', () => {
    expect(feedNativeLayout(36, false, S)).toEqual({ drawn: 36, adsBefore: [24], cells: 38 })
    expect(feedNativeLayout(33, false, S)).toEqual({ drawn: 33, adsBefore: [], cells: 33 })
    expect(feedNativeLayout(44, false, S)).toEqual({ drawn: 44, adsBefore: [24, 34], cells: 48 })
    expect(feedNativeLayout(45, false, S)).toEqual({ drawn: 45, adsBefore: [24, 34], cells: 49 })
  })
  it('a creative ad on page one moves the start one product earlier (shelfAfter 10 → start 23)', () => {
    expect(feedNativeLayout(24, true, 23)).toEqual({ drawn: 23, adsBefore: [], cells: 23 })
    expect(feedNativeLayout(36, true, 23)).toEqual({ drawn: 33, adsBefore: [23], cells: 35 })
  })
  it('never negative or fractional', () => {
    expect(feedNativeLayout(-3, true, S)).toEqual({ drawn: 0, adsBefore: [], cells: 0 })
    expect(feedNativeLayout(34.9, true, S).drawn).toBe(34)
  })

  // Every count from 0 to 200, both page-one shapes, more coming or not, at 1 (the rentals phone), 2, 3 and 4 columns.
  const shapes = [{ shelfAfter: 11, creative: false }, { shelfAfter: 10, creative: true }]
  for (const { shelfAfter, creative } of shapes) {
    const start = shelfAfter + 1 + 12
    describe(`page one ${creative ? 'with a creative cell (shelfAfter 10)' : 'of twelve products (shelfAfter 11)'}`, () => {
      it('⛔ every card starts a row and every row is full at 1, 2, 3 and 4 columns while more pages come', () => {
        for (let n = start; n <= 200; n++) {
          const l = feedNativeLayout(n, true, start)
          for (const cols of [1, 2, 3, 4]) {
            const { rows, trailing, cardCols } = layOut(gridSequence(l, shelfAfter, creative), cols)
            expect(rows.every((r) => r === cols), `n=${n} cols=${cols} rows=${rows}`).toBe(true)
            expect(trailing, `n=${n} cols=${cols}`).toBe(0) // the next page's reserved cells append after a full row
            expect(cardCols.every((c) => c === 0), `n=${n} cols=${cols}`).toBe(true)
          }
        }
      })
      it('at the end of the feed only the very last row may be short', () => {
        for (let n = start; n <= 200; n++) {
          const l = feedNativeLayout(n, false, start)
          for (const cols of [2, 3, 4]) {
            const { rows, cardCols } = layOut(gridSequence(l, shelfAfter, creative), cols)
            expect(rows.slice(0, -1).every((r) => r === cols), `n=${n} cols=${cols} rows=${rows}`).toBe(true)
            expect(cardCols.every((c) => c === 0), `n=${n} cols=${cols}`).toBe(true)
          }
        }
      })
      it('⛔ at least ten products between two of Google\'s ads, and never more than one per ten products', () => {
        for (const more of [true, false]) {
          for (let n = 0; n <= 200; n++) {
            const seq = gridSequence(feedNativeLayout(n, more, start), shelfAfter, creative)
            let since: number | null = null
            let ads = 0
            for (const it of seq) {
              if (it.kind === 'row' || it.kind === 'card') {
                if (since !== null) expect(since, `n=${n}`).toBeGreaterThanOrEqual(10)
                since = 0
                if (it.kind === 'card') ads++
              } else if (it.kind === 'product' && since !== null) since++
            }
            const products = seq.filter((it) => it.kind === 'product').length
            expect(ads * NATIVE_BLOCK_PRODUCTS, `n=${n}`).toBeLessThanOrEqual(Math.max(0, products - start))
          }
        }
      })
      it('the cards are numbered 0, 1, 2… and only ever appended (keys stay stable as pages arrive)', () => {
        let prev: number[] = []
        for (let n = 0; n <= 200; n += 12) {
          const now = feedNativeLayout(n, true, start).adsBefore
          expect(now.slice(0, prev.length)).toEqual(prev)
          prev = now
        }
      })
    })
  }
})

describe('the list view: a native row after every ten rows', () => {
  it('after rows 10, 20, 30…', () => {
    const at = Array.from({ length: 45 }, (_, i) => [i, listAdAfter(i)] as const).filter(([, n]) => n !== null)
    expect(at).toEqual([[9, 0], [19, 1], [29, 2], [39, 3]])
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

describe('the one-time "No ads" re-ask (owner 2026-11-30: "1 time reask")', () => {
  const before = NO_ADS_LIVE_S - 3_600 // answered this evening, before the tick existed
  const after = NO_ADS_LIVE_S + 600
  it('reopens the card for every answer given before the tick went live — even one given to the card naming ads', () => {
    expect(noAdsReaskDue(before, `${before}.2026-11-30`, CONSENT_COPY_VERSION)).toBe(true)
    expect(noAdsReaskDue(before, `${before}.${ADSENSE_COPY_VERSION}`, CONSENT_COPY_VERSION)).toBe(true)
    expect(noAdsReaskDue(before, null, CONSENT_COPY_VERSION)).toBe(true)
    expect(noAdsReaskDue(null, null, CONSENT_COPY_VERSION)).toBe(true)
    expect(noAdsReaskDue(before, `${before + 1}.2026-11-30b`, CONSENT_COPY_VERSION)).toBe(true) // another answer's record
  })
  it('never twice: an answer to a card carrying the tick, or one given after go-live, stands', () => {
    expect(noAdsReaskDue(after, `${after}.${NO_ADS_COPY_VERSION}`, CONSENT_COPY_VERSION)).toBe(false)
    expect(noAdsReaskDue(after, null, CONSENT_COPY_VERSION)).toBe(false) // a storefront subdomain (the record is per origin)
    // A device clock running behind: the answer looks old, but the record shows the card carried the tick.
    expect(noAdsReaskDue(before, `${before}.${NO_ADS_COPY_VERSION}`, CONSENT_COPY_VERSION)).toBe(false)
    // …but an answer given after go-live to a card WITHOUT the tick (a tab on the old build, a clock running ahead) is asked.
    expect(noAdsReaskDue(after, `${after}.2026-11-30`, CONSENT_COPY_VERSION)).toBe(true)
    // A version this build has never shown (a newer build's record) proves nothing: asked once more.
    expect(noAdsReaskDue(before, `${before}.2099-01-01`, CONSENT_COPY_VERSION)).toBe(true)
  })
  it('go-live is 20:30 ICT on 2026-11-30, and the card that carries the tick is the current one or older', () => {
    expect(new Date(NO_ADS_LIVE_S * 1000).toISOString()).toBe('2026-11-30T13:30:00.000Z')
    expect(NO_ADS_COPY_VERSION <= CONSENT_COPY_VERSION).toBe(true)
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

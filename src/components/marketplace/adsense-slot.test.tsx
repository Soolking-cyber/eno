// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'

const h = vi.hoisted(() => ({ consent: false, native: false, sheet: false }))
vi.mock('@/lib/consent', () => ({ hasAdsenseConsent: () => h.consent, isNativeContext: () => h.native }))
vi.mock('@/lib/app-review-gates', () => ({ inAppSheetDocument: () => h.sheet }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ tr: (en: string) => en, lang: 'en' }) }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<object>()), IS_MARKETPLACE: true }))

// The tag's load state is per page (module scope): every test gets a fresh page.
async function freshSlot() {
  vi.resetModules()
  return (await import('./adsense-slot')).AdSenseSlot
}

beforeEach(() => {
  h.consent = false
  h.native = false
  h.sheet = false
  document.head.querySelectorAll('script[src*="adsbygoogle"]').forEach((s) => s.remove())
  delete window.adsbygoogle
  delete window.__enoAdsensePersonalised
  document.documentElement.classList.remove('dark')
  sizeBoxes(600, 280)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  delete (navigator as { userAgent?: string }).userAgent // a per-test user agent (withUA) never leaks into the next test
})

const scripts = () => document.head.querySelectorAll('script[src*="pagead2.googlesyndication.com"]').length
/** Google's tag "loads" (jsdom fetches no script): every waiting slot pushes. */
const loadTag = () => act(async () => { document.head.querySelector<HTMLScriptElement>('script[src*="pagead2.googlesyndication.com"]')!.onload!(new Event('load')) })

/**
 * jsdom has no layout: a native slot's box (`[data-adsense-box]`) measures `w`×`h`, and a ResizeObserver reports each box it
 * starts observing (as a browser does, on the next frame).
 */
function sizeBoxes(w: number, h: number) {
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const r = this.hasAttribute('data-adsense-box') ? { width: w, height: h } : { width: 0, height: 0 }
    return { ...r, x: 0, y: 0, top: 0, left: 0, right: r.width, bottom: r.height, toJSON: () => ({}) } as DOMRect
  })
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) { queueMicrotask(() => this.cb([{ target: el } as ResizeObserverEntry], this as unknown as ResizeObserver)) }
    unobserve() {}
    disconnect() {}
  })
}

/** An IntersectionObserver the test drives: nothing is near the viewport until `scrollNear()`. */
function installIO() {
  const live: Array<{ cb: IntersectionObserverCallback; els: Element[]; margin?: string; self: IntersectionObserver }> = []
  vi.stubGlobal('IntersectionObserver', class {
    private o: (typeof live)[number]
    constructor(cb: IntersectionObserverCallback, opts?: IntersectionObserverInit) {
      this.o = { cb, els: [], margin: opts?.rootMargin, self: this as unknown as IntersectionObserver }
      live.push(this.o)
    }
    observe(el: Element) { this.o.els.push(el) }
    unobserve() {}
    disconnect() { this.o.els = [] }
    takeRecords() { return [] }
  })
  return {
    margins: () => live.map((o) => o.margin),
    scrollNear: () => act(async () => { for (const o of live) if (o.els.length) o.cb(o.els.map((target) => ({ isIntersecting: true, target }) as unknown as IntersectionObserverEntry), o.self) }),
  }
}

describe('AdSenseSlot (owner 2026-11-30: "just serve everyone")', () => {
  it('without the Advertising "yes": Google\'s ad all the same, NON-personalised', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')?.getAttribute('data-ad-slot')).toBe('2167246647')
    expect(container.querySelector('[data-adsense-state="ads"]')).not.toBeNull()
    expect(container.textContent).not.toContain('Advertise on eno.vn')
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBe(1)
    expect(window.__enoAdsensePersonalised).toBe(false)
    expect(scripts()).toBe(1)
  })

  it('⛔ the inline slot keeps the width its ad was requested at (a phone rotated after the ad filled: commit gate 2026-12-18)', async () => {
    const AdSenseSlot = await freshSlot()
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      return { width: this.matches('ins.adsbygoogle') ? 366.6 : 0, height: this.matches('ins.adsbygoogle') ? 280 : 0 } as DOMRect
    })
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    const aside = container.querySelector<HTMLElement>('aside[data-adsense-slot="inline"]')!
    expect(aside.style.getPropertyValue('--ad-w')).toBe('')
    await loadTag()
    expect(window.adsbygoogle).toHaveLength(1)
    // The label line and the box both read it (INLINE_W), so neither changes width under the ad until the next full load.
    expect(aside.style.getPropertyValue('--ad-w')).toBe('366px')
    expect(aside.style.getPropertyValue('--ad-h')).toBe('280px')
  })

  it('with it: personalised — no NPA flag; one labelled <ins> per unit, test mode off eno.vn, the tag once', async () => {
    h.consent = true
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="inline" /><AdSenseSlot kind="native" shape="row" /></>)
    await act(async () => {})
    const ins = [...container.querySelectorAll<HTMLElement>('ins.adsbygoogle')]
    expect(ins.map((i) => i.getAttribute('data-ad-slot'))).toEqual(['2167246647', '9590054053'])
    for (const i of ins) {
      expect(i.getAttribute('data-ad-client')).toBe('ca-pub-8024177228787683')
      expect(i.getAttribute('data-adtest')).toBe('on') // jsdom's host is localhost
    }
    // The inline unit: the column's full width on a phone at a fixed 280px, 336×280 from `sm`, one 728×90 banner where the column holds it — no format, and ⛔ never
    // Google's full-width-responsive switch (it would pick the height after load: CLS).
    expect(ins[0].hasAttribute('data-ad-format')).toBe(false)
    expect(ins[0].hasAttribute('data-full-width-responsive')).toBe(false)
    expect(ins[0].className).toContain('w-[var(--ad-w,100%)] max-w-full h-[var(--ad-h,280px)] sm:w-[var(--ad-w,336px)] sm:@min-[728px]:w-[var(--ad-w,728px)] sm:@min-[728px]:h-[var(--ad-h,90px)]')
    // A feed row: the feed display unit as one fixed banner — the widest its 600×280 box holds is 468×60 — no format.
    expect(ins[1].hasAttribute('data-ad-format')).toBe(false)
    expect(ins[1].hasAttribute('data-ad-layout-key')).toBe(false)
    expect(ins[1].className).toContain('inline-block')
    expect([ins[1].style.width, ins[1].style.height]).toEqual(['468px', '60px'])
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBeUndefined()
    expect(window.__enoAdsensePersonalised).toBe(true)
    expect(container.textContent).toContain('Advertisement')
    expect(scripts()).toBe(1)
  })

  it('⛔ withdrawn after this page asked for personalised ads: a new slot shows eno\'s panel until a full load', async () => {
    h.consent = true
    const AdSenseSlot = await freshSlot()
    const first = render(<AdSenseSlot kind="native" shape="card" />)
    await act(async () => {})
    expect(window.__enoAdsensePersonalised).toBe(true)
    first.unmount() // a client navigation to a page without slots, where Advertising is switched off (no reload there)
    h.consent = false
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
  })

  const withUA = (ua: string) => Object.defineProperty(navigator, 'userAgent', { configurable: true, get: () => ua })
  const APP_UA = 'Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 EnoNativeApp/1 EnoVoice/1'

  it('an app build registered with Google\'s WebView API for Ads (EnoAds/1): the same ad, never personalised', async () => {
    h.native = true
    withUA(`${APP_UA} EnoAds/1`)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="card" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')?.getAttribute('data-ad-format')).toBe('fluid')
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBe(1) // the apps force Advertising off
    expect(container.querySelector('aside')?.className).toContain('native-noads-hidden') // shown only with html.native-ads
    expect(scripts()).toBe(1)
  })

  it('⛔ a page sheet inside that app is another web view: no ad there', async () => {
    h.native = true
    h.sheet = true
    withUA(`${APP_UA} EnoAds/1`)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(scripts()).toBe(0)
  })

  it('never in an older app build (no EnoAds/1) or the in-app browser: an empty box and no request to Google', async () => {
    h.native = true
    h.consent = true
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('aside')?.className).toContain('native-noads-hidden')
    expect(scripts()).toBe(0)
  })

  it('⛔ an automated browser (navigator.webdriver) never asks Google — invalid traffic otherwise', async () => {
    Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => true }) // jsdom has none
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelectorAll('[data-adsense-state="house"]')).toHaveLength(2)
    expect(scripts()).toBe(0)
    delete (navigator as { webdriver?: boolean }).webdriver
  })

  it('⛔ each push names its own slot (a bare push fills the first waiting one, which may be a hidden phone-only row)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="inline" /><AdSenseSlot kind="native" shape="row" /></>)
    await act(async () => {})
    await loadTag()
    const pushed = (window.adsbygoogle as unknown as Array<{ element: Element }>).map((p) => p.element)
    expect(pushed).toHaveLength(2)
    expect(new Set(pushed)).toEqual(new Set(container.querySelectorAll('ins.adsbygoogle')))
  })

  it('⛔ "unfill-optimized" (no ad, and Google folded the slot away): the whole place goes, never a label and a button over nothing (owner\'s screenshot, 2027-01-01)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="inline" /><AdSenseSlot kind="native" shape="row" /></>)
    await act(async () => {})
    await loadTag()
    for (const ins of [...container.querySelectorAll('ins.adsbygoogle')]) await act(async () => { ins.setAttribute('data-ad-status', 'unfill-optimized') })
    expect(container.querySelector('aside')).toBeNull()
    expect(container.textContent).toBe('')
  })

  it('eno\'s panel only when Google has no ad (unfilled)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    const ins = container.querySelector('ins.adsbygoogle')!
    await act(async () => { ins.setAttribute('data-ad-status', 'unfilled') })
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(container.textContent).toContain('Advertise on eno.vn')
  })

  it('is never a listing to the feed\'s own code (no data-feed-card, data-sid or .card-root)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="native" shape="row" /></>)
    await act(async () => {})
    expect(container.querySelector('[data-feed-card], [data-sid], .card-root, a[data-card-link]')).toBeNull()
  })
})

describe('the in-feed (native) unit (owner 2026-11-30: "ads look like normal product in grid view")', () => {
  it('⛔ a box under Google\'s 250px minimum: eno\'s panel, the tag never loads, nothing is pushed', async () => {
    sizeBoxes(240, 300)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="card" />)
    await act(async () => {})
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(container.textContent).toContain('Advertise on eno.vn')
    expect(scripts()).toBe(0)
    expect(window.adsbygoogle).toBeUndefined()
  })

  it('a card: the in-feed unit, fluid with its layout key, at its whole box in px on the <ins> itself (Google\'s rule)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="card" />)
    await act(async () => {})
    const ins = container.querySelector<HTMLElement>('ins.adsbygoogle')!
    expect(ins.getAttribute('data-ad-slot')).toBe('8537962304')
    expect(ins.getAttribute('data-ad-format')).toBe('fluid')
    expect(ins.getAttribute('data-ad-layout-key')).toBe('-bc+bx-47-9q+xs')
    expect(ins.style.display).toBe('block')
    expect([ins.style.width, ins.style.height]).toEqual(['600px', '280px'])
  })

  it('⛔ a row is NEVER the in-feed unit (owner 2026-11-30: a row clipped it) — a fixed banner, centred: desktop 728×90', async () => {
    sizeBoxes(1456, 98)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="row" />)
    await act(async () => {})
    await loadTag()
    const ins = container.querySelector<HTMLElement>('ins.adsbygoogle')!
    expect(ins.getAttribute('data-ad-slot')).toBe('9590054053')
    expect(ins.hasAttribute('data-ad-format')).toBe(false)
    expect([ins.style.width, ins.style.height]).toEqual(['728px', '90px'])
    expect(ins.parentElement!.className).toContain('items-center justify-center')
    expect(window.adsbygoogle).toHaveLength(1)
  })

  it('a phone row: 320×100; a row narrower than that: eno\'s panel, no tag, nothing pushed', async () => {
    sizeBoxes(370, 110)
    let AdSenseSlot = await freshSlot()
    const phone = render(<AdSenseSlot kind="native" shape="row" />)
    await act(async () => {})
    const ins = phone.container.querySelector<HTMLElement>('ins.adsbygoogle')!
    expect([ins.style.width, ins.style.height]).toEqual(['320px', '100px'])
    phone.unmount()
    document.head.querySelectorAll('script[src*="adsbygoogle"]').forEach((s) => s.remove())
    delete window.adsbygoogle
    sizeBoxes(300, 110)
    AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="row" />)
    await act(async () => {})
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(scripts()).toBe(0)
    expect(window.adsbygoogle).toBeUndefined()
  })

  it('exactly 250px wide is enough: the ad, pushed once at that size', async () => {
    sizeBoxes(250, 260)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="card" />)
    await act(async () => {})
    await loadTag()
    const ins = container.querySelector<HTMLElement>('ins.adsbygoogle')!
    expect([ins.style.width, ins.style.height]).toEqual(['250px', '260px'])
    expect(window.adsbygoogle).toHaveLength(1)
  })

  it('a box with no size yet (display:none, not laid out) is never pushed', async () => {
    sizeBoxes(0, 0)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="native" shape="row" />)
    await act(async () => {})
    expect(container.querySelector('[data-adsense-state="ads"]')).not.toBeNull()
    expect(scripts()).toBe(0)
  })

  it('the dark theme at mount picks the dark unit', async () => {
    document.documentElement.classList.add('dark')
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    expect([...container.querySelectorAll('ins.adsbygoogle')].map((i) => i.getAttribute('data-ad-slot'))).toEqual(['5632597367', '2167246647'])
  })

  it('⛔ lazy: no tag and no push until the slot is within about a screen of the viewport — every kind', async () => {
    const io = installIO()
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="native" shape="row" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    expect(container.querySelectorAll('ins.adsbygoogle')).toHaveLength(3)
    expect(scripts()).toBe(0)
    expect(window.adsbygoogle).toBeUndefined()
    expect(io.margins()).toEqual(['100% 0px', '100% 0px', '100% 0px'])
    await io.scrollNear()
    await act(async () => {})
    expect(scripts()).toBe(1)
    await loadTag()
    expect(window.adsbygoogle).toHaveLength(3) // one push per <ins>
    await io.scrollNear() // a second report never pushes again
    await act(async () => {})
    expect(window.adsbygoogle).toHaveLength(3)
  })

  it('⛔ a lab tool (Lighthouse, PageSpeed, WebPageTest, GTmetrix) never asks Google: eno\'s panel, no tag', async () => {
    Object.defineProperty(navigator, 'userAgent', { configurable: true, get: () => 'Mozilla/5.0 (Linux; Android 11) Chrome/129.0.0.0 Mobile Safari/537.36 Chrome-Lighthouse' })
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelectorAll('[data-adsense-state="house"]')).toHaveLength(2)
    expect(scripts()).toBe(0)
  })

  it('the label line sits inside the slot above the box, which takes the rest; the slot reserves its own size', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" className="col-span-full sm:col-span-2" /><AdSenseSlot kind="native" shape="row" /></>)
    await act(async () => {})
    const [card, row] = [...container.querySelectorAll('aside')]
    expect(card.getAttribute('data-adsense-shape')).toBe('card')
    expect(card.className).toContain('col-span-full sm:col-span-2')
    expect(card.className).toContain('max-sm:h-[max(294px,calc(50vw+65px))] sm:max-lg:h-[294px] lg:min-h-[294px]')
    expect(row.className).toContain('h-[148px] sm:h-[136px]')
    // The feed's reserves copy these exact classes (listings-explorer.tsx: the grid's card placeholder, the list's row one).
    const { NATIVE_CARD_SLOT, NATIVE_ROW_SLOT } = await import('./adsense-slot')
    for (const c of NATIVE_CARD_SLOT.split(' ')) expect(card.className.split(' ')).toContain(c)
    for (const c of NATIVE_ROW_SLOT.split(' ')) expect(row.className.split(' ')).toContain(c)
    for (const a of [card, row]) {
      // Inside a full-height wrapper, so the phone grid's padding back onto the gutter applies (an inset-0 ignores padding).
      expect(a.firstElementChild!.className).toBe('relative h-full')
      const inner = a.firstElementChild!.firstElementChild!
      expect(inner.className).toContain('absolute inset-0 flex flex-col gap-3')
      expect(inner.children[0].querySelector('[data-adsense-state]')!.textContent).toBe('Advertisement')
      expect(inner.children[0].className).toContain('h-8')
      expect(inner.children[1].className).toContain('flex-1')
    }
  })
})

describe('on the server', () => {
  it('only the reserved space: no words, no decision, the same fixed box', async () => {
    const AdSenseSlot = await freshSlot()
    const { renderToStaticMarkup } = await import('react-dom/server')
    const html = renderToStaticMarkup(<AdSenseSlot kind="inline" />)
    expect(html).not.toMatch(/Advertise|Advertisement|adsbygoogle/)
    expect(html).toContain('w-[var(--ad-w,100%)] max-w-full h-[var(--ad-h,280px)] sm:w-[var(--ad-w,336px)] sm:@min-[728px]:w-[var(--ad-w,728px)] sm:@min-[728px]:h-[var(--ad-h,90px)]')
    expect(html).toContain('@container w-full')
  })
  it('a native row or card: the same reserved size as after mount (no CLS)', async () => {
    const AdSenseSlot = await freshSlot()
    const { renderToStaticMarkup } = await import('react-dom/server')
    const row = renderToStaticMarkup(<AdSenseSlot kind="native" shape="row" className="col-span-full" />)
    const card = renderToStaticMarkup(<AdSenseSlot kind="native" shape="card" />)
    for (const html of [row, card]) expect(html).not.toMatch(/Advertise|Advertisement|adsbygoogle/)
    expect(row).toContain('h-[148px] sm:h-[136px]')
    expect(card).toContain('max-sm:h-[max(294px,calc(50vw+65px))]')
  })
  it('⛔ every kind reserves the one 32px label line the client draws, and nothing above it (no caption line since 2026-12-08)', async () => {
    const AdSenseSlot = await freshSlot()
    const { renderToStaticMarkup } = await import('react-dom/server')
    for (const el of [<AdSenseSlot key="i" kind="inline" />, <AdSenseSlot key="s" kind="side" />, <AdSenseSlot key="r" kind="native" shape="row" />, <AdSenseSlot key="c" kind="native" shape="card" />]) {
      const html = renderToStaticMarkup(el)
      expect(html).toContain('<div aria-hidden="true" class="h-8 shrink-0"></div>')
      expect(html).not.toContain('h-[18px]')
    }
  })
})

describe('ads removed on this device (Google confirmed the favorite, owner 2026-12-03)', () => {
  // jsdom's own localStorage is not usable under this runner: a plain in-memory one, per test.
  beforeEach(() => {
    const map = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => map.get(k) ?? null,
      setItem: (k: string, v: string) => { map.set(k, String(v)) },
      removeItem: (k: string) => { map.delete(k) },
      clear: () => map.clear(),
      key: (i: number) => [...map.keys()][i] ?? null,
      get length() { return map.size },
    } as Storage)
  })
  afterEach(() => { document.documentElement.classList.remove('no-ads') })

  it('⛔ a device that chose it: no tag, no push, no panel — only the reserved slot, which globals.css hides', async () => {
    localStorage.setItem('eno:noads', '2')
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="native" shape="row" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.textContent).not.toContain('Advertise on eno.vn')
    expect(scripts()).toBe(0)
    expect(window.adsbygoogle).toBeUndefined()
    expect(container.querySelectorAll('aside.native-noads-hidden')).toHaveLength(3)
  })

  it('⛔ the head script marks <html> before the first paint (NO_ADS_HEAD_JS)', async () => {
    const { NO_ADS_HEAD_JS } = await import('@/lib/adsense')
    new Function(NO_ADS_HEAD_JS)()
    expect(document.documentElement.classList.contains('no-ads')).toBe(false)
    localStorage.setItem('eno:noads', '2')
    new Function(NO_ADS_HEAD_JS)()
    expect(document.documentElement.classList.contains('no-ads')).toBe(true)
  })

  it('the feed\'s ad cells: there before, gone the moment "No ads" is chosen on this page', async () => {
    await freshSlot()
    const { useGoogleAdCells } = await import('./adsense-slot')
    const { removeAds } = await import('@/lib/adsense')
    function Probe() { return <span data-cells={String(useGoogleAdCells())} /> }
    const { container } = render(<Probe />)
    const cells = () => container.querySelector('span')!.getAttribute('data-cells')
    expect(cells()).toBe('true')
    await act(async () => { removeAds() })
    expect(cells()).toBe('false')
    expect(localStorage.getItem('eno:noads')).toBe('2')
    expect(document.documentElement.classList.contains('no-ads')).toBe(true)
  })

  it('a slot already waiting never pushes once "No ads" is chosen', async () => {
    const io = installIO()
    const AdSenseSlot = await freshSlot()
    const { removeAds } = await import('@/lib/adsense')
    render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    await act(async () => { removeAds() })
    await io.scrollNear()
    await act(async () => {})
    if (scripts()) await loadTag()
    expect(window.adsbygoogle ?? []).toHaveLength(0)
  })
})

describe('the page\'s answer is the stored one, and <html> follows it', () => {
  it('a class left by a page cached before 2026-12-03 ("no-ads" for the old, unconfirmed value) goes, and the ads show', async () => {
    const map = new Map<string, string>([['eno:noads', '1']])
    vi.stubGlobal('localStorage', { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => { map.set(k, v) }, removeItem: (k: string) => { map.delete(k) } } as unknown as Storage)
    document.documentElement.classList.add('no-ads')
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(document.documentElement.classList.contains('no-ads')).toBe(false)
    expect(container.querySelector('ins.adsbygoogle')).not.toBeNull()
  })
})

// ⛔ "REMOVE ADS" BESIDE EVERY AD (owner, 2026-12-01; 2026-12-03: "pop out nicely primary goal is to make users to add us to google
// preference", and the ads go only when Google confirms it — src/lib/preferred-source.test.ts has the answer's own tests).
const nb = vi.hoisted(() => ({ open: vi.fn(async (_o: { url: string }) => {}) }))
vi.mock('@capacitor/browser', () => ({ Browser: nb }))

describe('"Remove ads" beside every ad', () => {
  beforeEach(() => {
    const store = () => { const map = new Map<string, string>(); return { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => { map.set(k, String(v)) }, removeItem: (k: string) => { map.delete(k) } } as unknown as Storage }
    vi.stubGlobal('localStorage', store())
    vi.stubGlobal('sessionStorage', store())
    nb.open.mockClear()
    delete window.PREFERRED_SOURCE
    document.head.querySelectorAll('script[src*="news.google.com"]').forEach((s) => s.remove())
  })
  afterEach(() => { document.documentElement.classList.remove('no-ads') })

  const FULL = 'Remove ads: add eno.vn to Google favorites'
  const button = (c: HTMLElement) => c.querySelector<HTMLButtonElement>('button[data-remove-ads]')

  it('sits on the label line of every kind of slot — the ad\'s own 32px line, never a line of its own', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="inline" /><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="native" shape="row" /><AdSenseSlot kind="side" /></>)
    await act(async () => {})
    const rows = [...container.querySelectorAll('[data-adsense-state]')].map((p) => p.parentElement!)
    expect(rows).toHaveLength(4)
    for (const r of rows) {
      expect(r.className).toContain('h-8')
      // jsdom has no layout, so nothing is measured and the whole phrase shows, as its name (the picks: the test below).
      expect(r.querySelector('button[data-remove-ads]')!.getAttribute('aria-label')).toBe(FULL)
    }
    // The inline slot's line is the column's width, at most the widest ad's: room for the whole phrase beside a 336px ad too.
    expect(rows[0].className).toContain('w-full max-w-[728px]')
    expect(rows[3].className).toContain('w-[300px]')
    // ⛔ ONE pill on the line, no caption line of its own (owner 2026-12-08: "fit in mobile as 1 button").
    expect(container.querySelector('[data-remove-ads-caption]')).toBeNull()
  })

  it('⛔ one pill, the longest phrase its line holds — the same words, shorter (owner 2026-12-08: "Remove ads: add us to Google <3")', async () => {
    const US = 'Remove ads: add us to Google'
    const HEART = 'Remove ads: add us to Google ♡'
    // jsdom has no layout: the label is 90px, the whole pills 330 / 230 / 215px, and each line as wide as the test says.
    let lineW = 0
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(function (this: HTMLElement) {
      return this.querySelector(':scope > [data-adsense-state]') ? lineW : 0
    })
    const WIDTH: Record<string, number> = { [FULL]: 330, [HEART]: 230, [US]: 215 }
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      const width = this.hasAttribute('data-adsense-state') ? 90 : this.className.includes('tracking-tight') ? 205 : WIDTH[this.textContent ?? ''] ?? 0
      return { width, height: 0, x: 0, y: 0, top: 0, left: 0, right: width, bottom: 0, toJSON: () => ({}) } as DOMRect
    })
    const AdSenseSlot = await freshSlot()
    const pillAt = async (w: number) => {
      lineW = w
      const { container, unmount } = render(<AdSenseSlot kind="native" shape="row" />)
      await act(async () => {})
      const b = button(container)!
      const out = { text: b.textContent, phrase: b.getAttribute('data-remove-ads-phrase'), title: b.getAttribute('title'), aria: b.getAttribute('aria-label') }
      unmount()
      return out
    }
    // A wide line: the whole phrase, no title. 90 + 8 + 330 = 428.
    expect(await pillAt(500)).toEqual({ text: FULL, phrase: 'full', title: null, aria: FULL })
    // A phone from 390px: the heart. 90 + 8 + 230 = 328. Its name: the same words without the symbol (Label in Name).
    expect(await pillAt(340)).toEqual({ text: HEART, phrase: 'heart', title: FULL, aria: US })
    // A 360px phone: the same heart in a smaller pill (owner, 2027-01-01: "the heart version on mobile"). 90 + 8 + 205 = 303.
    expect(await pillAt(310)).toEqual({ text: HEART, phrase: 'heart-small', title: FULL, aria: US })
    // The narrowest: "Remove ads" — still one pill, the whole phrase as its name and title.
    expect(await pillAt(300)).toEqual({ text: 'Remove ads', phrase: 'short', title: FULL, aria: FULL })
    // ⛔ Never another phrase (the owner: "'Remove ads via Google' is not the same").
    expect(document.body.innerHTML).not.toContain('via Google')
  })

  it('Google\'s own G on a white disc on every pill (owner 2026-12-08: "like googles official button"), never a generic star', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<><AdSenseSlot kind="inline" /><AdSenseSlot kind="native" shape="card" /><AdSenseSlot kind="native" shape="row" /><AdSenseSlot kind="side" /></>)
    await act(async () => {})
    const pills = [...container.querySelectorAll('button[data-remove-ads]')]
    expect(pills).toHaveLength(4)
    for (const p of pills) {
      const disc = p.querySelector('span.bg-white.rounded-full')!
      expect(disc.querySelector('svg path[fill="#4285F4"]')).not.toBeNull()
      expect(disc.getAttribute('aria-hidden')).toBe('true')
    }
  })

  it('⛔ every box still holds the ad it asks for under the 32px line and its 12px gap (a short box would ask Google for nothing)', async () => {
    const { NATIVE_CARD_SLOT, NATIVE_ROW_SLOT } = await import('./adsense-slot')
    const { rowBannerSize } = await import('@/lib/adsense')
    const [phone, wide] = [...NATIVE_ROW_SLOT.matchAll(/h-\[(\d+)px\]/g)].map((m) => Number(m[1]) - 32 - 12)
    expect(rowBannerSize(366, phone)).toEqual({ w: 320, h: 100 })
    expect(rowBannerSize(1296, wide)).toEqual({ w: 728, h: 90 })
    for (const m of NATIVE_CARD_SLOT.matchAll(/(\d+)px[,\]]/g)) if (Number(m[1]) > 100) expect(Number(m[1]) - 32 - 12).toBeGreaterThanOrEqual(250)
  })

  it('beside eno\'s own panel too (a robot, an unfilled slot): the place is an ad place either way', async () => {
    Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => true })
    try {
      const AdSenseSlot = await freshSlot()
      const { container } = render(<AdSenseSlot kind="inline" />)
      await act(async () => {})
      expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
      expect(button(container)).not.toBeNull()
    } finally {
      delete (navigator as { webdriver?: boolean }).webdriver
    }
  })

  it('never on an empty, hidden slot (an app build without Google\'s WebView API for Ads)', async () => {
    h.native = true
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('[data-adsense-state="pending"]')).not.toBeNull()
    expect(button(container)).toBeNull()
  })

  it('⛔ the tap removes nothing; Google\'s yes does — its own one-tap confirmation, the reader stays on eno.vn', async () => {
    const io = installIO()
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(document.head.querySelector('script[src*="news.google.com"]')).toBeNull() // nothing before an ad is asked for
    await io.scrollNear()
    await loadTag()
    await act(async () => { await new Promise((r) => setTimeout(r, 5)) }) // the idle preload
    const tag = document.head.querySelector<HTMLScriptElement>('script[src="https://news.google.com/swg/js/v1/publisher.js"]')
    expect(tag?.getAttribute('preferred-sources-control')).toBe('manual')
    const add = vi.fn()
    for (const f of window.PREFERRED_SOURCE as unknown as Array<(a: unknown) => void>) f({ init: vi.fn(), addPreferredSource: add })
    await act(async () => { button(container)!.click() })
    expect(add).toHaveBeenCalledTimes(1)
    expect(localStorage.getItem('eno:noads')).toBeNull()
    expect(container.querySelector('ins.adsbygoogle')).not.toBeNull()
    await act(async () => {
      window.dispatchEvent(new MessageEvent('message', { origin: 'https://news.google.com', data: { sentinel: '__ACTIVITIES__', cmd: 'result', payload: { code: 'ok', data: ['AddPreferredSourceResponse', 3, 'eno.vn'] } } }))
    })
    expect(localStorage.getItem('eno:noads')).toBe('2')
    expect(document.documentElement.classList.contains('no-ads')).toBe(true)
    // The slot is empty now (and hidden by globals.css) — no ad, no panel, no button.
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(button(container)).toBeNull()
  })

  it('the library not ready: /google-favorites in a new tab, and the ads stay here', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    await act(async () => { button(container)!.click() })
    expect(opened).toHaveBeenCalledWith('/google-favorites', '_blank', 'noopener')
    expect(localStorage.getItem('eno:noads')).toBeNull()
    opened.mockRestore()
  })

  it('⛔ a robot never loads Google\'s code (it gets eno\'s panel, never an ad)', async () => {
    Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => true })
    try {
      const io = installIO()
      const AdSenseSlot = await freshSlot()
      render(<AdSenseSlot kind="inline" />)
      await act(async () => {})
      await io.scrollNear()
      await act(async () => { await new Promise((r) => setTimeout(r, 5)) })
      expect(document.head.querySelector('script[src*="news.google.com"]')).toBeNull()
    } finally {
      delete (navigator as { webdriver?: boolean }).webdriver
    }
  })

  it('in the app (a registered build): /google-favorites in the in-app browser, no Google library here, and the ads stay', async () => {
    h.native = true
    Object.defineProperty(navigator, 'userAgent', { configurable: true, get: () => 'Mozilla/5.0 (iPhone) EnoNativeApp/1.4 EnoAds/1' })
    const io = installIO()
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    await io.scrollNear()
    await loadTag()
    await act(async () => { await new Promise((r) => setTimeout(r, 5)) })
    expect(document.head.querySelector('script[src*="news.google.com"]')).toBeNull()
    await act(async () => { button(container)!.click(); await new Promise((r) => setTimeout(r, 20)) })
    expect(nb.open).toHaveBeenCalledTimes(1)
    expect(nb.open.mock.calls[0][0].url).toMatch(/\/google-favorites#app=[0-9a-f]{32}$/)
    expect(localStorage.getItem('eno:noads')).toBeNull()
  })
})

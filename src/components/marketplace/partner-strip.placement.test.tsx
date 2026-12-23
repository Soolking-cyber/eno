// @vitest-environment jsdom
/**
 * THE PARTNER BAND'S TWO PLACEMENTS (owner, 2026-11-10: item 5 of the decision scorecard). On a phone the band is a row
 * of the home feed, not the first thing under the header; from `sm` up it is where it was. One component, two mounts,
 * each shown at its own widths by a class, both in the server's HTML:
 *   · `top`  → `max-sm:hidden`, and nothing that marks it as a feed row;
 *   · `feed` → `sm:hidden`, `data-partner-band`, and no page gutter of its own — since 2026-11-14 (owner-approved, cook r04
 *     home-b) the Partners LANE among the home page's phone lanes, named by its own heading, no longer a grid row.
 * Only the top copy runs the loop, and only from `sm` up; the feed copy holds still at every width (owner, 2026-11-14:
 * "8 still band"). So a phone's band never moves, and a hidden band never holds six rosters of logos in the DOM.
 */
import * as React from 'react'
import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'
import * as ReactDOM from 'react-dom'
import { renderToString as serverRender } from 'react-dom/server'

// `preload` recorded, then the real one (the server render's preloads, asserted above and below, still go through it).
vi.mock('react-dom', async (importOriginal) => {
  const real = await importOriginal<typeof import('react-dom')>()
  return { ...real, preload: vi.fn((...args: Parameters<typeof real.preload>) => real.preload(...args)) }
})

vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en }),
  useTr: () => (en: string) => en,
  Tr: ({ text }: { text: string }) => text,
}))

import { PartnerStrip } from './partner-strip'
import { partnerLogoSrcSet, stripPartners } from '@/lib/partner-strip'

/** Rendered as the server does it: with no `window`, or the band would come out as a hydrating client's frozen shell (ui/frozen-until-near.tsx). */
const renderToString = (node: React.ReactElement) => {
  const w = globalThis.window
  Object.defineProperty(globalThis, 'window', { value: undefined, configurable: true, writable: true })
  try { return serverRender(node) } finally { Object.defineProperty(globalThis, 'window', { value: w, configurable: true, writable: true }) }
}
const CSS = readFileSync('src/app/globals.css', 'utf8')
const sectionClass = (html: string) => /<section[^>]*class="([^"]*)"/.exec(html)![1].split(' ')

/** A browser at this width: `(min-width: 40rem)` answers for 640px and up. */
function atWidth(px: number) {
  const listeners = new Set<() => void>()
  const mq = { matches: px >= 640, addEventListener: (_: string, fn: () => void) => listeners.add(fn), removeEventListener: (_: string, fn: () => void) => listeners.delete(fn) }
  vi.stubGlobal('matchMedia', (q: string) => {
    // The top band's freeze asks the phone's side (ui/frozen-until-near.tsx `frozenWhen`, round 3): the same width, read the other way.
    if (q === '(max-width: 39.99rem)') return { ...mq, matches: !mq.matches }
    expect(q).toBe('(min-width: 40rem)')
    return mq
  })
  return { set: (w: number) => { mq.matches = w >= 640; for (const fn of listeners) fn() } }
}

async function mount(placement: 'top' | 'feed') {
  const { createRoot } = await import('react-dom/client')
  const { act } = await import('react')
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host)
  await act(async () => { root.render(<PartnerStrip placement={placement} />) })
  return { host, act, done: async () => { await act(async () => { root.unmount() }); host.remove() } }
}

afterEach(() => { vi.unstubAllGlobals() })

describe('the two placements, from the server', () => {
  it('top: hidden below sm, the full-width band it always was', () => {
    const html = renderToString(<PartnerStrip />)
    expect(sectionClass(html)).toEqual(['partner-strip', 'max-sm:hidden'])
    expect(html).not.toContain('data-partner-band')
    expect(html).toContain('max-w-7xl')
  })

  it('⛔ feed: the phone\'s Partners LANE (owner-approved 2026-11-14) — below sm only, no band chrome, named by its own heading', () => {
    const html = renderToString(<PartnerStrip placement="feed" />)
    // No `partner-strip` (the band's height, fill and hairline) and no grid row (`col-span-full`): a lane among the lanes.
    expect(sectionClass(html)).toEqual(['partner-strip-feed', 'sm:hidden'])
    expect(html).toContain('data-partner-band=""')
    expect(html).not.toContain('max-w-7xl')
    expect(html).not.toMatch(/class="[^"]*\bpx-3\b/)
    // A lane heading (the redesign's t-h2 on a phone) that labels the section, by a generated id.
    const id = /<h2 id="([^"]+)" class="([^"]*)"/.exec(html)
    expect(id).not.toBeNull()
    expect(id![2]).toContain('max-sm:text-t-h2')
    expect(html).toMatch(new RegExp(`<section aria-labelledby="${id![1].replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"`))
    expect(html).not.toContain('aria-label="eno partners"')
    // Each partner's word, whole: 14/18 bold in body ink under its mark (owner-approved 2026-11-15, build 7 — it was 14/20 ink).
    expect(html).toContain('whitespace-nowrap text-sm leading-4.5 font-bold text-body')
    // The top band keeps its label and its small word.
    const top = renderToString(<PartnerStrip />)
    expect(top).toContain('aria-label="eno partners"')
    expect(top).not.toContain('<h2')
  })

  it('each sends every partner once, as one still row', () => {
    for (const placement of ['top', 'feed'] as const) {
      const html = renderToString(<PartnerStrip placement={placement} />)
      expect(html.match(/<li class="partner-strip-item"/g)?.length).toBe(stripPartners().length)
      expect(html).not.toContain('data-loop')
    }
  })
})

describe('only the top copy runs the loop, from sm up; the feed copy holds still', () => {
  const n = () => stripPartners().length
  const items = (host: HTMLElement) => host.querySelectorAll('li.partner-strip-item').length
  const still = (host: HTMLElement) => {
    expect(items(host)).toBe(n())
    expect(host.querySelector('.partner-strip-track')!.hasAttribute('data-loop')).toBe(false)
    expect(host.querySelectorAll('li[data-copy="1"]')).toHaveLength(0)
    expect(host.querySelector('[aria-hidden]')).toBeNull()
    expect(host.querySelector('.partner-strip-pause')).toBeNull()
    // Every partner once, each one a link the keyboard reaches.
    expect(host.querySelectorAll('a.partner-strip-link:not([tabindex="-1"])')).toHaveLength(n())
  }

  it('⛔ on a phone the band holds still (owner 2026-11-14): one row, no repeats, no loop, no pause button; the hidden top copy is still too', async () => {
    atWidth(390)
    const feed = await mount('feed')
    still(feed.host)
    await feed.done()
    const top = await mount('top')
    still(top.host)
    await top.done()
  })

  it('from sm up: the top copy loops with its pause button; the hidden feed copy stays the one still row', async () => {
    atWidth(1280)
    const top = await mount('top')
    expect(items(top.host)).toBe(n() * 6)
    expect(top.host.querySelector('.partner-strip-pause')).not.toBeNull()
    await top.done()
    const feed = await mount('feed')
    still(feed.host)
    await feed.done()
  })

  it('the top copy follows the window across the breakpoint; the feed copy holds still through it', async () => {
    const win = atWidth(390)
    const top = await mount('top')
    expect(items(top.host)).toBe(n())
    await top.act(async () => { win.set(800) })
    expect(items(top.host)).toBe(n() * 6)
    expect(top.host.querySelector('.partner-strip-pause')).not.toBeNull()
    await top.act(async () => { win.set(390) })
    still(top.host)
    await top.done()
    const feed = await mount('feed')
    for (const w of [390, 800, 390]) {
      await feed.act(async () => { win.set(w) })
      still(feed.host)
    }
    await feed.done()
  })

  it('⛔ the top copy has no repeat below sm, at load or after a desktop window is narrowed: its repeats are plain eager images', async () => {
    // A repeat is `<img src=logo>` with no media query of its own, so one that existed on a phone would be fetched.
    const win = atWidth(1280)
    const top = await mount('top')
    expect(top.host.querySelectorAll('li[data-copy="1"]').length).toBe(n() * 5)
    await top.act(async () => { win.set(390) })
    expect(top.host.querySelectorAll('li[data-copy="1"]').length).toBe(0)
    // Only the server's row is left, and its images are lazy: in a hidden band they are not fetched.
    expect([...top.host.querySelectorAll('li img')].every((img) => img.getAttribute('loading') === 'lazy')).toBe(true)
    await top.done()
  })
})

describe('no logo is fetched before its band is near', () => {
  const logos = () => stripPartners().map((p) => p.logo.src)
  const imgs = (html: string) => html.match(/<img\b[^>]*>/g) ?? []
  const attr = (tag: string, name: string) => new RegExp(`\\s${name}="([^"]*)"`).exec(tag)?.[1]
  const preloads = (html: string) => html.match(/<link\b[^>]*rel="preload"[^>]*>/g) ?? []

  it('⛔ neither copy preloads a logo from the server: the band closes the page (hub question 66), the lane is a scroll away', () => {
    for (const placement of ['top', 'feed'] as const) expect(renderToString(<PartnerStrip placement={placement} />)).not.toContain('rel="preload"')
  })

  it('both copies: a plain lazy <img> per logo from the server (nothing a phone fetches for a hidden band), alt and size kept', () => {
    for (const placement of ['top', 'feed'] as const) {
      const html = renderToString(<PartnerStrip placement={placement} />)
      // ⛔ Not a <picture> over a blank image: WebKit downloaded every logo twice with one.
      expect(html).not.toContain('<picture')
      expect(html).not.toContain('data:image')
      expect(imgs(html).map((img) => [attr(img, 'src'), attr(img, 'loading'), attr(img, 'alt'), attr(img, 'width'), attr(img, 'height')])).toEqual(
        stripPartners().map((p) => [p.logo.src, 'lazy', p.name, String(p.logo.width), String(p.logo.height)]))
    }
  })

  it('in the browser the repeats of the copy that loops (the top copy, from sm up) are eager, so the loop never slides in a logo still to be fetched', async () => {
    atWidth(1280)
    const band = await mount('top')
    const first = [...band.host.querySelectorAll('li[data-copy="0"] > a > span > img')]
    const repeats = [...band.host.querySelectorAll('li[data-copy="1"] > a > span > img')]
    expect(first.map((img) => img.getAttribute('loading'))).toEqual(stripPartners().map(() => 'lazy'))
    expect(repeats).toHaveLength(stripPartners().length * 5)
    expect(repeats.every((img) => !img.hasAttribute('loading'))).toBe(true)
    expect(repeats.slice(0, stripPartners().length).map((img) => img.getAttribute('src'))).toEqual(logos())
    await band.done()
  })

  // The feed copy warms its logos by PRELOADING them (each at its own srcset), never by turning its <img>s eager: that switch
  // cost ~5 ms per image on a phone right after hydration (2026-11-25). Its own preloads are the ones with no `media`.
  const feedPreloads = (spy: { mock: { calls: unknown[][] } }) =>
    spy.mock.calls.filter(([, o]) => !(o as { media?: string }).media).map(([href, o]) => [href, (o as { imageSrcSet?: string }).imageSrcSet])
  const wantPreloads = () => stripPartners().map((p) => [p.logo.src, partnerLogoSrcSet(p)])

  it("the feed copy preloads its own logos once it is on screen, so a logo scrolled in by hand is already fetched; its images stay lazy", async () => {
    const spy = vi.mocked(ReactDOM.preload); spy.mockClear()
    atWidth(390)
    const band = await mount('feed')
    const imgs = [...band.host.querySelectorAll('img')]
    expect(imgs.map((img) => [img.getAttribute('src'), img.getAttribute('loading')])).toEqual(logos().map((src) => [src, 'lazy']))
    expect(feedPreloads(spy)).toEqual(wantPreloads())
    // jsdom does not reproduce that dedupe; a real browser does (e2e/guest/home.spec.ts, the partner band).
    const free = spy.mock.calls.filter(([, o]) => !(o as { media?: string }).media)
    expect(free).toHaveLength(stripPartners().length)
    // …which is harmless ONLY for x-descriptor srcsets (`sizes` then picks nothing): a `w` srcset would make the preload and the
    // <img> choose different files, two downloads per logo.
    for (const p of stripPartners()) expect(partnerLogoSrcSet(p), p.logo.src).toMatch(/^\S+ \d+(\.\d+)?x(, \S+ \d+(\.\d+)?x)*$/)
    await band.done()
  })

  /**
   * ⛔ ON SCREEN MEANS IN VIEW, NOT "THE COPY SHOWN AT THIS WIDTH" (2026-11-29, phone home). Every phone mounts the feed copy as
   * the shown one, so warming on mount preloaded all logos (~133 KB) at ~1.4 s, racing the first card photo. With an
   * IntersectionObserver (jsdom has none, so the test above runs the fallback), nothing is preloaded until the strip is seen.
   */
  it('on a phone the feed copy preloads nothing until the strip comes into view', async () => {
    const spy = vi.mocked(ReactDOM.preload); spy.mockClear()
    const seen: { cb: IntersectionObserverCallback; el: Element | null }[] = []
    const Real = (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver
    ;(globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = class {
      cb: IntersectionObserverCallback
      constructor(cb: IntersectionObserverCallback) { this.cb = cb }
      observe(el: Element) { seen.push({ cb: this.cb, el }) }
      disconnect() {}
      unobserve() {}
      takeRecords() { return [] }
    }
    try {
      atWidth(390)
      const band = await mount('feed')
      expect(feedPreloads(spy)).toEqual([])
      expect(seen).toHaveLength(1)
      await React.act(async () => { seen[0].cb([{ isIntersecting: true, target: seen[0].el } as unknown as IntersectionObserverEntry], {} as IntersectionObserver) })
      expect(feedPreloads(spy)).toEqual(wantPreloads())
      await band.done()
    } finally {
      ;(globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = Real
    }
  })

  it("a desktop's hidden feed copy stays lazy and fetches nothing (desktop unchanged), and preloads once the window is narrowed to a phone", async () => {
    const spy = vi.mocked(ReactDOM.preload); spy.mockClear()
    const win = atWidth(1280)
    const band = await mount('feed')
    const loading = () => [...band.host.querySelectorAll('img')].map((img) => img.getAttribute('loading'))
    expect(loading()).toEqual(logos().map(() => 'lazy'))
    expect(feedPreloads(spy)).toEqual([])
    await band.act(async () => { win.set(390) })
    expect(loading()).toEqual(logos().map(() => 'lazy'))
    expect(feedPreloads(spy)).toEqual(wantPreloads())
    await band.act(async () => { win.set(1280) })
    await band.act(async () => { win.set(390) })
    expect(feedPreloads(spy), 'once per mount').toEqual(wantPreloads())
    await band.done()
  })

  it('hydrates the server row of either copy at either width without a mismatch, keeping the served nodes', async () => {
    const { hydrateRoot } = await import('react-dom/client')
    const { act } = await import('react')
    // React's own test-environment flag, so the only console errors left are what hydration reports.
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    // A copy the page hides at a width never intersects; jsdom has no observer, and FrozenUntilNear's fallback would wake it at once.
    vi.stubGlobal('IntersectionObserver', class { observe() {} unobserve() {} disconnect() {} })
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const recovered: unknown[] = []
    try {
      for (const width of [390, 1280]) {
        atWidth(width)
        for (const placement of ['top', 'feed'] as const) {
          const host = document.createElement('div')
          // The server's render has no `window` (FrozenUntilNear reads it to tell the server from the client): hide jsdom's.
          const w = globalThis.window
          vi.stubGlobal('window', undefined)
          try { host.innerHTML = renderToString(<PartnerStrip placement={placement} />) } finally { vi.stubGlobal('window', w) }
          document.body.append(host)
          const served = [...host.querySelectorAll('img')]
          expect(served).toHaveLength(stripPartners().length)
          let root: ReturnType<typeof hydrateRoot> | undefined
          await act(async () => { root = hydrateRoot(host, <PartnerStrip placement={placement} />, { onRecoverableError: (e) => recovered.push(e) }) })
          // Hydrated in place: the server's img nodes were adopted, not thrown away for a client render.
          expect(served.every((img) => host.contains(img))).toBe(true)
          // Every served logo stays lazy after hydration: the phone's feed copy warms its logos by preloading them (above).
          expect(served.map((img) => img.getAttribute('loading'))).toEqual(served.map(() => 'lazy'))
          await act(async () => { root!.unmount() })
          host.remove()
        }
      }
      expect(recovered).toEqual([])
      expect(error).not.toHaveBeenCalled()
    } finally {
      error.mockRestore()
    }
  })
})

describe('the stylesheet side', () => {
  it('a directed cold link never paints it: the whole phone lanes block is out of its first frame, by display', () => {
    // The 2026-11-10 grid-row rule went with the row; the lanes block carries the copy now (explorer-url.ts LANES_OFF_ATTR).
    expect(CSS).not.toContain('.feed-grid > [data-partner-band]')
    expect(CSS).toMatch(/html\[data-home-lanes-off\] \[data-home-lanes\] \{\s*display: none;\s*\}/)
  })

  it('counts twelve first children of the feed grid again: the partner row left the grid (2026-11-14)', () => {
    expect(CSS).toContain('.feed-grid > *:nth-child(-n + 12) [data-feed-card],')
    expect(CSS).toContain('.feed-grid > *:nth-child(-n + 12)[data-feed-card] {')
    expect(CSS).not.toMatch(/\.feed-grid > \*:nth-child\(-n \+ 13\)/)
    // The LIST view's page one is thirteen children: its twelve rows and the ad row after the sixth.
    expect(CSS).toContain('[data-feed-list] > [data-feed-card]:nth-child(-n + 13) { content-visibility: visible; }')
  })

  it('⛔ the lane has no band chrome (owner-approved 2026-11-14: the 11-10 hairlines are reversed) and shows three whole raised tiles (build 8)', () => {
    expect(CSS).not.toMatch(/\.partner-strip-feed \{\s*border-top/)
    // Owner-approved 2026-11-15 (build 8): EXACT thirds of the text column — three whole tiles 12px edge to 12px edge and the
    // fourth starting at the screen edge (build 7's 24px edge of it was marked broken by the blind critics) — 72 tall, the mark
    // over its word; a word wider than its tile widens it. Raised like the category pills (the search-edge rim and the chip
    // lift) at the photo radius; the viewport bleeds to the screen edges and keeps 6px under the tiles for the lift.
    const link = /\n\.partner-strip-feed \.partner-strip-link \{([^}]*)\}/.exec(CSS)![1]
    for (const d of ['width: calc((100vw - 3rem) / 3);', 'min-width: max-content;', 'height: 4.5rem;', 'flex-direction: column;', 'border: 1px solid var(--color-search-edge);', 'border-radius: var(--radius-media);', 'background: var(--color-background);', 'box-shadow: var(--shadow-chip);']) expect(link).toContain(d)
    expect(link).not.toContain('4.5rem) / 3')
    for (const w of [360, 375, 390, 412, 430]) expect(12 + 3 * ((w - 48) / 3) + 2 * 12 + 12).toBe(w) // the 3rd tile ends on the 12px edge
    expect(CSS).toMatch(/\n\.partner-strip-feed \.partner-strip-viewport \{[^}]*padding-block: 0\.125rem 0\.375rem;/)
    // A mark is drawn inside its tile's width, so only its word can widen the tile.
    expect(CSS).toMatch(/\n\.partner-strip-feed \.partner-strip-logo,\n\.partner-strip-feed \.partner-strip-logo-wide \{\s*width: 0;\s*min-width: 100%;\s*object-fit: contain;\s*\}/)
    expect(CSS).toMatch(/\n\.partner-strip-feed \.partner-strip-viewport \{\s*margin-inline: -0\.75rem;/)
    expect(CSS).toMatch(/\n\.partner-strip-feed \.partner-strip-track \{\s*gap: 0\.75rem;\s*padding-inline: 0\.75rem;\s*\}/)
  })

  it('⛔ the feed copy scrolls by hand with no edge fade (owner 2026-11-14); the top copy keeps its fade', () => {
    expect(CSS).toMatch(/\n\.partner-strip-feed \.partner-strip-viewport \{\s*overflow-x: auto;\s*-webkit-mask-image: none;\s*mask-image: none;\s*\}/)
    // The base rule (the top copy, from sm up) still fades both ends.
    const base = /\n\.partner-strip-viewport \{([^}]*)\}/.exec(CSS)![1]
    expect(base).toContain('overflow: hidden;')
    expect(base).toContain('-webkit-mask-image: linear-gradient(')
    expect(base).toMatch(/\smask-image: linear-gradient\(/)
  })

  it('guard: under reduced motion the looping copy still never moves, its repeats and pause button hidden', () => {
    expect(CSS).toMatch(/@media \(prefers-reduced-motion: reduce\) \{\s*\.partner-strip-track\[data-loop\] \{ animation: none; \}\s*\.partner-strip-item\[data-copy="1"\],\s*\.partner-strip-pause \{ display: none; \}/)
  })
})

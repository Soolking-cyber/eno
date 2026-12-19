import type { Browser, Page } from '@playwright/test'
// `test` from helpers seeds the cookie-consent choice before navigation, so the first-visit dialog
// never sits over the search box the last test types into.
import { test, expect } from '../helpers'
import { SITE_NAME } from '../../src/lib/edition'
import { ledePlacementFor } from '../../src/app/[lang]/c/[category]/(index)/lede-placement'
import worker from '../../infra/cloudflare/eno-html-edge-cache.js'

// ─────────────────────────────────────────────────────────────────────────────
// WHAT A CRAWLER READS, WITHOUT JAVASCRIPT (SEO wave B, H2; pins H1a, H1b and H1c).
//
// A route `loading.tsx` wraps its page in a Suspense boundary, and React moves a finished boundary
// over 500 B into `<div hidden id="S:0">` at the end of the body whenever the shell's bytes plus the
// boundary's pass 12,800 B, which on these pages is always, cached HTML and bots included (the rule
// and its source lines are in src/app/[lang]/crawler-visible-html-contract.test.ts). Only an inline
// script reveals it. Until wave B every crawler got, on the home, category and listing pages, the H1
// under `[hidden]`, the header, `<main>` and search box twice (the skeleton's and the page's), and as
// visible text the skeleton's header and footer.
// The fix, and what this spec holds it to:
//  - the listing page has no loading boundary (H1a): nothing on it is hidden;
//  - the category page (H1b) and home (H1c) keep a skeleton for the grid, the owner's hybrid, so
//    their header, `<main>`, breadcrumb, H1 and (per LEDE_PLACEMENT) lede render in a segment layout
//    above the boundary. `S:0` is still there, holding the grid, and that is correct.
// The contract test pins the files; this reads the HTML the server actually sends, the way a crawler
// does, so a boundary added inside a component (which no file check can see) fails here too.
//
// ⛔ Fixture-backed like the rest of e2e/ci (scripts/ci-fixtures.ts). Never point E2E_CI_BASE at
// production.
// ─────────────────────────────────────────────────────────────────────────────

/** The four crawlers the live measurement used (plan v4, H2), by the user agent each sends. */
const CRAWLERS: [string, string][] = [
  ['Googlebot', 'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)'],
  ['OAI-SearchBot', 'Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; OAI-SearchBot/1.3; +https://openai.com/searchbot)'],
  ['PerplexityBot', 'Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; PerplexityBot/1.0; +https://perplexity.ai/perplexitybot)'],
  ['bingbot', 'Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm) Chrome/116.0.1938.76 Safari/537.36'],
]

const HOME = '/'
const CATEGORY = '/c/electronics'
const CATEGORY_LEDE = ledePlacementFor(CATEGORY.split('/').pop()!)
/** A plain electronics fixture with no `affiliateUrl`. */
const LISTING = '/listings/ci-l-1'
/** The fixture category's English name (ci-fixtures.ts upserts it from src/lib/taxonomy.ts). */
const CATEGORY_NAME = 'Electronics'

/**
 * ⚠️ EXACTLY THESE SELECTORS; DO NOT BROADEN THEM. React writes an outlined boundary as
 * `<div hidden id="S:n">` and its placeholder as `<template id="B:n">`. An errored `ssr:false`
 * boundary (every `next/dynamic` with `ssr: false` renders client-side by design) is written in place
 * as `<!--$!--><template data-dgst=…>` with NO id (next/dist/compiled/react-dom/cjs/
 * react-dom-server.node.production.js:6945-6962, React 19.2.8 as Next 16.3.6 ships it), and a wider
 * selector would fail the listing page on those.
 */
const OUTLINED = 'div[hidden][id^="S:"]'
const PLACEHOLDER = 'template[id^="B:"]'

/** The server's HTML as a crawler that runs no JavaScript sees it: React's reveal script never runs. */
async function crawl(browser: Browser, userAgent: string, path: string): Promise<Page> {
  const ctx = await browser.newContext({ javaScriptEnabled: false, userAgent, locale: 'en-US' })
  const page = await ctx.newPage()
  const res = await page.goto(path)
  expect(res?.status(), `${path} must answer 200`).toBe(200)
  return page
}

/** Whether the element (the first match) sits under any `[hidden]` ancestor, itself included. */
const underHidden = (page: Page, selector: string) =>
  page.locator(selector).first().evaluate((el) => !!el.closest('[hidden]'))

/**
 * The footer's link groups (footer.tsx, ui/disclosure rows). Until 2026-11-25 React SSR'd each closed panel as a plain
 * `hidden=""` (now never: `collapse="below-sm"`, asserted below), and ui/disclosure switched it to `until-found` only after hydration, so with
 * JavaScript off the footer's link text sits under [hidden]. That is the footer's own contract, not
 * the page's (globals.css forces the panels open from 40rem, and the links stay in the HTML), so it is
 * pinned separately below and left out of the page's hidden-word count.
 */
const FOOTER_PANEL = '#app-footer [data-slot="disclosure-panel"]'

/** Words in text under `[hidden]`, leaving out script, style, template and noscript (not page text) and the footer panels' link text. */
const hiddenWords = (page: Page) =>
  page.evaluate((footerPanel) => {
    let n = 0
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    for (let t = walk.nextNode(); t; t = walk.nextNode()) {
      const el = t.parentElement
      if (!el || el.closest('script, style, template, noscript') || !el.closest('[hidden]')) continue
      // Only a footer panel's LINK text is exempt: any other text put in a panel still counts.
      if (el.closest(footerPanel) && el.closest('a[href]')) continue
      n += (t.textContent ?? '').split(/\s+/).filter(Boolean).length
    }
    return n
  }, FOOTER_PANEL)

test.describe('crawler-visible HTML, JavaScript off', () => {
  for (const [bot, userAgent] of CRAWLERS) {
    for (const path of [HOME, CATEGORY, LISTING]) {
      test(`${bot} ${path}: one visible H1, one header, one <main>, one search box`, async ({ browser }) => {
        const page = await crawl(browser, userAgent, path)
        // Every <h1> in the document, hidden ones included: a second copy in S:0 is the regression.
        await expect(page.locator('h1')).toHaveCount(1)
        expect(await underHidden(page, 'h1'), 'the H1 must not be under [hidden]').toBe(false)
        await expect(page.locator('[id="app-header"]')).toHaveCount(1)
        await expect(page.locator('[id="main"]')).toHaveCount(1)
        await expect(page.locator('[id="app-header"] input[name="q"]')).toHaveCount(1)
        await page.context().close()
      })
    }

    test(`${bot} ${LISTING}: nothing outlined, no word under [hidden]`, async ({ browser }) => {
      const page = await crawl(browser, userAgent, LISTING)
      await expect(page.locator(OUTLINED)).toHaveCount(0)
      await expect(page.locator(PLACEHOLDER)).toHaveCount(0)
      expect(await hiddenWords(page)).toBe(0)
      // The footer's links are still in the HTML a crawler reads, each an <a href> (followable), and
      // from 40rem up the panels holding them display (globals.css), so a desktop crawler sees them.
      expect(await page.locator(`${FOOTER_PANEL} a[href]`).count()).toBeGreaterThan(0)
      // ⛔ And none of them under [hidden] (2026-11-25, Seobility crawl 7 skipped the footer's links there): ui/disclosure
      // `collapse="below-sm"` collapses a phone's closed group by CSS only.
      expect(await page.locator(`${FOOTER_PANEL} a[href]`).evaluateAll((as) => as.filter((a) => a.closest('[hidden]')).length)).toBe(0)
      await page.setViewportSize({ width: 1280, height: 900 })
      const shown = await page.locator(FOOTER_PANEL).evaluateAll((els) => els.every((el) => getComputedStyle(el).display !== 'none'))
      expect(shown, 'from 40rem every footer link panel must display with JavaScript off').toBe(true)
      await page.context().close()
    })

    test(`${bot} ${CATEGORY}: H1, breadcrumb and lede in the first HTML (lede: ${CATEGORY_LEDE})`, async ({ browser }) => {
      const page = await crawl(browser, userAgent, CATEGORY)
      await expect(page.locator('h1')).toContainText(CATEGORY_NAME)
      // The breadcrumb primitive's own markers (ui/breadcrumb: aria-label="breadcrumb", lowercase, and
      // data-slot). The label is the one a screen reader and a crawler read.
      const crumb = 'nav[aria-label="breadcrumb"][data-slot="breadcrumb"]'
      await expect(page.locator(crumb)).toHaveCount(1)
      expect(await underHidden(page, crumb), 'the breadcrumb must not be under [hidden]').toBe(false)
      const lede = '[data-category-lede]'
      await expect(page.locator(lede)).toHaveCount(1)
      // Decision H-c, per slug since 2026-11-14 (owner-approved, cook r06 goods): read from the one function the layout and the
      // page read. A goods category ('after-grid') renders it inline right after the grid and before Guides.
      if (CATEGORY_LEDE === 'page') expect(await page.locator(lede).evaluate((el, sel) => !!el.closest(sel), OUTLINED)).toBe(true)
      else expect(await underHidden(page, lede), 'the lede must not be under [hidden]').toBe(false)
      if (CATEGORY_LEDE === 'after-grid') {
        const order = await page.evaluate((sel) => {
          const l = document.querySelector(sel)!
          const grid = document.querySelector('[data-listings-ready]')
          const guides = [...document.querySelectorAll('h2')].find((h) => /Guides|Cẩm nang/.test(h.textContent ?? ''))
          const after = (a: Element | null | undefined, b: Element) => !a || !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING)
          return { afterGrid: after(grid, l), beforeGuides: !guides || !!(l.compareDocumentPosition(guides) & Node.DOCUMENT_POSITION_FOLLOWING) }
        }, lede)
        expect(order).toEqual({ afterGrid: true, beforeGuides: true })
      }
      await page.context().close()
    })

    test(`${bot} ${HOME}: the H1 is the site title, opening on the site name`, async ({ browser }) => {
      const page = await crawl(browser, userAgent, HOME)
      // SITE_NAME is decided by NEXT_PUBLIC_ENO_EDITION, read here in the runner and inlined in the
      // server at build time (ci.yml sets it for the whole job). Check they agree first, so a runner
      // without it fails on that and not as a wrong heading.
      await expect(page.locator('meta[property="og:site_name"]'), 'the runner and the build must share NEXT_PUBLIC_ENO_EDITION').toHaveAttribute('content', SITE_NAME)
      // Since 2026-11-17 the home H1 is the site's title in words (owner: "Single H1 with reasonable length … worth it?"),
      // still opening on the name Google's brand review reads: "<SITE_NAME> — free classifieds for expats and locals in Vietnam."
      await expect(page.locator('h1')).toHaveCount(1)
      await expect(page.locator('h1')).toHaveText(new RegExp(`^${SITE_NAME.replace(/\./g, '\\.')} — .{20,}`))
      await page.context().close()
    })
  }
})

/**
 * No hydration error on the pages whose markup wave B moved. A mismatch now re-renders from the
 * nearest boundary, which on the listing page (no boundary since H1a) is the ROOT. Both `pageerror`
 * and the console are read: React 19 reports recoverable errors through reportError.
 */
/**
 * ⛔ THE EDGE WORKER MOVES THE PAGE'S CHUNKS BEHIND THE FIRST PAINT BY THE EXACT MARKUP REACT WRITES (infra/cloudflare/eno-html-edge-cache.js).
 * A shape it stops recognising is a silent no-op, so a Next.js upgrade would quietly lose the gain, and a real document has never been
 * hydrated by the unit tests: this runs a REAL build's documents through the REAL Worker, then in a real browser at 6x CPU.
 */
async function throughEdgeWorker(html: string, path: string): Promise<string> {
  const realFetch = globalThis.fetch
  const realCaches = (globalThis as { caches?: unknown }).caches
  globalThis.fetch = (async () => new Response(html, {
    headers: { 'content-type': 'text/html; charset=utf-8', 'content-language': 'en', 'cache-control': 's-maxage=21600' },
  })) as typeof fetch
  Object.defineProperty(globalThis, 'caches', { configurable: true, value: { default: { match: async () => undefined, put: async () => undefined, delete: async () => false } } })
  try {
    const res = await worker.fetch(new Request(`https://eno.vn${path}`, { headers: { 'accept-language': 'en' } }), {}, { waitUntil: () => undefined }) as Response
    return await res.text()
  } finally {
    globalThis.fetch = realFetch
    Object.defineProperty(globalThis, 'caches', { configurable: true, value: realCaches })
  }
}

test.describe('the edge Worker on a real build', () => {
  for (const path of [HOME, CATEGORY]) {
    test(`${path}: head chunks move to the loader, the bootstrap stays, and the page hydrates clean`, async ({ page, request }) => {
      test.setTimeout(120_000)
      const html = await (await request.get(path, { headers: { 'accept-language': 'en' } })).text()
      const out = await throughEdgeWorker(html, path)
      const head = out.slice(0, out.indexOf('</head>'))
      expect(head.match(/<script\b[^>]*\bsrc="\/_next\/static\/[^"]+"[^>]*>/g)?.filter((t) => !/noModule/i.test(t)) ?? [], 'chunk tags left in the head').toEqual([])
      const loader = /<script>\(function\(s,d\).*?\}\)\((\[.*?\]),0\)<\/script>$/.exec(head)
      expect(loader, 'the loader, at the end of the head').not.toBeNull()
      expect(JSON.parse(loader![1]).length, 'chunks moved').toBeGreaterThan(5)
      const body = out.slice(out.indexOf('</head>'))
      expect(body, 'the body, exactly as React wrote it').toBe(html.slice(html.indexOf('</head>')))
      // Next 16.5 (Turbopack): the bootstrap is an inline script naming the page's chunks, and the runtime (a head chunk, so the
      // loader starts it) loads any it cannot find in the head. Up to 16.3 it was `<script src=… id="_R_" async="">`.
      expect(body, 'the bootstrap, still in the body').toMatch(/<script id="_R_">\(globalThis\["TURBOPACK"\][^<]*"otherChunks"/)

      const errors: string[] = []
      page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`))
      page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`console.${m.type()}: ${m.text()}`) })
      const asked = new Map<string, number>()
      page.on('request', (r) => { if (/\/_next\/static\/.*\.js/.test(r.url())) asked.set(r.url(), (asked.get(r.url()) ?? 0) + 1) })
      let served = ''
      await page.route((u) => u.pathname === path && !u.search, async (route) => {
        if (route.request().resourceType() !== 'document') return route.fallback()
        const res = await route.fetch()
        served = await throughEdgeWorker(await res.text(), path)
        await route.fulfill({ response: res, body: served })
      })
      const cdp = await page.context().newCDPSession(page)
      await cdp.send('Emulation.setCPUThrottlingRate', { rate: 6 })
      await page.goto(path, { waitUntil: 'load', timeout: 90_000 })
      await page.waitForFunction(() => {
        const form = document.querySelector('form[role="search"]')
        return !!form && Object.keys(form).some((k) => k.startsWith('__reactFiber'))
      }, null, { timeout: 90_000 })
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 1500)))))
      expect(served, 'the browser must have been given the Worker\'s document').toContain('(function(s,d)')
      expect(await page.locator('head script:not([src])').evaluateAll((ss) => ss.some((s) => s.textContent?.startsWith('(function(s,d)'))), 'the loader, in the page').toBe(true)
      expect(errors.filter((e) => /^pageerror|#(418|423|425|467)\b|hydrat|Content Security Policy/i.test(e))).toEqual([])
      expect([...asked].filter(([, n]) => n > 1), 'a chunk asked for twice').toEqual([])
      expect(asked.size, 'chunks the loader asked for').toBeGreaterThan(5)
    })
  }
})

test.describe('no hydration error under 6x CPU', () => {
  for (const path of [HOME, CATEGORY, LISTING]) {
    test(`${path} hydrates without a React #418/#423/#425/#467 or a "Hydration" message`, async ({ page }) => {
      test.setTimeout(120_000)
      const errors: string[] = []
      page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`))
      page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`console.${m.type()}: ${m.text()}`) })
      const cdp = await page.context().newCDPSession(page)
      await cdp.send('Emulation.setCPUThrottlingRate', { rate: 6 })
      await page.goto(path, { waitUntil: 'load', timeout: 90_000 })
      // Hydrated: the header's search form carries a React fiber, and S:0, if the page has one, is revealed.
      await page.waitForFunction(() => {
        const form = document.querySelector('form[role="search"]')
        return !!form && Object.keys(form).some((k) => k.startsWith('__reactFiber')) && !document.querySelector('div[hidden][id^="S:"]')
      }, null, { timeout: 90_000 })
      // Recoverable errors are reported after the commit that hit them; give them two frames and a beat.
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 1500)))))
      expect(errors.filter((e) => /#(418|423|425|467)\b|hydrat/i.test(e))).toEqual([])
    })
  }
})

/**
 * ⛔ TEXT TYPED INTO THE SEARCH BOX BEFORE THE PAGE IS INTERACTIVE IS SEARCHED — AND SURVIVES ANY REVEAL (the race
 * e2e/ci/marketplace.spec.ts documents). While the category skeleton drew its own header, the box a visitor typed
 * into on a slow phone was the SKELETON's, and React's reveal replaced it with an empty one: Enter then searched
 * nothing. H1b moved the header above the boundary; UX3 FAST-8 (202dcd461) then removed the /c/* route loading
 * boundary altogether. ⛔ ITS RETURN IS REFUSED AT SOURCE LEVEL, NOT HERE: crawler-visible-html-contract.test.ts and
 * district-status-contract.test.ts are that guard — keep them. This test is the visitor's flow in both worlds (a
 * React that renamed `$RC` while a boundary came back would read as the no-boundary case below; the contract tests
 * still catch the boundary):
 *   · an init script HOLDS React's `$RC` (the inline "complete boundary" call, which runs during parsing, before
 *     DOMContentLoaded — without the hold a boundary that already finished leaves no `B:n` to count), and every JS
 *     chunk is held too (a slow phone before hydration), so Enter is the form's native GET;
 *   · with a pending boundary: the text is typed, the reveal released, and the box must still hold it;
 *   · with none (FAST-8): the text typed before hydration is searched all the same.
 */
test('text typed into the category search box before hydration is searched, and survives any reveal', async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>
    const queue: unknown[][] = []
    let real: ((...a: unknown[]) => unknown) | undefined
    let open = false
    w.__enoHeldReveals = queue
    w.__enoReleaseReveals = () => {
      open = true
      if (!real) return false
      for (const a of queue.splice(0)) real(...a)
      return true
    }
    Object.defineProperty(window, '$RC', {
      configurable: true,
      get: () => (...a: unknown[]) => (open ? real?.(...a) : void queue.push(a)),
      set: (f: (...a: unknown[]) => unknown) => { real = f },
    })
  })
  let release!: () => void
  const chunks = new Promise<void>((resolve) => { release = resolve })
  await page.route(/\/_next\/static\/chunks\/.+\.js(\?|$)/, async (route) => { await chunks; await route.continue().catch(() => {}) })
  try {
    // ⚠️ /c/electronics, NOT /c/vehicles: /c/vehicles 308'd to the motorbike-rental hub from 2026-10-03 to 10-17, and
    // holds a handful of rows since — electronics is the shelf with stock.
    await page.goto(CATEGORY, { waitUntil: 'domcontentloaded' })
    // One `$RC("B:n","S:n")` per pending boundary, so count the boundaries' placeholders (held, so none has completed).
    const pending = await page.locator(PLACEHOLDER).count()
    expect(await page.evaluate(() => (window as unknown as { __enoHeldReveals: unknown[] }).__enoHeldReveals.length), 'every pending boundary\'s $RC is held').toBe(pending)
    const box = page.getByRole('search').getByRole('combobox', { name: 'Search' }).filter({ visible: true }).first()
    await box.fill('laptop')
    if (pending > 0) {
      expect(await page.evaluate(() => (window as unknown as { __enoReleaseReveals: () => boolean }).__enoReleaseReveals()), "React's $RC was captured, so the release runs it").toBe(true)
      await page.waitForFunction((sel) => !document.querySelector(sel), `${OUTLINED}, ${PLACEHOLDER}`)
    }
    await expect(box, 'no reveal may replace the box the text was typed into').toHaveValue('laptop')
    await box.press('Enter')
    await expect(page).toHaveURL(/\/\?(?=.*\bcategory=electronics\b)(?=.*\bq=laptop\b)/)
  } finally {
    release()
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  }
})

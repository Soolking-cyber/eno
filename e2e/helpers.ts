import AxeBuilder from '@axe-core/playwright'
import { test as base, expect, type Locator, type Page } from '@playwright/test'

// ── Shared E2E fixtures + utilities ─────────────────────────────────────────────────
// Keep selectors semantic (role/text/placeholder) so specs read like user intent and
// survive markup churn.

// A custom `test` that pre-seeds the privacy-preserving cookie-consent choice
// ('essential' = functional only, personalization OFF, no ad pixels) BEFORE any navigation.
// Without this, the first-visit consent modal (z-[200] backdrop) intercepts every click. We
// deliberately choose the privacy-preserving option rather than clicking "Allow".
export const test = base.extend({
  page: async ({ page }, use) => {
    await page.addInitScript(() => {
      try {
        localStorage.setItem('eno-cookie-consent', 'essential')
        // A v2 refusal given NOW: a v1 'essential' alone reopens the card since the 2026-11-30 re-ask (src/lib/adsense.ts adsReaskDue).
        localStorage.setItem('eno-consent-v2', `v2.000.${Math.floor(Date.now() / 1000)}.e2e-seed-0001`)
      } catch { /* private mode */ }
    })
    // ⛔ CLOUDFLARE'S INJECTED BOT PROBE STALLS HYDRATION — IN PLAYWRIGHT'S CHROMIUM ONLY (measured 2026-10-06).
    // The edge appends a script to every eno HTML page that loads /cdn-cgi/challenge-platform/…/jsd/main.js in a
    // same-origin iframe, so it runs on the PAGE's main thread. It reads window.speechSynthesis, and in Playwright's
    // bundled Chromium that makes its next synchronous browser call block: 1.4–2 s idle, 5–23 s under parallel
    // workers. React cannot hydrate under that task, so every client control — and every ssr:false chunk, like the
    // FacetBar — waits (the bar appeared at ~10 s; at 1.4 s without the stall). Installed Chrome runs the same script
    // in ~50 ms and WebKit is unaffected (bar at 1.9–3.1 s either way): a test-browser artefact, not a user-facing
    // delay — and a large share of the guest suite's "page.goto timeout" flakes against production.
    // Hiding the one API (eno never uses it; init scripts run in every frame, so the probe's iframe too) cut the probe
    // to ~46 ms while it still runs. NOT page.route(): routing turns off Chromium's HTTP cache for every test.
    await page.addInitScript(() => {
      try { Object.defineProperty(window, 'speechSynthesis', { get: () => undefined, configurable: true }) } catch { /* locked */ }
    })
    await use(page)
  },
})
export { expect }

// Run an axe-core accessibility scan and fail on any serious/critical WCAG 2 A/AA violation.
// (Minor/moderate are tracked, not blocking.) Logs offenders so a failure is actionable.
// KNOWN, BASELINED a11y debt — excluded so this gate catches NEW regressions rather than
// failing day-one on a pre-existing structural issue. Tracked, not hidden (see TESTING.md):
//   - 'nested-interactive': ListingCard's root is <div role="button"> with the heart / map /
//     carousel buttons nested inside it. Fixing it is a card-architecture change (card-as-link
//     pattern) — a dedicated follow-up, not part of the test-harness work.
const A11Y_BASELINE_RULES = ['nested-interactive']

/**
 * ⚠️ AXE 4.14 RUNS `label-content-name-mismatch` (WCAG 2.5.3, added to the scan 2026-12-20) AND COMPARES WORDS. The price sort tab
 * shows "Price low → high" and is named "Price: low to high" on purpose (explorer-toolbar.tsx: a screen reader would otherwise say
 * "right arrow"). axe drops the arrow, so [price, low, high] is not a run of [price, low, to, high] and the tab fails. A node of that
 * rule passes here only when its visible text, with "→" read as "to", IS a run of its name's words; any other mismatch still fails.
 */
async function withoutArrowNames<V extends { id: string; nodes: { target: unknown[] }[] }>(page: Page, violations: V[]): Promise<V[]> {
  const out: V[] = []
  for (const v of violations) {
    if (v.id !== 'label-content-name-mismatch') { out.push(v); continue }
    const nodes: V['nodes'] = []
    for (const n of v.nodes) {
      const selector = n.target.length === 1 && typeof n.target[0] === 'string' ? n.target[0] : null
      const arrowOnly = selector !== null && await page.evaluate((sel) => {
        const el = document.querySelector<HTMLElement>(sel)
        if (!el) return false
        const words = (s: string) => s.normalize('NFKD').toLowerCase().replace(/→/g, ' to ').replace(/[^\p{L}\p{N}]+/gu, ' ').trim().split(/\s+/).filter(Boolean)
        const shown = words(el.innerText)
        const name = words(el.getAttribute('aria-label') ?? '')
        if (!shown.length || !el.innerText.includes('→')) return false
        for (let i = 0; i + shown.length <= name.length; i++) if (shown.every((w, j) => name[i + j] === w)) return true
        return false
      }, selector)
      if (!arrowOnly) nodes.push(n)
    }
    if (nodes.length) out.push({ ...v, nodes })
  }
  return out
}

export async function expectNoA11yViolations(page: Page, context = 'page') {
  // Let async-loaded content settle first — maps and image skeletons render as low-contrast
  // `animate-pulse` placeholders that briefly fail contrast, so scanning too early flakes. We
  // wait for full load + the loading skeletons to clear (bounded), so axe snapshots REAL
  // content, not transient placeholders.
  await page.waitForLoadState('load').catch(() => {})
  await page.locator('.animate-pulse').first().waitFor({ state: 'detached', timeout: 6000 }).catch(() => {})
  // ⚠️ Base UI composites render EVERY tab tabindex=-1 on the server and pick the roving tab stop only on mount, so a
  // scan of the pre-hydration DOM flags `scrollable-region-focusable` on the sort tablist (measured 2026-10-06 on
  // /c/electronics at phone size: all -1 at load, "Relevance" 0 once mounted, violation gone). Wait for the mount —
  // best effort and bounded, so a tablist that NEVER gets a tab stop still reaches axe and fails (mutation-checked).
  // The pre-hydration gap itself is tracked debt in TESTING.md ("pre-hydration tab stops"), not hidden.
  await page.waitForFunction(
    () => [...document.querySelectorAll('[role="tablist"]')].every((t) => !t.querySelector('[role="tab"]') || t.querySelector('[role="tab"][tabindex="0"]')),
    null, { timeout: 8_000 },
  ).catch(() => {})
  // ⚠️ A FADE-IN SCANNED MID-WAY READS AS LOW CONTRAST (2026-12-20, axe 4.14 + Chromium 1260): text whose computed colour is
  // rgb(94,94,94) was reported as #868686 under an ancestor still at ~75 % opacity, and not on a rerun. Wait (bounded) for every
  // FINITE animation or transition to end; an infinite one (a spinner) never does and is left alone.
  await page.waitForFunction(
    () => document.getAnimations().every((a) => a.playState !== 'running' || a.effect?.getComputedTiming().iterations === Infinity),
    null, { timeout: 5_000 },
  ).catch(() => {})
  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
    .disableRules(A11Y_BASELINE_RULES)
    .analyze()
  const blocking = (await withoutArrowNames(page, results.violations)).filter((v) => v.impact === 'serious' || v.impact === 'critical')
  if (blocking.length) {
    console.log(`a11y violations on ${context}:\n` + blocking.map((v) => `  • [${v.impact}] ${v.id} — ${v.help} (${v.nodes.length} node(s))`).join('\n'))
  }
  expect(blocking, `serious/critical a11y violations on ${context}`).toEqual([])
}

/**
 * Wait until React has hydrated the element `target` resolves to (2026-11-08). A server-rendered control is visible and
 * focusable before its handlers attach, and a tap in that gap is lost: on eno.vn the phone sort pill took focus and
 * opened nothing, so its picker tests failed one run in several. Its markup is identical before and after hydration, so
 * the signal is React's own: a hydrated host element carries a `__reactProps$…` key. Use it before the FIRST tap on a
 * page that was just loaded; a control that never hydrates fails here, at the timeout, with this message.
 * ⚠️ WHAT IT PROVES, AND WHAT IT HIDES (review r-e2e). It says React has attached the element's props, not that every
 * mount effect has run; measured enough for these controls (60 of 60 runs of the sort and filter specs on eno.vn). And
 * the gap it waits out is a real one for a visitor on a slow phone: a tap on server HTML before hydration does nothing.
 * That is tracked product debt (TESTING.md, "pre-hydration taps", beside "pre-hydration tab stops"), not test noise.
 */
export async function waitForHydrated(target: Locator, timeout = 15_000) {
  await expect
    .poll(() => target.first().evaluate((el) => Object.keys(el).some((k) => k.startsWith('__reactProps$'))), { message: 'the control never hydrated', timeout })
    .toBe(true)
}

// Belt-and-suspenders: if any overlay/consent banner still slips through, dismiss it so it
// can't intercept clicks. Best-effort, never fails the test.
export async function dismissOverlays(page: Page) {
  // "Reject" is the consent card's refusal since 2026-11-29 (named "Reject all"; "No thanks — decline all" before).
  for (const name of [/^(decline|reject|no thanks|necessary only|essential only|got it)/i]) {
    const btn = page.getByRole('button', { name }).first()
    if (await btn.isVisible().catch(() => false)) { await btn.click().catch(() => {}) }
  }
}

/**
 * Which edition the target is EXPECTED to be — `marketplace` (eno.vn) or `services` (eno.forum).
 * ⛔ ON AN EDITION'S OWN DOMAIN THE ANSWER IS THE DOMAIN, NEVER THE BUNDLE (commit-gate review): a services
 * bundle misrouted onto eno.vn would answer /itinerary 200 and be re-labelled "services", and every spec
 * built on this would then hold eno.vn to eno.forum's expectations and pass. The configured base is the
 * one fact the deployment cannot author (home.spec.ts makes the same argument for its edition check).
 * A preview or staging host has no identity of its own, so there the BUNDLE is asked: `/itinerary` exists
 * only in the services bundle — home.spec.ts's discriminator (a reserved handle, so the status alone is
 * the signal). Anything but 200/404 there is a broken target, not an edition, and fails loudly.
 */
export async function expectedEdition(page: Page, baseURL: string | undefined): Promise<'marketplace' | 'services'> {
  if (!baseURL) throw new Error('no baseURL — the edition expectation cannot be trusted without one')
  const host = new URL(baseURL).hostname.replace(/^www\./, '')
  if (host === 'eno.vn') return 'marketplace'
  if (host === 'eno.forum') return 'services'
  // ⚠️ NO REDIRECTS HERE (unlike home.spec's probe on a real domain): a preview has no www→apex hop to
  // allow, and a marketplace preview whose /itinerary 308'd to eno.forum would otherwise land on a 200
  // and be re-labelled "services" (commit-gate review). A 3xx is reported as the broken target it is.
  const r = await page.request.get(`/itinerary?e2e=${Date.now()}`, { failOnStatusCode: false, maxRedirects: 0 })
  if (r.status() === 200) return 'services'
  if (r.status() === 404) return 'marketplace'
  throw new Error(`/itinerary answered ${r.status()} — cannot tell which edition this target serves`)
}

/**
 * ⛔ THE `/vi` PILOT (src/lib/lang-pinned.ts, switched on 2026-10-02, commit 1a6ac8926): on the
 * MARKETPLACE the plain `/` is English for everyone, whatever the `lang` cookie or Accept-Language says,
 * and `/vi` is its Vietnamese twin. eno.forum never pilots: its `/` negotiates and its `/vi` 404s.
 * The phase-1 families (2026-11-19, `VI_TWIN_FAMILIES`: `/vi/c/…`, `/vi/help…`, `/vi/schools…`) ship with it:
 * their `/vi…` is Vietnamese for everyone while their plain URL keeps negotiating; app pages under `/vi` 404.
 * ⚠️ THE EXPECTATION COMES FROM THE EDITION, NEVER FROM PROBING `/vi` — a marketplace whose `/vi` broke
 * would otherwise read as "pilot off" and pass. Withdrawing the pilot (VI_PREFIX_PATHS emptied, rollback
 * V-R) must update this line, and these specs will say so by failing.
 */
export const viPilotOn = (edition: 'marketplace' | 'services') => edition === 'marketplace'

/**
 * A page that NEGOTIATES its language on both editions (cookie, then Accept-Language — src/proxy.ts):
 * not piloted, not a pinned guide. The commit that switched the pilot on moved the deploy probe's
 * negotiation checks here for the same reason.
 */
export const ADAPTIVE_PAGE = '/privacy'

/** The `lang` of the SERVER's HTML — what the first response rendered, before any client swap or reload. */
export const serverHtmlLang = (html: string) => html.match(/<html[^>]*\slang="([^"]*)"/)?.[1] ?? null

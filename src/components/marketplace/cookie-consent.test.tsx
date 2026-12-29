// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { LanguageProvider } from '@/context/language-context'
import { CookieConsent, screenBusy } from './cookie-consent'
import { consentAnswered, hasAdConsent, hasAnalyticsConsent, personalizationAllowed, readConsent, setConsent } from '@/lib/consent'
import { CONSENT_COPY_VERSION } from '@/lib/consent-value'
import { consentClearance, setConsentClearance } from '@/lib/consent-clearance'
import { __resetPageAsksForTests, mayAsk, sessionAsk } from '@/lib/page-asks'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

// The route, which the /signin deferral reads twice: `usePathname()` for client navigations and
// `window.location.pathname` inside the timer. Tests move both together through `goTo`.
const nav = vi.hoisted(() => ({ pathname: '/' }))
vi.mock('next/navigation', async (orig) => ({ ...(await orig<typeof import('next/navigation')>()), usePathname: () => nav.pathname }))

// ── Consent v2 on the slim bottom bar ───────────────────────────────────────────────────────────
// v2 (owner decision 2026-09-23): three purposes — personalization, analytics, advertising — each its
// own switch, ALL OFF until chosen, refusing exactly as easy as accepting, every choice recorded.
// The bar (owner, 2026-09-25): one question, Accept / Decline / Settings of equal weight, Settings
// expands the same bar into the switches. v1 pre-ticked "Personalized", coupled the toggles, and
// stored one nested level.

// A fresh in-memory localStorage per test: the runtime's global one is not a full Storage here.
function clearConsent() {
  const m = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => (m.has(k) ? m.get(k)! : null),
    setItem: (k: string, v: string) => { m.set(k, String(v)) },
    removeItem: (k: string) => { m.delete(k) },
    clear: () => m.clear(),
    key: (i: number) => [...m.keys()][i] ?? null,
    get length() { return m.size },
  })
  document.cookie.split(';').forEach((c) => { document.cookie = `${c.split('=')[0].trim()}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/` })
}

let beacons: string[] = []

const ui = () => <LanguageProvider><CookieConsent /></LanguageProvider>
const mount = () => render(ui())
const goTo = (path: string) => { nav.pathname = path; window.history.replaceState(null, '', path) }
const advance = (ms: number) => act(async () => { vi.advanceTimersByTime(ms) })
/** The first-visit bar, shown and past its arming window. (Two steps: the window starts from the
 *  render that shows the bar, which lands when the first `act` flushes.) */
async function openFirstVisitBar() {
  mount()
  await advance(4_000)
  await advance(400)
}
/** …then Settings, and past the window that re-arms on the view change. */
async function openFirstVisitSettings() {
  await openFirstVisitBar()
  fireEvent.click(screen.getByRole('button', { name: /^Customize/ }))
  await advance(400)
}

const sw = (name: RegExp) => screen.getByRole('switch', { name })
const btn = (name: RegExp) => screen.getByRole('button', { name })
const checked = (el: HTMLElement) => el.getAttribute('aria-checked') === 'true'
const bar = () => screen.queryByRole('dialog', { name: /^Cookie consent/ })
const tokens = (el: Element) => (el.getAttribute('class') ?? '').split(/\s+/)
/** What is granted right now, as [personalization, analytics, advertising]. */
const granted = () => [personalizationAllowed(), hasAnalyticsConsent(), hasAdConsent()]
const ALL = [true, true, true]
const NONE = [false, false, false]
const META = { surface: 'banner', action: 'save', locale: 'en' } as const

beforeEach(() => {
  vi.useFakeTimers()
  clearConsent()
  beacons = []
  Object.defineProperty(navigator, 'sendBeacon', { configurable: true, value: (url: string) => { beacons.push(url); return true } })
  delete (window as unknown as { Capacitor?: unknown }).Capacitor
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  document.documentElement.classList.remove('kb-open')
  document.querySelectorAll('.overlay-scrim').forEach((n) => n.remove())
  goTo('/')
})

describe('CookieConsent — the app’s in-app browser sheet (?app_sheet=1)', () => {
  // The sheet (Custom Tab / SFSafariViewController) shares the BROWSER's storage on Android: an answer
  // saved there would become the visitor's ordinary-browser consent, so the bar never shows in it.
  it('⛔ never shows the bar — neither the first-visit prompt nor the footer re-open — and stores nothing', async () => {
    vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', 'app-signin-tidy') // the gate that opens the sheet
    window.history.replaceState(null, '', '/terms?app_sheet=1')
    try {
      mount()
      await advance(10_000)
      expect(bar()).toBeNull()
      await act(async () => { window.dispatchEvent(new Event('eno:open-consent')) })
      await advance(1_000)
      expect(screen.queryByRole('dialog')).toBeNull()
      expect(consentAnswered()).toBe(false)
    } finally {
      vi.unstubAllEnvs()
      window.history.replaceState(null, '', '/')
      sessionStorage.clear()
    }
  })

  it('with app-signin-tidy OFF the marker is dormant: the bar appears as usual', async () => {
    window.history.replaceState(null, '', '/terms?app_sheet=1')
    try {
      mount()
      await advance(4_000)
      expect(bar()).not.toBeNull()
    } finally {
      window.history.replaceState(null, '', '/')
      sessionStorage.clear()
    }
  })
})

describe('CookieConsent — the question', () => {
  it('appears 4s after mount, not before', async () => {
    mount()
    await advance(3_999)
    expect(bar()).toBeNull()
    await advance(1)
    expect(bar()).not.toBeNull()
  })

  it('Accept grants all three purposes, is recorded, and closes', async () => {
    await openFirstVisitBar()
    fireEvent.click(btn(/^Accept/))
    expect(granted()).toEqual(ALL)
    expect(beacons).toEqual(['/api/consent'])
    await advance(500)
    expect(bar()).toBeNull()
  })

  it('Decline is an ANSWER that grants nothing, and is recorded', async () => {
    await openFirstVisitBar()
    fireEvent.click(btn(/^Reject/))
    expect(consentAnswered()).toBe(true)
    expect(granted()).toEqual(NONE)
    expect(beacons).toEqual(['/api/consent'])
  })

  it('Settings stores nothing — it opens the switches in the same bar, all OFF', async () => {
    await openFirstVisitSettings()
    expect(consentAnswered()).toBe(false)
    expect(screen.getByRole('dialog', { name: 'Your choices' })).not.toBeNull()
    for (const n of [/^Personalization$/, /^Analytics$/, /^Advertising$/]) expect(checked(sw(n))).toBe(false)
  })

  it('⛔ the Customize view keeps the sensitive-data notice in full — the one place in the card it is said since 2026-11-29d', async () => {
    await openFirstVisitSettings()
    expect(screen.getByRole('dialog').textContent).toMatch(/sensitive personal data under Vietnamese law/)
  })

  it('names every purpose and vendor, and never promises "keep you signed in"', async () => {
    await openFirstVisitBar()
    const text = bar()!.textContent ?? ''
    expect(text).toContain('Google Analytics')
    expect(text).toContain('Microsoft Clarity')
    expect(text).toContain('Meta')
    expect(text).toContain('TikTok')
    // ⚠️ The sensitive-data sentence left this layer on the owner's word (2026-11-29d); the Customize view keeps it.
    expect(text).not.toMatch(/sensitive personal data/)
    expect(text).not.toMatch(/keep you signed in/i)
  })

  it('asks (a request, not a notice) and says "suggest", never "rank" — /legal/ranking promises results are not reordered by personal data', async () => {
    await openFirstVisitBar()
    expect(bar()!.textContent).toMatch(/Allow cookies for listing suggestions.*\?/)
    expect(bar()!.textContent).not.toMatch(/\brank|reorder/i)
  })

  it('⛔ the Town card (2026-11-29): no visible headline, and the dialog’s name is "Cookie consent"', async () => {
    await openFirstVisitBar()
    expect(bar()!.textContent).not.toContain('Help us improve eno')
    expect(bar()!.getAttribute('aria-labelledby')).toBeTruthy()
    const title = document.getElementById(bar()!.getAttribute('aria-labelledby')!)!
    expect(title.textContent).toBe('Cookie consent')
    expect(title.className).toContain('sr-only')
    // …and it says the choice is not final — the withdrawal path is named in the first layer (both review seats
    // refused a bare "Change anytime" on 2026-10-03).
    expect(bar()!.textContent).toMatch(/and personalised ads and ad measurement \(Google, Meta, TikTok\)\? Change anytime in Cookie settings\./)
    // Each use is a PURPOSE first, then its vendor — never the brand alone.
    expect(bar()!.textContent).toMatch(/analytics \(Google Analytics, Microsoft Clarity, eno\)/)
  })

  it('the card follows the page’s theme, as Town’s does (owner, 2026-11-29: "white in light dark in dark") — no `dark` scope of its own', async () => {
    await openFirstVisitBar()
    // The page here is light (no `dark` on <html>), so a `dark` class anywhere from the card up would be the card's own.
    expect(bar()!.closest('.dark')).toBeNull()
    expect(bar()!.className).toContain('bg-popover')
  })

  it('⛔ the bar\'s clearance follows the bar: it grows when Customize expands it, clears at 0 (hidden), and clears on an answer', async () => {
    let height = 180
    const h = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockImplementation(() => height)
    // A ResizeObserver jsdom lacks: each instance keeps its callback, and a disconnected one stops firing.
    const observers: Array<{ cb: () => void; live: boolean }> = []
    vi.stubGlobal('ResizeObserver', class {
      o: { cb: () => void; live: boolean }
      constructor(cb: () => void) { this.o = { cb, live: true }; observers.push(this.o) }
      observe() {}
      disconnect() { this.o.live = false }
    })
    const resize = () => act(async () => { for (const o of observers) if (o.live) o.cb() })
    try {
      await openFirstVisitBar()
      expect(consentClearance()).toBe(188)
      fireEvent.click(btn(/^Customize/))
      height = 480
      await resize()
      expect(consentClearance()).toBe(488)
      height = 0 // the wrapper went display:none (keyboard up, or an overlay scrim)
      await resize()
      expect(consentClearance()).toBe(0)
      height = 480
      await resize()
      await advance(400)
      fireEvent.click(btn(/^Reject all$/))
      await advance(500)
      expect(bar()).toBeNull()
      expect(consentClearance()).toBe(0)
    } finally {
      h.mockRestore()
      setConsentClearance(0)
    }
  })

  it('⛔ the bar publishes its height (consent-clearance.ts, never a variable on <html>) while it is up, and clears it when it goes', async () => {
    const h = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(180)
    try {
      await openFirstVisitBar()
      expect(consentClearance()).toBe(188) // the bar plus a 0.5rem breath
      fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' })
      await advance(500)
      expect(bar()).toBeNull()
      expect(consentClearance()).toBe(0)
    } finally {
      h.mockRestore()
      setConsentClearance(0)
    }
  })

  it('⛔ each label is unambiguous to a screen reader: the aria-label starts with the visible word, then says the effect', async () => {
    await openFirstVisitBar()
    for (const [visible, name] of [['Customize', 'Customize — pick what to allow'], ['Reject', 'Reject all'], ['Accept', 'Accept all']]) {
      const b = screen.getByRole('button', { name: new RegExp(`^${visible}`) })
      expect(b.textContent).toBe(visible)
      expect(b.getAttribute('aria-label')).toBe(name)
    }
  })

  it('⛔ the three choices sit in the Town card\'s order — Customize, Reject, Accept — after the sentence, and only those three', async () => {
    await openFirstVisitBar()
    const order = [...bar()!.querySelectorAll('button')].map((b) => b.textContent).filter((t) => t && !/^\s*$/.test(t))
    expect(order).toEqual(['Customize', 'Reject', 'Accept'])
  })

  it('⛔ no "No ads" tick any more (owner 2026-12-01: "remove from cookie" — "Remove ads" sits beside every ad instead), and no Google code', async () => {
    await openFirstVisitBar()
    expect(screen.queryByRole('checkbox')).toBeNull()
    expect(bar()!.textContent).not.toMatch(/No ads|Remove ads|preferred source|prefer eno\.vn/i)
    expect(document.head.querySelector('script[src*="news.google.com"]')).toBeNull()
  })

  it('⛔ the ✕ closes WITHOUT answering — nothing stored, nothing recorded, exactly like Escape', async () => {
    await openFirstVisitBar()
    fireEvent.click(btn(/^Close$/))
    expect(consentAnswered()).toBe(false)
    expect(granted()).toEqual(NONE)
    expect(beacons).toEqual([])
    await advance(500)
    expect(bar()).toBeNull()
  })

  it('⛔ "Accept" records allow_all and "Reject" records decline_all, each under the CURRENT copy version', async () => {
    const sent: Blob[] = []
    Object.defineProperty(navigator, 'sendBeacon', { configurable: true, value: (_u: string, b: Blob) => { sent.push(b); return true } })
    await openFirstVisitBar()
    fireEvent.click(btn(/^Accept/))
    cleanup()
    clearConsent()
    await openFirstVisitBar()
    fireEvent.click(btn(/^Reject/))
    const bodies = await Promise.all(sent.map(async (b) => JSON.parse(await b.text())))
    expect(bodies.map((x) => [x.action, x.copy])).toEqual([['allow_all', CONSENT_COPY_VERSION], ['decline_all', CONSENT_COPY_VERSION]])
  })

  it('never auto-opens once a choice is stored', async () => {
    setConsent({ p: false, a: false, d: false }, META)
    mount()
    await advance(10_000)
    expect(bar()).toBeNull()
  })

  it('⛔ a visitor holding a bare v1 "all" is ASKED AGAIN, and nothing is granted meanwhile', async () => {
    localStorage.setItem('eno-cookie-consent', 'all')
    document.cookie = 'eno-consent=all; path=/'
    expect(hasAdConsent()).toBe(false)
    mount()
    await advance(5_000)
    expect(bar()).not.toBeNull()
  })

  // Owner, 2026-11-30: "re-ask everyone and start serving" — every answer given before Google's ads were named on the card,
  // a v1 'essential' included, reopens it ONCE (src/lib/adsense.ts adsReaskDue); an answer given since never does.
  it('a visitor who answered "essential" under v1 is asked once more (the 2026-11-30 re-ask)', async () => {
    localStorage.setItem('eno-cookie-consent', 'essential')
    mount()
    await advance(5_000)
    expect(bar()).not.toBeNull()
  })

  it('a v2 answer given before Google\'s ads were named is asked once more', async () => {
    localStorage.setItem('eno-consent-v2', 'v2.000.1795000000.abcdefgh1234')
    mount()
    await advance(5_000)
    expect(bar()).not.toBeNull()
  })

  it('a v2 answer given since Google\'s ads went live is not', async () => {
    localStorage.setItem('eno-consent-v2', `v2.000.${Math.floor(Date.now() / 1000)}.abcdefgh1234`)
    mount()
    await advance(5_000)
    expect(bar()).toBeNull()
  })

  // The "No ads" tick's one-time reopen (owner 2026-11-30, "1 time reask") ended with the tick (owner 2026-12-01): an answer given
  // after Google's ads were named on the card but before the tick existed stands.
  it('an answer given before the "No ads" tick existed is NOT asked again — the tick has left the card', async () => {
    const ts = 1_796_045_400 - 3_600
    localStorage.setItem('eno-consent-v2', `v2.000.${ts}.abcdefgh1234`)
    localStorage.setItem('eno-consent-copy', `${ts}.2026-11-30`)
    mount()
    await advance(5_000)
    expect(bar()).toBeNull()
  })

  it('fired on /signin it is deferred, not dropped — and shown on the next page', async () => {
    goTo('/signin')
    const r = mount()
    await advance(6_000)
    expect(bar()).toBeNull()
    goTo('/')
    r.rerender(ui())
    await advance(0)
    expect(bar()).not.toBeNull()
  })

  it.each(['/post', '/vi/post'])('⛔ never over the post form (%s): deferred, and a card already up steps aside (owner, 2026-12-22, question 56)', async (path) => {
    goTo(path)
    const r = mount()
    await advance(6_000)
    expect(bar()).toBeNull()
    goTo('/')
    r.rerender(ui())
    await advance(0)
    expect(bar()).not.toBeNull()
    goTo(path)
    r.rerender(ui())
    await advance(500)
    expect(bar()).toBeNull()
    goTo('/')
    r.rerender(ui())
    await advance(0)
    expect(bar()).not.toBeNull()
  })

  it('⛔ already up when the visitor arrives at /signin, it steps aside — and returns on the next page', async () => {
    const r = mount()
    await advance(4_000)
    expect(bar()).not.toBeNull()
    goTo('/signin')
    r.rerender(ui())
    await advance(500)
    expect(bar()).toBeNull()
    goTo('/')
    r.rerender(ui())
    await advance(0)
    expect(bar()).not.toBeNull()
  })
})

describe('CookieConsent — the switches (consent v2)', () => {
  it('⛔ Save with nothing switched on is a REFUSAL, not a yes', async () => {
    await openFirstVisitSettings()
    fireEvent.click(btn(/^Save my choices$/))
    expect(consentAnswered()).toBe(true)
    expect(granted()).toEqual(NONE)
  })

  it.each([
    [/^Personalization$/, [true, false, false]],
    [/^Analytics$/, [false, true, false]],
    [/^Advertising$/, [false, false, true]],
  ] as const)('⛔ each switch maps ONLY to its own purpose (%s)', async (name, expected) => {
    await openFirstVisitSettings()
    fireEvent.click(sw(name))
    // Independent: flipping one never moves another (v1 coupled ads ⇒ personalized).
    expect([sw(/^Personalization$/), sw(/^Analytics$/), sw(/^Advertising$/)].map(checked)).toEqual(expected)
    fireEvent.click(btn(/^Save my choices$/))
    expect(granted()).toEqual(expected)
  })

  it('"Accept all" grants all three; "Reject all" grants none — and both are recorded', async () => {
    await openFirstVisitSettings()
    fireEvent.click(btn(/^Accept all$/))
    expect(granted()).toEqual(ALL)
    expect(beacons).toEqual(['/api/consent'])
    cleanup()
    clearConsent()
    await openFirstVisitSettings()
    fireEvent.click(btn(/^Reject all$/))
    expect(consentAnswered()).toBe(true)
    expect(granted()).toEqual(NONE)
    expect(beacons).toEqual(['/api/consent', '/api/consent'])
  })

  it('⛔ Advertising alone reaches META AND TIKTOK: Google is named only "if Analytics is on too" (GA is never loaded without it)', async () => {
    await openFirstVisitSettings()
    const desc = document.getElementById(sw(/^Advertising$/).getAttribute('aria-describedby')!)!.textContent ?? ''
    expect(desc).toContain('with Meta, and teacher sign-ups with TikTok (and with Google, if Analytics is on too)')
    expect(desc).not.toMatch(/Meta and Google|TikTok and Google/)
  })

  // ⛔ Since 2026-11-30 (owner: "no need to ask just serve everyone") Google's ads show to every website visitor: the switch
  // must say it only PERSONALISES them — never that it "shows" them — and keep naming Google AdSense (ADSENSE_COPY_VERSION
  // counts an answer to a card that names it).
  it('⛔ Advertising says Google ads appear either way and the switch only lets Google personalise them — EN and VI', async () => {
    await openFirstVisitSettings()
    const desc = document.getElementById(sw(/^Advertising$/).getAttribute('aria-describedby')!)!.textContent ?? ''
    expect(desc).toMatch(/^Google ads \(Google AdSense\) show either way; this lets Google personalise them\. /)
    expect(desc).not.toMatch(/Shows Google ads/)
    const src = readFileSync(join(__dirname, 'cookie-consent.tsx'), 'utf8')
    const vi = src.match(/'Google ads \(Google AdSense\) show either way[^']*',\s*'([^']*)'/)?.[1] ?? ''
    expect(vi).toMatch(/^Quảng cáo của Google \(Google AdSense\) luôn hiển thị; mục này cho phép Google cá nhân hóa chúng\. /)
    expect(vi).not.toMatch(/Hiển thị quảng cáo của Google|cá nhân hoá/)
  })

  it('⛔ the Vietnamese says the email is HASHED ("băm"), never "mã hoá" — hashing is not encryption', async () => {
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><CookieConsent /></LanguageProvider>)
    await advance(4_000)
    await advance(400)
    fireEvent.click(screen.getByRole('button', { name: /^Tùy chỉnh/ }))
    await advance(400)
    const desc = document.getElementById(screen.getByRole('switch', { name: /^Quảng cáo$/ }).getAttribute('aria-describedby')!)!.textContent ?? ''
    expect(desc).toContain('được xáo trộn (băm)')
    expect(desc).toContain('nếu Phân tích cũng bật')
    expect(desc).not.toMatch(/mã hoá|mã hóa/)
  })

  it('⛔ the Vietnamese question is a question: "Cho phép eno … không?" — a bare "Cho phép …?" is an order (commit gate, 2026-11-29)', () => {
    // Read from the source, as the fingerprint test does: the web question's tr() pair, English then Vietnamese.
    const src = readFileSync(join(__dirname, 'cookie-consent.tsx'), 'utf8')
    const vi = src.match(/'Allow cookies for listing suggestions[^']*',\s*'([^']*)'/)?.[1] ?? ''
    expect(vi).toMatch(/^Cho phép eno dùng cookie để gợi ý tin đăng, .*và quảng cáo cá nhân hóa và đo lường quảng cáo \(Google, Meta, TikTok\) không\? /)
    expect(vi).toMatch(/không\? Đổi bất cứ lúc nào trong Cài đặt cookie\.$/)
  })

  it('⛔ the purpose descriptions — where each vendor is named — are text-xs body copy, not the bar’s smallest type', async () => {
    await openFirstVisitSettings()
    for (const n of [/^Personalization$/, /^Analytics$/, /^Advertising$/]) {
      const cls = document.getElementById(sw(n).getAttribute('aria-describedby')!)!.className.split(/\s+/)
      expect(cls).toContain('text-xs')
      expect(cls).toContain('text-muted-foreground')
      expect(cls).not.toContain('text-2xs')
      expect(cls).not.toContain('text-ink-4')
    }
  })

  it('the switches view says declining costs nothing, sign-in included, and never says "rank"', async () => {
    await openFirstVisitSettings()
    const text = screen.getByRole('dialog', { name: 'Your choices' }).textContent ?? ''
    expect(text).toMatch(/including sign-in/)
    expect(text).not.toMatch(/\brank|reorder/i)
  })

  it('⛔ "Save my choices", "Reject all" and "Accept all" carry EQUAL weight — identical classes', async () => {
    await openFirstVisitSettings()
    const [s, d, a] = [/^Save my choices$/, /^Reject all$/, /^Accept all$/].map(btn)
    expect(d.className).toBe(a.className)
    expect(s.className).toBe(a.className)
  })
})

describe('CookieConsent — re-open (footer / settings / privacy)', () => {
  it('the footer re-open acts on its first click — a deliberate open is not armed', async () => {
    mount()
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:open-consent')) })
    fireEvent.click(btn(/^Reject all$/))
    expect(consentAnswered()).toBe(true)
    expect(granted()).toEqual(NONE)
  })

  it('pre-fills the switches from the stored answer and saves changes (withdrawal)', async () => {
    setConsent({ p: false, a: true, d: false }, META)
    mount()
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:open-consent')) })
    expect(screen.getByRole('dialog', { name: 'Your choices' })).not.toBeNull()
    expect([sw(/^Personalization$/), sw(/^Analytics$/), sw(/^Advertising$/)].map(checked)).toEqual([false, true, false])
    fireEvent.click(sw(/^Analytics$/)) // withdraw
    fireEvent.click(btn(/^Save my choices$/))
    expect(hasAnalyticsConsent()).toBe(false)
    expect(readConsent()).toMatchObject({ p: false, a: false, d: false, source: 'v2' })
  })

  it('⛔ a deliberate open inside the first-visit delay is NOT overrun by the pending auto-open', async () => {
    mount()
    await advance(1_000)
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:open-consent')) })
    fireEvent.click(sw(/^Analytics$/))
    await advance(5_000) // the 4 s auto-open would have fired here
    expect(checked(sw(/^Analytics$/))).toBe(true)
    fireEvent.click(btn(/^Save my choices$/))
    expect(hasAnalyticsConsent()).toBe(true)
  })
})

describe('CookieConsent — inside the native app', () => {
  // @capacitor/core writes window.Capacitor when it first loads (a tap's haptics import it), so a late load replaced the stand-in
  // below and the app looked like a browser: a CI failure on 2026-12-14, and every run of the second test alone.
  beforeAll(async () => { await import('@capacitor/core') })

  it('⛔ analytics and advertising are shown LOCKED OFF, and "Accept" grants personalization only', async () => {
    ;(window as unknown as { Capacitor: unknown }).Capacitor = { isNativePlatform: () => true }
    await openFirstVisitBar()
    expect(bar()!.textContent).toMatch(/Analytics and advertising are always off in the app/)
    fireEvent.click(btn(/^Accept/))
    // Stored as p only — the record must not claim a grant the app can never act on.
    expect(readConsent()).toMatchObject({ p: true, a: false, d: false })
  })

  it('⛔ the switches render the two locked', async () => {
    ;(window as unknown as { Capacitor: unknown }).Capacitor = { isNativePlatform: () => true }
    await openFirstVisitSettings()
    expect(sw(/^Analytics$/).hasAttribute('data-disabled')).toBe(true)
    expect(sw(/^Advertising$/).hasAttribute('data-disabled')).toBe(true)
    fireEvent.click(btn(/^Accept all$/))
    expect(readConsent()).toMatchObject({ p: true, a: false, d: false })
  })
})

describe('CookieConsent — the bar', () => {
  it('has no photograph (the team photo was the first-visit LCP)', async () => {
    await openFirstVisitBar()
    expect(bar()!.querySelector('img')).toBeNull()
    expect(document.querySelector('img[src*="consent-team"]')).toBeNull()
  })

  it('⛔ no text candidate bigger than a word (speed plan item 7): every visible word is its own aria-hidden inline-block, no loose text between them, one sr-only copy reads it whole', async () => {
    await openFirstVisitBar()
    const copy = [...bar()!.querySelectorAll('.sr-only')].find((e) => /listing suggestions/.test(e.textContent ?? ''))!
    expect(copy.textContent).toMatch(/^Allow cookies .*and personalised ads and ad measurement \(Google, Meta, TikTok\)\? Change anytime in Cookie settings\.$/)
    // Chromium unions every loose text node of a block — even a lone space — into ONE candidate (measured: 13,585 px²
    // with plain spaces between the boxes), so anything visible outside a box brings the bar back as the LCP.
    const walker = document.createTreeWalker(copy.parentElement!, NodeFilter.SHOW_TEXT)
    const loose: string[] = []
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const el = n.parentElement!
      if (!n.textContent || el.closest('.sr-only')) continue
      // Its box (the nearest inline-block) is what Chromium aggregates it into.
      if (!el.closest('.inline-block') || !el.closest('[aria-hidden]')) loose.push(JSON.stringify(n.textContent))
    }
    expect(loose).toEqual([])
    // Every box ends with its space, and the paragraph is one space wider so a line still fits what plain text fits.
    const words = [...copy.parentElement!.querySelectorAll('[aria-hidden] > .inline-block')].map((b) => b.textContent)
    expect(words.length).toBeGreaterThan(20)
    for (const w of words) expect(w).toMatch(/\S\u00A0$/)
    expect(tokens(copy.parentElement!)).toContain('-me-[0.28125em]')
    const link = screen.getByRole('link', { name: 'Privacy Policy' })
    expect(link.getAttribute('href')).toBe('/privacy')
    const boxes = [...link.querySelectorAll('[aria-hidden] > span')]
    expect(boxes.map((b) => b.textContent)).toEqual(['Privacy\u00A0', 'Policy\u00A0'])
    // A text decoration does not reach into an inline-block, so the underline is inside each box — under the word and
    // the space between words, never under the space after the last one.
    expect(boxes.map((b) => b.querySelector('.underline')?.textContent)).toEqual(['Privacy\u00A0', 'Policy'])
  })

  it('⛔ Customize, Reject and Accept carry EQUAL weight — identical classes, only the word differs', async () => {
    await openFirstVisitBar()
    const [a, d, s] = ['Accept', 'Reject', 'Customize'].map((n) => screen.getByRole('button', { name: new RegExp(`^${n}`) }))
    expect(a.getAttribute('class')).toBe(d.getAttribute('class'))
    expect(a.getAttribute('class')).toBe(s.getAttribute('class'))
    // A real 44px target each (tap-44's hit area, which needs `relative`), not a text link beside a filled button: on a phone
    // the button itself is 44px and the three share the row equally (owner, 2026-12-21); from sm 36px, sized to the word.
    expect(tokens(a)).toEqual(expect.arrayContaining(['tap-44', 'relative', 'min-h-11', 'flex-1', 'sm:min-h-9', 'sm:flex-none']))
    // Accept last (under the right thumb). The row may wrap, but only a word too long for a third of it sends a button down.
    expect(tokens(a.parentElement!)).toContain('flex-wrap')
    expect([...a.parentElement!.children].map((b) => b.textContent)).toEqual(['Customize', 'Reject', 'Accept'])
  })

  it('where there is no web tab bar (native tabs) it keeps the Android WebView inset fallback', async () => {
    await openFirstVisitBar()
    expect(tokens(bar()!.parentElement!)).toContain('[html.native-tabs_&]:bottom-[calc(0.5rem+max(env(safe-area-inset-bottom),var(--safe-area-inset-bottom,0px)))]')
  })

  it('docks at the bottom, above the tab bar and the safe area — never centred', async () => {
    await openFirstVisitBar()
    const wrapper = bar()!.parentElement!
    expect(tokens(wrapper)).toEqual(expect.arrayContaining([
      'pointer-events-none', 'fixed', 'items-end',
      // `pc:`, not `lg:`: a touch tablet at ≥64rem has the tab bar now, so the bar must clear it there too.
      'bottom-[calc(5rem+max(env(safe-area-inset-bottom),var(--safe-area-inset-bottom,0px)))]', 'pc:bottom-4',
    ]))
    expect(tokens(wrapper)).not.toContain('items-center')
    expect(tokens(wrapper)).not.toContain('inset-0')
    // …and the bar itself takes every tap in its box, so none reaches the page underneath.
    expect(tokens(bar()!)).toContain('pointer-events-auto')
  })

  it('docked at the top it lifts nothing at the bottom; on a desktop, where it sits at the bottom, it does', async () => {
    const h = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(180)
    const was = window.matchMedia
    try {
      nav.pathname = '/listings/abc'
      for (const [desktop, px] of [[false, 0], [true, 188]] as const) {
        window.matchMedia = ((q: string) => ({ matches: desktop && q.includes('1024'), media: q, onchange: null, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false })) as typeof window.matchMedia
        await openFirstVisitBar()
        expect(consentClearance()).toBe(px)
        cleanup()
      }
    } finally {
      window.matchMedia = was
      h.mockRestore()
      setConsentClearance(0)
    }
  })

  it('on a listing page it docks under the header below lg, off the price and the Chat bar — the same card (owner, 2026-12-14)', async () => {
    for (const [path, top] of [['/listings/abc', true], ['/vi/listings/abc', true], ['/listings/abc/edit', false], ['/c/rentals', false]] as const) {
      nav.pathname = path
      await openFirstVisitBar()
      const t = tokens(bar()!.parentElement!)
      expect(t.includes('items-start'), path).toBe(top)
      expect(t.includes('items-end'), path).toBe(!top)
      if (top) expect(t).toEqual(expect.arrayContaining(['lg:items-end', 'pointer-events-none']))
      expect(tokens(bar()!)).toContain(top ? 'slide-in-from-top-4' : 'slide-in-from-bottom-4')
      expect(['Customize', 'Reject', 'Accept'].every((n) => screen.getByRole('button', { name: new RegExp(`^${n}`) }))).toBe(true)
      cleanup()
    }
  })

  it('⛔ opening a listing on a phone brings a NEW card in at the top, never the same one moved (a layout shift of 0.49); on a desktop the card stays', async () => {
    const was = window.matchMedia
    try {
      for (const desktop of [false, true]) {
        window.matchMedia = ((q: string) => ({ matches: desktop && q.includes('1024'), media: q, onchange: null, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false })) as typeof window.matchMedia
        goTo('/c/rentals')
        const r = mount()
        await advance(4_000)
        await advance(400)
        const before = bar()!
        goTo('/listings/abc')
        r.rerender(ui())
        await advance(0)
        expect(bar(), String(desktop)).not.toBeNull()
        expect(document.querySelectorAll('[role=dialog]').length).toBe(1)
        expect(bar() === before, String(desktop)).toBe(desktop)
        // Mid-decision: the detailed view survives the move back.
        fireEvent.click(screen.getByRole('button', { name: /^Customize/ }))
        await advance(400)
        goTo('/c/rentals')
        r.rerender(ui())
        await advance(0)
        expect(screen.getAllByRole('switch').length).toBeGreaterThan(0)
        cleanup()
      }
    } finally {
      window.matchMedia = was
    }
  })

  it('⛔ on a phone the card is part of the tab bar, and on a computer one slim strip (owner, 2026-12-21, hub question 51)', async () => {
    const nav = document.createElement('nav')
    nav.className = 'mobile-nav'
    document.body.append(nav)
    try {
      for (const [path, joined] of [['/', true], ['/c/electronics', true], ['/listings/abc', false]] as const) {
        goTo(path)
        await openFirstVisitBar()
        const card = bar()!
        // Joined: stands on the tab bar edge to edge, rounded only at its top, and tells the tab bar to hold still (globals.css).
        expect(card.hasAttribute('data-consent-joined'), path).toBe(joined)
        expect(tokens(card.parentElement!).includes('mobile:bottom-[calc(3.5rem+var(--tabbar-inset))]'), path).toBe(joined)
        if (joined) expect(tokens(card)).toEqual(expect.arrayContaining(['mobile:max-w-none', 'mobile:rounded-b-none', 'mobile:border-x-0', 'mobile:border-b-0']))
        // From `pc` the question is one row: the sentence, then the three choices.
        expect(tokens(card)).toEqual(expect.arrayContaining(['pc:flex-row', 'pc:items-center', 'pc:max-w-[75rem]']))
        cleanup()
      }
    } finally {
      nav.remove()
    }
  })

  it('⚠️ not joined where the tab bar is not drawn (teacher form, in-app sheet, native tabs, post flow, sign-in): the floating card', async () => {
    for (const style of ['display: none', 'visibility: hidden', null] as const) {
      const nav = style === null ? null : Object.assign(document.createElement('nav'), { className: 'mobile-nav' })
      if (nav) { nav.setAttribute('style', style!); document.body.append(nav) }
      try {
        goTo('/')
        await openFirstVisitBar()
        expect(bar()!.hasAttribute('data-consent-joined'), String(style)).toBe(false)
        expect(tokens(bar()!.parentElement!)).not.toContain('mobile:bottom-[calc(3.5rem+var(--tabbar-inset))]')
        cleanup()
      } finally {
        nav?.remove()
      }
    }
  })

  it('⚠️ the join is re-read after a page change: open and joined on /, it lets go on a page that takes the tab bar away', async () => {
    const nav = Object.assign(document.createElement('nav'), { className: 'mobile-nav' })
    document.body.append(nav)
    try {
      goTo('/')
      const r = mount()
      await advance(4_000)
      await advance(400)
      expect(bar()!.hasAttribute('data-consent-joined')).toBe(true)
      // The next page (the import page under /post) hides the bar in the same commit that changes the path.
      nav.setAttribute('style', 'display: none')
      goTo('/post/facebook')
      r.rerender(ui())
      await advance(0)
      expect(bar()!.hasAttribute('data-consent-joined')).toBe(false)
    } finally {
      nav.remove()
    }
  })

  it('⚠️ …and watched while it is up: the bar going on the SAME page (a late form, the phone search) lets the card go too', async () => {
    const nav = Object.assign(document.createElement('nav'), { className: 'mobile-nav' })
    document.body.append(nav)
    try {
      goTo('/')
      await openFirstVisitBar()
      expect(bar()!.hasAttribute('data-consent-joined')).toBe(true)
      await act(async () => { nav.setAttribute('style', 'visibility: hidden') })
      expect(bar()!.hasAttribute('data-consent-joined')).toBe(false)
      await act(async () => { nav.removeAttribute('style') })
      expect(bar()!.hasAttribute('data-consent-joined')).toBe(true)
    } finally {
      nav.remove()
    }
  })

  it('the detailed view stays a card on a computer (the one-row strip is the question only)', async () => {
    goTo('/')
    await openFirstVisitSettings()
    const card = btn(/^Accept all$/).closest('[role="dialog"]') as HTMLElement
    expect(card).toBeTruthy()
    expect(tokens(card)).not.toContain('pc:flex-row')
  })

  it('⛔ a tap already in flight when the bar appears records nothing (400ms arming)', async () => {
    mount()
    await advance(4_000) // the bar has just appeared
    fireEvent.click(btn(/^Accept/))
    expect(consentAnswered()).toBe(false)
    expect(bar()).not.toBeNull()
    await advance(400)
    fireEvent.click(btn(/^Accept/))
    expect(granted()).toEqual(ALL)
  })

  it('⛔ a tap on the page does not dismiss it — it stays until it is answered', async () => {
    // Part of the page BEFORE the bar renders: Base UI deliberately ignores presses on elements
    // injected after its popup (third-party overlays), which would make this test pass vacuously.
    const page = document.createElement('button')
    document.body.appendChild(page)
    await openFirstVisitBar()
    fireEvent.pointerDown(page, { pointerType: 'mouse', button: 0 })
    fireEvent.mouseDown(page, { button: 0 })
    fireEvent.pointerUp(page, { pointerType: 'mouse', button: 0 })
    fireEvent.mouseUp(page, { button: 0 })
    fireEvent.click(page, { button: 0 })
    await advance(500)
    expect(bar()).not.toBeNull()
    expect(consentAnswered()).toBe(false)
    page.remove()
  })

  it('Escape still closes it without storing anything', async () => {
    await openFirstVisitBar()
    fireEvent.keyDown(document.body, { key: 'Escape' })
    await advance(500)
    expect(bar()).toBeNull()
    expect(consentAnswered()).toBe(false)
  })

  it('⛔ a double tap on Settings cannot land its second half on a choice', async () => {
    await openFirstVisitBar()
    fireEvent.click(btn(/^Customize/))
    fireEvent.click(btn(/^Accept all$/))
    expect(consentAnswered()).toBe(false)
    await advance(400)
    fireEvent.click(btn(/^Save my choices$/))
    expect(consentAnswered()).toBe(true)
    expect(granted()).toEqual(NONE)
  })

  it('Settings moves focus into the bar (the pressed button unmounts with the ask view)', async () => {
    await openFirstVisitBar()
    const settings = btn(/^Customize/)
    settings.focus()
    fireEvent.click(settings)
    expect(document.activeElement).toBe(screen.getByRole('dialog', { name: 'Your choices' }))
  })

  it('the auto-prompt takes no focus from the page', async () => {
    mount()
    const input = document.createElement('input')
    document.body.appendChild(input)
    input.focus()
    await advance(5_000)
    expect(bar()).not.toBeNull()
    expect(document.activeElement).toBe(input)
    input.remove()
  })

  it('⛔ waits while a scrimmed overlay is open, instead of covering its bottom actions', async () => {
    mount()
    const scrim = document.createElement('div')
    scrim.className = 'overlay-scrim'
    document.body.appendChild(scrim)
    await advance(6_000)
    expect(bar()).toBeNull()
    scrim.remove()
    await advance(250)
    expect(bar()).not.toBeNull()
  })

  it('⛔ steps aside when an overlay opens while it is up, and comes back re-armed when it closes', async () => {
    await openFirstVisitBar()
    const scrim = document.createElement('div')
    scrim.className = 'overlay-scrim'
    document.body.appendChild(scrim)
    await advance(250)
    await advance(500)
    expect(bar()).toBeNull()
    scrim.remove()
    await advance(250)
    expect(bar()).not.toBeNull()
    // Back under a finger that just closed the overlay: the first 400ms record nothing.
    fireEvent.click(btn(/^Accept/))
    expect(consentAnswered()).toBe(false)
    await advance(400)
    fireEvent.click(btn(/^Accept/))
    expect(granted()).toEqual(ALL)
  })

  it('is display:none the instant a scrim or the keyboard appears, before the state catches up', async () => {
    await openFirstVisitBar()
    expect(tokens(bar()!.parentElement!)).toEqual(expect.arrayContaining(['[html.kb-open_&]:hidden', '[body:has(.overlay-scrim:not([hidden],[data-closed]))_&]:hidden']))
  })

  it('⛔ a CLOSED scrim never hides it: Base UI keeps a used Select\'s scrim mounted, hidden and data-closed', async () => {
    // The bare `body:has(.overlay-scrim)` matched that closed scrim and kept the footer-opened card display:none
    // (measured 2026-12-13): nobody could change or withdraw a consent from the footer.
    await openFirstVisitBar()
    const t = tokens(bar()!.parentElement!)
    expect(t).not.toContain('[body:has(.overlay-scrim)_&]:hidden')
    expect(t.filter((x) => x.includes('overlay-scrim')).every((x) => x.includes(':not([hidden],[data-closed])'))).toBe(true)
  })

  it('⛔ screenBusy() (shared with the sign-up prompt) counts only an OPEN scrim: hidden, data-closed or both is not busy', () => {
    const s = document.createElement('div')
    s.className = 'overlay-scrim'
    document.body.appendChild(s)
    try {
      expect(screenBusy()).toBe(true)
      s.setAttribute('hidden', '')
      expect(screenBusy()).toBe(false)
      s.setAttribute('data-closed', '')
      expect(screenBusy()).toBe(false)
      s.removeAttribute('hidden')
      expect(screenBusy()).toBe(false)
    } finally { s.remove() }
  })

  it('⛔ the automatic prompt waits behind an OPEN scrim, never behind a CLOSED one (a used picker keeps its scrim mounted)', async () => {
    // Measured on eno.vn 2026-12-13: the header's currency picker used and closed in the first 4 s left
    // `.overlay-scrim[hidden][data-closed]` in the page, and the card never showed on that page load.
    mount()
    const closed = document.createElement('div')
    closed.className = 'overlay-scrim'
    closed.setAttribute('hidden', '')
    closed.setAttribute('data-closed', '')
    document.body.appendChild(closed)
    try {
      await advance(6_000)
      expect(bar()).not.toBeNull()
    } finally { closed.remove() }
  })

  it('the automatic prompt still waits while a scrim is open, and comes when it closes (stays mounted, data-closed)', async () => {
    mount()
    const scrim = document.createElement('div')
    scrim.className = 'overlay-scrim'
    document.body.appendChild(scrim)
    try {
      await advance(6_000)
      expect(bar()).toBeNull()
      scrim.setAttribute('data-closed', '')
      await advance(250)
      expect(bar()).not.toBeNull()
    } finally { scrim.remove() }
  })

  it('⛔ waits while the keyboard is up', async () => {
    mount()
    document.documentElement.classList.add('kb-open')
    await advance(6_000)
    expect(bar()).toBeNull()
    document.documentElement.classList.remove('kb-open')
    await advance(250)
    expect(bar()).not.toBeNull()
  })

  it('leaving /signin with an overlay still open hands the deferral to the wait, not to the bar', async () => {
    goTo('/signin')
    const r = mount()
    await advance(6_000)
    const scrim = document.createElement('div')
    scrim.className = 'overlay-scrim'
    document.body.appendChild(scrim)
    goTo('/')
    r.rerender(ui())
    await advance(1_000)
    expect(bar()).toBeNull()
    scrim.remove()
    await advance(250)
    expect(bar()).not.toBeNull()
  })

  it('a choice made while it waits (another tab, the footer) ends the wait for good', async () => {
    mount()
    document.documentElement.classList.add('kb-open')
    await advance(6_000)
    setConsent({ p: false, a: false, d: false }, META)
    document.documentElement.classList.remove('kb-open')
    await advance(1_000)
    expect(bar()).toBeNull()
  })

  it('a deliberate open while it waits supersedes the wait — closing it does not bring the auto-prompt back', async () => {
    mount()
    document.documentElement.classList.add('kb-open')
    await advance(6_000)
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:open-consent')) })
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' })
    await advance(500)
    expect(screen.queryByRole('dialog')).toBeNull()
    document.documentElement.classList.remove('kb-open')
    await advance(1_000)
    expect(screen.queryByRole('dialog')).toBeNull()
  })
})

/**
 * ⛔ ONE INTERRUPTION PER VISIT (owner, 2026-10-18: "one per visit, no floaters" — src/lib/page-asks.ts). The bar is the
 * law's, so it is never the one held back: it only RECORDS that it appeared, and in that session the install card and
 * the "Join eno" prompt stand down. The footer's "Cookie settings" is the reader's own request and records nothing.
 */
describe('CookieConsent — the visit\'s one interruption', () => {
  beforeEach(() => { __resetPageAsksForTests() })

  it('the bar that appears on its own takes the session — the install card then may not; "Join eno" still may (owner, 2026-10-22)', async () => {
    mount()
    await advance(3_000)
    expect(sessionAsk()).toBeNull()
    expect(mayAsk('install', '/')).toBe(true)
    await advance(1_000)
    expect(bar()).not.toBeNull()
    expect(sessionAsk()).toBe('consent')
    expect(mayAsk('install', '/')).toBe(false)
    expect(mayAsk('install', '/c/phones')).toBe(false) // not on the next page either: the whole session
    // The join prompt is not held back by the bar (its own clock waits for the bar's answer — signup-prompt.tsx).
    expect(mayAsk('join', '/c/phones')).toBe(true)
  })

  it('the footer\'s "Cookie settings" is a request, not an interruption: the session stays free', async () => {
    setConsent({ p: false, a: false, d: false }, META)
    mount()
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:open-consent')) })
    expect(screen.getByRole('dialog')).toBeTruthy()
    expect(sessionAsk()).toBeNull()
    expect(mayAsk('join', '/')).toBe(true)
  })
})

/**
 * ⛔ THE RECORDED COPY VERSION MUST CHANGE WHEN THE WORDS DO. Every consent record carries
 * CONSENT_COPY_VERSION so it can say which notice a "yes" was given to; a copy edit under an unchanged
 * version makes every later record claim the OLD words. This fingerprints every tr() pair in the card
 * (English AND Vietnamese) and pins it to the version.
 * When this fails: bump CONSENT_COPY_VERSION in src/lib/consent-value.ts (and note why there), then
 * add the new version with the hash this test prints. Never just update the hash under the old version.
 */
const COPY_FINGERPRINTS: Record<string, string> = {
  '2026-09-24': '2a8cc32679e60f73',
  '2026-10-01': '70c54c3ebf2cb94c',
  '2026-10-01b': 'a2d0ceff8ab7b8ca',
  '2026-10-01c': '428474a228f1b272',
  '2026-10-03': 'a671c046917e1412',
  '2026-10-12': '68cef635b4884427',
  '2026-11-25': '05be68168009b5f8',
  '2026-11-29': '735968ff1aec5ade',
  '2026-11-29b': 'a6198b8e92ad24cc',
  '2026-11-29c': '57889b0010d4c251',
  '2026-11-29d': '8b1c561f13fd3c2a',
  '2026-11-29e': '920269bd6901c650',
  '2026-11-30': '79d1af1a7d2980b1',
  '2026-11-30b': 'b2f8def061411561',
  '2026-12-01': '79d1af1a7d2980b1', // the 2026-11-30 words again: the tick was the only change
  '2026-12-13': '9b9431ce2ac50e04',
}

describe('CookieConsent — the copy version is held to the words', () => {
  it('⛔ the card’s copy matches the fingerprint recorded for CONSENT_COPY_VERSION', () => {
    const src = readFileSync(join(__dirname, 'cookie-consent.tsx'), 'utf8')
    const pairs = [...src.matchAll(/\btr\(\s*'((?:[^'\\]|\\.)*)'\s*,\s*'((?:[^'\\]|\\.)*)'\s*,?\s*\)/g)].map((m) => [m[1], m[2]])
    expect(pairs.length).toBeGreaterThan(15) // the extractor is really reading the card
    // ⛔ …AND IT READS ALL OF IT. Copy written any other way — `<Tr>`, a template literal, a double-quoted
    // or three-argument tr() — would change the notice without moving the hash, so every tr( outside a
    // comment must be one the extractor matched, and the card must not use <Tr> at all.
    const code = src.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
    expect(code.match(/\btr\(/g)?.length, 'a tr() call the fingerprint cannot read').toBe(pairs.length)
    expect(code).not.toMatch(/<Tr\b/)
    const hash = createHash('sha256').update(JSON.stringify(pairs)).digest('hex').slice(0, 16)
    expect({ version: CONSENT_COPY_VERSION, hash }).toEqual({ version: CONSENT_COPY_VERSION, hash: COPY_FINGERPRINTS[CONSENT_COPY_VERSION] })
  })
})

describe('CookieConsent — no "No ads" in the detailed view either (owner 2026-12-01)', () => {
  it('the detailed view is the three purposes and their buttons only', async () => {
    await openFirstVisitSettings()
    expect(screen.queryByRole('checkbox')).toBeNull()
    expect(screen.queryByText(/No ads/)).toBeNull()
  })
})

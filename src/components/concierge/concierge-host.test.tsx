// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ THE HOST IS THE ONE PLACE THE APPS' "YES" IS ENFORCED (owner, 2026-10-29: the guide in the apps; commit review round 5).
 * In an app built for the guide the window is open only while the person's answer to the voice guide's notice is "yes":
 * checked at every open — the ✨'s event, an open carried from the messenger — and on every change after (withdrawn,
 * the page hidden). The website keeps its tap-to-start.
 */
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', 'app-ai-notice')
const ME = 'p-me'
const nav = vi.hoisted(() => ({ path: '/', push: (() => {}) as (href: string) => void }))
const auth = vi.hoisted(() => ({
  user: { id: 'p-me' } as { id: string } | null,
  loading: false,
  identityLoaded: true,
  accountType: 'individual' as string | null,
  openSignIn: (() => {}) as (ctx?: { onDismiss?: () => void; note?: string }) => void,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => auth }))
const router = vi.hoisted(() => ({ push: (href: string) => nav.push(href) }))
vi.mock('next/navigation', () => ({ usePathname: () => nav.path, useRouter: () => router }))

const { LanguageProvider } = await import('@/context/language-context')
const { ConciergeHost } = await import('./concierge-host')
const { askForHelp, openConcierge, resetConciergeKnown, setConciergeAvailable } = await import('@/lib/concierge/client')
const { buildOf, guideAgain, watchWriting, writingDone } = await import('@/lib/concierge/stale-page')
const { forgetAiConsentMemory, registerAiConsentAsker, setAiConsentAccount, writeAiConsent } = await import('@/lib/ai-consent')

const BROWSER = 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36'
const VOICE_APP = `${BROWSER} EnoNativeApp/1 EnoVoice/1`
const windowOpen = () => !!document.querySelector('iframe[data-concierge-window]')

let store: Map<string, string>
beforeEach(() => {
  store = new Map()
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => (store.has(k) ? store.get(k)! : null),
    setItem: (k: string, v: string) => { store.set(k, String(v)) },
    removeItem: (k: string) => { store.delete(k) },
    clear: () => store.clear(),
    key: () => null,
    length: 0,
  })
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({ open: true }) })))
  forgetAiConsentMemory()
  nav.path = '/'
  nav.push = () => {}
  Object.assign(auth, { user: { id: ME }, loading: false, identityLoaded: true, accountType: 'individual', openSignIn: () => {} })
  window.history.pushState({}, '', '/')
})
afterEach(() => {
  cleanup()
  registerAiConsentAsker(null)
  setAiConsentAccount(null)
  setConciergeAvailable(false)
  vi.restoreAllMocks()
})
const ua = (s: string) => vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(s)
const mount = () => render(<LanguageProvider><ConciergeHost /></LanguageProvider>)

it('tracks a pinched and panned viewport only on the open guide', async () => {
  ua(BROWSER)
  const view = Object.assign(new EventTarget(), {
    width: 180, height: 320, offsetLeft: 35, offsetTop: 90, scale: 2,
  })
  vi.stubGlobal('visualViewport', view)
  try {
    const page = mount()
    await act(async () => { openConcierge() })
    const popup = document.querySelector<HTMLElement>('[data-concierge-popup]')!
    const value = (key: string) => popup.style.getPropertyValue(`--zoom-${key}`)
    expect(popup.hasAttribute('data-zoomed')).toBe(true)
    expect([value('width'), value('height')]).toEqual(['180px', '320px'])
    expect(value('right')).toBe(`${window.innerWidth - 215}px`)
    expect(value('bottom')).toBe(`${window.innerHeight - 410}px`)
    view.offsetLeft = 67
    view.offsetTop = 121
    view.dispatchEvent(new Event('scroll'))
    expect(value('right')).toBe(`${window.innerWidth - 247}px`)
    expect(value('bottom')).toBe(`${window.innerHeight - 441}px`)
    view.scale = 1
    view.dispatchEvent(new Event('resize'))
    expect(popup.hasAttribute('data-zoomed')).toBe(false)
    expect(['width', 'height', 'right', 'bottom'].map(value)).toEqual(['', '', '', ''])
    expect(windowOpen()).toBe(true)
    page.unmount()
    view.scale = 2
    view.dispatchEvent(new Event('resize'))
    view.dispatchEvent(new Event('scroll'))
    expect(popup.hasAttribute('data-zoomed')).toBe(false)
  } finally {
    vi.unstubAllGlobals()
  }
})

describe('in an app built for the guide', () => {
  it('no "yes" on this device: an open asked for any way but the notice never opens the window', async () => {
    ua(VOICE_APP)
    mount()
    await act(async () => { openConcierge() })
    expect(windowOpen()).toBe(false)
  })

  it('with the "yes": it opens — and closes the moment the answer is taken back', async () => {
    ua(VOICE_APP)
    writeAiConsent('voice_guide', ME, 'on')
    mount()
    await act(async () => { openConcierge() })
    expect(windowOpen()).toBe(true)
    await act(async () => { writeAiConsent('voice_guide', ME, 'off') })
    expect(windowOpen()).toBe(false)
  })

  it('the page going hidden (the app to the background) closes it', async () => {
    ua(VOICE_APP)
    writeAiConsent('voice_guide', ME, 'on')
    mount()
    await act(async () => { openConcierge() })
    expect(windowOpen()).toBe(true)
    const hidden = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(windowOpen()).toBe(false)
    hidden.mockRestore()
  })

  it('an open carried from the messenger, the answer taken back on the way: the window stays shut', async () => {
    ua(VOICE_APP)
    writeAiConsent('voice_guide', ME, 'on')
    setConciergeAvailable(true)
    nav.path = '/messages'
    window.history.pushState({}, '', '/messages')
    registerAiConsentAsker(async () => 'on') // the notice host, mounted in the app (AiConsentHost), which also mirrors the account
    setAiConsentAccount(ME)
    const view = mount()
    const go = { push: vi.fn((to: string) => { nav.path = new URL(to, 'https://eno.vn').pathname; window.history.pushState({}, '', to) }) }
    await act(async () => { await askForHelp(go, 'en') })
    expect(go.push).toHaveBeenCalledWith('/')
    await act(async () => { writeAiConsent('voice_guide', ME, 'off') })
    await act(async () => { view.rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>) })
    expect(windowOpen()).toBe(false)
  })
})

describe('⛔ build 4 / vc4-5 — an app binary without EnoVoice (asked by the app session, 2026-10-29)', () => {
  it('the host decides "unavailable" without asking the server, and every ✨ — the search-bar guide icon, the header, the inbox — opens the text chat', async () => {
    ua(`${BROWSER} EnoNativeApp/1`)
    mount()
    await act(async () => { await new Promise((r) => setTimeout(r, 1_600)) })
    expect(fetch).not.toHaveBeenCalled()
    const go = { push: vi.fn() }
    await act(async () => { await askForHelp(go, 'en') })
    expect(go.push).toHaveBeenCalledWith('/messages/ai')
    expect(windowOpen()).toBe(false)
    // …and an open asked for directly never opens it either.
    await act(async () => { openConcierge() })
    expect(windowOpen()).toBe(false)
  })
})

describe('the website — no notice, as before', () => {
  it('a browser: the ✨ opens the window with no "yes" asked or stored', async () => {
    ua(BROWSER)
    mount()
    await act(async () => { openConcierge() })
    expect(windowOpen()).toBe(true)
  })

  it('the window\'s edge lights while she talks — only on its OWN frame\'s word, and goes out with the window', async () => {
    ua(BROWSER)
    mount()
    await act(async () => { openConcierge() })
    const popup = () => document.querySelector('[data-concierge-popup]')
    const frameWin = (document.querySelector('iframe[data-concierge-window]') as HTMLIFrameElement).contentWindow
    const say = (on: unknown, source: unknown = frameWin, origin = window.location.origin) =>
      act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { type: 'eno-concierge:speaking', on }, origin, source: source as Window })) })
    expect(popup()?.hasAttribute('data-speaking')).toBe(false)
    await say(true, window)
    expect(popup()?.hasAttribute('data-speaking')).toBe(false)
    await say(true, frameWin, 'https://evil.example')
    expect(popup()?.hasAttribute('data-speaking')).toBe(false)
    await say(true)
    expect(popup()?.hasAttribute('data-speaking')).toBe(true)
    await say('yes')
    expect(popup()?.hasAttribute('data-speaking')).toBe(false)
    await say(true)
    await act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { type: 'eno-concierge:close' }, origin: window.location.origin, source: frameWin })) })
    expect(popup()).toBeNull()
    await act(async () => { openConcierge() })
    expect(popup()?.hasAttribute('data-speaking')).toBe(false)
  })
})

describe('`?guide=1`: the link that opens the guide', () => {
  const LINK = '/?guide=1&utm_source=fbgroups&utm_campaign=gp5'
  const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 0)) })
  beforeEach(() => { window.history.pushState({}, '', LINK) })

  it('signed in: the window opens, the link leaves the address, the campaign tags stay', async () => {
    mount()
    await settle()
    expect(windowOpen()).toBe(true)
    expect(window.location.search).toBe('?utm_source=fbgroups&utm_campaign=gp5')
  })

  it('⛔ the address is cleaned WITHOUT Next\'s __NA mark, so its router takes it too; the rest of the state stays', async () => {
    // With the mark, app-router.js skips the sync and the next router.refresh() wrote the link back (measured 2026-11-02).
    window.history.replaceState({ __NA: true, explorerMark: 'kept' }, '', LINK)
    const spy = vi.spyOn(window.history, 'replaceState')
    mount()
    await settle()
    const write = spy.mock.calls.find(([, , url]) => typeof url === 'string' && !url.includes('guide='))
    expect(write?.[0]).toEqual({ explorerMark: 'kept' })
  })

  it('no link: nothing opens by itself', async () => {
    window.history.pushState({}, '', '/?utm_source=fbgroups')
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
  })

  it('signed out: the sign-in asks once and the link stays, because the sign-in returns to this address', async () => {
    auth.user = null
    const openSignIn = vi.fn()
    auth.openSignIn = openSignIn
    const { rerender } = mount()
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(1)
    expect(window.location.search).toContain('guide=1')
    expect(windowOpen()).toBe(false)
  })

  it('signed out, popup closed: the link is answered, a later sign-in opens nothing', async () => {
    auth.user = null
    auth.openSignIn = (ctx) => ctx?.onDismiss?.()
    mount()
    await settle()
    expect(window.location.search).toBe('?utm_source=fbgroups&utm_campaign=gp5')
    auth.user = { id: ME }
    cleanup()
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
  })

  it('a new account with no type yet: waits and keeps the link for /onboard to bring back', async () => {
    auth.accountType = null
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(window.location.search).toContain('guide=1')
  })

  it('identity not loaded yet: waits too', async () => {
    auth.identityLoaded = false
    auth.accountType = null
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(window.location.search).toContain('guide=1')
  })

  it('auth still loading: no sign-in is asked of someone who may already be signed in', async () => {
    auth.user = null
    auth.loading = true
    const openSignIn = vi.fn()
    auth.openSignIn = openSignIn
    mount()
    await settle()
    expect(openSignIn).not.toHaveBeenCalled()
  })

  it('only on the explorer', async () => {
    nav.path = '/listings/x'
    window.history.pushState({}, '', '/listings/x?guide=1')
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(window.location.search).toBe('?guide=1')
  })

  it('an account the guide is closed to: a link is not a tap, so the explorer stays, never a move to the text chat', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({ open: false }) })))
    const push = vi.fn()
    nav.push = push
    mount()
    await settle()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(push).not.toHaveBeenCalled()
    expect(window.location.search).toContain('guide=1')
  })

  it('a slow answer: the link waits and holds nothing, a tap meanwhile still works, and the late answer opens the window', async () => {
    let answer: (v: unknown) => void = () => {}
    vi.stubGlobal('fetch', vi.fn(() => new Promise((r) => { answer = r })))
    const push = vi.fn()
    nav.push = push
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(window.location.search).toContain('guide=1')
    // The lock is free: the tap's own 2 s wait starts now, and the answer lands inside it.
    const tap = askForHelp({ push }, 'en')
    await settle()
    await act(async () => { answer({ ok: true, json: () => Promise.resolve({ open: true }) }) })
    await act(async () => { await tap })
    await settle()
    expect(windowOpen()).toBe(true)
    expect(window.location.search).toBe('?utm_source=fbgroups&utm_campaign=gp5')
    expect(push).not.toHaveBeenCalled()
  })

  it('⛔ a tap while it is not known who is here waits: the account that turns out to be signed in gets its window, never the text chat', async () => {
    window.history.replaceState({}, '', '/')
    resetConciergeKnown()
    Object.assign(auth, { user: null, loading: true })
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({ open: true }) })))
    const push = vi.fn()
    const { rerender } = mount()
    const tap = askForHelp({ push }, 'en')
    await settle()
    expect(push).not.toHaveBeenCalled()
    Object.assign(auth, { user: { id: ME }, loading: false })
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await act(async () => { await tap })
    await settle()
    expect(push).not.toHaveBeenCalled()
    expect(windowOpen()).toBe(true)
  })

  it('signed in, then out again on the same host: a later link still asks, the guard does not stick', async () => {
    auth.user = null
    const openSignIn = vi.fn()
    auth.openSignIn = openSignIn
    const { rerender } = mount()
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(1)
    auth.user = { id: ME }
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    auth.user = null
    window.history.pushState({}, '', LINK)
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(2)
  })

  it('signing in inside the popup, on the same page (the emailed code): the guide opens with no new document', async () => {
    auth.user = null
    const openSignIn = vi.fn()
    auth.openSignIn = openSignIn
    const { rerender } = mount()
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(1)
    auth.user = { id: ME }
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    expect(windowOpen()).toBe(true)
    expect(window.location.search).toBe('?utm_source=fbgroups&utm_campaign=gp5')
  })

  it('the way back from /onboard: the same host, a new path, and the guide opens', async () => {
    nav.path = '/onboard'
    window.history.pushState({}, '', '/onboard?next=%2F%3Fguide%3D1')
    const { rerender } = mount()
    await settle()
    expect(windowOpen()).toBe(false)
    nav.path = '/'
    window.history.pushState({}, '', LINK)
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    expect(windowOpen()).toBe(true)
  })

  it('popup closed, then the link again without a new document: the sign-in asks again, it does not sit dead', async () => {
    auth.user = null
    let dismiss: (() => void) | undefined
    const openSignIn = vi.fn((ctx?: { onDismiss?: () => void }) => { dismiss = ctx?.onDismiss })
    auth.openSignIn = openSignIn
    const { rerender } = mount()
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(1)
    await act(async () => { dismiss?.() })
    nav.path = '/listings/x'
    window.history.pushState({}, '', '/listings/x')
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    nav.path = '/'
    window.history.pushState({}, '', LINK)
    rerender(<LanguageProvider><ConciergeHost /></LanguageProvider>)
    await settle()
    expect(openSignIn).toHaveBeenCalledTimes(2)
  })

  it('in an app: the link is ignored and dropped', async () => {
    ua(VOICE_APP)
    writeAiConsent('voice_guide', ME, 'on')
    mount()
    await settle()
    expect(windowOpen()).toBe(false)
    expect(window.location.search).not.toContain('guide=')
  })
})

describe('a page from before the last deploy (stale-page.ts)', () => {
  const page = (id: string) => { const d = document.implementation.createHTMLDocument(''); const s = d.createElement('script'); s.textContent = `self.__next_f.push([1,"0:{\\"P\\":null,\\"b\\":\\"${id}\\"}\\n"])`; d.body.append(s); return d }
  const NEW = '9fz3AFDObsPRamJ1Gsvn_', OLD = 'k2z3AFDObsPRamJ1Gsv-x'
  const load = async (id: string) => {
    const f = document.querySelector('iframe[data-concierge-window]') as HTMLIFrameElement
    Object.defineProperty(f, 'contentDocument', { value: page(id), configurable: true })
    await act(async () => { f.dispatchEvent(new Event('load')) })
  }
  let mine: HTMLScriptElement
  beforeEach(() => { window.sessionStorage.clear(); mine = document.importNode(page(OLD).scripts[0]!, true); mine.type = 'text/plain'; document.body.append(mine) })
  afterEach(() => mine.remove())

  it('reads the build; one it cannot read is nobody’s fault', () => {
    expect(buildOf(page(NEW))).toBe(NEW)
    const reload = vi.spyOn(guideAgain, 'reload').mockImplementation(() => {})
    for (const [a, b] of [[page(NEW), page(NEW)], [page(NEW), null], [document.implementation.createHTMLDocument(''), page(NEW)]] as const) expect(guideAgain.check(a, b)).toBe(false)
    expect(reload).not.toHaveBeenCalled()
  })
  it('the window on an old page loads the page again, once for each build; on a current one it does not', async () => {
    ua(BROWSER)
    const reload = vi.spyOn(guideAgain, 'reload').mockImplementation(() => {})
    mount(); setConciergeAvailable(true)
    await act(async () => { openConcierge() })
    await load(OLD)
    expect(reload).not.toHaveBeenCalled()
    await load(NEW)
    await load(NEW)
    expect(reload).toHaveBeenCalledTimes(1)
    await load('zzz3AFDObsPRamJ1Gsvn_')
    expect(reload).toHaveBeenCalledTimes(2)
  })
  it('⛔ never over something the person wrote or picked; a search, or a field that came filled, is not that', () => {
    const reload = vi.spyOn(guideAgain, 'reload').mockImplementation(() => {})
    const box = document.createElement('div')
    box.innerHTML = '<form role="search"><input id="q"></form><input id="t" value="came filled"><select id="s"><option>a</option></select>'
    document.body.append(box)
    const stop = watchWriting(document), fire = (id: string, type: string) => document.getElementById(id)!.dispatchEvent(new Event(type, { bubbles: true }))
    fire('q', 'input')
    expect(guideAgain.check(page(OLD), page(NEW), '/')).toBe(true)
    window.sessionStorage.clear(); reload.mockClear()
    for (const [id, type] of [['t', 'input'], ['s', 'change']] as const) {
      fire(id, type)
      expect(guideAgain.check(page(OLD), page(NEW), '/')).toBe(false)
      writingDone()
    }
    expect(guideAgain.check(page(OLD), page(NEW), '/vi/dashboard/account')).toBe(false)
    const started = page(NEW); started.documentElement.setAttribute('data-guide-started', '')
    expect(guideAgain.check(page(OLD), started, '/')).toBe(false)
    expect(reload).not.toHaveBeenCalled()
    stop(); box.remove()
  })
  it('a move that loads a new document in the middle of a talk brings the guide back; a soft one leaves nothing behind', () => {
    guideAgain.moving()
    expect(guideAgain.take()).toBe(true)
    vi.useFakeTimers()
    guideAgain.moving(); vi.advanceTimersByTime(9_000)
    expect(guideAgain.take()).toBe(false)
    vi.useRealTimers()
  })
  it('the page loaded for the guide opens it by itself', async () => {
    ua(BROWSER)
    vi.spyOn(guideAgain, 'reload').mockImplementation(() => {})
    expect(guideAgain.check(page(OLD), page(NEW))).toBe(true)
    mount()
    await act(async () => { await Promise.resolve() })
    await vi.waitFor(() => expect(windowOpen()).toBe(true))
    expect(guideAgain.take()).toBe(false)
  })
})

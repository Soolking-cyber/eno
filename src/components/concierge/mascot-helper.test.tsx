// @vitest-environment jsdom
import { readFileSync } from 'node:fs'
import { act, cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const at = vi.hoisted(() => ({ path: '/en', user: null as null | { id: string }, loading: false, lang: 'en', tr: new Set<string>(), openSignIn: vi.fn(), push: vi.fn(), help: vi.fn(async () => {}),
  hear: { calls: 0, cancelled: 0, stopped: 0, on: null as null | { listening: () => void; words: (s: string) => void }, settle: (() => {}) as (h: unknown) => void } }))
vi.mock('next/navigation', () => ({ usePathname: () => at.path, useRouter: () => ({ push: at.push }) }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: at.user, loading: at.loading, openSignIn: at.openSignIn }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: at.lang, tr: (en: string, vi: string) => { at.tr.add(en); return at.lang === 'vi' ? vi : en } }) }))
vi.mock('@/lib/concierge/client', async (original) => ({ ...(await original<typeof import('@/lib/concierge/client')>()), askForHelp: at.help }))
// The microphone and the ears are guest-ears.test.ts's.
vi.mock('@/lib/concierge/guest-ears', () => ({
  hearOnce: (_lang: string, on: { listening: () => void; words: (s: string) => void }) => {
    at.hear.calls++
    at.hear.on = on
    const heard = new Promise((resolve) => { at.hear.settle = resolve })
    return { heard, stop: () => { at.hear.stopped++ }, cancel: () => { at.hear.cancelled++; at.hear.settle(null) } }
  },
}))

// The shared test setup defaults to the services edition; the mascot is eno.vn's.
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { MascotHelper } = await import('./mascot-helper')
await import('./mascot-helper-body') // loaded once here, so the helper's own import() is only a turn of the event loop
const { callMascot, callMascotNow, forgetMascotVisit, mascotSaid, noteSpokenTo, reviveMascot, useMascotRoom, MASCOT_VISIT_KEY } = await import('@/lib/concierge/mascot-visit')
const { setConsentCard, setConsentClearance } = await import('@/lib/consent-clearance')
const { setTabBarGone } = await import('@/lib/tab-bar-gone')
const { heldText, holdField, releaseField } = await import('@/lib/concierge/held-field')
const { SPOKEN_LINES } = await import('@/lib/concierge/mascot-spoken')
const { MASCOT_CLIPS } = await import('@/lib/concierge/mascot-voice')

const played: string[] = []
const bird = () => document.querySelector<HTMLElement>('[data-mascot-helper]')
const said = () => document.querySelector('[data-mascot-status]')?.textContent ?? ''
const words = SPOKEN_LINES.en
const pass = async (ms: number) => { await act(async () => { await vi.advanceTimersByTimeAsync(ms) }) }
/** Open the page and let the bird come in (reduced motion: it simply appears) and start talking. */
const loaded = () => act(async () => { await import('./mascot-helper-body') }) // its chunk has landed
const arrive = async () => { const view = render(<MascotHelper />); await pass(3_050); await loaded(); await pass(250); return view }
const firstLine = async () => { const view = await arrive(); await pass(1_000); return view }
const button = (name: string) => screen.getByRole('button', { name })
const ASK = 'What are you looking for?'
const field = () => document.querySelector<HTMLInputElement>('[data-mascot-field]')

beforeEach(() => {
  vi.useFakeTimers()
  vi.spyOn(performance, 'now').mockReturnValue(0) // the page has just opened
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('reduced-motion'), addEventListener() {}, removeEventListener() {} }))
  vi.stubGlobal('Audio', class {
    onended: (() => void) | null = null
    src = ''
    play = async () => { played.push(this.src) }
    pause = () => {}
  })
  Object.assign(at, { path: '/en', user: null, loading: false, lang: 'en' })
  played.length = 0
  Object.assign(at.hear, { calls: 0, cancelled: 0, stopped: 0, on: null })
  sessionStorage.clear()
  forgetMascotVisit()
})
afterEach(() => {
  cleanup()
  releaseField()
  act(() => { setConsentCard(null); setConsentClearance(0) })
  document.body.replaceChildren()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  vi.clearAllMocks()
})

describe('the entrance', () => {
  it.each([false, true])('nothing before 3 s, there before 5 s (hydrating the server\'s page: %s)', async (hydrate) => {
    render(<MascotHelper />, { hydrate })
    await pass(3_000)
    await loaded()
    expect(bird()).toBeNull()
    await pass(1_900)
    expect(bird()).toBeTruthy()
  })
  it('stays through scrolling and client navigations, and does not come in again', async () => {
    const view = await arrive()
    const first = bird()
    window.dispatchEvent(new Event('scroll'))
    at.path = '/en/listings/abc'
    view.rerender(<MascotHelper />)
    await pass(10_000)
    expect(bird()).toBe(first)
    expect(first?.className.split(' ')).not.toContain('hidden')
  })
  it.each(['/en/admin/users', '/en/classroom', '/en/concierge'])('is not on %s', async (path) => {
    at.path = path
    await arrive()
    await pass(5_000)
    expect(bird()).toBeNull()
  })
  it('steps aside under a dialog and comes back', async () => {
    await arrive()
    const dialog = document.createElement('div')
    dialog.dataset.slot = 'dialog-content'
    await act(async () => { document.body.append(dialog) })
    await pass(200)
    expect(bird()?.className.split(' ')).toContain('hidden')
    await act(async () => { dialog.remove() })
    await pass(200)
    expect(bird()?.className.split(' ')).not.toContain('hidden')
  })
  it('⛔ leaves with the phone\'s tab bar and returns with it (owner, 2027-01-01), but not under the cookie card, which holds the bar', async () => {
    await arrive()
    const gone = () => bird()!.className.split(' ').includes('invisible') && bird()!.hasAttribute('inert') && bird()!.style.translate.includes('100%')
    expect(gone()).toBe(false)
    act(() => setTabBarGone(true))
    expect(gone()).toBe(true)
    // Nothing is said while it is away.
    await pass(5_000)
    expect(said()).toBe('')
    act(() => setConsentClearance(200))
    expect(gone()).toBe(false)
    act(() => { setConsentClearance(0); setTabBarGone(false) })
    expect(gone()).toBe(false)
  })
  it('⛔ stays while the visitor is in the middle of what they asked it, and leaves when that is over', async () => {
    await firstLine()
    fireEvent.click(button('Ask eno AI'))
    act(() => setTabBarGone(true))
    expect(field()).toBeTruthy()
    expect(document.querySelector<HTMLElement>('[data-mascot-panel]')!.style.bottom).not.toContain('3.5rem') // the bar is gone: it stands on the screen's edge
    fireEvent.click(button('Close'))
    expect(bird()!.className.split(' ')).toContain('invisible')
    act(() => setTabBarGone(false))
  })
  it('never leaves on a desktop, which has no bar', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('reduced-motion') || q.includes('64rem'), addEventListener() {}, removeEventListener() {} }))
    await arrive()
    act(() => setTabBarGone(true))
    expect(bird()!.className.split(' ')).not.toContain('invisible')
    act(() => setTabBarGone(false))
  })
  it('stands on a bar pinned under it', async () => {
    const barEl = document.createElement('div')
    barEl.setAttribute('data-fab-clear', '')
    barEl.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 90, window.innerWidth, 90)
    document.body.append(barEl)
    await arrive()
    expect(bird()?.style.translate).toContain('86.5px')
    // A listing's contact card counts only where the page pins it.
    const contact = document.createElement('div')
    contact.id = 'contact'
    contact.setAttribute('data-pin-action', '')
    contact.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 130, window.innerWidth, 130)
    await act(async () => { document.body.append(contact) })
    await pass(200)
    expect(bird()?.style.translate).toContain('86.5px')
    contact.style.position = 'fixed'
    await act(async () => { window.dispatchEvent(new Event('resize')) })
    await pass(200)
    expect(bird()?.style.translate).toContain('126.5px')
  })
})

describe('what else floats there', () => {
  it('⛔ stands above the language card and the app-install card, whose own files carry the mark', async () => {
    const card = document.createElement('div')
    card.setAttribute('data-mascot-clear', '')
    card.getBoundingClientRect = () => new DOMRect(12, window.innerHeight - 150, window.innerWidth - 24, 70)
    document.body.append(card)
    await arrive()
    expect(bird()?.style.translate).toContain('146.5px')
    // The support button above the bird goes up with it (back-to-top.tsx): 150 − the floor's 56, over the bird's own 104.
    const room = renderHook(() => useMascotRoom())
    expect(room.result.current).toBe(198)
    // A tablet: the card is centred, short of the bird but over its bubble.
    card.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 160, window.innerWidth - 190, 80)
    await act(async () => { window.dispatchEvent(new Event('resize')) })
    await pass(200)
    expect(bird()?.style.translate).toContain('156.5px')
    await act(async () => { card.remove() })
    await pass(200)
    expect(bird()?.style.translate).not.toContain('156.5px')
    for (const f of ['lang-suggestion-banner', 'install-hint']) {
      expect(readFileSync(`${process.cwd()}/src/components/marketplace/${f}.tsx`, 'utf8')).toMatch(/<div [^>]*data-mascot-clear=""/)
    }
  })
  it('steps aside for the phone\'s Account panel, which only turns modal when it opens; a line is not used up behind it', async () => {
    const panel = document.createElement('div')
    panel.setAttribute('role', 'dialog')
    document.body.append(panel)
    await arrive()
    expect(bird()?.className.split(' ')).not.toContain('hidden')
    await act(async () => { panel.setAttribute('aria-modal', 'true') })
    await pass(200)
    expect(bird()?.className.split(' ')).toContain('hidden')
    await pass(20_000)
    expect(said()).toBe('')
    await act(async () => { panel.removeAttribute('aria-modal') })
    await pass(200)
    await pass(1_000)
    expect(said()).toBe(words.welcome)
  })
})

describe('⛔ the page\'s own controls (use-clear-spot.ts; measured 2027-01-01: the Jobs row\'s "See all" opened the bird)', () => {
  const H = () => window.innerHeight
  /** jsdom lays nothing out: the bird 64 px in the corner, moved by its own translate, and one control at `top`. */
  const stage = async (top: number, scrolled = 0) => {
    const main = document.createElement('main')
    main.innerHTML = '<a href="/x" id="card"></a><button id="see">See all</button>'
    document.body.append(main)
    const at = { top }
    main.querySelector('#see')!.getBoundingClientRect = () => new DOMRect(window.innerWidth - 44, at.top, 32, 32)
    main.querySelector('#card')!.getBoundingClientRect = () => new DOMRect(window.innerWidth - 180, H() - 400, 170, 380)
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(64)
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(64)
    const rect = HTMLElement.prototype.getBoundingClientRect
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.querySelector(':scope > [data-mascot-walk]')) { const rise = Number(/\+ (\d+)px, 100dvh/.exec(bird()!.style.translate)![1]); return new DOMRect(0, H() - Math.min(56 + rise, H() - 144) - 64, window.innerWidth, 64) }
      return rect.call(this)
    })
    Object.defineProperty(window, 'scrollY', { configurable: true, value: scrolled })
    sessionStorage.setItem(MASCOT_VISIT_KEY, JSON.stringify({ closed: false, said: ['welcome', 'sign-in'] })) // nothing left to say: a line holds it
    forgetMascotVisit()
    await arrive()
    await pass(300)
    const move = async (to: number, y: number) => { at.top = to; Object.defineProperty(window, 'scrollY', { configurable: true, value: y }); act(() => { window.dispatchEvent(new Event('scroll')) }); const during = faded(); await pass(300); return during }
    const faded = () => document.querySelector('[data-mascot-walk]')!.className.includes('opacity-0 ')
    const rise = () => Number(/\+ (\d+)px, 100dvh/.exec(bird()!.style.translate)![1])
    return { move, faded, rise }
  }
  afterEach(() => { Object.defineProperty(window, 'scrollY', { configurable: true, value: 0 }) })
  it('at the top of a page it picks a place clear of them, and keeps it; cards are no obstacle', async () => {
    const t = await stage(H() - 110)
    expect(t.faded()).toBe(false)
    const rise = t.rise()
    expect(rise).toBeGreaterThan(40) // its feet over the control's 44 px
    expect(rise).toBeLessThanOrEqual(200)
    await t.move(H() - 110 - 60, 60) // the same control, moved up by the page: under the bird's new place
    expect(t.rise()).toBe(rise)
    expect(t.faded()).toBe(true)
  })
  it('⛔ at the top with no clear place a keyboard still sees what it stands on', async () => {
    const t = await stage(H() - 300)
    for (let y = 40; y < H(); y += 60) { // the whole column
      const b = document.createElement('button')
      b.getBoundingClientRect = () => new DOMRect(window.innerWidth - 44, H() - y, 32, 32)
      document.querySelector('main')!.append(b)
    }
    await t.move(0, 0)
    expect(t.faded()).toBe(true)
    act(() => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' })); button('Ask eno AI').focus() })
    await pass(300)
    expect(t.faded()).toBe(false)
  })
  it('⛔ a short screen, its place clamped: it settles, and never swings between two answers', async () => {
    vi.stubGlobal('innerHeight', 360)
    const t = await stage(H() - 110)
    for (let y = 60; y < 250; y += 60) {
      const b = document.createElement('button')
      b.getBoundingClientRect = () => new DOMRect(window.innerWidth - 44, H() - y, 32, 32)
      document.querySelector('main')!.append(b)
    }
    await t.move(H() - 110, 0)
    const seen = new Set<string>()
    for (let i = 0; i < 12; i++) { await pass(150); seen.add(`${t.rise()} ${t.faded()}`) }
    expect(seen.size).toBe(1)
    expect(t.rise()).toBeLessThanOrEqual(360 - 144 - 56)
  })
  it('⛔ a phone: opened further down, it does not go up when the top is reached (owner, 2027-01-02)', async () => {
    const t = await stage(100, 1_400)
    await t.move(H() - 110, 0)
    expect(t.rise()).toBe(0)
    expect(t.faded()).toBe(true)
  })
  it('⛔ a phone: the place it chose at the top ends when it leaves with the tab bar; it comes back standing on the bar', async () => {
    const t = await stage(H() - 110)
    expect(t.rise()).toBeGreaterThan(40)
    await t.move(H() - 500, 1_200)
    expect(t.rise()).toBeGreaterThan(40) // in sight it does not move
    act(() => setTabBarGone(true))
    act(() => setTabBarGone(false))
    await pass(300)
    expect(t.rise()).toBe(0)
    expect(t.faded()).toBe(false)
    await t.move(H() - 110, 0)
    expect(t.rise()).toBe(0)
  })
  it('a bar still away at the top of a new page is the old page\'s: the bird gets its opening place', async () => {
    const t = await stage(H() - 110)
    act(() => setTabBarGone(true))
    await pass(300)
    act(() => setTabBarGone(false))
    await pass(300)
    expect(t.rise()).toBeGreaterThan(40)
    expect(t.faded()).toBe(false)
  })
  it('a tablet turned to the desktop layout further down a page: the top gives it a clear place again', async () => {
    let wide = false
    const turned = new Set<() => void>()
    vi.stubGlobal('matchMedia', (q: string) => ({ get matches() { return q.includes('reduced-motion') || (wide && q.includes('64rem')) }, addEventListener: (_: string, f: () => void) => { turned.add(f) }, removeEventListener: (_: string, f: () => void) => { turned.delete(f) } }))
    const t = await stage(100, 1_400)
    act(() => { wide = true; turned.forEach((f) => f()) })
    await t.move(H() - 110, 0)
    expect(t.rise()).toBeGreaterThan(40)
    expect(t.faded()).toBe(false)
  })
  it('⛔ a desktop has no bar to leave with: there the top still gives it a clear place', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('reduced-motion') || q.includes('64rem'), addEventListener() {}, removeEventListener() {} }))
    const t = await stage(100, 1_400)
    await t.move(H() - 110, 0)
    expect(t.rise()).toBeGreaterThan(40)
    expect(t.faded()).toBe(false)
  })
  it('nothing under it: it stands on its floor', async () => {
    const t = await stage(100)
    expect(t.rise()).toBe(0)
    expect(t.faded()).toBe(false)
  })
  it('further down, a control that stops under it has the spot, either way the page moves; it is back as soon as the page does', async () => {
    const t = await stage(100)
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(true)
    expect(t.rise()).toBe(0) // it does not hop
    expect(await t.move(H() - 400, 900)).toBe(false)
    expect(t.faded()).toBe(false)
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(true)
    act(() => { button('Ask eno AI').focus() }) // what a closed panel gives back to a finger
    await pass(300)
    expect(t.faded()).toBe(true)
    act(() => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' })); button('Hide helper').focus() })
    await pass(300)
    expect(t.faded()).toBe(false) // a keyboard sees what it stands on
    act(() => { button('Ask eno AI').focus() })
    fireEvent.click(button('Ask eno AI'))
    fireEvent.click(button('Close'))
    act(() => { button('Ask eno AI').focus() })
    await pass(300)
    expect(t.faded()).toBe(false)
  })
  it('its own line goes with it, unspent', async () => {
    const t = await stage(100)
    sessionStorage.clear(); forgetMascotVisit()
    await pass(1_200)
    expect(said()).toBe(words.welcome)
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(true)
    expect(document.querySelector('[data-mascot-bubble]')!.className).toContain('opacity-0')
    await pass(20_000)
    expect(mascotSaid()).toEqual([])
    await t.move(100, 900)
    expect(t.faded()).toBe(false)
    expect(said()).toBe(words.welcome)
  })
  it('⛔ opened from the header while it made way: seen, and its microphone works', async () => {
    const t = await stage(100)
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(true)
    noteSpokenTo()
    act(() => callMascotNow())
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    await pass(500)
    expect(said()).toBe("I'm listening…")
    expect(at.hear.cancelled).toBe(0)
  })
  it('⛔ on a form, asked while it made way: its "later" is seen', async () => {
    at.path = '/en/post'
    const u = await stage(100)
    await u.move(H() - 100, 600)
    expect(u.faded()).toBe(true)
    act(() => callMascot())
    await pass(50)
    expect(said()).toBe("I can help once you're done here.")
    expect(document.querySelector('[data-mascot-bubble]')!.className).not.toContain('opacity-0')
  })
  it('⛔ while it speaks it stays, and its "Stop" with it', async () => {
    const t = await stage(100)
    sessionStorage.clear(); forgetMascotVisit()
    await pass(1_200)
    fireEvent.click(button('Listen'))
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(false)
    fireEvent.click(button('Stop'))
    await pass(300)
    expect(t.faded()).toBe(true)
  })
  it('⛔ the cookie card leaves, with no scroll and no resize: it looks again', async () => {
    const t = await stage(H() - 110)
    for (let y = 40; y < H(); y += 60) {
      const b = document.createElement('button')
      b.className = 'wall'
      b.getBoundingClientRect = () => new DOMRect(window.innerWidth - 44, H() - y, 32, 32)
      document.querySelector('main')!.append(b)
    }
    act(() => setConsentClearance(215))
    await t.move(H() - 110, 0)
    await pass(1_000)
    expect(t.faded()).toBe(true)
    const walls = document.querySelectorAll<HTMLElement>('.wall, #see')
    for (const e of walls) e.getBoundingClientRect = () => new DOMRect(0, 0, 32, 32) // it stands elsewhere now
    await pass(1_000)
    expect(t.faded()).toBe(true) // nobody told it
    act(() => setConsentClearance(0))
    await pass(300)
    expect(t.faded()).toBe(false)
  })
  it('⛔ a card\'s heart is no reason to go', async () => {
    const t = await stage(100)
    const card = document.createElement('div')
    card.dataset.sid = 'shop'
    document.querySelector('main')!.append(card)
    card.append(document.querySelector('#see')!)
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(false)
  })
  it('nor is a row as wide as the page, which is pressed beside it', async () => {
    const t = await stage(100)
    document.querySelector('#see')!.getBoundingClientRect = () => new DOMRect(20, H() - 100, window.innerWidth - 40, 40)
    await t.move(0, 600)
    expect(t.faded()).toBe(false)
  })
  it('never under a finger that is down', async () => {
    const t = await stage(100)
    act(() => { window.dispatchEvent(new Event('pointerdown')) })
    await t.move(H() - 100, 600)
    expect(t.faded()).toBe(false)
    act(() => { window.dispatchEvent(new Event('pointerup')) })
    await pass(300)
    expect(t.faded()).toBe(true)
  })
})

describe('⛔ a page being filled in', () => {
  const later = "I can help once you're done here."
  it.each(['/en/post', '/en/listings/abc/edit', '/en/teachers/join', '/en/teachers/edit', '/en/onboard', '/en/schools/some-school/review'])('%s: no offer, and a tap never leaves it', async (path) => {
    at.path = path
    for (const user of [{ id: 'me' }, null]) {
      at.user = user
      sessionStorage.clear()
      forgetMascotVisit()
      const view = await firstLine()
      expect(said()).toBe(words.welcome)
      fireEvent.click(button('Hide this message'))
      await pass(5_000)
      expect(said()).toBe('')
      fireEvent.click(button('Ask eno AI'))
      expect(said()).toBe(later)
      for (const name of ['Search', 'Sign in or sign up', 'Listen']) expect(screen.queryByRole('button', { name })).toBeNull()
      await pass(9_000)
      expect(said()).toBe('')
      view.unmount()
    }
    expect(at.help).not.toHaveBeenCalled()
    expect(at.openSignIn).not.toHaveBeenCalled()
    expect(played).toEqual([])
  })
  it('an offer made on the page before goes when the form opens, in Vietnamese the line is Vietnamese', async () => {
    at.lang = 'vi'
    at.user = { id: 'me' }
    const view = await firstLine()
    fireEvent.click(button('Ẩn lời nhắn này'))
    await pass(1_000)
    expect(said()).toBe(SPOKEN_LINES.vi.tap)
    at.path = '/vi/post'
    view.rerender(<MascotHelper />)
    await pass(50)
    expect(said()).toBe('')
    fireEvent.click(button('Hỏi eno AI'))
    expect(said()).toBe('Bạn làm xong ở đây rồi mình giúp nhé.')
    at.path = '/vi'
    view.rerender(<MascotHelper />)
    await pass(50)
    expect(said()).toBe('')
  })
})

describe('⛔ asked for by another button, signed out (client.ts askForHelp → callMascot)', () => {
  it('⛔ before its entrance, or hidden: a held field takes the focus in the tap, and the panel takes it over with what was typed', async () => {
    const view = render(<MascotHelper />)
    await pass(100)
    act(() => callMascotNow())
    const held = document.activeElement as HTMLInputElement
    expect(held.tagName).toBe('INPUT')
    held.value = 'sofa'
    await pass(0)
    await loaded()
    await pass(50)
    expect(said()).toBe(ASK)
    expect(document.activeElement).toBe(field())
    expect(field()!.value).toBe('sofa')
    expect(held.isConnected).toBe(false)
    fireEvent.click(button('Hide helper'))
    expect(bird()).toBeNull()
    act(() => callMascotNow())
    await pass(0)
    await loaded()
    await pass(50)
    expect(document.activeElement).toBe(field())
    expect(at.openSignIn).not.toHaveBeenCalled()
    expect(played).toEqual([])
    view.unmount()
  })
  it('⛔ it stands there already: the field has the focus before the tap is over, and gives it back to the button', async () => {
    const view = await firstLine()
    const header = document.createElement('button')
    header.getClientRects = () => [new DOMRect(0, 0, 40, 40)] as unknown as DOMRectList
    document.body.append(header)
    header.focus()
    callMascotNow() // no act, no wait: what a phone asks for
    expect(document.activeElement).toBe(field())
    act(() => { field()!.blur(); callMascotNow() }) // open already
    expect(document.activeElement).toBe(field())
    act(() => { header.focus(); callMascotNow() })
    view.rerender(<MascotHelper />) // React's own work after a tap, which nothing waits for here
    await act(async () => { fireEvent.keyDown(field()!, { key: 'Escape' }) })
    expect(field()).toBeNull()
    expect(document.activeElement).toBe(header)
  })
  it('where it does not stand: the sign-in itself, once it is known that nobody is signed in', async () => {
    at.path = '/en/admin'
    at.loading = true
    const view = render(<MascotHelper />)
    act(() => callMascot())
    await pass(50)
    expect(at.openSignIn).not.toHaveBeenCalled()
    at.loading = false
    view.rerender(<MascotHelper />)
    await pass(50)
    expect(at.openSignIn).toHaveBeenCalledTimes(1)
    view.rerender(<MascotHelper />)
    await pass(50)
    expect(at.openSignIn).toHaveBeenCalledTimes(1)
  })
})

describe('"Search" in its bubble: the bird asks, hears, searches and asks on (mascot-search.tsx)', () => {
  const asked: { url: string; body: Record<string, unknown> }[] = []
  let reply: unknown
  /** Every clip plays to its end at once, or waits for `ends()`. */
  let ends: () => Promise<void>
  const press = async (hold = false) => {
    vi.stubGlobal('fetch', vi.fn(async (url: string, o: { body: string }) => { asked.push({ url, body: JSON.parse(o.body) }); if (reply instanceof Error) throw reply; return Response.json(reply) }))
    let player: { onended: (() => void) | null } | null = null
    ends = async () => { await act(async () => { player?.onended?.() }) }
    vi.stubGlobal('Audio', class { onended: (() => void) | null = null; src = ''; paused = false; ended = false; play = async () => { played.push(this.src); player = { onended: () => this.onended?.() }; if (!hold) queueMicrotask(() => this.onended?.()) }; pause = () => {} })
    asked.length = 0
    noteSpokenTo() // who hears it has been read: its own test is below
    const view = await arrive()
    fireEvent.click(button('Ask eno AI'))
    await pass(0)
    return view
  }
  const bubble = () => document.querySelector<HTMLElement>('[data-mascot-panel]')
  const answers = (h: unknown) => act(async () => { at.hear.settle(h) })
  const speak = async (words: string) => { act(() => at.hear.on!.listening()); await answers({ words }); await pass(0) }
  const clip = (l: keyof NonNullable<(typeof MASCOT_CLIPS)['en']>) => MASCOT_CLIPS.en![l]
  const area = { line: 'ask-area', options: [{ pick: 'district=d1', en: 'District 1', vi: 'Quận 1' }, { pick: 'district=go-vap', en: 'Go Vap', vi: 'Gò Vấp' }] }
  const talk = { href: '/?category=rentals', asked: ['kind'], asking: 'area' }
  const home = { href: '/?category=rentals', said: [{ en: 'Rentals', vi: 'Cho thuê' }], total: 1200, talk, ask: area }
  const done = { ...home, total: 4, ask: null }

  const typed = async (text: string) => { fireEvent.change(field()!, { target: { value: text } }); fireEvent.submit(field()!.form!); await pass(0) }
  it('⛔ ONE TAP: the question and the field, focused, in silence, with the microphone shut and the header\'s search untouched', async () => {
    await press()
    expect(said()).toBe(ASK)
    expect(document.activeElement).toBe(field())
    await pass(60_000)
    expect(said()).toBe(ASK) // the visitor opened it: it does not leave by itself
    expect(played).toEqual([])
    expect(at.hear.calls).toBe(0)
    expect(at.push).not.toHaveBeenCalled()
    for (const name of ['Say it', 'Search', 'Products', 'Rentals', 'Services', 'Close', 'Hide helper']) expect(button(name)).toBeTruthy()
    fireEvent.click(button('Listen'))
    expect(played).toEqual([clip('search')])
  })
  it('⛔ typed and sent: searched in silence, and the next question stands over the results; nothing typed asks for the field', async () => {
    reply = home
    await press()
    fireEvent.submit(field()!.form!)
    expect(asked).toHaveLength(0)
    await typed(' a place to rent ')
    expect(asked).toEqual([{ url: '/api/search/understand', body: { talk: {}, text: 'a place to rent', lang: 'en' } }])
    expect(said()).toBe('1,200 found: Rentals Which area?')
    expect(field()!.value).toBe('')
    fireEvent.click(button('Skip'))
    await pass(0)
    expect(asked.at(-1)!.body).toEqual({ talk, pick: 'any', lang: 'en' })
    expect(played).toEqual([])
    expect(at.hear.calls).toBe(0)
    await pass(500)
    fireEvent.click(button('Done'))
    expect(bubble()).toBeNull()
  })
  it('⛔ the first microphone of the visit waits for the line about who hears it', async () => {
    await press()
    sessionStorage.clear(); forgetMascotVisit()
    fireEvent.click(button('Say it'))
    expect(at.hear.calls).toBe(0)
    expect(said()).toBe("Your voice goes to eno's own server while we talk. It is not recorded.")
    fireEvent.click(button('Say it')) // the second half of a double tap
    expect(at.hear.calls).toBe(0)
    fireEvent.click(button('Start speaking')) // it took the focus: Enter pressed twice
    expect(at.hear.calls).toBe(0)
    await pass(500)
    fireEvent.click(button('Start speaking'))
    expect(at.hear.calls).toBe(1)
    expect(said()).toBe('One moment…')
  })
  it('⛔ what is typed survives a refused microphone, closing and a failed search; typing stops the listening', async () => {
    await press()
    fireEvent.change(field()!, { target: { value: 'studio Thảo' } })
    fireEvent.click(button('Say it'))
    await answers({ why: 'denied' })
    expect(said()).toContain('You can type instead.')
    expect(field()!.value).toBe('studio Thảo')
    fireEvent.click(button('Close'))
    fireEvent.click(button('Ask eno AI'))
    expect(field()!.value).toBe('studio Thảo')
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    fireEvent.change(field()!, { target: { value: 'studio Thảo Điền' } })
    expect(at.hear.cancelled).toBe(1)
    expect(said()).toBe(ASK)
    reply = { href: null, talk: {} }
    fireEvent.submit(field()!.form!)
    await pass(0)
    expect(field()!.value).toBe('studio Thảo Điền')
  })
  it('what is typed while it searches stays; a new sentence after its last words keeps the panel', async () => {
    await press()
    let come: (r: unknown) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((r) => { come = r }))
    await typed('rent')
    fireEvent.change(field()!, { target: { value: 'district 1' } })
    await act(async () => { come(Response.json(home)) })
    await pass(0)
    expect(field()!.value).toBe('district 1')
    vi.stubGlobal('fetch', async () => Response.json({ end: true }))
    await typed("that's all")
    expect(said()).toBe('Okay. Tap me any time.')
    fireEvent.change(field()!, { target: { value: 'sofa' } })
    await pass(10_000)
    expect(field()!.value).toBe('sofa')
    expect(said()).toBe(ASK)
  })
  it('⛔ asked for from the phone\'s open search: the panel is never hidden at that moment, or its field would take no focus', async () => {
    await arrive()
    document.documentElement.setAttribute('data-phone-search', '')
    await pass(300)
    act(() => callMascotNow())
    expect(bubble()!.className.split(' ')).not.toContain('hidden')
    document.documentElement.removeAttribute('data-phone-search')
    await pass(600)
    expect(bubble()!.className.split(' ')).not.toContain('hidden')
    expect(document.activeElement).toBe(field())
  })
  it('text written on the page when an answer is sent: "later", and the focus is back with who opened it', async () => {
    await press()
    const other = document.createElement('textarea')
    document.body.append(document.createElement('main'))
    document.querySelector('main')!.append(other)
    fireEvent.input(other, { target: { value: 'my review' } })
    const tapped = document.querySelector<HTMLElement>('[data-mascot-tap]')!
    tapped.getClientRects = () => [new DOMRect(0, 0, 64, 64)] as unknown as DOMRectList // jsdom lays nothing out
    reply = home
    act(() => field()!.focus())
    await typed('rent')
    await pass(50)
    expect(said()).toBe("I can help once you're done here.")
    expect(field()).toBeNull()
    expect(document.activeElement).toBe(tapped)
  })
  it('⛔ another sentence while it searches takes the first one\'s place; Enter twice is one search', async () => {
    await press()
    const come: ((r: unknown) => void)[] = []
    vi.stubGlobal('fetch', () => new Promise((r) => { come.push(r) }))
    await typed('rent')
    fireEvent.submit(field()!.form!)
    expect(come).toHaveLength(1)
    await typed('sofa')
    expect(come).toHaveLength(2)
    await act(async () => { come[0](Response.json(home)) })
    expect(at.push).not.toHaveBeenCalled()
    await act(async () => { come[1](Response.json(home)) })
    await pass(0)
    expect(field()!.value).toBe('')
  })
  it('⛔ the same words again while a button\'s answer is on its way are searched; typing while a spoken answer is looked up keeps it', async () => {
    reply = home
    await press()
    await typed('sofa')
    const come: ((r: unknown) => void)[] = []
    vi.stubGlobal('fetch', () => new Promise((r) => { come.push(r) }))
    fireEvent.click(button('District 1'))
    await typed('sofa')
    expect(come).toHaveLength(2)
    await act(async () => { come[1](Response.json(home)) })
    await pass(0)
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    await answers({ words: 'go vap' })
    expect(come).toHaveLength(3)
    fireEvent.change(field()!, { target: { value: 'x' } })
    at.push.mockClear()
    await act(async () => { come[2](Response.json(home)) })
    await pass(0)
    expect(said()).toBe('1,200 found: Rentals Which area?')
    expect(field()!.value).toBe('x')
    const n = at.hear.calls
    await pass(30_000)
    expect(at.hear.calls).toBe(n) // and no microphone after it
  })
  it('⛔ its first spoken conversation: when it listens on by itself it takes nobody out of the field', async () => {
    reply = home
    await press()
    sessionStorage.clear(); forgetMascotVisit()
    fireEvent.click(button('Say it'))
    await pass(500)
    fireEvent.click(button('Start speaking'))
    act(() => at.hear.on!.listening())
    await answers({ words: 'rent' })
    act(() => { field()!.focus() })
    await ends(); await ends(); await pass(2_000)
    expect(at.hear.calls).toBe(2)
    expect(document.activeElement).toBe(field())
  })
  it('⛔ its code is slow to come: what was typed blind is still there when it does', () => {
    holdField()
    const held = document.activeElement as HTMLInputElement
    held.value = 'sofa'
    act(() => { vi.advanceTimersByTime(7_000) })
    expect(held.isConnected).toBe(false)
    expect(heldText()).toBe('sofa')
    releaseField()
    expect(heldText()).toBe('')
  })
  it('⛔ a word half composed: its Enter searches nothing, its Escape closes nothing', async () => {
    await press()
    expect(fireEvent.keyDown(field()!, { key: 'Enter', isComposing: true })).toBe(false)
    expect(fireEvent.keyDown(field()!, { key: 'Enter', keyCode: 229 })).toBe(false)
    expect(fireEvent.keyDown(field()!, { key: 'Enter' })).toBe(true)
    fireEvent.keyDown(field()!, { key: 'Escape', isComposing: true })
    expect(field()).toBeTruthy()
  })
  it('⛔ closed, it goes on where it was on the same page; on another it starts anew. A late answer moves nothing', async () => {
    reply = home
    const view = await press()
    await typed('rent')
    fireEvent.click(button('Close'))
    fireEvent.click(button('Ask eno AI'))
    expect(said()).toBe('1,200 found: Rentals Which area?')
    fireEvent.click(button('Done')) // the second half of a double tap on the bird, which stood right there
    expect(said()).toBe('1,200 found: Rentals Which area?')
    await pass(500)
    let come: (r: unknown) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((r) => { come = r }))
    at.push.mockClear()
    fireEvent.click(button('District 1'))
    fireEvent.click(button('Close'))
    await act(async () => { come(Response.json(home)) })
    await pass(0)
    expect(at.push).not.toHaveBeenCalled()
    expect(bubble()).toBeNull()
    at.path = '/en/about'
    view.rerender(<MascotHelper />)
    fireEvent.click(button('Ask eno AI'))
    expect(said()).toBe(ASK)
  })
  it('⛔ its own keyboard does not hide it; somebody typing elsewhere does, and it comes back as it was', async () => {
    await press()
    await act(async () => { document.documentElement.classList.add('kb-open') })
    await pass(200)
    expect(bubble()!.className.split(' ')).not.toContain('hidden')
    const other = document.createElement('input')
    document.body.append(other)
    await act(async () => { other.focus() })
    await pass(200)
    expect(bubble()!.className.split(' ')).toContain('hidden')
    await act(async () => { document.documentElement.classList.remove('kb-open') })
    await pass(200)
    expect(bubble()!.className.split(' ')).not.toContain('hidden')
  })
  it('⛔ a small screen: two answers and "More", which shows the rest', async () => {
    reply = { ...home, ask: { line: 'ask-kind', options: ['a', 'b', 'c', 'd', 'e'].map((x) => ({ pick: x, en: `Kind ${x}`, vi: x })) } }
    vi.stubGlobal('innerHeight', 290)
    await press()
    await typed('rent')
    expect(screen.queryByRole('button', { name: 'Kind c' })).toBeNull()
    fireEvent.click(button('More'))
    for (const x of ['a', 'b', 'c', 'd', 'e']) expect(button(`Kind ${x}`)).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'More' })).toBeNull()
  })
  it('"Say it": the words as they are heard, the search by itself, what was found and the next question with its quick answers', async () => {
    reply = home
    await press()
    const main = button('Say it')
    main.focus()
    fireEvent.click(main)
    expect(at.hear.calls).toBe(1)
    expect(said()).toBe('One moment…')
    act(() => at.hear.on!.listening())
    expect(said()).toBe("I'm listening…")
    act(() => at.hear.on!.words('cheap apartment'))
    expect(bubble()?.textContent).toContain('cheap apartment')
    expect(said()).toBe("I'm listening…") // a screen reader is not read every word back
    await answers({ words: 'a place to rent' })
    await pass(0)
    expect(asked).toEqual([{ url: '/api/search/understand', body: { talk: {}, text: 'a place to rent', lang: 'en' } }])
    expect(at.push).toHaveBeenCalledWith('/?category=rentals')
    expect(said()).toBe('1,200 found: Rentals Which area?')
    expect(played.filter((u) => u !== clip('look'))).toEqual([clip('found'), clip('ask-area')])
    for (const name of ['District 1', 'Go Vap', 'Skip', 'Done']) expect(button(name)).toBeTruthy()
    expect(document.activeElement).toBe(button('Stop')) // the same button all along
  })
  it('⛔ a spoken conversation listens again by itself, only once the bird is silent, and never after its last word', async () => {
    reply = home
    await press(true)
    fireEvent.click(button('Say it'))
    await speak('a place to rent')
    expect(at.hear.calls).toBe(1)
    await pass(3_000)
    expect(at.hear.calls).toBe(1) // it still speaks: `found`
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(1) // and the question
    await ends()
    expect(at.hear.calls).toBe(1) // a loudspeaker is a little behind
    await pass(300)
    expect(at.hear.calls).toBe(2)
    await speak('district 1')
    expect(asked.at(-1)!.body).toEqual({ talk, text: 'district 1', lang: 'en' })
    expect(played.at(-1)).toBe(clip('ask-area')) // later the question alone, no "found" again
    expect(played.filter((u) => u === clip('found'))).toHaveLength(1)
    await ends(); await pass(300)
    expect(at.hear.calls).toBe(3)
    reply = done
    await speak('kids')
    expect(said()).toBe('4 found: Rentals Have a look. Tell me if you want something else.')
    expect(played.at(-1)).toBe(clip('look'))
    await ends(); await pass(5_000)
    expect(at.hear.calls).toBe(3)
    expect(button('Say it')).toBeTruthy()
  })
  it('⛔ it listens by itself for six answers and no more; a new press begins again', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    for (let i = 0; i < 8; i++) { if (at.hear.calls === i + 1) await speak('x'); await pass(1_000) }
    expect(at.hear.calls).toBe(6)
    fireEvent.click(button('Say it'))
    await speak('x'); await pass(1_000)
    expect(at.hear.calls).toBe(8)
  })
  it.each(['a tap', 'typed'])('⛔ %s: the next question is asked, the microphone stays shut', async (how) => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    await speak('a place to rent')
    if (how === 'a tap') fireEvent.click(button('Go Vap'))
    else await typed('go vap')
    await pass(5_000)
    expect(asked.at(-1)!.body).toEqual({ talk, lang: 'en', ...(how === 'a tap' ? { pick: 'district=go-vap' } : { text: 'go vap' }) }) // what was said before is kept
    expect(said()).toContain('Which area?')
    expect(at.hear.calls).toBe(1)
  })
  it('⛔ "Stop" while it asks, while it listens, one silence, "That\'s all", a page out of sight: it opens no more by itself', async () => {
    reply = home
    const begin = async () => { fireEvent.click(button('Say it')); await speak('x') }
    await press(true)
    await begin()
    await pass(500)
    fireEvent.click(button('Stop')) // it is still asking
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(1)
    expect(button('Say it')).toBeTruthy()
    await begin(); await ends(); await pass(300)
    expect(at.hear.calls).toBe(3)
    act(() => at.hear.on!.listening())
    fireEvent.click(button('Stop')) // what was heard so far is still searched
    expect(at.hear.stopped).toBe(1)
    await answers({ words: 'district 1' }); await pass(0); await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(3)
    await begin(); await ends(); await pass(300)
    await answers({ why: 'unheard' }); await pass(3_000)
    expect(said()).toBe("I didn't hear anything. Say it again, or type. Which area?")
    expect(button('District 1')).toBeTruthy()
    expect(at.hear.calls).toBe(5)
    await begin()
    Object.defineProperty(document, 'hidden', { configurable: true, value: true })
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(6)
    await begin()
    await pass(500)
    fireEvent.click(button('Done'))
    expect(bubble()).toBeNull()
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(7)
  })
  it('"that\'s all" said aloud ends it the same way', async () => {
    reply = { end: true }
    await press()
    fireEvent.click(button('Say it'))
    await speak("that's all")
    expect(said()).toBe('Okay. Tap me any time.')
    expect(played.at(-1)).toBe(clip('bye'))
    expect(at.push).not.toHaveBeenCalled()
    await pass(7_000)
    expect(bubble()).toBeNull()
  })
  it('the ears are taken in the middle: the question and its quick answers stand without a word about it, and a tap opens no microphone', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    await speak('x'); await pass(300)
    expect(at.hear.calls).toBe(2)
    await answers({ why: 'busy' }); await pass(3_000)
    expect(said()).toBe('1,200 found: Rentals Which area?')
    expect(at.hear.calls).toBe(2)
    fireEvent.click(button('District 1'))
    await pass(1_000)
    expect(at.hear.calls).toBe(2)
  })
  it('⛔ ears taken when "Say it" was pressed again: it says so, and a tap afterwards opens no microphone', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it')); await speak('x'); await pass(300)
    fireEvent.click(button('Stop')); await pass(500)
    fireEvent.click(button('Say it')); await answers({ why: 'busy' })
    expect(said()).toContain("I can't listen right now. You can type instead.")
    const n = at.hear.calls
    fireEvent.click(button('District 1')); await pass(1_000)
    expect(at.hear.calls).toBe(n)
  })
  it('⛔ hidden while it searches: the answer is not spoken', async () => {
    await press()
    fireEvent.click(button('Say it'))
    let come: (r: unknown) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((r) => { come = r }))
    await answers({ words: 'x' })
    await pass(0)
    const n = played.length
    Object.defineProperty(document, 'hidden', { configurable: true, value: true })
    await act(async () => { come(Response.json(home)) }); await pass(0)
    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
    await pass(3_000)
    expect(played).toHaveLength(n)
    expect(at.hear.calls).toBe(1)
    expect(button('Say it')).toBeTruthy()
  })
  it('while it listens for an answer the question and its quick answers stay; one tapped closes the microphone', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    await speak('x'); await pass(300)
    act(() => at.hear.on!.listening())
    expect(said()).toBe("I'm listening…")
    expect(bubble()?.textContent).toContain('Which area?')
    fireEvent.click(button('Go Vap'))
    expect(at.hear.cancelled).toBe(1)
    await pass(3_000)
    expect(asked.at(-1)!.body.pick).toBe('district=go-vap')
    expect(at.hear.calls).toBe(2)
  })
  it('not understood: the question stands; one who speaks hears it again, one who types reads it', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    await speak('x'); await pass(300)
    reply = { href: null, talk }
    await speak('hm hm')
    expect(said()).toBe("I didn't understand that. Say it again, or type. Which area?")
    expect(played.at(-1)).toBe(clip('ask-area'))
    await pass(300)
    expect(at.hear.calls).toBe(3)
    expect(at.push).toHaveBeenCalledTimes(1)
  })
  it('nothing there: said so, and what to let go of is offered, not done', async () => {
    reply = { ...home, total: 0, ask: { line: 'ask-wider', options: [{ pick: 'wide=area', en: 'Any area', vi: 'Khu vực nào cũng được' }] } }
    await press()
    fireEvent.click(button('Say it'))
    await speak('x')
    expect(said()).toBe('Nothing yet for Rentals. Shall I look wider?')
    expect(played.slice(1)).toEqual([clip('none'), clip('ask-wider')])
    expect(screen.queryByRole('button', { name: 'Skip' })).toBeNull()
    reply = done
    fireEvent.click(button('Any area'))
    await pass(0)
    expect(asked.at(-1)!.body.pick).toBe('wide=area')
  })
  it('nothing there and nothing wider: the three shelves again, each a new conversation', async () => {
    reply = { ...home, total: 0, ask: null }
    await press()
    fireEvent.click(button('Say it'))
    await speak('guitar')
    expect(said()).toBe('Nothing yet for Rentals.')
    for (const name of ['Products', 'Rentals', 'Services', 'Say it']) expect(button(name)).toBeTruthy()
    fireEvent.click(button('Services'))
    await pass(0)
    expect(asked.at(-1)!.body).toEqual({ talk: {}, pick: 'category=services', lang: 'en' })
  })
  it.each([
    [{ why: 'denied' }, 'The microphone is off for this site. You can type instead.'], [{ why: 'busy' }, "I can't listen right now. You can type instead."],
    [{ why: 'unheard' }, "I didn't hear anything. Say it again, or type."], [{ why: 'unsupported' }, "I can't use a microphone here. You can type instead."],
  ])('not heard (%o): one line, and every other way on', async (h, line) => {
    await press()
    fireEvent.click(button('Say it'))
    await answers(h)
    expect(said()).toBe(line)
    for (const name of ['Say it', 'Search', 'Products']) expect(button(name)).toBeTruthy()
    expect(at.push).not.toHaveBeenCalled()
  })
  it('no answer from the rules: first the words as they are, in a conversation the question stands; an address that is not the site\'s own', async () => {
    reply = { href: null, talk: {} }
    await press()
    fireEvent.click(button('Say it'))
    await speak('hello')
    expect(said()).toBe("I didn't understand that. Say it again, or type.")
    reply = new Error('offline')
    fireEvent.click(button('Products'))
    await pass(0)
    expect(at.push).toHaveBeenLastCalledWith('/?type=sell')
    expect(said()).toBe('Search results') // ⛔ not counted: no "found"
    await pass(500)
    fireEvent.click(button('Done')); fireEvent.click(button('Ask eno AI'))
    fireEvent.click(button('Say it'))
    await speak('sofa')
    expect(at.push).toHaveBeenLastCalledWith('/?q=sofa')
    reply = home
    fireEvent.click(button('Say it'))
    await speak('rent')
    at.push.mockClear()
    reply = new Error('offline')
    fireEvent.click(button('District 1'))
    await pass(0)
    expect(said()).toBe('That did not go through. Please try again. Which area?')
    reply = { ...home, href: '//evil.example/x' }
    fireEvent.click(button('District 1'))
    await pass(0)
    expect(at.push).not.toHaveBeenCalled()
  })
  it('⛔ a word eno.vn may not say is not echoed, while it searches nor when the rules do not answer', async () => {
    await press()
    fireEvent.click(button('Say it'))
    let fail: (e: Error) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((_, no) => { fail = no }))
    await answers({ words: 'visa extension' })
    expect(said()).toBe('Searching…')
    await act(async () => { fail(new Error('offline')) })
    await pass(0)
    expect(said()).toBe('Search results')
    expect(at.push).toHaveBeenCalledWith('/?q=visa+extension') // the search is still the person's own
  })
  it('the second half of a double tap on "Say it" stops nothing; a press later does', async () => {
    await press()
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    fireEvent.click(button('Stop'))
    expect(at.hear.stopped).toBe(0)
    await pass(500)
    fireEvent.click(button('Stop'))
    expect(at.hear.stopped).toBe(1)
  })
  it('⛔ another language: what the person said, and a price, are shown but never given to the translator', async () => {
    at.lang = 'ko'
    reply = { ...home, total: 9, said: [...home.said, { en: '“my secret”', vi: '“my secret”' }, { en: 'up to 10,000,000 đ', vi: 'đến 10.000.000 đ' }, { en: '4,000,000 đ to 6,000,000 đ', vi: 'từ 4.000.000 đ đến 6.000.000 đ' }, { en: '2 bedrooms', vi: '2 phòng ngủ' }],
      ask: { line: 'ask-month', options: [{ pick: 'price=-5000000', en: 'Under 5M', vi: 'Dưới 5 tr', max: 5_000_000 }, { pick: 'price=20000000-', en: 'Over 20M', vi: 'Trên 20 tr', min: 20_000_000 }] } }
    await press()
    fireEvent.click(button('Say it'))
    await speak('my secret')
    expect(said()).toBe('9 found: Rentals, “my secret”, up to 10,000,000 đ, 4,000,000 đ – 6,000,000 đ, 2 bedrooms What is your budget a month?')
    expect(bubble()?.querySelector('[data-mascot-options]')?.textContent).toMatch(/^≤ 500만.*≥ 2,?000만/)
    expect([...at.tr].filter((s) => /secret|000|\dM/.test(s))).toEqual([])
  })
  it('⛔ the microphone closes with the bubble, the bird, a dialog, another page and a sign-in', async () => {
    const view = await press()
    const listening = () => { fireEvent.click(button('Say it')); act(() => at.hear.on!.listening()); at.hear.cancelled = 0 }
    listening()
    fireEvent.click(button('Close'))
    expect(at.hear.cancelled).toBe(1)
    fireEvent.click(button('Ask eno AI')); listening()
    const dialog = document.createElement('div')
    dialog.dataset.slot = 'dialog-content'
    await act(async () => { document.body.append(dialog) })
    await pass(200)
    expect(at.hear.cancelled).toBe(1)
    await act(async () => { dialog.remove() })
    await pass(200)
    listening()
    at.path = '/en/about'
    view.rerender(<MascotHelper />)
    expect(at.hear.cancelled).toBe(1)
    expect(bubble()).toBeNull()
    fireEvent.click(button('Ask eno AI')); listening()
    at.user = { id: 'me' }
    view.rerender(<MascotHelper />)
    expect(at.hear.cancelled).toBe(1)
    expect(bubble()).toBeNull()
    at.user = null
    view.rerender(<MascotHelper />)
    fireEvent.click(button('Ask eno AI')); listening()
    fireEvent.click(button('Hide helper'))
    expect(at.hear.cancelled).toBe(1)
  })
  it('⛔ its own way to the results does not end it; the person\'s own way to another page does', async () => {
    reply = home
    at.path = '/en/about'
    const view = await press(true)
    fireEvent.click(button('Say it'))
    await speak('rent')
    await ends(); await ends(); await pass(300)
    expect(at.hear.calls).toBe(2)
    at.path = '/en' // the results, slow to arrive
    view.rerender(<MascotHelper />)
    await pass(0)
    expect(at.hear.cancelled).toBe(0)
    await speak('district 1')
    at.path = '/en/listings/1'
    view.rerender(<MascotHelper />)
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(2)
  })
  it('it never leaves while it listens; over a half-written message it says "later"', async () => {
    await press()
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    await pass(60_000)
    expect(said()).toBe("I'm listening…")
    fireEvent.click(button('Stop'))
    expect(at.hear.stopped).toBe(1)
    await answers({ why: 'unheard' })
    fireEvent.click(button('Close'))
    const main = document.createElement('main')
    main.innerHTML = '<textarea></textarea>'
    document.body.append(main)
    fireEvent.input(main.firstElementChild!, { target: { value: 'Is it free?' } })
    fireEvent.click(button('Ask eno AI'))
    expect(said()).toBe("I can help once you're done here.")
  })
  it('every line on screen is its clip\'s words, English and Vietnamese; a language without clips asks in writing and then listens', async () => {
    const lines = ['ask-what', 'ask-kind', 'ask-service', 'ask-area', 'ask-month', 'ask-budget', 'ask-rooms', 'ask-condition', 'ask-period', 'ask-wider', 'look', 'bye'] as const
    for (const lang of ['en', 'vi'] as const) {
      at.lang = lang
      reply = { ...home, ask: { line: 'ask-area', options: area.options } }
      vi.stubGlobal('fetch', async () => Response.json(reply))
      await arrive()
      fireEvent.click(button(lang === 'vi' ? 'Hỏi eno AI' : 'Ask eno AI'))
      expect(SPOKEN_LINES[lang].search.startsWith(said())).toBe(true) // the shelves it names aloud are the buttons under it
      for (const line of lines.slice(0, 10)) {
        reply = { ...home, ask: { line, options: area.options } }
        fireEvent.click(screen.queryByRole('button', { name: /^(Rentals|Thuê)$/ }) ?? button(lang === 'vi' ? 'Quận 1' : 'District 1'))
        await pass(0)
        expect(said()).toContain(SPOKEN_LINES[lang][line])
      }
      reply = done
      fireEvent.click(button(lang === 'vi' ? 'Quận 1' : 'District 1')); await pass(0)
      expect(said()).toContain(SPOKEN_LINES[lang].look)
      reply = { end: true }
      await typed(lang === 'vi' ? 'vậy là đủ' : "that's all")
      expect(said()).toBe(SPOKEN_LINES[lang].bye)
      cleanup()
    }
    at.lang = 'km'
    reply = home
    await press()
    expect(played).toEqual([])
    expect(said()).toBe(ASK)
    fireEvent.click(button('Say it'))
    await speak('x')
    await pass(1_000)
    expect(at.hear.calls).toBe(1)
    await pass(300)
    expect(at.hear.calls).toBe(2)
  })
})

describe('⛔ a line counts as said once it was heard out or dismissed, not when it is shown (as in the apps)', () => {
  it('shown is not said; its time over is', async () => {
    await firstLine()
    expect(said()).toBe(words.welcome)
    expect(mascotSaid()).toEqual([])
    await pass(8_100)
    expect(mascotSaid()).toEqual(['welcome'])
  })
  it('cut short by the cookie card, it comes again after the card', async () => {
    await firstLine()
    act(() => setConsentCard('first'))
    await pass(1_000)
    expect(said()).toBe(words.cookies)
    act(() => setConsentCard(null))
    await pass(1_000)
    expect(said()).toBe(words.welcome)
    fireEvent.click(button('Hide this message'))
    expect(mascotSaid()).toEqual(['welcome'])
  })
})

it('behind the phone\'s open search no line runs out', async () => {
  await firstLine()
  await act(async () => { document.documentElement.setAttribute('data-phone-search', '') })
  await pass(200)
  await pass(20_000)
  expect(mascotSaid()).toEqual([])
  await act(async () => { document.documentElement.removeAttribute('data-phone-search') })
  await pass(200)
  expect(said()).toBe(words.welcome)
})

describe('⛔ text typed on any other page', () => {
  it('help that would leave it says "later"; an emptied field, or a search, does not hold it', async () => {
    at.path = '/en/messages/abc'
    at.user = { id: 'me' }
    const main = document.createElement('main')
    main.innerHTML = '<input type="search"><textarea></textarea>'
    document.body.append(main)
    await arrive()
    const left: boolean[] = []
    at.help.mockImplementation((async (_n: unknown, _v: unknown, o: { mayLeave: () => boolean }) => { left.push(o.mayLeave()) }) as never)
    const type = (sel: string, value: string) => fireEvent.input(main.querySelector(sel)!, { target: { value } })
    type('input', 'sofa')
    await act(async () => { fireEvent.click(button('Ask eno AI')) })
    expect(said()).toBe('')
    type('textarea', 'Is it still free?')
    await act(async () => { fireEvent.click(button('Ask eno AI')) })
    expect(said()).toBe("I can help once you're done here.")
    type('textarea', '')
    await act(async () => { fireEvent.click(button('Ask eno AI')) })
    expect(left).toEqual([true, false, true])
    at.help.mockImplementation(async () => {})
  })
})

describe('the keyboard\'s place', () => {
  it('hiding the line gives it to the bird, closing the bird to the page', async () => {
    const main = document.createElement('main')
    main.id = 'main'
    main.tabIndex = -1
    document.body.append(main)
    await firstLine()
    button('Hide this message').focus()
    fireEvent.click(button('Hide this message'))
    expect(document.activeElement).toBe(button('Ask eno AI'))
    button('Hide helper').focus()
    fireEvent.click(button('Hide helper'))
    expect(document.activeElement).toBe(main)
  })
  it('a line that goes by itself moves nothing', async () => {
    const field = document.createElement('input')
    document.body.append(field)
    await firstLine()
    field.focus()
    await pass(9_000)
    expect(said()).toBe('')
    expect(document.activeElement).toBe(field)
  })
})

describe('its ✕', () => {
  it('closes it for this visit, another page load included; a new visit has it back', async () => {
    const view = await arrive()
    fireEvent.click(button('Hide helper'))
    expect(bird()).toBeNull()
    expect(JSON.parse(sessionStorage.getItem(MASCOT_VISIT_KEY)!)).toMatchObject({ closed: true })
    view.unmount()
    forgetMascotVisit() // a reload: the memory goes, the visit's record stays
    const again = await arrive()
    await pass(5_000)
    expect(bird()).toBeNull()
    again.unmount()
    sessionStorage.clear()
    forgetMascotVisit()
    await arrive()
    expect(bird()).toBeTruthy()
  })
  it('asking for help by another button brings it back at once', async () => {
    await arrive()
    fireEvent.click(button('Hide helper'))
    act(() => reviveMascot())
    await loaded()
    await pass(50)
    expect(bird()).toBeTruthy()
  })
})

describe('what it says', () => {
  it('the bubble\'s own words are the clips\' words, English and Vietnamese', async () => {
    for (const lang of ['en', 'vi'] as const) {
      at.lang = lang
      sessionStorage.clear()
      forgetMascotVisit()
      const view = await firstLine()
      expect(said()).toBe(SPOKEN_LINES[lang].welcome)
      await pass(9_000)
      await pass(1_000)
      expect(said()).toBe(SPOKEN_LINES[lang]['sign-in'])
      view.unmount()
      at.user = { id: 'me' }
      const signedIn = await firstLine()
      expect(said()).toBe(SPOKEN_LINES[lang].tap)
      signedIn.unmount()
      at.user = null
      act(() => setConsentCard('first'))
      const asked = await firstLine()
      expect(said()).toBe(SPOKEN_LINES[lang].cookies)
      asked.unmount()
      act(() => setConsentCard(null))
    }
  })
  it('welcome, then the sign-in offer, once each; nothing is heard and focus never moves', async () => {
    const focused = document.activeElement
    await firstLine()
    expect(said()).toBe(words.welcome)
    fireEvent.click(button('Hide this message'))
    expect(said()).toBe('')
    await pass(1_000)
    expect(said()).toBe(words['sign-in'])
    await pass(30_000)
    expect(said()).toBe('')
    expect(played).toEqual([])
    expect(document.activeElement).toBe(focused)
  })
  it('⛔ the cookie card: explained, all three choices named, never answered for the visitor, no sign-in offer on top', async () => {
    const card = document.createElement('div')
    const pressed = vi.fn()
    for (const name of ['Customize', 'Reject', 'Accept']) {
      const b = document.createElement('button')
      b.textContent = name
      b.addEventListener('click', pressed)
      card.append(b)
    }
    document.body.append(card)
    act(() => { setConsentCard('first'); setConsentClearance(140) })
    await firstLine()
    expect(said()).toBe(words.cookies)
    expect(said()).toMatch(/accept.*reject.*customize/i)
    expect(bird()?.style.translate).toContain('140px')
    fireEvent.click(button('Listen'))
    await pass(60_000)
    expect(said()).toBe(words.cookies)
    expect(pressed).not.toHaveBeenCalled()
    expect(at.openSignIn).not.toHaveBeenCalled()
    act(() => { setConsentCard(null); setConsentClearance(0) }) // the visitor's own choice
    await pass(1_000)
    expect(said()).toBe(words.welcome)
  })
  it('a cookie card that comes later takes the word', async () => {
    await firstLine()
    act(() => setConsentCard('first'))
    await pass(1_000)
    expect(said()).toBe(words.cookies)
  })
  it('Cookie settings opened over an earlier answer: the bird keeps quiet, the sign-in offer included', async () => {
    act(() => setConsentCard('again'))
    await firstLine()
    await pass(5_000)
    expect(said()).toBe('')
  })
  it('⛔ no line is used up behind the keyboard, and the cookie line comes back with its card until it is dismissed', async () => {
    act(() => setConsentCard('first'))
    await firstLine()
    document.documentElement.classList.add('kb-open')
    await pass(200)
    act(() => setConsentCard(null)) // the card steps aside for the keyboard too
    await pass(30_000)
    expect(said()).toBe('')
    act(() => setConsentCard('first'))
    document.documentElement.classList.remove('kb-open')
    await pass(200)
    await pass(1_000)
    expect(said()).toBe(words.cookies)
    fireEvent.click(button('Hide this message'))
    await pass(5_000)
    expect(said()).toBe('')
    act(() => setConsentCard(null))
    await pass(1_000)
    expect(said()).toBe(words.welcome)
  })
  it('a language without clips has the bubble alone', async () => {
    at.lang = 'km'
    await firstLine()
    expect(said()).not.toBe('')
    expect(screen.queryByRole('button', { name: 'Listen' })).toBeNull()
  })
})

describe('a tap', () => {
  it('⛔ signed out: its search, in silence; signing in is offered by its own line, never asked for; never the text assistant', async () => {
    await arrive()
    fireEvent.click(button('Ask eno AI'))
    expect(said()).toBe(ASK)
    expect(at.openSignIn).not.toHaveBeenCalled()
    fireEvent.click(button('Close'))
    await pass(1_000)
    fireEvent.click(button('Hide this message')) // welcome
    await pass(1_000)
    expect(said()).toBe(words['sign-in'])
    fireEvent.click(button('Sign in or sign up'))
    expect(at.openSignIn).toHaveBeenCalledTimes(1)
    expect(played).toEqual([])
    expect(at.help).not.toHaveBeenCalled()
    expect(at.push).not.toHaveBeenCalled()
  })
  it('its line\'s "Search" opens the same field; Escape from the bird ends a line', async () => {
    await firstLine()
    button('Ask eno AI').focus()
    fireEvent.keyDown(button('Ask eno AI'), { key: 'Escape' })
    expect(said()).toBe('')
    await pass(1_000)
    fireEvent.click(button('Listen')) // it speaks: opening the field is silence
    expect(button('Stop')).toBeTruthy()
    fireEvent.click(button('Search'))
    expect(document.activeElement).toBe(field())
    expect(screen.queryByRole('button', { name: 'Stop' })).toBeNull()
    fireEvent.click(button('Listen'))
    fireEvent.change(field()!, { target: { value: 's' } })
    expect(screen.queryByRole('button', { name: 'Stop' })).toBeNull()
  })
  it('before it is known who is here: kept, and acted on once it is; not on another page', async () => {
    at.loading = true
    const view = await arrive()
    fireEvent.click(button('Ask eno AI'))
    await pass(500)
    expect(at.help).not.toHaveBeenCalled()
    expect(said()).toBe('')
    Object.assign(at, { loading: false, user: { id: 'me' } })
    view.rerender(<MascotHelper />)
    await pass(50)
    expect(at.help).toHaveBeenCalledTimes(1)
    view.unmount()
    Object.assign(at, { loading: true, user: null })
    const again = await arrive()
    fireEvent.click(button('Ask eno AI'))
    at.path = '/en/about'
    again.rerender(<MascotHelper />)
    await pass(50)
    at.loading = false
    again.rerender(<MascotHelper />)
    await pass(50)
    expect(said()).toBe('')
    expect(at.help).toHaveBeenCalledTimes(1)
  })
  it('signed in: asks for help the existing way, and nothing else is said', async () => {
    at.user = { id: 'me' }
    await firstLine()
    fireEvent.click(button('Ask eno AI'))
    expect(at.help).toHaveBeenCalledTimes(1)
    expect(said()).toBe('')
    expect(played).toEqual([])
    expect(at.openSignIn).not.toHaveBeenCalled()
  })
})

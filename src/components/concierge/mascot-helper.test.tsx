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
const { callMascot, forgetMascotVisit, mascotSaid, reviveMascot, useMascotRoom, MASCOT_VISIT_KEY } = await import('@/lib/concierge/mascot-visit')
const { setConsentCard, setConsentClearance } = await import('@/lib/consent-clearance')
const { setTabBarGone } = await import('@/lib/tab-bar-gone')
const { giveTyped } = await import('@/lib/concierge/typed-search')
const { SPOKEN_LINES } = await import('@/lib/concierge/mascot-spoken')
const { MASCOT_CLIPS } = await import('@/lib/concierge/mascot-voice')

const played: string[] = []
const bird = () => document.querySelector<HTMLElement>('[data-mascot-helper]')
const said = () => document.querySelector('[data-mascot-helper] [role=status]')?.textContent ?? ''
const words = SPOKEN_LINES.en
const pass = async (ms: number) => { await act(async () => { await vi.advanceTimersByTimeAsync(ms) }) }
/** Open the page and let the bird come in (reduced motion: it simply appears) and start talking. */
const loaded = () => act(async () => { await import('./mascot-helper-body') }) // its chunk has landed
const arrive = async () => { const view = render(<MascotHelper />); await pass(3_050); await loaded(); await pass(250); return view }
const firstLine = async () => { const view = await arrive(); await pass(1_000); return view }
const button = (name: string) => screen.getByRole('button', { name })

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
    expect(bird()!.className.split(' ')).not.toContain('invisible')
    expect(bird()!.className).toContain('[--mascot-floor:-3.5px]') // the bar is gone: its feet are on the screen's edge
    fireEvent.click(button('Hide this message'))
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
  it('before its entrance, or closed by its ✕: it comes at once with the sign-in line', async () => {
    const view = render(<MascotHelper />)
    await pass(100)
    act(() => callMascot())
    await pass(0)
    await loaded()
    await pass(50)
    expect(said()).toBe(words['sign-in'])
    fireEvent.click(button('Close the helper'))
    expect(bird()).toBeNull()
    act(() => callMascot())
    await pass(0)
    await loaded()
    await pass(50)
    expect(said()).toBe(words['sign-in'])
    expect(at.openSignIn).not.toHaveBeenCalled()
    view.unmount()
  })
  it('it stands there already: the line, in place of what it was saying', async () => {
    await firstLine()
    act(() => callMascot())
    await pass(0)
    expect(said()).toBe(words['sign-in'])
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
    const view = await arrive()
    fireEvent.click(button('Ask eno AI'))
    played.length = 0
    fireEvent.click(button('Search'))
    await pass(0)
    return view
  }
  const bubble = () => document.querySelector('[data-mascot-bubble=search]')
  const answers = (h: unknown) => act(async () => { at.hear.settle(h) })
  const speak = async (words: string) => { act(() => at.hear.on!.listening()); await answers({ words }); await pass(0) }
  const clip = (l: keyof NonNullable<(typeof MASCOT_CLIPS)['en']>) => MASCOT_CLIPS.en![l]
  const area = { line: 'ask-area', options: [{ pick: 'district=d1', en: 'District 1', vi: 'Quận 1' }, { pick: 'district=go-vap', en: 'Go Vap', vi: 'Gò Vấp' }] }
  const talk = { href: '/?category=rentals', asked: ['kind'], asking: 'area' }
  const home = { href: '/?category=rentals', said: [{ en: 'Rentals', vi: 'Cho thuê' }], total: 1200, talk, ask: area }
  const done = { ...home, total: 4, ask: null }

  it('⛔ the text search stays shut and the microphone closed: the question, aloud, in the bubble', async () => {
    await press()
    expect(said()).toBe(words.search)
    expect(played).toEqual([clip('search')])
    await pass(5_000)
    expect(at.hear.calls).toBe(0)
    expect(at.push).not.toHaveBeenCalled()
    expect(bubble()?.textContent).toContain("Your voice goes to eno's own server while we talk. It is not recorded.")
    for (const name of ['Say it', 'Products', 'Rentals', 'Services', 'Type instead']) expect(button(name)).toBeTruthy()
    expect(mascotSaid()).toEqual(['sign-in'])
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
    expect(played.slice(1)).toEqual([clip('found'), clip('ask-area')])
    for (const name of ['District 1', 'Go Vap', "Doesn't matter", 'Type instead', "That's all"]) expect(button(name)).toBeTruthy()
    expect(document.activeElement).toBe(button('Stop')) // the same button all along
    expect(bubble()?.textContent).not.toContain('It is not recorded.')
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
    else {
      const field = document.createElement('input')
      field.id = 'header-search-input'
      field.getClientRects = () => [new DOMRect(0, 0, 10, 10)] as unknown as DOMRectList
      document.body.append(field)
      fireEvent.click(button('Type instead'))
      expect(document.activeElement).toBe(field)
      expect(document.querySelector('[data-mascot-bubble]')).toBeNull()
      await act(async () => { expect(giveTyped('go vap')).toBe(true) })
      expect(giveTyped('again')).toBe(false) // one sentence; the next search is the person's own
    }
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
    fireEvent.click(button("That's all"))
    expect(said()).toBe('Okay. Tap me any time.')
    expect(played.at(-1)).toBe(clip('bye'))
    await ends(); await pass(3_000)
    expect(at.hear.calls).toBe(7)
    await pass(6_000)
    expect(bubble()).toBeNull()
  })
  it('"that\'s all" said aloud ends it the same way', async () => {
    reply = { end: true }
    await press()
    fireEvent.click(button('Say it'))
    await speak("that's all")
    expect(said()).toBe('Okay. Tap me any time.')
    expect(at.push).not.toHaveBeenCalled()
  })
  it('the ears are taken in the middle: the question and its quick answers stand without a word about it, tried again at the next', async () => {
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
    expect(at.hear.calls).toBe(3)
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
  it('⛔ ears taken in the middle: no second try after "Stop", a hidden page or a dialog, and never more than six answers from one press', async () => {
    reply = home
    const busy = async () => { fireEvent.click(button('Say it')); await speak('x'); await pass(300) }
    const tapped = async () => { const n = at.hear.calls; fireEvent.click(button('District 1')); await pass(1_000); return at.hear.calls - n }
    await press()
    await busy()
    act(() => at.hear.on!.listening())
    await pass(500)
    fireEvent.click(button('Stop'))
    await answers({ why: 'busy' })
    expect(await tapped()).toBe(0)
    await busy(); await answers({ why: 'busy' })
    Object.defineProperty(document, 'hidden', { configurable: true, value: true })
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    Object.defineProperty(document, 'hidden', { configurable: true, value: false })
    expect(await tapped()).toBe(0)
    await busy(); await answers({ why: 'busy' })
    const dialog = document.createElement('div')
    dialog.dataset.slot = 'dialog-content'
    await act(async () => { document.body.append(dialog) }); await pass(200)
    await act(async () => { dialog.remove() }); await pass(200)
    expect(await tapped()).toBe(0)
    let heard = 0
    fireEvent.click(button('Say it'))
    for (let i = 0; i < 12; i++) {
      const n = at.hear.calls
      if (i === 4) { await answers({ why: 'busy' }); fireEvent.click(button('District 1')) } else { await speak('x'); heard++ }
      await pass(1_000)
      if (at.hear.calls === n) break
    }
    expect(heard).toBe(6)
  })
  it('⛔ hidden while it searches: the answer is not spoken', async () => {
    await press()
    fireEvent.click(button('Say it'))
    let come: (r: unknown) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((r) => { come = r }))
    await answers({ words: 'x' })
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
    expect(screen.queryByRole('button', { name: "Doesn't matter" })).toBeNull()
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
    for (const name of ['Say it', 'Type instead', 'Products']) expect(button(name)).toBeTruthy()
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
    fireEvent.click(button("That's all")); fireEvent.click(button('Ask eno AI')); fireEvent.click(button('Search'))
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
  it('the bird tapped while it searches: the late answer moves nothing', async () => {
    reply = home
    await press()
    fireEvent.click(button('Say it'))
    let come: (r: unknown) => void = () => {}
    vi.stubGlobal('fetch', () => new Promise((r) => { come = r }))
    await answers({ words: 'apartment' })
    fireEvent.click(button('Ask eno AI'))
    await act(async () => { come(Response.json(home)) })
    await pass(0)
    expect(at.push).not.toHaveBeenCalled()
    expect(document.querySelector('[data-mascot-bubble=sign-in]')).toBeTruthy()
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
    fireEvent.click(button('Hide this message'))
    expect(at.hear.cancelled).toBe(1)
    fireEvent.click(button('Ask eno AI')); fireEvent.click(button('Search')); listening()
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
    listening()
    at.user = { id: 'me' }
    view.rerender(<MascotHelper />)
    expect(at.hear.cancelled).toBe(1)
    expect(bubble()).toBeNull()
    at.user = null
    view.rerender(<MascotHelper />)
    fireEvent.click(button('Ask eno AI')); fireEvent.click(button('Search')); listening()
    fireEvent.click(button('Close the helper'))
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
  it('it goes by itself, never while it listens; over a half-written message it says "later"', async () => {
    await press()
    fireEvent.click(button('Say it'))
    act(() => at.hear.on!.listening())
    await pass(60_000)
    expect(said()).toBe("I'm listening…")
    fireEvent.click(button('Stop'))
    expect(at.hear.stopped).toBe(1)
    await answers({ why: 'unheard' })
    ;(document.activeElement as HTMLElement).blur()
    await pass(21_000)
    expect(bubble()).toBeNull()
    const main = document.createElement('main')
    main.innerHTML = '<textarea></textarea>'
    document.body.append(main)
    fireEvent.input(main.firstElementChild!, { target: { value: 'Is it free?' } })
    fireEvent.click(button('Ask eno AI'))
    fireEvent.click(button('Search'))
    expect(said()).toBe("I can help once you're done here.")
  })
  it('every line on screen is its clip\'s words, English and Vietnamese; a language without clips asks in writing and then listens', async () => {
    const lines = ['ask-what', 'ask-kind', 'ask-service', 'ask-area', 'ask-month', 'ask-budget', 'ask-rooms', 'ask-condition', 'ask-period', 'ask-wider', 'look', 'bye'] as const
    for (const lang of ['en', 'vi'] as const) {
      at.lang = lang
      reply = { ...home, ask: { line: 'ask-area', options: area.options } }
      vi.stubGlobal('fetch', async () => Response.json(reply))
      await arrive()
      fireEvent.click(button(lang === 'vi' ? 'Hỏi eno AI' : 'Ask eno AI')); fireEvent.click(button(lang === 'vi' ? 'Tìm kiếm' : 'Search'))
      expect(said()).toBe(SPOKEN_LINES[lang].search)
      for (const line of lines.slice(0, 10)) {
        reply = { ...home, ask: { line, options: area.options } }
        fireEvent.click(screen.queryByRole('button', { name: /^(Rentals|Thuê)$/ }) ?? button(lang === 'vi' ? 'Quận 1' : 'District 1'))
        await pass(0)
        expect(said()).toContain(SPOKEN_LINES[lang][line])
      }
      reply = done
      fireEvent.click(button(lang === 'vi' ? 'Quận 1' : 'District 1')); await pass(0)
      expect(said()).toContain(SPOKEN_LINES[lang].look)
      fireEvent.click(button(lang === 'vi' ? 'Vậy là đủ' : "That's all"))
      expect(said()).toBe(SPOKEN_LINES[lang].bye)
      cleanup()
    }
    at.lang = 'km'
    reply = home
    await press()
    expect(played).toEqual([])
    expect(said()).toBe(words.search)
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

it('behind the phone\'s open search no line runs out; a second tap starts the line\'s time again', async () => {
  await firstLine()
  await act(async () => { document.documentElement.setAttribute('data-phone-search', '') })
  await pass(200)
  await pass(20_000)
  expect(mascotSaid()).toEqual([])
  await act(async () => { document.documentElement.removeAttribute('data-phone-search') })
  await pass(200)
  expect(said()).toBe(words.welcome)
  at.lang = 'km' // no clip that would hold the line
  fireEvent.click(document.querySelector('[data-mascot-tap]')!)
  await pass(13_000)
  fireEvent.click(document.querySelector('[data-mascot-tap]')!)
  await pass(10_000)
  expect(said()).toBe(words['sign-in'])
  await pass(5_000)
  expect(said()).not.toBe(words['sign-in'])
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
    button('Close the helper').focus()
    fireEvent.click(button('Close the helper'))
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
    fireEvent.click(button('Close the helper'))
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
    fireEvent.click(button('Close the helper'))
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
  it('signed out: the sign-in line, spoken; its button opens the site\'s own sign-in, the other the search; never the text assistant', async () => {
    await arrive()
    fireEvent.click(button('Ask eno AI'))
    expect(said()).toBe(words['sign-in'])
    expect(played).toEqual([MASCOT_CLIPS.en!['sign-in']])
    expect(at.help).not.toHaveBeenCalled()
    fireEvent.click(button('Sign in or sign up'))
    expect(at.openSignIn).toHaveBeenCalledTimes(1)
    expect(said()).toBe('')
    await pass(5_000)
    expect(said()).toBe(words.welcome) // the sign-in line was used: it does not come back by itself
    expect(screen.queryByRole('button', { name: 'Ask by text' })).toBeNull()
    expect(at.help).not.toHaveBeenCalled()
    expect(at.push).not.toHaveBeenCalled()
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

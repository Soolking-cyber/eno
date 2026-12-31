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
  it('stands on a bar pinned under it', async () => {
    const barEl = document.createElement('div')
    barEl.setAttribute('data-fab-clear', '')
    barEl.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 90, window.innerWidth, 90)
    document.body.append(barEl)
    await arrive()
    expect(bird()?.style.translate).toContain('98px')
    // A listing's contact card counts only where the page pins it.
    const contact = document.createElement('div')
    contact.id = 'contact'
    contact.setAttribute('data-pin-action', '')
    contact.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 130, window.innerWidth, 130)
    await act(async () => { document.body.append(contact) })
    await pass(200)
    expect(bird()?.style.translate).toContain('98px')
    contact.style.position = 'fixed'
    await act(async () => { window.dispatchEvent(new Event('resize')) })
    await pass(200)
    expect(bird()?.style.translate).toContain('138px')
  })
})

describe('what else floats there', () => {
  it('⛔ stands above the language card and the app-install card, whose own files carry the mark', async () => {
    const card = document.createElement('div')
    card.setAttribute('data-mascot-clear', '')
    card.getBoundingClientRect = () => new DOMRect(12, window.innerHeight - 150, window.innerWidth - 24, 70)
    document.body.append(card)
    await arrive()
    expect(bird()?.style.translate).toContain('158px')
    // The support button above the bird goes up with it (back-to-top.tsx): 150 − the floor's 56, over the bird's own 104.
    const room = renderHook(() => useMascotRoom())
    expect(room.result.current).toBe(198)
    // A tablet: the card is centred, short of the bird but over its bubble.
    card.getBoundingClientRect = () => new DOMRect(0, window.innerHeight - 160, window.innerWidth - 190, 80)
    await act(async () => { window.dispatchEvent(new Event('resize')) })
    await pass(200)
    expect(bird()?.style.translate).toContain('168px')
    await act(async () => { card.remove() })
    await pass(200)
    expect(bird()?.style.translate).not.toContain('168px')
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

describe('"Search" in its bubble: the bird asks, hears and searches (mascot-search.tsx)', () => {
  const asked: { url: string; body: { text: string; lang: string } }[] = []
  let reply: unknown
  const press = async () => {
    vi.stubGlobal('fetch', vi.fn(async (url: string, o: { body: string }) => { asked.push({ url, body: JSON.parse(o.body) }); if (reply instanceof Error) throw reply; return Response.json(reply) }))
    asked.length = 0
    const view = await arrive()
    fireEvent.click(button('Ask eno AI'))
    played.length = 0
    fireEvent.click(button('Search'))
    return view
  }
  const answers = (h: unknown) => act(async () => { at.hear.settle(h) })
  const home = { href: '/?category=rentals&district=d1', said: [{ en: 'Rentals', vi: 'Cho thuê' }, { en: 'District 1', vi: 'Quận 1' }], total: 12, wider: null }

  it('⛔ the text search stays shut and the microphone closed: the question, aloud, in the bubble', async () => {
    await press()
    expect(said()).toBe(words.search)
    expect(played).toEqual([MASCOT_CLIPS.en!.search])
    expect(at.hear.calls).toBe(0)
    expect(at.push).not.toHaveBeenCalled()
    expect(document.querySelector('[data-mascot-bubble=search]')?.textContent).toContain('It is not recorded.')
    for (const name of ['Say it', 'Products', 'Rentals', 'Services', 'Type instead']) expect(button(name)).toBeTruthy()
    expect(mascotSaid()).toEqual(['sign-in'])
  })
  it('"Say it": the words as they are heard, then the search by itself, then what was found', async () => {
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
    expect(document.querySelector('[data-mascot-bubble=search]')?.textContent).toContain('cheap apartment')
    expect(said()).toBe("I'm listening…") // a screen reader is not read every word back
    await answers({ words: 'cheap apartment in district 1' })
    await pass(0)
    expect(asked).toEqual([{ url: '/api/search/understand', body: { text: 'cheap apartment in district 1', lang: 'en' } }])
    expect(at.push).toHaveBeenCalledWith('/?category=rentals&district=d1')
    expect(said()).toBe('Here is what I found for Rentals, District 1.')
    expect(played.at(-1)).toBe(MASCOT_CLIPS.en!.found)
    expect(document.activeElement).toBe(button('Search again')) // the same button all along
    fireEvent.click(button('Search again'))
    expect(said()).toBe(words.search)
    expect(played.at(-1)).toBe(MASCOT_CLIPS.en!.search)
    expect(document.querySelector('[data-mascot-bubble=search]')?.textContent).not.toContain('It is not recorded.')
  })
  it('nothing there: said so, and the wider search is offered, not opened', async () => {
    reply = { ...home, total: 0, wider: { href: '/?category=rentals', said: [{ en: 'Rentals', vi: 'Cho thuê' }], total: 90 } }
    await press()
    fireEvent.click(button('Say it'))
    await answers({ words: 'x' })
    await pass(0)
    expect(said()).toBe('Nothing yet for Rentals, District 1.')
    expect(played.at(-1)).toBe(MASCOT_CLIPS.en!.none)
    expect(at.push).toHaveBeenCalledTimes(1)
    fireEvent.click(button('See Rentals'))
    expect(at.push).toHaveBeenLastCalledWith('/?category=rentals')
    expect(said()).toBe('Here is what I found for Rentals.')
  })
  it.each([
    [{ why: 'denied' }, 'The microphone is off for this site. You can type instead.'], [{ why: 'busy' }, "I can't listen right now. You can type instead."],
    [{ why: 'unheard' }, "I didn't hear anything. Say it again, or type."], [{ why: 'unsupported' }, "I can't use a microphone here. You can type instead."],
  ])('not heard (%o): one line, and both ways on', async (h, line) => {
    await press()
    fireEvent.click(button('Say it'))
    await answers(h)
    expect(said()).toBe(line)
    expect(button('Say it')).toBeTruthy()
    expect(button('Type instead')).toBeTruthy()
    expect(at.push).not.toHaveBeenCalled()
  })
  it('nothing to search for in it, no answer from the rules, an address that is not the site\'s own', async () => {
    reply = { href: null }
    await press()
    fireEvent.click(button('Say it'))
    await answers({ words: 'hello' })
    await pass(0)
    expect(said()).toBe("I didn't understand that. Say it again, or type.")
    reply = new Error('offline')
    fireEvent.click(button('Say it'))
    await answers({ words: 'sofa' })
    await pass(0)
    expect(at.push).toHaveBeenLastCalledWith('/?q=sofa')
    expect(said()).toBe('I searched for “sofa”.')
    at.push.mockClear()
    reply = { ...home, href: '//evil.example/x' }
    fireEvent.click(button('Search again'))
    fireEvent.click(button('Say it'))
    await answers({ words: 'sofa' })
    await pass(0)
    expect(at.push).not.toHaveBeenCalled()
    expect(said()).toBe("I didn't understand that. Say it again, or type.")
  })
  it('a shelf by a tap; "Type instead" opens the text search, and its sentence comes back here', async () => {
    reply = home
    await press()
    fireEvent.click(button('Products'))
    expect(at.push).toHaveBeenLastCalledWith('/?type=sell')
    expect(said()).toBe('I searched for Products.') // ⛔ not counted: no "found"
    fireEvent.click(button('Search again'))
    const field = document.createElement('input')
    field.id = 'header-search-input'
    field.getClientRects = () => [new DOMRect(0, 0, 10, 10)] as unknown as DOMRectList
    document.body.append(field)
    fireEvent.click(button('Type instead'))
    expect(document.activeElement).toBe(field)
    expect(document.querySelector('[data-mascot-bubble]')).toBeNull()
    await act(async () => { expect(giveTyped('rooms in district 1')).toBe(true) })
    await pass(0)
    expect(asked.at(-1)!.body.text).toBe('rooms in district 1')
    expect(said()).toBe('Here is what I found for Rentals, District 1.')
    expect(giveTyped('again')).toBe(false) // one sentence; the next search is the person's own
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
  it('nothing there and nothing wider: the three shelves again', async () => {
    reply = { ...home, total: 0 }
    await press()
    fireEvent.click(button('Say it'))
    await answers({ words: 'guitar' })
    await pass(0)
    for (const name of ['Products', 'Rentals', 'Services', 'Search again']) expect(button(name)).toBeTruthy()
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
    reply = { ...home, said: [...home.said, { en: '“my secret”', vi: '“my secret”' }, { en: 'up to 10,000,000 đ', vi: 'đến 10.000.000 đ' }, { en: '4,000,000 đ to 6,000,000 đ', vi: 'từ 4.000.000 đ đến 6.000.000 đ' }, { en: '2 bedrooms', vi: '2 phòng ngủ' }] }
    await press()
    fireEvent.click(button('Say it'))
    await answers({ words: 'my secret' })
    await pass(0)
    expect(said()).toBe('Here is what I found for Rentals, District 1, “my secret”, up to 10,000,000 đ, 4,000,000 đ – 6,000,000 đ, 2 bedrooms.')
    reply = new Error('offline') // the words as they are, in the plain search
    fireEvent.click(button('Search again')); fireEvent.click(button('Say it'))
    await answers({ words: 'my secret' })
    await pass(0)
    expect(said()).toBe('I searched for “my secret”.')
    expect([...at.tr].filter((s) => /secret|000/.test(s))).toEqual([])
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
    expect(document.querySelector('[data-mascot-bubble=search]')).toBeNull()
    at.user = null
    view.rerender(<MascotHelper />)
    fireEvent.click(button('Ask eno AI')); fireEvent.click(button('Search')); listening()
    fireEvent.click(button('Close the helper'))
    expect(at.hear.cancelled).toBe(1)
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
    expect(document.querySelector('[data-mascot-bubble=search]')).toBeNull()
    const main = document.createElement('main')
    main.innerHTML = '<textarea></textarea>'
    document.body.append(main)
    fireEvent.input(main.firstElementChild!, { target: { value: 'Is it free?' } })
    fireEvent.click(button('Ask eno AI'))
    fireEvent.click(button('Search'))
    expect(said()).toBe("I can help once you're done here.")
  })
  it('in Vietnamese the question is the clip\'s words; a language without clips asks in writing', async () => {
    at.lang = 'vi'
    await arrive()
    fireEvent.click(button('Hỏi eno AI'))
    fireEvent.click(button('Tìm kiếm'))
    expect(said()).toBe(SPOKEN_LINES.vi.search)
    fireEvent.click(button('Ẩn lời nhắn này'))
    cleanup()
    at.lang = 'km'
    await press()
    expect(played).toEqual([])
    expect(said()).toBe(words.search)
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

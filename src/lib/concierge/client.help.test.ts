// @vitest-environment jsdom
import { renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * ASKING FOR HELP (client.ts askForHelp) — in a browser document: the page's own path decides where the guide opens.
 * ⚠️ eno.vn's EDITION, IMPORTED AFTER THE STUB (as client.test.ts): vitest.config.ts pins 'services'.
 */
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { CONCIERGE_OPEN_EVENT, askForHelp, resetConciergeKnown, setConciergeAvailable, takePendingOpen } = await import('./client')
const { textSaved, typedTextHere, watchTypedText } = await import('./typed-text')
const { answerMascotCall, closeMascot, useMascotCalled, useMascotClosed } = await import('./mascot-visit')
describe('askForHelp — every "Ask eno AI" (owner, 2026-10-28: "opens avatar ai all across the app … the message one is fallback")', () => {
  const nav = () => ({ push: vi.fn() })
  const at = (path: string) => window.history.pushState({}, '', path)
  const opens = () => { const f = vi.fn(); window.addEventListener(CONCIERGE_OPEN_EVENT, f); return f }
  afterEach(() => { at('/'); setConciergeAvailable(false); takePendingOpen('/') })

  it('where the window may float: it opens in place, and the app does not move', async () => {
    at('/?category=teachers'); setConciergeAvailable(true)
    const n = nav(); const opened = opens()
    await askForHelp(n, 'en')
    expect(opened).toHaveBeenCalledTimes(1)
    expect(n.push).not.toHaveBeenCalled()
    window.removeEventListener(CONCIERGE_OPEN_EVENT, opened)
  })

  it('from the messenger (the inbox, a thread, the text assistant): the explorer, where the host opens it — once, within 15 s', async () => {
    for (const path of ['/messages', '/messages/abc', '/messages/ai']) {
      at(path); setConciergeAvailable(true)
      const n = nav()
      await askForHelp(n, 'en', { voiceOnly: path === '/messages/ai' })
      expect(n.push, path).toHaveBeenCalledWith('/')
      expect(takePendingOpen(path), path).toBe(false) // still where it was asked: not yet, and kept
      expect(takePendingOpen('/'), path).toBe(true)
      expect(takePendingOpen('/'), path).toBe(false)
    }
    vi.useFakeTimers()
    try {
      at('/messages'); await askForHelp(nav(), 'en')
      vi.advanceTimersByTime(16_000)
      expect(takePendingOpen('/')).toBe(false)
    } finally { vi.useRealTimers() }
  })

  it('⛔ a page being filled in (the post flow, a listing\'s edit, a teacher\'s form): the bird\'s own answer there, signed in or out, and never another page', async () => {
    for (const path of ['/post', '/vi/post', '/listings/abc/edit', '/teachers/join', '/onboard']) {
      for (const signedOut of [false, true]) {
        at(path); setConciergeAvailable(!signedOut, signedOut)
        const n = nav()
        await askForHelp(n, 'en')
        expect(n.push, path).not.toHaveBeenCalled()
        expect(renderHook(() => useMascotCalled()).result.current, path).toBe(true)
        answerMascotCall()
      }
    }
  })
  it('⛔ a half-written message (the desktop header\'s button beside a chat): the bird answers and the page stays; sent or emptied, it goes as before', async () => {
    const stop = watchTypedText()
    document.body.innerHTML = '<main><textarea></textarea></main>'
    const box = document.querySelector('textarea')!
    const write = (v: string) => { box.value = v; box.dispatchEvent(new Event('input', { bubbles: true })) }
    for (const open of [true, false]) { // the talk window's way out of the messenger, and the text assistant's
      at('/messages/abc'); setConciergeAvailable(open)
      write('Is it still')
      const n = nav()
      await askForHelp(n, 'en')
      expect(n.push).not.toHaveBeenCalled()
      expect(takePendingOpen('/')).toBe(false)
      expect(renderHook(() => useMascotCalled()).result.current).toBe(true)
      answerMascotCall()
      write('')
      await askForHelp(n, 'en')
      expect(n.push).toHaveBeenCalledTimes(1)
      takePendingOpen('/')
    }
    stop()
    document.body.replaceChildren()
  })
  it('text a form saved and keeps on screen is no longer unsent; another field\'s is, and so is a later change', () => {
    const stop = watchTypedText()
    document.body.innerHTML = '<main><input id="a"><textarea id="b"></textarea></main>'
    const write = (id: string, v: string) => { const el = document.querySelector<HTMLInputElement>(`#${id}`)!; el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })) }
    write('a', 'Minh '); write('b', 'half a bio')
    textSaved('Minh', null)
    expect(typedTextHere()).toBe(true)
    textSaved('half a bio')
    expect(typedTextHere()).toBe(false)
    write('a', 'Minh A')
    expect(typedTextHere()).toBe(true)
    stop()
    document.body.replaceChildren()
  })
  it('a page the window never floats over: the text assistant, as before', async () => {
    for (const path of ['/signin']) {
      at(path); setConciergeAvailable(true)
      const n = nav()
      await askForHelp(n, 'en')
      expect(n.push, path).toHaveBeenCalledWith('/messages/ai')
    }
  })

  it('`mayLeave` refused: no page change and no guide waiting on another page; in place the window opens all the same', async () => {
    const mayLeave = vi.fn(() => false)
    for (const [path, open] of [['/messages/abc', true], ['/messages/abc', false], ['/dashboard/settings', false]] as const) {
      at(path); setConciergeAvailable(open)
      const n = nav()
      await askForHelp(n, 'en', { mayLeave })
      expect(n.push, path).not.toHaveBeenCalled()
      expect(takePendingOpen('/'), path).toBe(false)
    }
    expect(mayLeave).toHaveBeenCalledTimes(3)
    at('/dashboard/settings'); setConciergeAvailable(true)
    const opened = opens()
    await askForHelp(nav(), 'en', { mayLeave })
    expect(opened).toHaveBeenCalledTimes(1)
    expect(mayLeave).toHaveBeenCalledTimes(3)
    window.removeEventListener(CONCIERGE_OPEN_EVENT, opened)
  })

  it('already on the text assistant\'s page: its message field, never a push to the page one is on', async () => {
    at('/messages/ai'); setConciergeAvailable(false)
    document.body.innerHTML = '<div class="chat-composer"><textarea></textarea></div>'
    const n = nav()
    await askForHelp(n, 'en')
    expect(n.push).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(document.querySelector('textarea'))
    document.body.innerHTML = ''
  })

  it('an account the guide is closed to: the text assistant — and from that assistant itself (voiceOnly), nothing', async () => {
    at('/'); setConciergeAvailable(false)
    const n = nav()
    await askForHelp(n, 'en')
    expect(n.push).toHaveBeenCalledWith('/messages/ai')
    const m = nav()
    at('/messages/ai')
    await askForHelp(m, 'en', { voiceOnly: true })
    expect(m.push).not.toHaveBeenCalled()
  })

  it('a tap before the host has looked: the host is asked NOW and its answer awaited — never the text by mistake (plan review, opus)', async () => {
    vi.resetModules()
    const c = await import('./client')
    at('/')
    const asked = vi.fn(() => { setTimeout(() => c.setConciergeAvailable(true), 30) })
    const opened = vi.fn()
    window.addEventListener(c.CONCIERGE_ASK_EVENT, asked)
    window.addEventListener(c.CONCIERGE_OPEN_EVENT, opened)
    try {
      const n = nav()
      await c.askForHelp(n, 'en')
      expect(asked).toHaveBeenCalledTimes(1)
      expect(opened).toHaveBeenCalledTimes(1)
      expect(n.push).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener(c.CONCIERGE_ASK_EVENT, asked)
      window.removeEventListener(c.CONCIERGE_OPEN_EVENT, opened)
    }
  })

  it('⛔ signed out: the bird is called, never the text chat that only asks for the sign-in (owner, 2026-12-31)', async () => {
    for (const path of ['/', '/messages', '/messages/ai', '/post']) {
      at(path); setConciergeAvailable(false, true)
      closeMascot()
      const n = nav()
      await askForHelp(n, 'en')
      expect(n.push, path).not.toHaveBeenCalled()
      expect(renderHook(() => [useMascotCalled(), useMascotClosed()]).result.current, path).toEqual([true, false])
      answerMascotCall()
    }
    resetConciergeKnown() // signed in: the account's own answer again
    setConciergeAvailable(false)
    const n = nav()
    at('/')
    await askForHelp(n, 'en')
    expect(n.push).toHaveBeenCalledWith('/messages/ai')
  })

  it('…and with no answer within 2 s: an account has the text assistant; not known who is here, the bird waits for that', async () => {
    vi.resetModules()
    const c = await import('./client')
    vi.useFakeTimers()
    try {
      at('/')
      const n = nav()
      const p = c.askForHelp(n, 'en')
      await vi.advanceTimersByTimeAsync(2_000)
      await p
      expect(n.push).not.toHaveBeenCalled()
      c.resetConciergeKnown() // the host, asking for the account it now knows
      const q = c.askForHelp(n, 'en')
      await vi.advanceTimersByTimeAsync(2_000)
      await q
      expect(n.push).toHaveBeenCalledWith('/messages/ai')
    } finally { vi.useRealTimers() }
  })

  it('⛔ after a sign-in (known reset), a tap waits for THIS account\'s answer — never the signed-out "no" (commit review, codex + opus)', async () => {
    at('/')
    setConciergeAvailable(false) // the signed-out page, or auth still loading
    resetConciergeKnown() // the host, about to ask for the account that signed in
    const opened = opens()
    const n = nav()
    const p = askForHelp(n, 'en')
    setTimeout(() => setConciergeAvailable(true), 30)
    await p
    expect(opened).toHaveBeenCalledTimes(1)
    expect(n.push).not.toHaveBeenCalled()
    window.removeEventListener(CONCIERGE_OPEN_EVENT, opened)
  })

  it('⛔ the person moved on while it waited: nothing happens (codex — a ✨ tap, then the post flow)', async () => {
    at('/')
    setConciergeAvailable(false)
    resetConciergeKnown()
    const n = nav()
    const p = askForHelp(n, 'en')
    at('/post')
    setTimeout(() => setConciergeAvailable(false), 30)
    await p
    expect(n.push).not.toHaveBeenCalled()
  })

  it('⛔ an abandoned move drops its open (commit review round 3, codex: /messages → /post → / never opens unasked)', async () => {
    at('/messages'); setConciergeAvailable(true)
    await askForHelp(nav(), 'en')
    expect(takePendingOpen('/messages')).toBe(false) // still where it was asked: kept
    expect(takePendingOpen('/post')).toBe(false) // somewhere else: dropped…
    expect(takePendingOpen('/')).toBe(false) // …so the explorer, later, does not open it
  })
})

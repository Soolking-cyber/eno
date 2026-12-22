// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'

// ── UX3 J5: the PDP composer finishes a guest's chat / offer after sign-in. Only a question they pressed Send on goes out by itself ──

vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en, t: (en: string) => en, setLang: () => {} }),
  useTr: () => (en: string) => en,
  Tr: ({ text }: { text: string }) => text,
}))
vi.mock('./listing-content', () => ({ useLocalized: (t: string) => t }))
const push = vi.hoisted(() => vi.fn())
vi.mock('next/navigation', () => ({ useRouter: () => ({ push, prefetch: vi.fn(), replace: vi.fn() }) }))
const auth = vi.hoisted(() => ({
  user: null as null | { id: string },
  loading: false,
  identityLoaded: false,
  accountType: null as string | null,
  openSignIn: vi.fn(),
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => auth }))

import { ContactComposer } from './contact-composer'
import { COMPOSE_KEY } from '@/lib/quick-contact'
import { __resetPendingIntentForTests, armIntent, readIntent, writeIntent } from '@/lib/pending-intent'

function memoryStorage() {
  const m = new Map<string, string>()
  return {
    getItem: (k: string) => (m.has(k) ? m.get(k)! : null),
    setItem: (k: string, v: string) => { m.set(k, String(v)) },
    removeItem: (k: string) => { m.delete(k) },
    clear: () => m.clear(),
    key: (i: number) => [...m.keys()][i] ?? null,
    get length() { return m.size },
  }
}

const OPENER = 'Hi! Is this still available?'
const composer = (props: Partial<React.ComponentProps<typeof ContactComposer>> = {}) =>
  render(<ContactComposer listingId="l1" listingTitle="Sofa" sellerName="An" currency="₫" price={1_000_000} negotiable {...props} />)
const signedIn = () => { auth.user = { id: 'u1' }; auth.identityLoaded = true; auth.accountType = 'individual' }
const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 0)) })

// The question sheet is a chunk asked for on the press: loaded once here, so no test waits on a busy machine's import.
beforeAll(async () => { await import('./guest-ask-sheet') }, 60_000)
beforeEach(() => {
  vi.stubGlobal('sessionStorage', memoryStorage())
  __resetPendingIntentForTests()
  auth.user = null
  auth.loading = false
  auth.identityLoaded = false
  auth.accountType = null
  auth.openSignIn.mockReset()
  push.mockReset()
  window.history.replaceState(null, '', '/listings/l1')
  Element.prototype.scrollIntoView = vi.fn()
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('the guest gates remember what was asked', () => {
  const ask = async (props: Partial<React.ComponentProps<typeof ContactComposer>> = {}) => {
    const view = composer(props)
    fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
    await screen.findByRole('dialog', { name: 'Ask An' }, { timeout: 4_000 })
    return view
  }

  it('⛔ Chat now → the questions first, no sign-in yet; Send → the "chat" gate with the question as the pending intent', async () => {
    await ask()
    expect(auth.openSignIn).not.toHaveBeenCalled()
    expect(readIntent()).toBeNull()
    expect(screen.getByRole('button', { name: OPENER }).getAttribute('aria-pressed')).toBe('true')
    fireEvent.click(screen.getByRole('button', { name: 'Can you deliver it?' }))
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    const ctx = auth.openSignIn.mock.calls[0][0]
    expect(ctx).toMatchObject({ gate: 'chat', listingTitle: 'Sofa' })
    expect(ctx.resume).toMatchObject({ kind: 'chat', payload: { listingId: 'l1', body: 'Can you deliver it?', asked: true }, path: '/listings/l1' })
    expect(readIntent()?.nonce).toBe(ctx.resume.nonce)
    expect(push).not.toHaveBeenCalled()
  })

  it('their own words win over the picked question; a home for rent gets a renter’s questions', async () => {
    await ask({ listingType: 'rent', homeRental: true, negotiable: false })
    expect(screen.getByRole('button', { name: 'How long is the lease?' })).toBeTruthy()
    fireEvent.change(screen.getByRole('textbox', { name: 'Write your own' }), { target: { value: '  Are pets allowed?  ' } })
    expect(screen.getByRole('button', { name: 'Is it still available?' }).getAttribute('aria-pressed')).toBe('false')
    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(auth.openSignIn.mock.calls[0][0].resume.payload).toEqual({ listingId: 'l1', body: 'Are pets allowed?', asked: true })
  })

  it('⛔ closed, the questions give the focus back to Chat now — also when the page loaded before sign-in was known', async () => {
    auth.loading = true
    const view = composer()
    auth.loading = false
    view.rerender(<ContactComposer listingId="l1" listingTitle="Sofa" sellerName="An" currency="₫" price={1_000_000} negotiable />)
    fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
    await screen.findByRole('dialog', { name: 'Ask An' }, { timeout: 4_000 })
    fireEvent.click(screen.getByRole('button', { name: /^Close$/ }))
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: /Chat now/ })))
  })

  it('closing the questions asks for nothing and leaves nothing behind', async () => {
    await ask()
    fireEvent.click(screen.getByRole('button', { name: /^Close$/ }))
    await settle()
    expect(auth.openSignIn).not.toHaveBeenCalled()
    expect(readIntent()).toBeNull()
    expect(screen.getByRole('button', { name: /Chat now/, hidden: true }).getAttribute('aria-busy')).not.toBe('true')
  })

  it('a teacher’s page has no questions: straight to sign-in, and its opener is not marked as asked', () => {
    composer({ listingType: 'teacher' })
    fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
    expect(auth.openSignIn.mock.calls[0][0].resume.payload).not.toHaveProperty('asked')
  })

  it('⛔ questions that take over 8 seconds to download: the tap still ends in the sign-in', () => {
    vi.useFakeTimers()
    try {
      composer()
      fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
      act(() => { vi.advanceTimersByTime(8_001) }) // no promise has settled: the download is still under way
      expect(auth.openSignIn).toHaveBeenCalledTimes(1)
      expect(auth.openSignIn.mock.calls[0][0].resume.payload).not.toHaveProperty('asked')
    } finally { vi.useRealTimers() }
  })

  it('someone signed in keeps the single tap', () => {
    signedIn()
    composer()
    fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
    expect(push).toHaveBeenCalledWith('/messages/pending')
  })

  it('"Sign in to make an offer" → the "offer" gate, no amount chosen yet', () => {
    composer()
    fireEvent.click(screen.getByRole('button', { name: /Sign in to make an offer/ }))
    expect(auth.openSignIn.mock.calls[0][0]).toMatchObject({ gate: 'offer', resume: { kind: 'offer', payload: { listingId: 'l1', offerAmount: null } } })
  })
})

describe('after sign-in, a question the guest pressed Send on goes out by itself (hub question 59)', () => {
  const asked = () => writeIntent('chat', { listingId: 'l1', body: 'Can you deliver it?', asked: true }, '/listings/l1')

  it('⛔ once, with their words, on a proven sign-in', async () => {
    asked()
    window.history.replaceState(null, '', '/listings/l1?resume=chat')
    signedIn()
    const view = composer()
    await settle()
    expect(push).toHaveBeenCalledTimes(1)
    expect(JSON.parse(sessionStorage.getItem(COMPOSE_KEY)!)).toMatchObject({ listingId: 'l1', body: 'Can you deliver it?' })
    expect(readIntent()).toBeNull()
    expect(window.location.search).toBe('')
    view.unmount()
    composer() // back on the listing: nothing left to send
    await settle()
    expect(push).toHaveBeenCalledTimes(1)
  })

  it('⛔ never without the proof, and never from another listing’s page', async () => {
    asked()
    signedIn()
    composer()
    await settle()
    expect(push).not.toHaveBeenCalled()
    cleanup()
    window.history.replaceState(null, '', '/listings/l2?resume=chat')
    composer({ listingId: 'l2' })
    await settle()
    expect(push).not.toHaveBeenCalled()
  })

  it('⛔ a tap on Chat now before the profile has loaded sends the question, not a second opener — once, and even if the profile never loads', async () => {
    asked()
    window.history.replaceState(null, '', '/listings/l1?resume=chat')
    auth.user = { id: 'u1' }
    const view = composer()
    fireEvent.click(screen.getByRole('button', { name: /Chat now/ }))
    expect(push).toHaveBeenCalledTimes(1)
    signedIn()
    view.rerender(<ContactComposer listingId="l1" listingTitle="Sofa" sellerName="An" currency="₫" price={1_000_000} negotiable />)
    await settle()
    expect(push).toHaveBeenCalledTimes(1)
    expect(JSON.parse(sessionStorage.getItem(COMPOSE_KEY)!).body).toBe('Can you deliver it?')
  })

  it('waits for a new account to finish joining', async () => {
    armIntent(asked().nonce)
    auth.user = { id: 'u1' }
    composer()
    await settle()
    expect(push).not.toHaveBeenCalled()
  })
})

describe('after sign-in, words the guest never saw wait for one tap', () => {
  it('⛔ a chat proven by the sign-in return (resume=chat in the address): the opener ready, nothing sent until "Send"', async () => {
    writeIntent('chat', { listingId: 'l1', body: 'Chào bạn! Món này còn không?' }, '/listings/l1')
    window.history.replaceState(null, '', '/listings/l1?resume=chat')
    signedIn()
    composer()
    await settle()
    expect(screen.getByText('You’re signed in — send your message?')).toBeTruthy()
    expect(screen.getByText('Chào bạn! Món này còn không?')).toBeTruthy()
    expect(push).not.toHaveBeenCalled()
    expect(sessionStorage.getItem(COMPOSE_KEY)).toBeNull()
    expect(window.location.search).toBe('') // the marker left the address
    expect(readIntent()).toBeNull() // spent
    fireEvent.click(screen.getByRole('button', { name: /^Send$/ }))
    expect(push).toHaveBeenCalledWith('/messages/pending')
    expect(JSON.parse(sessionStorage.getItem(COMPOSE_KEY)!)).toMatchObject({ listingId: 'l1', body: 'Chào bạn! Món này còn không?' })
    // The spinner is on the Send that was pressed, not on the offer row's Chat now (which only goes inert).
    expect(screen.getByRole('button', { name: /Chat now/ }).getAttribute('aria-busy')).not.toBe('true')
    expect(screen.getByRole('button', { name: /Chat now/ }).getAttribute('aria-disabled')).toBe('true')
  })

  it('an ARMED chat (signed in inside its own popup — no address marker) is finished the same way', async () => {
    const it = writeIntent('chat', { listingId: 'l1', body: OPENER }, '/listings/l1')
    armIntent(it.nonce)
    signedIn()
    composer()
    await settle()
    expect(screen.getByText('You’re signed in — send your message?')).toBeTruthy()
    expect(push).not.toHaveBeenCalled()
  })

  it('⛔ an offer from a card: the offer reopens at ITS amount (−10%), with a line saying it is their turn — not sent', async () => {
    writeIntent('offer', { listingId: 'l1', offerAmount: 900_000 }, '/listings/l1')
    window.history.replaceState(null, '', '/listings/l1?resume=offer')
    signedIn()
    composer()
    await settle()
    expect(screen.getByText('You’re signed in — check your offer, then tap Send offer.')).toBeTruthy()
    expect(document.body.textContent).toContain('−10%')
    expect(push).not.toHaveBeenCalled()
  })

  it('⛔ resume=chat with NOTHING stored (a crafted link; a magic link’s new tab): the default opener, one tap — nothing acted on', async () => {
    window.history.replaceState(null, '', '/listings/l1?resume=chat')
    signedIn()
    composer()
    await settle()
    expect(screen.getByText(OPENER)).toBeTruthy()
    expect(push).not.toHaveBeenCalled()
    expect(window.location.search).toBe('')
  })

  it('an intent nobody proved (no marker, not armed), or another listing’s, does nothing here', async () => {
    writeIntent('chat', { listingId: 'l1', body: OPENER }, '/listings/l1')
    signedIn()
    composer()
    await settle()
    expect(screen.queryByText('You’re signed in — send your message?')).toBeNull()
    cleanup()
    const other = writeIntent('chat', { listingId: 'l2', body: OPENER }, '/listings/l2')
    armIntent(other.nonce)
    composer()
    await settle()
    expect(screen.queryByText('You’re signed in — send your message?')).toBeNull()
    expect(readIntent()?.nonce).toBe(other.nonce) // still l2's, for l2's page
  })

  it('waits for the profile (identity + account type) — a new account goes through /onboard first', async () => {
    const it = writeIntent('chat', { listingId: 'l1', body: OPENER }, '/listings/l1')
    armIntent(it.nonce)
    auth.user = { id: 'u1' }
    const r = composer()
    await settle()
    expect(screen.queryByText('You’re signed in — send your message?')).toBeNull()
    auth.identityLoaded = true
    auth.accountType = 'individual'
    r.rerender(<ContactComposer listingId="l1" listingTitle="Sofa" sellerName="An" currency="₫" price={1_000_000} negotiable />)
    await settle()
    expect(screen.getByText('You’re signed in — send your message?')).toBeTruthy()
  })

  it('a guest who lands on a resume= link: the marker is removed, nothing is shown', async () => {
    window.history.replaceState(null, '', '/listings/l1?resume=chat')
    composer()
    await settle()
    expect(window.location.search).toBe('')
    expect(screen.queryByText('You’re signed in — send your message?')).toBeNull()
  })
})

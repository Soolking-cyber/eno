// @vitest-environment jsdom
import * as React from 'react'
import { afterAll, afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { LanguageProvider } from '@/context/language-context'

// ── A security check finished late still sends the email (2026-12-22) ─────────────────────────────────────
// The form asked for a token, got none, was refused, and then ignored the token that arrived a moment later.

const h = vi.hoisted(() => ({ tokens: [] as (string | undefined | Promise<string | undefined>)[], solved: null as null | (() => void), code: null as string | null }))
vi.mock('@/lib/google-identity', () => ({ googleFirstPartyEnabled: () => true }))
vi.mock('./turnstile', () => ({
  useTurnstile: (o?: { onSolved?: () => void }) => {
    h.solved = o?.onSolved ?? null
    return { getToken: async () => h.tokens.shift(), Widget: () => null, lastErrorRef: { current: h.code } }
  },
}))

import { SignInDialog } from './sign-in-dialog'

type Sent = { email: string; deliver?: string; captchaToken?: string; captchaError?: string }
let sent: Sent[] = []
let hold: Promise<void> | null = null
let refusal: { status: number; body: unknown } = { status: 403, body: { error: 'captcha_failed' } }

beforeEach(() => {
  sent = []; h.tokens = []; h.code = null; hold = null
  refusal = { status: 403, body: { error: 'captcha_failed' } }
  const m = new Map<string, string>()
  vi.stubGlobal('localStorage', { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v) }, removeItem: (k: string) => { m.delete(k) }, clear: () => m.clear(), key: () => null, length: 0 })
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (!String(url).includes('/api/auth/email-link')) return { ok: true, status: 200, json: async () => ({}) }
    const body = JSON.parse(String(init?.body)) as Sent
    sent.push(body)
    if (hold) { const w = hold; hold = null; await w }
    return body.captchaToken === 'good' ? { ok: true, status: 200, json: async () => ({ ok: true, codeLength: 6 }) } : { ok: false, status: refusal.status, json: async () => refusal.body }
  }))
})
afterEach(() => { cleanup(); vi.unstubAllGlobals() })
// input-otp's mount timers (up to 50 ms) must fire before jsdom goes away — sign-in-code-length.test.tsx.
afterAll(() => new Promise((done) => setTimeout(done, 60)))

const box = () => document.querySelector<HTMLInputElement>('input[type="email"]')!
const type = (value: string) => fireEvent.change(box(), { target: { value } })
const solve = () => act(async () => { h.solved?.() })
async function press() {
  render(<LanguageProvider initialLang="en"><SignInDialog open onOpenChange={() => {}} /></LanguageProvider>)
  fireEvent.click(screen.getByRole('button', { name: 'More options' }))
  type('lan@example.com')
  await act(async () => { fireEvent.keyDown(box(), { key: 'Enter' }) })
}

describe('email sign-in when the security check gives no token', () => {
  it('⛔ sends by itself once the check is done, with the token', async () => {
    h.tokens = [undefined, 'good']
    await press()
    expect(screen.getByText(/security check didn't complete/)).toBeTruthy()
    await solve()
    expect(sent.map((s) => [s.email, s.captchaToken])).toEqual([['lan@example.com', undefined], ['lan@example.com', 'good']])
    expect(screen.queryByText(/security check didn't complete/)).toBeNull()
  })

  it('tells the server Cloudflare\'s code, and shows it', async () => {
    h.code = '600010'; h.tokens = [undefined]
    await press()
    expect(sent[0].captchaError).toBe('600010')
    expect(screen.getByText(/\(600010\)/)).toBeTruthy()
  })

  it('an address changed since then is not mailed by itself', async () => {
    h.tokens = [undefined, 'good']
    await press()
    type('other@example.com')
    await solve()
    expect(sent).toHaveLength(1)
  })

  it('⛔ a check done while the refusal is on its way back sends too', async () => {
    let answer!: () => void
    hold = new Promise((done) => { answer = done })
    h.tokens = [undefined, 'good']
    await press()
    await solve()
    expect(sent).toHaveLength(1)
    await act(async () => { answer() })
    expect(sent.map((s) => s.captchaToken)).toEqual([undefined, 'good'])
    expect(screen.queryByText(/security check didn't complete/)).toBeNull()
  })

  it.each(['lan@example.co', ''])('⛔ an address edited to "%s" during the check is not mailed, and the button is free again', async (edited) => {
    let token!: (t: string) => void
    h.tokens = [new Promise<string>((done) => { token = done })]
    await press()
    type(edited)
    await act(async () => { token('good') })
    expect(sent).toHaveLength(0)
    type('lan@example.com')
    h.tokens = ['good']
    await act(async () => { fireEvent.keyDown(box(), { key: 'Enter' }) })
    expect(sent.map((s) => s.email)).toEqual(['lan@example.com'])
  })

  it.each([['arrives', 'good', 0], ['never arrives', undefined, 0]])('⛔ gone to "use a password" during the check: when the token %s, no email and no error there', async (_n, value, posts) => {
    let token!: (t: string | undefined) => void
    h.tokens = [new Promise<string | undefined>((done) => { token = done }), 'good']
    await press()
    fireEvent.click(screen.getByRole('button', { name: /password/i }))
    expect(document.querySelector('input[type="password"]')).not.toBeNull()
    await act(async () => { token(value) })
    await solve()
    expect(sent).toHaveLength(posts)
    expect(screen.queryByText(/security check didn't complete/)).toBeNull()
    expect(document.querySelector('input[type="password"]')).not.toBeNull()
  })

  it('⛔ a refused Resend on the code screen never sends by itself: the code being typed stays good', async () => {
    vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
    Object.defineProperty(document, 'elementFromPoint', { configurable: true, value: () => null })
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      h.tokens = ['good', undefined, 'good']
      render(<LanguageProvider initialLang="en"><SignInDialog open onOpenChange={() => {}} /></LanguageProvider>)
      fireEvent.click(screen.getByRole('button', { name: 'More options' }))
      type('lan@example.com')
      fireEvent.click(screen.getByRole('button', { name: 'Use a code' }))
      await act(async () => { fireEvent.click(screen.getByRole('button', { name: /^Send code$/ })) })
      for (let i = 0; i < 40; i++) await act(async () => { await vi.advanceTimersByTimeAsync(1000) })
      await act(async () => { fireEvent.click(screen.getByRole('button', { name: /Resend/i })) })
      expect(sent).toHaveLength(2)
      await solve()
      expect(sent).toHaveLength(2)
    } finally { vi.useRealTimers() }
  })

  it('⛔ asked for a code after a refused link: the late token sends no link, and Send code sends the code', async () => {
    h.tokens = [undefined, 'good']
    await press()
    fireEvent.click(screen.getByRole('button', { name: 'Use a code' }))
    await solve()
    expect(sent).toHaveLength(1)
    vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
    Object.defineProperty(document, 'elementFromPoint', { configurable: true, value: () => null })
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: /^Send code$/ })) })
    expect(sent.map((x) => x.deliver)).toEqual(['link', 'code'])
  })

  it('sends once, however often the widget reports', async () => {
    h.tokens = [undefined, 'good', 'good']
    await press()
    await solve(); await solve()
    expect(sent).toHaveLength(2)
  })

  it.each([['a token the server refused', 'bad', 403, { error: 'captcha_failed' }], ['another refusal', undefined, 429, { error: 'rate_limited' }]])('%s arms nothing', async (_n, token, status, body) => {
    h.tokens = [token, 'good']; refusal = { status, body }
    await press()
    await solve()
    expect(sent).toHaveLength(1)
  })
})

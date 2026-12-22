// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'

// /unsubscribe — the teacher job-match emails are their OWN list with their own words (plan review E3): never the
// weekly digest's copy, and never a one-tap re-subscribe (turning them back on is a consent to AI matching, given in the
// teacher profile, where the AI notice is shown). The digest's page is unchanged.
let query = ''
vi.mock('next/navigation', () => ({ useSearchParams: () => new URLSearchParams(query) }))
// The session only NAMES the dead link's settings button (signed out → "Sign in to email settings").
let auth: { user: { id: string } | null; loading: boolean } = { user: null, loading: false }
vi.mock('@/context/auth-context', () => ({ useAuth: () => auth }))

import { LanguageProvider } from '@/context/language-context'
import UnsubscribePage from './page'

const calls: { url: string; body: unknown }[] = []
let status = 200
beforeEach(() => {
  calls.length = 0
  status = 200
  auth = { user: null, loading: false }
  vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
    calls.push({ url, body: JSON.parse(String(init.body)) })
    return new Response(JSON.stringify(status === 200 ? { ok: true, optIn: false } : { error: 'invalid_token' }), { status })
  }))
})
afterEach(() => { cleanup(); vi.unstubAllGlobals(); Reflect.deleteProperty(navigator, 'languages') })

function open(q: string, lang: 'en' | 'vi' = 'en') {
  query = q
  // The provider's mount effect reconciles to the browser's languages: make them agree with the variant under test.
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => (lang === 'vi' ? ['vi-VN', 'vi'] : ['en-US', 'en']) })
  return render(<LanguageProvider initialLang={lang} initialViDict={{}}><UnsubscribePage /></LanguageProvider>)
}

describe('/unsubscribe — teacher job-match emails', () => {
  it('names the match emails — never the weekly digest — and unsubscribes that list only', async () => {
    const { container } = open('token=t1&list=teacher-matches')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Stop teaching-job match emails?')
    expect(container.textContent).not.toMatch(/weekly/i)
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByText('You won’t get teaching-job match emails anymore.')).toBeTruthy())
    expect(calls).toEqual([{ url: '/api/unsubscribe?token=t1&list=teacher-matches', body: { optIn: false } }])
    expect(container.textContent).not.toMatch(/weekly/i)
  })

  it('⛔ offers NO re-subscribe button — the way back is the teacher profile', async () => {
    open('token=t1&list=teacher-matches')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByRole('link', { name: 'Turn them back on in your teacher profile' })).toBeTruthy())
    expect(screen.getByRole('link', { name: 'Turn them back on in your teacher profile' }).getAttribute('href')).toBe('/teachers/edit')
    expect(screen.queryByRole('button', { name: /re-subscribe/i })).toBeNull()
    expect(calls).toHaveLength(1)
  })

  it('⚠️ a 409 retry (or no answer) is OURS: "try again" — never "invalid or expired" for a link that works (commit gate, 2026-10-09)', async () => {
    status = 409
    open('token=t1&list=teacher-matches')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByText("That didn't go through")).toBeTruthy())
    expect(screen.queryByText(/invalid or expired/)).toBeNull()
    status = 200
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.getByText('You won’t get teaching-job match emails anymore.')).toBeTruthy())
    expect(calls.map((c) => c.body)).toEqual([{ optIn: false }, { optIn: false }])
  })

  it('a dead link points to the teacher profile, not to account settings', async () => {
    status = 404
    open('token=bad&list=teacher-matches')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByText(/turn teaching-job match emails off in your teacher profile/)).toBeTruthy())
    expect(screen.getByRole('link', { name: 'Open my teacher profile' }).getAttribute('href')).toBe('/teachers/edit')
  })

  it('reads in Vietnamese on the Vietnamese variant', () => {
    open('token=t1&list=teacher-matches', 'vi')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Ngừng nhận email gợi ý việc làm giảng dạy?')
  })
})

describe('/unsubscribe — a dead digest link names the sign-in its way forward needs (UI climb 2026-11-09)', () => {
  const settings = () => screen.getByRole('link', { name: /email settings/ })
  it('signed out: "Sign in to email settings", to Settings › Notifications', () => {
    open('')
    expect(settings().textContent).toBe('Sign in to email settings')
    expect(settings().getAttribute('href')).toBe('/dashboard/settings?tab=notifications')
  })
  it('signed in, or while the session is still unknown: "Open email settings"', () => {
    auth = { user: { id: 'u1' }, loading: false }
    open('')
    expect(settings().textContent).toBe('Open email settings')
    cleanup()
    auth = { user: null, loading: true }
    open('')
    expect(settings().textContent).toBe('Open email settings')
  })
  it('in Vietnamese', () => {
    open('', 'vi')
    expect(screen.getByRole('link', { name: /cài đặt email/ }).textContent).toBe('Đăng nhập để mở cài đặt email')
  })
})

describe('/unsubscribe — the weekly digest is unchanged', () => {
  it('keeps its own copy and its re-subscribe', async () => {
    open('token=t1')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Unsubscribe from the weekly digest?')
    // What the digest holds since 2026-10-15 (src/lib/digest.ts) — not the retired "top products & moving sales".
    expect(screen.getByText(/newest apartments and teachers/)).toBeTruthy()
    // The skip link's target (sweep 2026-10-22: no <main id="main"> here, so "Skip to main content" went nowhere).
    expect(screen.getByRole('main').id).toBe('main')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Re-subscribe' })).toBeTruthy())
    expect(calls[0].url).toBe('/api/unsubscribe?token=t1')
  })
})

describe('/unsubscribe — teacher message emails (2026-10-12)', () => {
  it('names the message emails, unsubscribes that list only — and, a service notice, offers a one-tap way back', async () => {
    const { container } = open('token=t1&list=teacher-messages')
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Stop emails about new messages?')
    expect(container.textContent).not.toMatch(/weekly|job match/i)
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByText(/You won't get emails about new messages/)).toBeTruthy())
    expect(calls).toEqual([{ url: '/api/unsubscribe?token=t1&list=teacher-messages', body: { optIn: false } }])
    fireEvent.click(screen.getByRole('button', { name: 'Re-subscribe' }))
    await waitFor(() => expect(screen.getByText("We'll email you again when a message is waiting for you.")).toBeTruthy())
    expect(calls[1]).toEqual({ url: '/api/unsubscribe?token=t1&list=teacher-messages', body: { optIn: true } })
  })

  it('the reply reminders’ link (list=messages) has the same words and names its own list', async () => {
    open('token=t1&list=messages')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByText(/You won't get emails about new messages/)).toBeTruthy())
    expect(calls).toEqual([{ url: '/api/unsubscribe?token=t1&list=messages', body: { optIn: false } }])
  })

  it('⛔ mid-click it keeps this list’s own words — never the weekly digest’s (Opus, gate)', async () => {
    let release: () => void = () => {}
    vi.stubGlobal('fetch', vi.fn(() => new Promise<Response>((r) => { release = () => r(new Response('{"ok":true,"optIn":false}', { status: 200 })) })))
    const { container } = open('token=t1&list=teacher-messages')
    fireEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Saving…' })).toBeTruthy())
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Stop emails about new messages?')
    expect(container.textContent).not.toMatch(/weekly/i)
    release()
    await waitFor(() => expect(screen.getByText(/You won't get emails about new messages/)).toBeTruthy())
  })
})

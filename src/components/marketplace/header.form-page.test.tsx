// @vitest-environment jsdom
// The phone's open search on a page being filled in, as eno.vn (header.phone-search.test.tsx runs as eno.forum, which has no mascot):
// signed in, "Ask eno AI" is answered on the page by the mascot (client.ts helpStaysHere), so the search closes and the keyboard goes.
import React from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'

vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const h = vi.hoisted(() => {
  const push = vi.fn()
  const router = { push, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} }
  // English unless a test switches `language.lang` (reset in beforeEach): a Vietnamese test reads the Vietnamese copy.
  const language = { lang: 'en' as string, t: (k: string) => k, tr: (en: string, vi?: string) => (language.lang === 'vi' && vi ? vi : en), setLang: () => {} }
  const auth = { user: null as null | { id: string }, profile: null, loading: false, openSignIn: () => {} }
  const phone = { value: true }
  const pathname = { value: '/help' }
  const hidden = { value: false }
  return { push, router, language, auth, phone, pathname, hidden }
})

vi.mock('next/navigation', () => ({
  useRouter: () => h.router,
  usePathname: () => h.pathname.value,
  useSearchParams: () => new URLSearchParams(window.location.search),
}))
// The typeahead listbox is a code-split chunk and is not under test here (search-suggest.test.tsx).
vi.mock('next/dynamic', () => ({ default: () => () => null }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => h.language,
  useTr: (s: string) => s,
  Tr: ({ text }: { text?: string | null }) => <>{text}</>,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth, preloadSignIn: () => {} }))
vi.mock('./account-panel', () => ({ useAccountPanel: () => ({ open: false }) }))
vi.mock('@/lib/safe-back', () => ({ useSafeBack: () => () => {} }))
vi.mock('./notification-bell', () => ({ NotificationBell: ({ quiet }: { quiet?: boolean }) => <button type="button" aria-label="Notifications" data-quiet={quiet ? '' : undefined} /> }))
vi.mock('./app-download', () => ({ AppDownload: () => null }))
// The header's own slide, held still unless a test asks for it (the real hook only moves on scroll, which nothing here does).
vi.mock('@/hooks/use-hide-on-scroll', () => ({ useHideOnScroll: () => h.hidden.value }))
vi.mock('@/hooks/use-is-phone', () => ({ useIsPhone: () => h.phone.value }))
// The header's classes on the ✨ ride through (the real button merges them onto its own), so the phone look is pinned here.
vi.mock('./ai-concierge', () => ({
  AISearchButton: ({ className, active }: { className?: string; active?: boolean }) => <button type="button" aria-label="AI" className={className} aria-current={active ? 'page' : undefined} />,
  GuideMark: () => null,
}))

const { Header } = await import('./header')

afterEach(() => { cleanup(); window.history.pushState({}, '', '/') })

it('"Ask eno AI" closes the search, lets the field go, and leaves nothing behind for Back', async () => {
  vi.stubGlobal('fetch', vi.fn(() => new Promise(() => {})))
  window.history.pushState({}, '', '/teachers/edit')
  h.auth.user = { id: 'u1' }
  render(<Header />)
  const field = screen.getByRole('combobox')
  act(() => field.focus())
  fireEvent.click(await screen.findByRole('button', { name: 'Ask eno AI' }))
  expect(document.activeElement).not.toBe(field)
  await waitFor(() => expect(screen.queryByRole('button', { name: 'Ask eno AI' })).toBeNull())
  await waitFor(() => expect(window.history.state?.enoOverlay).toBeUndefined())
  expect(h.push).not.toHaveBeenCalled()
  expect(window.location.pathname).toBe('/teachers/edit')
})

// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const ps = vi.hoisted(() => ({
  ready: null as null | (() => void), answer: null as null | ((a: string) => void), ask: vi.fn(() => true), preload: vi.fn(), code: null as string | null,
}))
vi.mock('@/lib/preferred-source', () => ({
  askFavorite: ps.ask, preloadPreferredSource: ps.preload, takeAppCode: () => ps.code, favoriteYes: (a: string) => a !== 'ineligible',
  favoriteAppLink: (c: string) => `enovn://favorite-added?code=${c}`, GOOGLE_FAVORITES_URL: 'https://www.google.com/preferences/favorites?q=eno.vn',
  onFavoriteReady: (f: () => void) => { ps.ready = f; return () => {} }, onFavoriteAnswer: (f: (a: string) => void) => { ps.answer = f; return () => {} },
}))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
vi.mock('@/components/marketplace/localized-link', () => ({ LocalizedLink: ({ href, children, ...r }: { href: string; children: React.ReactNode }) => <a href={href} {...r}>{children}</a> }))
import { GoogleFavorites } from './google-favorites'

beforeEach(() => { vi.useFakeTimers(); ps.ask.mockReset().mockReturnValue(true); ps.preload.mockReset(); ps.code = null })
afterEach(() => { cleanup(); vi.useRealTimers() })
const control = (c: HTMLElement) => c.querySelector<HTMLElement>('button, a')!

describe('/google-favorites', () => {
  it('the button waits for Google\'s library, then asks', async () => {
    const { container } = render(<GoogleFavorites />)
    expect((control(container) as HTMLButtonElement).disabled).toBe(true)
    await act(async () => { ps.ready!() })
    await act(async () => { control(container).click() })
    expect(ps.ask).toHaveBeenCalledTimes(1)
  })
  it('⛔ never a dead button: the library that never loads, or fails at the tap, leaves Google\'s own page', async () => {
    const { container } = render(<GoogleFavorites />)
    await act(async () => { vi.advanceTimersByTime(8000) })
    expect(control(container).getAttribute('href')).toBe('https://www.google.com/preferences/favorites?q=eno.vn')
    expect(container.textContent).toContain('so the ads stay') // ⛔ that page tells us nothing: no promise
    expect(container.textContent).not.toContain('go away')
    cleanup()
    const again = render(<GoogleFavorites />)
    await act(async () => { ps.ready!() })
    ps.ask.mockReturnValue(false)
    await act(async () => { control(again.container).click() })
    expect(control(again.container).getAttribute('href')).toBe('https://www.google.com/preferences/favorites?q=eno.vn')
  })
  it('a yes: back to eno.vn; from the app, back to the app with its code', async () => {
    const { container } = render(<GoogleFavorites />)
    await act(async () => { ps.answer!('added') })
    expect(control(container).getAttribute('href')).toBe('/')
    cleanup()
    ps.code = 'c0de'
    const went = vi.fn()
    vi.stubGlobal('location', { ...window.location, assign: went })
    const app = render(<GoogleFavorites />)
    await act(async () => { ps.answer!('already') })
    expect(control(app.container).getAttribute('href')).toBe('enovn://favorite-added?code=c0de')
    expect(went).toHaveBeenCalledWith('enovn://favorite-added?code=c0de') // without a press, where the browser lets it
    vi.unstubAllGlobals()
  })
  it('not possible for this account: it says so, and the button stays for another account', async () => {
    const { container } = render(<GoogleFavorites />)
    await act(async () => { ps.ready!(); ps.answer!('ineligible') })
    expect(container.textContent).toContain('the ads stay')
    expect(control(container).tagName).toBe('BUTTON')
  })
  it('⛔ a robot never loads Google\'s code', () => {
    Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => true })
    try {
      render(<GoogleFavorites />)
      expect(ps.preload).not.toHaveBeenCalled()
    } finally {
      delete (navigator as { webdriver?: boolean }).webdriver
    }
  })
})

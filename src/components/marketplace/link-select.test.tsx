// @vitest-environment jsdom
/**
 * LinkSelect — the footer Language picker whose options are LINKS (owner "a", 2026-12-06; custom-select.tsx).
 *
 * What is defended:
 *  · THE LINKS ARE IN THE SERVER HTML while the menu is closed — the whole point (crawlers read them) — and they stay in the
 *    DOM after the menu has opened and closed (a crawler that renders the page sees them too).
 *  · A READER'S PICK IS onChange, NOT THE LINK: a plain click calls onChange once and the browser does not follow the href;
 *    a ⌘-click is left to the browser (a new tab).
 *  · IT OPENS ON PRESS ONLY: a hover leaves it closed (NavigationMenu opens on hover by default).
 *  · THE SEARCH FIELD filters the rows.
 *  · ON A PHONE the same trigger opens the bottom sheet, as CustomSelect's does.
 *  · ONE SERVER HTML for a phone and a desktop, and it hydrates without a mismatch.
 *
 * ⚠️ EXPLICIT `cleanup` — this suite runs without vitest globals.
 */
import { useState } from 'react'
import { renderToString } from 'react-dom/server'
import { hydrateRoot } from 'react-dom/client'
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { act, cleanup, configure, fireEvent, getConfig, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { LanguageProvider } from '@/context/language-context'
import { __resetBackToCloseForTests } from '@/lib/back-to-close'
import { installDrawerPolyfills, setViewport } from '@/test/drawer-env'
import { LinkSelect, type SelectOption } from './custom-select'

const asyncUtilTimeout = getConfig().asyncUtilTimeout
beforeAll(() => {
  installDrawerPolyfills()
  configure({ asyncUtilTimeout: 5_000 })
})
afterAll(() => { configure({ asyncUtilTimeout }) })
afterEach(() => {
  cleanup()
  __resetBackToCloseForTests()
  setViewport('desktop')
})

const LANGS: SelectOption[] = [
  { value: 'en', label: 'English' },
  { value: 'vi', label: 'Tiếng Việt' },
  { value: 'ko', label: '한국어' },
  { value: 'ja', label: '日本語' },
]
const HREF: Record<string, string> = { en: '/c/rentals', vi: '/vi/c/rentals', ko: '/ko/c/rentals', ja: '/ja/c/rentals' }

function Host({ onChange, initial = 'en' }: { onChange: (v: string) => void; initial?: string }) {
  const [value, setValue] = useState(initial)
  return (
    <LanguageProvider>
      <LinkSelect
        value={value}
        onChange={(v) => { onChange(v); setValue(v) }}
        options={LANGS}
        hrefOf={(v) => ({ href: HREF[v], hrefLang: v === 'vi' ? 'vi-VN' : v, lang: v })}
        label="Language"
      />
    </LanguageProvider>
  )
}

const trigger = () => screen.getByRole('button', { name: /Language/, hidden: true })
const hrefsIn = (root: ParentNode) => [...root.querySelectorAll('a[href]')].map((a) => a.getAttribute('href'))

describe('LinkSelect · the links', () => {
  it('the server HTML of the CLOSED picker holds every option as a link, with hreflang', () => {
    const html = renderToString(<Host onChange={vi.fn()} />)
    const box = document.createElement('div')
    box.innerHTML = html
    expect(hrefsIn(box)).toEqual(['/c/rentals', '/vi/c/rentals', '/ko/c/rentals', '/ja/c/rentals'])
    expect(box.querySelector('a[href="/vi/c/rentals"]')?.getAttribute('hreflang')).toBe('vi-VN')
    expect(box.querySelector('a[href="/ko/c/rentals"]')?.getAttribute('lang')).toBe('ko')
    expect(box.querySelector('a[href="/ko/c/rentals"]')?.textContent).toBe('한국어')
    // ⛔ Collapsed by CSS, never under the `hidden` attribute (e2e/ci/crawler-html.spec.ts: no word under [hidden]).
    expect([...box.querySelectorAll('a[href]')].filter((a) => a.closest('[hidden]'))).toEqual([])
    // …by the class that collapses the Content where it sits inline, in the Item (the server HTML).
    const ko = box.querySelector('a[href="/ko/c/rentals"]')
    expect(ko?.closest('[data-link-select-inline]')).not.toBeNull()
    expect(ko?.closest('[class~="in-data-link-select-inline:hidden"]')).not.toBeNull()
  })

  it('the links stay in the DOM before, during and after an open', async () => {
    render(<Host onChange={vi.fn()} />)
    await waitFor(() => expect(hrefsIn(document.body)).toHaveLength(4))
    const user = userEvent.setup()
    await user.click(trigger())
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('true'))
    expect(hrefsIn(document.body)).toHaveLength(4)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('false'))
    expect(hrefsIn(document.body)).toEqual(['/c/rentals', '/vi/c/rentals', '/ko/c/rentals', '/ja/c/rentals'])
  })
})

describe('LinkSelect · desktop', () => {
  it('a plain click on a row is a pick, not a navigation: onChange once, default prevented, the menu closes', async () => {
    const onChange = vi.fn()
    render(<Host onChange={onChange} />)
    await userEvent.setup().click(trigger())
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('true'))
    const ko = document.querySelector('a[href="/ko/c/rentals"]') as HTMLAnchorElement
    const followed = fireEvent.click(ko, { button: 0 })
    expect(followed).toBe(false)
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('ko')
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('false'))
    expect(trigger().textContent).toContain('한국어')
  })

  it('a ⌘-click is the browser\'s (a new tab): no pick, default not prevented', async () => {
    const onChange = vi.fn()
    render(<Host onChange={onChange} />)
    const ja = document.querySelector('a[href="/ja/c/rentals"]') as HTMLAnchorElement
    expect(fireEvent.click(ja, { button: 0, metaKey: true })).toBe(true)
    expect(onChange).not.toHaveBeenCalled()
  })

  it('the current language\'s row only closes', async () => {
    const onChange = vi.fn()
    render(<Host onChange={onChange} />)
    await userEvent.setup().click(trigger())
    fireEvent.click(document.querySelector('a[href="/c/rentals"]') as HTMLAnchorElement, { button: 0 })
    expect(onChange).not.toHaveBeenCalled()
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('false'))
  })

  it('a hover does not open it', async () => {
    render(<Host onChange={vi.fn()} />)
    await userEvent.setup().hover(trigger())
    await new Promise((r) => setTimeout(r, 300))
    expect(trigger().getAttribute('aria-expanded')).not.toBe('true')
  })

  it('the search field filters the rows', async () => {
    render(<Host onChange={vi.fn()} />)
    const user = userEvent.setup()
    await user.click(trigger())
    await user.type(await screen.findByPlaceholderText('Search'), 'tieng')
    const shown = () => [...document.querySelectorAll('li:not([hidden]) a[href]')].map((a) => a.textContent)
    await waitFor(() => expect(shown()).toEqual(['Tiếng Việt']))
    expect(document.activeElement).toBe(screen.getByPlaceholderText('Search'))
    await user.type(screen.getByPlaceholderText('Search'), 'zzz')
    await waitFor(() => expect(shown()).toEqual([]))
    expect(screen.getByText('No matches')).toBeTruthy()
  })
})

describe('LinkSelect · keyboard', () => {
  it('type, then Enter picks the first row shown', async () => {
    const onChange = vi.fn()
    render(<Host onChange={onChange} />)
    const user = userEvent.setup()
    await user.click(trigger())
    const input = await screen.findByPlaceholderText('Search')
    await waitFor(() => expect(document.activeElement).toBe(input))
    await user.keyboard('tieng{Enter}')
    await waitFor(() => expect(onChange).toHaveBeenCalledWith('vi'))
    expect(onChange).toHaveBeenCalledTimes(1)
  })

  it('↓ from the search goes to the first row shown, and ↓ on a row to the next', async () => {
    render(<Host onChange={vi.fn()} />)
    const user = userEvent.setup()
    await user.click(trigger())
    const input = await screen.findByPlaceholderText('Search')
    await waitFor(() => expect(document.activeElement).toBe(input))
    await user.keyboard('{ArrowDown}')
    expect(document.activeElement?.getAttribute('href')).toBe('/c/rentals')
    await user.keyboard('{ArrowDown}')
    expect(document.activeElement?.getAttribute('href')).toBe('/vi/c/rentals')
    await user.keyboard('{Enter}')
    await waitFor(() => expect(trigger().textContent).toContain('Tiếng Việt'))
  })
})

describe('LinkSelect · phone', () => {
  it('the same trigger opens the bottom sheet, and a pick there is onChange', async () => {
    setViewport('phone')
    const onChange = vi.fn()
    render(<Host onChange={onChange} />)
    const user = userEvent.setup()
    await user.click(trigger())
    const sheet = await screen.findByRole('dialog', { name: 'Language' })
    await user.click(await screen.findByRole('option', { name: '日本語' }))
    await waitFor(() => expect(onChange).toHaveBeenCalledWith('ja'))
    await waitFor(() => expect(sheet.isConnected && sheet.getAttribute('data-open') !== null).toBe(false))
  })
})

describe('LinkSelect · hydration', () => {
  it('one server HTML for a phone and a desktop, hydrated without a mismatch', async () => {
    setViewport('desktop')
    const desktopHtml = renderToString(<Host onChange={vi.fn()} />)
    setViewport('phone')
    const phoneHtml = renderToString(<Host onChange={vi.fn()} />)
    expect(phoneHtml).toBe(desktopHtml)
    const container = document.createElement('div')
    container.innerHTML = phoneHtml
    document.body.appendChild(container)
    const recoverable = vi.fn()
    const root = await act(async () => hydrateRoot(container, <Host onChange={vi.fn()} />, { onRecoverableError: recoverable }))
    expect(recoverable).not.toHaveBeenCalled()
    act(() => root.unmount())
    container.remove()
  })
})

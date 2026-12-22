// @vitest-environment jsdom
/**
 * The desktop menu's code loads on the first press (custom-select.tsx, useMenuOnPress, 2026-12-22). Until then the trigger is a plain
 * button: what a reader or a keyboard can tell must not differ from the menu's own trigger.
 */
import { readFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { useState } from 'react'
import { renderToString } from 'react-dom/server'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { installDrawerPolyfills, setViewport } from '@/test/drawer-env'

const h = vi.hoisted(() => ({ offline: false, loads: 0 }))

const T = [{ value: 'all', label: 'Any type' }, { value: 'free', label: 'Free' }, { value: 'sell', label: 'For sale' }]
const LONG = [...T, ...['Apple', 'Banana', 'Cherry', 'Date'].map((x) => ({ value: x, label: x }))]
const hrefOf = (v: string) => ({ href: `/${v}`, hrefLang: v, lang: v })

/** A fresh module each time: the menu is not loaded yet, as on a page just opened. */
async function mount(options = T, onChange: (v: string) => void = () => {}) {
  const { LanguageProvider } = await import('@/context/language-context')
  const { CustomSelect } = await import('./custom-select')
  function Host() {
    const [v, set] = useState('all')
    return <LanguageProvider><CustomSelect value={v} onChange={(x) => { onChange(x); set(x) }} options={options} label="Type" /></LanguageProvider>
  }
  return render(<Host />)
}
const trigger = () => screen.getByRole('combobox', { name: /Type/, hidden: true })
const facts = (el: Element) => Object.fromEntries(['type', 'tabindex', 'role', 'aria-expanded', 'aria-haspopup', 'aria-label', 'class'].map((a) => [a, el.getAttribute(a) ?? (a === 'tabindex' ? '0' : null)]))

beforeAll(installDrawerPolyfills)
beforeEach(() => {
  vi.resetModules()
  // doMock per test: the registry keeps one evaluated mock across resetModules, and its menu would hold the last test's contexts.
  vi.doMock('./custom-select-menu', async (original) => {
    h.loads++
    if (h.offline) throw new Error('offline')
    return original()
  })
  h.offline = false
  h.loads = 0
  setViewport('desktop')
})
afterEach(cleanup)

describe('the light trigger', () => {
  it('says and looks exactly what the menu\'s own trigger does, for all three pickers', async () => {
    const { LanguageProvider } = await import('@/context/language-context')
    const light = await import('./custom-select')
    const full = await import('./custom-select-menu')
    const p = { value: 'all', onChange: () => {}, label: 'Type', className: 'mt-1', activeClassName: 'x' }
    for (const [a, b] of [
      [<light.CustomSelect key="a" {...p} options={T} />, <full.PlainSelect key="b" {...p} options={T} />],
      [<light.CustomSelect key="a" {...p} options={LONG} />, <full.SearchableSelect key="b" {...p} options={LONG} />],
      [<light.LinkSelect key="a" {...p} options={T} hrefOf={hrefOf} />, <full.LinkSelect key="b" {...p} options={T} hrefOf={hrefOf} />],
    ]) {
      const [x, y] = [a, b].map((e) => render(<LanguageProvider>{e}</LanguageProvider>).container)
      const [bx, by] = [x, y].map((c) => c.querySelector('button')!)
      expect(facts(bx)).toEqual(facts(by))
      expect(bx.innerHTML).toBe(by.innerHTML)
      const links = (e: React.ReactElement) => [...renderToString(<LanguageProvider>{e}</LanguageProvider>).matchAll(/<a [^>]*?href="([^"]+)" hrefLang="([^"]+)" lang="([^"]+)"/g)].map((m) => m.slice(1))
      expect(links(a)).toEqual(links(b))
      cleanup()
    }
  })

  it('downloads nothing until it is hovered, focused or pressed', async () => {
    await mount()
    expect(h.loads).toBe(0)
    await userEvent.setup().hover(trigger())
    await waitFor(() => expect(h.loads).toBe(1))
    expect(trigger().getAttribute('aria-expanded')).toBe('false')
  })

  it('keyboard: an arrow opens the list, Escape closes it, and the focus is on the trigger again', async () => {
    await mount()
    const user = userEvent.setup()
    await user.tab()
    expect(document.activeElement).toBe(trigger())
    await user.keyboard('{ArrowDown}')
    await screen.findByRole('listbox')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('false'))
    await waitFor(() => expect(document.activeElement).toBe(trigger()))
  })

  it('keyboard: Enter opens the searchable list with the focus in its search field', async () => {
    await mount(LONG)
    const user = userEvent.setup()
    await user.tab()
    await user.keyboard('{Enter}')
    const input = await screen.findByPlaceholderText('Search')
    await waitFor(() => expect(document.activeElement).toBe(input))
  })

  it.each([['plain', T, 'f', 'free'], ['searchable', LONG, 'b', 'Banana']])('a letter typed on a closed %s picker jumps its value, as a native select does', async (_n, options, key, picked) => {
    const onChange = vi.fn()
    await mount(options, onChange)
    const user = userEvent.setup()
    await user.tab()
    await new Promise((r) => setTimeout(r, 100)) // the hand-over, then the primitive's own list
    await user.keyboard(key)
    await waitFor(() => expect(onChange).toHaveBeenCalledWith(picked))
    expect(document.activeElement).toBe(trigger())
    expect(trigger().getAttribute('aria-expanded')).toBe('false')
  })

  it('typing while the menu is still on its way changes nothing; it then opens', async () => {
    let arrive: (() => void) | undefined
    vi.doMock('./custom-select-menu', async (original) => { await new Promise<void>((r) => { arrive = r }); return original() })
    const onChange = vi.fn()
    await mount(LONG, onChange)
    const user = userEvent.setup()
    await user.tab()
    await user.keyboard('{Enter}ban')
    await waitFor(() => expect(arrive).toBeTypeOf('function'))
    arrive!()
    await screen.findByPlaceholderText('Search')
    expect(onChange).not.toHaveBeenCalled()
  })

  it('the language links picker opens on its first press with the search focused, and Escape gives the focus back', async () => {
    const { LanguageProvider } = await import('@/context/language-context')
    const { LinkSelect } = await import('./custom-select')
    render(<LanguageProvider><LinkSelect value="all" onChange={() => {}} options={T} label="Type" hrefOf={hrefOf} /></LanguageProvider>)
    const button = () => screen.getByRole('button', { name: /Type/, hidden: true })
    const user = userEvent.setup()
    await user.tab()
    await user.keyboard('{Enter}')
    await waitFor(() => expect(button().getAttribute('aria-expanded')).toBe('true'))
    await waitFor(() => expect(document.activeElement?.getAttribute('type')).toBe('search'))
    expect(document.querySelectorAll('a[hreflang]')).toHaveLength(3)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(button().getAttribute('aria-expanded')).toBe('false'))
    await waitFor(() => expect(document.activeElement).toBe(button()))
  })

  it('a failed download leaves a working button: the next press opens the list', async () => {
    h.offline = true
    await mount()
    const user = userEvent.setup()
    await user.click(trigger())
    await waitFor(() => expect(h.loads).toBeGreaterThan(0))
    expect(screen.queryByRole('listbox')).toBeNull()
    h.offline = false
    await user.click(trigger())
    expect(await screen.findByRole('listbox')).toBeTruthy()
  })

  it('a menu that arrives after the reader moved on does not open over them', async () => {
    let arrive: (() => void) | undefined
    vi.doMock('./custom-select-menu', async (original) => { await new Promise<void>((r) => { arrive = r }); return original() })
    await mount()
    const user = userEvent.setup()
    await user.click(trigger())
    // Safari: neither this press nor the next moves the focus, so only the press itself says the reader moved on.
    ;(document.activeElement as HTMLElement).blur()
    const other = document.body.appendChild(document.createElement('div'))
    fireEvent.pointerDown(other)
    const { loadPickerMenu } = await import('./custom-select')
    await waitFor(() => expect(arrive).toBeTypeOf('function'))
    arrive!()
    await loadPickerMenu()
    await new Promise((r) => setTimeout(r, 50))
    expect(screen.queryByRole('listbox')).toBeNull()
    other.remove()
    // …and the picker still works.
    await user.click(trigger())
    expect(await screen.findByRole('listbox')).toBeTruthy()
  })

  it('a list that grows past the search threshold after use stays closed', async () => {
    const { LanguageProvider } = await import('@/context/language-context')
    const { CustomSelect } = await import('./custom-select')
    const ui = (options: typeof T) => <LanguageProvider><CustomSelect value="all" onChange={() => {}} options={options} label="Type" /></LanguageProvider>
    const { rerender } = render(ui(T))
    const user = userEvent.setup()
    await user.click(trigger())
    await screen.findByRole('listbox')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(trigger().getAttribute('aria-expanded')).toBe('false'))
    rerender(ui(LONG))
    await waitFor(() => expect(trigger().getAttribute('aria-haspopup')).toBe('dialog'))
    await new Promise((r) => setTimeout(r, 50))
    expect(trigger().getAttribute('aria-expanded')).toBe('false')
    expect(screen.queryByRole('listbox')).toBeNull()
  })

  it('a phone opens its sheet and never downloads the desktop menu', async () => {
    setViewport('phone')
    await mount()
    await userEvent.setup().click(trigger())
    expect(await screen.findByRole('dialog', { name: 'Type' })).toBeTruthy()
    expect(h.loads).toBe(0)
  })
})

it('no file imports the menu statically (it would put ~40 KB back on every page)', () => {
  const files = execFileSync('git', ['grep', '-lE', 'custom-select-menu', '--', 'src/**/*.ts', 'src/**/*.tsx'], { encoding: 'utf8' }).trim().split('\n')
  // Multi-line, bare and re-export forms included; `import type`, `typeof import()` and `import()` are erased or lazy.
  const isStatic = (code: string) => /^\s*(?:import|export)\b(?!\s+type\b)[^'"()]*['"][^'"]*custom-select-menu['"]/m.test(code)
  expect(isStatic("import {\n  PlainSelect,\n} from './custom-select-menu'")).toBe(true)
  expect(isStatic("import './custom-select-menu'")).toBe(true)
  const bad = files.filter((f) => !/\.test\.tsx?$/.test(f) && isStatic(readFileSync(f, 'utf8')))
  expect(bad).toEqual([])
})

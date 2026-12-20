// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render, screen } from '@testing-library/react'

let path = '/'
vi.mock('next/navigation', () => ({ usePathname: () => path }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
const { AiAppsStrip } = await import('./ai-apps-strip')
afterEach(() => { cleanup(); path = '/' })

describe('the ChatGPT | Claude strip above the header (owner 2026-12-20)', () => {
  it('two halves, ChatGPT then Claude, each opening eno\'s listing in its app in a new tab', () => {
    render(<AiAppsStrip />)
    const gpt = screen.getByRole('link', { name: /^ChatGPT/ })
    const claude = screen.getByRole('link', { name: /^Claude/ })
    expect(gpt.getAttribute('href')).toBe('https://chatgpt.com/plugins/plugin_asdk_app_6af801513c608191b9422f24e65fa8b8')
    expect(claude.getAttribute('href')).toBe('https://claude.ai/directory/eno-vn')
    for (const a of [gpt, claude]) {
      expect(a.getAttribute('target')).toBe('_blank')
      expect(a.getAttribute('rel')).toBe('noopener noreferrer')
      expect(a.textContent).toMatch(/opens in a new tab/)
    }
    expect(gpt.compareDocumentPosition(claude) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
  it('⛔ says "ask eno in", never a bare "ask ChatGPT" (plain ChatGPT shows no eno listings)', () => {
    const { container } = render(<AiAppsStrip />)
    expect(container.textContent).toMatch(/ask eno in/i)
    expect(container.textContent).not.toMatch(/ask (ChatGPT|Claude)/i)
  })
  it('not drawn in the store apps, nor on task pages', () => {
    const { container } = render(<AiAppsStrip />)
    expect(container.firstElementChild?.className).toContain('[html.native_&]:hidden')
    cleanup()
    path = '/messages'
    const again = render(<AiAppsStrip />)
    expect(again.container.innerHTML).toBe('')
  })
})

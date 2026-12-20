// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render, screen } from '@testing-library/react'

let path = '/'
vi.mock('next/navigation', () => ({ usePathname: () => path }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
const { AiAppsStrip } = await import('./ai-apps-strip')
afterEach(() => { cleanup(); path = '/' })

describe('the ChatGPT | Claude strip above the header (owner 2026-12-20)', () => {
  it('the whole strip is two halves, Claude then ChatGPT (owner 2026-12-20), each opening eno\'s listing in its app in a new tab', () => {
    render(<AiAppsStrip />)
    expect(screen.getByRole('navigation', { name: 'eno in AI apps' })).toBeTruthy()
    const [claude, gpt] = screen.getAllByRole('link')
    expect(screen.getAllByRole('link')).toHaveLength(2)
    expect(gpt.getAttribute('href')).toBe('https://chatgpt.com/plugins/plugin_asdk_app_6af801513c608191b9422f24e65fa8b8')
    expect(claude.getAttribute('href')).toBe('https://claude.ai/directory/eno-vn')
    for (const a of [gpt, claude]) {
      expect(a.getAttribute('target')).toBe('_blank')
      expect(a.getAttribute('rel')).toBe('noopener noreferrer')
      expect(a.textContent).toMatch(/opens in a new tab/)
    }
    expect(claude.textContent).toMatch(/Use eno in Claude/)
    expect(gpt.textContent).toMatch(/Use eno in ChatGPT/)
  })
  it('⛔ says "eno in ChatGPT", never a bare "ask ChatGPT" (plain ChatGPT shows no eno listings)', () => {
    const { container } = render(<AiAppsStrip />)
    expect(container.textContent).toMatch(/Use eno in ChatGPT to find products, services and rentals/)
    expect(container.textContent).not.toMatch(/ask (ChatGPT|Claude)/i)
  })
  it('each half carries its app\'s mark (owner 2026-12-20: "put logos"), hidden from screen readers beside the written name', () => {
    render(<AiAppsStrip />)
    const [claude, gpt] = screen.getAllByRole('link')
    expect(claude.querySelector('svg[aria-hidden] path')?.getAttribute('d')).toMatch(/^m4\.7144/)
    expect(claude.querySelector('svg')?.getAttribute('class')).toContain('fill-[#d97757]')
    expect(gpt.querySelector('svg[aria-hidden]')?.getAttribute('viewBox')).toBe('105 105 400 400')
    expect(gpt.querySelector('svg')?.getAttribute('class')).toContain('fill-foreground')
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

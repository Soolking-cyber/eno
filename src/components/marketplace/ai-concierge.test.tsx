// @vitest-environment jsdom
/** The stationary entry stays available even when the moving one yields. */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render, screen } from '@testing-library/react'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))

import { AISearchButton, GuideMark } from './ai-concierge'

const NAME = 'AI shopping assistant'
afterEach(cleanup)

describe('GuideMark', () => {
  it('uses the mascot portrait without a separate accessible name', () => {
    const { container } = render(<GuideMark className="h-6 w-6" />)
    const face = container.querySelector<HTMLElement>('[data-guide-mark]')!
    expect(face.getAttribute('aria-hidden')).toBe('true')
    expect(face.style.backgroundImage).toContain('/avatar/eno-mark.webp')
    expect(face.classList.contains('bg-contain')).toBe(true)
  })
})

describe('AISearchButton', () => {
  it('draws the guide mark, keeps its name, and marks the AI chat as the current page', () => {
    const onClick = vi.fn()
    const { rerender } = render(<AISearchButton active={false} onClick={onClick} />)
    const btn = screen.getByRole('button', { name: NAME })
    expect(btn.querySelector('[data-guide-mark]')).toBeTruthy()
    expect(btn.getAttribute('aria-current')).toBeNull()
    btn.click()
    expect(onClick).toHaveBeenCalledTimes(1)
    rerender(<AISearchButton active onClick={onClick} />)
    expect(screen.getByRole('button', { name: NAME }).getAttribute('aria-current')).toBe('page')
  })
})

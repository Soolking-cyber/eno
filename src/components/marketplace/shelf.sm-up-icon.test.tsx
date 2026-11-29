// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { render } from '@testing-library/react'
import { renderToString } from 'react-dom/server'
import { act } from 'react'
import { SmUpIcon } from './shelf'

/**
 * ⚡ A heading icon a phone never sees is never referenced on a phone (shelf.tsx SmUpIcon, 2026-11-29). Hidden by CSS, a sprite
 * `<use>` is still fetched: three lane-title glyphs pulled the ~200 KB deferred sprite onto every phone home.
 */
const draw = () => <svg data-testid="glyph"><use href="/icons/glyphs-rest.svg#KeyRound-r" /></svg>
const atWidth = (matches: boolean) => {
  window.matchMedia = vi.fn().mockImplementation(() => ({ matches, addEventListener: vi.fn(), removeEventListener: vi.fn() })) as unknown as typeof window.matchMedia
}

describe('SmUpIcon', () => {
  it('the server sends an empty box of the icon size, with no sprite reference', () => {
    const html = renderToString(<SmUpIcon className="h-4 w-4 max-sm:hidden" draw={draw} />)
    expect(html).not.toContain('<use')
    expect(html).toContain('h-4 w-4')
  })

  it('a phone never draws it', async () => {
    atWidth(false)
    const { container } = render(<SmUpIcon className="h-4 w-4" draw={draw} />)
    await act(async () => {})
    expect(container.querySelector('use')).toBeNull()
  })

  it('from sm it is drawn after mount', async () => {
    atWidth(true)
    const { container } = render(<SmUpIcon className="h-4 w-4" draw={draw} />)
    await act(async () => {})
    expect(container.querySelector('use')?.getAttribute('href')).toContain('KeyRound-r')
  })
})

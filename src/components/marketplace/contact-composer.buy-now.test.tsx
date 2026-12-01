// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'

/**
 * "Buy now" (owner 2026-12-01, src/lib/checkout/eligibility.ts): a partner shop's item eno buys for the buyer. With `buyHref` the
 * block leads with Buy now — the FIRST `data-pdp-primary`, so the pinned bar (pdp-action-bar.tsx, querySelector) mirrors it —
 * and Chat follows as the quiet second; no offer control. Without it, nothing changes.
 */
const push = vi.fn()
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en, t: (en: string) => en, setLang: () => {} }),
  useTr: () => (en: string) => en,
  Tr: ({ text }: { text: string }) => text,
}))
vi.mock('./listing-content', () => ({ useLocalized: (t: string) => t }))
vi.mock('next/navigation', () => ({ useRouter: () => ({ push, prefetch: vi.fn(), replace: vi.fn() }) }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: null, loading: false, identityLoaded: true, accountType: null, openSignIn: vi.fn() }) }))

import { ContactComposer } from './contact-composer'

beforeEach(() => { Element.prototype.scrollIntoView = vi.fn(); push.mockReset() })
afterEach(() => { cleanup() })

const block = (props: Partial<React.ComponentProps<typeof ContactComposer>> = {}) =>
  render(<div id="contact"><ContactComposer listingId="l1" listingTitle="iPhone 17" sellerName="Hoàng Hà Mobile" currency="₫" price={25_990_000} negotiable sellerIsPartner buyHref="/buy/l1" {...props} /></div>)

describe('ContactComposer buyHref — Buy now', () => {
  it('Buy now is the page\'s primary control (first data-pdp-primary), Chat the second, and no offer control', () => {
    const { container } = block()
    const primary = container.querySelector('[data-pdp-primary]')!
    expect(primary.getAttribute('data-pdp-primary')).toBe('buy')
    expect(primary.textContent).toContain('Buy now')
    expect(container.querySelectorAll('[data-pdp-primary]')).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Chat now' })).toBeTruthy()
    expect(screen.queryByText(/Send offer/)).toBeNull()
    expect(screen.getByText('Pay by bank transfer (VietQR) · free delivery')).toBeTruthy()
  })

  it('opens the checkout', () => {
    block()
    fireEvent.click(screen.getByRole('button', { name: /Buy now/ }))
    expect(push).toHaveBeenCalledWith('/buy/l1')
  })

  it('pinned below md: one row, Chat at its word\'s width on the left (row-reverse), Buy now the rest', () => {
    block({ pinned: true })
    const buy = screen.getByRole('button', { name: /Buy now/ })
    const row = buy.parentElement!
    expect(row.className.split(' ')).toEqual(expect.arrayContaining(['max-md:flex', 'max-md:flex-row-reverse']))
    expect(buy.className).toContain('max-md:flex-1')
    expect(screen.getByRole('button', { name: 'Chat now' }).className).toContain('max-md:w-auto')
  })

  it('without buyHref the block is unchanged: Chat now is the primary', () => {
    const { container } = block({ buyHref: undefined, negotiable: false })
    expect(container.querySelector('[data-pdp-primary]')!.getAttribute('data-pdp-primary')).toBe('chat')
    expect(screen.queryByRole('button', { name: /Buy now/ })).toBeNull()
  })
})

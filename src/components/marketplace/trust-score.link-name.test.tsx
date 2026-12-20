// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render } from '@testing-library/react'

/**
 * WCAG 2.5.3 (label in name), flagged by axe 4.14 on listing pages 2026-12-20: the trust badge LINK was named "How trust works"
 * alone, so the score it shows was in no part of its name. Its name now starts with the score sentence, then the destination.
 */

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
vi.mock('@/components/ui/tooltip', () => ({ Tooltip: ({ children }: { children: React.ReactNode }) => <>{children}</> }))
vi.mock('@/components/marketplace/site-href', () => ({ useSiteHref: () => (h: string) => h }))

import { TrustScore } from './trust-score'

afterEach(cleanup)

describe('TrustScore as a link — its name contains what it shows', () => {
  for (const variant of ['mini', 'shield', 'number'] as const) {
    it(`${variant}: the score, then where the link goes`, () => {
      const { container } = render(<TrustScore score={72} variant={variant} href="/trust" />)
      const link = container.querySelector('a[href="/trust"]')!
      const name = link.getAttribute('aria-label')!
      expect(name).toMatch(/^Trust score: 72 · .+\. How trust works$/)
      // The number the badge paints is inside the name (asserted non-empty first, so an empty string cannot pass).
      const digits = link.textContent!.replace(/\D/g, '')
      expect(digits).toBe('72')
      expect(name).toContain(digits)
    })
  }

  it('without href there is no link and no link name', () => {
    const { container } = render(<TrustScore score={72} variant="mini" />)
    expect(container.querySelector('a')).toBeNull()
  })
})

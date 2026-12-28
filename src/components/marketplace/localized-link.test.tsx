// @vitest-environment jsdom
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'vi' }) }))
import { LocalizedLink } from './localized-link'

afterEach(cleanup)
const rel = (href: string, own?: string) => {
  cleanup()
  return render(<LocalizedLink href={href} rel={own}><i /></LocalizedLink>).container.querySelector('a')!.getAttribute('rel')
}

describe('LocalizedLink rel', () => {
  it('is nofollow into a filtered view or a private page, which robots.txt or noindex closes', () => {
    for (const href of ['/?category=electronics&condition=used', '/?view=map', '/disputes', '/post']) expect(rel(href), href).toBe('nofollow')
  })
  it('stays followed into a real page and off-site, and a caller\'s rel wins', () => {
    for (const href of ['/', '/c/rentals', '/guides/x', 'https://example.com/?a=1']) expect(rel(href), href).toBeNull()
    expect(rel('/?view=map', 'noopener')).toBe('noopener')
  })
})

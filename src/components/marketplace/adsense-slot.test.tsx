// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'

const h = vi.hoisted(() => ({ consent: false }))
vi.mock('@/lib/consent', () => ({ hasAdsenseConsent: () => h.consent }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ tr: (en: string) => en, lang: 'en' }) }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<object>()), IS_MARKETPLACE: true }))

const { AdSenseSlot } = await import('./adsense-slot')

beforeEach(() => {
  h.consent = false
  document.head.querySelectorAll('script[src*="adsbygoogle"]').forEach((s) => s.remove())
})
afterEach(() => cleanup())

const scripts = () => document.head.querySelectorAll('script[src*="pagead2.googlesyndication.com"]').length

describe('AdSenseSlot', () => {
  it('without the Advertising "yes" to a card naming ads: eno\'s panel, and no request to Google', async () => {
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(container.textContent).toContain('Advertise on eno.vn')
    expect(container.querySelector('aside')?.getAttribute('aria-label')).toBe('Advertisement')
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(scripts()).toBe(0)
  })

  it('with it: one labelled, fixed-size <ins> for the right unit, in test mode off eno.vn, and the tag loads once', async () => {
    h.consent = true
    const { container } = render(<><AdSenseSlot kind="feed" /><AdSenseSlot kind="inline" /></>)
    await act(async () => {})
    const ins = [...container.querySelectorAll('ins.adsbygoogle')]
    expect(ins.map((i) => i.getAttribute('data-ad-slot'))).toEqual(['9590054053', '2167246647'])
    for (const i of ins) {
      expect(i.getAttribute('data-ad-client')).toBe('ca-pub-8024177228787683')
      expect(i.getAttribute('data-adtest')).toBe('on') // jsdom's host is localhost
      expect(i.hasAttribute('data-ad-format')).toBe(false) // fixed sizes only
      expect(i.className).toMatch(/w-\[300px\] h-\[250px\]/)
    }
    expect(container.textContent).toContain('Advertisement')
    expect(scripts()).toBe(1)
  })

  it('a withdrawal takes the ad out at once', async () => {
    h.consent = true
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).not.toBeNull()
    h.consent = false
    await act(async () => { window.dispatchEvent(new CustomEvent('eno:consent')) })
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
  })

  it('is never a listing to the feed\'s own code (no data-feed-card, data-sid or .card-root)', async () => {
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('[data-feed-card], [data-sid], .card-root, a[data-card-link]')).toBeNull()
  })
})

describe('on the server', () => {
  it('only the reserved space: no words, no decision, the same fixed box', async () => {
    const { renderToStaticMarkup } = await import('react-dom/server')
    const html = renderToStaticMarkup(<AdSenseSlot kind="inline" />)
    expect(html).not.toMatch(/Advertise|Advertisement|adsbygoogle/)
    expect(html).toContain('w-[300px] h-[250px] sm:w-[336px] sm:h-[280px]')
  })
})

// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'

const h = vi.hoisted(() => ({ consent: false, native: false, sheet: false }))
vi.mock('@/lib/consent', () => ({ hasAdsenseConsent: () => h.consent, isNativeContext: () => h.native }))
vi.mock('@/lib/app-review-gates', () => ({ inAppSheetDocument: () => h.sheet }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ tr: (en: string) => en, lang: 'en' }) }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<object>()), IS_MARKETPLACE: true }))

// The tag's load state is per page (module scope): every test gets a fresh page.
async function freshSlot() {
  vi.resetModules()
  return (await import('./adsense-slot')).AdSenseSlot
}

beforeEach(() => {
  h.consent = false
  h.native = false
  h.sheet = false
  document.head.querySelectorAll('script[src*="adsbygoogle"]').forEach((s) => s.remove())
  delete window.adsbygoogle
  delete window.__enoAdsensePersonalised
})
afterEach(() => {
  cleanup()
  delete (navigator as { userAgent?: string }).userAgent // a per-test user agent (withUA) never leaks into the next test
})

const scripts = () => document.head.querySelectorAll('script[src*="pagead2.googlesyndication.com"]').length

describe('AdSenseSlot (owner 2026-11-30: "just serve everyone")', () => {
  it('without the Advertising "yes": Google\'s ad all the same, NON-personalised', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')?.getAttribute('data-ad-slot')).toBe('9590054053')
    expect(container.querySelector('[data-adsense-state="ads"]')).not.toBeNull()
    expect(container.textContent).not.toContain('Advertise on eno.vn')
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBe(1)
    expect(window.__enoAdsensePersonalised).toBe(false)
    expect(scripts()).toBe(1)
  })

  it('with it: personalised — no NPA flag; one labelled, fixed-size <ins> per unit, test mode off eno.vn, the tag once', async () => {
    h.consent = true
    const AdSenseSlot = await freshSlot()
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
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBeUndefined()
    expect(window.__enoAdsensePersonalised).toBe(true)
    expect(container.textContent).toContain('Advertisement')
    expect(scripts()).toBe(1)
  })

  it('⛔ withdrawn after this page asked for personalised ads: a new slot shows eno\'s panel until a full load', async () => {
    h.consent = true
    const AdSenseSlot = await freshSlot()
    const first = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(window.__enoAdsensePersonalised).toBe(true)
    first.unmount() // a client navigation to a page without slots, where Advertising is switched off (no reload there)
    h.consent = false
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
  })

  const withUA = (ua: string) => Object.defineProperty(navigator, 'userAgent', { configurable: true, get: () => ua })
  const APP_UA = 'Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 EnoNativeApp/1 EnoVoice/1'

  it('an app build registered with Google\'s WebView API for Ads (EnoAds/1): the same ad, never personalised', async () => {
    h.native = true
    withUA(`${APP_UA} EnoAds/1`)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).not.toBeNull()
    expect(window.adsbygoogle?.requestNonPersonalizedAds).toBe(1) // the apps force Advertising off
    expect(container.querySelector('aside')?.className).toContain('native-noads-hidden') // shown only with html.native-ads
    expect(scripts()).toBe(1)
  })

  it('⛔ a page sheet inside that app is another web view: no ad there', async () => {
    h.native = true
    h.sheet = true
    withUA(`${APP_UA} EnoAds/1`)
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(scripts()).toBe(0)
  })

  it('never in an older app build (no EnoAds/1) or the in-app browser: an empty box and no request to Google', async () => {
    h.native = true
    h.consent = true
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('aside')?.className).toContain('native-noads-hidden')
    expect(scripts()).toBe(0)
  })

  it('⛔ an automated browser (navigator.webdriver) never asks Google — invalid traffic otherwise', async () => {
    Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => true }) // jsdom has none
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(scripts()).toBe(0)
    delete (navigator as { webdriver?: boolean }).webdriver
  })

  it('eno\'s panel only when Google has no ad (unfilled)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="inline" />)
    await act(async () => {})
    const ins = container.querySelector('ins.adsbygoogle')!
    await act(async () => { ins.setAttribute('data-ad-status', 'unfilled') })
    expect(container.querySelector('ins.adsbygoogle')).toBeNull()
    expect(container.querySelector('[data-adsense-state="house"]')).not.toBeNull()
    expect(container.textContent).toContain('Advertise on eno.vn')
  })

  it('is never a listing to the feed\'s own code (no data-feed-card, data-sid or .card-root)', async () => {
    const AdSenseSlot = await freshSlot()
    const { container } = render(<AdSenseSlot kind="feed" />)
    await act(async () => {})
    expect(container.querySelector('[data-feed-card], [data-sid], .card-root, a[data-card-link]')).toBeNull()
  })
})

describe('on the server', () => {
  it('only the reserved space: no words, no decision, the same fixed box', async () => {
    const AdSenseSlot = await freshSlot()
    const { renderToStaticMarkup } = await import('react-dom/server')
    const html = renderToStaticMarkup(<AdSenseSlot kind="inline" />)
    expect(html).not.toMatch(/Advertise|Advertisement|adsbygoogle/)
    expect(html).toContain('w-[300px] h-[250px] sm:w-[336px] sm:h-[280px]')
  })
})

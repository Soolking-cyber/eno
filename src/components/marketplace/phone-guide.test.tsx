// @vitest-environment jsdom
/**
 * The phone-guide renderer (phone-guide.tsx) on real markup: a guide's JSON becomes SeoArticle's content — the sections, the
 * Sources list, bold as the hand-written pages drew it, the links — and the page's code adds only what is not words.
 */
import React from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'
import { LanguageProvider } from '@/context/language-context'

// A guide with key points (none of the sixteen has any yet), served beside the real ones.
vi.mock('@/lib/phone-guides/content', async (orig) => {
  const real = await orig<typeof import('@/lib/phone-guides/content')>()
  return {
    ...real,
    phoneGuideContent: (slug: string) => {
      const found = real.phoneGuideContent(slug === 'with-key-points' ? 'vat-refund-phone-vietnam' : slug)
      // The words only: approved pictures are carried into these same files, and have their own tests (phone-guide.pictures.test.tsx).
      const g = found && { ...found }
      if (g) delete g.images
      return slug === 'with-key-points' && g ? { ...g, keyPoints: ['A **passport** is what counts.', 'Ask at [the till](/best-place-to-buy-iphone-vietnam).', 'Keep the phone in your cabin bag.'] } : g
    },
  }
})
vi.mock('@/lib/phone-guides', async (orig) => {
  const real = await orig<typeof import('@/lib/phone-guides')>()
  const vat = real.PHONE_GUIDES.find((g) => g.slug === 'vat-refund-phone-vietnam')!
  return { ...real, PHONE_GUIDES: [...real.PHONE_GUIDES, { ...vat, slug: 'with-key-points' }] }
})
vi.mock('@/lib/expat-guides', async (orig) => {
  const real = await orig<typeof import('@/lib/expat-guides')>()
  return { ...real, guideDates: (slug: string) => real.guideDates(slug === 'with-key-points' ? 'vat-refund-phone-vietnam' : slug) }
})

// The partner shelf reads the database; here it only says which shop it was given.
vi.mock('./guide-promo', () => ({ GuidePromoShelf: ({ promo }: { promo: { shop?: string } }) => <div id="shelf" data-shop={promo.shop} /> }))

const { phoneGuideArticle, phoneGuideMetadata } = await import('./phone-guide')
const { phoneGuideContent } = await import('@/lib/phone-guides/content')

const html = (node: React.ReactNode) => renderToStaticMarkup(<LanguageProvider>{node}</LanguageProvider>)
const body = (slug: string, opts = {}) => html(<>{phoneGuideArticle(slug, opts).sections.map((s) => <section key={s.id} id={s.id}>{s.body}</section>)}</>)
const doc = (s: string) => new DOMParser().parseFromString(s, 'text/html')

describe('phoneGuideArticle — the words', () => {
  it('the JSON\'s sections in order, then the Sources list (titled in the article\'s language) — the citations from the same list', () => {
    for (const [slug, title] of [['vat-refund-phone-vietnam', 'Sources'], ['hoan-thue-vat-mua-dien-thoai', 'Nguồn tham khảo']] as const) {
      const c = phoneGuideArticle(slug)
      const g = phoneGuideContent(slug)!
      expect(c.sections.map((s) => s.id)).toEqual([...g.sections.map((s) => s.id), 'sources'])
      expect(c.sections.at(-1)!.title).toBe(title)
      expect(c.citations).toEqual(g.sources)
      const list = doc(body(slug)).querySelectorAll('#sources li a')
      expect([...list].map((a) => [a.getAttribute('href'), a.textContent, a.getAttribute('rel')])).toEqual(g.sources!.map((s) => [s.url, s.name, 'noopener nofollow']))
    }
  })

  it('`listSources: false` keeps the citations for JSON-LD and drops the visible list; a guide with no sources has neither', () => {
    const c = phoneGuideArticle('best-place-to-buy-iphone-vietnam', { listSources: false })
    expect(c.sections.map((s) => s.id)).not.toContain('sources')
    expect(c.citations?.length).toBeGreaterThan(0)
    const none = phoneGuideArticle('mua-iphone-o-dau-uy-tin')
    expect(none.sections.map((s) => s.id)).not.toContain('sources')
    expect(none).not.toHaveProperty('citations')
  })

  it('bold is a bare <strong>, except a run past 70 characters or a phrase already strong on the page: a bold span', () => {
    const long = doc(body('hoan-thue-vat-mua-dien-thoai'))
    const span = [...long.querySelectorAll('span.font-bold')].map((s) => s.textContent)
    expect(span).toEqual(['hóa đơn kiêm tờ khai hoàn thuế phải mang đúng họ tên và số hộ chiếu của người sẽ xuất cảnh'])
    expect([...long.querySelectorAll('strong')].every((s) => !s.getAttribute('class'))).toBe(true)
    const again = doc(body('mua-dien-thoai-tra-gop'))
    expect([...again.querySelectorAll('span.font-bold')].map((s) => s.textContent)).toEqual(['Phí hồ sơ', 'Bảo hiểm khoản vay'])
    const strong = [...again.querySelectorAll('strong')].map((s) => s.textContent!.trim().toLowerCase())
    expect(strong).toContain('phí hồ sơ')
    expect(new Set(strong).size).toBe(strong.length)
  })

  it('an in-site link is HereLink (followed), an outbound one OfficialLink (nofollow); "[name]" is text', () => {
    const d = doc(body('best-place-to-buy-iphone-vietnam'))
    const here = d.querySelector('a[href="/buying-a-used-iphone-vietnam"]')!
    expect(here.getAttribute('rel')).toBeNull()
    expect(here.className).toContain('text-accent-foreground')
    expect(d.querySelector('a[href="https://locate.apple.com/vn/en/sales"]')!.getAttribute('rel')).toBe('noopener nofollow')
    expect(doc(body('buying-a-used-iphone-vietnam')).body.textContent).toContain('Settings › [name] must show no Apple account')
  })

  it('the registry gives the language, the pair, the dates and Keep reading; the page\'s options pass through', () => {
    const c = phoneGuideArticle('kinh-nghiem-mua-iphone-cu', { railAfter: 'kiem-tra', jsonLd: [{ '@type': 'Dataset' }] })
    expect(c).toMatchObject({ canonical: '/kinh-nghiem-mua-iphone-cu', lang: 'vi', alternate: { lang: 'en', href: '/buying-a-used-iphone-vietnam' }, railAfter: 'kiem-tra', jsonLd: [{ '@type': 'Dataset' }] })
    expect(c.related!.every((r) => !r.href.includes('kinh-nghiem-mua-iphone-cu'))).toBe(true)
    expect(c.published).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    // ⛔ No approval: no person has reviewed the extracted text (src/lib/phone-guide-reviews.ts).
    expect(c).not.toHaveProperty('approved')
    expect(phoneGuideArticle('vat-refund-phone-vietnam')).not.toHaveProperty('ledeRow')
  })

  it('a repair guide shows its partner\'s shop under the intro; a buying guide, which has its own rail, shows none (owner 2026-12-18)', () => {
    for (const slug of ['phone-warranty-repair-vietnam', 'bao-hanh-sua-chua-dien-thoai', 'iphone-battery-replacement-vietnam', 'thay-pin-iphone-o-dau'])
      expect(doc(html(phoneGuideArticle(slug).promo)).querySelector('#shelf')!.getAttribute('data-shop'), slug).toBe('hagasmartech')
    expect(phoneGuideArticle('budget-5g-phones-vietnam')).not.toHaveProperty('promo')
    expect(phoneGuideArticle('buying-a-used-iphone-vietnam')).not.toHaveProperty('promo')
  })

  it('the VAT refund pair, whose first phone stood 11 screens down, opens with the phones (2027-01-02)', () => {
    for (const slug of ['vat-refund-phone-vietnam', 'hoan-thue-vat-mua-dien-thoai'])
      expect((phoneGuideArticle(slug).promo as React.ReactElement<{ promo: { topic?: string } }>).props.promo.topic, slug).toBe('phones')
  })

  it('key points, when a guide has them, open the lede row before the page\'s own', () => {
    const c = phoneGuideArticle('with-key-points', { ledeRow: <p id="page-row" /> })
    const d = doc(html(c.ledeRow))
    expect(d.querySelector('#key-points')!.textContent).toContain('Key points')
    expect(d.querySelectorAll('section li')).toHaveLength(3)
    expect(d.querySelector('section strong')!.textContent).toBe('passport')
    expect(d.body.lastElementChild!.id).toBe('page-row')
  })
})

describe('phoneGuideMetadata', () => {
  it('the JSON\'s title with the site name while it fits, its description, the hreflang pair', () => {
    const m = phoneGuideMetadata('vat-refund-phone-vietnam')
    expect(m.title).toMatch(/^VAT refund on a phone in Vietnam/)
    expect(m.alternates).toEqual({ canonical: '/vat-refund-phone-vietnam', languages: { en: '/vat-refund-phone-vietnam', 'vi-VN': '/hoan-thue-vat-mua-dien-thoai', 'x-default': '/vat-refund-phone-vietnam' }, types: { 'text/markdown': '/vat-refund-phone-vietnam.md' } })
    expect(String(m.description)).toMatch(/^How the Vietnamese airport VAT refund works/)
    expect(phoneGuideMetadata('best-place-to-buy-iphone-vietnam', { titleMax: 60 }).title).toBe('Best Place to Buy an iPhone in Vietnam: New or Used')
  })
})

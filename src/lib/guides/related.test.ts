import { describe, expect, it } from 'vitest'
import data from '@/generated/topic-hubs.json'
import { GUIDE_CONTENT } from './content.generated'
import { bannedWordIn, GUIDE_EXCEPTIONS } from './edition'
import { guidePath, GUIDES, liveGuides, UNLISTED_GUIDES } from './registry'
import { guideRelated, relatedCard } from './related'
import { keepReading } from '@/components/marketplace/seo-article-related'
import { topicLinks, withTopicCards, type TopicHubs } from '@/lib/topic-hubs'

// Noon after the newest date any guide carries, so a guide approved today is live here too (a fixed 1 January 2027 stopped every later one) and the result never depends on the clock.
const now = new Date(Date.parse([...GUIDES].flatMap((g) => [g.published, g.updated, g.released, g.reviewed]).filter((d): d is string => !!d).sort().at(-1)! + 'T12:00:00Z'))
const authored = (slug: string) => (GUIDE_CONTENT as unknown as Record<string, { related: string[] }>)[slug].related
const cardsOf = (slug: string, lang: 'en' | 'vi') => guideRelated(slug, lang, authored(slug), now)
/** What the page draws: the shell's own pick (seo-article.tsx). */
const shown = (slug: string, lang: 'en' | 'vi', at: Date = now) => {
  const path = guidePath({ slug, lang })
  return withTopicCards(topicLinks(path, lang)?.pinned ?? [], guideRelated(slug, lang, authored(slug), at), (rest, max) => keepReading(rest, { canonical: path }, max))
}
const all = liveGuides(now)

describe('Keep reading under a library guide', () => {
  it('a guide about homes offers guides about homes, not teaching', () => {
    const hrefs = shown('rent-prices', 'en').map((r) => r.href)
    expect(hrefs.length).toBe(6)
    expect(hrefs.filter((h) => h.startsWith('/teach-in-vietnam'))).toEqual([])
    expect(hrefs).toContain('/hcmc-rent-check')
    // A tenant's guide: none of the landlords' ones.
    expect(hrefs.join(' ')).not.toMatch(/rent-your-apartment|renting-to-foreigners/)
    expect(shown('renting-to-foreigners-ho-chi-minh-city', 'en').map((r) => r.href)).toContain('/guides/rent-your-apartment-to-foreigners-ho-chi-minh-city')
  })

  it('the sights guides offer each other, and nothing about teaching', () => {
    const hrefs = shown('van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua', 'vi').map((r) => r.href)
    expect(hrefs).toContain('/huong-dan/thanh-dia-my-son-gia-ve-cach-di')
    expect(hrefs).toContain('/huong-dan/dia-dao-cu-chi-gia-ve-cach-di')
  })

  it('a phone guide offers phones, not TVs or laptops from the same subject', () => {
    const hrefs = shown('samsung-galaxy-s26-ultra-colors', 'en').map((r) => r.href)
    expect(hrefs.join(' ')).not.toMatch(/tv-|laptop|macbook/)
    expect(hrefs).toContain('/samsung-galaxy-buying-guide-vietnam')
  })

  it('the public holidays guide offers places to go on them', () => {
    expect(shown('ngay-nghi-le-viet-nam-2027-tet', 'vi').map((r) => r.href)).toContain('/huong-dan/dia-dao-cu-chi-gia-ve-cach-di')
  })

  it('the rent check is only on the guides about rents in Ho Chi Minh City', () => {
    const tool = (slug: string, lang: 'en' | 'vi') => shown(slug, lang).some((r) => r.href.endsWith('/hcmc-rent-check'))
    expect(tool('gia-thue-can-ho-quan-12-tphcm', 'vi')).toBe(true)
    expect(tool('ho-chi-minh-city-districts', 'en')).toBe(true)
    for (const slug of ['renting-an-apartment-in-hanoi', 'house-for-rent-in-da-nang', 'apartment-for-rent-in-tay-ho', 'what-is-a-lease']) expect(tool(slug, 'en'), slug).toBe(false)
  })

  it('every guide has a next step in its own language, never itself, a hidden guide, a tour, or one with an edition exception', () => {
    for (const g of all) {
      const self = guidePath(g)
      const cards = shown(g.slug, g.lang)
      expect(cards.length, self).toBeGreaterThanOrEqual(2)
      expect(cards.length, self).toBeLessThanOrEqual(6)
      expect(new Set(cards.map((c) => c.href)).size, self).toBe(cards.length)
      for (const c of cards) {
        expect(c.href, self).not.toBe(self)
        expect(c.label && c.blurb, `${self} → ${c.href}`).toBeTruthy()
        const slug = c.href.split('/').pop()!
        expect(UNLISTED_GUIDES.has(slug), `${self} → ${c.href}`).toBe(false)
        expect(GUIDE_EXCEPTIONS.has(slug), `${self} → ${c.href}`).toBe(false)
        expect(c.href, self).not.toMatch(/(?:^|[/-])tours?(?:-|$)/)
        expect(bannedWordIn([c.label, c.blurb]), `${self} → ${c.href}`).toBeNull()
        if (g.lang === 'vi') expect(c.href, self).not.toMatch(/^\/(?:guides|teach-in-vietnam|c\/)/)
        else expect(c.href, self).not.toMatch(/^\/(?:huong-dan|vi)\//)
      }
    }
  })

  it('no candidate is a tour or an exception guide on any day, for any page that picks from them (the folder copies too)', () => {
    const later = new Date('2099-01-01T00:00:00Z')
    for (const g of liveGuides(later)) {
      for (const c of guideRelated(g.slug, g.lang, [...authored(g.slug), 'son-doong-tours', [...GUIDE_EXCEPTIONS.keys()][0]], later)) {
        const slug = c.href.split('/').pop()!
        expect(slug, g.slug).not.toMatch(/(?:^|-)(?:tours?|itinerary|lich-trinh)(?:-|$)/)
        expect(GUIDE_EXCEPTIONS.has(slug), `${g.slug} → ${c.href}`).toBe(false)
      }
    }
  })

  it('a teaching guide keeps the list picked for it', () => {
    const slug = all.find((g) => g.lang === 'en' && authored(g.slug).length > 2 && (data as TopicHubs).en?.teachers.pages.some((p) => p.path === guidePath(g)))!.slug
    expect(cardsOf(slug, 'en').map((r) => r.href)).toEqual(authored(slug).map((s) => `/teach-in-vietnam/${s}`))
  })

  it('every page a subject names has a card, or is not live or hidden on purpose', () => {
    const missing = Object.values(data as TopicHubs).flatMap((set) => Object.values(set ?? {}).flatMap((h) => h.pages.map((p) => p.path))).filter((p) => !relatedCard(p, now))
    expect(missing).toEqual([])
  })
})

import * as React from 'react'
import { renderToString } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'

/**
 * The lane under a guide's intro (owner 2026-12-09): its heading names the product or the shop "on eno.vn" in the page's
 * language, See all opens the shop or the listings, and an action (teacher profile, posting free) sits under it. The shelf
 * and the cards are stubbed — the lane's own words and links are under test.
 */
let LANG = 'en'
const MT: Record<string, Record<string, string>> = {
  ja: { 'Check out {name} on eno.vn': 'eno.vnで{name}をチェック' }, // keeps the slot
  ko: { 'Check out {name} on eno.vn': 'eno.vn에서 확인하세요' }, // lost the slot
}
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: LANG, tr: (en: string, vi?: string) => (LANG === 'vi' && vi != null ? vi : MT[LANG]?.[en] ?? en) }),
}))
vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn() }) }))
vi.mock('./listing-card', () => ({ ListingCard: ({ listing }: { listing: { id: string } }) => <i data-card={listing.id} /> }))
vi.mock('./shelf', () => ({
  LANE_CARD_W: '', LANE_CARD_SIZES: '', LANE_HEAD: 3,
  Shelf: ({ title, seeAllHref, look, children }: { title: string; seeAllHref: string; look: string; children: React.ReactNode }) => (
    <section data-look={look}><h2>{title}</h2><a data-see-all="" href={seeAllHref} />{children}</section>
  ),
}))

// vitest runs as the SERVICES edition, where the `/vi` pilot is off; put the marketplace's lists in front.
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const m = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...m, localizedHref: (href: string, variant: string) => m.localizedHref(href, variant, { live: m.VI_PREFIX_PATHS, retired: [] }) }
})

import { GuidePromoLane } from './guide-promo-lane'
import type { SerializedListingCard } from '@/lib/types'

const cards = ['a', 'b', 'c', 'd'].map((id) => ({ id, sellerId: 's' }) as unknown as SerializedListingCard)
const render = (el: React.ReactElement, lang = 'en') => {
  LANG = lang
  const html = renderToString(el).replace(/<!-- -->/g, '').replace(/&amp;/g, '&')
  LANG = 'en'
  return html
}
const heading = (html: string) => html.match(/<h2>(.*?)<\/h2>/)?.[1] ?? html.match(/<a [^>]*>(.*?)<\/a>/)?.[1] ?? null

describe('GuidePromoLane', () => {
  it("a partner's shop: \"Check out {name} on eno.vn\", filled after translation, English when the slot was lost", () => {
    const lane = <GuidePromoLane cards={cards} shop="Saigon Cribs" seeAll="/saigoncribs" />
    expect(heading(render(lane))).toBe('Check out Saigon Cribs on eno.vn')
    expect(heading(render(lane, 'vi'))).toBe('Xem Saigon Cribs trên eno.vn')
    expect(heading(render(lane, 'ja'))).toBe('eno.vnでSaigon Cribsをチェック')
    expect(heading(render(lane, 'ko'))).toBe('Check out Saigon Cribs on eno.vn')
    expect(render(lane)).toContain('href="/saigoncribs"')
  })

  it("a name's $& prints as typed (a replacer function, not a pattern)", () => {
    expect(heading(render(<GuidePromoLane cards={cards} shop="A$&B" seeAll="/x" />))).toBe('Check out A$&B on eno.vn')
  })

  it("is the home page's lane, every card drawn", () => {
    const html = render(<GuidePromoLane cards={cards} topic="homes" seeAll="/c/rentals/ho-chi-minh-city" />)
    expect(html).toContain('data-look="lane"')
    expect(html.match(/data-card=/g)).toHaveLength(4)
    expect(heading(html)).toBe('Homes for rent on eno.vn')
  })

  it("See all stays in the reader's language: the /vi twin on a Vietnamese guide (2026-12-14)", () => {
    const lane = <GuidePromoLane cards={cards} topic="phones" seeAll="/?category=electronics&subcategory=phones-tablets&brand=samsung" />
    expect(render(lane, 'vi')).toContain('href="/vi?category=electronics&subcategory=phones-tablets&brand=samsung"')
    expect(render(lane)).toContain('href="/?category=electronics&subcategory=phones-tablets&brand=samsung"')
  })

  it("a vehicle-hire See all opens the Vietnamese page on a Vietnamese guide: those pages are pairs, not /vi twins (2026-12-20)", () => {
    for (const [topic, en, vi] of [['motorbike-rental', '/motorbike-rental-ho-chi-minh-city', '/thue-xe-may-tphcm'], ['car-rental', '/car-rental-ho-chi-minh-city', '/thue-xe-tu-lai-tphcm']] as const) {
      const lane = <GuidePromoLane cards={cards} topic={topic} seeAll={en} />
      expect(render(lane, 'vi')).toContain(`href="${vi}"`)
      expect(render(lane)).toContain(`href="${en}"`)
    }
  })

  it('the row at the end of a guide has its own heading, so the page never says one twice', () => {
    const lane = <GuidePromoLane cards={cards} topic="homes" seeAll="/c/rentals/ho-chi-minh-city" more />
    expect(heading(render(lane))).toBe('More from eno.vn')
    expect(heading(render(lane, 'vi'))).toBe('Xem thêm từ eno.vn')
  })

  it('a teaching guide: the jobs, and a free teacher profile under them', () => {
    const html = render(<GuidePromoLane cards={cards} topic="teaching-jobs" seeAll="/?category=jobs&subcategory=teaching" action="join" />)
    expect(heading(html)).toBe('English teaching jobs on eno.vn')
    expect(html).toMatch(/href="\/teachers\/join"[^>]*>Create your free teacher profile</)
  })

  it('no cards: the name and the way in, and the action, never an empty row', () => {
    const shop = render(<GuidePromoLane cards={[]} shop="Evisa Saigon" seeAll="/evisasaigon" />)
    expect(shop).not.toContain('data-look')
    expect(shop).toMatch(/href="\/evisasaigon"[^>]*>Check out Evisa Saigon on eno.vn</)
    const post = render(<GuidePromoLane cards={[]} topic="goods" seeAll="/" action="post" />, 'vi')
    expect(post).toMatch(/href="\/post"[^>]*>Đăng tin miễn phí</)
  })
})

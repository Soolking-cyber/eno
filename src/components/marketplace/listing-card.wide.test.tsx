// @vitest-environment jsdom
/**
 * ⛔ THE WIDE PHONE CARD (owner-approved 2026-11-14, cook r06 rentals-a — listing-card.tsx `wide`; /c/rentals and the rentals feed,
 * one column of large square cards below `sm`). What the card prints, pinned at the component:
 *   · every class `wide` adds is `max-sm:` or sits on an element that is `sm:hidden`, so from `sm` the card is the grid card;
 *   · ⛔ since build 8 (owner-approved 2026-11-15, cook r08 rentals) the body is ONE column of three lines on every card (card-text.ts
 *     WIDE_BODY): the price row (28px, WIDE_PRICE_ROW), the title, the info line — no slot after the price any more;
 *   · the photo's top is one band (`data-photo-top`, a grid): status top-left — the badge, and a non-sponsored partner's "Official
 *     partner" plate (owner-approved 2026-11-15 (build 7), cook r07 rentals) — the plate taking the band's second row; the copy
 *     it replaces steps down below `sm` only. (The availability-check chip that sat top-right went with the feature, 2026-11-25:
 *     no card carries one now.);
 *   · the figure is 22/28 (WIDE_PRICE) and its unit 16 regular ink-3 (WIDE_UNIT) on a phone;
 *   · the title is the body role in ink; the info line 14/20 shows the freshness; the pips show; the heart's plate grows;
 *   · ⛔ since 2026-12-20 (owner-approved, the 10/10 hub's question 43) a home whose payload carries two stored facts shows the
 *     facts line in the title line's place below sm, the title still the heading, the link's name and the photo's alt;
 *   · without `wide` the card renders none of it (the two-up card is untouched).
 * The card's own rules are the subject; what it pulls in is stubbed (listing-card.a4.test.tsx's harness).
 */
import React from 'react'
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { DESK_FACTS, DESK_TITLE_OFF, WIDE_BODY, WIDE_FACTS, WIDE_META, WIDE_PRICE, WIDE_PRICE_ROW, WIDE_TITLE, WIDE_TITLE_OFF, WIDE_UNIT } from '@/lib/card-text'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }) }))
vi.mock('next/dynamic', () => ({ default: () => () => null }))
vi.mock('next/image', () => ({
  // eslint-disable-next-line jsx-a11y/alt-text
  default: ({ fill: _f, priority: _p, unoptimized: _u, quality: _q, fetchPriority: _fp, ...rest }: Record<string, unknown>) => <img {...(rest as React.ImgHTMLAttributes<HTMLImageElement>)} />,
}))
vi.mock('@/components/ui/icons', () => {
  const Icon = (props: React.SVGProps<SVGSVGElement>) => <svg {...props} />
  return { Heart: Icon, Building2: Icon, MapPin: Icon, MessageCircle: Icon, Tag: Icon, Play: Icon, ArrowRight: Icon }
})
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', t: (k: string) => k, tr: (en: string) => en }),
  useTr: (s: string) => s,
}))
vi.mock('./listing-content', () => ({
  useLocalized: (title: string) => title,
  PostedAgo: () => <time data-posted-ago="" />,
}))
vi.mock('@/lib/lang-pinned', () => ({ localizedHref: (href: string) => href }))
vi.mock('@/context/favorites-context', () => ({
  useFavoriteMarks: () => ({ isFavorite: () => false, toggle: vi.fn(), savedDelta: () => 0 }),
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: null, loading: false, openSignIn: vi.fn() }) }))
vi.mock('@/hooks/use-mounted', () => ({ useMounted: () => true }))
vi.mock('@/components/marketplace/owner-edit-button', () => ({ OwnerEditButton: () => null }))
vi.mock('./partner-badge', () => ({
  PartnerBadge: ({ onPhoto, className }: { onPhoto?: boolean; className?: string }) => (
    <span data-partner-badge={onPhoto ? 'photo' : 'plate'} className={className} />
  ),
}))
vi.mock('./image-mark', () => ({ ImageMark: () => null }))
vi.mock('./card-badges', () => ({ CardBadges: ({ className }: { className?: string }) => <span data-card-badges="" className={className} /> }))
vi.mock('./price', () => ({
  Price: ({ price, className, approxClassName, unitClassName }: { price: number; className?: string; approxClassName?: string; unitClassName?: string }) => (
    <span data-price="" data-class={className ?? ''} data-approx-class={approxClassName ?? ''} data-unit-class={unitClassName ?? ''}>{price}</span>
  ),
}))
vi.mock('./category-icons', () => ({ CategoryIcon: () => null }))
vi.mock('@/lib/quick-contact', () => ({ stashQuickCompose: () => false }))

import { ListingCard } from './listing-card'

const HOME = {
  id: 'l1',
  title: 'Duplex 20 m²',
  titleVi: null,
  titleI18n: null,
  images: ['https://picsum.photos/seed/a/400', 'https://picsum.photos/seed/b/400'],
  video: null,
  price: 3_790_000,
  prevPrice: null,
  currency: '₫',
  priceUnit: 'VND/month',
  listingType: 'rent',
  location: 'Binh Thuy Ward, Binh Thuy',
  city: 'Cần Thơ',
  lat: null,
  lng: null,
  condition: null,
  savedCount: 0,
  negotiable: false,
  isPartnerBooking: false,
  sellerId: 'cm-member-seller',
  subcategorySlug: 'apartment-rental',
  seller: { trustScore: 80, isBusiness: false, officialPartner: false },
  category: { icon: 'home', slug: 'rentals' },
  postedAt: '2026-11-13T00:00:00.000Z',
  brandSlug: null,
  model: null,
} as unknown as SerializedListingCard

const card = (patch: Record<string, unknown> = {}, wide = true) => {
  const { container } = render(<ListingCard listing={{ ...HOME, ...patch } as SerializedListingCard} onOpen={vi.fn()} wide={wide} />)
  return container
}
const body = (c: HTMLElement) => c.querySelector('[data-card-root] > div:last-child') as HTMLElement
const band = (c: HTMLElement) => c.querySelector('[data-rail-media] [data-photo-top]') as HTMLElement | null
const tokens = (el: Element | null) => (el?.getAttribute('class') ?? '').split(/\s+/).filter(Boolean)
/** Every class a wide card ADDS must be phone-only — `max-sm:` — or live on an element that is `sm:hidden`. */
const phoneOnly = (cls: string[]) => cls.filter((t) => !t.startsWith('max-sm:'))

afterEach(cleanup)

describe('ListingCard wide — the text block', () => {
  it('the body is the WIDE_BODY column on a phone; every class it adds is max-sm:', () => {
    const wide = tokens(body(card()))
    const plain = tokens(body(card({}, false)))
    expect(wide).toEqual(expect.arrayContaining(WIDE_BODY.split(' ')))
    expect(phoneOnly(wide.filter((t) => !plain.includes(t)))).toEqual([])
  })

  // ⛔ Build 8 (owner-approved 2026-11-15, cook r08 rentals): one fixed text order on every card, the price row 28px, no slot.
  it('three lines in one order on every card — the price row (28px on a phone), the title, the info line — and no slot', () => {
    for (const patch of [{}, { subcategorySlug: 'motorbike-rental' }, { seller: { trustScore: 90, isBusiness: true, officialPartner: true } }]) {
      const b = body(card(patch))
      const kids = [...b.children]
      expect(kids).toHaveLength(3)
      expect(kids[0].querySelector('[data-price]')).not.toBeNull()
      expect(tokens(kids[0])).toEqual(expect.arrayContaining(WIDE_PRICE_ROW.split(' ')))
      expect(kids[1].getAttribute('role')).toBe('heading') // the title: a level-3 heading for assistive tech, not an <h3> tag (2026-11-19)
      expect(kids[1].getAttribute('aria-level')).toBe('3')
      expect(kids[2]).toBe(b.lastElementChild)
      expect(b.querySelector('[data-trust-slot]')).toBeNull()
      expect(b.querySelector('[data-rental-check-toggle]')).toBeNull()
      cleanup()
    }
    expect(WIDE_PRICE_ROW.split(' ').every((t) => t.startsWith('max-sm:'))).toBe(true)
  })

  // The renters' availability check was removed on 2026-11-25: a home keeps its band (so the badge keeps clear of the heart),
  // with the badge alone in it.
  it('a home (no partner): no availability check anywhere; the band holds the badge alone', () => {
    const c = card()
    expect(c.querySelector('[data-rental-check-toggle]')).toBeNull()
    expect([...band(c)!.children].map((k) => k.getAttribute('data-card-badges') != null ? 'badge' : k.tagName)).toEqual(['badge'])
  })

  // ⛔ Since build 7 (owner-approved 2026-11-15, cook r07 rentals): trust is the photo's plate.
  it('a partner where the check does not apply (vehicle hire): no check, "Official partner" is the photo plate (sm:hidden); the info line\'s marks step down below sm', () => {
    const c = card({ subcategorySlug: 'motorbike-rental', seller: { trustScore: 90, isBusiness: true, officialPartner: true } })
    expect(c.querySelector('[data-rental-check-toggle]')).toBeNull()
    const plate = band(c)!.querySelector('[data-partner-badge="photo"]')!
    expect(tokens(plate)).toEqual(expect.arrayContaining(['col-span-2', 'sm:hidden']))
    const meta = body(c).lastElementChild!
    // The WHOLE badge steps down below sm (its wrapper), so its role="img" name is not announced beside the plate's.
    expect(tokens(meta.querySelector('[data-partner-badge="plate"]')!.parentElement)).toEqual(expect.arrayContaining(['contents', 'max-sm:hidden']))
    const name = [...meta.querySelectorAll('.sr-only')].find((e) => e.textContent?.trim() === 'Official partner')!
    expect(tokens(name)).toContain('max-sm:hidden')
  })

  it('a partner home: status left, the plate the band\'s next row (DOM: badge, plate), no check', () => {
    const c = card({ urgent: true, seller: { trustScore: 90, isBusiness: true, officialPartner: true } })
    const kids = [...band(c)!.children]
    expect(kids.map((k) => k.getAttribute('data-card-badges') != null ? 'badge' : k.getAttribute('data-partner-badge'))).toEqual(['badge', 'photo'])
    expect(c.querySelector('[data-rental-check-toggle]')).toBeNull()
    expect(tokens(body(c).lastElementChild!.querySelector('[data-partner-badge="plate"]')!.parentElement)).toEqual(expect.arrayContaining(['contents', 'max-sm:hidden']))
  })

  it('the band is ONE grid on the photo: inset to the 12px edge and 12px left of the heart on a phone; from sm the badge\'s old box', () => {
    const c = card({ urgent: true, seller: { trustScore: 90, isBusiness: true, officialPartner: true } })
    const b = band(c)!
    expect(tokens(b)).toEqual(expect.arrayContaining(['pointer-events-none', 'absolute', 'grid', 'grid-cols-[minmax(0,1fr)_auto]', 'items-start', 'gap-y-2.5', 'left-2', 'right-11', 'top-2', 'max-sm:left-3', 'max-sm:right-15', 'max-sm:top-3', 'max-sm:gap-x-2']))
    // From sm a column gap would narrow the badge: phone-only.
    expect(tokens(b)).not.toContain('gap-x-2')
    expect(tokens(b.firstElementChild)).toContain('max-w-full')
    // No plate (a sponsored car hire): no band, the badge alone, as on every card.
    cleanup()
    const plain = card({ subcategorySlug: 'car-rental', isSponsored: true, seller: { trustScore: 90, isBusiness: true, officialPartner: true } })
    expect(band(plain)).toBeNull()
    expect(plain.querySelector('[data-partner-badge="photo"]')).toBeNull()
    expect(tokens(plain.querySelector('[data-card-badges]'))).toEqual(expect.arrayContaining(['absolute', 'max-sm:left-3', 'max-sm:top-3']))
  })

  it('the price: the figure 22/28 and its unit 16 regular ink-3 on a phone, the ≈$ at 14/20; a word price keeps 17/22; the plain card passes none', () => {
    const wide = card().querySelector('[data-price]')!
    expect(wide.getAttribute('data-class')!.split(' ')).toEqual(expect.arrayContaining(['text-t-price', WIDE_PRICE]))
    expect(wide.getAttribute('data-unit-class')).toBe(WIDE_UNIT)
    expect(WIDE_UNIT.split(' ').every((t) => t.startsWith('max-sm:'))).toBe(true)
    expect((wide.getAttribute('data-approx-class') ?? '').split(' ')).toContain('max-sm:text-sm')
    cleanup()
    expect(card({ price: 0 }).querySelector('[data-price]')!.getAttribute('data-class')).toBe('text-t-price')
    cleanup()
    const plain = card({}, false).querySelector('[data-price]')!
    expect(plain.getAttribute('data-class')).toBe('text-t-price')
    expect(plain.getAttribute('data-unit-class')).toBe('')
    expect((plain.getAttribute('data-approx-class') ?? '').split(' ')).not.toContain('max-sm:text-sm')
  })

  it('the title: the body role in ink; the info line 14/20 with the freshness shown', () => {
    const c = card()
    expect(tokens(c.querySelector('[role="heading"]'))).toEqual(expect.arrayContaining(WIDE_TITLE.split(' ')))
    const meta = body(c).lastElementChild!
    expect(tokens(meta)).toEqual(expect.arrayContaining(WIDE_META.split(' ')))
    const time = meta.querySelector('[data-posted-ago]')!.parentElement!
    expect(tokens(time)).toEqual(expect.arrayContaining(['hidden', 'sm:inline', 'max-sm:inline']))
  })
})

/**
 * ⛔ THE FACTS LINE IN THE TITLE'S PLACE (owner-approved 2026-12-20, hub question 43 — src/lib/home-facts.ts, card-text.ts
 * WIDE_FACTS): where the payload carries two stored facts at least (`homeFacts`), the visible line under the price is the facts
 * line; the seller's title stays the card's heading (screen-reader only), the link's name and the photo's alt.
 */
describe('ListingCard wide — the facts line in the title line\'s place', () => {
  const FACTS = { homeFacts: { beds: '2', baths: '2', area: 70 } }

  it('"2 bedrooms · 2 bathrooms · 70 m²" under the price; the title steps out of view, still the level-3 heading', () => {
    const c = card(FACTS)
    const kids = [...body(c).children]
    expect(kids).toHaveLength(4)
    expect(kids[1].getAttribute('role')).toBe('heading')
    expect(kids[1].textContent).toBe('Duplex 20 m²')
    expect(tokens(kids[1])).toEqual(expect.arrayContaining([...WIDE_TITLE.split(' '), WIDE_TITLE_OFF]))
    expect(WIDE_TITLE_OFF).toBe('sr-only')
    const line = kids[2]
    expect(line.hasAttribute('data-home-facts')).toBe(true)
    expect(line.textContent).toBe('2 bedrooms · 2 bathrooms · 70 m²')
    expect(tokens(line)).toEqual(WIDE_FACTS.split(' '))
    expect(tokens(line)).not.toContain('sm:hidden') // at every width since 2026-12-23 (hub question 63)
    expect(line.getAttribute('aria-hidden')).toBeNull()
    expect(kids[3]).toBe(body(c).lastElementChild)
  })

  it('the seller\'s title still names the link and the photo — never the facts', () => {
    const c = card(FACTS)
    expect(c.querySelector('a[data-card-link]')!.getAttribute('aria-label')).toBe('Duplex 20 m²')
    for (const img of c.querySelectorAll('[data-rail-media] img')) expect(img.getAttribute('alt') ?? '').toContain('Duplex 20 m²')
    expect(c.querySelector('a[data-card-link]')!.textContent).not.toContain('bedroom')
  })

  it('the listing page\'s words: Studio, one and many, the area grouped', () => {
    expect(card({ homeFacts: { beds: '0', baths: '1', area: 35 } }).querySelector('[data-home-facts]')!.textContent).toBe('Studio · 1 bathroom · 35 m²')
    cleanup()
    expect(card({ homeFacts: { beds: '1', area: 20 } }).querySelector('[data-home-facts]')!.textContent).toBe('1 bedroom · 20 m²')
    cleanup()
    expect(card({ homeFacts: { beds: '6+', baths: '6+', area: 1250 } }).querySelector('[data-home-facts]')!.textContent).toBe('6+ bedrooms · 6+ bathrooms · 1,250 m²')
    cleanup()
    expect(card({ homeFacts: { baths: '2', area: 48.5 } }).querySelector('[data-home-facts]')!.textContent).toBe('2 bathrooms · 48.5 m²')
  })

  it('FEWER THAN TWO FACTS: the payload carries none, and the title line is exactly as before', () => {
    const c = card()
    expect(c.querySelector('[data-home-facts]')).toBeNull()
    expect(tokens(c.querySelector('[role="heading"]'))).not.toContain(WIDE_TITLE_OFF)
    expect([...body(c).children]).toHaveLength(3)
  })

  it('the two-up card never draws it, facts or not', () => {
    const c = card(FACTS, false)
    expect(c.querySelector('[data-home-facts]')).toBeNull()
    expect(tokens(c.querySelector('[role="heading"]'))).not.toContain(WIDE_TITLE_OFF)
  })
})

describe('ListingCard wide — the photo', () => {
  it('two or more photos: the COLLAGE replaces the strip and its pips on a phone (owner 2026-11-24, hub round 17); badges and the heart grow and inset to it', () => {
    const c = card()
    const collage = c.querySelector('[data-card-collage]')!
    expect(collage, 'the collage').not.toBeNull()
    expect(tokens(collage)).toContain('sm:hidden')
    expect(collage.querySelectorAll('img')).toHaveLength(2)
    // Every tile described as the strip's slides are: an empty alt counts as missing for Seobility (crawl 6, 2026-11-25).
    expect([...collage.querySelectorAll('img')].map((i) => i.getAttribute('alt'))).toEqual([expect.stringMatching(/ — 1\/2$/), expect.stringMatching(/ — 2\/2$/)])
    expect(tokens(c.querySelector('[data-card-strip]'))).toContain('max-sm:hidden')
    expect(tokens(c.querySelector('[data-rail-media]'))).toContain('max-sm:aspect-auto')
    const pips = c.querySelector('[data-rail-media] > div.card-pips')!
    expect(tokens(pips)).toContain('max-sm:hidden')
    expect(tokens(band(c))).toEqual(expect.arrayContaining(['max-sm:left-3', 'max-sm:top-3']))
    const heart = c.querySelector('button[aria-label="Save listing"]')!
    expect(tokens(heart)).toContain('max-sm:size-11')
    expect(tokens(heart.querySelector('svg'))).toContain('max-sm:size-6')
  })
})

describe('ListingCard without `wide` — the two-up card is untouched', () => {
  it('a partner on the two-up card: no photo plate, the info line\'s shield and name at every width, the 17/22 figure', () => {
    const c = card({ seller: { trustScore: 90, isBusiness: true, officialPartner: true } }, false)
    expect(c.querySelector('[data-partner-badge="photo"]')).toBeNull()
    expect(tokens(c.querySelector('[data-partner-badge="plate"]'))).not.toContain('max-sm:hidden')
    expect(c.querySelector('[data-price]')!.getAttribute('data-class')).toBe('text-t-price')
  })

  it('no photo band and no slot, no check chip (removed 2026-11-25), pips phone-hidden, the time sm-only, no wide class anywhere', () => {
    const c = card({}, false)
    expect(c.querySelector('[data-trust-slot]')).toBeNull()
    expect(band(c)).toBeNull()
    expect(c.querySelectorAll('[data-rental-check-toggle]')).toHaveLength(0)
    expect(tokens(c.querySelector('[data-rail-media] > div.card-pips'))).toContain('max-sm:hidden')
    const html = c.innerHTML
    for (const t of [...WIDE_BODY.split(' '), ...WIDE_TITLE.split(' '), ...WIDE_PRICE_ROW.split(' '), 'max-sm:size-11', 'max-sm:size-6', 'max-sm:inline', 'max-sm:left-3', 'max-sm:right-15']) {
      expect(html, t).not.toContain(` ${t}"`)
      expect(html, t).not.toContain(` ${t} `)
    }
  })
})

describe('ListingCard wide — one photo keeps the one large photo (no collage)', () => {
  it('a single photo: no collage, the strip shows at every width', () => {
    const c = card({ images: ['https://picsum.photos/seed/a/400'] })
    expect(c.querySelector('[data-card-collage]')).toBeNull()
    expect(tokens(c.querySelector('[data-card-strip]'))).not.toContain('max-sm:hidden')
  })
})

describe('ListingCard without `wide` — never a collage', () => {
  it('the two-up card keeps its strip', () => {
    const c = card({}, false)
    expect(c.querySelector('[data-card-collage]')).toBeNull()
  })
})

/** ⛔ THE HOME PAGE'S RENTALS ROW ON A COMPUTER (owner-approved 2026-12-25, hub question 84 — card-text.ts DESK_FACTS). */
describe('the facts line on the home page row (`deskFacts`)', () => {
  const draw = (props: { deskFacts?: boolean }, facts?: SerializedListingCard['homeFacts']) => render(
    <ListingCard listing={{ ...HOME, ...(facts ? { homeFacts: facts } : {}) } as SerializedListingCard} onOpen={vi.fn()} lane {...props} />,
  ).container
  const FACTS = { beds: '1', baths: '1', area: 64 }
  it('from lg the facts take the title line; below it the title stays, and it is the heading at every width', () => {
    const c = draw({ deskFacts: true }, FACTS)
    const line = c.querySelector('[data-home-facts]')!
    expect(line.textContent!.replace(/\u00a0/g, ' ')).toBe('1 bedroom · 1 bathroom · 64 m²')
    expect(line.className).toBe(DESK_FACTS)
    expect(DESK_FACTS).toContain('max-lg:hidden')
    const title = c.querySelector('[role="heading"]')!
    expect(title.className).toContain(DESK_TITLE_OFF)
    expect(title.className.split(' ')).not.toContain('sr-only')
  })
  it('a rental without two facts, and every other row, keeps its title', () => {
    for (const c of [draw({ deskFacts: true }), draw({}, FACTS)]) {
      expect(c.querySelector('[data-home-facts]')).toBeNull()
      expect(c.querySelector('[role="heading"]')!.className).not.toContain(DESK_TITLE_OFF)
    }
  })
})

import { cache } from 'react'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { LISTING_CARD_SELECT, serializeListingCard } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { provinceWhere } from '@/lib/province-match'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { PARTNER_STRIP, stripHref } from '@/lib/partner-strip'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import type { GuidePromo as Promo, PromoTopic } from '@/lib/guides/promo'
import { GuidePromoLane } from './guide-promo-lane'

/**
 * THE GUIDE'S OWN PRODUCT OR SERVICE, RIGHT UNDER ITS INTRO (owner 2026-12-09) — what src/lib/guides/promo.ts decided, read from
 * the listings and drawn as the home page's lane (GuidePromoLane): a heading naming it "on eno.vn", a See all, one swipeable row.
 *
 * ⚠️ THE SAME LISTINGS EVERY PUBLIC SURFACE SHOWS: `scopedListingWhere` over a live, verified predicate, so a hidden desk, a held
 * licence or a takedown never reaches a guide (the rail's own warning, seo-listing-rail.tsx). The order is the explorer's
 * (`rankScore`), so the lane and its See all open on the same first cards.
 * ⚠️ A THIN TOPIC IS LEFT OUT, A SHOP IS NOT: below four cards a topic lane reads as an empty marketplace (SeoListingRail's
 * `minCount`), so the article opens as before; a partner's shop shows what it has, down to one card, and with none its name
 * and the link still say the shop is here.
 */

/** A row the lane may show: live and checked. */
const LIVE = { verified: true, status: 'active' } as const
/**
 * ⛔ NO e-VISA LISTING IN A GUIDE'S LANE (Opus gate 2026-12-09). The e-Visa subcategory is live on eno.vn for third parties
 * (CLAUDE.md, owner 2026-10-14), but the guides carry no visa words outside the Evisa Saigon pair (src/lib/guides/edition.ts),
 * and a card title is words on the guide. Every lane leaves `services/visa-legal` out; the eno.vn-wide `latest` lane leaves out
 * `legal-permits` too, and none shows a visa run (`tickets-travel/visa-runs`, not offered for posting on eno.vn). The Evisa Saigon lane keeps its permits: a work permit and a TRC are what the owner allowed it to name.
 */
const NO_VISA = ['visa-legal', 'visa-runs']
const NO_PAPERS = [...NO_VISA, 'legal-permits']
const HCMC = provinceWhere('Hồ Chí Minh')

type TopicRead = { where: object; seeAll: string; teachers?: boolean }

/** Each topic's listings and the page its See all opens — an indexed hub where one exists, else the feed narrowed the way
 *  seoBrowseHref writes it (`/?category=…&subcategory=…`, followed nofollow: a query string on the self-canonical `/`). */
const TOPICS: Record<PromoTopic, TopicRead> = {
  homes: { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [HCMC] }, seeAll: '/c/rentals/ho-chi-minh-city' },
  'homes-hanoi': { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [provinceWhere('Hà Nội')] }, seeAll: '/c/rentals/hanoi' },
  'homes-danang': { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [provinceWhere('Đà Nẵng')] }, seeAll: '/c/rentals/da-nang' },
  cars: { where: { category: { slug: 'vehicles' }, subcategorySlug: 'car' }, seeAll: '/?category=vehicles&subcategory=car' },
  motorbikes: { where: { category: { slug: 'vehicles' }, subcategorySlug: 'motorbike' }, seeAll: '/?category=vehicles&subcategory=motorbike' },
  'motorbike-rental': { where: { category: { slug: 'rentals' }, subcategorySlug: 'motorbike-rental', AND: [HCMC] }, seeAll: '/motorbike-rental-ho-chi-minh-city' },
  'car-rental': { where: { category: { slug: 'rentals' }, subcategorySlug: 'car-rental', AND: [HCMC] }, seeAll: '/car-rental-ho-chi-minh-city' },
  phones: { where: { category: { slug: 'electronics' }, subcategorySlug: 'phones-tablets' }, seeAll: '/?category=electronics&subcategory=phones-tablets' },
  laptops: { where: { category: { slug: 'electronics' }, subcategorySlug: 'laptops-pcs' }, seeAll: '/?category=electronics&subcategory=laptops-pcs' },
  screens: { where: { category: { slug: 'electronics' }, subcategorySlug: 'tv-monitors' }, seeAll: '/?category=electronics&subcategory=tv-monitors' },
  furniture: { where: { category: { slug: 'furniture-appliances' } }, seeAll: '/c/furniture-appliances' },
  kitchen: { where: { category: { slug: 'furniture-appliances' }, subcategorySlug: 'kitchenware' }, seeAll: '/?category=furniture-appliances&subcategory=kitchenware' },
  fashion: { where: { category: { slug: 'fashion-beauty' } }, seeAll: '/c/fashion-beauty' },
  cleaning: { where: { category: { slug: 'services' }, subcategorySlug: 'cleaning' }, seeAll: '/?category=services&subcategory=cleaning' },
  tours: { where: { category: { slug: 'tickets-travel' }, subcategorySlug: 'tours' }, seeAll: '/?category=tickets-travel&subcategory=tours' },
  esim: { where: { category: { slug: 'services' }, subcategorySlug: 'esim' }, seeAll: '/?category=services&subcategory=esim' },
  'teaching-jobs': { where: { category: { slug: 'jobs' }, subcategorySlug: 'teaching' }, seeAll: '/?category=jobs&subcategory=teaching' },
  teachers: { where: { category: { slug: TEACHERS_CATEGORY_SLUG } }, seeAll: '/c/teachers', teachers: true },
  latest: { where: {}, seeAll: '/' },
}

/** Cards per lane: three screens of a phone lane, one and a half of a desktop row. */
const TAKE = 12
/** Below this a topic lane is left out (the header). */
const TOPIC_FLOOR = 4

/** The shop's seller: an eno-run partner by its id, every other partner by its handle. */
async function shopSeller(handle: string): Promise<string | null> {
  const p = PARTNER_STRIP.find((x) => x.handle === handle)
  if (p?.enoRunSellerId) return p.enoRunSellerId
  const row = await db.handle.findUnique({ where: { handle }, select: { sellerId: true } })
  return row?.sellerId ?? null
}

const readCards = cache(async (key: string, where: object, teachers: boolean) => {
  const out = key === 'topic:latest' ? NO_PAPERS : NO_VISA
  const rows = await db.listing.findMany({
    // `subcategorySlug` may be null (a row filed on its category alone): a bare `notIn` would drop those rows too in SQL.
    where: await scopedListingWhere({ AND: [{ ...LIVE, ...where }, { OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: out } }] }] }, teachers ? { teachers: true } : undefined),
    select: LISTING_CARD_SELECT,
    orderBy: [{ rankScore: 'desc' }, { id: 'desc' }],
    take: TAKE,
  })
  return localizeListingTitles(rows.map(serializeListingCard))
})

type LaneProps = Omit<React.ComponentProps<typeof GuidePromoLane>, 'className'>

/** What the lane shows, or null for no lane. Reads only: the JSX is built outside the try (react-hooks/error-boundaries). */
async function loadPromo(promo: Promo): Promise<LaneProps | null> {
  try {
    if (promo.shop) {
      const partner = PARTNER_STRIP.find((x) => x.handle === promo.shop)
      if (!partner) return null
      const sellerId = await shopSeller(partner.handle)
      const cards = sellerId ? await readCards(`shop:${partner.handle}`, { sellerId }, false) : []
      return { cards, shop: partner.name, seeAll: stripHref(partner), action: promo.action }
    }
    if (!promo.topic) return null
    const t = TOPICS[promo.topic]
    const cards = await readCards(`topic:${promo.topic}`, t.where, !!t.teachers)
    // A thin topic: no lane, but an action still has its place (posting free is the product on a "where to sell" guide).
    if (cards.length < TOPIC_FLOOR) return promo.action ? { cards: [], topic: promo.topic, seeAll: t.seeAll, action: promo.action } : null
    return { cards, topic: promo.topic, seeAll: t.seeAll, action: promo.action }
  } catch (e) {
    // No database (a build) or an outage: the article opens as it did before the lane. Said in the log, so a lane that never
    // shows (a predicate the database refuses) is found there rather than by its absence (Opus gate 2026-12-09).
    // Not at build: no database there by design, and every prerendered guide would say so.
    if (process.env.NEXT_PHASE !== 'phase-production-build') console.error('[guide-promo] read failed', promo.shop ?? promo.topic, (e as Error)?.message ?? e)
    return null
  }
}

export async function GuidePromoShelf({ promo, className }: { promo: Promo; className?: string }) {
  const lane = await loadPromo(promo)
  return lane ? <GuidePromoLane {...lane} className={className} /> : null
}

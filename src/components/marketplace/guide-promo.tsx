import { cache } from 'react'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { LISTING_CARD_SELECT, serializeListingCard } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { provinceWhere } from '@/lib/province-match'
import { attrWhere } from '@/lib/attr-match'
import { districtMatchWhere } from '@/lib/district-match'
import { DISTRICTS } from './listings-explorer.constants'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { PARTNER_STRIP, stripHref } from '@/lib/partner-strip'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { guidePromo, titleKind, varied, type GuidePick, type GuidePromo as Promo, type PromoTopic } from '@/lib/guides/promo'
import { liveKind, liveLineArm, liveSentence, typicalBand, type LiveFact, type LiveSubject } from '@/lib/guides/live-line'
import { districtScopeForSlug } from '@/lib/district-slug'
import { districtLabel } from '@/lib/district-canonical'
import { rentalsPlaceLabel } from '@/app/[lang]/c/[category]/category-copy'
import { isIndexableCount } from '@/lib/index-floor'
import { rentalSizePageForSlug, rentalSizeWhere } from '@/lib/rental-size-pages'
import { guideModel, modelHubPath, modelPageName, modelPagePath, modelPagesWhere } from '@/lib/model-pages'
import { SALE_LISTING_TYPE } from '@/lib/price-stat'
import { GuidePromoLane } from './guide-promo-lane'

/**
 * THE GUIDE'S OWN PRODUCT OR SERVICE, RIGHT UNDER ITS INTRO (owner 2026-12-09) — what src/lib/guides/promo.ts decided, read from
 * the listings and drawn as the home page's lane (GuidePromoLane): a heading naming it "on eno.vn", a See all, one swipeable row.
 *
 * ⚠️ THE SAME LISTINGS EVERY PUBLIC SURFACE SHOWS: `scopedListingWhere` over a live, verified predicate, so a hidden desk, a held
 * licence or a takedown never reaches a guide (the rail's own warning, seo-listing-rail.tsx). The order is the explorer's
 * (`rankScore`), one of each kind first (`varied`), so a lane is never one handset twelve times.
 * ⚠️ A THIN TOPIC IS LEFT OUT, A SHOP IS NOT: below four cards a topic lane reads as an empty marketplace (SeoListingRail's
 * `minCount`), so the article opens as before; a partner's shop shows what it has, down to one card, and with none its name
 * and the link still say the shop is here.
 */

/** A row the lane may show: live and checked. */
const LIVE = { verified: true, status: 'active' } as const
/**
 * ⛔ NO e-VISA LISTING IN A GUIDE'S LANE (Opus gate 2026-12-09). The e-Visa subcategory is live on eno.vn for third parties
 * (CLAUDE.md, owner 2026-10-14), but the guides carry no visa words outside the Evisa Saigon pair (src/lib/guides/edition.ts),
 * and a card title is words on the guide. Every lane leaves `services/visa-legal` out, and none shows a visa run (`tickets-travel/visa-runs`, not offered for posting on eno.vn). The Evisa Saigon lane keeps its permits: a work permit and a TRC are what the owner allowed it to name.
 */
const NO_VISA = ['visa-legal', 'visa-runs']
const HCMC = provinceWhere('Hồ Chí Minh')

type TopicRead = { where: object; seeAll: string; teachers?: boolean; not?: readonly string[]; city?: object; bySub?: boolean }

const has = (word: string) => ({ title: { contains: word, mode: 'insensitive' as const } })
/**
 * ⛔ WHAT SITS ON THE PHONES SHELF AND IS NOT A PHONE (2026-12-14): the aisle is "Phones & tablets", and importers file a spare
 * screen, a keyboard and a child's watch phone there. A lane headed "Phones" leaves them out by title; a tablet guide would
 * need its own topic. Listings keep their place in search.
 */
const NOT_PHONES = ['screen model', 'keyboard', 'kidsphone', 'kids ', "kids'", 'ipad', 'tablet', 'matepad', ' pad ', 'galaxy tab']
const TV_TITLE = [{ title: { contains: ' TV' } }, { title: { startsWith: 'TV ' } }, has('tivi')]
/** Second-hand goods, for a "where to sell used items" guide, which opened on teaching jobs and water parks. Not vehicles: the
 *  cars rank first and fill the row. */
const GOODS = ['electronics', 'furniture-appliances', 'fashion-beauty', 'baby-kids', 'sports', 'hobbies-sports', 'books-stationery', 'moving-sale']

/** Each topic's listings and the page its See all opens — an indexed hub where one exists, else the feed narrowed the way
 *  seoBrowseHref writes it (`/?category=…&subcategory=…`, followed nofollow: a query string on the self-canonical `/`). */
const TOPICS: Record<PromoTopic, TopicRead> = {
  homes: { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [HCMC] }, seeAll: '/c/rentals/ho-chi-minh-city' },
  'homes-hanoi': { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [provinceWhere('Hà Nội')] }, seeAll: '/c/rentals/hanoi' },
  'homes-danang': { where: { category: { slug: 'rentals' }, subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] }, AND: [provinceWhere('Đà Nẵng')] }, seeAll: '/c/rentals/da-nang' },
  cars: { where: { category: { slug: 'vehicles' }, subcategorySlug: 'car' }, seeAll: '/?category=vehicles&subcategory=car' },
  motorbikes: { where: { category: { slug: 'vehicles' }, subcategorySlug: 'motorbike' }, seeAll: '/?category=vehicles&subcategory=motorbike' },
  // Electric ones too: a VinFast scooter is filed under its own aisle.
  'motorbike-rental': { where: { category: { slug: 'rentals' }, subcategorySlug: { in: ['motorbike-rental', 'ebike-rental'] } }, city: HCMC, seeAll: '/motorbike-rental-ho-chi-minh-city' },
  'car-rental': { where: { category: { slug: 'rentals' }, subcategorySlug: 'car-rental' }, city: HCMC, seeAll: '/car-rental-ho-chi-minh-city' },
  phones: { where: { category: { slug: 'electronics' }, subcategorySlug: 'phones-tablets' }, not: NOT_PHONES, seeAll: '/?category=electronics&subcategory=phones-tablets' },
  laptops: { where: { category: { slug: 'electronics' }, subcategorySlug: 'laptops-pcs' }, seeAll: '/?category=electronics&subcategory=laptops-pcs' },
  // One aisle, two things: a TV remote guide showed computer monitors. The title says which — " TV" with its space, because
  // LG prints "27UP600K-W.ATV" on its monitors.
  tvs: { where: { category: { slug: 'electronics' }, subcategorySlug: 'tv-monitors', OR: TV_TITLE }, seeAll: '/?category=electronics&subcategory=tv-monitors&q=TV' },
  monitors: { where: { category: { slug: 'electronics' }, subcategorySlug: 'tv-monitors', NOT: { OR: TV_TITLE } }, seeAll: '/?category=electronics&subcategory=tv-monitors' },
  furniture: { where: { category: { slug: 'furniture-appliances' } }, seeAll: '/c/furniture-appliances' },
  kitchen: { where: { category: { slug: 'furniture-appliances' }, subcategorySlug: 'kitchenware' }, seeAll: '/?category=furniture-appliances&subcategory=kitchenware' },
  fashion: { where: { category: { slug: 'fashion-beauty' } }, seeAll: '/c/fashion-beauty' },
  cleaning: { where: { category: { slug: 'services' }, subcategorySlug: 'cleaning' }, seeAll: '/?category=services&subcategory=cleaning' },
  tours: { where: { category: { slug: 'tickets-travel' }, subcategorySlug: 'tours' }, seeAll: '/?category=tickets-travel&subcategory=tours' },
  esim: { where: { category: { slug: 'services' }, subcategorySlug: 'esim' }, seeAll: '/?category=services&subcategory=esim' },
  'teaching-jobs': { where: { category: { slug: 'jobs' }, subcategorySlug: 'teaching' }, seeAll: '/?category=jobs&subcategory=teaching' },
  teachers: { where: { category: { slug: TEACHERS_CATEGORY_SLUG } }, seeAll: '/c/teachers', teachers: true },
  goods: { where: { listingType: 'sell', condition: 'used', category: { slug: { in: GOODS } } }, bySub: true, seeAll: '/?type=sell&condition=used' },
}

/** A pick's clauses, on top of its topic's. */
function pickWhere(t: TopicRead, p: GuidePick): object {
  const and: object[] = []
  const city = p.city === 'hanoi' ? provinceWhere('Hà Nội') : t.city
  if (city) and.push(city)
  if (p.brand) and.push({ brandSlug: p.brand })
  if (p.line) and.push({ model: { startsWith: p.line } })
  if (p.priceMin !== undefined || p.priceMax !== undefined) and.push({ currency: '₫', price: { gte: p.priceMin ?? 1, lte: p.priceMax } })
  if (p.word) and.push(has(p.word))
  if (p.sub) and.push({ subcategorySlug: p.sub })
  if (p.district) {
    const match = DISTRICTS.find((x) => x.slug === p.district)?.match
    // ⛔ An unknown key matches nothing, never everything (district-slug.ts): the lane goes on to its next pick.
    and.push(match ? districtMatchWhere(match) : { id: { in: [] } })
  }
  for (const [k, v] of Object.entries(p.attrs ?? {})) and.push(attrWhere(k, v))
  for (const n of t.not ?? []) and.push({ NOT: has(n) })
  return and.length ? { AND: [t.where, ...and] } : t.where
}

/** The pick's own See all: the explorer narrowed the same way, so the arrow opens more of what the lane shows. */
function pickHref(t: TopicRead, p: GuidePick): string {
  if (!Object.keys(p).length) return t.seeAll
  const w = t.where as { category?: { slug?: string }; subcategorySlug?: string | { in: string[] } }
  const q = new URLSearchParams()
  if (typeof w.category?.slug === 'string') q.set('category', w.category.slug)
  const sub = p.sub ?? (typeof w.subcategorySlug === 'string' ? w.subcategorySlug : w.subcategorySlug?.in[0])
  if (sub) q.set('subcategory', sub)
  if (p.brand) q.set('brand', p.brand)
  if (p.line) q.set('line', p.line)
  if (p.priceMin) q.set('priceMin', String(p.priceMin))
  if (p.priceMax) q.set('priceMax', String(p.priceMax))
  if (p.word) q.set('q', p.word)
  if (p.district) q.set('district', p.district)
  for (const [k, v] of Object.entries(p.attrs ?? {})) q.set(`attr_${k}`, v)
  if (p.city === 'hanoi') q.set('province', '01')
  else if (t.city) q.set('province', '79')
  return `/?${q.toString()}`
}

/**
 * The price page a device guide's reader compares on (A08, 2026-12-15): the model the pick names, else the hub. Both languages'
 * addresses, because the lane knows the page's language and this read does not. None while no price page is published.
 * ⛔ THE MODEL THE GUIDE IS ABOUT, not the fullest of its generation: the lane shows the whole Galaxy S26 family, the S26 Ultra's
 * colour guide compares S26 Ultra prices (`guideModel`, read from the guide's own address).
 */
async function pricesFor(topic: PromoTopic, p: GuidePick, slug: string): Promise<LaneProps['prices']> {
  if (topic !== 'phones' && topic !== 'laptops') return undefined
  const m = p.brand && p.line ? guideModel(slug, await modelPagesWhere((x) => x.brandSlug === p.brand && x.model.startsWith(p.line!), 12)) : undefined
  if (m) return { name: m.name, en: modelPagePath(m.slug, 'en'), vi: modelPagePath(m.slug, 'vi') }
  return (await modelPagesWhere(() => true, 1)).length ? { en: modelHubPath('en'), vi: modelHubPath('vi') } : undefined
}

/** The promo's pages by district and bedrooms, each only at the indexing floor by its own count: no link opens an empty or a `noindex` page. */
async function sizeLinks(slugs: Promo['sizes']): Promise<LaneProps['sizes']> {
  const links = await Promise.all((slugs ?? []).map(async (slug) => {
    const page = rentalSizePageForSlug(slug)
    if (!page) return null
    // edition-lint-allow: `laneWhere` IS `scopedListingWhere` (below), as in this file's other two reads.
    const n = await db.listing.count({ where: await laneWhere({ category: { slug: 'rentals' }, ...rentalSizeWhere(page, await districtScopeForSlug(page.district)) }, false) })
    return isIndexableCount(n) ? { href: `/c/rentals/${slug}`, bedrooms: page.bedrooms, place: rentalsPlaceLabel(page.district, districtLabel(page.district)) } : null
  }))
  return links.filter((l) => l !== null)
}

/** Cards per lane: three screens of a phone lane, one and a half of a desktop row. */
const TAKE = 12
/** Rows read for them: enough to find twelve different kinds under a shop that lists one thing fifty times. */
const READ = 60
/** Below this a topic lane is left out (the header). */
const TOPIC_FLOOR = 4
/** A narrowed lane says exactly what it holds, so three of the right thing beat twelve of the wrong one. */
const PICK_FLOOR = 3

/** The shop's seller: an eno-run partner by its id, every other partner by its handle. */
async function shopSeller(handle: string): Promise<string | null> {
  const p = PARTNER_STRIP.find((x) => x.handle === handle)
  if (p?.enoRunSellerId) return p.enoRunSellerId
  const row = await db.handle.findUnique({ where: { handle }, select: { sellerId: true } })
  return row?.sellerId ?? null
}

/** The rows a lane may show for a predicate: live, no e-Visa, the edition's scope. Its cards and its description's count read the same set. */
const laneWhere = (where: object, teachers: boolean) =>
  // `subcategorySlug` may be null (a row filed on its category alone): a bare `notIn` would drop those rows too in SQL.
  scopedListingWhere({ AND: [{ ...LIVE, ...where }, { OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: NO_VISA } }] }] }, teachers ? { teachers: true } : undefined)

const readCards = cache(async (key: string, where: object, teachers: boolean, kind: 'title' | 'sub' | 'seller' | 'none', count: number = TAKE) => {
  const rows = await db.listing.findMany({
    where: await laneWhere(where, teachers),
    select: LISTING_CARD_SELECT,
    orderBy: [{ rankScore: 'desc' }, { id: 'desc' }],
    take: kind === 'none' ? count : READ,
  })
  const picked = kind === 'none' ? rows : varied(rows, (l) => (kind === 'sub' ? l.subcategorySlug ?? '' : kind === 'seller' ? l.sellerId : titleKind(l.title))).slice(0, count)
  return localizeListingTitles(picked.map(serializeListingCard))
})

type LaneProps = Omit<React.ComponentProps<typeof GuidePromoLane>, 'className'>

/**
 * THE GUIDE'S LIVE SENTENCE'S FACTS (src/lib/guides/live-line.ts), read for the pick the lane ended on: every live row of that pick's
 * own predicate (laneWhere over pickWhere, as the cards), and their sale prices. Null for a lane that may carry none (liveKind), a page in
 * the holdout arm, a brand with no live name, or fewer rows than the lane's own floor. ⛔ IT NEVER COSTS THE LANE: a failed read is no
 * sentence, said in the log as loadPromo says its own (liveFactOrNone), and the cards already read are shown; a failed lane is no sentence.
 * Read only for a page whose description can carry the line (`withLive`): never for a language folder's copy, a teaching guide or a phone guide.
 */
async function liveFact(topic: PromoTopic, t: TopicRead, pick: GuidePick, picks: Promo['picks'], floor: number, slug: string): Promise<LiveFact | null> {
  const kind = liveKind(topic, pick, { slug, picks })
  if (!kind || !slug || liveLineArm(slug) !== 'live') return null
  let subject: LiveSubject
  if (kind.kind === 'rental') subject = kind
  else {
    // The brand's own display name ("Samsung", "HP"): a slug is no name to print, and a hidden brand prints none.
    const brand = await db.brand.findFirst({ where: { slug: kind.brand, status: 'active' }, select: { name: true } })
    if (!brand?.name) return null
    subject = kind.line ? { kind: 'line', name: modelPageName(brand.name, kind.line) } : { kind: 'brand', brand: brand.name, topic }
  }
  const rows = await db.listing.findMany({ where: await laneWhere(pickWhere(t, pick), !!t.teachers), select: { price: true, currency: true, listingType: true } })
  if (rows.length < floor) return null
  return { subject, n: rows.length, band: typicalBand(rows.map((r) => ({ price: r.price, currency: r.currency, sale: r.listingType === SALE_LISTING_TYPE }))) }
}

/** liveFact, a failure being no sentence (logged, not at build). */
async function liveFactOrNone(...args: Parameters<typeof liveFact>): Promise<LiveFact | null> {
  try {
    return await liveFact(...args)
  } catch (e) {
    if (process.env.NEXT_PHASE !== 'phase-production-build') console.error('[guide-promo] read failed', `live:${args[0]}`, (e as Error)?.message ?? e)
    return null
  }
}

type Loaded = { lane: LaneProps; live: LiveFact | null }

/**
 * What the lane shows (null for no lane), and the facts of the guide's live sentence (`withLive`). Once per request: the row at the end of a
 * guide and the page's metadata ask again. ⚠️ KEYED BY THE PROMO'S WORDS, NOT ITS OBJECT: React's cache compares arguments by identity, and
 * guidePromo builds a new object on each call for a guide with picks, so the metadata's call would read everything twice. ⚠️ AND BY
 * `withLive`: the page's shelves must pass what its metadata passes (library-guide.tsx: true on the guide's own-language page), or they read
 * the lane a second time. Reads only: the JSX is built outside the try (react-hooks/error-boundaries).
 */
const loadPromoBy = cache(async (key: string, slug: string, withLive: boolean): Promise<Loaded | null> => {
  const promo = JSON.parse(key) as Promo
  try {
    if (promo.shop) {
      const partner = PARTNER_STRIP.find((x) => x.handle === promo.shop)
      if (!partner) return null
      const sellerId = await shopSeller(partner.handle)
      const cards = sellerId ? await readCards(`shop:${partner.handle}`, { sellerId }, false, 'none') : []
      return { lane: { cards, shop: partner.name, seeAll: stripHref(partner), action: promo.action }, live: null }
    }
    if (!promo.topic) return null
    const t = TOPICS[promo.topic]
    // Goods by aisle, phones by handset; homes, jobs and teachers keep their ranking (no two are the same thing).
    const kind = promo.mixSellers ? 'seller' : t.bySub ? 'sub' : t.not ? 'title' : 'none'
    let cards: Awaited<ReturnType<typeof readCards>> = []
    for (const pick of promo.picks ?? [{}]) {
      const narrowed = Object.keys(pick).length > 0
      const more = await readCards(`topic:${promo.topic}:${JSON.stringify(pick)}`, pickWhere(t, pick), !!t.teachers, kind)
      const has = new Set(cards.map((c) => c.id))
      cards = [...cards, ...more.filter((c) => !has.has(c.id))].slice(0, TAKE)
      const floor = narrowed ? PICK_FLOOR : TOPIC_FLOOR
      if (cards.length >= floor) {
        const [prices, sizes, live] = await Promise.all([pricesFor(promo.topic, pick, slug), sizeLinks(promo.sizes), withLive ? liveFactOrNone(promo.topic, t, pick, promo.picks, floor, slug) : null])
        return { lane: { cards, topic: promo.topic, seeAll: pickHref(t, pick), action: promo.action, prices, sizes }, live }
      }
    }
    // A thin topic: no lane, but an action still has its place (posting free is the product on a "where to sell" guide).
    return promo.action ? { lane: { cards: [], topic: promo.topic, seeAll: t.seeAll, action: promo.action }, live: null } : null
  } catch (e) {
    // No database (a build) or an outage: the article opens as it did before the lane. Said in the log, so a lane that never
    // shows (a predicate the database refuses) is found there rather than by its absence (Opus gate 2026-12-09).
    // Not at build: no database there by design, and every prerendered guide would say so.
    if (process.env.NEXT_PHASE !== 'phase-production-build') console.error('[guide-promo] read failed', promo.shop ?? promo.topic, (e as Error)?.message ?? e)
    return null
  }
})
const loadPromo = (promo: Promo, slug: string, withLive: boolean) => loadPromoBy(JSON.stringify(promo), slug, withLive)

/**
 * The live sentence a guide's own-language Google description opens with (library-guide.tsx libraryGuideMetadata), or null: the lane's
 * read, shared with the page through loadPromo's cache. No read at all for a guide whose lane could never carry one, or in the holdout.
 */
export async function guideLiveLine(slug: string, lang: 'en' | 'vi'): Promise<string | null> {
  const promo = guidePromo(slug)
  const topic = promo?.topic
  if (!promo || !topic || liveLineArm(slug) !== 'live' || !(promo.picks ?? [{}]).some((p) => liveKind(topic, p, { slug, picks: promo.picks }))) return null
  const live = (await loadPromo(promo, slug, true))?.live
  return live ? liveSentence(live, lang) : null
}

/** Below this the second row is left out. */
const MORE_FLOOR = 4

/**
 * THE SECOND ROW OF THE GUIDE (2026-12-20; after the first section since 2027-01-02, it stood at the end): the topic's next listings, never one the row under the intro already shows. 86% of the visits that
 * land on a guide leave after it, and nothing under the text led to a listing; the row under the intro took search readers who open a listing from
 * 2% to 9% on the same 69 guides. A topic only: a shop's own listings are all in its first row. No action and no price line, which are up there.
 */
async function loadMore(promo: Promo, slug: string, withLive: boolean): Promise<LaneProps | null> {
  const first = promo.topic ? (await loadPromo(promo, slug, withLive))?.lane : null
  if (!promo.topic || !first?.cards.length) return null
  try {
    const t = TOPICS[promo.topic]
    const kind = t.bySub ? 'sub' : t.not ? 'title' : 'none'
    const taken = new Set(first.cards.map((c) => c.id))
    // One card per title: a building lists the same duplex many times, and two of them side by side read as a mistake.
    const titles = new Set(first.cards.map((c) => c.title))
    // The guide's own narrowings first, then the whole topic: a Galaxy guide ends on more Galaxies, and an e-scooter guide on the motorbikes.
    const picks: readonly GuidePick[] = [...(promo.picks ?? []).filter((p) => Object.keys(p).length > 0), {}]
    const cards: LaneProps['cards'] = []
    for (const pick of picks) {
      if (cards.length >= TAKE) break
      for (const c of await readCards(`more:${promo.topic}:${JSON.stringify(pick)}`, pickWhere(t, pick), !!t.teachers, kind, READ)) {
        if (taken.has(c.id) || titles.has(c.title) || cards.length >= TAKE) continue
        taken.add(c.id)
        titles.add(c.title)
        cards.push(c)
      }
    }
    return cards.length >= MORE_FLOOR ? { cards, topic: promo.topic, seeAll: t.seeAll, more: true } : null
  } catch (e) {
    if (process.env.NEXT_PHASE !== 'phase-production-build') console.error('[guide-promo] read failed', `more:${promo.topic}`, (e as Error)?.message ?? e)
    return null
  }
}

/** `liveLine`: the page's description may carry the guide's live sentence (library-guide.tsx), so the lane's read counts its pick too. */
type LiveLineProp = { liveLine?: boolean }

export async function GuideMoreShelf({ promo, slug, className, liveLine = false }: { promo: Promo; slug: string; className?: string } & LiveLineProp) {
  const lane = await loadMore(promo, slug, liveLine)
  return lane ? <GuidePromoLane {...lane} className={className} /> : null
}

export async function GuidePromoShelf({ promo, slug = '', className, liveLine = false }: { promo: Promo; /** The guide's slug: which model of a line it is about. */ slug?: string; className?: string } & LiveLineProp) {
  const lane = (await loadPromo(promo, slug, liveLine))?.lane
  return lane ? <GuidePromoLane {...lane} className={className} /> : null
}

/**
 * WHAT A GUIDE SELLS — the eno.vn product or service a guide is about, shown as one swipeable lane right under its intro
 * (owner 2026-12-09: "all pages that are related to our products and services show nicely on top part of each article after
 * first paragraph of intro … reader should clearly know article is related and they have these services available on eno").
 *
 * One answer per guide, from its slug (the English and the Vietnamese slugs both read here, and every language folder shows
 * its English guide's answer), so a guide Reach writes tonight is covered by the same rules without a registry entry:
 *   · `shop`  — the guide is about one partner (its storefront's handle, src/lib/partner-strip.ts): that shop's listings.
 *   · `topic` — the guide is about a kind of thing eno.vn lists (homes, cars, phones…): those listings, newest-ranked first.
 *   · and on top of either, `join` (teaching jobs: create a free teacher profile) or `post` (selling, renting out: post free).
 * ⛔ NO PROMO ON A GUIDE THAT SELLS NOTHING (dialing codes, public holidays): a lane of unrelated listings there is an ad unit,
 * not "the service this article is about". `guidePromo` returns null and the article opens as it always did.
 * ⛔ EVISA SAIGON ONLY ON ITS OWN GUIDE PAIR: the guides' edition rule bans the visa words everywhere else
 * (src/lib/guides/edition.ts GUIDE_EXCEPTIONS), so the partner is named only where the owner allowed it (owner 2026-12-09 "Name + TRC").
 */

import { fold } from '@/lib/fold'

export type PromoTopic =
  | 'homes' | 'homes-hanoi' | 'homes-danang'
  | 'cars' | 'motorbikes' | 'motorbike-rental' | 'car-rental'
  | 'phones' | 'laptops' | 'tvs' | 'monitors'
  | 'furniture' | 'kitchen' | 'fashion' | 'cleaning' | 'tours' | 'esim'
  | 'teaching-jobs' | 'teachers' | 'goods'

/**
 * A topic narrowed to what the guide is about (2026-12-14). Every phone guide showed the same three iPhones — the Galaxy S26
 * colours guide and the cheapest-phones guide among them. Every set field must hold; `{}` is the whole topic.
 */
export type GuidePick = {
  /** `brandSlug`, and a model prefix under it — the explorer's own `?brand=` / `?line=`. */
  brand?: string
  line?: string
  priceMin?: number
  priceMax?: number
  /** A word the title must carry (any case). */
  word?: string
  /** One aisle of a topic that holds several. */
  sub?: string
  city?: 'hanoi'
  /** A Ho Chi Minh City district, by its explorer key (listings-explorer.constants.ts DISTRICTS). */
  district?: string
  /** Facet answers the listing must carry, as the explorer's own `attr_*` filters read them (attr-match.ts). */
  attrs?: Readonly<Record<string, string>>
}

export type GuidePromo = {
  /** A partner storefront's handle (PARTNER_STRIP), or a topic. Exactly one. */
  shop?: string
  topic?: PromoTopic
  /** Tried in order until the lane has enough cards, the earlier pick's first; with too few there is no lane (guide-promo.tsx). */
  picks?: readonly GuidePick[]
  /** A second action under the lane: a free teacher profile, or posting a listing free (any, a teaching job, a home to rent out). */
  action?: 'join' | 'post' | 'post-job' | 'post-home'
  /** Rentals pages by district and bedrooms (rental-size-pages.ts slugs) linked under the lane, each while it has enough homes. */
  sizes?: readonly string[]
  /** One card of each seller before the second of any: a narrow pick can be one seller's whole catalogue (the HCMC Rent Index, 2027-01-02). */
  mixSellers?: boolean
}

type Rule = { test: RegExp; promo: GuidePromo }

/**
 * Whole hyphen-separated words only: `w('rent')` matches "rent-prices" and "…-rent", never "parent" or "torrent", and a
 * phrase like `w('can-ho')` matches those words in that order. (Opus gate 2026-12-09: bare substrings sent "parent…" to the
 * homes, "remote-work…" to the TVs and "german…" to the clothing.)
 */
const w = (...words: string[]) => new RegExp(`(^|-)(${words.join('|')})(-|$)`)

/**
 * FIRST MATCH WINS, so the specific rules (a partner's own guide, a car for sale) come before the broad ones (anything about
 * an apartment). Each pattern is tested against the slug, e.g. "saigon-cribs-thue-can-ho-tphcm-…".
 */
const RULES: readonly Rule[] = [
  // ── a partner's own guide: its shop ──
  { test: w('saigon-cribs'), promo: { shop: 'saigoncribs' } },
  { test: w('housing-saigon'), promo: { shop: 'housingsaigon' } },
  { test: w('jhouse'), promo: { shop: 'jhouse' } },
  { test: w('alpha-housing'), promo: { shop: 'alphahousing' } },
  { test: w('central-vietnam-realty', 'cvr'), promo: { shop: 'cvr' } },
  // GoPlus left the strip 2026-12-16 (its rooms hidden, its guide unlisted): its guide shows the homes still listed.
  { test: w('goplus'), promo: { topic: 'homes' } },
  { test: w('evisa-saigon'), promo: { shop: 'evisasaigon' } },
  { test: w('karplus'), promo: { shop: 'karplus' } },
  { test: w('que-huong'), promo: { shop: 'quehuong' } },
  { test: w('extra-mile'), promo: { shop: 'theextramile' } },
  { test: w('o-to-luot', 'xe-luot'), promo: { shop: 'otoluotsaigon' } },
  { test: w('vinpearl'), promo: { shop: 'vinwonders' } },
  // The MacBook screen guide sends its reader to Dien Thoai Vui's repair counters.
  { test: w('macbook-screen', 'thay-man-hinh-macbook'), promo: { shop: 'dienthoaivui' } },
  // ── a service a partner sells (owner 2026-12-18: "phone warranty repair should mention haga repair services"): a phone's or a MacBook's
  // repair, as HAGA lists them (iPhone, Samsung and MacBook repairs, read from its storefront 2026-12-18). Always the device's word WITH the
  // repair's: a used iPhone's battery health, a phone's screen size, a TV's screen or a motorbike battery is not HAGA's. Home internet and legal
  // services have no rule here: no guide of theirs is live, and a word rule for them caught other guides (a Viettel-vs-VNPT comparison, a moving
  // guide that mentions internet; Opus gate 2026-12-18). Reach's writer links those partners inside the guide's text instead. ──
  { test: w('haga', 'haga-smartech', 'phone-repair', 'phone-warranty', 'iphone-repair', 'samsung-repair', 'macbook-repair', 'iphone-battery-replacement',
    'phone-battery-replacement', 'phone-screen-repair', 'iphone-screen-repair', 'sua-dien-thoai', 'sua-chua-dien-thoai', 'sua-iphone', 'sua-macbook',
    'thay-pin-iphone', 'thay-pin-dien-thoai', 'thay-man-hinh-iphone', 'thay-man-hinh-dien-thoai'), promo: { shop: 'hagasmartech' } },
  // ── moving house in Ho Chi Minh City: the moving partner (before the homes rules: "moving-house-in-district-2…") ──
  { test: w('selling-an-old-wardrobe', 'don-nha-thanh-ly'), promo: { topic: 'furniture', action: 'post' } },
  { test: w('saigonmoving', 'moving-house', 'moving-company', 'moving-truck', 'moving-service', 'chuyen-nha', 'chuyen-do', 'xe-tai', 'shipping-household-goods'), promo: { shop: 'saigonmoving' } },
  // ── teaching ──
  // A school hiring: the teachers and a free job post; a parent or a learner: the teachers; a teacher: the jobs and a profile.
  { test: w('hire-a-foreign', 'hiring-foreign', 'tuyen-giao-vien', 'school-leaders', 'hieu-truong'), promo: { topic: 'teachers', action: 'post-job' } },
  { test: w('tutor', 'english-centre', 'trung-tam-tieng-anh', 'international-schools', 'truong-quoc-te'), promo: { topic: 'teachers' } },
  { test: w('teach', 'teaching', 'teacher', 'day-tieng-anh', 'giao-vien', 'best-schools-to-work'), promo: { topic: 'teaching-jobs', action: 'join' } },
  // ── things whose slug also names a city or a district (before the city homes) ──
  { test: w('dialing-codes', 'ma-vung-dien-thoai'), promo: { topic: 'esim' } },
  { test: w('second-hand-markets', 'cho-do-cu'), promo: { topic: 'goods', action: 'post' } },
  { test: w('iphone', 'iphones', 'phone', 'phones', 'dien-thoai', 'samsung', 'imei', 'cpo', 'used-electronics'), promo: { topic: 'phones' } },
  { test: w('tv', 'tivi'), promo: { topic: 'tvs' } },
  { test: w('monitor', 'man-hinh'), promo: { topic: 'monitors' } },
  { test: w('laptop', 'dell', 'hp', 'lenovo', 'freedos', 'macbook'), promo: { topic: 'laptops' } },
  { test: w('furniture', 'noi-that', 'sofa'), promo: { topic: 'furniture' } },
  { test: w('meat-grinder', 'may-xay'), promo: { topic: 'kitchen' } },
  { test: w('germ-clothing', 'germe', 'quan-ao'), promo: { topic: 'fashion' } },
  { test: w('home-services', 'giup-viec'), promo: { topic: 'cleaning' } },
  { test: w('cu-chi', 'son-doong', 'my-son', 'temple-of-literature', 'van-mieu'), promo: { topic: 'tours' } },
  // ── vehicles: for sale, then for rent ──
  // Hanoi's cars are none today and its motorbikes are seven: a Hanoi guide shows those, not cars 1,700 km away.
  { test: /(^|-)(rent-car-motorbike-hanoi|thue-xe-may-o-to-tu-lai-ha-noi)(-|$)/, promo: { topic: 'motorbike-rental', picks: [{ city: 'hanoi' }] } },
  { test: w('honda-wave', 'motorbike-for-sale', 'motorbikes-for-sale', 'mua-xe-may', 'ban-xe-may', 'xe-may-cu'), promo: { topic: 'motorbikes' } },
  { test: w('toyota', 'camry', 'lexus', 'ford', 'hyundai', 'avante', 'mitsubishi', 'pajero', 'mazda', 'kia', 'car-for-sale', 'cars-for-sale', 'used-car', 'used-cars', 'mua-xe', 'o-to-cu'), promo: { topic: 'cars' } },
  { test: w('car-rental', 'rental-car', 'renting-a-car', 'thue-xe-co-tai-xe', 'o-to-tu-lai', 'xe-o-to', 'rent-car', 'thue-xe-tu-lai', 'thue-o-to'), promo: { topic: 'car-rental' } },
  // Not a bare "vinfast": a VinFast car guide is not a motorbike rental (the e-scooter guides say "xe-dien" or "scooter").
  { test: w('motorbike', 'motorbikes', 'scooter', 'xe-may', 'xe-dien', 'driving-permit', 'bang-lai'), promo: { topic: 'motorbike-rental' } },
  // ── renting out a home: the homes, and posting one free ──
  { test: w('rent-your-apartment', 'renting-to-foreigners', 'cho-nguoi-nuoc-ngoai-thue', 'cho-thue-can-ho-nguoi-nuoc-ngoai', 'manage-apartment-from-abroad', 'quan-ly-cho-thue'), promo: { topic: 'homes', action: 'post-home' } },
  // ── homes to rent, by city ──
  { test: w('hanoi', 'ha-noi', 'tay-ho'), promo: { topic: 'homes-hanoi' } },
  { test: w('da-nang'), promo: { topic: 'homes-danang' } },
  { test: w('apartment', 'apartments', 'can-ho', 'thue-nha', 'cho-thue', 'rent', 'rents', 'rental', 'renting', 'housing', 'nha-o', 'house', 'villa', 'district', 'districts', 'quan', 'chung-cu', 'lease', 'hop-dong-thue', 'electricity', 'gia-dien', 'serviced', 'cities-compared', 'thanh-pho-lon'), promo: { topic: 'homes' } },
  // ── where to buy and sell: eno.vn itself — what is new, and posting free ──
  { test: w('classifieds', 'rao-vat', 'sell', 'selling', 'ban-do-cu', 'thanh-ly', 'marketplace', 'olx', 'muaban', 'dang-tin', 'check-seller', 'kiem-tra-nguoi-ban', 'listings-in-your-language'), promo: { topic: 'goods', action: 'post' } },
]

/**
 * THE HOMES A HOUSING GUIDE IS ABOUT (2026-12-31). 78 guides shared one lane, by rank: a studio guide and "one to three months without a big
 * deposit" opened on the same 24 to 54 million đ flats while 1,764 studios asked 3 to 10 million, so a reader (and an AI answer reading the
 * page) saw nothing that fits. The kind the guide names comes before its district; a guide about renting in general keeps the whole topic.
 * ⚠️ EVERY ONE ENDS ON `{}`: with too few of the right homes the lane is the one it was. Only apartments carry a type, so a type names the aisle.
 */
const FLAT = 'apartment-rental'
const STUDIOS: readonly GuidePick[] = [{ sub: FLAT, attrs: { aptType: 'studio' }, priceMin: 2_000_000, priceMax: 10_000_000 }, {}]
const CHEAP_HOMES: readonly GuidePick[] = [{ sub: FLAT, priceMin: 2_000_000, priceMax: 5_000_000 }, {}]
const inDistrict = (district: string): readonly GuidePick[] => [{ sub: FLAT, district }, {}]
const NAMED_DISTRICTS = ['binh-tan', 'binh-thanh', 'go-vap', 'phu-nhuan', 'tan-binh', 'tan-phu', 'nha-be', 'thu-duc']
const HOME_PICKS: readonly { test: RegExp; picks: readonly GuidePick[] }[] = [
  { test: w('rmit'), picks: [{ sub: FLAT, district: 'd7', priceMin: 2_000_000, priceMax: 8_000_000 }, {}] },
  { test: w('studio', 'short-term', 'ngan-han'), picks: STUDIOS },
  { test: w('cheap', 'gia-re', 'phong-tro', 'rooms', 'rented-room', 'roommate', 'room'), picks: CHEAP_HOMES },
  { test: /(^|-)(1-bedroom|1-phong-ngu)-.*(district-1|quan-1)(-|$)/, picks: [{ sub: FLAT, district: 'd1', attrs: { bedrooms: '1', aptType: 'serviced' } }, { sub: FLAT, district: 'd1' }, {}] },
  // Two areas in one guide: the first it names.
  { test: w('thao-dien'), picks: inDistrict('d2') },
  ...NAMED_DISTRICTS.map((d) => ({ test: w(d), picks: inDistrict(d) })),
  // The whole number only (w): "district-1" is never "district-12".
  ...Array.from({ length: 12 }, (_, i) => i + 1).map((n) => ({ test: w(`district-${n}`, `quan-${n}`), picks: inDistrict(`d${n}`) })),
]

/**
 * WHICH OF THE TOPIC'S LISTINGS — first match per topic, read from the same slug. A topic with no rule here shows whole.
 * ⚠️ A `{}` AT THE END IS A CHOICE: a reader shopping for a Lexus is served by the other used cars (same thing, honest heading);
 * a reader of a Samsung colour guide is not served by an iPhone, so that rule has none and the lane goes.
 * ⚠️ NO PRICE FOR THE WORD "CHEAP" ALONE: the number is the guide's own subject (a button phone after 2G, a budget phone).
 */
const PICKS: Partial<Record<PromoTopic, readonly { test: RegExp; picks: readonly GuidePick[] }[]>> = {
  homes: HOME_PICKS,
  // The brand or size the reader came for; any TV while there are too few of those.
  tvs: [
    { test: w('tcl'), picks: [{ brand: 'tcl' }, {}] },
    { test: w('55-inch'), picks: [{ word: '55-inch' }, {}] },
    { test: w('42-inch'), picks: [{ word: '43-inch' }, {}] },
  ],
  phones: [
    { test: w('s26'), picks: [{ brand: 'samsung', line: 'Galaxy S26' }, { brand: 'samsung' }] },
    { test: w('s25'), picks: [{ brand: 'samsung', line: 'Galaxy S25' }, { brand: 'samsung' }] },
    { test: w('samsung'), picks: [{ brand: 'samsung' }] },
    { test: w('iphone', 'iphones', 'cpo'), picks: [{ brand: 'apple', line: 'iPhone' }] },
    { test: w('xiaomi', 'redmi', 'poco'), picks: [{ brand: 'xiaomi' }] },
    { test: w('after-2g', 'gia-re-nhat'), picks: [{ priceMin: 150_000, priceMax: 1_500_000 }, { priceMax: 4_000_000 }] },
    { test: w('cheap-phone', 'cheap-phones', 'cheapest-phones', 'dien-thoai-gia-re'), picks: [{ priceMin: 1_000_000, priceMax: 5_000_000 }] },
  ],
  laptops: [
    { test: /(^|-)(hp-vs|hay-lenovo|vs-lenovo)(-|$)/, picks: [{}] },
    { test: w('pavilion'), picks: [{ brand: 'hp', line: 'Pavilion' }, { brand: 'hp' }] },
    { test: w('hp'), picks: [{ brand: 'hp' }] },
    { test: w('dell'), picks: [{ brand: 'dell' }] },
    { test: w('macbook'), picks: [{ brand: 'apple' }] },
  ],
  monitors: [
    { test: w('dell'), picks: [{ brand: 'dell' }, {}] },
  ],
  cars: ['toyota', 'ford', 'hyundai', 'mitsubishi', 'mazda', 'kia', 'lexus', 'vinfast'].map((b) => ({ test: w(b), picks: [{ brand: b }, {}] }))
    .concat([{ test: w('camry'), picks: [{ brand: 'toyota' }, {}] }, { test: w('avante'), picks: [{ brand: 'hyundai' }, {}] }, { test: w('pajero'), picks: [{ brand: 'mitsubishi' }, {}] }]),
  'car-rental': [
    { test: w('vinfast'), picks: [{ word: 'VinFast' }, {}] },
  ],
  // The electric ones, then every other scooter: Ho Chi Minh City has two electric rentals today.
  'motorbike-rental': [
    { test: w('vinfast', 'xe-dien'), picks: [{ word: 'VinFast', sub: 'ebike-rental' }, { sub: 'ebike-rental' }, {}] },
  ],
}

/**
 * THE PAGES BY DISTRICT AND BEDROOMS A RENTING GUIDE'S READER GOES ON TO (2027-01-02), by the English slug and its Vietnamese pair. Under the
 * lane and not in the guide's text: a changed text drops its translations to English.
 */
const SIZES: Readonly<Record<string, readonly string[]>> = (() => {
  const d1 = '1-bedroom-district-1'
  const d2 = '1-bedroom-district-2-thao-dien'
  const d2Two = '2-bedroom-district-2-thao-dien'
  const shortTerm = [d1, d2]
  const websites = [d1, d2, d2Two]
  const fairRent = [d1]
  const thaoDien = [d2, d2Two, '2-bedroom-district-7']
  return {
    'short-term-apartment-rental-ho-chi-minh-city': shortTerm,
    'thue-can-ho-ngan-han-sai-gon-1-3-thang': shortTerm,
    'best-apartment-rental-websites-ho-chi-minh-city': websites,
    'trang-web-thue-can-ho-tphcm-uy-tin': websites,
    'is-15-million-dong-a-month-a-fair-price-for-a-1-bedroom-in-district-1': fairRent,
    'gia-thue-can-ho-1-phong-ngu-quan-1-tphcm': fairRent,
    'apartments-for-rent-in-thao-dien-and-district-7': thaoDien,
    'thue-can-ho-thao-dien-quan-7-gia-thue': thaoDien,
  }
})()

/** The product or service a guide is about, or null for a guide that sells nothing (see the header). */
export function guidePromo(slug: string): GuidePromo | null {
  for (const r of RULES) {
    if (!r.test.test(slug)) continue
    const picks = r.promo.picks ?? (r.promo.topic ? PICKS[r.promo.topic]?.find((p) => p.test.test(slug))?.picks : undefined)
    const sizes = r.promo.topic === 'homes' && Object.hasOwn(SIZES, slug) ? SIZES[slug] : undefined
    return picks || sizes ? { ...r.promo, ...(picks && { picks }), ...(sizes && { sizes }) } : r.promo
  }
  return null
}

/**
 * ONE OF EACH BEFORE THE SECOND OF ANY (2026-12-14): twelve cards by rank were one handset at three prices ("Viettel T2" × 12
 * on the cheapest-phones guide). The order is otherwise the ranking's own. `of` names the kind: a title's first three words
 * past the shop's filler, unless the caller has a better one.
 */
export function varied<T>(rows: readonly T[], of: (row: T) => string): T[] {
  const seen = new Set<string>()
  const first: T[] = []
  const rest: T[] = []
  for (const r of rows) {
    const k = of(r)
    if (seen.has(k)) rest.push(r)
    else { seen.add(k); first.push(r) }
  }
  return [...first, ...rest]
}
const FILLER = new Set(['dien', 'thoai', 'di', 'dong', 'mobile', 'phone', 'smartphone', 'tel', 'may', 'tinh', 'bang', 'laptop', 'used', 'new', 'cu', 'moi', 'samsung', 'apple', 'the', 'of', 'model'])
export function titleKind(title: string): string {
  return fold(title).split(/[^a-z0-9]+/).filter((x) => x && !FILLER.has(x)).slice(0, 3).join(' ')
}

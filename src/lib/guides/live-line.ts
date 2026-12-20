import { SITE_NAME } from '@/lib/edition'
import { percentileCont } from '@/lib/price-guidance'
import { compactVndRange, formatInteger } from '@/lib/vnd'
import type { GuidePick, PromoTopic } from './promo'

/**
 * ONE LIVE SENTENCE AT THE HEAD OF A GUIDE'S GOOGLE DESCRIPTION (owner, 2026-12-20: "make sure it follows Google guidelines and build").
 * Guides that are shown and seldom clicked sit under an AI answer that already says what the guide says; what it cannot say is what eno.vn
 * lists. The /price pages open their descriptions that way and are clicked (model-pages.ts modelPageMetadata), so a guide whose lane under
 * its intro (guide-promo.tsx) names a product opens with that product's live count, in the price pages' words and money format.
 *
 * ⛔ ONLY WHAT THE LANE READS: the count is every live row of the pick the lane ended on (the lane's own predicate), the range the middle
 * half of those rows' sale prices in ₫ (RANGE_MIN of them or no range). Google's snippet guidance asks for page-specific, accurate text
 * (a price is its own example); a sentence the lane cannot back is none at all.
 * ⛔ NEVER "now", NEVER A YEAR: the description is regenerated with the page, and a date in it would outlive its day.
 * ⛔ NOT IN THE <title>: Google advises against fast-changing prices there, and a guide's title is its own (search-titles.ts).
 * ⛔ HALF THE GUIDES ONLY (`liveLineArm`), so the clicks can be compared in January: the other half is the control.
 * ⛔ THE GUIDE'S OWN DESCRIPTION FOLLOWS WHOLE (`openWithLine`), past the width other descriptions are cut to: see there.
 */

/** Below this many priced sale rows a lane's sentence is a count, without a range: a middle half of three prices is a guess. */
export const RANGE_MIN = 8

/** A topic whose rows a brand or a line can name, and the plural noun for one brand's rows ("Samsung phones", "điện thoại Samsung"). */
const PRODUCT_NOUN: Partial<Record<PromoTopic, { en: string; vi: string }>> = {
  phones: { en: 'phones', vi: 'điện thoại' },
  laptops: { en: 'laptops', vi: 'laptop' },
  monitors: { en: 'monitors', vi: 'màn hình' },
  tvs: { en: 'TVs', vi: 'tivi' },
  cars: { en: 'cars', vi: 'ô tô' },
  motorbikes: { en: 'motorbikes', vi: 'xe máy' },
}

/**
 * The hire topics, counted only: their rows mix day and month prices (`priceUnit`), so no range of them means anything. Named as the
 * lane's heading names them, in the city the lane reads (guide-promo.tsx TOPICS `city`).
 */
const RENTAL_NOUN = {
  'motorbike-rental': { en: 'motorbikes to rent in Ho Chi Minh City', vi: 'xe máy cho thuê tại TP. Hồ Chí Minh' },
  'car-rental': { en: 'cars to rent in Ho Chi Minh City', vi: 'ô tô cho thuê tại TP. Hồ Chí Minh' },
} as const
type RentalTopic = keyof typeof RENTAL_NOUN

/** What a sentence is about: a brand's line by its display name ("Samsung Galaxy S26"), a brand's aisle, or a whole hire topic. */
export type LiveSubject =
  | { kind: 'line'; name: string }
  | { kind: 'brand'; brand: string; topic: PromoTopic }
  | { kind: 'rental'; topic: RentalTopic }
export type LiveBand = { n: number; p25: number; p75: number }
/** `n`: every live row of the pick. `band`: the middle half of its priced sale rows, with how many there are. */
export type LiveFact = { subject: LiveSubject; n: number; band: LiveBand | null }

/**
 * A place other than Ho Chi Minh City, as a slug's words say it (promo.ts's whole-word rule): the hire lanes read Ho Chi Minh City, so a
 * hire guide about another place gets no sentence naming it.
 */
const ELSEWHERE = /(^|-)(hanoi|ha-noi|tay-ho|da-nang|hoi-an|nha-trang|da-lat|dalat|phu-quoc|vung-tau|hue|sapa|sa-pa|ha-giang|ha-long|halong|ninh-binh|mui-ne|phan-thiet|quy-nhon|can-tho|hai-phong|con-dao)(-|$)/

/**
 * Which sentence a lane that ended on `pick` may carry, before any name is read; null for none. `from`: the guide's slug and its promo's
 * picks, in order.
 * ⛔ A NARROWED PICK ONLY WHEN IT NAMES A PRODUCT: a brand, and a line under it, and nothing else — a price band, a word, an aisle or a
 * city is not a product's name. The whole topic only for the two hire topics: homes have one lane for 78 guides (78 identical
 * openings, and a district guide would contradict its own district's median), and goods, furniture, jobs and teachers name nothing.
 * ⛔ A HIRE TOPIC ONLY WHEN THE WHOLE HO CHI MINH CITY TOPIC WAS THE LANE FROM THE START (Opus gate, 2026-12-20): no picks, or only `{}`.
 * A Hanoi guide's city pick, or a VinFast guide's word pick that fell through to `{}`, is about something the sentence would not name;
 * and never on a guide whose address names another place.
 */
export function liveKind(topic: PromoTopic, pick: GuidePick, from: { slug: string; picks?: readonly GuidePick[] }): { kind: 'rental'; topic: RentalTopic } | { kind: 'product'; brand: string; line?: string } | null {
  const keys = Object.keys(pick)
  if (!keys.length) {
    if (!(topic in RENTAL_NOUN) || (from.picks ?? []).some((p) => Object.keys(p).length > 0) || ELSEWHERE.test(from.slug)) return null
    return { kind: 'rental', topic: topic as RentalTopic }
  }
  if (!PRODUCT_NOUN[topic] || !pick.brand || keys.some((k) => k !== 'brand' && k !== 'line')) return null
  return pick.line ? { kind: 'product', brand: pick.brand, line: pick.line } : { kind: 'product', brand: pick.brand }
}

/**
 * The middle half of the rows' asking prices, as the price pages compute it (model-pages.ts askingBand: percentile_cont, rounded), from
 * sale rows in ₫ with a price only; null below RANGE_MIN of them. ⛔ A rent, a wanted ad's budget or a price in another currency is no
 * asking price (price-stat.ts SALE_LISTING_TYPE).
 */
export function typicalBand(rows: readonly { price: number; currency: string; sale: boolean }[]): LiveBand | null {
  const sorted = rows.filter((r) => r.sale && r.currency === '₫' && Number.isFinite(r.price) && r.price > 0).map((r) => r.price).sort((a, b) => a - b)
  if (sorted.length < RANGE_MIN) return null
  return { n: sorted.length, p25: Math.round(percentileCont(sorted, 0.25)), p75: Math.round(percentileCont(sorted, 0.75)) }
}

function noun(s: LiveSubject, lang: 'en' | 'vi'): string {
  if (s.kind === 'rental') return RENTAL_NOUN[s.topic][lang]
  if (s.kind === 'line') return lang === 'vi' ? `các mẫu ${s.name}` : `${s.name} models`
  const kind = PRODUCT_NOUN[s.topic]
  if (!kind) return ''
  return lang === 'vi' ? `${kind.vi} ${s.brand}` : `${s.brand} ${kind.en}`
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/**
 * The sentence, in the price pages' words (model-pages.ts modelPageMetadata) and their money format (vnd.ts compactVndRange):
 *   "Typical asking price 9M–11M đ for Samsung Galaxy S26 models, from 30 listings on eno.vn."
 *   "Giá rao phổ biến 9tr–11tr cho các mẫu Samsung Galaxy S26, từ 30 tin trên eno.vn."
 * and without a range: "Samsung phones: 14 listings on eno.vn." / "Điện thoại Samsung: 14 tin trên eno.vn."
 * A hire topic is counted only, whatever its prices. Null when there is nothing to say, or a name would put a year in it.
 */
export function liveSentence(f: LiveFact, lang: 'en' | 'vi'): string | null {
  const what = noun(f.subject, lang)
  if (!what || f.n < 2) return null
  const band = f.subject.kind === 'rental' ? null : f.band
  const vi = lang === 'vi'
  const out = band
    ? (vi
        ? `Giá rao phổ biến ${compactVndRange(band.p25, band.p75, 'vi')} cho ${what}, từ ${formatInteger(band.n, 'vi')} tin trên ${SITE_NAME}.`
        : `Typical asking price ${compactVndRange(band.p25, band.p75, 'en')} for ${what}, from ${formatInteger(band.n, 'en')} listings on ${SITE_NAME}.`)
    : (vi ? `${cap(what)}: ${formatInteger(f.n, 'vi')} tin trên ${SITE_NAME}.` : `${cap(what)}: ${formatInteger(f.n, 'en')} listings on ${SITE_NAME}.`)
  return /\b(19|20)\d{2}\b/.test(out) || /\bnow\b/i.test(out) ? null : out
}

/**
 * The guide's description opened by the line: the sentence, a space, and the guide's OWN description WHOLE — never cut, never an ellipsis.
 * ⛔ NO WIDTH CAP HERE, ON PURPOSE (2026-12-20): Google's snippet documentation says "There's no limit on how long a meta
 * description can be", and the snippet "is truncated in Google Search results as needed, typically to fit the device width". Every other
 * description still goes through withinResult's 155-character cut; this one only, so the guide's own words are never cut to make room.
 */
export function openWithLine(line: string, description: string): string {
  return `${line} ${description.trim()}`
}

export type LiveArm = 'live' | 'holdout'

/**
 * THE A/B SPLIT, so January can measure the sentence (owner, 2026-12-20): a guide's page is in the `live` arm or the `holdout` by its
 * slug alone — a stable hash, about half each, never a list to keep. Each language's page is its own result, so each slug its own draw.
 * ⛔ DO NOT CHANGE THE SALT OR THE HASH while the test runs: every page would change arm and the comparison would start over.
 */
export function liveLineArm(slug: string): LiveArm {
  // FNV-1a over the UTF-16 units, then murmur3's finaliser: FNV's lowest bit alone is only the parity of the odd characters.
  let h = 0x811c9dc5
  const s = `live-line:${slug}`
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193)
  h ^= h >>> 16
  h = Math.imul(h, 0x85ebca6b)
  h ^= h >>> 13
  h = Math.imul(h, 0xc2b2ae35)
  h ^= h >>> 16
  return (h >>> 0) % 2 === 0 ? 'live' : 'holdout'
}

/** Each slug's arm, in the order given: what a Search Console script splits pages by (/guides/<slug>, /huong-dan/<slug>). */
export function liveLineArms(slugs: readonly string[]): { slug: string; arm: LiveArm }[] {
  return slugs.map((slug) => ({ slug, arm: liveLineArm(slug) }))
}

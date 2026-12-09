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

export type PromoTopic =
  | 'homes' | 'homes-hanoi' | 'homes-danang'
  | 'cars' | 'motorbikes' | 'motorbike-rental' | 'car-rental'
  | 'phones' | 'laptops' | 'screens'
  | 'furniture' | 'kitchen' | 'fashion' | 'cleaning' | 'tours' | 'esim'
  | 'teaching-jobs' | 'teachers' | 'latest'

export type GuidePromo = {
  /** A partner storefront's handle (PARTNER_STRIP), or a topic. Exactly one. */
  shop?: string
  topic?: PromoTopic
  /** A second action under the lane: a free teacher profile, or posting a listing free (any, a teaching job, a home to rent out). */
  action?: 'join' | 'post' | 'post-job' | 'post-home'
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
  { test: w('goplus'), promo: { shop: 'goplus' } },
  { test: w('evisa-saigon'), promo: { shop: 'evisasaigon' } },
  { test: w('extra-mile'), promo: { shop: 'theextramile' } },
  { test: w('o-to-luot', 'xe-luot'), promo: { shop: 'otoluotsaigon' } },
  { test: w('vinpearl'), promo: { shop: 'vinwonders' } },
  // The MacBook screen guide sends its reader to Dien Thoai Vui's repair counters.
  { test: w('macbook-screen', 'thay-man-hinh-macbook'), promo: { shop: 'dienthoaivui' } },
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
  { test: w('second-hand-markets', 'cho-do-cu'), promo: { topic: 'latest', action: 'post' } },
  { test: w('iphone', 'iphones', 'phone', 'phones', 'dien-thoai', 'samsung', 'imei', 'cpo', 'used-electronics'), promo: { topic: 'phones' } },
  { test: w('tv', 'tivi', 'monitor', 'man-hinh'), promo: { topic: 'screens' } },
  { test: w('laptop', 'dell', 'hp', 'lenovo', 'freedos', 'macbook'), promo: { topic: 'laptops' } },
  { test: w('furniture', 'noi-that', 'sofa'), promo: { topic: 'furniture' } },
  { test: w('meat-grinder', 'may-xay'), promo: { topic: 'kitchen' } },
  { test: w('germ-clothing', 'germe', 'quan-ao'), promo: { topic: 'fashion' } },
  { test: w('home-services', 'giup-viec'), promo: { topic: 'cleaning' } },
  { test: w('cu-chi', 'son-doong', 'my-son', 'temple-of-literature', 'van-mieu'), promo: { topic: 'tours' } },
  // ── vehicles: for sale, then for rent ──
  { test: w('honda-wave', 'motorbike-for-sale', 'motorbikes-for-sale', 'mua-xe-may', 'ban-xe-may', 'xe-may-cu'), promo: { topic: 'motorbikes' } },
  { test: w('toyota', 'camry', 'lexus', 'ford', 'hyundai', 'avante', 'mitsubishi', 'pajero', 'mazda', 'kia', 'car-for-sale', 'cars-for-sale', 'used-cars', 'mua-xe', 'o-to-cu'), promo: { topic: 'cars' } },
  { test: w('car-rental', 'o-to-tu-lai', 'xe-o-to', 'rent-car'), promo: { topic: 'car-rental' } },
  // Not a bare "vinfast": a VinFast car guide is not a motorbike rental (the e-scooter guides say "xe-dien" or "scooter").
  { test: w('motorbike', 'motorbikes', 'scooter', 'xe-may', 'xe-dien', 'driving-permit', 'bang-lai'), promo: { topic: 'motorbike-rental' } },
  // ── renting out a home: the homes, and posting one free ──
  { test: w('rent-your-apartment', 'renting-to-foreigners', 'cho-nguoi-nuoc-ngoai-thue', 'cho-thue-can-ho-nguoi-nuoc-ngoai', 'manage-apartment-from-abroad', 'quan-ly-cho-thue'), promo: { topic: 'homes', action: 'post-home' } },
  // ── homes to rent, by city ──
  { test: w('hanoi', 'ha-noi', 'tay-ho'), promo: { topic: 'homes-hanoi' } },
  { test: w('da-nang'), promo: { topic: 'homes-danang' } },
  { test: w('apartment', 'apartments', 'can-ho', 'thue-nha', 'cho-thue', 'rent', 'rents', 'rental', 'renting', 'housing', 'nha-o', 'house', 'villa', 'district', 'districts', 'quan', 'chung-cu', 'lease', 'hop-dong-thue', 'electricity', 'gia-dien', 'serviced', 'cities-compared', 'thanh-pho-lon'), promo: { topic: 'homes' } },
  // ── where to buy and sell: eno.vn itself — what is new, and posting free ──
  { test: w('classifieds', 'rao-vat', 'sell', 'selling', 'ban-do-cu', 'thanh-ly', 'marketplace', 'olx', 'muaban', 'dang-tin', 'check-seller', 'kiem-tra-nguoi-ban', 'listings-in-your-language'), promo: { topic: 'latest', action: 'post' } },
]

/** The product or service a guide is about, or null for a guide that sells nothing (see the header). */
export function guidePromo(slug: string): GuidePromo | null {
  for (const r of RULES) if (r.test.test(slug)) return r.promo
  return null
}

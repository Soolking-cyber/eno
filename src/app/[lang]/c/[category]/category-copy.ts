import type { DistrictChip } from '@/lib/district-canonical'
import { SITE_NAME } from '@/lib/edition'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { POSTING_IS_FREE } from '@/lib/site-identity'
import { formatInteger, vndWords } from '@/lib/vnd'
import type { RentCell, RentCellKind } from '@/lib/district-rent-cells'
import type { RentalSizeRents } from '@/lib/rental-size-pages'
import { firstThatFits, fitsDescription } from '@/lib/meta-description'
import { LICENCE_CHECK_SUBCATEGORIES, POST_HIDDEN_ON_MARKETPLACE, SUBCATEGORIES, type SubcatDefLegacy } from '@/lib/taxonomy'

/**
 * THE WORDS /c/<category> AND /c/<category>/<district> SAY ABOUT THEIR OWN STOCK — pure, so every
 * branch is testable without a database (category-copy.test.ts).
 *
 * ⛔ EVERY CLAIM HERE IS DECIDED BY A NUMBER THE PAGE COUNTED AT RENDER. "In Ho Chi Minh City" is
 * printed only while every live rental is there; "linked from partner portals" says all / most /
 * some from the real affiliate count; the kinds of home are the live subcategory counts. Nothing is
 * typed in: a count written into copy is a claim with an expiry (the rentals figure in five guides
 * went from 19,359 to 25,502 in four days and every one of them went stale).
 *
 * ⚠️ NO "TRUSTED" OVER LINKED STOCK. The old title was "Rentals in Vietnam — Trusted listings" and
 * the lede promised every listing came from a seller with a public trust score, over a category in
 * which every sampled row is an import from another portal. No page here claims a trust score at all
 * any more (owner, 2026-10-04 — REPORT_SENTENCE); the closing sentence of a tier with nothing linked
 * is the report sentence, and a linked tier says where its listings open instead.
 */

export type PageLang = 'en' | 'vi'

/** The `[lang]` segment is a render variant ('en' | 'vi'); anything else renders as English. */
export const pageLang = (lang: string | null | undefined): PageLang => (lang === 'vi' ? 'vi' : 'en')

/**
 * A full, grouped count for prose — en "25,502", vi "25.502" — through vnd.ts's `formatInteger`, the
 * one integer grouping the app has (L-NUMBERS).
 * ⚠️ NOT `formatCount` from src/lib/vnd.ts: that is the COMPACT chip label ("25.5k").
 */
export function formatCountFull(n: number, lang: string): string {
  return formatInteger(n, lang === 'vi' ? 'vi' : 'en')
}

export type LinkedTier = 'all' | 'most' | 'some' | 'none'

/**
 * How much of the stock links out to the portal it came from (`affiliateUrl` set — the same test the
 * card's `isPartnerBooking` and the sitemap's submitted-listing predicate use).
 *
 * ⚠️ `>=`, NOT `===`, FOR "ALL": the two numbers are two queries, and an import landing between them
 * can make `linked` one higher than `total`. That is still "all", never "most".
 */
export function linkedTier(linked: number, total: number): LinkedTier {
  if (total <= 0 || linked <= 0) return 'none'
  if (linked >= total) return 'all'
  return linked * 2 > total ? 'most' : 'some'
}

export const HCMC_NAME = { en: 'Ho Chi Minh City', vi: 'TP. Hồ Chí Minh' } as const
const VIETNAM_NAME = { en: 'Vietnam', vi: 'Việt Nam' } as const

/**
 * The five home and work shapes the rentals copy may name, in the order it names them.
 * `one` is the English singular — a count of 1 must read "1 office", not "1 offices" (Vietnamese has
 * no plural form).
 */
export const RENTAL_KINDS = [
  { slug: 'apartment-rental', en: 'apartments', one: 'apartment', vi: 'căn hộ' },
  { slug: 'house-rental', en: 'houses', one: 'house', vi: 'nhà' },
  { slug: 'room-rental', en: 'rooms', one: 'room', vi: 'phòng trọ' },
  // Owner decision O-45 (2026-09-30): `homestay-serviced` is a home (src/lib/rental-homes.ts), so the
  // homes breakdown names it; without this row the parts stopped adding up to the homes=1 total. Named
  // by the category's own label (taxonomy.ts: "Homestay" / "Homestay"), which covers homestays AND
  // serviced apartments — never "serviced apartments", which would mislabel the homestays in it.
  { slug: 'homestay-serviced', en: 'homestays', one: 'homestay', vi: 'homestay' },
  // taxonomy.ts: `office-rental` is "Office" / "Mặt bằng" — commercial space, not a desk.
  { slug: 'office-rental', en: 'offices', one: 'office', vi: 'mặt bằng' },
] as const

/** The English noun for `n` of a rental kind — singular at exactly 1. */
export function rentalKindNoun(slug: RentalKind, n: number, lang: PageLang): string {
  const k = RENTAL_KINDS.find((x) => x.slug === slug)!
  return lang === 'vi' ? k.vi : n === 1 ? k.one : k.en
}
export type RentalKind = (typeof RENTAL_KINDS)[number]['slug']

export type RentalsFacts = {
  /** Live rentals — the number the robots decision was made on (load-category.ts). */
  total: number
  /** true ONLY when the HCMC count reached the total: a failed or partial count removes the claim. */
  allHcmc: boolean
  linked: LinkedTier
  /** Live count per kind, in RENTAL_KINDS order, zero kinds dropped. */
  kinds: { slug: RentalKind; count: number }[]
  /** The busiest districts, canonical slugs, busiest first. */
  top: DistrictChip[]
  /**
   * Live car / motorbike / bicycle hire in the same category. NOT part of `total`: the lede counts
   * "places for rent", and a car is not a place — but the grid under the lede shows both, so the lede
   * names the vehicles in their own sentence rather than leaving its number short of the grid's.
   */
  vehicles?: { cars: number; motorbikes: number }
  /**
   * The homes among them (SEO wave B, D1b): apartments, houses and rooms, and the office count. With
   * `homes.total > 0` the description, the lede and the preview all count homes — one number
   * (category-copy.d1b.test.ts). Optional so a fixture without it keeps today's wording.
   */
  homes?: HomeFacts
  /** How much of the HOMES is linked — the tier the homes description and lede speak with. */
  homesLinked?: LinkedTier
}

/** Only the kinds with live stock, in display order — a zero is never printed as "0 offices". */
export function rentalKinds(counts: Partial<Record<string, number>>): RentalsFacts['kinds'] {
  return RENTAL_KINDS.map((k) => ({ slug: k.slug, count: counts[k.slug] ?? 0 })).filter((k) => k.count > 0)
}

/**
 * Which headline the stock supports. The query this page exists for is "apartment(s) for rent in
 * Ho Chi Minh City" (~720 searches/month, no matching page before this), so that is the wording —
 * but only while there are apartments to show and every rental is in HCMC.
 */
export type RentalsHeadline =
  | 'apartments-houses-hcmc' | 'apartments-hcmc' | 'rentals-hcmc'
  | 'apartments-cities'
  | 'rentals-vietnam'

/**
 * For the three-city headline (`namedCitiesHold`): every live rental PLACE (`total`), and the live APARTMENTS in each city, because
 * the headline says "Apartments for rent in <city>" of each of them (Opus gate 2026-11-24: counting all places per city let a city
 * with no apartment be named). Counted with the area filter's own predicate (category-data.ts), like `allHcmc`.
 */
export type RentalCityCounts = { total: number; hcmc: number; hanoi: number; daNang: number }

/** Each named city must hold at least this many live apartments before the headline may name it. */
export const NAMED_CITY_FLOOR = 25
/** …and their apartments together at least this share of every live place. */
export const NAMED_CITIES_SHARE = 0.9

/**
 * May the headline say "Apartments for rent"? It named "HCMC, Hanoi & Da Nang" from 2026-11-24 to 11-30, when each city got its own
 * page and the hub's words became "in Vietnam" (HEADLINE_TITLE); the rule still guards the "apartments" claim. (Rankspot, 2026-11-24.) The page's queries are "apartment(s) for rent in Ho Chi
 * Minh City / HCMC / Hanoi", and eno.vn sat at positions 45–70 on them under "Rentals in Vietnam". That fallback took over when the
 * Hanoi and Da Nang partners broke "every rental is in HCMC" (eno-housing-partners, eno-cvr-partner, 11-22/23).
 * ⛔ TRUE OF THE STOCK, NOT ASPIRATIONAL: each city it names holds real apartments (NAMED_CITY_FLOOR), and those apartments are nearly
 * everything listed (NAMED_CITIES_SHARE). 2026-11-24: apartments 6,755 HCMC, 185 Hanoi, 137 Da Nang, of ~7,536 places (161 in Đồng Nai,
 * unnamed). A city that runs out, or stock that spreads elsewhere, drops the claim back to "Rentals in Vietnam", the safe direction, as
 * `allHcmc` does. ⚠️ ONE VARIANT, APARTMENTS ONLY: an "& houses" form would need houses counted per city too, for a claim the house
 * queries are better served by elsewhere (the house-or-villa guide).
 */
export function namedCitiesHold(c: RentalCityCounts): boolean {
  if (c.total <= 0) return false
  if ([c.hcmc, c.hanoi, c.daNang].some((n) => n < NAMED_CITY_FLOOR)) return false
  return c.hcmc + c.hanoi + c.daNang >= NAMED_CITIES_SHARE * c.total
}

export function rentalsHeadline(f: Pick<RentalsFacts, 'allHcmc' | 'kinds'> & { namedCities?: boolean }): RentalsHeadline {
  const has = (s: RentalKind) => f.kinds.some((k) => k.slug === s)
  if (!f.allHcmc) return f.namedCities && has('apartment-rental') ? 'apartments-cities' : 'rentals-vietnam'
  if (has('apartment-rental')) return has('house-rental') ? 'apartments-houses-hcmc' : 'apartments-hcmc'
  return 'rentals-hcmc'
}

/**
 * ⚠️ THE THREE-CITY TITLE FITS 60 CHARACTERS (Seobility measures pixels, ~580; mk1e3-6f's rounds hold titles to 60): with " | eno.vn"
 * where it fits (Vietnamese), without it where it doesn't (English, 56 alone): `rentalsMetadata`, firstThatFits. The English keeps
 * "Ho Chi Minh City" whole over the brand, since that is the query.
 * ⛔ "CĂN HỘ, CHUNG CƯ" IN THE VIETNAMESE (owner 2026-12-21): Vietnamese renters search "thuê chung cư …", and every portal ranking
 * for it titles its page "Cho thuê căn hộ chung cư …"; ours said "căn hộ" alone. The comma keeps serviced flats and studios (not all in
 * a chung cư) inside the words. The H1s (RENTALS_H1, DISTRICT_RENTALS_H1 and their literals in category-text.tsx) say the same.
 */
const HEADLINE_TITLE: Record<RentalsHeadline, Record<PageLang, string>> = {
  'apartments-houses-hcmc': { en: 'Apartments & Houses for Rent in Ho Chi Minh City', vi: 'Cho thuê căn hộ, chung cư và nhà tại TP. Hồ Chí Minh' },
  'apartments-hcmc': { en: 'Apartments for Rent in Ho Chi Minh City', vi: 'Cho thuê căn hộ, chung cư ở TP. Hồ Chí Minh' },
  'rentals-hcmc': { en: 'Rentals in Ho Chi Minh City', vi: 'Cho thuê ở TP. Hồ Chí Minh' },
  // ⛔ "VIETNAM", NOT THE THREE CITIES, SINCE THE CITY PAGES (owner 2026-11-30; rental-cities.ts): each city has its own page
  // titled for its own search, and a hub titled "Apartments for Rent in Ho Chi Minh City, …" competed with the HCMC page for it
  // (Opus plan review). The variant still needs `namedCitiesHold` — apartments are nearly everything listed.
  'apartments-cities': { en: 'Apartments for Rent in Vietnam', vi: 'Cho thuê căn hộ, chung cư tại Việt Nam' },
  // ⚠️ THE FALLBACK IS THE OLD WORDING WITHOUT ITS "— Trusted listings" TAIL (see the header).
  'rentals-vietnam': { en: 'Rentals in Vietnam', vi: 'Cho thuê tại Việt Nam' },
}

/** "a, b and c" / "a, b và c". */
export function joinList(items: string[], lang: PageLang): string {
  if (items.length <= 1) return items[0] ?? ''
  return `${items.slice(0, -1).join(', ')} ${lang === 'vi' ? 'và' : 'and'} ${items[items.length - 1]}`
}

/**
 * `<title>` + meta description for /c/rentals.
 *
 * ⚠️ THE TITLE'S VARIANT IS A PARAMETER, NOT `rentalsHeadline(f)`. The H1 lives in `(index)/layout.tsx`,
 * above the loading boundary, where it may not wait on these counts, so it prints the cached variant
 * (`loadRentalsHeadline`, category-data.ts). The title takes that same value, so the two can never
 * name different variants; the description still says what the live counts say.
 */
export function rentalsMetadata(
  f: RentalsFacts,
  lang: PageLang,
  siteName: string,
  headline: RentalsHeadline,
): { title: string; description: string } {
  const place = f.allHcmc ? HCMC_NAME : VIETNAM_NAME
  const title = firstThatFits([`${HEADLINE_TITLE[headline][lang]} | ${siteName}`, HEADLINE_TITLE[headline][lang]])
  /**
   * ⛔ WITH HOMES, THE DESCRIPTION COUNTS HOMES (SEO wave B, D1b; CS-2 D1b-1): it listed "2,270
   * offices" and ended on "a partner property portal" (peer finding 2a). Now: homes, their kinds, then
   * D-f's sentence over the linked tier of the HOMES (review:
   * the offices' tier said nothing about them; CS-2 D1b-3 had it over places). The
   * robots decision keeps reading the total; the title keeps H1b's cached variant.
   */
  if (f.homes && f.homes.total > 0) {
    return { title, description: withBusiestDistricts(homesDescription(f.homes, place, { en: '', vi: '' }, f.homesLinked ?? f.linked, lang), f.top, lang) }
  }
  const n = formatCountFull(f.total, lang)
  const kinds = f.kinds.map((k) => `${formatCountFull(k.count, lang)} ${rentalKindNoun(k.slug, k.count, lang)}`)
  // D-f (CS-2 D1b-3…5, the same set as the district pages).
  const linkedSentence = rentalsLinkedSentence(f.linked, f.total, lang)
  const linked = linkedSentence ? ` ${linkedSentence}` : ''
  // ⚠️ NO DISTRICT LIST HERE: it took the snippet to ~270 characters, past what a result shows. The
  // districts are linked on the page itself (<RentalsDistricts>), where they carry the anchors.
  const description =
    lang === 'vi'
      ? `${n} tin cho thuê tại ${place.vi}${kinds.length ? `, gồm ${joinList(kinds, 'vi')}` : ''}.${linked}`
      : `${n} ${f.total === 1 ? 'place' : 'places'} for rent in ${place.en}${kinds.length ? `, including ${joinList(kinds, 'en')}` : ''}.${linked}`
  return { title, description: withBusiestDistricts(description, f.top, lang) }
}

/**
 * Under fillDescription's 120-character floor (SEO Site Checkup 2026-11-29: /c/rentals measured 66 — "7,804 homes for rent in
 * Vietnam — 7,687 apartments and 117 houses."), RentalsDistricts' own sentence: "The most listings are in A, B and C." —
 * three districts, then two, then one, whichever fits the result whole.
 */
export function withBusiestDistricts(description: string, top: readonly DistrictChip[], lang: PageLang): string {
  if (description.length >= 120 || !top.length) return description
  for (const k of [3, 2, 1]) {
    if (top.length < k) continue
    const names = joinList(top.slice(0, k).map((d) => (lang === 'vi' ? d.label.vi : d.label.en)), lang)
    const filled = `${description} ${lang === 'vi' ? `Nhiều tin nhất ở ${names}.` : `The most listings are in ${names}.`}`
    if (fitsDescription(filled)) return filled
  }
  return description
}

/**
 * The H1, sentence case (Title Case belongs in <title>).
 * ⚠️ <RentalsHeading> (category-text.tsx) renders these through literal `tr()` calls so the string
 * harvester can pre-translate them; category-text.test.tsx renders all four in both languages and
 * compares them with this map, so the two cannot drift.
 */
/** Too long for the phone's one-line H1, so a phone paints RentalsHeadingShort instead. Here, not in category-text.tsx: that file is
 *  'use client', and the server layout calling a function from it is a 500 on the whole page (measured 2026-11-05). */
export function rentalsHeadlineHasShortForm(headline: RentalsHeadline): boolean {
  return headline === 'apartments-houses-hcmc' || headline === 'apartments-hcmc' || headline === 'apartments-cities'
}

export const RENTALS_H1: Record<RentalsHeadline, Record<PageLang, string>> = {
  'apartments-houses-hcmc': { en: 'Apartments & houses for rent in Ho Chi Minh City', vi: HEADLINE_TITLE['apartments-houses-hcmc'].vi },
  'apartments-hcmc': { en: 'Apartments for rent in Ho Chi Minh City', vi: HEADLINE_TITLE['apartments-hcmc'].vi },
  'rentals-hcmc': { en: 'Rentals in Ho Chi Minh City', vi: HEADLINE_TITLE['rentals-hcmc'].vi },
  'apartments-cities': { en: 'Apartments for rent in Vietnam', vi: HEADLINE_TITLE['apartments-cities'].vi },
  'rentals-vietnam': { en: 'Rentals in Vietnam', vi: HEADLINE_TITLE['rentals-vietnam'].vi },
}

/* ── every other category ─────────────────────────────────────────────────────────────────────── */

/**
 * The sentence a category or district description — and its on-page lede — ends on while nothing in
 * scope is linked. Owner decision 2026-10-04, approved wording in both languages, verbatim.
 * TRUE BY CODE: every listing page renders the Report button whatever the listing is — posted here,
 * linked, a partner's (listings/[id]/(pdp)/page.tsx, SafetyStrip `action`) — and api/report/route.ts
 * takes a report from any signed-in member (`auth: 'profile'`).
 * ⛔ NOT "Every seller has a public trust score and bad listings get reported." / "Mỗi người bán đều có
 * điểm uy tín công khai, và tin xấu sẽ bị báo cáo." (batch 3, retired 2026-10-04): an official partner
 * shows its partner badge instead of a score, and an ownerless storefront shows none at all
 * (src/lib/linked-seller.ts, cardHidesTrust) — which is most of what some unlinked shelves hold — and
 * "tin xấu" reads as "bad news". ⛔ Nor "— fewer fakes, fewer bait prices" (CS-3 claim 3, 2026-10-01):
 * a comparison no code measures.
 * ONE VALUE FOR THE META AND THE PAGE: CategoryLede (category-lede.tsx) and DistrictLede
 * (category-text.tsx) render it as literal `tr()` text for the string harvester, and their tests hold
 * both languages equal to this map.
 */
export const REPORT_SENTENCE: Record<PageLang, string> = {
  en: 'Members can report any listing that breaks the rules.',
  vi: 'Thành viên có thể báo cáo bất kỳ tin vi phạm nào.',
}

/**
 * ⛔ JOBS ARE LINKED FROM JOB SITES (SEO wave B, V2; CS-3 V2-8, approved 2026-10-01). The linked jobs come
 * from job boards and employers' own careers sites (`JOB_BOARDS`, src/lib/job-listing.ts) — "a job site"
 * covers both. The category description uses these; every district surface — the description and the
 * on-page lede alike — takes the same noun through `sourceNoun` (the lede said "a source site" while the
 * description beside it said "a job site").
 */
export const JOBS_LINKED_SENTENCE: Record<Exclude<LinkedTier, 'none'>, Record<PageLang, string>> = {
  all: { en: 'Every listing here links to its original on a job site.', vi: 'Mỗi tin ở đây đều dẫn tới tin gốc trên trang tuyển dụng.' },
  most: { en: 'Most listings here link to their original on a job site.', vi: 'Phần lớn tin ở đây dẫn tới tin gốc trên trang tuyển dụng.' },
  some: { en: 'Some listings here link to their original on a job site.', vi: 'Một số tin ở đây dẫn tới tin gốc trên trang tuyển dụng.' },
}
const JOBS_NOUN = { en: 'a job site', vi: 'trang tuyển dụng' } as const

/**
 * ⛔ /c/teachers SPEAKS TO THE PEOPLE HIRING (teacher visibility plan B3, approved in the plan, 2026-10-18). It was
 * "Teachers in Vietnam" over a description written for teachers ("…looking for work…", then the share gate), while the
 * people who search for the page and can act on it — schools, centres and parents — are looking for a teacher (site
 * audit §2.7). So the description opens with what THAT reader does ("Find …" / "Tìm …"), never with the teacher's
 * job search: "looking for work" / "đang tìm việc" is the clause that made the old one a teacher's page, and whether
 * the Vietnamese should say it at all is one of counsel's wording questions (the counsel brief, Q4.3).
 * Teachers are still people, not listings (owner, 2026-09-30): no seller-trust or bait-price claim anywhere here.
 *
 * EVERY CLAIM WAS CHECKED AGAINST THE CODE AND THE 93 LIVE PROFILES (2026-10-18: GET /api/listings?category=teachers
 * and each profile page's ProfilePage JSON-LD), and each holds without a count:
 *   · experience — the band ("How long have you been teaching?") is required to publish (profile.ts, the `teaching`
 *     step) and all 93 show one. Shows, never "experienced": 7 of them say "Under 1 year".
 *   · qualifications — 92 of 93 list a degree or a certificate; the 93rd states them in its headline and About text.
 *     They are data the teacher typed, never documents anyone checked (profile.ts, "QUALIFICATIONS ARE DATA") — so
 *     never "verified".
 *   · "some" intro videos — 26 of 93 show one. Required of every NEW profile 2026-10-16..25, recommended since (constants.ts history),
 *     optional for the profiles made before it, so "some" stays true as the share grows; "every" is false today.
 *   · English, IELTS and subject teachers — the live subcategories (taxonomy.ts): IELTS & exams 60, English 24,
 *     Subjects in English 9.
 *   · who may write — any signed-in account, within a daily limit on NEW chats (the teacher DM ladder, dm-quota.ts;
 *     TEACHERS_CONTACT_SENTENCE below has the rule). "Message them" promises no number, so a changed limit cannot
 *     make it stale.
 * ⛔ NO "NATIVE" AND NO "VERIFIED", in either language (never "bản ngữ"): 74 of the 93 are not native speakers, and
 * the category page vouches for nobody. ⛔ NO COUNT in the title or the description — the lede counts
 * (category-lede.tsx), at render.
 *
 * TEACHERS_PROFILE_SENTENCE is the lede's sentence after the count, word for word (category-lede.tsx renders it as a
 * literal tr() pair; category-lede.test.tsx holds the two equal), so the page and its description say one thing. Both
 * print it only over live profiles (total > 0; the description through teachersDescription): with none, it would
 * describe what nobody shows.
 * ⚠️ THE VIETNAMESE NAMES THE PROFILE'S OWN SECTIONS — "Kinh nghiệm", "Bằng cấp và chứng chỉ", "Video giới thiệu"
 * (teacher-profile-view.tsx). "Bằng cấp" alone means degrees, and the English "qualifications" covers certificates too.
 */
export const TEACHERS_PROFILE_SENTENCE: Record<PageLang, string> = {
  en: 'Profiles show experience and qualifications; some have an intro video.',
  vi: 'Hồ sơ nêu kinh nghiệm, bằng cấp và chứng chỉ; một số có video giới thiệu.',
}
/**
 * Hiring side first (above). The Vietnamese is a literal translation of the English, an interim like TEACHERS_H1's
 * (which says why): no "nước ngoài", no "đang tìm việc". Each stays within 160 NFC code points, the length the
 * descriptions here are held to (category-copy.test.ts).
 */
const TEACHERS_DESCRIPTION: Record<PageLang, { lead: string; close: string }> = {
  en: { lead: 'Find English, IELTS and subject teachers in Vietnam.', close: 'Message them on eno.' },
  vi: { lead: 'Tìm giáo viên dạy tiếng Anh, IELTS và các môn học tại Việt Nam.', close: 'Nhắn tin trên eno.' },
}

/**
 * The /c/teachers meta description (and og/twitter: `(index)/page.tsx` mirrors it through pageShare): the lead, then
 * TEACHERS_PROFILE_SENTENCE, then the close.
 * ⛔ THE PROFILE SENTENCE ONLY OVER LIVE PROFILES, AS ON THE PAGE (review round 2, owner 2026-10-18: "go with
 * recommended"). `live` is the count the page's generateMetadata already holds — the one its robots decision and the
 * lede read (load-category.ts, one cache()'d call per render). At 0 the description is the lead and the close alone: an
 * emptied /c/teachers stays indexable through stale-noindex.ts's 14-day window, and its snippet would say "some have an
 * intro video" over no profile at all.
 */
function teachersDescription(lang: PageLang, live: number): string {
  const { lead, close } = TEACHERS_DESCRIPTION[lang]
  return live > 0 ? `${lead} ${TEACHERS_PROFILE_SENTENCE[lang]} ${close}` : `${lead} ${close}`
}

/**
 * The /c/teachers H1, sentence case — what the people hiring search for (plan B3: "Find English teachers in Vietnam").
 * <TeachersHeading> (category-lede.tsx) renders it through a literal `tr()` pair so the string harvester can
 * pre-translate it; category-lede.test.tsx holds the two equal, and category-copy.test.ts holds `(index)/layout.tsx`'s
 * <h1> to <TeachersHeading> on this row. The <title> is this in Title Case (teachersTitle).
 * ⚠️ THE VIETNAMESE IS AN INTERIM, LITERAL TRANSLATION OF THE ENGLISH. The school-side Vietnamese (title, H1, lede and
 * description) waits for counsel's wording — plan C1 and decision 4, the counsel brief's Q4 — and for a native speaker
 * (decision 8); their answer to Q4 may replace this. Until then it says what the English says, and no more:
 *   ⛔ NO "NƯỚC NGOÀI" ("foreign"). Nothing in code keeps a Vietnamese teacher off this page — the nationality picker
 *     offers Vietnam among its first choices (teachers/countries.ts COMMON_TEACHER_NATIONALITIES) — so "foreign" would
 *     describe today's profiles, not a rule; and the brief asks counsel whether a section built for foreign teachers
 *     falls under the employment-services rules at all (Q1.1).
 *   ⛔ NO "cung cấp / giới thiệu / cho thuê giáo viên" (plan C1): eno does not supply, refer or lease teachers — the
 *     reader finds them ("Tìm").
 */
export const TEACHERS_H1: Record<PageLang, string> = {
  en: 'Find English teachers in Vietnam',
  vi: 'Tìm giáo viên tiếng Anh tại Việt Nam',
}

/**
 * The limit every /c/teachers `<title>` is held to, site name included, in NFC code points — the count
 * (home)/home-metadata.test.ts uses. Past it, a results page is likely to cut the end off.
 */
const TITLE_MAX = 60
const codePoints = (s: string) => [...s.normalize('NFC')].length

/**
 * The /c/teachers `<title>`: the H1 (Title Case in English), then — in English, only while POSTING_IS_FREE holds, and
 * only where it fits — that messaging a teacher is free.
 * ⛔ "FREE" IS READ FROM THE FLAG, NEVER TYPED (site-identity.ts POSTING_IS_FREE, which cites the clauses it rests on:
 * Regulations Art. 8 and the Terms' Fees section — "contacting sellers … currently free", and a teacher is the seller of
 * their profile). The day a fee is announced the tail goes with the flag, and nothing else here needs finding by grep.
 * No edition gate: the Fees paragraph that says so is the same on both editions (terms/page.tsx `id: 'fees'`), and no
 * code path charges for a message.
 * ⛔ THE TAIL GOES BEFORE THE TITLE PASSES TITLE_MAX — never the site name, never the H1. "… — Free to Message | eno.vn"
 * is 59; on eno.forum, whose name is three characters longer, it would be 62, so there the title is the H1 and the
 * site name. Measured from the site name it is given, not keyed on the edition.
 * ⚠️ NO VIETNAMESE TAIL, FOR NOW: the literal one ("— nhắn tin miễn phí") takes the interim title to 65 on eno.vn, and
 * whether the school-side Vietnamese says "miễn phí" is part of the same counsel wording (Q4.1 — both proposed titles
 * carry it). TEACHERS_H1 has the rule.
 * ⛔ NO COUNT in a `<title>` (the plan's rule: a cached head goes stale).
 */
function teachersTitle(lang: PageLang, siteName: string): string {
  const head = lang === 'vi' ? TEACHERS_H1.vi : 'Find English Teachers in Vietnam'
  const site = ` | ${siteName}`
  const free = lang === 'en' && POSTING_IS_FREE ? ' — Free to Message' : ''
  return codePoints(`${head}${free}${site}`) <= TITLE_MAX ? `${head}${free}${site}` : `${head}${site}`
}

/**
 * What a /c/teachers/<district> lede says after its count, where any other category states
 * REPORT_SENTENCE (owner 2026-09-30: teachers are people, not listings; CS-3 claim 6). It is the
 * /c/teachers lede's own contact sentence, word for word in both languages (category-lede.tsx — the
 * test holds the two together), and DistrictLede's English tr() literal (category-text.tsx).
 * ⛔ WHO MAY WRITE IS A DAILY LADDER, NOT A BUSINESS-ONLY GATE (owner, 2026-10-13 — the teacher DM
 * ladder, src/lib/teachers/dm-quota.ts): any signed-in account may start chats with a few new
 * teachers a day, more with a live identity check, most as a verified business (teachers/constants.ts
 * TEACHER_DM_LIMITS). So the sentence names schools and companies first and "other members" after
 * them. It said "Schools and companies can message a teacher" while only a business account could
 * open a teacher thread (2026-09-30 → 2026-10-13); that is no longer true by code. It states no
 * limit, so a changed number cannot make it stale. What IS still true by code, and all it promises
 * about contact details: the phone, email and CV reach a thread only after the teacher taps Share in
 * it (src/lib/teachers/share.ts).
 * ⚠️ THE PAGE ONLY. The district DESCRIPTION keeps no tail for teachers (CS-3 V2-9b, approved as "the
 * count, nothing after it"), so here — and only here — the lede says more than the meta; it says
 * nothing the meta contradicts. category-text.test.tsx pins both shapes.
 */
export const TEACHERS_CONTACT_SENTENCE: Record<PageLang, string> = {
  en: 'Schools, companies and other members can message a teacher; their phone, email and CV are shared only when the teacher chooses to.',
  vi: 'Trường học, công ty và các thành viên khác có thể nhắn tin cho giáo viên; số điện thoại, email và CV chỉ được chia sẻ khi giáo viên đồng ý.',
}

/**
 * `<title>` + meta description for /c/<category> when it is not rentals with a cached headline, in the
 * page's language (SEO wave B, V2; copy sheet CS-3, approved by the owner 2026-10-01).
 *
 * ⛔ NO "— Trusted listings" IN ANY TITLE (CS-3 claim 2, owner 2026-10-01): nothing verifies a listing,
 * and on /c/teachers it called people "listings". Every tier reads "{name} in Vietnam: {aisles} | eno.vn" —
 * the page's own H1 ("{nameVi} ở Việt Nam" in Vietnamese, `(index)/layout.tsx`) followed by its first aisles
 * (categoryTitle). ⚠️ THE TITLE NO LONGER EQUALS THE H1 (owner 2026-11-29: "end rule yes if it doesnt change much
 * elsewhere" — the title feeds only <title> and the share card; H1, crumbs and JSON-LD are untouched). Except
 * /c/teachers, whose title and H1 are written for the people hiring (TEACHERS_H1, teachersTitle; plan B3, 2026-10-18).
 * ⛔ THE CLOSING SENTENCE FOLLOWS THE LINKED TIER. Nothing linked: REPORT_SENTENCE (it replaced the
 * trust-score claim, which electronics and furniture once carried over shelves in which every sampled
 * row — 100/100, 2026-09-27 — links out to a source shop). Linked tiers say where the listing opens
 * instead: retail "a source site", jobs "a job site", rentals D-f's sentence (this branch runs for
 * /c/rentals when the cached headline is null, CS-3 V2-10 — never "partner").
 */
export function categoryMetadata(
  cat: { slug: string; name: string; nameVi?: string | null },
  linked: LinkedTier,
  siteName: string,
  lang: PageLang = 'en',
  /**
   * The category's live count (load-category.ts `live`). Only /c/teachers reads it (teachersDescription).
   * ⛔ LEFT OUT IT IS 0 — a caller that does not pass the count claims nothing about what profiles show.
   */
  live = 0,
): { title: string; description: string } {
  if (cat.slug === 'teachers') return { title: teachersTitle(lang, siteName), description: teachersDescription(lang, live) }
  const name = lang === 'vi' ? cat.nameVi || cat.name : cat.name
  // What the page's searches say ("cars for sale vietnam", "used cars for sale in vietnam": Search Console, 2026-12-31), where the aisles read "Motorbike, Bicycle, Car".
  const title = cat.slug === 'vehicles'
    ? firstThatFits(lang === 'vi' ? [`Mua bán ô tô, xe máy cũ ở Việt Nam | ${siteName}`] : [`Used Cars & Motorbikes for Sale in Vietnam | ${siteName}`])
    : categoryTitle(cat.slug, lang === 'vi' ? `${name} ở Việt Nam` : `${name} in Vietnam`, lang, siteName)
  const lead = lang === 'vi' ? `Xem tin ${name.toLowerCase()} tại Việt Nam.` : `Browse ${name.toLowerCase()} for expats in Vietnam.`
  const tail =
    linked === 'none' ? REPORT_SENTENCE[lang]
    : cat.slug === 'rentals' ? RENTALS_LINKED_SENTENCE[linked][lang]
    : cat.slug === 'jobs' ? JOBS_LINKED_SENTENCE[linked][lang]
    : CATEGORY_LINKED_SENTENCE[linked][lang]
  return { title, description: `${lead} ${tail}` }
}

/**
 * "{name} in Vietnam: Sofa, Tables, Beds | eno.vn" — the H1's words, then the category's first aisles as the taxonomy names
 * them (categoryKinds), as many as fit the result (SEO Site Checkup 2026-11-29, "Keywords usage": "Home in Vietnam | eno.vn"
 * named none of the words the page is about). Three aisles, then two, then one, then none — firstThatFits' 60 characters
 * and pixels.
 */
export function categoryTitle(slug: string, head: string, lang: PageLang, siteName: string): string {
  // Not "Other", and not an aisle that repeats the category's own word ("Sports in Vietnam: Sportswear, Sports shoes").
  const word = head.replace(/ (in|ở) Việt ?Nam$| in Vietnam$/i, '').toLowerCase()
  const kinds = categoryKinds(slug)
    .map((x) => (lang === 'vi' ? x.nameVi || x.name : x.name))
    .filter((n) => !/^(other\b|khác)/i.test(n) && !n.toLowerCase().includes(word))
    .slice(0, 3)
  const withKinds = [3, 2, 1].filter((k) => kinds.length >= k).map((k) => `${head}: ${kinds.slice(0, k).join(', ')} | ${siteName}`)
  return firstThatFits([...withKinds, `${head} | ${siteName}`, head])
}

/**
 * The JSON-LD BreadcrumbList names of a category and a district page, in the page's language, equal to
 * the visible crumbs: the site's own name (`{SITE_NAME}`) and the category's own name
 * (`<Bilingual en={cat.name} vi={cat.nameVi || cat.name} />`). SEO wave B, V2 (CS-3 V2-7, V2-11, V2-12):
 * the Vietnamese rendering read Home / Rentals / Quận 1.
 * ⛔ THE ROOT IS THE SITE'S NAME, NOT "Home" / "Trang chủ" (NAV-10, UX3 2026-10-05): the category
 * furniture-appliances is called "Home" in English, so its trail read "Home / Home". `siteName` defaults
 * to this build's SITE_NAME — eno.forum's crumbs must not name eno.vn.
 */
export function crumbNames(
  cat: { name: string; nameVi?: string | null },
  lang: PageLang,
  siteName: string = SITE_NAME,
): { home: string; category: string } {
  return { home: siteName, category: lang === 'vi' ? cat.nameVi || cat.name : cat.name }
}

/**
 * The sentence that closes a category description whose stock is linked. Also rendered by
 * CategoryLede (src/components/marketplace/category-lede.tsx) as literal `tr()` pairs — the tests in
 * category-text.test.tsx and category-lede.test.tsx keep the two identical.
 * ⛔ "A SOURCE SITE", NOT "A PARTNER SITE" (2026-10-01). Since the owner's decision that day the word
 * "partner" means one thing on eno — a company with a SIGNED AGREEMENT (the badge's tooltip,
 * partner-badge.tsx) — and the shops this stock is linked from (Tiki, CellphoneS, FPT Shop…) hold none;
 * their badge was withdrawn. The sentence says where the listing points, and claims no relationship.
 */
export const CATEGORY_LINKED_SENTENCE: Record<Exclude<LinkedTier, 'none'>, Record<PageLang, string>> = {
  all: { en: 'Every listing here links to its original on a source site.', vi: 'Mỗi tin ở đây đều dẫn tới tin gốc trên trang nguồn.' },
  most: { en: 'Most listings here link to their original on a source site.', vi: 'Phần lớn tin ở đây dẫn tới tin gốc trên trang nguồn.' },
  some: { en: 'Some listings here link to their original on a source site.', vi: 'Một số tin ở đây dẫn tới tin gốc trên trang nguồn.' },
}

/* ── category × district ──────────────────────────────────────────────────────────────────────── */

/**
 * ⛔ THE RENTALS "WHERE THE LISTING OPENS" SENTENCE — NEUTRAL, NAMING NOBODY (SEO wave B, decision D-f;
 * copy sheet CS-2 D1-14…D1-17, approved 2026-09-30). The imports are reference listings copied from
 * Batdongsan, Rever, Chợ Tốt Nhà, Muaban and Honeycomb House (import-sellers.ts); no code or contract
 * records a partnership, so "a partner property portal" was a claim. The listing page names the site
 * itself. ⛔ Retail no longer says "partner site" either (2026-10-01), when the affiliate stores lost the
 * partner badge: "partner" now means only the signed-agreement Official partner badge, so every other
 * linked row is from "a source site" (CATEGORY_LINKED_SENTENCE, sourceNoun).
 * ONE SET for every rentals surface — the district description and lede, and /c/rentals' description
 * and lede — so the languages and the pages cannot drift. `one` is the singular form, for a total of 1
 * (where the tier can only be `all`, linkedTier).
 */
export const RENTALS_LINKED_SENTENCE: Record<Exclude<LinkedTier, 'none'> | 'one', Record<PageLang, string>> = {
  all: { en: 'Every listing links to its original ad on another listing site.', vi: 'Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.' },
  most: { en: 'Most listings link to their original ads on other listing sites.', vi: 'Phần lớn tin dẫn tới tin gốc trên các trang đăng tin khác.' },
  some: { en: 'Some listings link to their original ads on other listing sites.', vi: 'Một số tin dẫn tới tin gốc trên các trang đăng tin khác.' },
  one: { en: 'It links to its original ad on another listing site.', vi: 'Tin này dẫn tới tin gốc trên một trang đăng tin khác.' },
}

/** The D-f sentence for a rentals scope of `total`, or '' when nothing in it is linked. */
export function rentalsLinkedSentence(tier: LinkedTier, total: number, lang: PageLang): string {
  if (tier === 'none') return ''
  return RENTALS_LINKED_SENTENCE[total === 1 ? 'one' : tier][lang]
}

/**
 * ⛔ WHAT A RENTALS PAGE CALLS ITS PLACE IN THE TITLE, H1 AND DESCRIPTION — searchers' words (SEO wave
 * B, decision D-d; CS-2 D1-L1…L3). `d2` owns "District 2 / Thảo Điền" searches (D0 moved the Thảo Điền
 * spellings into its scope, so "(Thao Dien)" is true of it); `d9` drops "(Thu Duc)" so it does not
 * compete with the Thủ Đức page. Everything else — the breadcrumb, the chips, the rent block — keeps
 * the DISTRICTS labels.
 */
export const RENTALS_PLACE_LABEL: Record<string, { en: string; vi: string }> = {
  d2: { en: 'District 2 (Thao Dien)', vi: 'Quận 2 (Thảo Điền)' },
  d9: { en: 'District 9', vi: 'Quận 9' },
  'thu-duc': { en: 'Thu Duc City', vi: 'TP Thủ Đức' },
}
export function rentalsPlaceLabel(slug: string, place: { en: string; vi: string }): { en: string; vi: string } {
  return Object.hasOwn(RENTALS_PLACE_LABEL, slug) ? RENTALS_PLACE_LABEL[slug] : place
}

/**
 * THE HOMES IN A RENTALS SCOPE (SEO wave B, D1): apartments, houses and rooms — HOME_RENTAL_SUBCATS,
 * the one list — out of the page's per-subcategory counts. Offices, nightly stays and rows with no
 * subcategory are rentals (the page's `total`, which the robots floor reads) but not homes.
 * `offices` is the `office-rental` count ALONE: the "Also here" link opens exactly those rows, so it
 * may never be `total − homes` (CS-2 D1-9 — that difference holds hotels and untyped rows too).
 */
export type HomeFacts = {
  total: number
  /** Home kinds with stock, in RENTAL_KINDS order. */
  kinds: RentalsFacts['kinds']
  offices: number
}
export function homeFacts(bySub: Partial<Record<string, number>>): HomeFacts {
  const homes = Object.fromEntries(HOME_RENTAL_SUBCATS.map((s) => [s, bySub[s] ?? 0]))
  const kinds = rentalKinds(homes)
  return { total: kinds.reduce((n, k) => n + k.count, 0), kinds, offices: bySub['office-rental'] ?? 0 }
}

/**
 * ⛔ WHETHER A RENTALS DISTRICT PAGE LISTS ONLY ITS HOMES (D1). Yes while it has homes — but NOT when
 * the homes alone are under the indexing floor while the page's `total` (which the robots decision
 * reads, order rule 3) is at or over it: /c/rentals/cu-chi held 2 homes among 90 rentals (land,
 * warehouses, shopfronts; 2026-09-30), and a homes-only view would have been an indexable page of two
 * cards (both reviewers, D1 round 2). Such a page keeps today's all-rentals view and wording. So an
 * indexable page always lists at least the floor. `floor` is MIN_INDEXABLE_LISTINGS, passed in to keep
 * this file free of server imports.
 */
export function listsHomesOnly(homes: HomeFacts | null | undefined, total: number, floor: number): boolean {
  if (!homes || homes.total === 0) return false
  return homes.total >= floor || total < floor
}

/**
 * Which headline a rentals district page may print (D-a): "Apartments & Houses" only while it lists
 * both, "Apartments" while it lists apartments and no house, else null — today's "Rentals in …".
 * The same rule as `rentalsHeadline` for /c/rentals, but "& Houses" takes TWO houses: at one, the lede says "1 house" and the
 * H1's "houses" was in no text on the page (Seobility crawl 10, /c/rentals/binh-thanh: 622 apartments and 1 house).
 */
export type DistrictRentalsHeadline = 'apartments-houses' | 'apartments'
export function districtRentalsHeadline(h: HomeFacts | null | undefined): DistrictRentalsHeadline | null {
  if (!h || h.total === 0) return null
  const has = (s: RentalKind) => h.kinds.some((k) => k.slug === s)
  if (!has('apartment-rental')) return null
  return (h.kinds.find((k) => k.slug === 'house-rental')?.count ?? 0) >= 2 ? 'apartments-houses' : 'apartments'
}

/**
 * The rentals district H1 before the place (sentence case, like RENTALS_H1). <RentalsDistrictHeading>
 * renders these as literal `tr()` pairs; category-text.test.tsx holds the two equal.
 */
export const DISTRICT_RENTALS_H1: Record<DistrictRentalsHeadline, Record<PageLang, string>> = {
  'apartments-houses': { en: 'Apartments & houses for rent in', vi: 'Cho thuê căn hộ, chung cư và nhà tại' },
  apartments: { en: 'Apartments for rent in', vi: 'Cho thuê căn hộ, chung cư tại' },
}
const DISTRICT_RENTALS_TITLE: Record<DistrictRentalsHeadline, Record<PageLang, string>> = {
  'apartments-houses': { en: 'Apartments & Houses for Rent in', vi: DISTRICT_RENTALS_H1['apartments-houses'].vi },
  apartments: { en: 'Apartments for Rent in', vi: DISTRICT_RENTALS_H1.apartments.vi },
}
/** ", HCMC" / ", TP.HCM" — the short city the rentals titles and descriptions use (CS-2 conventions). */
export const HCMC_SHORT = { en: 'HCMC', vi: 'TP.HCM' } as const

/** "{a} apartments, {h} houses and {r} rooms" — only kinds with stock; English singular at 1. */
export function homeKindsList(kinds: RentalsFacts['kinds'], lang: PageLang): string {
  return joinList(kinds.map((k) => `${formatCountFull(k.count, lang)} ${rentalKindNoun(k.slug, k.count, lang)}`), lang)
}

/** A rent-index figure's kind as a description names it: the rent block's labels (district-rent.tsx), short enough for a result. */
const RENT_CELL_SHORT: Record<RentCellKind, Record<PageLang, string>> = {
  studio: { en: 'studio', vi: 'studio' },
  br1: { en: '1 bedroom', vi: '1 phòng ngủ' },
  br2: { en: '2 bedrooms', vi: '2 phòng ngủ' },
  br3plus: { en: '3+ bedrooms', vi: 'từ 3 phòng ngủ' },
  apartment: { en: 'apartment', vi: 'căn hộ' },
  house: { en: 'house', vi: 'nhà nguyên căn' },
  room: { en: 'room', vi: 'phòng trọ' },
}

/**
 * "Median asking rent a month: studio 5.8 million đ, 1 bedroom 23 million đ." — the first `k` of the figures the district's
 * rent block prints (district-rent-cells.ts publishableCells, in its order). '' with none.
 * ⚠️ THE CALLER ROUNDS (rent-index.ts roundForDisplay, as the block does): this file ships to the browser in category-text.tsx,
 * and the rent index's module does not need to.
 */
export function districtRentSentence(cells: readonly RentCell[], lang: PageLang, k = cells.length): string {
  const parts = cells.slice(0, k).map((c) => `${RENT_CELL_SHORT[c.kind][lang]} ${vndWords(c.median, lang)}`)
  if (!parts.length) return ''
  return lang === 'vi' ? `Giá thuê chào trung vị mỗi tháng: ${parts.join(', ')}.` : `Median asking rent a month: ${parts.join(', ')}.`
}

/**
 * The homes description (CS-2 D1-7 / D1b-1): count, place, kinds, then D-f's sentence. Before that sentence it fits 160
 * characters in the longest case (category-copy.test.ts). (It also promised the free availability check until that feature was
 * removed on 2026-11-25.)
 * `city` is the ", HCMC" suffix or ''.
 * ⛔ ONE KIND IS COUNTED ONCE, by its own noun (OpenSEO audit 2026-12-07: 38 district pages read "230 homes for rent in District
 * 1, HCMC — 230 apartments."). `rent`, a district page's rent-index figures (empty elsewhere), goes between the head and D-f's
 * sentence, as many figures as keep the whole within the result (fitsDescription, 155): what a searcher asks of an "apartment
 * for rent district 1" result is what it costs. With none that fits, the description is as it was.
 */
export function homesDescription(
  h: HomeFacts,
  place: { en: string; vi: string },
  city: Record<PageLang, string>,
  linked: LinkedTier,
  lang: PageLang,
  rent: readonly RentCell[] = [],
  longPlace = false,
): string {
  const n = formatCountFull(h.total, lang)
  const tail = rentalsLinkedSentence(linked, h.total, lang)
  const where = lang === 'vi' ? `tại ${place.vi}${city.vi}` : `in ${place.en}${city.en}`
  const one = h.kinds.length === 1 ? h.kinds[0] : null
  const head = one
    ? lang === 'vi'
      ? `${n} ${rentalKindNoun(one.slug, h.total, 'vi')} cho thuê ${where}.`
      : `${n} ${rentalKindNoun(one.slug, h.total, 'en')} for rent ${where}.`
    : lang === 'vi'
      ? `${n} chỗ ở cho thuê ${where} — ${homeKindsList(h.kinds, 'vi')}.`
      : `${n} ${h.total === 1 ? 'home' : 'homes'} for rent ${where} — ${homeKindsList(h.kinds, 'en')}.`
  const join = (...parts: string[]) => parts.filter(Boolean).join(' ')
  // The HCMC page (DistrictFacts.longPlace): as many medians as fit rather than the kinds, which the page itself lists (owner, 2026-12-25).
  if (longPlace && rent.length) {
    const count = lang === 'vi' ? `${n} chỗ ở cho thuê ${where}.` : `${n} ${h.total === 1 ? 'home' : 'homes'} for rent ${where}.`
    for (let k = rent.length; k > 1; k--) {
      const s = join(count, districtRentSentence(rent, lang, k), tail)
      if (fitsDescription(s)) return s
    }
  }
  for (let k = rent.length; k > 0; k--) {
    const s = join(head, districtRentSentence(rent, lang, k), tail)
    if (fitsDescription(s)) return s
  }
  return join(head, tail)
}

export type DistrictFacts = {
  category: { slug: string; name: string; nameVi: string }
  place: { en: string; vi: string }
  /** A curated DISTRICTS place — i.e. in HCMC, so the city can be named after it. */
  inHcmc: boolean
  /**
   * Rentals: the city a non-curated place is in (rental-cities.ts `short`), named after it as HCMC is after a curated one —
   * "Apartments for Rent in Tay Ho, Hanoi" (owner 2026-11-30: the Hanoi and Da Nang pages never named their city). Unused
   * while `inHcmc`, and on a city page (null there: the place IS the city).
   */
  city?: { en: string; vi: string } | null
  total: number
  linked: LinkedTier
  /**
   * Rentals only (SEO wave B, D1): the homes in scope, and how much of THEM is linked. With
   * `homes.total > 0` the page lists only homes, so the title, H1 and description speak of them;
   * `total` stays every rental in scope (the robots floor reads it).
   */
  homes?: HomeFacts | null
  homesLinked?: LinkedTier
  /** The Ho Chi Minh City page, whose place says three names: its title may leave "& Houses" out to keep them all. */
  longPlace?: boolean
  /** Rentals in HCMC: the rent block's figures (district-rent-cells.ts publishableCells), rounded as it prints them. */
  rent?: readonly RentCell[]
}

/**
 * What the linked rows are linked FROM. Rentals: another listing site (D-f — no partnership is
 * claimed); jobs: a job site (CS-3 V2-8, JOBS_NOUN); retail and everything else: a source site.
 * ⛔ NEVER "a partner site" (2026-10-01), when "partner" came to mean a signed agreement and the
 * affiliate stores lost the badge: the job boards and shop catalogues we import from are not partners —
 * "partner" is reserved for the signed-agreement Official partner badge (/partners; see
 * CATEGORY_LINKED_SENTENCE).
 * ONE NOUN PER CATEGORY for the district description and the district lede, so the two cannot drift.
 */
export function sourceNoun(categorySlug: string): { en: string; vi: string } {
  if (categorySlug === 'rentals') return { en: 'another listing site', vi: 'một trang đăng tin khác' }
  if (categorySlug === 'jobs') return JOBS_NOUN
  return { en: 'a source site', vi: 'trang nguồn' }
}

/**
 * The linked sentence after a district count. `total` picks the singular: /c/rentals/can-gio held ONE
 * rental on 2026-09-27 and read "1 place for rent … Every one links …" (VI "Tất cả đều …"). At a count
 * of 1 the tier can only be "all" (linkedTier), so the one form covers it.
 */
export function districtLinkedSentence(
  tier: Exclude<LinkedTier, 'none'>,
  categorySlug: string,
  lang: PageLang,
  total: number,
): string {
  // Rentals: D-f's own sentences (CS-2 D1-14…17), not the retail frame with a swapped noun.
  if (categorySlug === 'rentals') return rentalsLinkedSentence(tier, total, lang)
  const p = sourceNoun(categorySlug)[lang]
  if (total === 1) return lang === 'vi' ? `Tin này dẫn tới tin gốc trên ${p}.` : `It links to its original listing on ${p}.`
  if (lang === 'vi') {
    return { all: `Tất cả đều dẫn tới tin gốc trên ${p}.`, most: `Phần lớn dẫn tới tin gốc trên ${p}.`, some: `Một số tin dẫn tới tin gốc trên ${p}.` }[tier]
  }
  return {
    all: `Every one links to its original listing on ${p}.`,
    most: `Most link to their original listing on ${p}.`,
    some: `Some link to their original listing on ${p}.`,
  }[tier]
}

/** `<title>` + meta description for /c/<category>/<district>. */
/** What every district page's listings offer (its sort control's Newest, its Filters) — districtMetadata's filler below the floor. */
export const DISTRICT_TOOLS_SENTENCE: Record<PageLang, string> = {
  en: 'Sort them by newest and narrow them with filters.',
  vi: 'Sắp xếp theo tin mới nhất và thu hẹp bằng bộ lọc.',
}

export function districtMetadata(f: DistrictFacts, lang: PageLang, siteName: string): { title: string; description: string } {
  /**
   * ⛔ RENTALS WITH HOMES: "Apartments & Houses for Rent in District 7 (Phu My Hung), HCMC" (D-a),
   * and a description that counts homes and never names an office (D1, v3; its free-check sentence went 2026-11-25).
   * With no apartment the title keeps today's wording below; with no home at all, so does the
   * description (the page then lists every rental).
   */
  const homes = f.category.slug === 'rentals' && f.homes && f.homes.total > 0 ? f.homes : null
  if (homes) {
    const named = f.inHcmc ? HCMC_SHORT : f.city ?? null
    const short = named ? { en: `, ${named.en}`, vi: `, ${named.vi}` } : { en: '', vi: '' }
    const headline = districtRentalsHeadline(homes)
    const description = homesDescription(homes, f.place, short, f.homesLinked ?? 'none', lang, f.rent, f.longPlace)
    if (headline) {
      const place = lang === 'vi' ? f.place.vi : f.place.en
      // Within ~60 characters: the site's name goes first, then ", HCMC" (Seobility, 2026-11-23: 621 px against ~580).
      const head = `${DISTRICT_RENTALS_TITLE[headline][lang]} ${place}`
      /**
       * ⛔ THE HCMC PAGE KEEPS ITS PLACE, NOT "& HOUSES" (owner, 2026-12-25): "apartment hcmc" alone is searched 1,900 times a month and the
       * page never said HCMC; 5,105 of its 5,177 homes are apartments. The H1 still names both. English only: the Vietnamese fits.
       */
      const last = f.longPlace && lang === 'en' ? `${DISTRICT_RENTALS_TITLE.apartments.en} ${place}` : head
      return { title: firstThatFits([`${head}${short[lang]} | ${siteName}`, `${head}${short[lang]}`, head, last]), description }
    }
    return { title: districtMetadata({ ...f, homes: null }, lang, siteName).title, description }
  }
  const city = f.inHcmc ? `, ${HCMC_NAME[lang]}` : f.category.slug === 'rentals' && f.city ? `, ${f.city[lang]}` : ''
  const n = formatCountFull(f.total, lang)
  /**
   * The tail after the count. Nothing linked: REPORT_SENTENCE — the on-page DistrictLede's own tail
   * (category-text.tsx; the test holds the two equal) — except on teachers, which gets none at all
   * (CS-3 V2-9b: people, not listings; the lede states TEACHERS_CONTACT_SENTENCE there). Linked: where
   * the listings open, jobs naming "a job site" (CS-3 V2-8d, through sourceNoun).
   */
  const districtTail = (l: PageLang): string =>
    f.linked === 'none' ? (f.category.slug === 'teachers' ? '' : REPORT_SENTENCE[l])
    : districtLinkedSentence(f.linked, f.category.slug, l, f.total)
  /**
   * Under fillDescription's 120-character floor (SEO Site Checkup 2026-11-29: "30 fashion listings in Binh Trung. Members can
   * report…", 88), what every district page offers goes between the count and the tail: its Newest sort and its Filters
   * (listings-explorer). ⛔ NOT the category's aisles (gate review, 2026-11-29): "1 electronics listing … Includes Phones,
   * Laptops, TVs" claims stock a district may not hold. Only while the whole still fits the result. Rentals and teachers keep
   * their own wording, as withCategoryFacts leaves them.
   */
  const withTail = (head: string, tail: string) => {
    const plain = tail ? `${head} ${tail}` : head
    // Never at one listing: "them" would be wrong (gate review), and such a page is under the index floor anyway.
    if (plain.length >= 120 || f.total < 2 || f.category.slug === 'teachers' || f.category.slug === 'rentals') return plain
    const tools = DISTRICT_TOOLS_SENTENCE[lang]
    const filled = tail ? `${head} ${tools} ${tail}` : `${head} ${tools}`
    return fitsDescription(filled) ? filled : plain
  }
  if (lang === 'vi') {
    // A row with no Vietnamese name falls back to the English one, as the visible H1, the breadcrumb and
    // categoryMetadata do (review: it printed "14 tin  tại Quận 1").
    const nameVi = f.category.nameVi || f.category.name
    return {
      title: firstThatFits([`${nameVi} tại ${f.place.vi}${city} | ${siteName}`, `${nameVi} tại ${f.place.vi}${city}`, `${nameVi} tại ${f.place.vi}`]),
      description: withTail(`${n} tin ${nameVi.toLowerCase()} tại ${f.place.vi}${city}.`, districtTail('vi')),
    }
  }
  const tail = districtTail('en')
  // "3,741 rentals listings" read as a typo; rentals are counted as places, like /c/rentals does.
  // Singular at exactly 1 — /c/rentals/can-gio held one rental on 2026-09-27.
  const what =
    f.category.slug === 'rentals'
      ? f.total === 1 ? 'place for rent' : 'places for rent'
      : `${f.category.name.toLowerCase()} ${f.total === 1 ? 'listing' : 'listings'}`
  return {
    title: firstThatFits([`${f.category.name} in ${f.place.en}${city} | ${siteName}`, `${f.category.name} in ${f.place.en}${city}`, `${f.category.name} in ${f.place.en}`]),
    description: withTail(`${n} ${what} in ${f.place.en}${city}.`, tail),
  }
}

/* ── rentals by district and bedrooms (src/lib/rental-size-pages.ts) ───────────────────────────── */

/** The H1 before the place. <RentalSizeHeading> renders these as literal `tr()` pairs; rental-size.test.tsx holds the two equal. */
export const RENTAL_SIZE_H1: Record<1 | 2, Record<PageLang, string>> = {
  1: { en: '1-bedroom apartments for rent in', vi: 'Cho thuê căn hộ 1 phòng ngủ tại' },
  2: { en: '2-bedroom apartments for rent in', vi: 'Cho thuê căn hộ 2 phòng ngủ tại' },
}
/** The crumb and the chip; <RentalSizeName> renders them. */
export const RENTAL_SIZE_LABEL: Record<1 | 2, Record<PageLang, string>> = {
  1: { en: '1 bedroom', vi: '1 phòng ngủ' },
  2: { en: '2 bedrooms', vi: '2 phòng ngủ' },
}

/**
 * `<title>` + meta description of a size page: how many homes, what they ask (the page's own table, rounded by the caller) and one budget,
 * each sentence only while the whole fits the result. The first budget of five homes or more: "1 home" says little about a district.
 */
export function rentalSizeMetadata(
  f: { bedrooms: 1 | 2; place: { en: string; vi: string }; total: number; linked: LinkedTier; rents: RentalSizeRents },
  lang: PageLang,
  siteName: string,
): { title: string; description: string } {
  const vi = lang === 'vi'
  const head = `${vi ? RENTAL_SIZE_H1[f.bedrooms].vi : `${f.bedrooms}-Bedroom Apartments for Rent in`} ${f.place[lang]}`
  const city = `, ${HCMC_SHORT[lang]}`
  const n = formatCountFull(f.total, lang)
  const { lowest, median } = f.rents
  const budget = f.rents.budgets.find((b) => b.n >= 5)
  const words = (v: number) => vndWords(v, lang)
  let description = vi
    ? `${n} căn hộ ${f.bedrooms} phòng ngủ cho thuê tại ${f.place.vi}${city}.`
    : `${n} ${f.bedrooms === 1 ? 'one' : 'two'}-bedroom ${f.total === 1 ? 'apartment' : 'apartments'} for rent in ${f.place.en}${city}.`
  for (const s of [
    lowest !== null && (vi
      ? `Giá chào từ ${words(lowest)} mỗi tháng${median !== null ? `, trung vị ${words(median)}` : ''}.`
      : `Asking rents from ${words(lowest)} a month${median !== null ? `, median ${words(median)}` : ''}.`),
    budget && (vi ? `${formatCountFull(budget.n, lang)} căn từ ${words(budget.max)} trở xuống.` : `${formatCountFull(budget.n, lang)} ask ${words(budget.max)} or less.`),
    rentalsLinkedSentence(f.linked, f.total, lang),
  ]) {
    if (s && fitsDescription(`${description} ${s}`)) description = `${description} ${s}`
  }
  return { title: firstThatFits([`${head}${city} | ${siteName}`, `${head}${city}`, head]), description }
}

/**
 * The "By area" chips a category page may show: every place, busiest first (capped at `max`) — but
 * ONLY where there are areas to browse, i.e. three or more places holding five or more listings each.
 * ⚠️ One own-stock listing was enough to print a one-chip row: /c/electronics showed "By area: Cau
 * Giay" and /c/vehicles "Binh Trung" (2026-09-29, C1-LEDE) — a signpost to a page of one card.
 */
export function byAreaChips<T extends { count: number }>(chips: T[], max: number): T[] {
  return chips.filter((d) => d.count >= 5).length >= 3 ? chips.slice(0, max) : []
}

export type TopSubcategory = { name: string; nameVi: string; count: number }

/**
 * The busiest named subcategories for the lede's "including …" (C1-LEDE), busiest first, at most `max`.
 * From per-slug counts over the SAME predicate as the page total, named from the taxonomy only.
 * Left out:
 * - a slug the taxonomy no longer defines (no name to print);
 * - a subcategory holding the WHOLE category ("including Phones (63,730)" of 63,730 says nothing);
 * - the catch-alls — "Other", "Other accessories", "Other books" (misc, vehicle-other, …): "including
 *   Other (412)" names no kind of thing, and a buyer cannot browse towards it.
 */
export function topSubcategories(
  groups: { slug: string | null; count: number }[],
  defs: { slug: string; name: string; nameVi: string }[],
  total: number,
  max = 3,
): TopSubcategory[] {
  const named = new Map(defs.map((d) => [d.slug, d]))
  return groups
    .flatMap((g) => {
      const def = g.slug ? named.get(g.slug) : undefined
      return def && !/^other\b/i.test(def.name) && g.count < total ? [{ name: def.name, nameVi: def.nameVi, count: g.count }] : []
    })
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name))
    .slice(0, max)
}


/**
 * WHAT IS HERE, IN NUMBERS AND KINDS (Bing, 2026-11-20: the category descriptions were ~90 characters of the same two
 * sentences). Inserts, before categoryMetadata's closing sentence, the live count the page shows and the category's first
 * subcategories — only while the result stays within 160 characters: kinds go first, then the count, and the closing
 * sentence (where the listings open) always stays. Rentals and teachers keep their own descriptions.
 */
export function withCategoryFacts(description: string, lead: string, cat: { slug: string }, live: number, lang: PageLang): string {
  if (cat.slug === 'rentals' || cat.slug === 'teachers' || !description.startsWith(lead)) return description
  const tail = description.slice(lead.length).trim()
  const subs = categoryKinds(cat.slug).slice(0, 3).map((x) => (lang === 'vi' ? x.nameVi || x.name : x.name))
  // What the category COVERS (its aisles, as the taxonomy names them — never lower-cased, "iPhone" stays "iPhone"), not a
  // claim that each holds stock: "Includes …" is its own sentence after the count.
  const kinds = subs.length ? (lang === 'vi' ? `Gồm ${subs.join(', ')} và nhiều hơn nữa.` : `Includes ${subs.join(', ')} and more.`) : ''
  const count = live > 0 ? (lang === 'vi' ? `${formatInteger(live, 'vi')} tin đang đăng.` : `${formatInteger(live)} live listing${live === 1 ? '' : 's'}.`) : ''
  const middles = [count && kinds ? `${count} ${kinds}` : '', count, !count ? kinds : '']
  for (const m of middles) {
    if (!m) continue
    const d = `${lead} ${m} ${tail}`.replace(/\s+/g, ' ').trim()
    if (d.length <= 160) return d
  }
  return description
}

/**
 * The aisles a category's description may name, in taxonomy order. ⛔ Never a visa or licence-checked aisle (visa runs,
 * e-Visa, legal & permits — LICENCE_CHECK_SUBCATEGORIES holds bare slugs, POST_HIDDEN_ON_MARKETPLACE category/sub paths):
 * a meta description is no place to name them.
 */
export function categoryKinds(slug: string): SubcatDefLegacy[] {
  return (SUBCATEGORIES[slug] ?? []).filter((x) => !POST_HIDDEN_ON_MARKETPLACE.has(`${slug}/${x.slug}`) && !(LICENCE_CHECK_SUBCATEGORIES as readonly string[]).includes(x.slug))
}

/** The lead categoryMetadata opens with (withCategoryFacts finds where its middle goes). */
export function categoryLead(cat: { name: string; nameVi?: string | null }, lang: PageLang): string {
  const name = lang === 'vi' ? cat.nameVi || cat.name : cat.name
  return lang === 'vi' ? `Xem tin ${name.toLowerCase()} tại Việt Nam.` : `Browse ${name.toLowerCase()} for expats in Vietnam.`
}

import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import type { CategoryGuide } from '@/lib/category-guides'
import { guideBlurb, guideEntry, guideLabel, guidePath, liveGuides, type GuideEntry } from '@/lib/guides/registry'
import { guidePromo } from '@/lib/guides/promo'
import { slugify } from '@/lib/slug'

/**
 * THE "GUIDES" BLOCK ON /c/rentals AND ITS HCMC PLACE PAGES — the library's renting guides (owner 2026-12-21, "yes").
 *
 * ⛔ THE RENTAL GUIDES REACH WROTE HAD NO LINK FROM THE RENTAL PAGES. Measured 2026-12-21: /c/rentals linked three hand-written
 * guides, /vi/c/rentals the same three in English, and no /c/rentals/<district> page linked a guide at all — while the serviced-
 * apartment, studio and rental-contract guides of 10–14 December sat in Search Console as "Discovered – currently not indexed".
 * The rental pages are where a renter is, and the guides' best link (vehicle-hub-related.ts made the same fix for the hire hubs).
 *
 * WHAT IT SHOWS, at most RENTAL_GUIDE_LIMIT, each one LIVE AND LISTED (registry.ts liveGuides: reviewed, its day reached, not
 * unlisted), in the page's language only — never a mix (category-guides.ts' rule):
 *   1. on a district page, the guides about THAT place (at most OWN_MAX): found by the place's own spellings in the guide's
 *      slug, so a district guide Reach writes tonight is linked on its district's page with no list to update;
 *   2. the renting guides below (GENERAL, the first FIRST_GENERAL of them);
 *   3. the hand-written guides /c/rentals always showed (category-guides.ts guidesForCategory), in the page's language;
 *   4. the rest of GENERAL.
 * A Vietnamese page shows each English guide's Vietnamese pair, and skips a guide whose pair is not live; with none live at all,
 * the English block whole.
 * The link text and line are the guide's own heading and description (registry.ts guideLabel, guideBlurb): words a person reviewed.
 */

export const RENTAL_GUIDE_LIMIT = 6
const OWN_MAX = 2
const FIRST_GENERAL = 4

/**
 * English slugs, in order. The first four were "Discovered – currently not indexed" on 2026-12-21 (serviced apartment, studio,
 * serviced vs regular, the rental contract); then the chung cư guide (whose Vietnamese pair targets "thuê chung cư") and rent by
 * district. A slug that is not live drops out by itself.
 */
const GENERAL: readonly string[] = [
  'serviced-apartment',
  'studio-apartment',
  'serviced-apartment-vs-apartment-ho-chi-minh-city',
  'room-rental-contract-vietnam-template',
  'how-to-find-an-apartment-in-ho-chi-minh-city',
  'rent-prices',
]

const card = (e: GuideEntry): CategoryGuide => ({ href: guidePath(e), label: guideLabel(e), blurb: guideBlurb(e), lang: e.lang })

/**
 * A place's spellings as slug words: the curated district's own (listings-explorer.constants DISTRICTS `match`, e.g. d2 →
 * district-2, quan-2, thao-dien), else the page's slug. Whole hyphen-separated words only, as promo.ts reads slugs: "district-1"
 * never matches "district-12-…".
 */
function placeTest(district: string): RegExp | null {
  const words = new Set<string>([district])
  for (const m of DISTRICTS.find((d) => d.slug === district)?.match ?? []) {
    const s = slugify(m)
    if (s) words.add(s)
  }
  // Slug characters only, so no word can be read as a pattern; with none left, no guide is the place's own (an empty
  // alternative would match every hyphen).
  const safe = [...words].filter((w) => /^[a-z0-9]+(-[a-z0-9]+)*$/.test(w))
  return safe.length ? new RegExp(`(^|-)(${safe.join('|')})(-|$)`) : null
}

const w = (...words: string[]) => new RegExp(`(^|-)(${words.join('|')})(-|$)`)
const VI_HOME_WORDS = w('can-ho', 'chung-cu', 'thue-nha', 'cho-thue-nha', 'phong-tro', 'nha-o', 'nha-nguyen-can', 'biet-thu')
const VI_VEHICLE_WORDS = w('xe')

/**
 * A guide about renting a home in HCMC: promo.ts's `homes` topic, read from the ENGLISH slug when the guide has one — the
 * Vietnamese "thue-xe-co-tai-xe-quan-2-quan-7" reads as homes ("quan"), its English pair as the car hire it is. A Vietnamese
 * guide with no English pair must also name a home in its own slug and no vehicle ("xe"), since "quan" alone reads as homes.
 */
export function aboutHomes(e: Pick<GuideEntry, 'slug' | 'lang' | 'pair'>): boolean {
  if (e.lang === 'en' || e.pair) return guidePromo(e.lang === 'en' ? e.slug : e.pair ?? e.slug)?.topic === 'homes'
  return guidePromo(e.slug)?.topic === 'homes' && VI_HOME_WORDS.test(e.slug) && !VI_VEHICLE_WORDS.test(e.slug)
}

export function rentalGuides(
  lang: 'en' | 'vi',
  { district, handWritten = [], now = new Date() }: { district?: string; handWritten?: readonly CategoryGuide[]; now?: Date } = {},
): CategoryGuide[] {
  const live = liveGuides(now)
  const bySlug = new Map(live.map((e) => [e.slug, e]))
  const inLang = (en: string): GuideEntry | null => {
    if (lang === 'en') return bySlug.get(en) ?? null
    const pair = guideEntry(en)?.pair
    return pair ? bySlug.get(pair) ?? null : null
  }
  const general = GENERAL.map(inLang).filter((e): e is GuideEntry => e !== null && e.lang === lang)
  const test = district ? placeTest(district) : null
  const own = test ? live.filter((e) => e.lang === lang && test.test(e.slug) && aboutHomes(e)).slice(0, OWN_MAX) : []
  const all = [
    ...own.map(card),
    ...general.slice(0, FIRST_GENERAL).map(card),
    ...handWritten.filter((g) => g.lang === lang),
    ...general.slice(FIRST_GENERAL).map(card),
  ]
  const seen = new Set<string>()
  const out = all.filter((g) => !seen.has(g.href) && !!seen.add(g.href)).slice(0, RENTAL_GUIDE_LIMIT)
  // A Vietnamese page with no Vietnamese guide live falls back to the English block whole, as guidesForCategory does: English,
  // not an empty block and not a mix.
  return out.length === 0 && lang === 'vi' ? rentalGuides('en', { district, handWritten, now }) : out
}

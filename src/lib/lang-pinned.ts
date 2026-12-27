import { IS_SERVICES } from '@/lib/edition'
import { FOLDER_MISSING } from '@/generated/folder-missing'
import { LANGS, type Language } from '@/lib/i18n/langs'
import type { LangVariant } from '@/lib/lang-variant'

/**
 * ⛔ THE PAGES WHOSE LANGUAGE IS FIXED BY THEIR URL, NOT BY THE VISITOR (SEO wave B, V1).
 *
 * Every other page negotiates: src/proxy.ts rewrites it into `/en/…` or `/vi/…` from the `lang`
 * cookie, then Accept-Language (src/lib/lang-variant.ts). That is right for a page whose words are
 * all UI strings. It is wrong for a guide: the article's prose is written in ONE language and has its
 * own slug in the other (`/thanh-ly-do-gia-dung-cu-tphcm` ↔ `/secondhand-furniture-ho-chi-minh-city`),
 * so negotiating the chrome around it produced a Vietnamese article under English chrome — "On this
 * page", the header, the footer — for Googlebot (which sends no Accept-Language, so it got English) and
 * for every English browser that followed a Vietnamese link. Search engines read that page as mixed.
 *
 * So these paths render in their article's language for everyone. No new URL is created, no redirect
 * is added, and canonical and hreflang are unchanged: a guide's pair already carries the other
 * language (src/lib/expat-guides.ts `marketplaceGuideAlternates`, src/lib/phone-guides.ts).
 *
 * ⚠️ A LITERAL LIST, NOT AN IMPORT OF THE REGISTRIES, AND THE REASON IS THE BUNDLE. The proxy runs on
 * every page request and the provider ships to every visitor; importing the registries would carry
 * every label and blurb into both. lang-pinned.test.ts holds this list EQUAL to the registries in
 * both directions — slug, language and pair — so a guide added there fails the suite until it is
 * added here, and one removed there fails until it is removed here.
 *
 * ⚠️ ONLY GUIDES THAT DECLARE A `lang`. The English-only originals with no `lang` (furnishing,
 * selling-up and the two services guides) keep negotiating, as the plan counts them (V-f pins the
 * English guides that have a declared language). The vehicle hubs (2026-09-29) declare one, so
 * they are here.
 *
 * ⚠️ BOTH EDITIONS (decision V-i): the guides are ordinary `page.tsx` routes on eno.forum too, which the
 * app loads. The one exclusion is a storefront host (`apple.eno.vn/<guide>`), which the proxy leaves
 * negotiating, as it leaves every other storefront path.
 */
export const FIXED_LANG: Readonly<Record<string, { lang: LangVariant; pair?: string }>> = {
  // ── Phone guides (src/lib/phone-guides.ts), 18 pairs ─────────────────────────────────────────
  'best-place-to-buy-iphone-vietnam': { lang: 'en', pair: 'mua-iphone-o-dau-uy-tin' },
  'mua-iphone-o-dau-uy-tin': { lang: 'vi', pair: 'best-place-to-buy-iphone-vietnam' },
  'chinh-hang-vs-xach-tay-vietnam': { lang: 'en', pair: 'iphone-chinh-hang-va-xach-tay' },
  'iphone-chinh-hang-va-xach-tay': { lang: 'vi', pair: 'chinh-hang-vs-xach-tay-vietnam' },
  'buying-a-used-iphone-vietnam': { lang: 'en', pair: 'kinh-nghiem-mua-iphone-cu' },
  'kinh-nghiem-mua-iphone-cu': { lang: 'vi', pair: 'buying-a-used-iphone-vietnam' },
  'phone-instalments-vietnam': { lang: 'en', pair: 'mua-dien-thoai-tra-gop' },
  'mua-dien-thoai-tra-gop': { lang: 'vi', pair: 'phone-instalments-vietnam' },
  'iphone-18-vs-iphone-17-vietnam': { lang: 'en', pair: 'co-nen-len-doi-iphone-18' },
  'co-nen-len-doi-iphone-18': { lang: 'vi', pair: 'iphone-18-vs-iphone-17-vietnam' },
  'iphone-vs-samsung-vietnam': { lang: 'en', pair: 'nen-mua-iphone-hay-samsung' },
  'nen-mua-iphone-hay-samsung': { lang: 'vi', pair: 'iphone-vs-samsung-vietnam' },
  'foldable-phones-vietnam': { lang: 'en', pair: 'dien-thoai-gap-nen-mua-loai-nao' },
  'dien-thoai-gap-nen-mua-loai-nao': { lang: 'vi', pair: 'foldable-phones-vietnam' },
  'esim-vietnam-guide': { lang: 'en', pair: 'esim-viettel-vinaphone-mobifone' },
  'esim-viettel-vinaphone-mobifone': { lang: 'vi', pair: 'esim-vietnam-guide' },
  'vat-refund-phone-vietnam': { lang: 'en', pair: 'hoan-thue-vat-mua-dien-thoai' },
  'hoan-thue-vat-mua-dien-thoai': { lang: 'vi', pair: 'vat-refund-phone-vietnam' },
  'ipad-buying-guide-vietnam': { lang: 'en', pair: 'mua-ipad-loai-nao-tot' },
  'mua-ipad-loai-nao-tot': { lang: 'vi', pair: 'ipad-buying-guide-vietnam' },
  'budget-5g-phones-vietnam': { lang: 'en', pair: 'dien-thoai-5g-gia-re' },
  'dien-thoai-5g-gia-re': { lang: 'vi', pair: 'budget-5g-phones-vietnam' },
  'phone-warranty-repair-vietnam': { lang: 'en', pair: 'bao-hanh-sua-chua-dien-thoai' },
  'bao-hanh-sua-chua-dien-thoai': { lang: 'vi', pair: 'phone-warranty-repair-vietnam' },
  'selling-your-phone-vietnam': { lang: 'en', pair: 'ban-dien-thoai-cu-duoc-gia' },
  'ban-dien-thoai-cu-duoc-gia': { lang: 'vi', pair: 'selling-your-phone-vietnam' },
  'best-value-phones-vietnam': { lang: 'en', pair: 'dien-thoai-tam-trung-dang-mua' },
  'dien-thoai-tam-trung-dang-mua': { lang: 'vi', pair: 'best-value-phones-vietnam' },
  'samsung-galaxy-buying-guide-vietnam': { lang: 'en', pair: 'mua-samsung-galaxy-dong-nao' },
  'mua-samsung-galaxy-dong-nao': { lang: 'vi', pair: 'samsung-galaxy-buying-guide-vietnam' },
  'iphone-battery-replacement-vietnam': { lang: 'en', pair: 'thay-pin-iphone-o-dau' },
  'thay-pin-iphone-o-dau': { lang: 'vi', pair: 'iphone-battery-replacement-vietnam' },
  'phones-under-10-million-vietnam': { lang: 'en', pair: 'dien-thoai-duoi-10-trieu' },
  'dien-thoai-duoi-10-trieu': { lang: 'vi', pair: 'phones-under-10-million-vietnam' },
  'phone-accessories-vietnam': { lang: 'en', pair: 'phu-kien-dien-thoai-nen-mua' },
  'phu-kien-dien-thoai-nen-mua': { lang: 'vi', pair: 'phone-accessories-vietnam' },
  // ── Marketplace guides (src/lib/expat-guides.ts MARKETPLACE_GUIDES) with a declared language ──
  'secondhand-furniture-ho-chi-minh-city': { lang: 'en', pair: 'thanh-ly-do-gia-dung-cu-tphcm' },
  'thanh-ly-do-gia-dung-cu-tphcm': { lang: 'vi', pair: 'secondhand-furniture-ho-chi-minh-city' },
  'do-cu-cua-nguoi-nuoc-ngoai': { lang: 'vi' },
  'renting-an-apartment-vietnam-foreigner': { lang: 'en' },
  'rental-deposit-vietnam': { lang: 'en' },
  'ban-do-cu-o-dau-duoc-gia': { lang: 'vi' },
  'dang-tin-ban-hang-mien-phi': { lang: 'vi' },
  // The vehicle hubs (vehicle-hub.tsx renders them through SeoArticle, prose in the page's language).
  'car-rental-ho-chi-minh-city': { lang: 'en', pair: 'thue-xe-tu-lai-tphcm' },
  'thue-xe-tu-lai-tphcm': { lang: 'vi', pair: 'car-rental-ho-chi-minh-city' },
  'motorbike-rental-ho-chi-minh-city': { lang: 'en', pair: 'thue-xe-may-tphcm' },
  'thue-xe-may-tphcm': { lang: 'vi', pair: 'motorbike-rental-ho-chi-minh-city' },
}

/* ── the `/vi` pilot (SEO wave B: V3a merged switched off, V5 switches it on, decision V-h) ──────── */

/**
 * ⛔ THE PATHS WITH A PUBLIC `/vi` TWIN — SWITCHED ON BY V5 (decisions V-a, V-b, V-h; owner's go 2026-10-02).
 *
 * The owner's decision (2026-09-27, V-a): on a piloted path the PLAIN URL is always English, whatever the
 * cookie or Accept-Language says, and `/vi` + the path is its Vietnamese twin. No language redirect: a
 * Vietnamese visitor on the plain URL gets a one-tap banner to the twin (lang-suggestion-banner.tsx, V3b).
 * Both URLs are self-canonical with reciprocal hreflang (V3b), and `/vi` is in no sitemap (V-c) — since phase 1
 * (2026-11-19) that holds for `/` only: `/c/furniture-appliances` is a category, and the sitemap submits every
 * category with a twin as a plain + `/vi` pair (src/lib/sitemap.ts `langUrlEntries`).
 * The marketplace edition only (`viPilotFor`).
 * ⛔ THREE PLACES MOVE TOGETHER, NEVER ONE WITHOUT THE OTHERS (plan §5): this list; the edge Worker's
 * `PINNED_EN_PATHS` (infra/cloudflare/eno-html-edge-cache.js — edge-worker.test.ts fails unless the two
 * are equal), deployed with the `/vi` and `/vi/*` routes on the eno.vn zone; and eno-deploy.sh's
 * language probes (`PILOT_EXPECT`). Withdrawing a path is rollback V-R: it MOVES to `VI_RETIRED_PATHS`
 * (its `/vi…` URL may be indexed, so it 308s), it is never just deleted.
 * ⚠️ EMPTY, NOTHING CHANGES ANYWHERE: `pinnedRoute` falls through to the guides, a public `/vi…` 404s
 * through the proxy's INTERNAL_PREFIX rule, and every helper below returns its input
 * (lang-pinned.test.ts runs every function lists-off, on and retired).
 */
export const VI_PREFIX_PATHS: readonly string[] = ['/', '/c/furniture-appliances']

/**
 * ⛔ PATHS THAT WERE PILOTED AND WITHDRAWN (rollback V-R): their `/vi…` URL may be indexed, so it answers
 * a 308 to the plain path — never a 404 (plan §5). Empty while the pilot has never been on.
 */
export const VI_RETIRED_PATHS: readonly string[] = []

/** One URL segment as these routes spell it: lowercase ASCII words joined by single hyphens (a cuid is one word). */
const SEG = '[a-z0-9]+(?:-[a-z0-9]+)*'

/**
 * ⛔ THE PHASE-1 `/vi` FAMILIES (owner, 2026-11-19 — phase 1 of the Vietnamese-URL plan): `/vi` + a path
 * matching one of these renders that page's Vietnamese variant for everyone, at the plain path's own `vi` ISR
 * entry (the same HTML, the same purge). UNLIKE THE PILOT LIST ABOVE, THE PLAIN URL KEEPS NEGOTIATING (cookie,
 * then Accept-Language): a family is not V-a, so pinnedRoute returns null for its plain path and the edge
 * Worker, which only pins `PINNED_EN_PATHS`, needs no change. Canonical and hreflang follow the language the
 * page RENDERED (a Vietnamese render of plain `/c/x` declares `/vi/c/x`) — that is the metadata's job, built on
 * `hasViTwin` / `viTwinPath`.
 * ⛔ EXACT, ANCHORED PATTERNS, CHECKED AGAINST THE ROUTE TREE (src/app/[lang]): a category, a category in one
 * district (`c/[category]/(index)` and `c/[category]/[district]`), the help centre and one answer (`help`,
 * `help/[id]` — a cuid or a seeded slug), the schools directory, one school, the awards redirect and one
 * year (`schools`, `schools/[slug]`, `schools/awards`, `schools/awards/[year]`). NEVER AN APP OR FORM PAGE:
 * `/schools/suggest` (the form, a static route beside `[slug]`) is excluded by name, and the anchors keep out
 * `/schools/<slug>/review`, `/help/<id>/…`, `/c/<cat>/<district>/…` and `/c` itself (lang-pinned.test.ts
 * walks the real route tree). Listings, sellers, shop hosts, the teacher host and the guides (which have
 * their own Vietnamese slugs) are NOT here — phase 2, per row, if ever.
 * ⚠️ A LITERAL LIST for the proxy bundle (see the top of this file), marketplace only (`viPilotFor`).
 * Withdrawing a family is rollback V-R as for the pilot: MOVE its pattern to `VI_RETIRED_FAMILIES` (its
 * `/vi…` URLs may be indexed, so they 308 to the plain path), never just delete it — and the deploy probe's
 * `FAMILIES_EXPECT` (infra/vn-node/eno-deploy.sh) moves with it.
 */
export const VI_TWIN_FAMILIES: readonly RegExp[] = [
  // Not the teachers category: it belongs to the teacher host (teacher.eno.vn), which phase 1 leaves out.
  new RegExp(`^/c/(?!teachers(?:/|$))${SEG}$`),
  new RegExp(`^/c/(?!teachers/)${SEG}/${SEG}$`),
  /^\/help$/,
  new RegExp(`^/help/${SEG}$`),
  /^\/schools$/,
  new RegExp(`^/schools/(?!suggest$)${SEG}$`),
  /^\/schools\/awards\/\d{4}$/,
  // The HCMC rent index (owner, 2026-11-19): its Vietnamese render is complete, and Vietnamese press pitches link it.
  /^\/hcmc-rent-index$/,
  // The four rent tools (2026-11-23, src/lib/rent-tools/registry.ts): authored in both languages. lang-pinned.test.ts
  // holds this literal equal to RENT_TOOL_SLUGS.
  /^\/(?:rent-affordability-calculator|move-in-cost-calculator|rental-cost-comparison|vietnamese-price-converter|hcmc-rent-check)$/,
  // The tools hub and the tools eno Reach writes (2026-11-23, src/lib/tools/registry.ts): every word authored in both languages.
  new RegExp(`^/tools(?:/${SEG})?$`),
  // The wholesale green-coffee price list (owner 2026-11-30): every word authored in both languages (<Bilingual>), and the
  // Vietnamese SERP for "cà phê nhân xanh giá sỉ" is directory pages with no price — the twin is the page that answers it.
  /^\/robusta-coffee-price-vietnam$/,
  // "How we make guides" (owner 2026-12-21, src/app/[lang]/how-we-make-guides): every word authored in both languages (<Bilingual>);
  // a Vietnamese guide's AI line links the twin (src/lib/article-authors.ts HOW_WE_MAKE_GUIDES).
  /^\/how-we-make-guides$/,
]

/**
 * ⛔ FAMILIES WHOSE COPIES ARE DECIDED PER ROW (owner 2026-12-27, phase 2: listing pages, "per row, if ever" above; the same day, every
 * language). `/vi/listings/<id>` and `/ko/listings/<id>` render that listing in the language for everyone. THE PATH CANNOT SAY whether the
 * row has words in it, so `hasViTwin` and `hasFolderTwin` stay FALSE here: no link names one from the path (a reader's pick does: pathInLanguage). Only
 * src/lib/listing-langs.ts, which reads the row, offers one to search (the page's head and the sitemaps). A row without the words still
 * renders there, canonical to its plain URL, so a listing that loses a translation leaves no dead address.
 * ⛔ Exactly one segment: `/listings/<id>/edit` has none.
 * ⛔ WITHDRAWING IT IS NOT A PATTERN MOVE: VI_RETIRED_FAMILIES redirects `/vi` only, and the folders' listing URLs would 404. Take the folders
 * off INDEXED_FOLDERS (noindex, the pages stay), or make `servesListingLangs` false: every copy is then canonical to its plain page.
 * ⚠️ THE EDGE: `/listings/*` never reaches the Worker (a sold listing must not be served from its cache), so the eno.vn zone needs the
 * same no-script route for `/vi/listings/*` and every folder's `/<folder>/listings/*` BEFORE this ships — else the Worker gets them, and caches them.
 */
export const VI_ROW_FAMILIES: readonly RegExp[] = [new RegExp(`^/listings/${SEG}$`)]

/** Families that were live and are withdrawn (rollback V-R): their `/vi…` answers a 308 to the plain path. */
export const VI_RETIRED_FAMILIES: readonly RegExp[] = []

/**
 * ⛔ LANGUAGE FOLDERS (owner 2026-12-02: "indexing needs it so we can index it in all these languages fully"; step 1 of
 * ~/eno-i18n-11-languages-plan-2026-12-01.md). `/<folder>` + a plain path with a `/vi` twin (`hasFolderTwin`: `hasViTwin`
 * minus FOLDER_EXCLUDE) renders that page in a machine-translated language FOR EVERYONE, on the server, so a crawler reads
 * the language — at the internal `[lang]` = the Language code: `/ko/c/rentals` → `[lang]=ko`, `/zh-hans/c/rentals` →
 * `[lang]=zh-Hans`. The folder is the code in lower case (folderOf). Like `/vi`: path-based only, never a redirect from a
 * cookie or Accept-Language, and a plain URL keeps negotiating en|vi (a `ko` cookie still gets English plus the client swap).
 * ⛔ LIVE_FOLDERS IS THE SWITCH. Empty, nothing changes anywhere: `/ko…` 404s as before, no head names a folder, no sitemap
 * lists one. A language's week adds its code here AND to the edge Worker's FOLDERS (infra/cloudflare/eno-html-edge-cache.js —
 * edge-worker.test.ts holds them equal; deploy the Worker first), then its sitemap goes to Search Console.
 * ⛔ LIVE IS NOT INDEXED (owner 2026-12-21): a live folder renders for everyone, but only INDEXED_FOLDERS (below) are offered to
 * search — the rest are `noindex, follow`, in no sitemap and in no hreflang.
 * ⛔ NEVER REMOVE A CODE THAT WAS LIVE: its URLs may be indexed. Withdrawing one needs a retired list that 308s to the plain
 * path (as VI_RETIRED_PATHS) — not built until it is needed.
 * A LANGUAGE'S FOLDER WEEK, IN ORDER: (1) warm its pages' heads — the English titles and descriptions of the folder pages
 * (src/lib/folder-metadata.ts reads them from `Translation`); (2) preview with the code added here and measure how much of
 * each folder page's text is in the language (server-component text that branches `lang === 'vi' ? vi : en` stays English);
 * (3) add the code here AND to the Worker's FOLDERS, deploy the Worker, then the app; (4) submit /sitemaps/<folder>.xml in
 * Search Console. A staged language (langs.ts STAGED_LANGUAGES) goes live as a Language first.
 * ⚠️ eno.vn ONLY (viPilotFor): the forum never pilots.
 */
export type FolderLang = Exclude<Language, 'en' | 'vi'>
export const FOLDER_LANGS: readonly FolderLang[] = LANGS.filter((l): l is FolderLang => l !== 'en' && l !== 'vi')
// Every language since 2026-12-04 (owner: "no checks just roll out"; checks come once a language has 100+ users a month).
export const LIVE_FOLDERS: readonly FolderLang[] = ['ru', 'ko', 'fr', 'zh-Hans', 'zh-Hant', 'ja', 'km', 'ms', 'th', 'hi', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he']

/**
 * ⛔ THE FOLDER LANGUAGES GOOGLE MAY INDEX, IN THE ORDER THEY WERE LET IN (owner 2026-12-21: "index only top clicked ones translations
 * top 3, when that done top 5 etc."). Search Console, 90 days to 2026-12-21, clicks per language folder: ru 60, ar 16, fr 16 | de 15,
 * es 14 | hi 8, tr 8, ko 8, zh-hant 7 | every other folder 4 or fewer. 7,021 of the 9,644 sitemap URLs were folder copies, and 4 of 5
 * sampled had never been crawled.
 * German, Spanish and Korean since 2026-12-25 (owner "yes", ahead of the rule below): 28 days to 23 December, clicks without the one
 * worldwide phone-colours guide: ru 45, ko 20, de 17, ar 16, fr 15, es 13 | ja 8, tr 8 | every other folder 7 or fewer.
 * ⛔ EVERY LANGUAGE SINCE 2026-12-27 (owner: "open up all sitemaps to google for index", "in all languages"), which ends the step-by-step
 * rule of 2026-12-21. The switch stays: taking a code off this list keeps its pages, out of Google. Append at the end; never reorder
 * (folder-indexing.test.ts holds the order).
 * A LIVE FOLDER NOT HERE STILL RENDERS, for everyone, at the same URL, with its links, so its readers keep their translated pages:
 * every page of it is `noindex, follow` FOR GOOGLEBOT (lang-alternates.ts folderIndexing, FOLDER_GOOGLE_NOINDEX — ⛔ never a robots.txt
 * block: Google must crawl a page to read its noindex), no sitemap Google reads lists it, and no hreflang anywhere names it (alternateSet,
 * hasIndexedFolderTwin). Other engines may index it (owner 2026-12-21, evening: Bing, which Copilot and ChatGPT search cite from, indexes
 * all 23): Bing finds its pages through /sitemaps/bing-folders.xml, submitted in Bing Webmaster Tools only (sitemaps/[file]/folder.ts).
 * English and Vietnamese — the plain URLs and every `/vi…` twin — are not folders: nothing here touches them.
 * ⚠️ A SUBSET OF LIVE_FOLDERS: a code here that is not live indexes nothing (folderIndexed).
 */
export const INDEXED_FOLDERS: readonly FolderLang[] = [
  'ru', 'ar', 'fr', 'de', 'es', 'ko',
  'ja', 'tr', 'hi', 'zh-Hant', 'zh-Hans', 'pl', 'th', 'id', 'ms', 'km', 'lo', 'fil', 'ta', 'my', 'he',
]

/**
 * ⛔ TWIN FAMILIES THAT GET NO FOLDER: a family goes here while its text has no translation to render. Empty since 2026-12-02 (the
 * rent tools, the tools Reach writes, the rent index and the coffee prices: src/lib/i18n/article-text.ts folderCopy). A tool whose
 * translation is incomplete is in FOLDER_MISSING instead.
 */
export const FOLDER_EXCLUDE: readonly RegExp[] = [
  // A question a member asked in the help center: its words are the member's, in the language they wrote (a curated answer is `help-…`).
  /^\/help\/(?!help-)/,
]

/**
 * ⛔ FAMILIES WITH FOLDER COPIES AND NO `/vi` TWIN: the English article libraries and the English phone guides (a guide's Vietnamese is
 * its own article at its own slug). Their text is src/content/i18n/<lang>; a path whose translation is incomplete is in FOLDER_MISSING for that language
 * (generated at the head of the build), so it is in no head, sitemap or link there, and its folder URL answers 307 to English.
 */
export const FOLDER_FAMILIES: readonly RegExp[] = [
  new RegExp(`^/guides(?:/${SEG})?$`),
  // The guides only: the hub's own text is code with no translation yet.
  new RegExp(`^/teach-in-vietnam/${SEG}$`),
  /**
   * ⛔ THE ENGLISH PHONE GUIDES WHOSE WORDS ARE DATA (src/content/phone-guides; step 2 of the phone-guides plan, owner 2026-12-15) —
   * pages at the site root, so a literal list (this file ships in the proxy bundle: see the top). lang-pinned.test.ts holds it equal to
   * the ENGLISH lines of the ledger (src/lib/phone-guide-reviews.ts). ⛔ NEVER A VIETNAMESE PAIR: those are articles of their own, not a
   * source to translate. Shipped dark: every one is in FOLDER_MISSING for every folder until its translation is carried in complete, so
   * its folder URL answers 307 to English, exactly as a guide's untranslated copy does.
   */
  /^\/(?:vat-refund-phone-vietnam|best-place-to-buy-iphone-vietnam|samsung-galaxy-buying-guide-vietnam|phone-instalments-vietnam|buying-a-used-iphone-vietnam|phones-under-10-million-vietnam|budget-5g-phones-vietnam|best-value-phones-vietnam|chinh-hang-vs-xach-tay-vietnam|iphone-18-vs-iphone-17-vietnam|iphone-vs-samsung-vietnam|foldable-phones-vietnam|esim-vietnam-guide|ipad-buying-guide-vietnam|phone-warranty-repair-vietnam|selling-your-phone-vietnam|iphone-battery-replacement-vietnam|phone-accessories-vietnam)$/,
]

/** A folder as a URL segment: the code in lower case. It is both the public folder and the internal `[lang]` value. */
export type FolderSeg = Lowercase<FolderLang>

/** The folder of a language: its code in lower case (`zh-Hans` → `zh-hans`). */
export function folderOf(lang: FolderLang): FolderSeg {
  return lang.toLowerCase() as FolderSeg
}

/** A folder language's copy of a plain path: `/` → `/ko`, `/c/x` → `/ko/c/x`. Pure string work — ask `hasFolderTwin` first. */
export function folderPath(lang: FolderLang, plain: string): string {
  return plain === '/' ? `/${folderOf(lang)}` : `/${folderOf(lang)}${plain}`
}

/**
 * The lists, passed as a parameter so the pure functions can be tested on, off and retired. `families` /
 * `retiredFamilies` are optional: a `{live, retired}` value is the pilot alone, as before phase 1.
 */
export type ViPilot = {
  readonly live: readonly string[]
  readonly retired: readonly string[]
  readonly families?: readonly RegExp[]
  readonly retiredFamilies?: readonly RegExp[]
  /** The families whose twin is decided per row (VI_ROW_FAMILIES); absent or empty = none. */
  readonly rowFamilies?: readonly RegExp[]
  /** The live language folders (LIVE_FOLDERS); absent or empty = none. */
  readonly folders?: readonly FolderLang[]
  /** Of those, the ones Google may index (INDEXED_FOLDERS); absent or empty = none. */
  readonly indexedFolders?: readonly FolderLang[]
  /** Per language, the family paths with no complete translation (FOLDER_MISSING); absent = none. */
  readonly folderMissing?: Readonly<Record<string, readonly string[]>>
}

/**
 * The lists this build uses. ⛔ eno.forum NEVER PILOTS (V3a): its `/vi` stays a 404 and its plain
 * URLs keep negotiating, whatever the constants above hold.
 */
export function viPilotFor(
  isServices: boolean,
  live: readonly string[],
  retired: readonly string[],
  families: readonly RegExp[] = [],
  retiredFamilies: readonly RegExp[] = [],
  folders: readonly FolderLang[] = [],
  folderMissing: Readonly<Record<string, readonly string[]>> = {},
  indexedFolders: readonly FolderLang[] = [],
  rowFamilies: readonly RegExp[] = [],
): ViPilot {
  return isServices
    ? { live: [], retired: [], families: [], retiredFamilies: [], folders: [], folderMissing: {}, indexedFolders: [], rowFamilies: [] }
    : { live, retired, families, retiredFamilies, folders, folderMissing, indexedFolders, rowFamilies }
}
/**
 * The marketplace's lists whatever edition this build is. ⚠️ FOR TESTS: vitest runs as the services edition
 * (vitest.config.ts), where `VI_PILOT` is empty — pass this to see what eno.vn does.
 */
export const VI_PILOT_MARKETPLACE: ViPilot = viPilotFor(false, VI_PREFIX_PATHS, VI_RETIRED_PATHS, VI_TWIN_FAMILIES, VI_RETIRED_FAMILIES, LIVE_FOLDERS, FOLDER_MISSING, INDEXED_FOLDERS, VI_ROW_FAMILIES)
export const VI_PILOT: ViPilot = viPilotFor(IS_SERVICES, VI_PREFIX_PATHS, VI_RETIRED_PATHS, VI_TWIN_FAMILIES, VI_RETIRED_FAMILIES, LIVE_FOLDERS, FOLDER_MISSING, INDEXED_FOLDERS, VI_ROW_FAMILIES)

const matches = (path: string, patterns: readonly RegExp[] | undefined) => !!patterns?.some((re) => re.test(path))

/**
 * ⛔ DOES THIS PUBLIC PLAIN PATH HAVE A `/vi` TWIN? A pilot path (`/`, `/c/furniture-appliances`) or a path in a
 * phase-1 family. A `/vi…` path is not a plain path and answers false; so does anything with a query or hash —
 * pass the pathname. The one test the head (canonical, hreflang), the sitemap and the links all ask, so they
 * cannot disagree. ⚠️ It says nothing about robots: a noindex page has a twin but must not advertise it.
 */
export function hasViTwin(pathname: string, lists: ViPilot = VI_PILOT): boolean {
  return lists.live.includes(pathname) || matches(pathname, lists.families)
}

/** Does `/vi` + this plain path render: a twin (hasViTwin), or a page whose twin is decided per row (VI_ROW_FAMILIES). */
export function servesVi(pathname: string, lists: ViPilot = VI_PILOT): boolean {
  return hasViTwin(pathname, lists) || matches(pathname, lists.rowFamilies)
}

/** Does this folder render the plain path: a copy (hasFolderTwin), or a page whose copies are decided per row (VI_ROW_FAMILIES). */
export function servesFolder(pathname: string, lang: FolderLang, lists: ViPilot = VI_PILOT): boolean {
  return hasFolderTwin(pathname, lang, lists) || (!!lists.folders?.includes(lang) && matches(pathname, lists.rowFamilies))
}

/** A plain path of a family that folders cover, whatever any one language has translated. */
const inFolderFamily = (path: string, lists: ViPilot) =>
  (hasViTwin(path, lists) && !matches(path, FOLDER_EXCLUDE)) || matches(path, FOLDER_FAMILIES)

/**
 * ⛔ DOES THIS PUBLIC PLAIN PATH HAVE A COPY IN THIS LANGUAGE'S FOLDER? The folder is live, the path is a `/vi` twin outside
 * FOLDER_EXCLUDE or an article (FOLDER_FAMILIES), and its translation is complete (FOLDER_MISSING). The one test the proxy, the
 * head's canonical, the purge and the links ask, so none of them can name a URL another one refuses. What is OFFERED TO SEARCH —
 * every hreflang set and every sitemap entry — asks hasIndexedFolderTwin, this AND a folder Google may index (INDEXED_FOLDERS).
 */
export function hasFolderTwin(pathname: string, lang: FolderLang, lists: ViPilot = VI_PILOT): boolean {
  if (!lists.folders?.includes(lang) || !inFolderFamily(pathname, lists)) return false
  const missing = lists.folderMissing?.[lang]
  return !missing?.includes(pathname) && !(pathname.startsWith('/help/') && missing?.includes(folderPathTag(pathname)))
}

/** May Google index this live folder's pages (INDEXED_FOLDERS)? A folder that is not live indexes nothing. */
export function folderIndexed(lang: FolderLang, lists: ViPilot = VI_PILOT): boolean {
  return !!lists.folders?.includes(lang) && !!lists.indexedFolders?.includes(lang)
}

/**
 * ⛔ A FOLDER COPY THAT MAY BE OFFERED TO SEARCH: hasFolderTwin, in a folder Google may index (folderIndexed). The one test every
 * hreflang set (alternateSet, the guides', the phone guides') and every sitemap entry ask, so no indexable page names, and no sitemap
 * lists, a copy that is `noindex` (lang-alternates.ts folderIndexing).
 */
export function hasIndexedFolderTwin(pathname: string, lang: FolderLang, lists: ViPilot = VI_PILOT): boolean {
  return folderIndexed(lang, lists) && hasFolderTwin(pathname, lang, lists)
}

/** The folders, in LIVE_FOLDERS order, whose copy of this plain path may be offered to search (hasIndexedFolderTwin). */
export function indexedFolderTwins(pathname: string, lists: ViPilot = VI_PILOT): FolderLang[] {
  return (lists.folders ?? []).filter((l) => hasIndexedFolderTwin(pathname, l, lists))
}

/** A path as FOLDER_MISSING lists a help answer (scripts/gen-folder-content.mjs pathTag): FNV-1a, so an address that holds a word eno.vn may not print is not in the bundle. */
export function folderPathTag(path: string): string {
  let h = 0x811c9dc5
  for (let i = 0; i < path.length; i++) h = Math.imul(h ^ path.charCodeAt(i), 0x01000193)
  return `#${(h >>> 0).toString(36)}`
}

/**
 * What the `[lang]` segment holds — the language a page RENDERS in: a negotiated variant (en | vi) or a live folder
 * (`ko`, `zh-hans`: lower case, the same string the public URL has, so a server render's usePathname and the browser's
 * agree). languageOfSegment turns it into the Language for `<html lang>` and the provider.
 */
export type RenderLang = LangVariant | FolderSeg

/**
 * `/ko`, `/ko/c/x` of a LIVE folder → its language and the plain path (`/`, `/c/x`); anything else → null. Says nothing
 * about whether the plain path has a folder copy (hasFolderTwin). Exact lower-case folder: `/KO/…` and `/zh-Hans/…` are not one.
 */
export function folderPrefixed(pathname: string, lists: ViPilot = VI_PILOT): { lang: FolderLang; plain: string } | null {
  for (const lang of lists.folders ?? []) {
    const f = `/${folderOf(lang)}`
    if (pathname === f) return { lang, plain: '/' }
    // `/ko/` is not `/ko` (exact, as for `/vi`): Next strips the slash before the proxy runs.
    if (pathname.startsWith(`${f}/`) && pathname.length > f.length + 1) return { lang, plain: pathname.slice(f.length) }
  }
  return null
}

/**
 * A language's `hreflang` value. Google takes ISO 639-1 codes, optionally with an ISO 15924 script ("zh-Hans", "zh-Hant") —
 * "codes that aren't listed in those standards … aren't supported" (developers.google.com/search/docs/specialty/international/
 * localized-versions, read 2026-12-02) — so Filipino, a three-letter code, is declared as `tl` while its folder stays `/fil`.
 * Vietnamese keeps the `vi-VN` every twin page has declared since 2026-11-19.
 */
const HREFLANG_OVERRIDE: Readonly<Record<string, string>> = { vi: 'vi-VN', fil: 'tl' }
export function hreflangOf(lang: string): string {
  return Object.hasOwn(HREFLANG_OVERRIDE, lang) ? HREFLANG_OVERRIDE[lang] : lang
}

/**
 * ⛔ THE ONE ALTERNATE SET OF A PLAIN PATH — what its head (lang-alternates.ts) and its sitemap entries (sitemap.ts) both
 * declare, so they cannot disagree: `en` (the plain URL), `vi-VN` (the `/vi` twin), one entry per live folder Google may index
 * (INDEXED_FOLDERS) when the path has a copy there, and `x-default` (the plain URL), in that order. Google: "Each language
 * version must list itself as well as all other language versions" — every URL in the set renders this same set; a folder copy
 * that is `noindex` (folderIndexing) is in no set, as hreflang must point at indexable pages. `null` when the path has no twin.
 * `at` makes a public path absolute (or leaves it root-relative). With no indexed folder it is exactly the old three entries.
 */
export function alternateSet(path: string, at: (p: string) => string, lists: ViPilot = VI_PILOT): Record<string, string> | null {
  if (!hasViTwin(path, lists)) return null
  const en = at(path)
  const set: Record<string, string> = { en, 'vi-VN': at(viTwinPath(path)) }
  for (const lang of indexedFolderTwins(path, lists)) set[hreflangOf(lang)] = at(folderPath(lang, path))
  set['x-default'] = en
  return set
}

/**
 * The live folder language `s` names — its Language code (a client's `lang`: `zh-Hans`) or its folder (a page's `[lang]`
 * param: `zh-hans`) — or null.
 */
export function liveFolderOf(s: string, lists: ViPilot = VI_PILOT): FolderLang | null {
  return (lists.folders ?? []).find((l) => l === s || folderOf(l) === s) ?? null
}

/** The Language a `[lang]` segment renders: a live folder's code (`zh-hans` → `zh-Hans`), else the variant itself. */
export function languageOfSegment(seg: RenderLang, lists: ViPilot = VI_PILOT): Language {
  return (lists.folders ?? []).find((l) => folderOf(l) === seg) ?? (seg === 'vi' ? 'vi' : 'en')
}

/** A `/vi…` twin that was withdrawn (rollback V-R): it 308s to the plain path. */
const isRetiredTwin = (plain: string, lists: ViPilot) => lists.retired.includes(plain) || matches(plain, lists.retiredFamilies)

/** `/vi`, `/vi/c/x` → the plain path (`/`, `/c/x`); anything else → null. Says nothing about the lists. */
function viPrefixed(pathname: string): string | null {
  if (pathname === '/vi') return '/'
  // `/vi/` is not `/vi` (exact match, as for the guides): Next strips the slash before the proxy runs.
  return pathname.startsWith('/vi/') && pathname.length > 4 ? pathname.slice(3) : null
}

/**
 * The public `/vi` twin of a plain path: `/` → `/vi`, `/c/x` → `/vi/c/x`. Pure string work — ask `hasViTwin`
 * first; a path without a twin gets a `/vi…` that 404s.
 */
export function viTwinPath(pathname: string): string {
  return pathname === '/' ? '/vi' : `/vi${pathname}`
}
const viTwin = viTwinPath

/** What the proxy does with a path: render a fixed variant (at the internal path), 308, or negotiate (null). */
export type PinnedRoute = { variant: RenderLang; internalPath: string } | { redirect: string; temporary?: true }

/**
 * The fixed variant of a public path, with the internal path the proxy rewrites it to; a `{redirect}` for
 * a withdrawn pilot path; or `null` for a path that negotiates.
 *
 * - `/vi` + a live pilot path or a phase-1 family path (`hasViTwin`) → `vi`, rendered at the PLAIN path (the
 *   proxy prefixes the variant, so it is the same ISR entry, and the same purge, as the plain path's `vi`
 *   variant — revalidatePublicPath).
 * - `/vi` + a retired path or retired family → `{redirect: plain}` (the proxy answers 308, query kept).
 * - any other `/vi…` → null: the proxy's INTERNAL_PREFIX rule 404s it, as before the pilot.
 * - a plain live pilot path → `en`, for everyone (V-a). A plain FAMILY path → null: it negotiates.
 * - a guide → its article's language (V1).
 *
 * ⚠️ EXACT MATCH ON THE PATH. A trailing slash, a sub-path or a different case is not the guide (Next
 * redirects the slash away before this runs, and the others are 404s either way).
 * ⚠️ `Object.hasOwn`, NOT `FIXED_LANG[slug]`: a path of `/constructor` or `/__proto__` must not read
 * the prototype and come back "pinned".
 */
export function pinnedRoute(pathname: string, lists: ViPilot = VI_PILOT): PinnedRoute | null {
  if (!pathname.startsWith('/')) return null
  // A live language folder: its language for everyone, at the plain path's own entry under that `[lang]`. A folder path
  // without a folder copy → null, and the proxy renders it under the visitor's variant, where no route matches: a 404,
  // exactly as before the folder existed (a non-twin `/vi…` 404s the same way).
  const folder = folderPrefixed(pathname, lists)
  if (folder) {
    if (servesFolder(folder.plain, folder.lang, lists)) return { variant: folderOf(folder.lang), internalPath: folder.plain }
    // Not translated (any more): English, for now. Never a 404 on a URL that may be indexed, never a permanent redirect.
    return inFolderFamily(folder.plain, lists) ? { redirect: folder.plain, temporary: true } : null
  }
  const plain = viPrefixed(pathname)
  if (plain !== null) {
    if (servesVi(plain, lists)) return { variant: 'vi', internalPath: plain }
    if (isRetiredTwin(plain, lists)) return { redirect: plain }
    return null
  }
  if (lists.live.includes(pathname)) return { variant: 'en', internalPath: pathname }
  // The general guide library (src/lib/guides): the address says the language, so no list comes with it.
  if (/^\/guides(?:\/[a-z0-9]+(?:-[a-z0-9]+)*)?$/.test(pathname)) return { variant: 'en', internalPath: pathname }
  if (/^\/huong-dan(?:\/[a-z0-9]+(?:-[a-z0-9]+)*)?$/.test(pathname)) return { variant: 'vi', internalPath: pathname }
  // A model price page (src/lib/model-pages.ts): /gia/<slug> is Vietnamese, /price/<slug> English — and each address's hub
  // (2026-11-27, the list of model pages): /gia Vietnamese, /price English.
  if (/^\/gia(?:\/[a-z0-9]+(?:-[a-z0-9]+)*)?$/.test(pathname)) return { variant: 'vi', internalPath: pathname }
  if (/^\/price(?:\/[a-z0-9]+(?:-[a-z0-9]+)*)?$/.test(pathname)) return { variant: 'en', internalPath: pathname }
  const slug = pathname.slice(1)
  if (!slug || !Object.hasOwn(FIXED_LANG, slug)) return null
  return { variant: FIXED_LANG[slug].lang, internalPath: pathname }
}

/** The variant a path is pinned to, or null (a negotiating path, or a pilot redirect). */
export function pinnedVariant(pathname: string, lists: ViPilot = VI_PILOT): RenderLang | null {
  const r = pinnedRoute(pathname, lists)
  return r && 'variant' in r ? r.variant : null
}

/**
 * The public path of a pinned page's other language, or `null` when it is not pinned or has none: a
 * guide's translation, or a pilot path's twin (`/` ↔ `/vi`). A family's `/vi…` twin is pinned (→ its plain
 * path); a family's plain path is not (it negotiates) → null — language-context.tsx sends a Vietnamese choice
 * there to `viTwinPath` itself.
 */
export function pinnedPair(pathname: string, lists: ViPilot = VI_PILOT): string | null {
  // A folder page's other language is its plain path (language-context.tsx sends a pick to the exact URL: pathInLanguage).
  const folder = folderPrefixed(pathname, lists)
  if (folder) return servesFolder(folder.plain, folder.lang, lists) ? folder.plain : null
  const plain = viPrefixed(pathname)
  if (plain !== null) return servesVi(plain, lists) ? plain : null
  if (lists.live.includes(pathname)) return viTwin(pathname)
  if (!pinnedVariant(pathname, lists)) return null
  // A model price page's twin is the same slug at the other language's address; the hub's is the other hub.
  const model = /^\/(gia|price)(\/.+)?$/.exec(pathname)
  if (model) return `/${model[1] === 'gia' ? 'price' : 'gia'}${model[2] ?? ''}`
  // A library guide is pinned by its address, not by this list. Its other language, if it has one, is in the article's own hreflang.
  if (!Object.hasOwn(FIXED_LANG, pathname.slice(1))) return null
  const pair = FIXED_LANG[pathname.slice(1)].pair
  return pair ? `/${pair}` : null
}

/**
 * The path an app-chrome check should compare against: `/vi…` of a live twin (pilot or family) → its plain path, so
 * the mobile nav's Explore tab is active on `/vi` and a search from `/vi/c/x` keeps category `x`
 * (mobile-nav.tsx, explorer-presence.ts). Anything else is returned as it is.
 */
export function stripViPrefix<T extends string | null | undefined>(pathname: T, lists: ViPilot = VI_PILOT): T | string {
  if (!pathname) return pathname
  // A live folder's page compares as its plain path too.
  const folder = folderPrefixed(pathname, lists)
  if (folder && servesFolder(folder.plain, folder.lang, lists)) return folder.plain
  const plain = viPrefixed(pathname)
  return plain !== null && servesVi(plain, lists) ? plain : pathname
}

/**
 * Where a link to `href` should point on a page rendered in `variant`: the `/vi` twin when the page is
 * Vietnamese and the target has one (`hasViTwin`: a pilot path or a phase-1 family), so a Vietnamese reading
 * never links into the English-pinned plain URL (V3b) and a family's Vietnamese page links (and redirects) to
 * Vietnamese addresses. Query and hash ride along. Anything else — an English page, a target without a twin,
 * an absolute or protocol-relative URL — is returned unchanged, so with the lists empty this is the identity.
 * ⛔ It never produces a `/vi` path that does not render (lang-pinned.test.ts).
 */
export function localizedHref(href: string, variant: string, lists: ViPilot = VI_PILOT): string {
  if (!href.startsWith('/') || href.startsWith('//')) return href
  const cut = href.search(/[?#]/)
  const path = cut === -1 ? href : href.slice(0, cut)
  const rest = cut === -1 ? '' : href.slice(cut)
  // ⛔ A FOLDER PAGE LINKS INTO ITS OWN FOLDER where the target has a copy, so a reader — and Googlebot, which discovers the
  // folder by these links — stays in the language; a target without one is the plain URL. `variant` is a page's `[lang]`
  // or a reader's language, so a live folder's reader on a PLAIN page is sent into the folder too (its pages render their
  // language on the server); every other reader's links are as before.
  const folder = liveFolderOf(variant, lists)
  if (folder) return hasFolderTwin(path, folder, lists) ? folderPath(folder, path) + rest : href
  if (variant !== 'vi') return href
  return hasViTwin(path, lists) ? viTwin(path) + rest : href
}

/**
 * The public URL of the page at `pathname` (a plain path, a `/vi` twin or a live folder page) in `lang`: the `/vi` twin, the
 * live folder copy, or the plain path (English, and a language without a folder, which the plain URL serves through its
 * cookie). Query and hash are the caller's. Used by the language picker (page-in-language.ts). A listing is included (VI_ROW_FAMILIES):
 * every language's address of one renders for a reader; whether search is offered it is the page's own canonical.
 */
export function pathInLanguage(pathname: string, lang: string, lists: ViPilot = VI_PILOT): string {
  const folder = folderPrefixed(pathname, lists)
  const vi = viPrefixed(pathname)
  const plain = folder ? folder.plain : vi !== null && servesVi(vi, lists) ? vi : pathname
  if (lang === 'vi') return servesVi(plain, lists) ? viTwin(plain) : plain
  const target = liveFolderOf(lang, lists)
  if (target && servesFolder(plain, target, lists)) return folderPath(target, plain)
  return plain
}

/**
 * ⛔ THE FOOTER LANGUAGE PICKER'S LINKS (crawlable language links, owner "a", 2026-12-06): the public URL, in `lang`, of the page a
 * render's usePathname names. A server render of a negotiated page sees the proxy's rewrite (`/en/x`, or `/vi/x` for a reader
 * with a Vietnamese cookie) where the browser sees `/x`, so that segment goes first: `/en` and `/vi` are never a public page of
 * their own (a public `/en/…` 404s; `/vi` alone is the home page's twin, whose plain path is `/`), and a public `/vi` twin strips to
 * the same plain path pathInLanguage would find. A folder page (`/ko/x`) is pathInLanguage's own. Same answer on both sides.
 * ⛔ A LISTING LINKS ITS PLAIN PAGE FOR EVERY LANGUAGE: crawlers follow these, and the path cannot say which languages it has words in
 * (VI_ROW_FAMILIES); its hreflang and the sitemap name those. The reader's tap is setLang, which goes to the language's address.
 */
export function pickerHref(pathname: string, lang: string, lists: ViPilot = VI_PILOT): string {
  const variant = /^\/(?:en|vi)(?=\/|$)/.exec(pathname)
  const page = variant ? pathname.slice(variant[0].length) || '/' : pathname
  const plain = pathInLanguage(page, 'en', lists)
  return matches(plain, lists.rowFamilies) ? plain : pathInLanguage(page, lang, lists)
}

/**
 * Does the `/vi` pilot exist on this HOST? Not on a storefront's own host (`<label>.<apex>`): src/proxy.ts
 * pins nothing there — its `/` is the shop — and only sends a live `/vi` twin on to the apex with a 308
 * (proxy.vi-pilot.test.ts). The apex, its `www`, localhost and any unrelated host keep it. ⚠️ FOR
 * CALL-TIME CHECKS IN HANDLERS ONLY (header.tsx): cached HTML is shared by every host, so a rendered
 * href cannot ask this — the proxy's 308 is what catches those.
 */
export function pilotOnHost(hostname: string, appUrl: string | null | undefined): boolean {
  let apex = ''
  try { apex = new URL(appUrl ?? '').hostname.replace(/^www\./, '') } catch { return true }
  const host = hostname.toLowerCase()
  return !apex || host === apex || host === `www.${apex}` || !host.endsWith(`.${apex}`)
}

/**
 * The variant a HANDLER should navigate with when it means to STAY IN THE SHOP: `variant`, except on a host
 * without the pilot (a shop's host — pilotOnHost), where a `/vi…` target would bounce to the apex and out
 * of the shop, while the plain URL stays on the shop's host in the reader's own language (a shop's host
 * negotiates every path, and its `/` is the shop's own explorer). The header's search, brand, map and area
 * and a grid's "show on map" use it. ⚠️ A STORED, MARKETPLACE-WIDE link (a saved search, an alert) must
 * NOT: it keeps the twin, and the proxy's bounce to the apex is exactly where it belongs (hrefHere).
 * Reads `location`, so call it at click time, never while rendering (see pilotOnHost).
 */
export function hereVariant(variant: string): string {
  if (typeof window === 'undefined') return variant
  return pilotOnHost(window.location.hostname, process.env.NEXT_PUBLIC_APP_URL) ? variant : 'en'
}

/**
 * A STORED `/vi…` link opened in a build without that twin — eno.forum, which has no pilot (its `/vi` is a
 * 404) — back to the plain URL, the same page there. The saved-search cron runs on eno.vn and writes
 * `/vi?…` for a Vietnamese recipient (A1-LANG), but the notification row is in the database both editions
 * share. public/sw.js applies the same rule to a push's URL.
 * ⚠️ A SHOP'S HOST KEEPS THE TWIN, unlike a handler's hereVariant: src/proxy.ts sends a live twin asked of
 * a shop's host on to the apex, which is where a marketplace-wide saved search belongs — the plain `/?…`
 * there would be that one shop's own explorer. Anything that is not a `/vi…` twin is returned as it is.
 */
export function hrefHere(href: string, lists: ViPilot = VI_PILOT): string {
  const cut = href.search(/[?#]/)
  const plain = viPrefixed(cut === -1 ? href : href.slice(0, cut))
  if (plain === null || servesVi(plain, lists)) return href
  return plain + (cut === -1 ? '' : href.slice(cut))
}

/**
 * The head of a pilot page (V3b, decision V-g): its canonical and the reciprocal alternates — the plain URL
 * for `en` and `x-default`, the `/vi` twin for `vi-VN` — or `null` when `plain` is not a live pilot path,
 * in which case the page emits exactly what it did before the pilot. `origin` has no trailing slash.
 * ⚠️ PILOT PATHS ONLY, DELIBERATELY, AND NO PAGE CALLS IT ANY MORE: every twin page's head (pilot and phase-1
 * families, robots-aware — no alternates on a noindex page) is `langAlternatesFor` (src/lib/lang-alternates.ts),
 * which gives the pilot paths exactly this function's output (lang-alternates.test.ts holds the parity).
 */
export function langAlternates(
  plain: string,
  variant: string,
  origin: string,
  lists: ViPilot = VI_PILOT,
): { canonical: string; languages: Record<'en' | 'vi-VN' | 'x-default', string> } | null {
  if (!lists.live.includes(plain)) return null
  // The root WITH its slash, as langAlternatesFor (Seobility, 2026-11-23: the bare origin is a redirect).
  const at = (p: string) => `${origin.replace(/\/+$/, '')}${p}`
  const en = at(plain)
  const vi = at(viTwin(plain))
  return { canonical: variant === 'vi' ? vi : en, languages: { en, 'vi-VN': vi, 'x-default': en } }
}

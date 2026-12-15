import type { Metadata } from 'next'
import { detectContentLang, looksVietnamese } from '@/lib/detect-lang'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { LANGS } from '@/lib/i18n/langs'
import { normalizePhone } from '@/lib/phone'
import { SOCIALS, X_SITE } from '@/lib/socials'
import { clipTitle, firstThatFits, sentenceDescription } from '@/lib/meta-description'
import { TITLE_MAX_PX, titlePx } from '@/lib/serp-width'
import type { LegalOperator } from '@/lib/site-legal'

/**
 * WHO THIS SITE IS, IN THE SHAPE MACHINES READ — the pieces the root layout's Organization/WebSite
 * JSON-LD, /about and /llms.txt must agree on.
 *
 * ⚠️ PURE AND IMPORT-LIGHT ON PURPOSE (no db, no server-only): the root layout, a server page, a route
 * handler and the tests all read it, and none of them should pay for a database client to learn a
 * URL fragment.
 */

/**
 * ⚠️ POSTING IS FREE TODAY, AND THIS IS THE ONE FLAG THE MACHINE-FACING SURFACES READ FOR IT.
 * Source of truth is legal copy, not this file: Operating Regulations Article 8
 * (src/app/[lang]/regulations/page.tsx, `id: 'fees'` — "Posting, browsing and contacting sellers
 * on … are currently free") and the Terms' Fees section (src/app/[lang]/terms/page.tsx, `id: 'fees'`
 * — "Creating an account, browsing and posting are currently free"). Both promise that any fee is
 * published in VND at least 5 days before it applies.
 * ⛔ THE DAY A FEE IS ANNOUNCED, FLIP THIS WITH THOSE TWO PAGES. /about, /llms.txt and the homepage
 * sentence stop saying "free" the moment it is false; nothing else needs finding by grep.
 */
export const POSTING_IS_FREE = true

/**
 * The site's own one-sentence description on eno.vn: the default <meta name="description"> (the layout's, so the home page's
 * English one), the WebSite node's and the home WebPage node's. ⛔ 50–160 characters (owner 2026-11-17; layout-description.test.ts).
 */
export const MARKETPLACE_DESCRIPTION = `${SITE_NAME} is a ${POSTING_IS_FREE ? 'free ' : ''}classifieds marketplace in Vietnam for expats and locals: homes and rooms for rent, cars and motorbikes, jobs and used goods.`

/**
 * This deployment's origin — same derivation as src/app/llms.txt/route.ts and robots.txt/route.ts:
 * NEXT_PUBLIC_APP_URL, which next.config.ts asserts matches the edition, with an edition-correct
 * fallback. A function, not a constant, so a test can stub the env and see the change.
 */
export function siteOrigin(): string {
  return process.env.NEXT_PUBLIC_APP_URL || `https://${SITE_NAME}`
}

/**
 * The JSON-LD node ids. `#organization` / `#website` fragments on the site root are the convention
 * Google's own examples use; what matters is that every page that REFERS to the entity writes the
 * same string the layout DECLARES, which is why these are functions here and never typed inline.
 */
export const organizationId = (origin: string) => `${origin}/#organization`
export const websiteId = (origin: string) => `${origin}/#website`

/**
 * The marketplace Organization node's `@type`: the most specific schema.org subtype that is TRUE.
 *
 * Google asks for "the most specific schema.org subtype of Organization" and gives OnlineStore as the
 * e-commerce example. eno is not one: it sells nothing itself, takes no payment and ships nothing
 * (the layout's own description says there are no payments on the platform), so OnlineStore would
 * claim a checkout that does not exist. OnlineBusiness, "a particular online business, either
 * standalone or the online part of a broader organization", is what a classifieds site is. Not a
 * LocalBusiness either: the head office is a registered address, not a place customers visit.
 *
 * ⚠️ MARKETPLACE ONLY. The layout keeps plain `Organization` on eno.forum, whose operator is not yet
 * incorporated (src/lib/site-legal.ts); the node there carries no entity fields to type more
 * precisely. The pages that REFER to the node by @id (help articles, guides) keep
 * `"@type": "Organization"` on the reference: OnlineBusiness is its subtype, so the two agree.
 */
export const ORGANIZATION_TYPE = 'OnlineBusiness'

/**
 * A Vietnamese number in E.164 ("+84772007921") for structured data, or null when it is not one.
 *
 * Google's Organization docs: telephone must "include the country code". site-legal.ts transcribes
 * the local form the certificate prints ("0772007921") and must keep doing so, so the conversion
 * happens here, at the machine-facing edge. It rides normalizePhone (src/lib/phone.ts), the repo's
 * one Vietnamese normaliser (the stored Seller.phone key and every tel: link), rather than a second
 * copy of its rules, and only adds a shape check on the result.
 *
 * ⛔ NULL, NEVER A GUESS. The pending operator's phone is the "đang cập nhật" placeholder (no digits),
 * and a foreign or malformed number would normalise to something that is not a Vietnamese number:
 * both come back null and the caller drops the field. +84 plus 9 digits is a mobile, plus 10 a
 * landline (two-digit area code since the 2017 renumbering).
 */
export function toE164VN(phone: string | null | undefined): string | null {
  const e164 = normalizePhone(phone ?? '')
  return /^\+84\d{9,10}$/.test(e164) ? e164 : null
}

/**
 * Profiles eno OWNS that are not social channels, so they belong in `sameAs` but not in the footer
 * row (src/lib/socials.ts renders every entry there). Owner, 2026-09-28: the Crunchbase company
 * profile and the Pinterest business account (its website claim is the p:domain_verify tag in the
 * layout). Directory listings and review pages eno does not control stay out.
 */
export const ENTITY_PROFILES: readonly string[] = [
  'https://www.crunchbase.com/organization/eno-vn-9f19',
  'https://www.pinterest.com/enovietnam/',
  // eno's GitHub organisation moved to SOCIALS on 2026-11-18 (a visible footer mark; ora.ai): still in sameAs from there.
  // The developer pages of the two app stores (owner, 2026-11-17: "yes" after the HubSpot AI Search Grader). Both stores list
  // the publisher as ENO Company Limited, the operator itself, so they name the same entity — unlike an app's own listing,
  // which names the app. Apple's URL is the lookup's artistViewUrl (id6819638571) without its ?uo= tracking parameter; the
  // Vietnam storefront because it always carries the app (src/lib/app-store-links.ts).
  'https://apps.apple.com/vn/developer/eno-company-limited/id6819638571',
  'https://play.google.com/store/apps/developer?id=Eno+Company+Limited',
  // eno.vn's public Telegram channel (2026-11-27; its page, read that day, is titled "eno.vn — rao vặt Việt Nam" and links
  // https://eno.vn). sameAs only: the footer's Telegram mark is the chat account, a contact line, not a profile.
  'https://t.me/enovietnam',
  // eno.vn's own Wikidata item (2026-11-29, owner "go" on the AI-visibility plan): "eno.vn — online classifieds marketplace in
  // Vietnam", official website https://eno.vn (P856). The operator, ENO Company Limited, is Q142299861; this node is the
  // marketplace, so it names the marketplace item. ChatGPT answered "what is eno?" with the ENO fruit-salt antacid: a Wikidata
  // sameAs is the entity link that tells the two apart.
  'https://www.wikidata.org/wiki/Q142299893',
]

/**
 * ONE SENTENCE THAT SEPARATES eno.vn FROM THE ANTACID (schema.org disambiguatingDescription). SEO Site Checkup's ChatGPT
 * visibility analysis, 2026-11-29: asked "What is eno, and who is it intended for?", ChatGPT described ENO Fruit Salt.
 * The marketplace node already says what eno.vn is (`description`); this says what it is not, in the field schema.org keeps
 * for exactly that.
 */
export const DISAMBIGUATING_DESCRIPTION =
  'eno.vn is an online classifieds marketplace in Vietnam, operated by ENO Company Limited. It is not related to ENO fruit salt, the antacid brand.'

/**
 * What eno.vn knows about (schema.org knowsAbout): its own categories and the guides it publishes, as topics, never claims.
 * Country-wide like `areaServed` below, and for the same reason: a city here would be a static claim about where stock is.
 */
export const KNOWS_ABOUT = [
  'Online classifieds in Vietnam',
  'Second-hand goods in Vietnam',
  'Apartment and room rentals in Vietnam',
  'Car and motorbike rentals in Vietnam',
  'English teaching jobs in Vietnam',
  'Buying phones and electronics in Vietnam',
] as const

/**
 * The fields that make the Organization node an ENTITY rather than a name — @id, the owned social
 * profiles, where it operates and the languages its interface runs in.
 *
 * ⛔ MARKETPLACE EDITION ONLY — the caller gates it, and must. These are eno.vn's profiles and
 * identity; asserting them from eno.forum would tell search engines the two sites are one entity,
 * which is the opposite of what the edition split and the layout's own comment establish. Omitting is
 * the reversible choice until counsel says otherwise.
 *
 * `sameAs` is every SOCIALS entry marked `me: true` plus ENTITY_PROFILES below — the profiles eno
 * OWNS. The community group is
 * deliberately not one (a place members post, not an identity of eno; see src/lib/socials.ts).
 *
 * `knowsLanguage` is the interface roster in src/lib/i18n/langs.ts as BCP 47 codes. ⚠️ That is the
 * languages the SERVICE runs in (UI plus machine-translated listings and chat); the languages a human
 * answers support in stay on `contactPoint.availableLanguage` (vi, en). Do not merge the two.
 *
 * `areaServed` is the country and nothing narrower: a city list here would be a static claim about
 * where stock is, and stock moves (measured 2026-09-27: every rental is in Ho Chi Minh City, yet
 * /llms.txt used to promise Hanoi and Da Nang). /about and /llms.txt state the city split live.
 */
export function marketplaceOrganizationFields(origin: string) {
  return {
    '@id': organizationId(origin),
    sameAs: [...SOCIALS.filter((s) => s.me).map((s) => s.href), ...ENTITY_PROFILES],
    areaServed: { '@type': 'Country', name: 'Vietnam' },
    knowsLanguage: [...LANGS],
    knowsAbout: [...KNOWS_ABOUT],
    // How eno.vn's guides are written and approved (the guides hub's "How these are made"; owner 2026-11-22).
    publishingPrinciples: `${origin}/guides#how`,
    disambiguatingDescription: DISAMBIGUATING_DESCRIPTION,
    ...(POSTING_IS_FREE && !IS_SERVICES ? { makesOffer: marketplacePriceOffer(origin) } : {}),
  }
}

/** The brand's name, url and logo, as the layout's Organization node and its plain-typed alias both state them. */
export function organizationBrandFields(origin: string) {
  return { name: SITE_NAME, url: origin, logo: `${origin}/logo.svg` }
}

/**
 * THE SAME ENTITY AGAIN, TYPED PLAIN `Organization` (owner 2026-11-17, "go" on the AEO checker's +8). The layout's node
 * stays ORGANIZATION_TYPE, the most specific true type, as Google asks. This block repeats its `@id`, so any JSON-LD
 * reader merges the two into ONE node typed both — it is an Organization — and Google sees nothing new. Its only purpose
 * is readers that match the literal type string: aeo.js (check.aeojs.org) looks for `@type === 'Organization'` on a
 * top-level block and scored eno.vn "Organization name / logo missing" though both were there.
 * ⚠️ MARKETPLACE ONLY, as the @id and sameAs are (the layout says why); eno.forum's node is plain Organization already.
 * Name, url and logo come from organizationBrandFields, which the layout node spreads too.
 */
export function organizationAliasNode(origin: string, details: OrganizationAliasDetails = {}) {
  const { '@id': id, sameAs } = marketplaceOrganizationFields(origin)
  return { '@context': 'https://schema.org', '@type': 'Organization', '@id': id, ...organizationBrandFields(origin), ...details, sameAs }
}

/**
 * What the alias repeats from the layout node besides name, url and logo (2026-11-30, Geordy's AI-readiness check: "Organization is
 * missing Description, Contact info, Founding date" — it read this block, not the OnlineBusiness one beside it). The layout passes the
 * SAME values its main node carries, so a reader that merges the two by @id sees one entity, never two that disagree.
 */
export type OrganizationAliasDetails = { description?: string; foundingDate?: string; contactPoint?: unknown }


/**
 * ⛔ WHAT USING THE MARKETPLACE COSTS A BUYER OR SELF-POSTER, AS DATA: 0 VND, on eno.vn only and only while POSTING_IS_FREE
 * (ora.ai pricing-info, 2026-11-16: "schema.org/Offer structured data that carries a price and currency"). It states
 * exactly what Operating Regulations Art. 8 and the Terms' fees section state — browsing, posting one's own listings and
 * contacting sellers. The partner service fees and commissions are in the prose twin, /pricing.md
 * (src/app/md/pricing/route.ts), which this Offer's url points at.
 */
export function marketplacePriceOffer(origin: string) {
  return {
    '@type': 'Offer',
    name: 'Browsing, posting your own listings and contacting sellers',
    description: 'Free for buyers, tenants and anyone posting their own listings (Operating Regulations, Article 8). Fees for signed service partners, and commissions, are listed at the url.',
    price: '0',
    priceCurrency: 'VND',
    url: `${origin}/pricing.md`,
    itemOffered: { '@type': 'Service', name: `Classified listings on ${SITE_NAME}`, provider: { '@id': organizationId(origin) } },
  }
}

/**
 * legalName + registration number, ONLY when the operator's certificate exists.
 *
 * ⛔ GATED ON `registered`, the same gate as the layout's address/contactPoint: an unregistered
 * operator's fields are the "đang cập nhật" placeholders, and emitting those as a legalName would be
 * a false business identity in machine-readable form. It is keyed on the operator passed in (COMPANY
 * = OPERATORS[EDITION]), so eno.forum emits its OWN entity the day it registers — never eno.vn's.
 *
 * `identifier`, not `taxID`: the number is the ERC's mã số doanh nghiệp. It is also the tax code under
 * the 2020 Enterprise Law, but the certificate is what src/lib/site-legal.ts transcribes, so that is
 * what is claimed.
 */
export function registeredOperatorFields(op: Pick<LegalOperator, 'registered' | 'name' | 'erc'> & Partial<Pick<LegalOperator, 'ercIssued'>>) {
  if (!op.registered) return {}
  const founded = op.ercIssued ? isoFromCertificateDate(op.ercIssued) : null
  return {
    legalName: op.name,
    identifier: { '@type': 'PropertyValue', propertyID: 'VN business registration number (mã số doanh nghiệp)', value: op.erc },
    // The company came into being the day its ERC was first issued (Enterprise Law 2020, Art. 30). The latest certificate —
    // đăng ký thay đổi lần thứ 1, 28/09/2026, Nguyễn Quốc Lập as owner (owner 2026-11-30: "take the company formation date
    // from latest erc") — prints "Đăng ký lần đầu: ngày 14 tháng 08 năm 2026", the date site-legal.ts ercIssued holds.
    // ⚠️ An amendment's own date is never the founding date: if ercIssued is ever re-pointed at one, keep the
    // first-registration date here (site-identity.test.ts pins 2026-08-14 so the edit cannot slip by). Left out, never
    // guessed, when the string is not a dd/mm/yyyy date.
    ...(founded ? { foundingDate: founded } : {}),
  }
}

/** '14/08/2026' (the certificate's own form, site-legal.ts ercIssued) → '2026-08-14'; null for anything that is not a real date. */
export function isoFromCertificateDate(s: string): string | null {
  const m = /^(\d{2})\/(\d{2})\/(\d{4})$/.exec(s.trim())
  if (!m) return null
  const iso = `${m[3]}-${m[2]}-${m[1]}`
  const d = new Date(`${iso}T00:00:00Z`)
  return Number.isNaN(d.getTime()) || d.toISOString().slice(0, 10) !== iso ? null : iso
}

/**
 * /about as an AboutPage whose subject is the Organization node the layout declares.
 *
 * Marketplace only, for the reason above: on eno.forum the layout emits no @id to point at, and a
 * second inline Organization node on that page would be the one-entity signal by another route.
 */
export function aboutPageJsonLd(origin: string, page: { name: string; description: string }) {
  return {
    '@context': 'https://schema.org',
    '@type': 'AboutPage',
    '@id': `${origin}/about#webpage`,
    url: `${origin}/about`,
    name: page.name,
    description: page.description,
    isPartOf: { '@id': websiteId(origin) },
    about: { '@id': organizationId(origin) },
    mainEntity: { '@id': organizationId(origin) },
  }
}

/**
 * The link-preview card, for a page that sets its own `openGraph` — which it does through
 * pageOpenGraph() below, never by hand.
 *
 * ⚠️ WHY A PAGE NEEDS IT AT ALL: Next REPLACES a parent's `openGraph` object with the page's, it does
 * not merge into it. A page that overrides only title/description ships no og:image, og:type or
 * og:site_name (measured on the marketplace guides, 2026-09-27). The root layout's OG_IMAGE
 * (src/app/[lang]/layout.tsx) is built from this, and its comment explains the 1200x630 shape.
 */
export const SHARE_CARD = { url: '/og/share-card.jpg', width: 1200, height: 630 } as const
/** The share card's alt — what the image SHOWS, the site, so it is the same on every page that uses it. */
export const SHARE_CARD_ALT = `${SITE_NAME} — buy, sell, rent and connect in Vietnam`
/** The same card described in Vietnamese, for a page whose words are Vietnamese (og:locale vi_VN): the /vi home said it in English. */
export const SHARE_CARD_ALT_VI = `${SITE_NAME} — mua bán, cho thuê và kết nối tại Việt Nam`

type OgImage = { url: string; width?: number; height?: number; alt?: string }
/** What a page says about itself in a link preview. `images` omitted = the site's share card. */
export type PageOg = { title: string; description: string; url?: string; type?: 'website' | 'article'; images?: OgImage[]; /** og:locale:alternate: the languages its twin pages are in */ alternateLocale?: ('vi_VN' | 'en_US')[] }

/**
 * og:locale for a preview — the language its words are WRITTEN in, not the reader's. The Vietnamese
 * guides ("Bán đồ cũ ở đâu được giá") and a category's Vietnamese variant say vi_VN, everything
 * written in English says en_US, and text in another script says nothing (Facebook's default, en_US,
 * would be a lie there).
 * ⛔ FOR COPY WE WRITE, NOT A SELLER'S. The listing page sets none: a seller's description naming
 * "Samsung Galaxy Tab Pro" is four unmarked words, and this reads it as English (review, 2026-09-29).
 * ⚠️ THE DESCRIPTION DECIDES; the title only when there is none. A title is where the NAMES are — a
 * shop ("Honeycomb House | eno.vn" over "Honeycomb House trên eno.vn: 229 tin đăng…" said en_US on the
 * Vietnamese storefront), a bilingual heading ("Prohibited items & services | Hàng hóa & dịch vụ cấm",
 * settled by the English sentence under it) — while the description is a sentence in one language.
 * Judging one string also keeps the two from being GLUED: that made a false unmarked run across the
 * seam ("Minh | eno.vn tin cho" — four words) and read a wholly Vietnamese /c/rentals preview as English.
 * ⚠️ looksVietnamese, not detectContentLang, decides Vietnamese: the detector calls "… for rent —
 * Tây Thạnh Ward" Vietnamese on one letter, and that title is English.
 */
export function ogLocaleFor(title: string, description = ''): 'vi_VN' | 'en_US' | undefined {
  const words = description.trim() ? description : title
  if (looksVietnamese(words)) return 'vi_VN'
  const script = detectContentLang(words)
  return script === null || script === 'vi' ? 'en_US' : undefined
}

/**
 * A page's `openGraph`, ALWAYS with an image, the site name, a type and a locale.
 *
 * ⛔ NEXT REPLACES THE PARENT'S `openGraph`, IT DOES NOT MERGE INTO IT. A page that wrote only
 * `{ title, description }` shipped no og:image at all — /c/rentals, /c/rentals/d1, /hcmc-rent-index
 * and the guides that named themselves unfurled with no picture (curl as facebookexternalhit on
 * prod, 2026-09-29) — and a page with no `openGraph` of its own (/trust, /help, the 36 phone guides)
 * announced itself with the home page's title. src/app/[lang]/og-images-contract.test.ts fails any
 * page that goes back to a literal. `images` defaults to the share card; the PDP writes its own
 * object, with the listing's photos.
 */
export function pageOpenGraph(og: PageOg): NonNullable<Metadata['openGraph']> {
  const { images, type = 'website', ...rest } = og
  const locale = ogLocaleFor(og.title, og.description)
  return {
    ...rest,
    siteName: SITE_NAME,
    type,
    ...(locale ? { locale } : {}),
    images: images?.length ? images : [{ ...SHARE_CARD, alt: locale === 'vi_VN' ? SHARE_CARD_ALT_VI : SHARE_CARD_ALT }],
  }
}

/**
 * The X/Twitter card for the same page. ⚠️ SAME REPLACE-NOT-MERGE RULE, AND IT BIT HARDER: a page
 * that set only `openGraph` inherited the LAYOUT's `twitter`, so every one of them — /c/rentals, the
 * guides — shipped twitter:title "eno.vn - Trusted Expat Marketplace in Vietnam" beside its own
 * og:title (prod, 2026-09-29), and X reads twitter:title first.
 */
export function pageTwitter(og: PageOg): NonNullable<Metadata['twitter']> {
  // `site` here too (2026-11-19): a page's own `twitter` REPLACES the layout's, so the handle set only at the root never reached
  // a page built with these helpers — the home page included (measured live). Never `creator`: a listing is its seller's.
  // The image WITH its alt (2026-11-30: X had no twitter:image:alt, an SEO meta checker's flag): the page's own image's, else the
  // default card's in the page's language, as og:image:alt says it.
  const first = og.images?.[0]
  const alt = first ? first.alt : ogLocaleFor(og.title, og.description) === 'vi_VN' ? SHARE_CARD_ALT_VI : SHARE_CARD_ALT
  return { card: 'summary_large_image', site: X_SITE, title: og.title, description: og.description, images: [{ url: first?.url ?? SHARE_CARD.url, ...(alt ? { alt } : {}) }] }
}

/** Both cards from one description — what a page spreads into its metadata: `...pageShare({ … })`. */
export function pageShare(og: PageOg): Pick<Metadata, 'openGraph' | 'twitter'> {
  return { openGraph: pageOpenGraph(og), twitter: pageTwitter(og) }
}

/**
 * A page whose preview says exactly what its <title> and meta description say: wrap its metadata,
 * `export const metadata: Metadata = withShare({ title, description, alternates })`, and both cards
 * take those two strings — one copy, so they cannot drift — with the canonical as og:url.
 */
export function withShare(m: Metadata & { title: string; description: string }, og?: Pick<PageOg, 'type' | 'images'>, opts?: WithinResultOpts): Metadata {
  const canonical = m.alternates?.canonical
  const { title, description } = withinResult(m.title, m.description, opts)
  return {
    ...m,
    title,
    description,
    ...pageShare({ title, description, ...(typeof canonical === 'string' ? { url: canonical } : {}), ...og }),
  }
}

const SITE_SUFFIX = ` | ${SITE_NAME}`
/** The brand both editions share ("eno"): what a <title> says where it would otherwise name the domain. */
const SITE_BRAND = 'eno'

/**
 * A title and description that fit what a search result shows (Seobility, 2026-11-24: 51 titles over ~580 px and 63
 * descriptions over ~1000 px among the guides and tools that come through withShare). The title drops " | <site>" when it does
 * not fit (60 characters and 570 px, meta-description.ts fitsTitle); a title still too wide by itself falls back to its own
 * head — the words before its first ": ", " — ", " – " or " | " ("How to become an English teacher in Vietnam: step by step"
 * → "How to become an English teacher in Vietnam"), never a word cut — when that head still says something (200 px and up).
 * ⛔ THE DOMAIN ONCE, AT THE END (Seobility crawl 3, 19 pages): a title that names eno.vn mid-title ("How to post a listing on
 * eno.vn, step by step") says the brand, "eno", there instead. With the suffix, "eno.vn" mid-title was "title word repeats";
 * without it (when it did not fit) "domain in title". The page's own text keeps its words; only the <title> changes. The
 * description is cut where a result cuts it (155 characters and 980 px), after a whole sentence when one fits
 * (meta-description.ts sentenceDescription), else at a word.
 * `keepDomain`: a title that names the domain ON PURPOSE keeps it — /developers/mcp, "The eno.vn MCP server for AI agents",
 * what a name-based search for the server matches (developers/mcp/page.tsx; 07, 2026-11-24).
 */
export type WithinResultOpts = {
  keepDomain?: boolean
  /**
   * The words before the colon belong to another page too (src/generated/shared-title-heads.ts): a title too wide is cut at a word
   * instead, so what follows the colon still tells the two apart (A15, 2026-12-15: 16 guides shared 8 titles).
   */
  keepTail?: boolean
}
export function withinResult(title: string, description: string, opts?: WithinResultOpts): { title: string; description: string } {
  const rawBare = title.endsWith(SITE_SUFFIX) ? title.slice(0, -SITE_SUFFIX.length) : title
  // Only a domain INSIDE the words: one that closes them ("How trust works — eno.vn") is already the title's suffix.
  const bare = opts?.keepDomain || rawBare.endsWith(SITE_NAME) ? rawBare : rawBare.split(SITE_NAME).join(SITE_BRAND)
  title = bare === rawBare ? title : `${bare}${SITE_SUFFIX}`
  const head = bare.split(/:\s|\s[—–|]\s/)[0].trim()
  const heads = opts?.keepTail ? [clipTitle(bare)] : head !== bare && titlePx(head) >= 200 ? [`${head}${SITE_SUFFIX}`, head] : []
  // ⛔ "eno" ONCE (Seobility crawl 7, 2026-11-25: help titles "Does it cost anything to buy or sell on eno? | eno.vn" were "title
  // word repeats"). A title whose own words say "eno" goes without " | eno.vn". Every other title is as before.
  const candidates = opts?.keepDomain ? [title, bare, ...heads] : [title, bare, ...heads].filter((t) => !brandTwice(t))
  return { title: firstThatFits(candidates.length ? candidates : [bare]), description: sentenceDescription(description, 155) }
}

/** A title that says the brand word ("eno") in its own words AND carries the " | eno.vn" suffix. */
export function brandTwice(title: string): boolean {
  if (!title.endsWith(SITE_SUFFIX)) return false
  // "eno" as a word — also before a full stop ("…on eno.") — but not the domain ("eno.vn").
  return new RegExp(`(^|[^\\p{L}\\p{N}])${SITE_BRAND}(?![\\p{L}\\p{N}]|\\.[\\p{L}\\p{N}])`, 'iu').test(title.slice(0, -SITE_SUFFIX.length))
}


/**
 * A page's own metadata with its description fitted to a result (sentenceDescription), for a page that sets a hand-written
 * one (Seobility crawl 4, 2026-11-25: 29 guide pages at 1,006–1,591 px of 1,000). The share cards keep the full text — they
 * are built from their own `openGraph` / `twitter` fields, which this leaves alone.
 */
export function fitMeta<M extends Metadata>(m: M, opts?: WithinResultOpts): M {
  // The <title> too, when it does not fit a result (Seobility crawl 7: 7 hand-written guide titles past 580 px) or says "eno"
  // twice: withinResult's rules. A title that fits is left exactly as written.
  // Only a string title is touched; metadata without one keeps no `title` key (a parent's would be overwritten by undefined).
  const fitted = typeof m.title === 'string' && (titlePx(m.title) > TITLE_MAX_PX || brandTwice(m.title)) ? { title: withinResult(m.title, '', opts).title } : {}
  return typeof m.description === 'string' ? { ...m, ...fitted, description: sentenceDescription(m.description) } : { ...m, ...fitted }
}

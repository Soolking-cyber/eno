// Texts and tables a Rust crate compiles in, each named by its file in rust/contract. Import after lib/stubs.
import { readFileSync } from 'node:fs'
import ts from 'typescript'
import { ROOT } from './env'
import { parse } from './source'
import type { PublishBlockCode } from '../../../src/lib/publish-guard'
import type { WithPrivate } from './stubs'

const priv = async <T>(m: Promise<T>) => (await m as T & WithPrivate)
const re = (r: RegExp) => ({ source: r.source, flags: r.flags })

/** The body of /robots.txt a line each, with a mark where the site's address stands: the Rust server puts its own there. */
async function robotsTxt() {
  const had = process.env.NEXT_PUBLIC_APP_URL
  process.env.NEXT_PUBLIC_APP_URL = '{SITE_ORIGIN}' // the route reads it when it is loaded, so nothing may import it before this
  const { GET } = await import('../../../src/app/robots.txt/route')
  if (had === undefined) delete process.env.NEXT_PUBLIC_APP_URL
  else process.env.NEXT_PUBLIC_APP_URL = had
  return { lines: (await GET().text()).split('\n') }
}

/** Article 17's change log, as the marketplace prints it: legal text, so it is exported and never retyped. */
async function regulationsChangeLog() {
  const { CHANGE_LOG, CHANGE_LOG_PER_PAGE } = await import('../../../src/app/[lang]/regulations/change-log')
  return { perPage: CHANGE_LOG_PER_PAGE, entries: CHANGE_LOG.map(({ version, vi, en }) => ({ version, vi, en })) }
}

/** `GET /pricing.md` as the route gives it, with the site's address left open. */
async function pricing() {
  const { GET } = await import('../../../src/app/md/pricing/route')
  const { SITE_ORIGIN } = await import('../../../src/app/md/markdown-response')
  const res = GET()
  return { status: res.status, headers: Object.fromEntries(res.headers), body: (await res.text()).replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}') }
}

/** The newest model year moves with the clock, so it is written as 0 and the server puts it back. */
async function taxonomy() {
  const t = await import('../../../src/lib/taxonomy')
  return {
    taxonomy: t.TAXONOMY.map((c) => ({ ...c, facets: c.facets.map((f) => (f.range?.column === 'year' ? { ...f, range: { ...f.range, max: 0 } } : f)) })),
    listingTypes: t.LISTING_TYPES,
    intentShortcuts: t.INTENT_SHORTCUTS,
    conditionFacet: t.CONDITION_FACET,
    jobTextAttributes: t.JOB_TEXT_ATTRIBUTES,
    marketplaceCategoryDescriptions: t.MARKETPLACE_CATEGORY_DESCRIPTIONS,
    teacherProfileRefusal: t.TEACHER_PROFILE_REFUSAL,
  }
}

async function guidesEdition() {
  const { GUIDE_BANNED, GUIDE_EXCEPTIONS } = await import('../../../src/lib/guides/edition')
  return { banned: re(GUIDE_BANNED), exceptions: [...GUIDE_EXCEPTIONS].map(([slug, patterns]) => [slug, patterns.map(re)]) }
}

/** The guides without their bodies. It changes with every guide carry. */
async function guides() {
  const { GUIDES, GUIDE_BASE, UNLISTED_GUIDES } = await import('../../../src/lib/guides/registry')
  const { GUIDE_CONTENT } = await import('../../../src/lib/guides/content.generated')
  const doc = (d: unknown) => ({ h1: (d as { h1?: string }).h1, description: (d as { description?: string }).description })
  return { base: GUIDE_BASE, unlisted: [...UNLISTED_GUIDES], guides: GUIDES, content: Object.fromEntries(Object.entries(GUIDE_CONTENT).map(([slug, d]) => [slug, doc(d)])) }
}

/** The same for the teaching guides. */
async function teachGuides() {
  const R = await import('../../../src/lib/teach-guides/registry')
  const { TEACH_CONTENT } = await import('../../../src/lib/teach-guides/content.generated')
  return {
    base: R.TEACH_BASE,
    hubUpdated: R.TEACH_HUB_UPDATED,
    hubH1: R.TEACH_HUB_H1,
    clusters: R.TEACH_CLUSTERS,
    guides: R.TEACH_GUIDES,
    contentSlugs: Object.keys(TEACH_CONTENT),
    startPaths: R.TEACH_START_PATHS,
  }
}

async function teacherPlaces() {
  const { VN_PROVINCES } = await import('../../../src/lib/vn-areas')
  const { COVER_CITIES, COVER_AREAS } = await import('../../../src/lib/teachers/cover')
  return {
    provinces: VN_PROVINCES.map((p) => ({ code: p.code, name: p.name, nameEn: p.nameEn })),
    coverCities: COVER_CITIES.map((c) => ({ key: c.key, en: c.en, vi: c.vi })),
    coverAreas: COVER_AREAS.map((a) => ({ key: a.key, city: a.city, en: a.en, vi: a.vi, cityWide: a.cityWide === true, parts: a.parts ?? [] })),
  }
}

/** The language tables behind src/lib/i18n (languages.json keeps the code lists). */
async function i18n() {
  const L = await priv(import('../../../src/lib/i18n/langs'))
  const places = await priv(import('../../../src/lib/i18n/place-names'))
  const words = await priv(import('../../../src/lib/i18n/portable-words'))
  const { translationInstruction } = await import('../../../src/lib/i18n/gemini-translate')
  const P = places.__contract
  const sets = ['SAFE_SINGLE_EN', 'ANY_CASE', 'FOLD_SAFE', 'RUN_TOGETHER_EN', 'NO_EN_TO_VI', 'AMBIGUOUS', 'AMBIGUOUS_UNMARKED', 'LOCATIVES', 'HONORIFICS', 'EN_PLACE_WORDS', 'ONE_READING_VI']
  return {
    languages: L.LANGUAGES,
    intlLocale: L.__contract.INTL_LOCALE,
    uiOnlyListingFallback: L.__contract.UI_ONLY_LISTING_FALLBACK,
    everyLanguageFrom: L.EVERY_LANGUAGE_FROM,
    everyLanguageSellers: [...L.EVERY_LANGUAGE_SELLERS],
    matchLanguageTagJs: L.MATCH_LANGUAGE_TAG_JS,
    geminiInstructions: Object.fromEntries(L.LANGS.map((l) => [l, translationInstruction(l)])),
    places: {
      terms: places.PLACE_TERMS,
      toneSwaps: P.TONE_SWAPS,
      samePlace: P.SAME_PLACE,
      ...Object.fromEntries(sets.map((n) => [n, [...(P[n] as Iterable<string>)]])),
    },
    portable: words.__contract,
  }
}

/** The pages a generated tool may link, in their order. */
async function toolLinks() {
  const { TOOL_LINKS } = await import('../../../src/lib/tools/spec')
  return Object.entries(TOOL_LINKS).map(([path, c]) => ({ path, en: c.en, vi: c.vi }))
}

/** What the phones and the server must agree on in a call, and its fixed words (eno-base: calls_types.rs, calls_card_text.rs; eno-calls: protocol.rs). */
async function callsProtocol() {
  const { CALL_PROTOCOL_VERSION, RING_TIMEOUT_S } = await import('../../../src/lib/calls/types')
  const p = await import('../../../src/lib/calls/protocol')
  return {
    version: CALL_PROTOCOL_VERSION,
    ringTimeoutS: RING_TIMEOUT_S,
    states: p.CALL_STATES,
    endReasons: p.CALL_END_REASONS,
    peerEndReasons: [...p.PEER_END_REASONS],
    limits: {
      sdpLength: p.MAX_SDP_LENGTH,
      candidatesPerEvent: p.MAX_CANDIDATES_PER_EVENT,
      idempotencyKeyLength: p.MAX_IDEMPOTENCY_KEY_LENGTH,
      tabIdLength: p.MAX_TAB_ID_LENGTH,
      negId: p.MAX_NEG_ID,
      snapshotCandidatesPerNeg: p.MAX_SNAPSHOT_CANDIDATES_PER_NEG,
      snapshotNegotiations: p.MAX_SNAPSHOT_NEGOTIATIONS,
      opaqueJsonLength: p.MAX_OPAQUE_JSON_LENGTH,
    },
    cardText: { ...(await import('../../../src/lib/calls/card-text')) },
  }
}

/** The consent texts of the classroom, whose hashes go into the records, and the sentences of a voice recording (eno-classroom: notices.rs, own_voice_script.rs). */
async function classroomTexts() {
  const n = await priv(import('../../../src/lib/classroom/notices'))
  const { SENTENCES } = await import('../../../src/lib/classroom/own-voice-script')
  return {
    notices: {
      personaAi: { version: n.PERSONA_AI_NOTICE_VERSION, body: n.personaAiNoticeBody() },
      photo: { version: n.PHOTO_NOTICE_VERSION, body: n.photoNoticeBody() },
      voice: { version: n.VOICE_NOTICE_VERSION, body: n.voiceNoticeBody() },
      practice: { version: n.PRACTICE_NOTICE_VERSION, body: n.practiceNoticeBody() },
      teacherView: { version: n.TEACHER_VIEW_NOTICE_VERSION, body: n.teacherViewNoticeBody() },
      adult: { version: n.ADULT_NOTICE_VERSION, body: n.adultNoticeBody() },
      guardian: { version: n.GUARDIAN_NOTICE_VERSION, body: n.guardianNoticeBody() },
      assent: { version: n.ASSENT_VERSION, body: n.assentBody() },
    },
    practiceStillCovered: n.__contract.PRACTICE_NOTICE_STILL_COVERED,
    sentences: SENTENCES,
  }
}

/** The classroom's closed lists, its limits and what its vendors cost (eno-classroom: constants.rs, costs.rs; a Rust test compares them). */
async function classroomConstants() {
  const constants = await import('../../../src/lib/classroom/constants')
  const { PRICE } = await import('../../../src/lib/classroom/costs')
  const names = ['CLASSROOM_SUBDOMAIN', 'CLASSROOM_PATH', 'LEVELS', 'SESSION_MINUTES', 'STRICTNESS', 'AVATAR_LOOKS', 'LIKENESS_REQUESTS_OPEN', 'BACKGROUND_UPLOADS_OPEN', 'OWN_VOICE_OPEN', 'VOICE_RATE', 'LIMITS', 'CHILD_ASSENT_AGE', 'SPATIUS_CHILD_AGE', 'ADULT_AGE', 'VOICE_STATUSES', 'VOICE_FAIL_REASONS'] as const
  return { note: 'The closed lists, limits and prices of the classroom (eno-classroom: constants.rs, costs.rs).', ...Object.fromEntries(names.map((name) => [name, constants[name]])), PRICE }
}

/** Who every mail names as its sender (src/lib/emails/layout.ts). */
async function emailSender() {
  const { SITE_NAME } = await import('../../../src/lib/edition')
  const { COMPANY } = await import('../../../src/lib/site-legal')
  return { siteName: SITE_NAME, name: COMPANY.name, nameEn: COMPANY.nameEn, address: COMPANY.address, email: COMPANY.email }
}

/** Short lists that stand in the Rust source as constants: a test there compares them with this file. */
async function smallLists() {
  const { ENO_RUN_PARTNERS } = await import('../../../src/lib/eno-run-partners')
  const { MASK_KEYS } = await import('../../../src/lib/explorer-url-keys')
  const { REACTIONS } = await import('../../../src/lib/reactions')
  const { BOT_TOKENS } = (await priv(import('../../../src/lib/bot-ua'))).__contract
  const { SIGNUP_REQUIRES_PHONE, PHONE_OTP_ENABLED } = await import('../../../src/lib/auth-policy')
  return {
    enoRunPartners: ENO_RUN_PARTNERS, explorerMaskKeys: MASK_KEYS, reactionEmoji: REACTIONS.map((r) => r.emoji), botTokens: BOT_TOKENS,
    authPolicy: { signupRequiresPhone: SIGNUP_REQUIRES_PHONE, phoneOtpEnabled: PHONE_OTP_ENABLED },
  }
}

/** The tables of the trip planner (eno-base: itinerary_data.rs). */
async function itineraryData() {
  const { CITIES, BUDGETS, INTEREST_LABELS, ACCOMMODATION_LABELS, PACE_LABELS, CABIN_LABELS, STOPS_LABELS } = await import('../../../src/lib/itinerary-data')
  return { CITIES, BUDGETS, INTEREST_LABELS, ACCOMMODATION_LABELS, PACE_LABELS, CABIN_LABELS, STOPS_LABELS }
}

/** The AccessTrade campaigns that may be imported, and why the others are refused; `{slug}` stands for the name asked (eno-base: retired_imports.rs). */
async function retiredImports() {
  const m = await import('../../../src/lib/retired-imports')
  return { retired: Object.fromEntries(m.RETIRED_ACCESSTRADE_IMPORTS), importable: Object.fromEntries(m.IMPORTABLE_ACCESSTRADE_CAMPAIGNS), unlisted: m.retiredImportReason('{slug}') }
}

/** Constants of review_seat_accounts.rs and retired_categories.rs, which a test there compares. The addresses as hashes: this file holds no address. */
async function seatsAndShelves() {
  const { createHash } = await import('node:crypto')
  const seats = await import('../../../src/lib/review-seat-accounts')
  const shelves = await import('../../../src/lib/retired-categories')
  return {
    reviewSeatsSha256: seats.STORE_REVIEW_SEAT_EMAILS.map((e) => createHash('sha256').update(e).digest('hex')),
    reviewSeatHeldNote: seats.REVIEW_SEAT_HELD_NOTE,
    reviewSeatListing: seats.REVIEW_SEAT_LISTING_COPY,
    retiredNavCategories: [...shelves.RETIRED_NAV_CATEGORIES],
    unlinkedCategories: [...shelves.UNLINKED_CATEGORIES],
  }
}

/** The words a sign-up beacon may count (eno-base: signup_prompt.rs): the browser sends them, the server knows no others. */
async function signupPrompt() {
  const P = await import('../../../src/lib/signup-prompt')
  return {
    promptEvents: P.SIGNUP_PROMPT_EVENTS,
    gates: P.SIGNIN_GATES,
    gateActions: P.GATE_ACTIONS,
    teacherFormEvents: P.TEACHER_FORM_EVENTS,
    contexts: P.CONTEXTS,
    devices: P.DEVICES,
    langs: P.LANGS,
    unknownContext: P.UNKNOWN_CONTEXT,
  }
}

/** What eno.vn says about itself to machines (eno-base: site_identity.rs). */
async function siteIdentity() {
  const { SITE_NAME } = await import('../../../src/lib/edition')
  const I = await import('../../../src/lib/site-identity')
  return {
    siteName: SITE_NAME,
    postingIsFree: I.POSTING_IS_FREE,
    marketplaceDescription: I.MARKETPLACE_DESCRIPTION,
    organizationType: I.ORGANIZATION_TYPE,
    entityProfiles: I.ENTITY_PROFILES,
    disambiguatingDescription: I.DISAMBIGUATING_DESCRIPTION,
    knowsAbout: I.KNOWS_ABOUT,
    shareCard: I.SHARE_CARD,
    shareCardAlt: I.SHARE_CARD_ALT,
    shareCardAltVi: I.SHARE_CARD_ALT_VI,
  }
}

/** Why a listing is refused, as partners read it; `{window}` stands for the days an "Apply by" may have. A new code does not compile
 *  until it is named here. The two sentences about a licence depend on more than their code (eno-trust: licence_check_copy.rs). */
async function publishRefusals() {
  const { publishBlockedApiMessage } = await import('../../../src/lib/api/publish-blocked-message')
  const codes: Record<Exclude<PublishBlockCode, 'provider_licence_required' | 'provider_licence_invalid'>, true> = {
    identity_unverified: true, identity_pending: true, identity_expired: true, identity_suspended: true, identity_sign_in_required: true,
    account_restricted: true, released_charge_listing_cap: true, photo_required: true, photos_min: true, banned_words: true, contact_in_text: true,
    contact_in_name: true, duplicate_listing: true, location_required: true, category_not_postable: true, teacher_profile_instead: true,
    job_residence_wording: true, job_discrimination: true, job_candidate_fee: true, job_adult_venue: true, photo_not_allowed: true,
    price_required: true, not_a_listing: true, price_placeholder: true, listing_check_limit: true, home_rental_category: true,
    apply_by_required: true, apply_by_invalid: true,
  }
  const sentence = (code: keyof typeof codes) => publishBlockedApiMessage(code, '0000-00-00..0000-00-00').replace(' (0000-00-00 to 0000-00-00)', '{window}')
  return Object.fromEntries((Object.keys(codes) as (keyof typeof codes)[]).map((code) => [code, sentence(code)]))
}

/** The sample data of the partner API's sandbox. */
async function sandbox() {
  const { SANDBOX_CATEGORIES, SANDBOX_LISTINGS } = await import('../../../src/lib/api/sandbox')
  return { categories: SANDBOX_CATEGORIES, listings: SANDBOX_LISTINGS }
}

/**
 * How Intl names the countries and the languages a teacher can pick (eno-base: teachers_countries.rs; eno-teachers: language_list.rs).
 * The names are those of the live image, Bun on Linux: on another system the committed ones stay, and only the lists are taken anew.
 */
async function teacherNames() {
  const { ALL_COUNTRY_CODES } = await import('../../../src/lib/teachers/countries')
  const { LANGUAGES, languageLabel } = await import('../../../src/components/teachers/language-list')
  type Names = { runtime: string; regions: { code: string; en: string; vi: string }[]; languages: { code: string; en: string; vi: string }[] }
  const kept = JSON.parse(readFileSync(`${ROOT}/rust/contract/teacher-names.json`, 'utf8')) as Names
  const live = process.platform === 'linux'
  const A = [...'ABCDEFGHIJKLMNOPQRSTUVWXYZ']
  const codes = [...A.flatMap((a) => A.map((b) => a + b)), ...Array.from({ length: 1000 }, (_, n) => String(n).padStart(3, '0'))]
  const [en, vi] = ['en', 'vi'].map((l) => new Intl.DisplayNames([l], { type: 'region' }))
  const label = (code: string, lang: 'en' | 'vi') => {
    const name = live ? languageLabel(code, lang) : kept.languages.find((l) => l.code === code)?.[lang]
    if (!name) throw new Error(`teacher-names.json: no name for ${code}, export on Linux`)
    return name
  }
  return {
    runtime: live ? `Bun ${process.versions.bun}, ICU ${process.versions.icu}, linux` : kept.runtime,
    countryCodes: ALL_COUNTRY_CODES,
    regions: live ? codes.map((code) => ({ code, en: en!.of(code) ?? code, vi: vi!.of(code) ?? code })).filter((r) => r.en !== r.code || r.vi !== r.code) : kept.regions,
    languages: LANGUAGES.map((l) => ({ code: l.code, name: l.name, also: l.also ?? [], en: label(l.code, 'en'), vi: label(l.code, 'vi') })),
  }
}

/** `GET /auth.md` as the route gives it, with the site's and the MCP server's address left open (rust/crates/eno-agents). */
async function authDocument() {
  const { GET } = await import('../../../src/app/md/auth/route')
  const { SITE_ORIGIN } = await import('../../../src/app/md/markdown-response')
  const { MCP_RESOURCE } = await import('../../../src/lib/api/oauth-grant')
  const res = await GET()
  const body = (await res.text()).replaceAll(MCP_RESOURCE, '{MCP_RESOURCE}').replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}')
  return { status: res.status, headers: Object.fromEntries(res.headers), body }
}

/** The guide cards' names and the company the chart credit names (eno-pages: guide_cards.rs, infographics.rs). It changes with a guide carry. */
async function pagePictures() {
  const { PHONE_GUIDES } = await import('../../../src/lib/phone-guides')
  const { MARKETPLACE_GUIDES } = await import('../../../src/lib/expat-guides')
  const { OPERATORS } = await import('../../../src/lib/site-legal')
  const cards = new Map([...PHONE_GUIDES, ...MARKETPLACE_GUIDES].map((g) => [g.slug, { label: g.label, lang: g.lang ?? 'en' }] as const))
  return { guideCards: [...cards].map(([slug, c]) => ({ slug, ...c })), operatorNameEn: OPERATORS.marketplace.nameEn }
}

/** The patterns `.replace(/…/, …)` of one function, in their order: they stand inside it, so they are read from its source. */
function patternsOf(file: string, fn: string, count: number): { source: string; flags: string }[] {
  const found: { source: string; flags: string }[] = []
  const walk = (n: ts.Node): void => {
    if (ts.isRegularExpressionLiteral(n)) found.push(re(new Function(`return ${n.text}`)() as RegExp))
    ts.forEachChild(n, walk)
  }
  const declared = parse(`${ROOT}/${file}`).statements.find((s) => ts.isFunctionDeclaration(s) && s.name?.text === fn)
  if (declared) walk(declared)
  if (found.length !== count) throw new Error(`${file}: ${fn} has ${found.length} patterns, not ${count}`)
  return found
}

/** The tables and patterns of the feed's four pure modules (eno-base: feed_model.rs, feed_taxonomy.rs, feed_text.rs; eno-listings: feed_diversity.rs). */
async function feed() {
  const D = await priv(import('../../../src/lib/feed-diversity'))
  const M = await import('../../../src/lib/feed-model')
  const T = await priv(import('../../../src/lib/feed-taxonomy'))
  const X = await priv(import('../../../src/lib/feed-text'))
  const rules = (rows: readonly (readonly [RegExp, string])[]) => rows.map(([r, to]) => [re(r), to])
  type Rules = [RegExp, string][]
  return {
    diversity: {
      window: D.FEED_DIVERSITY_WINDOW, defaultSort: D.DEFAULT_FEED_SORT, sharedSeatSubcategories: D.SHARED_SEAT_SUBCATEGORIES,
      sharedSeatSellers: D.SHARED_SEAT_SELLERS, goodsCategorySlugs: D.GOODS_CATEGORY_SLUGS, goodsSeats: D.GOODS_SEATS,
      neutralParams: [...D.__contract.NEUTRAL_FEED_PARAMS as Iterable<string>], allIsUnfiltered: [...D.__contract.ALL_IS_UNFILTERED as Iterable<string>],
    },
    model: { patterns: M.MODEL_RES.map(re), case: rules(M.MODEL_CASE) },
    taxonomy: {
      defaultCategory: T.__contract.DEFAULT_CATEGORY, rules: rules(T.__contract.RULES as Rules),
      subcategories: Object.fromEntries(Object.entries(T.__contract.SUBCATS as Record<string, Rules>).map(([k, v]) => [k, rules(v)])),
      leadNoise: patternsOf('src/lib/feed-taxonomy.ts', 'withoutLeadNoise', 3),
      giftClauses: patternsOf('src/lib/feed-taxonomy.ts', 'withoutGiftClause', 4), accessoryShelves: [...T.ACCESSORY_SHELVES],
    },
    text: { named: X.__contract.NAMED, marked: X.__contract.MARKED },
  }
}

/** The three tables of src/lib/geo.ts (eno-base: geo.rs). One is local to a function, so all are read from the source. */
function geoPlaces() {
  const source = readFileSync(`${ROOT}/src/lib/geo.ts`, 'utf8')
  const table = (name: string) => {
    const found = new RegExp(`const ${name}: Record<[^=]*= (\\{[\\s\\S]*?\\n {0,2}\\})`).exec(source)
    if (!found) throw new Error(`src/lib/geo.ts has no table ${name}`)
    return new Function(`return ${found[1]}`)() as Record<string, [number, number]>
  }
  return { placeCoords: table('PLACE_COORDS'), districts: table('DISTRICTS'), hcmcDistrictCentres: table('HCMC_DISTRICT_CENTRES') }
}

async function helpTopics() {
  const { HELP_TOPICS, withheldHelpTopicSlugs } = await import('../../../src/lib/help-center')
  return { topics: HELP_TOPICS, withheld: withheldHelpTopicSlugs() }
}

/** The preamble the AI search sends with every concierge question (eno-core: vertex_search.rs). */
async function vertexSearch() {
  return { conciergePreamble: (await priv(import('../../../src/lib/vertex-search'))).__contract.CONCIERGE_PREAMBLE }
}

/** What the listing moderation asks (eno-trust: ai_moderation.rs), in the three pieces between what a caller and a seller write. */
async function moderationPrompt() {
  const { PROHIBITED_CATEGORIES } = (await priv(import('../../../src/lib/ai-moderation'))).__contract
  const written = /const prompt = (`[\s\S]*?`)\n {2}parts\.push\(\{ text: prompt \}\)/.exec(readFileSync(`${ROOT}/src/lib/ai-moderation.ts`, 'utf8'))?.[1]
  if (!written) throw new Error('src/lib/ai-moderation.ts: the prompt is not one template any more')
  const text = new Function('PROHIBITED_CATEGORIES', 'input', `return ${written}`)(PROHIBITED_CATEGORIES, { title: '{title}', description: '{description}', extraCategories: '{extra}' }) as string
  const m = /^([\s\S]*)\n\{extra\}([\s\S]*)"\{title\}"([\s\S]*)"\{description\}"$/.exec(text)
  if (!m) throw new Error('src/lib/ai-moderation.ts: the prompt has other parts now')
  return { beforeExtra: m[1], beforeTitle: m[2], beforeDescription: m[3] }
}

/** The words by which a search is read as a district (eno-base: district_query.rs, eno-core: district_slug.rs). */
async function districtWords() {
  const q = (await priv(import('../../../src/lib/district-query'))).__contract as Record<string, string[] & Set<string>>
  const { FORMER_QUAN } = (await priv(import('../../../src/lib/district-slug'))).__contract
  return { surnames: q.SURNAMES, bareSurnames: [...q.SURNAME_BARE_OK], ambiguousNames: [...q.AMBIGUOUS_NAMES], placeWords: q.PLACE_WORDS, notPlaceCompounds: q.NOT_PLACE_COMPOUNDS, formerQuan: [...FORMER_QUAN as Set<string>] }
}

/** The job boards, the places and the screen of a hiring post's text (rust/contract/job-listing.json). */
async function jobListing() {
  const J = await priv(import('../../../src/lib/job-listing'))
  const p = J.__contract as Record<string, RegExp & RegExp[] & [RegExp, string][]>
  const pairs = (rows: [RegExp, string][]) => rows.map(([r, to]) => [re(r), to])
  return {
    boards: Object.entries(J.JOB_BOARDS).map(([key, b]) => ({ key, sellerId: b.sellerId, name: b.name })),
    refusals: J.JOB_TEXT_REFUSAL,
    places: pairs(p.PLACES),
    deny: pairs(p.JOB_DENY),
    residencePhrase: re(p.RESIDENCE_PHRASE),
    foreignerStayPhrase: re(p.FOREIGNER_STAY_PHRASE),
    visaWord: re(p.VISA_WORD),
    visaHashtag: re(p.VISA_HASHTAG),
    thiThucToned: re(p.THI_THUC_TONED),
    thiThucUnmarked: re(p.THI_THUC_UNMARKED),
    sentenceEnd: re(p.SENTENCE_END),
    viFeeAnswer: re(p.VI_FEE_ANSWER),
    freeWords: re(p.FREE_WORDS),
    // In this order: fee, then age and looks.
    negations: [...p.FEE_NEGATIONS, ...p.AGE_LOOKS_NEGATIONS].map(re),
    harmlessNegations: p.HARMLESS_NEGATIONS.map(re),
    viFiller: re(p.VI_FILLER),
    viFillerAux: re(p.VI_FILLER_AUX_RE),
    viFillerUnmarked: re(p.VI_FILLER_UNMARKED),
    filler: [...p.FILLER],
    auxiliaries: [...p.AUXILIARIES],
    lead: re(p.LEAD),
    opensWithConsequence: re(p.OPENS_WITH_CONSEQUENCE),
  }
}

/** As the live image names them, like `teacherNames`: on another system the committed ones stay while there are as many. */
function languageNames(names: string[]): string[] {
  if (process.platform === 'linux') return names
  const kept = (JSON.parse(readFileSync(`${ROOT}/rust/contract/llms-txt.json`, 'utf8')) as { languageNames: string[] }).languageNames
  if (kept.length !== names.length) throw new Error('llms-txt.json: another number of languages, export on Linux')
  return kept
}

/** The long texts of `/llms.txt` and its section files, with the site's address left open. */
async function llmsTxt() {
  const stand = 'https://origin.invalid'
  const was = process.env.NEXT_PUBLIC_APP_URL
  process.env.NEXT_PUBLIC_APP_URL = stand // read once, as the module loads
  const m = (await priv(import('../../../src/lib/llms-txt'))).__contract
  if (was === undefined) delete process.env.NEXT_PUBLIC_APP_URL
  else process.env.NEXT_PUBLIC_APP_URL = was
  const open = (s: unknown) => (s as string).replaceAll(stand, '{origin}')
  const body = open((m.marketplaceBody as (f: null) => string)(null))
  const cut = (from: string, to: string) => {
    const a = body.indexOf(from)
    const b = to ? body.indexOf(to, a + from.length) : body.length
    if (a < 0 || b < 0) throw new Error(`src/lib/llms-txt.ts: the body is not cut at ${from.trim()} any more`)
    return body.slice(a + from.length, b)
  }
  const developerSection = open(m.DEVELOPER_SECTION)
  // In the text only when the site's address is not https://eno.vn.
  const cliPrefix = '`export ENO_BASE_URL={origin}` then '
  if (developerSection.split(cliPrefix).length !== 2) throw new Error('src/lib/llms-txt.ts: the CLI line is not the one this export knows')
  return {
    developerSection,
    cliPrefix,
    keyPages: cut('\n## Key pages\n\n', '\n\n## Categories\n'),
    dataFeeds: cut('\n## Data feeds\n\n', ''),
    operatorLine: `- Operator: ${cut('\n- Operator: ', '\n')}`,
    categoryCopy: m.CATEGORY_COPY,
    summaryOrder: m.SUMMARY_ORDER,
    summaryNoun: m.SUMMARY_NOUN,
    languageNames: languageNames(m.LANGUAGE_NAMES_EN as string[]),
    everyLanguageDay: m.EVERY_LANGUAGE_DAY,
    guidesSection: open(m.MARKETPLACE_GUIDES_SECTION),
  }
}

/** The patterns and word lists of the daily listing translation. */
async function mtJobRules() {
  const { regexSourceText } = await import('../../../src/lib/regex-source')
  const m = (await priv(import('../../../src/lib/mt-job'))).__contract as Record<string, never>
  const letters = (r: RegExp) => ({ source: regexSourceText(r.source, r.flags), flags: r.flags })
  const pairs = (xs: [string, RegExp][]) => xs.map(([k, r]) => [k, letters(r)])
  return {
    script: Object.fromEntries(Object.entries<RegExp>(m.SCRIPT).map(([k, r]) => [k, letters(r)])),
    phone: letters(m.PHONE), contact: letters(m.CONTACT), visaFamilies: pairs(m.VISA_FAMILIES), foreignCurrencies: pairs(m.FOREIGN_CURRENCIES),
    unitWords: m.UNIT_WORDS, unitSigns: m.UNIT_SIGNS, unitWord: letters(m.UNIT_WORD), amount: letters(m.AMOUNT), journey: letters(m.JOURNEY), hanhTrinh: letters(m.HANH_TRINH), card: letters(m.CARD),
    digitZeros: m.DIGIT_ZEROS, lineThenAddress: letters(m.LINE_THEN_ADDRESS), scriptSeam: letters(m.SCRIPT_SEAM), messengerThenAddress: letters(m.MESSENGER_THEN_ADDRESS),
    listingWords: [...m.LISTING_WORDS], enGlue: [...m.EN_GLUE], enOnly: [...m.EN_ONLY], viListingWords: [...m.VI_LISTING_WORDS], viUnmarked: [...m.VI_UNMARKED], titleWords: [...m.TITLE_WORDS],
  }
}

/** What the tutor is told and must answer for one turn (eno-classroom: tutor_ai.rs). The rules are not exported: they are read off the question it makes. */
async function classroomTutor() {
  const { tutorAsk, TUTOR_INSTRUCTION, TUTOR_JSON_SCHEMA } = await import('../../../src/lib/classroom/tutor-ai')
  const c = (o: Record<string, unknown>) => tutorAsk({
    avatarName: 'Anna', persona: '', level: 'A2', band: 'adult', strictness: 'balanced', focusNote: '',
    plan: { brief: '', focus: { goals: [], focusWords: [], recycle: [], drill: [] } }, workingOn: [], history: [],
    learnerText: '', secondsLeft: 300, drillLeft: [], pace: { now: 'natural', slower: true, faster: true }, ...o,
  } as Parameters<typeof tutorAsk>[0])
  const line = (o: Record<string, unknown>, i: number) => c(o).contents[0].parts[0].text!.split('\n')[i]!
  const each = (keys: string[], make: (k: string) => string) => Object.fromEntries(keys.map((k) => [k, make(k)]))
  const bands = ['child-young', 'child', 'teen', 'adult']
  return {
    note: 'What the tutor is told and must answer for one turn (eno-classroom: tutor_ai.rs).',
    instruction: TUTOR_INSTRUCTION,
    bandRule: each(bands, (band) => line({ band }, 1)),
    strictnessRule: each(['soft', 'balanced', 'strict'], (strictness) => line({ strictness }, 2)),
    supportRule: { beginner: line({ level: 'A1' }, 4), asked: line({ level: 'B1' }, 4) },
    paceWords: each(['slowest', 'gentle', 'natural', 'quick'], (now) => /^VOICE PACE: your voice is (.*)\. Possible: /.exec(line({ pace: { now, slower: true, faster: true } }, 5))![1]!),
    schema: c({}).schema,
    jsonSchema: TUTOR_JSON_SCHEMA,
  }
}

/** What the model is told and must answer for a session's report, and the ready-made avatars (eno-classroom: feedback_ai.rs, library_avatars.rs). */
async function classroomReport() {
  const { feedbackAsk } = await import('../../../src/lib/classroom/feedback-ai')
  const { LIBRARY_AVATARS } = await import('../../../src/lib/classroom/library-avatars')
  const none = { goals: [], focusWords: [], recycle: [], drill: [] }
  const ask = feedbackAsk({ level: 'B1', band: 'adult', plan: { brief: '', focus: none }, workingOn: [], turns: [], flaggedWords: [], heardAs: [] })
  return {
    note: 'The report after a practice session and the ready-made avatars (eno-classroom: feedback_ai.rs, library_avatars.rs).',
    instruction: ask.system,
    schema: ask.schema,
    avatars: LIBRARY_AVATARS,
  }
}

/** What the two models are told and must answer for a room a teacher uploads (eno-classroom: backgrounds_upload.rs). */
async function classroomRoomCheck() {
  const m = await priv(import('../../../src/lib/classroom/backgrounds-upload'))
  return { instruction: m.ROOM_CHECK_INSTRUCTION, ask: m.__contract.ASK, schema: m.ROOM_CHECK_SCHEMA }
}

/** The word lists and patterns of the advertising screen, as the classifier holds them. */
async function adBanned() {
  const m = await priv(import('../../../src/lib/ad-banned'))
  const walk = (v: unknown): unknown => v instanceof RegExp ? re(v) : v instanceof Set ? [...v] : Array.isArray(v) ? v.map(walk) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)])) : v
  return { rules: (m as unknown as { AD_BAN_RULES: string[] }).AD_BAN_RULES, ...walk(m.__contract) as Record<string, unknown> }
}

/** The moderation messages a person can be sent. */
async function adminMacros() {
  const { MOD_MACROS, APPEAL_NOTICE } = await import('../../../src/lib/admin-macros')
  return { macros: MOD_MACROS, appealNotice: APPEAL_NOTICE }
}

/** The words beside "Read my CV", whose hash goes into the consent record (eno-teachers: import_notice.rs). */
async function teacherImportNotice() {
  const n = await import('../../../src/lib/teachers/import-notice')
  return { version: n.TEACHER_IMPORT_NOTICE_VERSION, parts: n.IMPORT_NOTICE_PARTS }
}

/** What the concierge's model is told and must answer, and the shelves it may open (rust/crates/eno-concierge/src/brief.rs). The newest model year moves with the clock: the server puts it in. */
async function conciergeBrief() {
  const { conciergeInstructions, CONCIERGE_JSON_SCHEMA, GEMINI_CONCIERGE_SCHEMA } = await import('../../../src/lib/concierge/brief')
  const { CONCIERGE_CATEGORIES, CONCIERGE_HIDDEN_SUBCATEGORIES } = await import('../../../src/lib/concierge/categories')
  const { TAXONOMY } = await import('../../../src/lib/taxonomy')
  const newest = TAXONOMY.flatMap((c) => c.facets).find((f) => f.range?.column === 'year')?.range?.max
  const parts = conciergeInstructions().split(`range 1990-${newest}`)
  if (parts.length !== 2 || conciergeInstructions().includes('{MAX_YEAR}')) throw new Error('concierge-brief.json: the newest model year is not in the instructions exactly once')
  return {
    instructions: parts.join('range 1990-{MAX_YEAR}'),
    schema: CONCIERGE_JSON_SCHEMA,
    geminiSchema: GEMINI_CONCIERGE_SCHEMA,
    categories: CONCIERGE_CATEGORIES,
    hiddenSubcategories: [...CONCIERGE_HIDDEN_SUBCATEGORIES],
  }
}

/** The home banner's slides, with what the apps get of them (GET /api/native/promo-slides). */
async function promoSlides() {
  const { PROMO_SLIDES } = await import('../../../src/lib/promo-slides')
  return PROMO_SLIDES.map(({ key, href, art }) => ({ key, href, art: art ? { mobile: art.mobile, alt: art.alt, altVi: art.altVi, partner: art.partner } : null }))
}

/** What a seller is told about a step of the enforcement ladder (eno-trust: enforcement.rs). */
async function enforcementNotices() {
  return (await priv(import('../../../src/lib/enforcement'))).__contract.NOTICE
}

/** The severe-abuse list of the filter on what people write (eno-base: severe_abuse_words.rs). The order of the source. */
async function severeAbuseWords() {
  const { SEVERE_ENTRIES } = await import('../../../src/lib/severe-abuse-words')
  const terms: Record<string, string[]> = {}
  for (const e of SEVERE_ENTRIES) (terms[e.category] ??= []).push(e.term)
  return { terms, accentedOnly: SEVERE_ENTRIES.filter((e) => e.accentedOnly).map((e) => e.term) }
}

/** What the model is told before it reads a teacher's CV, and the shape of its answer (eno-teachers: import_ai.rs). */
async function teacherImport() {
  const { IMPORT_INSTRUCTION, IMPORT_RESPONSE_SCHEMA } = await import('../../../src/lib/teachers/import-ai')
  return { instruction: IMPORT_INSTRUCTION, responseSchema: IMPORT_RESPONSE_SCHEMA }
}

/** The logos that the package simple-icons has, as src/lib/brand-icons.ts reads them, without the drawings (4.7 MB). It changes only with the package. */
async function brandIcons() {
  const icons = Object.values(await import('simple-icons') as unknown as Record<string, { slug: string; title: string; path: string }>)
  return icons.filter((i) => i?.slug && i.path).map((i) => [i.slug, i.title])
}

/** The partner shops: whose unread chats eno's team counts, where each states its returns, and its own website. */
async function partnerShops() {
  const { PARTNER_INBOX_HANDLES } = await import('../../../src/lib/partner-inbox')
  const { PARTNER_RETURN_POLICIES } = await import('../../../src/lib/partner-return-policies')
  const { PARTNER_SOURCES } = await import('../../../src/lib/partner-source-link')
  return {
    inboxHandles: PARTNER_INBOX_HANDLES,
    returnPolicies: Object.entries(PARTNER_RETURN_POLICIES).map(([sellerId, p]) => ({ sellerId, ...p })),
    sources: Object.entries(PARTNER_SOURCES).map(([handle, s]) => ({ handle, ...s })),
  }
}

/** What a price band without a model is keyed on, and the wording an ON of the price alerts counts under. */
async function priceRules() {
  const { FALLBACK_FACET, FALLBACK_MIN_SELLERS, FALLBACK_NEVER_CATEGORIES } = await import('../../../src/lib/price-fallback')
  const { PRICE_ALERT_NOTICE_VERSION } = await import('../../../src/lib/price-drop-rules')
  return {
    alertNoticeVersion: PRICE_ALERT_NOTICE_VERSION,
    fallbackMinSellers: FALLBACK_MIN_SELLERS,
    fallbackNever: [...FALLBACK_NEVER_CATEGORIES],
    fallbackFacet: Object.entries(FALLBACK_FACET).map(([shelf, facet]) => ({ shelf, facet })),
  }
}

/** The outline of the eno.vn mark and its measured box (eno-trust: watermark_mark.rs). */
async function watermark() {
  const m = await import('../../../src/lib/core/watermark-mark')
  return { path: m.WORDMARK_D, width: m.MARK_W, height: m.MARK_H, x: m.MARK_X, y: m.MARK_Y }
}

/** What the model is told before it rewrites a teacher's About text, and what is added after an answer that was no good (eno-teachers: bio_ai.rs). */
async function teacherBio() {
  const { BIO_INSTRUCTION, bioContents } = await import('../../../src/lib/teachers/bio-ai')
  const nothing = { facts: [], ownBio: '', grounds: {} } as unknown as Parameters<typeof bioContents>[0]
  const ask = (retry?: Parameters<typeof bioContents>[2]) => String(bioContents(nothing, 'English', retry)[0].parts[1].text)
  const reasons = ['ungrounded', 'thin', 'long', 'placeholder', 'empty', 'same'] as const
  return { instruction: BIO_INSTRUCTION, retryNotes: Object.fromEntries(reasons.map((r) => [r, ask(r).slice(ask().length + 1)])) }
}

/** The words beside "Improve with AI", whose hash goes into the consent record (eno-teachers: bio_notice.rs). */
async function teacherBioNotice() {
  const n = await import('../../../src/lib/teachers/bio-notice')
  return { version: n.TEACHER_BIO_NOTICE_VERSION, parts: n.BIO_NOTICE_PARTS }
}

/** What the check of a teacher's profile photo asks (eno-teachers: photo_check.rs). */
async function teacherPhotoCheck() {
  const { PHOTO_CHECK_INSTRUCTION, PHOTO_CHECK_SCHEMA } = await import('../../../src/lib/teachers/photo-check')
  return { instruction: PHOTO_CHECK_INSTRUCTION, schema: PHOTO_CHECK_SCHEMA }
}

/** Word lists and texts of the publish guard, the product feed, the compliance answers and the check of a listing's photo. */
async function listingRules() {
  const guard = import('../../../src/lib/publish-guard')
  const { BANNED_ACCENTED } = await guard
  const { PROVINCES } = await import('../../../src/components/marketplace/listings-explorer.constants')
  const { slugify } = await import('../../../src/lib/slug')
  const { GOOGLE_PRODUCT_CATEGORY, GPC_BY_SUBCATEGORY } = await import('../../../src/lib/product-feed')
  const { FEED_EXCLUDE_RULES } = (await priv(import('../../../src/lib/product-feed'))).__contract
  const { CURRENT_DECLARATION, DECLARATIONS } = await import('../../../src/lib/compliance/declaration-text')
  const { LISTING_PHOTO_INSTRUCTION, LISTING_PHOTO_SCHEMA } = await import('../../../src/lib/listing-photo-check')
  const { PHOTO_BELLS } = await import('../../../src/lib/listing-photo-pass')
  const units = JSON.parse(readFileSync(`${ROOT}/src/data/vn-units.json`, 'utf8')) as { code: string; nameEn: string }[]
  return {
    'publish-words.json': { banned: (await priv(guard)).__contract.BANNED_WORDS, accented: BANNED_ACCENTED },
    'picker-provinces.json': PROVINCES.map((p) => ({ ...p, code: units.find((u) => slugify(u.nameEn) === p.slug)?.code ?? null })),
    'product-feed.json': {
      categories: GOOGLE_PRODUCT_CATEGORY,
      subcategories: GPC_BY_SUBCATEGORY,
      exclude: (FEED_EXCLUDE_RULES as [RegExp, string][]).map(([rule, reason]) => {
        if (rule.flags) throw new Error('product-feed.ts: a rule with flags')
        return [rule.source, reason]
      }),
    },
    'compliance-texts.json': {
      declarations: Object.values(DECLARATIONS), current: CURRENT_DECLARATION,
      publishBlocked: (await priv(import('../../../src/lib/compliance/publish-block-response'))).__contract.COPY,
    },
    'listing-photo.json': {
      instruction: LISTING_PHOTO_INSTRUCTION, ask: (await priv(import('../../../src/lib/listing-photo-check'))).__contract.ASK,
      schema: LISTING_PHOTO_SCHEMA, bells: PHOTO_BELLS,
    },
  }
}

/** The words of the page at `/app`, a row for each language. */
async function appPage() {
  const route = await import('../../../src/app/app/route') as unknown as WithPrivate
  const copy = route.__contract.COPY as Record<string, { title: string; body: string }>
  return Object.entries(copy).map(([code, { title, body }]) => ({ code, title, body }))
}

/** Answers that depend on nothing in the request and that Rust builds itself: a test there holds its answer to these. */
async function fixedAnswers() {
  const routes = {
    '/ads.txt': await import('../../../src/app/ads.txt/route'),
    '/app-ads.txt': await import('../../../src/app/app-ads.txt/route'),
    '/schemamap.xml': await import('../../../src/app/schemamap.xml/route'),
  }
  const out: Record<string, { status: number; headers: Record<string, string>; body: string }> = {}
  for (const [path, { GET }] of Object.entries(routes)) {
    if (GET.length) throw new Error(`${path}: GET reads the request, so its answer is no fixed document`)
    const res = GET()
    out[path] = { status: res.status, headers: Object.fromEntries(res.headers), body: await res.text() }
  }
  return out
}

/** HAGA's repair groups and names, and the record of the first import (eno-imports: haga_partner.rs, haga_import_baseline.rs). */
async function hagaPartner() {
  const { HAGA, HAGA_EXTERNAL_PREFIX, SERVICE_GROUPS } = await import('../../../src/lib/haga-partner')
  const { HAGA_IMPORT_TABLES } = await import('../../../src/lib/haga-import-baseline')
  const { address: _address, ...haga } = HAGA
  return { externalPrefix: HAGA_EXTERNAL_PREFIX, haga, serviceGroups: SERVICE_GROUPS, importTables: HAGA_IMPORT_TABLES }
}

/** The one bell that tells a teacher about job messages (eno-teachers: job_dms_invite.rs). */
async function jobDmsInvite() {
  const { INVITE_TITLE, INVITE_BODY } = await import('../../../src/lib/teachers/job-dms/invite')
  return { title: INVITE_TITLE, body: INVITE_BODY }
}

/** The words of the one-time "Zalo for urgent cover" invite (eno-teachers: zalo_invite_copy.rs); `{name}` is " <first name>" or nothing. */
async function zaloInvite() {
  const { ZALO_INVITE_TITLE: title, ZALO_INVITE_CHAT_BODY: chatBody, ZALO_INVITE_BELL_BODY: bellBody, composeCoverZaloInvite } = await import('../../../src/lib/teachers/zalo-invite-copy')
  const message = (first: boolean) => composeCoverZaloInvite({ firstName: 'Zqz', first }).replace('Hi Zqz,', 'Hi{name},')
  return { title, chatBody, bellBody, first: message(true), later: message(false) }
}

/** What an ad's picture is judged by (eno-ads: creative_review.rs). Its hash is part of the key of every stored review. */
function adReview() {
  const written = /\nexport const AD_IMAGE_RULES = (`[^`$]*`)\n/.exec(readFileSync(`${ROOT}/src/lib/ads/creative-review.ts`, 'utf8'))?.[1]
  if (!written) throw new Error('src/lib/ads/creative-review.ts: AD_IMAGE_RULES is not one plain template any more')
  return { imageRules: new Function(`return ${written}`)() as string }
}

/**
 * The ads of a shop's own (eno-ads): what the review asks, why it refuses, and every fixed text of the offer and of its payment request, with the
 * site's address left open. The questions' hash is part of the key of every stored review, so the order of their keys counts too.
 */
async function adOfferWords() {
  const { AD_QUESTIONS, JEV_STATE_VERSION, adReviewKey } = await import('../../../src/lib/ads/review-jev')
  const { REVIEW_REASONS } = await import('../../../src/lib/ads/review-reasons')
  const { db } = await import('../../../src/lib/db') as unknown as { db: Record<string, unknown> }
  // The offer counts the listings, and the feed's filter asks for the desk's shop first: here there are no listings.
  const none = { groupBy: async () => [], findMany: async () => [], findUnique: async () => null, count: async () => 0 }
  const tables = ['listing', 'category', 'listingAd', 'seller']
  for (const t of tables) db[t] = none
  db.seller = { findMany: async () => [{ id: 'desk' }] }
  const { adOffer, adPaymentRequired, SITE_ORIGIN } = await import('../../../src/lib/ads/offer')
  const { audience: _none, ...offer } = await adOffer(null)
  for (const t of tables) delete db[t]
  const asked = (transport: 'http' | 'mcp') => {
    const { resource, extensions } = adPaymentRequired({ network: '', networkLabel: '', payTo: '', facilitatorUrl: '', cdp: null, adPriceAtomic: '1', asset: '', extra: { name: '', version: '' } }, transport)
    return { resource, extensions }
  }
  const words = { stateVersion: JEV_STATE_VERSION, reviewKey: adReviewKey('{GEMINI}'), questions: AD_QUESTIONS, reasons: REVIEW_REASONS, offer, asked: { http: asked('http'), mcp: asked('mcp') } }
  return JSON.parse(JSON.stringify(words).replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}')) as unknown
}

/** What the author of removed content is told (eno-messages: reported_content.rs). */
async function reportedContent() {
  const { REMOVED_NOTICE, REMOVED_BODY } = (await priv(import('../../../src/lib/reported-content'))).__contract as { REMOVED_NOTICE: Record<string, { title: unknown }>; REMOVED_BODY: unknown }
  return { titles: Object.fromEntries(Object.entries(REMOVED_NOTICE).map(([kind, notice]) => [kind, notice.title])), body: REMOVED_BODY }
}

/** What the AI is told before the evidence of a reported case (eno-admin: ai_review.rs). */
function aiReviewPrompt() {
  const source = readFileSync(`${ROOT}/src/app/api/admin/ai-review/route.ts`, 'utf8')
  const written = /const prompt = (`[\s\S]*?)\$\{sections\.join\('\\n\\n'\)\}`\n/.exec(source)?.[1]
  if (!written || written.includes('${')) throw new Error('src/app/api/admin/ai-review/route.ts: the prompt is not one text before the evidence any more')
  return { beforeEvidence: new Function(`return ${written}\``)() as string }
}

/** The concierge's speech guards and the fixed words beside its lexicon (eno-concierge: guards.rs, i18n_index.rs). */
async function conciergeGuards() {
  const { regexSourceText } = await import('../../../src/lib/regex-source')
  // Bun writes some letters of `.source` as escapes; these are compared letter by letter.
  const letters = (r: RegExp) => ({ source: regexSourceText(r.source, r.flags), flags: r.flags })
  const { EDITION_BANNED } = await import('../../../src/lib/concierge/guards')
  const { EN_LINES } = await import('../../../src/lib/concierge/i18n')
  const { GUIDE_FACE } = await import('../../../src/lib/concierge/guide-assets')
  const G = (await priv(import('../../../src/lib/concierge/guards'))).__contract as Record<string, RegExp & RegExp[]>
  const I = (await priv(import('../../../src/lib/concierge/i18n'))).__contract as Record<string, RegExp> & { TRUST_CLAIMS: RegExp[]; T2S: Map<string, string> }
  return {
    face: GUIDE_FACE,
    guards: {
      editionBanned: letters(EDITION_BANNED), enoAddress: letters(G.ENO_ADDRESS), webAddress: letters(G.WEB_ADDRESS), domain: letters(G.DOMAIN),
      spokenDomain: letters(G.SPOKEN_DOMAIN), handle: letters(G.HANDLE), chatId: letters(G.CHAT_ID), notAPhone: G.NOT_A_PHONE.map(letters),
      digitRun: letters(G.DIGIT_RUN), card: letters(G.CARD), visaAsks: G.VISA_ASKS.map(letters), tripAsks: G.TRIP_ASKS.map(letters), payAsks: G.PAY_ASKS.map(letters),
    },
    i18n: {
      enLines: EN_LINES, offerTaken: I.OFFER_TAKEN, t2s: [...I.T2S].map(([a, b]) => a + b), teacherWords: letters(I.TEACHER_WORDS), kana: letters(I.KANA),
      unspokenVisa: letters(I.UNSPOKEN_VISA), trustClaims: I.TRUST_CLAIMS.map(letters), spokenAddress: letters(I.SPOKEN_ADDRESS),
    },
  }
}

/** The words that name the language of a chat line (eno-base: chat_lang_data.rs). */
async function chatLang() {
  const { EN_WORDS, VI_WEIGHT } = await import('../../../src/lib/chat-lang-data')
  const { RHYMES, NEUTRAL, LOAN, VI_TEEN, VI_BIGRAMS, EN_BIGRAMS } = (await priv(import('../../../src/lib/chat-lang'))).__contract as Record<string, Set<string>>
  return { rhymes: [...RHYMES], neutral: [...NEUTRAL], loan: [...LOAN], viTeen: VI_TEEN, viBigrams: [...VI_BIGRAMS], enBigrams: [...EN_BIGRAMS], viWeight: VI_WEIGHT, enWords: EN_WORDS.split(' ') }
}

/** Fixed translations of short chat lines (eno-messages: chat_phrasebook.rs). */
async function chatPhrasebook() {
  const p = await priv(import('../../../src/lib/chat-phrasebook'))
  return { viEn: p.VI_EN_PHRASES, enVi: p.EN_VI_PHRASES, markedOnly: [...p.__contract.MARKED_ONLY as Set<string>] }
}

export async function tables(): Promise<Record<string, unknown>> {
  const { SPEC, SANDBOX_SPEC } = await import('../../../src/app/api/v1/openapi.json/route')
  return {
    'robots-txt.json': await robotsTxt(),
    'regulations-change-log.json': await regulationsChangeLog(),
    'openapi.json': SPEC,
    'openapi-sandbox.json': SANDBOX_SPEC,
    'pricing-md.json': await pricing(),
    'language-names.json': (await import('../../../src/lib/languages')).LANGUAGES,
    'i18n.json': await i18n(),
    'rental-journey.json': { nearbyDistricts: (await import('../../../src/lib/rental-journey')).NEARBY_DISTRICTS },
    'listings-districts.json': (await import('../../../src/components/marketplace/listings-explorer.constants')).DISTRICTS,
    'search-synonyms.json': JSON.parse(readFileSync(`${ROOT}/src/data/search-synonyms.json`, 'utf8')),
    'taxonomy.json': await taxonomy(),
    'guides-edition.json': await guidesEdition(),
    'guides.json': await guides(),
    'teach-guides.json': await teachGuides(),
    'teacher-places.json': await teacherPlaces(),
    'tools-registry.json': (await import('../../../src/lib/tools/registry')).TOOLS,
    'tools-content.json': (await import('../../../src/lib/tools/content.generated')).TOOL_CONTENT,
    'tools-links.json': await toolLinks(),
    'calls-protocol.json': await callsProtocol(),
    'classroom-texts.json': await classroomTexts(),
    'classroom-constants.json': await classroomConstants(),
    'email-sender.json': await emailSender(),
    'marketplace-guides.json': (await import('../../../src/lib/expat-guides')).MARKETPLACE_GUIDES,
    'phone-guides.json': (await import('../../../src/lib/phone-guides')).PHONE_GUIDES,
    'small-lists.json': await smallLists(),
    'brand-icons.json': await brandIcons(),
    'partner-shops.json': await partnerShops(),
    'price-rules.json': await priceRules(),
    'teacher-photo-check.json': await teacherPhotoCheck(),
    // The lines eno's server writes into a chat, longest first.
    'chat-lines.json': (await import('../../../src/lib/chat-lines')).SYSTEM_LINES,
    'chat-lang.json': await chatLang(),
    'chat-phrasebook.json': await chatPhrasebook(),
    'dispute-copy.json': (await import('../../../src/lib/dispute')).DISPUTE_COPY,
    ...await listingRules(),
    'enforcement-notices.json': await enforcementNotices(),
    'severe-abuse-words.json': await severeAbuseWords(),
    'guide-tickets.json': (await import('../../../src/lib/guide-tickets')).GUIDE_TICKETS,
    'itinerary-data.json': await itineraryData(),
    'retired-imports.json': await retiredImports(),
    'seats-and-shelves.json': await seatsAndShelves(),
    'signup-prompt.json': await signupPrompt(),
    'site-identity.json': await siteIdentity(),
    'publish-refusals.json': await publishRefusals(),
    'sandbox.json': await sandbox(),
    'teacher-names.json': await teacherNames(),
    'auth-md.json': await authDocument(),
    'page-pictures.json': await pagePictures(),
    'watermark.json': await watermark(),
    'feed.json': await feed(),
    'geo-places.json': geoPlaces(),
    'gone-listing-ids.json': JSON.parse(readFileSync(`${ROOT}/src/data/gone-listing-ids.json`, 'utf8')),
    'help-topics.json': await helpTopics(),
    'hcmc-old-wards.json': (await import('../../../src/lib/hcmc-old-wards')).HCMC_OLD_WARDS,
    'vertex-search.json': await vertexSearch(),
    'moderation-prompt.json': await moderationPrompt(),
    'ai-review-prompt.json': aiReviewPrompt(),
    'concierge-guards.json': await conciergeGuards(),
    'ad-review.json': adReview(),
    'ad-offer.json': await adOfferWords(),
    'job-dms-invite.json': await jobDmsInvite(),
    'zalo-invite.json': await zaloInvite(),
    'trustpilot-invite.json': (await import('../../../src/lib/trustpilot-invite')).TRUSTPILOT_INVITE,
    'reported-content.json': await reportedContent(),
    'district-words.json': await districtWords(),
    'job-listing.json': await jobListing(),
    'llms-txt.json': await llmsTxt(),
    'mt-job.json': await mtJobRules(),
    'classroom-report.json': await classroomReport(),
    'classroom-tutor.json': await classroomTutor(),
    'classroom-room-check.json': await classroomRoomCheck(),
    'haga-partner.json': await hagaPartner(),
    'ad-banned.json': await adBanned(),
    'admin-macros.json': await adminMacros(),
    'teacher-import-notice.json': await teacherImportNotice(),
    'teacher-import.json': await teacherImport(),
    'teacher-bio.json': await teacherBio(),
    'teacher-bio-notice.json': await teacherBioNotice(),
    'concierge-brief.json': await conciergeBrief(),
    'promo-slides.json': await promoSlides(),
    'app-page.json': await appPage(),
    'fixed-answers.json': await fixedAnswers(),
    // What the nightly translation of the interface reads.
    'ui-strings.json': (await import('../../../src/generated/ui-strings')).UI_STRINGS,
    'model-lineage.json': (await import('../../../src/generated/model-lineage')).MODEL_LINEAGE,
    'school-logos.json': (await import('../../../src/generated/school-logos')).SCHOOL_LOGO_STAMPS,
  }
}

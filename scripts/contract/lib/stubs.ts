// Loads the real route() wrapper without a database or a session: only the caller lookup and the limiter are replaced, and what
// they answer is set per case. Import this before any application module.
import { AsyncLocalStorage } from 'node:async_hooks'
import { readFileSync } from 'node:fs'
import { ROOT } from './env'

// Next's server puts it on globalThis before its own modules load; they throw without it.
;(globalThis as { AsyncLocalStorage?: unknown }).AsyncLocalStorage = AsyncLocalStorage

type Loader = { contents: string; loader: 'ts' }
type Build = {
  onResolve: (o: { filter: RegExp }, f: () => { path: string }) => void
  onLoad: (o: { filter: RegExp }, f: () => Loader) => void
}
const { plugin } = (globalThis as unknown as { Bun: { plugin: (p: { name: string; setup: (b: Build) => void }) => void } }).Bun

/** `query` and `execute` stand in for the two raw calls of `db`; without them a route finds its database away. */
export type StubState = { profileId: string | null; admin: string | null; limited: boolean; resetSec: number; query?: (sql: { values: unknown[] }) => Promise<unknown[]>; execute?: (sql: { values: unknown[] }) => Promise<number> }
export const state: StubState = { profileId: null, admin: null, limited: false, resetSec: 42 }
;(globalThis as { __contractStub?: StubState }).__contractStub = state

const S = '(globalThis as any).__contractStub'
const SOURCES: Record<string, string> = {
  'lib/db.ts': `export const db = { get $queryRaw() { return ${S}.query }, get $executeRaw() { return ${S}.execute } } as any`,
  'lib/admin.ts': `
    export const getAdmin = async () => ${S}.admin
    export const adminEmails = () => []
    export const isAdminEmail = () => false
    export const getCurrentProfileId = async () => ${S}.profileId
    export const getCurrentProfile = async () => (${S}.profileId ? { id: ${S}.profileId } : null)`,
  'lib/ratelimit.ts': `
    export const rateLimit = async (_n: string, _k: string, limit: number) =>
      ({ success: !${S}.limited, remaining: 0, limit, resetSec: ${S}.resetSec, windowSec: 60 })
    export const kv = new Proxy({}, { get: (_t, name) => { throw new Error('the export must not use kv.' + String(name)) } }) as any`,
  'lib/log.ts': 'export const logError = () => {}; export const logWarn = () => {}; export const logInfo = () => {}',
}

/**
 * Constants a module keeps to itself, read by adding one export to it as it loads. A renamed or removed name is a load error,
 * never an empty list.
 */
const PRIVATE: Record<string, string[]> = {
  'proxy.ts': ['APP_ORIGINS', 'MUTATING', 'LOOPBACK', 'APEX_FILE'],
  'lib/ad-banned.ts': ['NON_GOODS_CATEGORIES', 'GIFT_WORD', 'BOOK_NOUN', 'BOOK_FORMAT', 'BOOK_VOLUME', 'TOY', 'STICKER', 'RAW_SACH', 'DISCOUNT_BEFORE', 'TEMPERATURE_BEFORE', 'ABV_TRAILING', 'ABV_LEADING', 'AGE_PATTERNS', 'BARE_RANGE', 'STAGE', 'COMPATIBLE', 'ALCOHOL_CTX', 'SPIRIT_BRANDS', 'SPIRIT_STRONG', 'SPIRIT_WEAK', 'WINE_BEER', 'SPIRIT_FALSE', 'ALC_ACC', 'DRINK_ANY', 'DRINK_LEAD_WORD', 'DRINK_SIGNAL', 'NON_DRINK_HEAD', 'FLAVOUR_BEFORE', 'NON_DRINK_USE', 'WEIGHT', 'RAW_BATH', 'ABSINTHE', 'DRINK_VOLUME', 'ABSINTHE_THING', 'ABSINTHE_THING_RAW', 'ABSINTHE_BESIDE', 'ABSINTHE_COLOUR', 'TOBACCO_BRANDS', 'TOBACCO_PRODUCTS', 'TOBACCO_GENERIC', 'TOBACCO_NEG', 'TOBACCO_ACC', 'VAPE', 'VAPE_NEG', 'FORMULA_BRANDS', 'MILK_OR_BRAND', 'NEEDS_MILK', 'ANY_MILK_WORD', 'INFANT_CTX', 'RAW_INFANT', 'BABY_MERCHANT', 'NOT_INFANT_MILK', 'FORMULA_ACC', 'BOTTLE', 'BOTTLE_BRANDS', 'BOTTLE_ACC', 'TEAT', 'RAW_TI_GIA', 'TI_GIA_FOLDED', 'NIPPLE_WORDS', 'BABY_FEEDING_CTX', 'NIPPLE_CARE', 'EXCHANGE_RATE', 'TEAT_ACC', 'VET_RX', 'VET_OTHER', 'RX', 'PET_CTX'],
  'lib/storefront-host.ts': ['INFRA_SUBDOMAINS'],
  'lib/handle-format.ts': ['RESERVED'],
  'lib/ios-hide-visa-api.ts': ['ALLOWED_METHODS'],
  'lib/client-ip.ts': ['OFF_EDGE_BUCKET'],
  'lib/enforcement.ts': ['NOTICE'],
  'lib/bot-ua.ts': ['BOT_TOKENS'],
  'lib/compliance/publish-block-response.ts': ['COPY'],
  'lib/concierge/guards.ts': ['ENO_ADDRESS', 'WEB_ADDRESS', 'DOMAIN', 'SPOKEN_DOMAIN', 'HANDLE', 'CHAT_ID', 'NOT_A_PHONE', 'DIGIT_RUN', 'CARD', 'VISA_ASKS', 'TRIP_ASKS', 'PAY_ASKS'],
  'lib/concierge/i18n/index.ts': ['OFFER_TAKEN', 'T2S', 'TEACHER_WORDS', 'KANA', 'UNSPOKEN_VISA', 'TRUST_CLAIMS', 'SPOKEN_ADDRESS'],
  'lib/listing-photo-check.ts': ['ASK'],
  'lib/product-feed.ts': ['FEED_EXCLUDE_RULES'],
  'lib/publish-guard.ts': ['BANNED_WORDS'],
  'lib/classroom/backgrounds-upload.ts': ['ASK'],
  'lib/classroom/notices.ts': ['PRACTICE_NOTICE_STILL_COVERED'],
  'lib/i18n/langs.ts': ['INTL_LOCALE', 'UI_ONLY_LISTING_FALLBACK'],
  'lib/i18n/place-names.ts': ['TONE_SWAPS', 'SAFE_SINGLE_EN', 'SAME_PLACE', 'ANY_CASE', 'FOLD_SAFE', 'RUN_TOGETHER_EN', 'NO_EN_TO_VI', 'AMBIGUOUS', 'AMBIGUOUS_UNMARKED', 'LOCATIVES', 'HONORIFICS', 'EN_PLACE_WORDS', 'ONE_READING_VI'],
  'lib/i18n/portable-words.ts': ['AGO', 'SCALE', 'MONTHS'],
  'lib/feed-diversity.ts': ['NEUTRAL_FEED_PARAMS', 'ALL_IS_UNFILTERED'],
  'lib/feed-taxonomy.ts': ['RULES', 'DEFAULT_CATEGORY', 'SUBCATS'],
  'lib/feed-text.ts': ['NAMED', 'MARKED'],
  'lib/vertex-search.ts': ['CONCIERGE_PREAMBLE'],
  'lib/ai-moderation.ts': ['PROHIBITED_CATEGORIES'],
  'lib/reported-content.ts': ['REMOVED_NOTICE', 'REMOVED_BODY'],
  'lib/district-query.ts': ['SURNAMES', 'SURNAME_BARE_OK', 'AMBIGUOUS_NAMES', 'PLACE_WORDS', 'NOT_PLACE_COMPOUNDS'],
  'lib/district-slug.ts': ['FORMER_QUAN'],
  'lib/job-listing.ts': [
    'PLACES', 'JOB_DENY', 'RESIDENCE_PHRASE', 'FOREIGNER_STAY_PHRASE', 'VISA_WORD', 'VISA_HASHTAG', 'THI_THUC_TONED',
    'THI_THUC_UNMARKED', 'SENTENCE_END', 'FEE_NEGATIONS', 'VI_FEE_ANSWER', 'FREE_WORDS', 'AGE_LOOKS_NEGATIONS', 'HARMLESS_NEGATIONS',
    'VI_FILLER', 'VI_FILLER_AUX_RE', 'VI_FILLER_UNMARKED', 'FILLER', 'AUXILIARIES', 'LEAD', 'OPENS_WITH_CONSEQUENCE',
  ],
  'lib/llms-txt.ts': ['marketplaceBody', 'DEVELOPER_SECTION', 'CATEGORY_COPY', 'SUMMARY_ORDER', 'SUMMARY_NOUN', 'LANGUAGE_NAMES_EN', 'EVERY_LANGUAGE_DAY', 'MARKETPLACE_GUIDES_SECTION'],
  'lib/mt-job.ts': [
    'SCRIPT', 'PHONE', 'CONTACT', 'VISA_FAMILIES', 'FOREIGN_CURRENCIES', 'UNIT_WORDS', 'UNIT_SIGNS', 'UNIT_WORD', 'AMOUNT', 'JOURNEY',
    'HANH_TRINH', 'CARD', 'DIGIT_ZEROS', 'LINE_THEN_ADDRESS', 'SCRIPT_SEAM', 'MESSENGER_THEN_ADDRESS', 'LISTING_WORDS', 'EN_GLUE',
    'EN_ONLY', 'VI_LISTING_WORDS', 'VI_UNMARKED', 'TITLE_WORDS',
  ],
  'lib/vi-restore.ts': ['PHRASES', 'WORDS', 'TAIL'],
  'lib/chat-lang.ts': ['RHYMES', 'NEUTRAL', 'LOAN', 'VI_TEEN', 'VI_BIGRAMS', 'EN_BIGRAMS'],
  'lib/chat-phrasebook.ts': ['MARKED_ONLY'],
  'app/app/route.ts': ['COPY'],
  'lib/geo-suggest.ts': ['VN'],
  'app/api/geo/route.ts': ['CACHE'],
  'app/api/geo/boundary/route.ts': ['MISS_TTL_DAYS'],
  'app/api/geo/ward-areas/route.ts': ['MAX_PAIRS'],
  'lib/ward-areas.ts': ['areaMemo'],
  'app/api/geocode/search/route.ts': ['VN', 'CACHE_MS', 'CACHE_MAX'],
  'app/api/geocode/suggest/route.ts': ['TIMEOUT_MS', 'DOWN_MS', 'CACHE_MS', 'CACHE_MAX'],
  'app/api/reverse-geocode/route.ts': ['DISTRICT_KEYS', 'GEOCODE_CACHE_TTL_MS', 'GEOCODE_CACHE_MAX'],
}
export type WithPrivate = { __contract: Record<string, unknown> }

plugin({
  name: 'contract-stubs',
  setup(build) {
    build.onResolve({ filter: /^server-only$/ }, () => ({ path: `${ROOT}/src/test/empty-module.ts` }))
    for (const [file, contents] of Object.entries(SOURCES)) {
      const filter = new RegExp(`/src/${file.replace(/[.]/g, '\\.')}$`)
      build.onLoad({ filter }, () => ({ contents, loader: 'ts' }))
    }
    // next.config builds patterns from a folder listing, whose order is the file system's: sorted, the JSON is the same everywhere.
    build.onLoad({ filter: /\/src\/lib\/root-segments\.ts$/ }, () => {
      const source = readFileSync(`${ROOT}/src/lib/root-segments.ts`, 'utf8')
      const sorted = source.replaceAll('readdirSync(base, { withFileTypes: true })', '$&.sort((a, b) => (a.name < b.name ? -1 : 1))')
      if (sorted.split('.sort((a, b) =>').length - 1 !== source.split('readdirSync(').length - 1) throw new Error('src/lib/root-segments.ts reads a folder in a way this export does not sort')
      return { contents: sorted, loader: 'ts' }
    })
    for (const [file, names] of Object.entries(PRIVATE)) {
      const path = `${ROOT}/src/${file}`
      build.onLoad({ filter: new RegExp(`/src/${file.replace(/[.]/g, '\\.')}$`) }, () => ({
        contents: `${readFileSync(path, 'utf8')}\nexport const __contract = { ${names.join(', ')} }\n`,
        loader: 'ts',
      }))
    }
  },
})

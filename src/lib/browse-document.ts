import 'server-only'
import { answerFeed } from '@/app/api/listings/feed-answer'
import { appReviewGate, isNativeAppUserAgent } from '@/lib/app-review-gates'
import { isSeededFeed, readExplorerUrl, type ExplorerUrlState } from '@/lib/explorer-url'
import { FIRST_PAGE_SIZE, feedFilterParams, feedPageParams } from '@/lib/feed-request'
import { logError } from '@/lib/log'
import { languageOfSegment, type RenderLang } from '@/lib/lang-pinned'
import { migrateLegacyCategoryParams } from '@/lib/taxonomy'
import { provinceByCode } from '@/lib/vn-areas'
import type { SerializedListingCard } from '@/lib/types'

/** What the explorer starts from on a page rendered for its own filters (listings-explorer.tsx `serverFeed`). */
export type ServerFeed = {
  /** The query this page was rendered for, without the `?`. */
  search: string
  /** The server's guess at the screen (src/hooks/phone-hint.tsx). */
  phone: boolean
  /** `/api/listings`' own body for page one. */
  payload: { listings: SerializedListingCard[]; total: number; [field: string]: unknown }
}

/**
 * Longer than this and the page goes out as it always has, placeholders first, and asks for itself: a slow read must not become a
 * blank screen. (The read is not cancelled; its counts are memoized, so the page's own request a moment later finds them warm.)
 */
const DEADLINE_MS = 1_500
/** Reads at once in this process, past-deadline ones included. Above it a link gets its page as always and asks for itself. */
const MAX_READS = 12
let reading = 0

/** A phone, as far as a request can say: the client hint where the browser sends one, else the word every phone browser carries. */
export const isPhoneRequest = (h: Headers): boolean => {
  const hint = h.get('sec-ch-ua-mobile')
  return hint ? hint === '?1' : /\bMobi/.test(h.get('user-agent') ?? '')
}

/** The explorer's own request for page one of these filters (feed-request.ts), or null when the query names a province nobody knows. */
export function serverFeedParams(lang: string, s: ExplorerUrlState): URLSearchParams | null {
  const province = s.province ? provinceByCode(s.province) : null
  if (s.province && !province) return null
  return feedPageParams(feedFilterParams({
    category: s.category, subcategory: s.subcategory, homesOnly: s.homesOnly, brand: s.brand, line: s.line, model: s.model, lang,
    district: s.district, province: province?.nameEn ?? null, ward: null, nearby: null, condition: s.condition, goodPrice: s.goodPrice,
    listingType: s.listingType, query: s.query, looseMatch: s.looseMatch, sort: s.sort, verifiedOnly: true, priceRange: s.priceRange,
    customFilters: s.customFilters,
  }), { page: 1, size: FIRST_PAGE_SIZE, lang, spell: s.query.trim() !== '' })
}

/**
 * Page one of the feed `search` names, read exactly as the explorer would ask for it (feed-request.ts). Null — and the page then
 * renders as it always has — when the query names no filter after all, when the read fails, or when it takes too long.
 * ⛔ NOTHING OF THE READER'S GOES IN: no session, no blocked shops (a stylesheet hides those, hidden-sellers.ts), no location.
 */
export async function serverFeed(segment: string, search: string, headers: Headers): Promise<ServerFeed | null> {
  const s = readExplorerUrl(search)
  if (isSeededFeed(s)) return null
  // `/zh-hans` is the language `zh-Hans`: saved titles are keyed by the language, not by its folder.
  const asked = serverFeedParams(languageOfSegment(segment as RenderLang), s)
  if (!asked || reading >= MAX_READS) return null
  const params = migrateLegacyCategoryParams(asked)
  // The route's own rule for the apps' search words (Guideline 5.1.2(i), route.ts GET).
  const noAi = appReviewGate('app-ai-notice') && isNativeAppUserAgent(headers.get('user-agent'))
  reading++
  const answer = answerFeed(params, { noAi }).catch((e: unknown) => { logError(e, { op: 'browse.serverFeed' }); return null }).finally(() => { reading-- })
  const got = await Promise.race([answer, new Promise<null>((r) => setTimeout(() => r(null), DEADLINE_MS))])
  if (!got) return null
  // As the API sends it: the explorer reads dates as strings.
  return { search, phone: isPhoneRequest(headers), payload: JSON.parse(JSON.stringify(got.body)) as ServerFeed['payload'] }
}

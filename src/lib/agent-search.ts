/**
 * eno.vn's own free answer to Cloudflare "Search for Agents" (GET /.well-known/search?q=…).
 *
 * Owner 2026-11-27: "make it available for whole site but after free quota ends offer free mcp connection or any
 * alternative free we have for ais to continue" + "no alert make it automatic switch". Cloudflare serves
 * /.well-known/search itself, ahead of our Worker; when the month's free AI Search allowance is nearly used, the
 * guard Worker (infra/cloudflare/eno-agent-search-guard.js) turns on a redirect rule that sends that path here, and turns
 * it off when the month resets. Same contract as Cloudflare's: a GET with `q`, Markdown passages with their source URLs,
 * never a generated answer.
 *
 * ⛔ NOTHING NEW BEHIND IT: listings are the public MCP search server's own `search_listings` (as /ask uses it), guides
 * are the live registry's titles and descriptions. The footer names the free ways an agent can keep going: the MCP search
 * server, NLWeb /ask and the docs.
 */
import { GUIDES, guideBlurb, guideLabel, guidePath, isGuideListed, isGuideLive, type GuideEntry } from '@/lib/guides/registry'
import { formatMoneyFull } from '@/lib/vnd'
import { logError } from '@/lib/log'
import { splitExclusions } from '@/lib/search-match'
import { inferDistrictFromQuery } from '@/lib/district-query'
import { splitConditionWords } from '@/lib/search-synonyms'
import { extraQualifier, modelContext, MODEL_QUALIFIERS, SPEC_WORD } from '@/lib/text-relevance'

export const AGENT_QUERY_MAX = 200
export const AGENT_GUIDES_MAX = 3

export type AgentListing = {
  title?: unknown; url?: unknown; price?: unknown; price_unit?: unknown; location?: unknown; city?: unknown
  category?: unknown; subcategory?: unknown; listing_type?: unknown; sponsored?: unknown; posted_at?: unknown
}

/** The query from `q` (GET) or a body: text/plain, or JSON {"q": "…"} / {"query": "…"}. null = none or unusable. */
export function readQuery(q: string | null, body?: { type: string; text: string }): string | null {
  let s = q
  if ((s === null || s.trim() === '') && body && body.text) {
    if (body.type.includes('application/json')) {
      try {
        const j = JSON.parse(body.text) as Record<string, unknown>
        const v = j.q ?? j.query
        s = typeof v === 'string' ? v : null
      } catch {
        s = null
      }
    } else s = body.text
  }
  if (typeof s !== 'string') return null
  const t = s.replace(/\s+/g, ' ').trim()
  return t ? t.slice(0, AGENT_QUERY_MAX) : null
}

/** Vietnamese diacritics off, lower case, so "Bình Thạnh" matches "binh thanh". */
export const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase()

const STOP = new Set(['the', 'a', 'an', 'in', 'of', 'for', 'to', 'and', 'or', 'is', 'how', 'what', 'where', 'can', 'i', 'my', 'on', 'with', 'at', 'vn', 'vietnam', 'viet', 'nam'])

/** Live guides whose title or description share the query's words, best first. */
export function matchGuides(q: string, entries: readonly GuideEntry[] = GUIDES, now: Date = new Date(), max = AGENT_GUIDES_MAX) {
  const words = fold(q).split(/[^a-z0-9]+/).filter((w) => w.length > 1 && !STOP.has(w))
  if (!words.length) return []
  return entries
    .filter((e) => isGuideLive(e, now) && isGuideListed(e))
    .map((e) => {
      const title = fold(guideLabel(e)), blurb = fold(guideBlurb(e))
      const score = words.reduce((n, w) => n + (title.includes(w) ? 2 : 0) + (blurb.includes(w) ? 1 : 0), 0)
      return { e, score }
    })
    .filter((x) => x.score >= Math.min(2, words.length))
    .sort((a, b) => b.score - a.score)
    .slice(0, max)
    .map(({ e }) => ({ title: guideLabel(e), url: `https://eno.vn${guidePath(e)}`, blurb: guideBlurb(e), lang: e.lang }))
}

/** A listing field as ONE line: a seller's newline must not add a heading or a fake `- Source:` line (commit gate, opus). */
const str = (v: unknown) => (typeof v === 'string' ? v : typeof v === 'number' ? String(v) : '').replace(/[\r\n\u2028\u2029]+/g, ' ').replace(/\s+/g, ' ').trim().replace(/^#+\s*/, '')

/** One listing as a passage: title as heading, then price, place, kind and its page. */
export function listingPassage(l: AgentListing): string {
  const price = typeof l.price === 'number' && l.price > 0 ? `${formatMoneyFull(l.price, '₫', 'en')}${str(l.price_unit).replace(/^VND/, '') || ''}` : 'Price on request'
  const place = [str(l.location), str(l.city)].filter((x, i, a) => x && a.indexOf(x) === i).join(', ')
  const kind = [str(l.category), str(l.subcategory), str(l.listing_type)].filter(Boolean).join(' / ')
  const lines = [`## ${str(l.title) || 'Listing'}${l.sponsored === true ? ' (ad)' : ''}`, '', `- Price: ${price}`]
  if (place) lines.push(`- Where: ${place}`)
  if (kind) lines.push(`- Kind: ${kind}`)
  if (str(l.posted_at)) lines.push(`- Posted: ${str(l.posted_at).slice(0, 10)}`)
  lines.push(`- Source: ${str(l.url)}`)
  return lines.join('\n')
}

/** The free ways an agent can keep going — every agent answer ends with them (the search's own paging line above them). */
export const FREE_WAYS = [
  'More free ways for AI agents to keep going, no key or sign-in needed:',
  '- Search: https://eno.vn/api/agent-search?q=… (Markdown; `page` for more; a leading `-word` leaves out the listings that have it)',
  '- MCP server (search, listing details, categories): https://eno.vn/api/mcp/search',
  '- NLWeb: GET https://eno.vn/ask?q=… or POST https://eno.vn/ask with {"query": {"text": "…"}}',
  '- Docs: https://eno.vn/developers/mcp and https://eno.vn/llms.txt',
].join('\n')

export const FOOTER = [
  '---',
  'This answer comes from eno.vn\'s own free search. Add `&page=2` for the next page (or `offset`, and `limit` up to 20); a word typed with a leading dash (`-max`) leaves out the listings that have it. "for rent", a price ("under 6 million", "dưới 6 triệu") and "cheap" are read as filters; or pass them yourself as `type`, `category`, `subcategory`, `price_min`, `price_max`, `sort` (the MCP search\'s fields), and `raw=1` searches the words as typed.',
  FREE_WAYS,
].join('\n')

/**
 * PAGING (Netlify AXIS, 2026-12-10: "62 live listings match; the first 8:" and no way to the other 54). `page` (from 1)
 * or `offset`, and `limit` (AGENT_LIMIT_DEFAULT, at most AGENT_LIMIT_MAX — the MCP search tool's own page, which also
 * refuses an offset past its 200 with a sentence the answer shows). `byPage` keeps the More link in the caller's form.
 */
export const AGENT_LIMIT_DEFAULT = 10
export const AGENT_LIMIT_MAX = 20
export type AgentPaging = { offset: number; limit: number; byPage: boolean }

export function readPaging(sp: URLSearchParams): AgentPaging {
  const int = (k: string) => {
    const v = sp.get(k)?.trim()
    if (!v) return null
    const n = Math.trunc(Number(v))
    return Number.isFinite(n) ? n : null
  }
  const limit = Math.max(1, Math.min(int('limit') ?? AGENT_LIMIT_DEFAULT, AGENT_LIMIT_MAX))
  const offset = int('offset')
  if (offset !== null) return { offset: Math.max(0, offset), limit, byPage: false }
  // A page past any real one is capped well beyond the tool's own limit, which then answers with its sentence.
  const page = Math.min(Math.max(1, int('page') ?? 1), 1000)
  return { offset: (page - 1) * limit, limit, byPage: true }
}

/**
 * A ready-to-fetch URL for `q` from `offset`, in the caller's paging form; spaces as %20, never `+`.
 * `state`: the search's fields as STATE (agent-search-intent.ts) — each one as its own parameter, and `raw=1` when there is
 * none, so the page it opens searches exactly those words and fields and reads nothing out of them again. Without `state`
 * the words are read, as typed: for the same `q` that is the same reading.
 */
export function agentSearchUrl(origin: string, q: string, offset: number, paging: AgentPaging, state?: Record<string, string | number>): string {
  const p = new URLSearchParams({ q })
  if (state) {
    for (const [k, v] of Object.entries(state)) p.set(k, String(v))
    if (!Object.keys(state).length) p.set('raw', '1')
  }
  if (paging.byPage && offset % paging.limit === 0) {
    if (offset > 0) p.set('page', String(offset / paging.limit + 1))
  } else p.set('offset', String(offset))
  if (paging.limit !== AGENT_LIMIT_DEFAULT) p.set('limit', String(paging.limit))
  return `${origin}/api/agent-search?${p.toString().replace(/\+/g, '%20')}`
}

/** One page of the listing search, as the route reads search_listings' answer. */
export type AgentPage = { total: number; listings: AgentListing[]; next_offset: number | null; capped: boolean }
/** The best partial matches, for a query that found little or no listing naming its model (searchWithFallback). */
export type CloseMatches = { q: string; listings: AgentListing[]; more: string | null }

/**
 * The words the listing search reads out of `q`, as feed-query.ts takes it apart: the `-word` exclusions, a district
 * phrase, the condition words ("used", "cũ" — never text), and the rest.
 */
export function queryParts(q: string): { text: string; district: string; excluded: string[] } {
  const { rest, excluded } = splitExclusions(q)
  const district = inferDistrictFromQuery(rest)
  return { text: splitConditionWords(district ? district.rest : rest).rest.trim(), district: district?.phrase ?? '', excluded }
}

const isQualifierWord = (k: string) => k === 'promax' || MODEL_QUALIFIERS.includes(k)
const isModelWord = (k: string) => isQualifierWord(k) || (/\d/.test(k) && !SPEC_WORD.test(k))
/** The search reads the first six words of 2+ characters (search-match.ts searchUnits). */
const READ_WORDS = 6

/**
 * OVER-SPECIFIC QUERIES DEGRADE TO THEIR BEST PARTIAL MATCHES (Netlify AXIS, 2026-12-10: "iPhone 15 Pro 256GB Used
 * natural titanium" found only Pro Max listings, the one model with "Natural Titanium" in its titles). The search ANDs
 * every word, so these are the same query with words left out, one more each time, at most `max`:
 *   · NEVER the model: a word with a digit that is not a size ("15", "s24"), a qualifier (Pro, Max…), and the word
 *     right before either ("iPhone" 15, "Galaxy" S24, "iPad" Pro);
 *   · first the other words from the END (colours, materials, extras — "natural titanium"), then the sizes ("256GB");
 *   · the district and the exclusions always stay; condition words never filtered anything, so they are not repeated,
 *     and a one-character word (which the search does not read) is kept where it was, never counted as a step.
 * At least one read word is always left; past the sixth read word the search never looked, so those are not repeated.
 */
export function relaxedQueries(q: string, max = 3): string[] {
  const { text, district, excluded } = queryParts(q)
  const key = (w: string) => fold(w).replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '')
  const words: string[] = []
  let read = 0
  for (const w of text.split(/\s+/).filter(Boolean)) {
    if (key(w).length >= 2 && ++read > READ_WORDS) break
    words.push(w)
  }
  const keys = words.map(key)
  const keep = new Set<number>()
  keys.forEach((k, i) => {
    if (k.length < 2) keep.add(i)
    if (!isModelWord(k)) return
    keep.add(i)
    if (i > 0 && !isModelWord(keys[i - 1])) keep.add(i - 1)
  })
  const fromEnd = keys.map((_, i) => keys.length - 1 - i).filter((i) => !keep.has(i))
  const order = [...fromEnd.filter((i) => !SPEC_WORD.test(keys[i])), ...fromEnd.filter((i) => SPEC_WORD.test(keys[i]))]
  const suffix = [district, ...excluded.map((t) => `-${t}`)].filter(Boolean)
  const dropped = new Set<number>()
  const out: string[] = []
  for (const i of order) {
    if (out.length >= max || keys.filter((k, j) => k.length >= 2 && !dropped.has(j)).length <= 1) break
    dropped.add(i)
    out.push([...words.filter((_, j) => !dropped.has(j)), ...suffix].join(' '))
  }
  return out
}

/**
 * The asked-for page, and — on the first page only, when it is thin — the best partial matches (relaxedQueries): when
 * fewer listings match than one page holds, or the query names a model and not one listing on the page is that model
 * (text-relevance.ts extraQualifier: all "Pro Max" for "iPhone 15 Pro"). The first relaxed query that finds a listing
 * naming the model is used; failing that, the first that finds anything new. At most three more searches.
 */
export async function searchWithFallback(
  q: string,
  paging: AgentPaging,
  search: (q: string, offset: number) => Promise<AgentPage>,
  moreUrl: (q: string, offset: number) => string,
): Promise<{ page: AgentPage; close: CloseMatches | null }> {
  const page = await search(q, paging.offset)
  if (paging.offset > 0) return { page, close: null }
  const ctx = modelContext(queryParts(q).text)
  const exact = (l: AgentListing) => !extraQualifier(str(l.title), ctx)
  if (page.total >= paging.limit && (!ctx.anchors.size || page.listings.some(exact))) return { page, close: null }
  const seen = new Set(page.listings.map((l) => str(l.url)))
  let fallback: CloseMatches | null = null
  for (const rq of relaxedQueries(q)) {
    // Fail-soft: the page the caller asked for is already in hand, and close matches are only extra.
    const r = await search(rq, 0).catch((e: unknown) => {
      logError(e, { op: 'agent-search.close-matches' })
      return null
    })
    if (!r) break
    const fresh = r.listings.filter((l) => !seen.has(str(l.url)))
    if (!fresh.length) continue
    const close: CloseMatches = { q: rq, listings: fresh, more: r.next_offset !== null ? moreUrl(rq, r.next_offset) : null }
    if (!ctx.anchors.size || fresh.some(exact)) return { page, close }
    fallback ??= close
  }
  return { page, close: fallback }
}

export type RenderOpts = {
  /** Where this page starts (0 = the first page). */
  offset?: number
  /** The next page's URL, or null on the last page. */
  more?: string | null
  /** More listings match than the search pages through. */
  capped?: boolean
  close?: CloseMatches | null
  /** A sentence that replaces the listings, e.g. the search's own refusal of an offset past its pages. */
  notice?: string | null
  /** The filters read out of the words (agent-search-intent.ts), said under the heading so an agent sees what it got. */
  read?: string[]
  /** The words still searched as text once those were read. */
  words?: string
  /** The same query searched as plain words (`raw=1`), offered beside the reading. */
  raw?: string
}

/** The whole Markdown answer. */
export function renderAnswer(q: string, listings: AgentListing[], total: number, guides: ReturnType<typeof matchGuides>, opts: RenderOpts = {}): string {
  const out = [`# eno.vn search: ${q}`, '']
  if (opts.read?.length) {
    const words = str(opts.words)
    out.push(`Read as: ${opts.read.join(' · ')}${words ? `; words searched: "${words}"` : ''}.${opts.raw ? ` As plain words instead: ${opts.raw}` : ''}`, '')
  }
  const offset = opts.offset ?? 0
  const close = opts.close?.listings.length ? opts.close : null
  if (opts.notice) out.push(opts.notice, '')
  else if (!listings.length && offset > 0 && total > 0) out.push(`No more listings: all ${total} matching listings are on the earlier pages.`, '')
  else if (!listings.length && !guides.length && !close) out.push('No live listings or guides on eno.vn match that.', '')
  if (listings.length) {
    const range = offset === 0 ? `the first ${listings.length}` : `${offset + 1}–${offset + listings.length}`
    out.push(`${total} live listing${total === 1 ? '' : 's'} match; ${range}:`, '', ...listings.map((l) => listingPassage(l) + '\n'))
    if (opts.more) out.push(`More: ${opts.more}`, '')
    else if (opts.capped) out.push('More listings match than this search pages through: add words, a district or a price to narrow it.', '')
  }
  if (close) {
    out.push('# Close matches', '', `${listings.length ? 'Few listings match every word' : 'No live listing matches every word'}; these match "${str(close.q)}", with some words left out:`, '', ...close.listings.map((l) => listingPassage(l) + '\n'))
    if (close.more) out.push(`More close matches: ${close.more}`, '')
  }
  if (guides.length) out.push('# Guides', '', ...guides.map((g) => `## ${g.title}\n\n${g.blurb}\n\n- Source: ${g.url}\n`))
  out.push(FOOTER, '')
  return out.join('\n')
}

/** The body as text, read as a stream and abandoned once it passes `max` BYTES, with or without a Content-Length (a chunked
 * body has none) — the same guard as /ask (commit gate, opus). null = too large. */
export async function readCapped(req: Request, max: number): Promise<string | null> {
  if (!req.body) return ''
  const reader = req.body.getReader()
  const chunks: Uint8Array[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.byteLength
    if (size > max) {
      void reader.cancel().catch((e) => logError(e, { op: 'agent-search.cancel' }))
      return null
    }
    chunks.push(value)
  }
  const all = new Uint8Array(size)
  let at = 0
  for (const c of chunks) { all.set(c, at); at += c.byteLength }
  return new TextDecoder().decode(all)
}

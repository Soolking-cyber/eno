import { NextResponse } from 'next/server'
import { z } from 'zod'
import { ApiError, route } from '@/lib/api/handler'
import { clientIp } from '@/lib/client-ip'
import { converse, HREF_MAX, QUESTIONS } from '@/lib/concierge/converse'
import { pageStateFor, viewCounts } from '@/lib/concierge/page-state'
import { SENTENCE_MAX, understandSearch, type SearchView } from '@/lib/concierge/understand'
import { primeUiDict } from '@/lib/i18n/ui-dict.server'
import { liveFolderOf } from '@/lib/lang-pinned'
import { rateKeyForIp } from '@/lib/ip-key'
import { logWarn } from '@/lib/log'
import { rateLimit } from '@/lib/ratelimit'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const question = z.enum(QUESTIONS)
const body = z.object({
  text: z.string().trim().min(1).max(SENTENCE_MAX).optional(),
  /** A quick answer, as it was given out. */
  pick: z.string().min(1).max(80).optional(),
  /** What the last answer gave; `{}` begins a conversation. */
  talk: z.object({ href: z.string().max(HREF_MAX).optional(), asked: z.array(question).max(QUESTIONS.length).optional(), asking: question.nullish() }).optional(),
  lang: z.string().max(12).optional(),
}).refine((b) => (b.talk ? (b.text === undefined) !== (b.pick === undefined) : b.text !== undefined && b.pick === undefined))
/** The names are a help, never a wait. */
const NAMES_WAIT_MS = 400

/** The site's own words in a language that is neither English nor Vietnamese (the rules know those two by hand). */
async function namesIn(lang: string): Promise<Readonly<Record<string, string>> | undefined> {
  const folder = liveFolderOf(lang)
  if (!folder) return undefined
  return Promise.race([primeUiDict(folder).catch(() => undefined), new Promise<undefined>((r) => { setTimeout(() => r(undefined), NAMES_WAIT_MS) })])
}

/**
 * POST /api/search/understand { text, lang? } — what a signed-out visitor told the mascot, as the results page to open
 * (understand.ts: plain rules, no AI). For the website's mascot and the phone apps' alike.
 * 200 { href, said: [{en, vi}], total: number | null, wider: {href, said, total} | null } · `href` null: nothing to search for in it.
 * `total` is the results page's own count (page-state.ts); null: not counted in time. `wider`: only when total is 0, the nearest
 * search that has something.
 * With `talk`: one step of the conversation (converse.ts, which says what comes back); `pick` is then a quick answer instead of `text`.
 * ⛔ POST, though it only reads: a sentence somebody SAID belongs in no address and so in no access log. It is not kept, nor logged here.
 */
export const POST = route({ auth: 'public', body, maxBodyBytes: 4_096 }, async ({ body, req }) => {
  // By network (an IPv6 /64), not by route()'s whole address: one line has 2^64 of those, and each question counts in the database.
  if (!(await rateLimit('search-understand', rateKeyForIp(clientIp(req)), 20, '1 m')).success) throw new ApiError('rate_limited', 429)
  const lang = body.lang ?? 'en'
  const answer = (o: object) => NextResponse.json(o, { headers: { 'cache-control': 'private, no-store' } })
  const names = await namesIn(lang)
  const count = async (v: Pick<SearchView, 'href'>) => (await pageStateFor(v.href, { lang, cards: 1, guest: true }).catch(() => { logWarn('[understand] not counted'); return null }))?.total ?? null
  if (body.talk) {
    const step = await converse(body.talk, body.pick !== undefined ? { pick: body.pick } : { text: body.text! }, {
      lang, names, look: { total: (href) => count({ href }), counts: (href, prices) => viewCounts(href, lang, prices) },
    })
    return answer('said' in step ? { href: step.href, said: step.said, total: step.total, talk: step.talk, ask: step.ask } : step)
  }
  const found = understandSearch(body.text!, { lang, names })
  if (!found) return answer({ href: null })
  const total = await count(found)
  let wider: (SearchView & { total: number }) | null = null
  if (total === 0) {
    const counted = await Promise.all(found.wider.map(async (v) => ({ ...v, total: await count(v) })))
    wider = counted.find((v): v is SearchView & { total: number } => (v.total ?? 0) > 0) ?? null
  }
  return answer({ href: found.href, said: found.said, total, wider })
})

import { NextResponse } from 'next/server'
import { z } from 'zod'
import { ApiError, route } from '@/lib/api/handler'
import { sttSettingsFor } from '@/lib/classroom/soniox'
import { spokenLanguage } from '@/lib/concierge/i18n'
import { guestEars } from '@/lib/concierge/own-ears'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { rateKeyForIp } from '@/lib/ip-key'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const body = z.object({ lang: z.string().max(12).optional() })

/** A conversation is about six answers, each at least the time of a question and its answer apart: more than this a minute is no conversation. */
const PER_ADDRESS_A_MINUTE = 8
/** One address a day: ten conversations, so a household or a café behind one address still gets through; a script gets twelve minutes of hearing. */
const PER_ADDRESS_A_DAY = 60
/** An IPv6 owner of a /48 has 65,536 of those networks: together they get this much. */
const PER_WIDE_NETWORK_A_DAY = 180
/** Everyone a day: 3,000 answers of 12 s are ten hours of one reader, with the other always a member's. */
const EVERYONE_A_DAY = 3_000

/**
 * POST /api/concierge/guest-ears { lang? } — a one-use key for ONE spoken answer (each answer of a conversation asks for its own) of a visitor without an account: the mascot's
 * "Say it" (mascot-search.tsx), on the website and in the phone apps. 200 the listening grant live-stt.ts reads, on eno's OWN ears;
 * 503 `speech_unavailable`: not now (busy, off, the day's cap) → the person types. 429: this address asked too often.
 * ⛔ PUBLIC, SO IT GIVES AS LITTLE AS IT CAN: the key opens once, within 10 s, and is heard 12 s at most; only while the ears have a
 * place beside the one kept for members; never Soniox (a member may be sent there while a guest holds a place). Every limit is strict (no limiter, no key). It reads
 * no account, stores nothing and logs no word. Another website's page is refused by the proxy's rule for every write (proxy.ts).
 */
export const POST = route({ auth: 'public', body, maxBodyBytes: 1_024 }, async ({ body, req }) => {
  // By network (an IPv6 /64), not by route()'s whole address: one line has 2^64 of those.
  const who = rateKeyForIp(clientIp(req))
  if (!(await rateLimit('guest-ears', who, PER_ADDRESS_A_MINUTE, '1 m', { strict: true })).success || !(await rateLimit('guest-ears-day', who, PER_ADDRESS_A_DAY, '1 d', { strict: true })).success
    || (who.startsWith('v6:') && !(await rateLimit('guest-ears-wide', who.split(':').slice(0, 4).join(':'), PER_WIDE_NETWORK_A_DAY, '1 d', { strict: true })).success)) throw new ApiError('rate_limited', 429)
  const ears = await guestEars()
  if (!ears) throw new ApiError('speech_unavailable', 503)
  // Last, so a refused address or busy ears never use up everyone's day.
  if (!(await rateLimit('guest-ears-all', 'all', EVERYONE_A_DAY, '1 d', { strict: true })).success) throw new ApiError('speech_unavailable', 503)
  return NextResponse.json({ ...ears, model: 'own', settings: sttSettingsFor('adult'), languageHints: [...new Set([spokenLanguage(body.lang), 'en', 'vi'])] }, { headers: { 'cache-control': 'private, no-store' } })
})

import 'server-only'
import { logError, logInfo } from '@/lib/log'

/**
 * JEV'S ONE QUESTION ABOUT A JOB POST (owner, 2026-12-22: "stop laya and use jev conservatively only for whats important"): is the
 * author really offering teaching work? Asked only about a Facebook or forwarded post the rules have already made READY — one about
 * to go to teachers — and a clear "no" HOLDS it (run.ts). Everything else stays with the rules (extract.ts, facts.ts).
 *
 * MEASURED 2026-12-22 on jev-1.14.0, 630 labelled posts (~/eno-jobmatch-2026-10/eval) and 137 live Facebook posts of the last 30 days, on
 * offerText's own output (605 of 630 read right):
 * below 0.25 it holds 1 of the 240 good ready posts, the one wrong ready post (a language exchange, 0.02) and two live ones: a teacher looking for work (0.21) and a student abroad
 * wanting an online tutor (0.23). Asked and rejected: "unfair to a group" (flags "native speakers" adverts: 51 good posts at
 * 0.5) and "a scam" (found nothing). ~6 calls a day, ~250 tokens each.
 * ⛔ The model is PINNED and the wording is the measured one: a new model or a reworded question needs a new measurement.
 * ⛔ FAILS OPEN: no key, slow, or any error → null, and the rules decide alone, as they did before it.
 * ⛔ Every digit, e-mail address and link is taken out first (offerText), and nothing about a teacher is ever sent (/privacy).
 */
export const OFFER_MODEL = 'jev-1.14.0'
export const OFFER_MIN = 0.25
const OFFER_CHARS = 1200
const OFFER_DEADLINE_MS = 2_500
const QUESTION = {
  type: 'noul',
  instructions: 'The author of this post offers paid work teaching or tutoring in Vietnam or online (a job, a private pupil, or a class that needs a cover teacher), and wants teachers to apply.',
} as const

/**
 * The words of a post without its contact details: every word with an "@" or a dot inside it that could be an address or a link
 * goes, and EVERY digit becomes "#" — "450.000 VND/hour" still reads as pay, and no phone number written in digits can pass. A name, or "jane (at) school", still can: /privacy says so.
 * ⛔ Never a phone-number pattern instead: each one tried let some numbers through and ate salaries. Pure.
 */
export function offerText(post: string): string {
  return post
    .replace(/\S*(?:@|:\/\/)\S*/g, '[link]')
    .replace(/\S*[\p{L}\p{N}-]\.\p{L}{2,}\S*/gu, '[link]')
    .replace(/\p{Nd}/gu, '#')
    .replace(/\s+/g, ' ').trim().slice(0, OFFER_CHARS).toWellFormed() // an emoji cut in half is a 400
}

/** The probability that the post offers teaching work, or null when it was not checked. */
export async function offerProbability(post: string): Promise<number | null> {
  const key = process.env.TYPESAFE_API_KEY?.trim()
  if (!key) return null
  try {
    const res = await fetch('https://api.typesafe.ai/v1/systemone', {
      method: 'POST',
      signal: AbortSignal.timeout(OFFER_DEADLINE_MS),
      redirect: 'error', // the words go to this host and no other
      headers: { Authorization: `Bearer ${key}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ model: OFFER_MODEL, state: `Post in a teaching-jobs group: ${offerText(post)}`, questions: { offer: QUESTION } }),
    })
    if (!res.ok) { logInfo('job_offer_check_http', { status: res.status }); return null }
    const p = ((await res.json()) as { answers?: { offer?: { noul?: unknown } } }).answers?.offer?.noul
    return typeof p === 'number' && p >= 0 && p <= 1 ? p : null
  } catch (e) {
    if ((e as { name?: string })?.name === 'TimeoutError') logInfo('job_offer_check_timeout', { ms: OFFER_DEADLINE_MS })
    else logError(e, { op: 'job_offer_check' })
    return null
  }
}

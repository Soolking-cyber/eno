/**
 * ⛔ A JOB'S "APPLY BY" DAY (owner, 2026-12-09): Search Console's Job Postings report warned "Missing field validThrough" on
 * every job an employer posted here, and the owner wants the post form to ASK for what Google needs, so a first-party job
 * reaches Google Jobs with its closing date. The day is `attributes.applyBy` (an ISO day, YYYY-MM-DD) — the key the job
 * importer has always written (job-listing.ts mapStagedJob) and the listing page already prints as "Apply by" for a `job`
 * intent (taxonomy.ts JOB_TEXT_ATTRIBUTES). It is a VIETNAMESE calendar day: the job closes at that day's end in Saigon.
 *
 * WHO MUST SEND ONE (core/listings.ts, `requireApplyBy`):
 *   · the post wizard's routes (POST /api/listings, PATCH /api/listings/[id]) — required on a hiring post, from tomorrow
 *     to APPLY_BY_MAX_DAYS ahead, so an older job with none gets one before the wizard can save it;
 *   · every other path (/api/v1, MCP, a sync, a Facebook import) — optional, so no existing client breaks, but a day it
 *     DOES send is held to the same window (an edit that re-sends the day the row already stores is not a new claim);
 *   · the native apps' own post forms (SwiftUI, Kotlin — `nativeFormClient`) post to the wizard's route but ask no day
 *     yet: they are treated as the API clients they are, until a release adds the field;
 *   · an imported job (scripts/import-jobs.ts — a linked job, `affiliateUrl` set) is written by the importer directly and
 *     keeps the date it reads off the board; none of these rules touches it.
 *
 * PURE AND CLIENT-SAFE: no Prisma, no environment; the clock is a parameter. The wizard, the server and the listing
 * page's structured data (listing-jsonld.ts) read the one window and the one day.
 */

/** The attribute key. */
export const APPLY_BY_KEY = 'applyBy'

/**
 * The latest day the form takes, counted from today in Vietnam. ⚠️ THE WIZARD'S ERROR SAYS "180" LITERALLY (gen-ui-strings
 * harvests only literal t() pairs): change both together.
 */
export const APPLY_BY_MAX_DAYS = 180

/** The two refusals (publish-guard.ts PublishBlockCode). */
export type ApplyByCode = 'apply_by_required' | 'apply_by_invalid'

const ISO_DAY = /^\d{4}-\d{2}-\d{2}$/
const DAY_MS = 86_400_000

/**
 * The Vietnamese calendar day of `now`, YYYY-MM-DD. UTC+7 by arithmetic, not by Intl: Vietnam has kept one offset with no
 * daylight saving since 1975, and a browser's time-zone data is then not one more thing the form depends on. The same day
 * job-listing.ts vnToday reads through Intl.
 */
export const vnDay = (now: number): string => new Date(now + 7 * 3_600_000).toISOString().slice(0, 10)

/** A real calendar day written YYYY-MM-DD — "2026-02-31" is not one. */
export function isIsoDay(v: unknown): v is string {
  if (typeof v !== 'string' || !ISO_DAY.test(v)) return false
  const t = Date.parse(`${v}T00:00:00Z`)
  return Number.isFinite(t) && new Date(t).toISOString().slice(0, 10) === v
}

const addDays = (day: string, n: number): string => new Date(Date.parse(`${day}T00:00:00Z`) + n * DAY_MS).toISOString().slice(0, 10)

/** The days a poster may choose on `now`: tomorrow to APPLY_BY_MAX_DAYS ahead, both in Vietnam and both included. */
export function applyByWindow(now: number): { min: string; max: string } {
  const today = vnDay(now)
  return { min: addDays(today, 1), max: addDays(today, APPLY_BY_MAX_DAYS) }
}

/**
 * What is wrong with an apply-by value, or null. Absent (undefined, null, '') is a problem only when `required`. Anything
 * present must be a real day inside the window — except the day the row already stores (`stored`), which an API edit may
 * send back unchanged: it was judged when it was written, and a job past it is closed already (the board, the markup).
 */
export function applyByProblem(value: unknown, now: number, opts: { required: boolean; stored?: unknown }): ApplyByCode | null {
  if (value === undefined || value === null || value === '') return opts.required ? 'apply_by_required' : null
  if (!isIsoDay(value)) return 'apply_by_invalid'
  if (opts.stored !== undefined && value === opts.stored) return null
  const { min, max } = applyByWindow(now)
  return value < min || value > max ? 'apply_by_invalid' : null
}

/** A refusal's `detail`: the window the day had to fall in, "<min>..<max>", so an API client can correct itself. */
export function applyByDetail(now: number): string {
  const { min, max } = applyByWindow(now)
  return `${min}..${max}`
}

/** The `applyBy` of an attributes object (a body's or a parsed row's), as sent — undefined when there is none. */
export function applyByOf(attributes: unknown): unknown {
  return attributes && typeof attributes === 'object' && !Array.isArray(attributes) ? (attributes as Record<string, unknown>)[APPLY_BY_KEY] : undefined
}

/** The `applyBy` of a stored attributes column (a JSON string), as stored — undefined when there is none or it is unreadable. */
export function storedApplyBy(attributes: string | null | undefined): unknown {
  try {
    return applyByOf(attributes ? JSON.parse(attributes) : null)
  } catch {
    return undefined
  }
}

/**
 * The JobPosting's `validThrough` for an apply-by day: the END of that day in Vietnam, ISO 8601 with its offset — the job
 * takes applications all of its last day, as the board and the page read it. Null for anything that is not a real day.
 */
export function validThroughOf(applyBy: unknown): string | null {
  return isIsoDay(applyBy) ? `${applyBy}T23:59:59+07:00` : null
}

/**
 * The native apps' OWN post forms (SwiftUI `ios-native`, Kotlin `android-native` — apps/ios PostModel.swift, apps/android
 * core/Core.kt): they post to the wizard's route but have no apply-by field yet. NOT the Capacitor shells, whose user agent
 * ends in a bare `EnoNativeApp/1` — those run the web wizard, which asks.
 */
export function nativeFormClient(userAgent: string | null | undefined): boolean {
  return /\bEnoNativeApp\/\d+\s+(?:ios|android)-native\b/.test(userAgent ?? '')
}

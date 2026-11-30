// The outcome codes the POST WIZARD reports for a Publish tap that never reached the server.
//
// ⚠️ ITS OWN MODULE BECAUSE publish-funnel.ts IS `import 'server-only'`. That import makes the
// module a build error inside a 'use client' file, so post-wizard.tsx could not share the
// allowlist and the five strings were duplicated as bare literals on the client. A typo there
// would compile, ship, and silently drop every event from that branch — the funnel would show a
// zero and nobody would know whether it meant "nobody hit this" or "the string is wrong". Both
// the wizard and the API route now import from here, so a mismatch is a TYPE ERROR.
//
// Keep this file free of server-only imports for exactly that reason.

/**
 * The five early returns in post-wizard.tsx's `submit()`, in the order they can occur.
 *
 * ⚠️ `client_signin_required` IS THE MOST VALUABLE OF THEM. It fires only when the form was
 * complete and VALID and the account was the last thing missing — so it separates "could not fill
 * the form" from "would not make an account", which are opposite problems with opposite fixes.
 * It is also the exact point where the onboarding bounce used to destroy uploaded photos (fixed
 * in 1298c088), and nothing else can tell us whether that fix helped.
 */
export const CLIENT_PUBLISH_OUTCOMES = [
  'client_missing_fields',
  'client_contact_in_name',
  'client_contact_in_text',
  'client_banned_words',
  'client_signin_required',
] as const

export type ClientPublishOutcome = (typeof CLIENT_PUBLISH_OUTCOMES)[number]

const CLIENT_SET: ReadonlySet<string> = new Set(CLIENT_PUBLISH_OUTCOMES)

/**
 * True only for one of the five codes above.
 *
 * ⚠️ THIS IS THE ENTIRE INPUT VALIDATION of a PUBLIC, UNAUTHENTICATED endpoint. Guests can post
 * listings, so the reporting route cannot require a session without blinding the funnel to the
 * first-time sellers it exists to measure. An allowlist of five constants is what stops the
 * counter table becoming a sink for attacker-chosen strings.
 */
export function isClientPublishOutcome(value: unknown): value is ClientPublishOutcome {
  return typeof value === 'string' && CLIENT_SET.has(value)
}

/**
 * WHICH required field a `client_missing_fields` tap was missing (2026-11-30, /admin/insights: 44 of 116 Publish taps in 30
 * days were that one code, the biggest line on the page, and nothing said which field). Every key of post-wizard.tsx's
 * checklist that can be missing — `signin` is never missing (it is the sign-in wall, client_signin_required).
 *
 * Stored as their OWN counter rows, `missing_field:<key>`, one per field missing on that tap, BESIDE the unchanged
 * `client_missing_fields` row — so every total on the funnel page reads exactly as before, and summarisePublishFunnel keeps
 * these rows out of taps and refusals (they are a breakdown of one refusal, not taps of their own).
 * ⚠️ The same allowlist duty as above: these keys are the only strings the public endpoint will store.
 */
export const MISSING_FIELD_KEYS = [
  'photo', 'category', 'subcategory', 'provider', 'teacher', 'title', 'description', 'condition', 'details', 'price', 'location', 'contact',
] as const

export type MissingFieldKey = (typeof MISSING_FIELD_KEYS)[number]

export const MISSING_FIELD_PREFIX = 'missing_field:'

const MISSING_SET: ReadonlySet<string> = new Set(MISSING_FIELD_KEYS)

/** The allowlisted, de-duplicated field keys in `value` (an array from the request body); anything else is dropped. */
export function missingFieldsOf(value: unknown): MissingFieldKey[] {
  if (!Array.isArray(value)) return []
  const out: MissingFieldKey[] = []
  for (const v of value) if (typeof v === 'string' && MISSING_SET.has(v) && !out.includes(v as MissingFieldKey)) out.push(v as MissingFieldKey)
  return out
}

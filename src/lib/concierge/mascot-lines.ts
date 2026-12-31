/**
 * WHAT THE MASCOT SAYS, AND WHEN (owner, 2026-12-31). One short line at a time beside the bird (mascot-helper-body.tsx).
 * The words on screen are tr() calls there, English and Vietnamese by hand; what is SPOKEN is mascot-spoken.ts, made
 * once per language by scripts/mascot-voice-clips.mjs. The phone apps follow the same order and timings.
 *
 * ⛔ THE COOKIE LINE IS NEUTRAL: it names every choice, recommends none and presses nothing. Consent is the visitor's own free
 * choice (cookie-consent.tsx). ⛔ No sign-in offer while the card is up.
 */
/** `search`: its question after "Search", and `found` / `none` its answer (mascot-search.tsx); never due by themselves, nor counted as said. */
export type MascotLine = 'welcome' | 'cookies' | 'sign-in' | 'tap' | 'search' | 'found' | 'none' | AskLine
/** The conversation after a search (converse.ts): its questions, and its last words. */
export type AskLine = 'ask-what' | 'ask-kind' | 'ask-service' | 'ask-area' | 'ask-month' | 'ask-budget' | 'ask-rooms' | 'ask-condition' | 'ask-period' | 'ask-wider' | 'look' | 'bye'
/** What the bubble can show. `later` answers a tap where help would cost what is being typed (client.ts isFormPath, `mayLeave`): never unprompted, no clip. */
export type BubbleLine = Exclude<MascotLine, 'found' | 'none' | AskLine> | 'later'

/** Pages that already are the sign-in: an offer to sign in there says nothing. */
const SIGN_IN_PAGES = /^\/(?:signin|auth|onboard|oauth)(?:\/|$)/

/** The line due now, or null. Each is said once a visit (the cookie line until it is dismissed or the card answered); a tap on the bird is the caller's (signed out, it is 'sign-in'). */
export function dueLine({ cookieCard, signedIn, path, filling, said }: {
  /** The cookie card on screen (consent-clearance.ts): `again` is opened over an earlier answer. */
  cookieCard: 'first' | 'again' | null
  /** null: not known yet. */
  signedIn: boolean | null
  /** The public path (no `/en`, `/vi` kept or not). */
  path: string
  /** A page being filled in: no offer that would lead away from it. */
  filling: boolean
  /** What this visit has already heard. */
  said: readonly MascotLine[]
}): Exclude<MascotLine, 'search' | 'found' | 'none' | AskLine> | null {
  const next = <L extends MascotLine>(line: L) => (said.includes(line) ? null : line)
  // ⛔ Only to a visitor who never answered: "they stay off unless you allow them" is untrue over an earlier yes.
  if (cookieCard) return cookieCard === 'first' ? next('cookies') : null
  if (!said.includes('welcome')) return 'welcome'
  if (signedIn === null || filling) return null
  if (signedIn) return next('tap')
  return SIGN_IN_PAGES.test(path) ? null : next('sign-in')
}

/** The first visible step, counted from the page's opening. */
export const ENTER_AT_MS = 3_200
/** The bird comes without its walk rather than later than this. */
export const ENTER_BY_MS = 4_600
/** Arrived, or the last line gone: the wait before the next one. */
export const LINE_GAP_MS = 900
/** How long a line stays. The cookie line stays as long as the card; `search` says its own (mascot-search.tsx). A pointer or the keyboard on the bubble holds any line. */
export const LINE_STAYS_MS: Readonly<Record<Exclude<BubbleLine, 'cookies' | 'search'>, number>> = { welcome: 8_000, 'sign-in': 14_000, tap: 8_000, later: 8_000 }

'use client'

import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import dynamic from 'next/dynamic'
import { usePathname, useRouter } from 'next/navigation'
import type { User } from '@supabase/supabase-js'
import { trackSignUp } from '@/lib/analytics'
import { mayGateOnboarding } from '@/lib/onboarding-gate'
import { clearAccountDeviceStorage, clearRetiredDeviceKeys } from '@/lib/sign-out-storage'
import { createSignOutFlush } from '@/lib/api/acting-account'
// The replayable "a Supabase client exists" signal — NEVER `@/lib/supabase/browser` statically (that is the 66 KB chunk).
import { onClientCreated } from '@/lib/supabase/client-signal'
import { classifyGate, noteGateOpen, pressedInChrome, settleGateSignIn, type PressInfo } from '@/lib/signin-gates'
import { rememberLastSignIn } from '@/lib/last-signin-method'
import { armIntent, dropIntent, markIntentRouted, pathnameOf, readIntent, type PendingIntent } from '@/lib/pending-intent'
import type { SignInGate, SignInMethod } from '@/lib/signup-prompt'
import { warmFacebookSignIn } from '@/lib/facebook-flag'
import { announceSignedInAccount } from '@/lib/signed-in-account'
import { syncHiddenSellers } from '@/lib/hidden-sellers'
import { noteSigningOut } from '@/lib/sign-out-note'
/**
 * ⚠️ THE IDENTITY RULES LIVE IN A PURE MODULE — see auth-identity.ts for why (they shipped wrong
 * once, and testing them must not drag next/navigation and the Supabase browser client along).
 */
import { acceptedIdentity, identityIsCurrent, ownAccountType, ownStorefrontId, stampAccountType, type FetchedIdentity, type MeResponse } from './auth-identity'
import { apexSignInUrlFor } from '@/lib/storefront-host'

// Fire the sign_up / CompleteRegistration conversion exactly once for a genuinely
// NEW account. Supabase's auth events don't flag new-vs-returning, so we treat a
// session whose user was created in the last 5 min as a fresh registration (a
// returning sign-in carries a much older created_at). A per-user localStorage key
// guarantees we never double-count across reloads or token refreshes — this single
// hook covers every method (OAuth, magic-link, phone OTP) since they all land here.
function maybeTrackSignUp(u: User): void {
  try {
    const key = `eno-signup-fired:${u.id}`
    if (localStorage.getItem(key)) return
    const createdAt = u.created_at ? new Date(u.created_at).getTime() : 0
    if (!createdAt || Date.now() - createdAt > 5 * 60_000) return
    localStorage.setItem(key, '1')
    trackSignUp((u.app_metadata?.provider as string) || 'email')
  } catch { /* storage blocked / no analytics — ignore */ }
}

// The Supabase client + sign-in UI are the heaviest JS on the anonymous home
// page yet a logged-out visitor needs neither up front. Load the client lazily
// after mount (keeps it out of the initial bundle / off the hydration path) and
// the sign-in dialog only when it's actually opened.
/**
 * ⛔ ONE `import()` EXPRESSION, SHARED BY THE `dynamic()` BELOW AND BY `preloadSignIn` — NOT TWO
 * `import()`s OF THE SAME PATH. Measured on a Turbopack build (2026-09-25): an inline
 * `dynamic(() => import(X))` is rewritten by Next's next/dynamic transform into its OWN chunk group,
 * so a second, plain `import(X)` of the identical specifier emitted a SEPARATE 6 KB chunk carrying a
 * duplicate of SignInDialog — the preload warmed that copy while the click still waited on the
 * dynamic() one. Routing both through this one loader makes them the same request.
 */
const loadSignInDialog = () => import('@/components/marketplace/sign-in-dialog')
const SignInDialog = dynamic(() => loadSignInDialog().then((m) => m.SignInDialog), { ssr: false })

/**
 * Start fetching the sign-in dialog's chunks NOW — call it on `pointerdown` of a guest-gated control.
 *
 * The first tap on any gated action used to wait on the network: the dialog's chunks started only
 * when `openSignIn` mounted it on `click`, so its first frame landed 380ms after the tap on a fast
 * phone and 860ms at 4× CPU against production (a second tap, chunks cached: 82ms). A finger's
 * pointerdown→click gap is ~100ms on its own; starting the fetch there spends that gap on the
 * download instead of on nothing. Idempotent — the module loader dedupes repeat calls.
 *
 * ⚠️ It only fetches — it mounts nothing, so `everOpened` (below) still starts false and a page load
 * with no tap requests no sign-in chunk.
 */
export const preloadSignIn = () => {
  // Swallowed on purpose: a preload that fails (offline at pointerdown) must not surface as an
  // unhandled rejection — the real open() on click asks for the same module again and reports there.
  loadSignInDialog().catch(() => {})
}

/** Optional listing context for the sign-in dialog: when a gated action names
 *  WHAT signing in unlocks ("message James about X"), conversion beats a generic
 *  prompt. Callers without context just call openSignIn(). */
export type SignInContext = {
  listingTitle?: string
  listingImage?: string | null
  sellerName?: string
  /**
   * One line saying what signing in is FOR, when the gate is not a listing. Rendered as the card's context line under
   * the title; with a listing in hand it replaces the generic "Free · takes 20 seconds" line.
   */
  note?: string
  /** The post form's own Publish: the finished listing, shown in the window (SignInCard `publish`). */
  publish?: { title: string; price: string; image?: string }
  /**
   * Closed by the visitor WITHOUT signing in — the ×, Esc or the backdrop (the dialog's own
   * onOpenChange). Never on a successful sign-in: that closes the dialog from onAuthStateChange, which
   * does not go through onOpenChange. Unlike `prompt.onDismiss` it changes nothing about the
   * presentation. The post wizard drops its "resume Publish" intent here, so a later, unrelated
   * sign-in (the AI gate, the header) does not come back offering "Publish now".
   */
  onDismiss?: () => void
  /**
   * THE "JOIN ENO" PROMPT (signup-prompt.tsx) OPENING THIS POPUP IN ITS JOIN PRESENTATION — a "Join
   * eno — it's free" title, what an account unlocks, Google first with email one tap away, and the ×.
   * ⛔ IT IS THIS POPUP, NOT A SECOND ONE (owner, 2026-08-28: "only 1 popup dont use other than
   * this anywhere"): the framing rides in, exactly as `note` does for the first save, and the Google
   * button is SignInForm's own — same oauth(), same native and in-app-browser handling, same `next`.
   */
  prompt?: SignInPrompt
  /**
   * WHICH GATE ASKED (UX3 J1's per-gate counters, signup-prompt.ts SIGNIN_GATES). Callers this work
   * owns name theirs; for the rest openSignIn classifies from where it happened (signin-gates.ts).
   */
  gate?: SignInGate
  /**
   * THE ACTION TO FINISH AFTER SIGN-IN (UX3 J5, src/lib/pending-intent.ts) — the intent the gate just
   * wrote. It rides the sign-in's `next` as `resume=<kind>`; closing the popup without signing in drops
   * it; signing in INSIDE this popup arms it. Absent = a sign-in that resumes nothing, and it supersedes
   * any pending intent.
   */
  resume?: PendingIntent | null
  /**
   * FACEBOOK JUST SHARED NO EMAIL (AuthErrorToast's `no_email`): lead with the emailed code — its field
   * takes the focus, and the Facebook button stays out of this popup, because a second tap ends the same
   * way (Meta withholds the email until the app's `email` permission passes App Review; a phone-registered
   * Facebook account has none). Every account keeps a verified email: the filed Quy chế has sellers
   * register with a verified phone or email, phone codes are not live, so the code IS the fallback (owner,
   * 2026-10-17: "Email code now" — over an unverified phone number).
   */
  emailLead?: boolean
  /**
   * The control a gate asked from, when this card takes over from a layer that has already closed (the storefront ⋯'s
   * Report, report-button.tsx): the card's close returns focus there. Without it Base UI returns focus to whatever had it
   * before the card opened — a row of a menu that is gone, and on iOS (no focus on a tap) nothing: <body>.
   */
  finalFocus?: React.RefObject<HTMLElement | null>
}

/** The join presentation's two hooks back to the prompt that opened it. */
export type SignInPrompt = {
  /** A method was chosen inside the card — Google or Apple pressed, or email opened. For the prompt's analytics. */
  onMethod?: (method: SignInMethod) => void
  /**
   * Closed by the visitor without signing in: the × (the only button for it), Esc or the backdrop. ⚠️ Fires only from
   * the dialog's own onOpenChange — a successful sign-in closes it from onAuthStateChange instead and is
   * never counted as a dismissal; the prompt also re-checks for a user before counting (opus, plan review).
   */
  onDismiss?: () => void
  /**
   * The popup was TAKEN OVER while this ask was still up — another sign-in was opened in its place (an
   * async 401's `eno:require-signin`, say), so `onDismiss` will never come for it. Not the visitor's ×
   * and not an answer: the prompt only stops treating the ask as on screen (UX3 review, 2026-10-05 — it
   * otherwise counted `left_open` for a prompt that was gone, and kept the install card out all page).
   */
  onReplaced?: () => void
}

type AuthCtx = {
  user: User | null
  loading: boolean
  accountType: string | null
  /**
   * The viewer's OWN storefront id, or null if they have none. Used to answer "is this listing
   * mine?" without ever putting a seller's owner id into a public card payload — the comparison is
   * `listing.sellerId === sellerId`, and both sides are already public facts about the listing.
   * ⚠️ Gate on `identityLoaded` like `accountType`: null means BOTH "no storefront" and "not asked
   * yet", and an owner-only control that flashes in on hydration is worse than one that waits.
   *
   * ⛔ NOT ITS OWN STATE — derived in render from a stamp carrying the user it was fetched for. The
   * rules, and the leak that forced them, are in auth-identity.ts; read it before changing how this
   * is produced.
   */
  sellerId: string | null
  /**
   * Has `/api/me` answered yet? EXPOSED BECAUSE `accountType === null` IS AMBIGUOUS: it means both
   * "this user has not onboarded" and "we have not asked yet", and those need opposite handling.
   *
   * ⚠️ Without this, /onboard showed its account-type chooser to an ALREADY-ONBOARDED user for the
   * window between Supabase resolving the session (`loading` false) and `/api/me` returning
   * (owner hit this 2026-07-27 with `accountType: 'business'` and a live storefront). `loading` is
   * the SESSION's flag and says nothing about the identity fetch, so a consumer gating on it alone
   * renders the card too early — and a click in that window POSTs a fresh account type over a real
   * one. Any consumer branching on `accountType` must gate on this too.
   *
   * ⚠️ SINCE 2026-08-15 IT ALSO CANNOT BE STALE-TRUE. It is derived, not stored: it means "we hold
   * an answer AND that answer is about the user signed in right now", evaluated in the same render.
   * The older wording — "has /api/me answered yet" — was true of a flag that could stay true across
   * an account switch, which is exactly how it once failed. See auth-identity.ts.
   */
  identityLoaded: boolean
  /**
   * Sign out and clear this device's per-account data. `scope` is supabase-js's: the default 'local' ends only
   * this browser's session; 'global' revokes the session on EVERY device.
   * ⛔ LOCAL BY DEFAULT (owner, 2026-11-04: signed in on a phone, it should stay signed in). It was global, so
   * "Sign out" on a laptop logged the phone out too; the auth log's 18 session_not_found and 14 refresh_token_not_found
   * in 7 days are the kind of thing that produces. Ending every session is now its own quiet control in Settings, which
   * the payout-change alert sends people to ("sign out everywhere from Settings", api/seller/payout); deleting an account
   * also ends them all (delete-account.tsx). The device cleanup is the same either way. Rejects only when 'global' could
   * not reach the other devices, after this one is signed out.
   */
  signOut: (opts?: { scope?: 'global' | 'local' }) => Promise<void>
  openSignIn: (ctx?: SignInContext) => void
  markOnboarded: (type: string) => void
}

/**
 * ⛔ THE ANONYMOUS-VISITOR GATE — DO NOT NARROW IT WITHOUT RE-READING @supabase/ssr's SOURCE.
 *
 * ⚠️ WHAT WAS MEASURED (production, 2026-08-23, headless chromium · mobile emulation · 4x CPU
 * throttle). The Supabase browser chunk was fetched on EVERY visit, anonymous ones included, at
 * t=0.85–1.12s: **66,265 B transferred, 54,766 B (83%) of it counted as unused** by PSI's "Reduce
 * unused JavaScript" audit — **51% of that entire 105 KiB audit**, the single largest item in it.
 * For a visitor with no session that whole download buys exactly one fact we can read from
 * `document.cookie` for free: there is no session.
 *
 * ⛔ THIS IS THE AUTHENTICATION BOUNDARY, so the gate is deliberately WIDER than "is there an
 * auth-token cookie". A false negative signs a real user out; a false positive costs 66 KB. The
 * rule is therefore: **boot unless we can prove both that there is nothing to find AND that this
 * document cannot mint a session behind our back.** Every clause below is one of those proofs, and
 * each was checked against the INSTALLED @supabase/ssr 0.12.4 and @supabase/supabase-js, not
 * recalled:
 *
 * 1. `sb-` COOKIE PREFIX, NOT `sb-<ref>-auth-token`. supabase-js derives the storage key as
 *    `` `sb-${baseUrl.hostname.split('.')[0]}-auth-token` `` (dist/index.cjs, the `defaultStorageKey`
 *    line), and `createStorageFromOptions(..., false)` in @supabase/ssr routes EVERY key auth-js
 *    writes — not just the session — through `document.cookie`. So a browser mid-sign-in holds
 *    `…-auth-token-code-verifier`, `…-auth-token-flows-code-verifier` and
 *    `…-auth-token-flow-<id>-code-verifier` (auth-js lib/helpers.js:303/305/340) and NO session
 *    cookie at all. A regex anchored on `-auth-token=` misses every one of those, which is exactly
 *    the PKCE-mid-flight false negative that would strand `/auth/escape`. Matching the `sb-` prefix
 *    at a cookie-name boundary covers the session cookie, its `.0`/`.1` chunks (chunker.js writes
 *    `` `${key}.${i}` ``), every verifier shape, a changed project ref, and the legacy
 *    auth-helpers `sb-access-token` / `sb-refresh-token` names.
 * 2. THE COOKIE IS READABLE FROM JS. `DEFAULT_COOKIE_OPTIONS` in @supabase/ssr is
 *    `{ path: '/', sameSite: 'lax', httpOnly: false, maxAge: 400d }` (dist/main/utils/constants.js),
 *    and this repo passes NO `cookieOptions` from either client (src/lib/supabase/browser.ts,
 *    src/lib/supabase/server.ts) and has no middleware that rewrites them — so both the client-set
 *    and the server-set session cookie are `httpOnly:false` on `path=/`, visible on every route.
 * 3. NO SESSION LIVES ANYWHERE BUT COOKIES. `userStorage` is only wired up when the caller passes
 *    `cookies.encode === 'tokens-only'` (createBrowserClient.js); we pass no options, so
 *    localStorage holds no session for us to miss.
 * 4. AUTH MATERIAL IN THE URL. Implicit-flow fragments and PKCE/`token_hash` query params mean a
 *    session is about to exist even though the jar is still empty.
 * 5. NATIVE. The Capacitor WebView and the iOS `EnoNativeTabs` WKWebViews load https://eno.vn with
 *    a normal cookie jar, so (1) already covers them — but the bridge, the session mirror into
 *    native Preferences and the `enoAuth` post below all hang off `onAuthStateChange`, so native
 *    never takes the cheap path. `window.Capacitor` is guaranteed present here: layout.tsx's
 *    document-start inline script already reads it.
 * 6. AUTH ROUTES. `/signin` and `/auth/**` mount sign-in UI that creates the client THEMSELVES
 *    (sign-in-form.tsx:225, handoff-waiting.tsx:42) and then rely on THIS provider's
 *    `onAuthStateChange` to close the modal / redirect. `/auth/escape` is the one that cannot be
 *    left to the interaction backstop: it finishes a handoff from a POLL, with zero interaction
 *    possible in that document.
 *    ⚠️ CLAUSE 6 ONLY FIRES ON A FULL DOCUMENT LOAD, and that limit is structural, not a bug to
 *    patch here. This gate is read ONCE, from a `[]`-dep effect on a provider that lives in the
 *    root layout and never remounts, so a CLIENT-SIDE arrival at /signin — e.g. a guest deep-links
 *    to /dashboard/listings and its `!user` guard does `router.replace('/signin?next=…')` — never
 *    re-tests the pathname. What covers it is the client signal below: the form there creates the
 *    Supabase client before its first sign-in call, and that wakes this provider. Re-testing on
 *    every navigation would mean subscribing the root layout to `usePathname()`, re-rendering the
 *    whole tree on each route change — a real cost, paid on every visitor, to buy back a case the
 *    signal already holds.
 *
 * ⚠️ WHAT MAKES THE GATE SAFE TO BE WRONG ABOUT — narrowed by speed plan item 7 (2026-10-16). Until
 * then every anonymous visitor's first pointerdown/keydown/touchstart/scroll booted the client
 * anyway: the 66 KB chunk and 141–388 ms of evaluation at 4× CPU (mid-phone lab), landing on that
 * very touch, for a visitor with nothing to find. For the visitor this returns false, three things
 * stand in for it now:
 *   · the CLIENT SIGNAL (src/lib/supabase/client-signal.ts) — whatever creates the Supabase client
 *     in this document (the sign-in form before its first call, the handoff page) wakes this
 *     provider; replayable, so a client created before this provider's effect ran still counts;
 *   · `openSignIn()` and `eno:require-signin` boot it outright, before the dialog mounts the form;
 *   · a RE-PROBE of this predicate on pointerdown, keydown, window focus, pageshow and a return to
 *     visible — a session minted in ANOTHER tab or window lands in the shared cookie jar, and the
 *     next touch or glance here picks it up (as does a bfcache restore after an OAuth round-trip).
 * Every other way in arrives as a new document that carries the cookie: OAuth and the magic link
 * return through the /auth/callback server route, and the password route reloads in place.
 *
 * Exported for `auth-context.test.tsx`, which pins both directions shape by shape.
 */
export type AuthBootProbe = {
  cookie: string
  hash: string
  search: string
  pathname: string
  userAgent: string
  capacitorNative: boolean
}

/** A cookie NAME starting with `sb-`. The `(?:^|;\s*)` anchor is what keeps it a NAME match: a
 *  value cannot contain an unencoded `;`, so no cookie's value can fake the boundary. */
const SUPABASE_COOKIE_RE = /(?:^|;\s*)sb-/
/** `/signin`, `/auth`, and anything beneath them — never a look-alike like `/signin-help`. */
const AUTH_ROUTE_RE = /^\/(?:signin|auth)(?:\/|$)/
/** Implicit-flow fragment params. `hash` carries its leading `#`, hence the `[#&?]` class. */
const AUTH_HASH_RE = /(?:^|[#&?])(?:access_token|refresh_token|provider_token|error|error_description)=/

export function shouldBootAuth(p: AuthBootProbe): boolean {
  if (p.capacitorNative) return true
  if (/EnoNativeApp|EnoNativeTabs/.test(p.userAgent)) return true
  if (SUPABASE_COOKIE_RE.test(p.cookie)) return true
  if (AUTH_ROUTE_RE.test(p.pathname)) return true
  if (AUTH_HASH_RE.test(p.hash)) return true
  try {
    const q = new URLSearchParams(p.search)
    // `code` is the PKCE param auth-js reads; `token_hash` is the magic-link/OTP one. Neither is
    // used anywhere else in this app (grep 2026-08-23: only /auth/callback and /auth/google/callback
    // read `code`, both server routes), so there is no listing/discount `?code=` to collide with.
    if (q.has('code') || q.has('token_hash')) return true
  } catch { return true }
  return false
}

/**
 * Read the six signals off the live document. ⚠️ FAILS OPEN IN EVERY DIRECTION: a sandboxed or
 * partitioned context can throw on `document.cookie` or on the Capacitor global, and "we could not
 * look" must mean "boot", never "assume logged out".
 */
function probeAuthBoot(): AuthBootProbe {
  let capacitorNative = false
  try {
    capacitorNative = !!(window as unknown as { Capacitor?: { isNativePlatform?: () => boolean } })
      .Capacitor?.isNativePlatform?.()
  } catch { capacitorNative = true }
  return {
    cookie: document.cookie,
    hash: window.location.hash,
    search: window.location.search,
    pathname: window.location.pathname,
    userAgent: navigator.userAgent || '',
    capacitorNative,
  }
}

const AuthContext = createContext<AuthCtx | undefined>(undefined)

/** "All devices" signed this browser out but could not reach the others. Any other rejection of signOut() signed out nothing. */
export class OtherDevicesNotSignedOut extends Error {}

/** One per tab: the shared wait signOut() takes for the writes it flushes (createSignOutFlush). */
const flushBeforeSignOut = createSignOutFlush()

export function AuthProvider({ children }: { children: React.ReactNode }) {
  const [user, setUser] = useState<User | null>(null)
  const [loading, setLoading] = useState(true)
  // LanguageProvider sits ABOVE this provider and keys its saved-language marker by account
  // (src/lib/signed-in-account.ts). Announced only once auth has settled, so "still booting" is
  // never mistaken for "signed out".
  useEffect(() => {
    if (!loading) announceSignedInAccount(user?.id ?? null)
  }, [loading, user?.id])
  // The removed rental check's basket and draft (a typed phone or email) on a device that used it: gone on the first page load.
  useEffect(() => { clearRetiredDeviceKeys() }, [])
  // The shops this account's blocks hide from every feed (src/lib/hidden-sellers.ts) — synced once auth has settled, and
  // cleared on sign-out, so another account's list never stands on this device. Inert without `ugc-safety`.
  useEffect(() => {
    if (!loading) void syncHiddenSellers(user?.id ?? null)
  }, [loading, user?.id])
  const [signInOpen, setSignInOpen] = useState(false)
  const [signInCtx, setSignInCtx] = useState<SignInContext | null>(null)
  /**
   * ⛔ THE VIEWER'S STOREFRONT ID IS STORED WITH THE USER IT WAS FETCHED FOR — NEVER ON ITS OWN.
   * `sellerId` below is DERIVED from this during render, and that is the entire point.
   *
   * The first cut kept a bare `sellerId` state and cleared it in the identity effect. That is one
   * commit too late: when `user` flips to a different account, React renders the new `user` with
   * the OLD `sellerId` still in state and only then runs the effect. For the width of that frame
   * the previous account's ownership answer is live, so an Edit pencil could paint on a listing
   * belonging to the person who just signed out. `signOut()` happens to be safe (it clears both in
   * one batched handler), but a session change arriving through `onAuthStateChange` — a sign-out in
   * another tab, a session swap — does not go through it. Caught by external review (codex) after
   * the bare-state version had already shipped.
   *
   * ⚠️ Pairing the id with `userId` makes the stale frame unrepresentable rather than merely short:
   * the comparison happens in the SAME render that sees the new user, so a mismatch reads null
   * instead of reading someone else's answer. Do not "simplify" this back to a plain string.
   */
  const [identity, setIdentity] = useState<FetchedIdentity | null>(null)
  /**
   * ⚠️ BUMPED BY EVERY LOCAL WRITE TO THE STAMP, SO A SLOWER SERVER ANSWER CANNOT UNDO A NEWER ONE.
   * The case both external reviewers found: an onboarding-pending user picks their account type
   * while the identity fetch is still in flight; the response then lands carrying the PRE-choice
   * `accountType: null` and overwrites it, and the gate bounces them back to /onboard. `cancelled`
   * cannot help — nothing about the user changed, only the data did.
   */
  const localWrites = useRef(0)
  /**
   * ⚠️ DERIVED FROM THE SAME STAMP, NOT ITS OWN useState — so it cannot be stale-TRUE.
   * It used to be independent state cleared in the identity effect, which meant that on an account
   * switch the first render carried `identityLoaded=true` belonging to the PREVIOUS user. That is
   * the failure the flag exists to prevent, one identity removed: every consumer is told to gate on
   * it, so a confidently-true flag over another account's answer is worse than no flag. Deriving it
   * makes "we have an answer" and "the answer is about the current user" the same statement, in the
   * same render. Raised by all three reviewers on the sellerId fix; this is the general form.
   */
  /**
   * ⛔ ALL THREE DERIVED FROM THE ONE STAMP, IN RENDER — retain, clear and discard are a single
   * rule, so these can never disagree about whose answer they are holding. `accountType` was the
   * last value left as bare state; all three reviewers named it, because a stale account type under
   * a true `identityLoaded` is how /onboard shows its chooser to an already-onboarded account and a
   * click overwrites a real answer.
   */
  const identityLoaded = identityIsCurrent(identity, user?.id)
  const sellerId = ownStorefrontId(identity, user?.id)
  const accountType = ownAccountType(identity, user?.id)
  /**
   * The boot effect's `init`, published so anything that OPENS a sign-in surface can wake the
   * Supabase client on the spot. Needed because `shouldBootAuth` may have declined the idle boot:
   * without this, a modal opened by `eno:require-signin` (visual-search.ts fires it off a 401,
   * which need not follow a gesture in this document) would have no `onAuthStateChange` listener,
   * so a successful OTP would leave the dialog open and the user looking signed-out. Null before
   * mount and after unmount; `init` is idempotent, so extra calls are free.
   */
  const bootAuth = useRef<(() => void) | null>(null)
  const router = useRouter()
  const pathname = usePathname()
  /**
   * The popup's open state and context, for the auth listener (created once, in the boot effect) — so a
   * session that appears WHILE a gate's popup is open can arm that gate's pending action (UX3 J5).
   */
  const signInOpenRef = useRef(false)
  const signInCtxRef = useRef<SignInContext | null>(null)
  // ⛔ A WEB PUSH SUBSCRIPTION THAT IS NOT THIS ACCOUNT'S IS DROPPED, on every sign-in (F7 — push-account-guard.ts): only
  // signOut() tore it down, so a switch with no sign-out between left the previous account's pushes on this device.
  // Asked again on every auth event (a re-sign-in, a token refresh): a check that failed is retried, and one that said
  // "mine" is remembered for the tab, so it costs nothing. A question made before the account changed drops nothing.
  const accountId = user?.id ?? null
  useEffect(() => {
    if (!accountId) return
    let current = true
    void import('@/lib/push-account-guard').then(({ dropForeignPushSubscription }) => dropForeignPushSubscription(accountId, () => current)).catch(() => {})
    return () => { current = false }
  }, [accountId, user])
  useEffect(() => { signInOpenRef.current = signInOpen }, [signInOpen])
  useEffect(() => { signInCtxRef.current = signInCtx }, [signInCtx])
  // Warm "is Facebook sign-in on?" at app load (src/lib/facebook-flag.ts), so the shared flag is known before a sign-in
  // popup opens — Facebook then renders alongside Google/Apple at first paint instead of joining ~1s later.
  // ⚠️ ONLY FOR A GUEST, AS SOON AS THAT IS KNOWN (speed audit 2026-11-01). A member is never shown a sign-in form, so the
  // request bought them nothing on any page. ⛔ NO IDLE WAIT ON TOP: a guest who opened the form during it would watch Facebook
  // join late, the very thing this warm exists to prevent, and auth resolves after hydration anyway.
  const guestResolved = !loading && !user
  useEffect(() => { if (guestResolved) warmFacebookSignIn() }, [guestResolved])
  /** A new open while the "Join eno" ask is still up takes the popup over: tell the prompt (onReplaced). */
  const replacingPrompt = useCallback((next: SignInPrompt | null) => {
    const prev = signInCtxRef.current?.prompt
    if (signInOpenRef.current && prev && prev !== next) prev.onReplaced?.()
  }, [])
  /**
   * The last press anywhere, reduced to "was it in the header or the tab bar" — what tells a sign-in
   * opened from site chrome (the "nav" gate) apart from the rest when the caller names no gate (UX3 J1).
   * Capture phase and passive: it observes, it never handles.
   */
  const lastPress = useRef<PressInfo | null>(null)
  useEffect(() => {
    const onPress = (e: Event) => { lastPress.current = { at: Date.now(), inChrome: pressedInChrome(e.target as Element | null) } }
    window.addEventListener('pointerdown', onPress, { capture: true, passive: true })
    window.addEventListener('keydown', onPress, { capture: true, passive: true })
    return () => {
      window.removeEventListener('pointerdown', onPress, { capture: true })
      window.removeEventListener('keydown', onPress, { capture: true })
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    let started = false
    let unsub: (() => void) | undefined
    // ⚠️ ONE MORE FAIL-OPEN WRAPPER over probeAuthBoot's own: a throw anywhere in the probe must
    // land on "boot", because the alternative is silently telling a signed-in visitor they are not.
    const probe = () => { try { return shouldBootAuth(probeAuthBoot()) } catch { return true } }
    const boot = probe()
    /**
     * ⛔ THE INTERACTION BOOT IS FOR THE VISITOR THE GATE BOOTS ANYWAY (speed plan item 7 — the note
     * on shouldBootAuth). With a session, the first touch only brings the idle boot forward. Without
     * one, a touch, a key, window focus and pageshow RE-PROBE instead (`recheck` — a regex over
     * document.cookie, microseconds) and boot only once a session has appeared.
     */
    const events: (keyof WindowEventMap)[] = boot ? ['pointerdown', 'keydown', 'touchstart', 'scroll'] : ['pointerdown', 'keydown', 'focus', 'pageshow']
    const recheck = () => { if (probe()) init() }
    const trigger = boot ? init : recheck

    // ⚠️ A SIGN-IN IN ANOTHER TAB: an idle anonymous tab holds no `onAuthStateChange` subscription,
    // so it cannot hear that the user just signed in somewhere else — it would sit visibly signed
    // out until something touched it. A reviewer caught this.
    //
    // Re-becoming VISIBLE is the moment that matters, because that is when a stale signed-out
    // header is actually looked at. It costs nothing on a cold load: the tab is already visible, so
    // this never fires during the first paint that the whole gate exists to protect. Without a
    // session it re-probes like the triggers above.
    const onVisible = () => { if (document.visibilityState === 'visible') trigger() }
    let idleId: number | undefined
    let timerId: ReturnType<typeof setTimeout> | undefined
    let offClient: (() => void) | undefined

    const cleanupTriggers = () => {
      events.forEach((e) => window.removeEventListener(e, trigger))
      document.removeEventListener('visibilitychange', onVisible)
      offClient?.()
      const cic = (window as unknown as { cancelIdleCallback?: (id: number) => void }).cancelIdleCallback
      if (idleId != null && cic) cic(idleId)
      if (timerId) clearTimeout(timerId)
    }

    // Boot Supabase (chunk fetch + GoTrue getSession/onAuthStateChange) only once
    // the main thread is idle OR the user first interacts — whichever comes first.
    // Keeps ~62 KiB + GoTrue init off the post-hydration critical path (TBT/bootup).
    function init() {
      if (started || cancelled) return
      started = true
      cleanupTriggers()
      // Any failure (chunk-load on a flaky link, getSession reject) must resolve
      // to the safe logged-out default — never leave loading=true forever.
      // ⚠️ `heard`: once an auth event has spoken, a getSession() answer resolving after it must not
      // overwrite it. A boot woken by the sign-in form itself (client-signal.ts) can start its
      // getSession() just before verifyOtp's SIGNED_IN lands, and a stale null there would show a
      // signed-in user as signed out (opus, plan review 2026-10-16).
      let heard = false
      const fail = () => { if (!cancelled) { if (!heard) setUser(null); setLoading(false) } }
      import('@/lib/supabase/browser').then(({ createSupabaseBrowser }) => {
        if (cancelled) return
        const supabase = createSupabaseBrowser()
        supabase.auth.getSession().then(({ data }) => {
          if (cancelled) return
          if (!heard) setUser(data.session?.user ?? null)
          setLoading(false)
        }).catch(fail)
        const { data: sub } = supabase.auth.onAuthStateChange((event, session) => {
          heard = true
          setUser(session?.user ?? null)
          if (session?.user) {
            // ⚠️ UX3 J5 — A SESSION THAT ARRIVES WHILE A GATE'S POPUP IS OPEN IS THAT GATE'S SIGN-IN (the
            // code typed in place; a magic link finished in another tab). It arms the gate's pending
            // action, which is then honoured once the profile is loaded — the in-place proof that has no
            // `resume=` in the address to carry it (src/lib/pending-intent.ts).
            const ctx = signInCtxRef.current
            if (signInOpenRef.current && ctx?.resume) armIntent(ctx.resume.nonce)
            setSignInOpen(false); maybeTrackSignUp(session.user); rememberLastSignIn(session)
          }
          // Native-shell Phase 2 · M2: mirror the session into native Preferences so
          // LOCAL shell pages (different origin — no cookie access) can restore it via
          // setSession and call the APIs with a Bearer token. Fire-and-forget; cleared
          // on sign-out. NOTE: Preferences = UserDefaults (app-sandboxed, unencrypted);
          // upgrade path if ever needed = a Keychain/secure-storage plugin.
          try {
            if ((window as unknown as { Capacitor?: { isNativePlatform?: () => boolean } }).Capacitor?.isNativePlatform?.()) {
              void import('@capacitor/preferences').then(({ Preferences }) =>
                session
                  ? Preferences.set({ key: 'eno-session', value: JSON.stringify({ access_token: session.access_token, refresh_token: session.refresh_token }) })
                  : Preferences.remove({ key: 'eno-session' }),
              ).catch(() => {})
            }
          } catch { /* web */ }
          try {
            // Native iOS app's embedded tabs (WKWebView, UA EnoNativeTabs): hand
            // the session to the shell's enoAuth bridge so Keychain-backed native
            // surfaces sign in from this same flow. Sessions only — a guest tab
            // must never clobber an existing native session, so null is NOT
            // posted; explicit sign-out posts the "signout" sentinel instead.
            const wk = (window as unknown as { webkit?: { messageHandlers?: { enoAuth?: { postMessage: (m: unknown) => void } } } }).webkit
            const bridge = wk?.messageHandlers?.enoAuth
            if (bridge && navigator.userAgent.includes('EnoNativeTabs')) {
              if (session) bridge.postMessage({ access_token: session.access_token, refresh_token: session.refresh_token })
              else if (event === 'SIGNED_OUT') bridge.postMessage('signout')
            }
            // Android sibling: WebMessageListener injects window.enoAuth ONLY on
            // https://eno.vn (origin-scoped by the platform — the allowlist lives
            // in the native addWebMessageListener call). String payloads only.
            const droid = (window as unknown as { enoAuth?: { postMessage: (s: string) => void } }).enoAuth
            if (droid && navigator.userAgent.includes('EnoNativeTabs')) {
              if (session) droid.postMessage(JSON.stringify({ access_token: session.access_token, refresh_token: session.refresh_token }))
              else if (event === 'SIGNED_OUT') droid.postMessage('signout')
            }
          } catch { /* web */ }
        })
        unsub = () => sub.subscription.unsubscribe()
      }).catch(fail)
    }

    // With a session `once`: the first touch only brings the idle boot forward. Without, no `once`:
    // each re-probes until one finds a session, and init() removes them all.
    events.forEach((e) => window.addEventListener(e, trigger, boot ? { once: true, passive: true } : { passive: true }))
    // NOT `{ once: true }`: the first visibilitychange in a tab's life is usually the user leaving
    // (state 'hidden'), which onVisible correctly ignores — consuming the listener there would
    // spend it on the one transition that must not act.
    document.addEventListener('visibilitychange', onVisible)
    /** So `openSignIn()` and `eno:require-signin` can wake the client explicitly rather than
     *  trusting that the gesture which produced them happened in THIS document. */
    bootAuth.current = init

    /**
     * ⛔ THE IDLE BOOT IS NOW CONDITIONAL — see shouldBootAuth above for the six signals and the
     * 66,265 B / 83%-unused measurement that motivates it. An anonymous visitor resolves straight
     * to the logged-out default, which is not a guess: it is the same answer `getSession()` would
     * have returned a second later, since a session can only live in a cookie this code just read.
     */
    if (boot) {
      const ric = (window as unknown as { requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number }).requestIdleCallback
      if (ric) idleId = ric(() => init(), { timeout: 2000 })
      else timerId = setTimeout(init, 1500)
    } else {
      setUser(null)
      setLoading(false)
    }

    // ⛔ A SUPABASE CLIENT CREATED ANYWHERE IN THIS DOCUMENT WAKES THIS PROVIDER — the sign-in form
    // before its first call above all (client-signal.ts; replayable, so a client created before this
    // effect ran still counts). Registered LAST: when the client already exists, init() runs right
    // here, with every trigger above in place for it to remove.
    offClient = onClientCreated(init)

    return () => { cancelled = true; bootAuth.current = null; cleanupTriggers(); unsub?.() }
  }, [])

  // Any feature can request the sign-in modal by dispatching `eno:require-signin`
  // (e.g. a guest hitting a login-only AI endpoint) — keeps gating DRY without
  // threading openSignIn through every caller.
  useEffect(() => {
    // A plain open — so it must not inherit the context of the last one (see the dialog's onOpenChange).
    // ⚠️ `setEverOpened(true)` WAS MISSING: the popup only mounts once `everOpened` is set (see the render
    // note below), so an `eno:require-signin` that came FIRST — visual search's 401 — opened nothing.
    // It is an "other" gate for the per-gate counters (UX3 J1), and resumes nothing (J5).
    const onReq = () => {
      bootAuth.current?.()
      replacingPrompt(null)
      dropIntent()
      noteGateOpen('other')
      setSignInCtx({ gate: 'other' })
      setEverOpened(true)
      setSignInOpen(true)
    }
    window.addEventListener('eno:require-signin', onReq)
    return () => window.removeEventListener('eno:require-signin', onReq)
  }, [])

  // `html.no-session` (the pre-paint script in [lang]/layout.tsx) says "no sb- cookie when this document
  // started" and lets a guest-only state paint before hydration. A session minted IN this document —
  // the popup, a code typed in place — makes that stale, so it goes the moment a user exists. It is
  // only ever read inside auth-`loading` branches, so this is the belt, not the only guard.
  useEffect(() => { if (user) document.documentElement.classList.remove('no-session') }, [user])

  // Load the app identity (account type) whenever the auth user changes, so the
  // onboarding gate below knows whether the one-time business/individual choice is
  // still pending. Separate from the Supabase boot so it also covers phone OTP,
  // which has no server callback to gate on.
  useEffect(() => {
    // Signed out: nothing is known about anyone. One clear drops accountType, sellerId and
    // identityLoaded together, because since 2026-08-15 all three ARE the stamp (auth-identity.ts).
    if (!user) { setIdentity(null); return }
    /**
     * ⚠️ DROP THE HELD ANSWER — UNLESS IT IS PROVABLY STILL ABOUT THIS USER.
     *
     * ⛔ THIS SUPERSEDES THE OLD "RESET BEFORE EVERY FETCH, NOT ONLY ON SIGN-OUT" RULE, AND THE
     * REASON THAT RULE EXISTED IS NOW HANDLED SOMEWHERE BETTER. It was added because this effect
     * re-runs on every `user` change — an account switch AND a plain token/metadata refresh, neither
     * passing through a falsy `user` — and without a reset `identityLoaded` stayed true while the
     * values underneath still described the PREVIOUS account. If that stale accountType was null and
     * the incoming user was already onboarded, /onboard rendered its chooser and a click overwrote a
     * real account type. A reset here could only ever narrow that window, never close it: an effect
     * runs AFTER the render that already had the new user.
     *
     * What closes it is the stamp being compared IN RENDER (see the derivations at the top of this
     * component). A mismatched answer is unreadable the instant `user` changes, with no effect
     * involved — so this line no longer has to be a blunt reset, and being blunt cost something
     * real: clearing on every token refresh flapped `identityLoaded` false→true and unmounted the
     * owner-only controls and the onboarding gate for the width of a fetch, to re-learn what we
     * already knew. Keep a same-user answer; drop anything else.
     */
    setIdentity((prev) => (prev && prev.userId === user.id ? prev : null))
    let cancelled = false
    const writesAtStart = localWrites.current
    fetch('/api/me')
      /**
       * ⚠️ `r.ok` FIRST — A NON-2xx BODY IS NOT AN ANSWER. Without this, a 401/500 JSON error body
       * parses fine, carries no `user`, and would be read as a statement about this viewer. Routing
       * it to the `.catch` below is what makes the documented fail-open contract actually hold: no
       * stamp, so `identityLoaded` stays false and every gate stands down, instead of a transient
       * API blip telling an onboarded user they have no account type. Raised independently by two
       * reviewers; the pre-existing code had the same gap.
       */
      .then((r) => (r.ok ? r.json() : Promise.reject(Object.assign(new Error(`/api/me ${r.status}`), { status: r.status }))))
      /**
       * ⛔ STAMPED WITH THE SUBJECT THE SERVER NAMED, NOT THE ONE WE ASKED FOR — AND DISCARDED
       * ENTIRELY ON A MISMATCH. `cancelled` only covers an unmount or a `user` change this tab has
       * already seen; it cannot cover the window where the SESSION changed but this tab's auth
       * event has not landed. The request carries whatever cookies exist when the server reads
       * them, so a sign-in in another tab mid-fetch answers about the NEW account while this page
       * still renders the old one — and the payload carries `sellerId`, so believing it would
       * attribute one person's storefront to another. Comparing `d.user.id` makes the stamp a
       * server assertion instead of our own guess.
       *
       * ⚠️ AND `{ user: null }` IS NOT AN ANSWER ABOUT ANYONE — IT MEANS THE SESSION IS GONE.
       * Checked rather than assumed: `getCurrentProfile()` LAZILY PROVISIONS a Profile row
       * (src/lib/admin.ts — `if (!existing) return ensureProfile(...)`), so an authenticated caller
       * always gets a payload back. A null body therefore only ever means unauthenticated — never
       * "signed in but not onboarded". That matters because the earlier cut of this accepted a null
       * body as a valid answer, which would let a sign-out in another tab mid-fetch stamp THIS
       * viewer as `identityLoaded=true, accountType=null` and hand them the /onboard chooser the
       * flag exists to keep away from an onboarded account. Onboarding is unaffected: it keys off
       * `accountType === null` on a FULL payload, which carries an id.
       */
      .then((d: MeResponse) => {
        if (cancelled) return
        const accepted = acceptedIdentity(d, user.id)
        /**
         * ⛔ A DISCARDED ANSWER CLEARS THE STAMP — IT DOES NOT LEAVE THE OLD ONE STANDING.
         * Reaching here with `accepted === null` means the server just told us this browser's
         * session is not the user this tab is rendering (a sign-out or a sign-in in another tab,
         * whose auth event has not arrived yet). Retaining the previous answer through that would
         * keep owner-only controls and the onboarding gate live on the strength of a session the
         * server has already contradicted. Clearing is fail-CLOSED: `identityLoaded` goes false,
         * every gate stands down, and the auth event sorts it out a moment later.
         */
        if (!accepted) {
          /**
           * ⚠️ SAY SO IN DEV. Discarding is correct, but its failure mode is silence: if this ever
           * fired for a legitimate answer — say `Profile.id` stopped matching the Supabase user id —
           * that viewer would simply never get an Edit control or an onboarding gate, with nothing
           * anywhere saying why. (Measured 2026-08-15: 0 of 20 Profile rows lack a matching
           * auth.users row, so the assumption holds today; this is the tripwire for the day it
           * does not.) Dev-only — a discarded answer is normal during a real account switch.
           *
           * ⚠️ AND THIS CLEARS EVEN OVER A NEWER LOCAL WRITE, DELIBERATELY — the `localWrites` guard
           * below covers accepted answers only. A reviewer read that as losing the user's onboarding
           * choice, and it can; it is still the right way round. `markOnboarded` mirrors a write that
           * ALREADY PERSISTED server-side, so a lost mirror is restored by the next successful fetch.
           * A retained ownership claim after the server has refused our session is not self-healing
           * in the safe direction. Recoverable beats plausible.
           */
          if (process.env.NODE_ENV !== 'production') {
            console.warn('[auth] /api/me answer discarded — it did not name the signed-in user', { askedFor: user.id })
          }
          setIdentity(null)
          return
        }
        // A local write landed while this was in flight → it is the newer truth about accountType.
        // Everything else in the response is still the freshest we have, so only that field is kept.
        setIdentity((prev) => (localWrites.current !== writesAtStart && prev && prev.userId === user.id
          ? { ...accepted, accountType: prev.accountType }
          : accepted))
      })
      // Fail OPEN: on a transient /api/me failure leave identityLoaded=false so
      // the onboarding gate stays inert — never trap a real user in /onboard
      // because identity couldn't be read.
      /**
       * ⛔ A FAILED REQUEST IS NOT A STATEMENT ABOUT WHO THE VIEWER IS — SO IT DOES NOT CLEAR.
       *
       * ⚠️ TWO REVIEWERS PULLED IN OPPOSITE DIRECTIONS HERE AND THE SPLIT IS WHO SPOKE. One argued
       * that retaining an answer through a failure leaves ownership state live on a session the
       * server may have revoked; the other, that clearing on a transient blip yanks the Edit
       * controls out from under a perfectly valid session with nothing scheduled to put them back —
       * and nothing retries, so `identityLoaded` would sit false until the next `user` change. Both
       * are right about their own case, and the distinction that separates them is whether the
       * SERVER answered: a 5xx or a dropped connection means we could not ASK, so the last answer we
       * have is still the best one we have. A 200 that names a different subject — handled above —
       * IS the server contradicting us, and that one clears.
       *
       * ⚠️ Note /api/me never 401s: a guest gets 200 `{ user: null }`, which the accept rule already
       * treats as "session gone" and clears on. So the revoked-session case lands in the branch
       * above, not here, and this branch really is only "the network let us down".
       */
      .catch((e: { status?: number }) => {
        if (cancelled) return
        /**
         * ⛔ 401/403 IS THE SERVER REFUSING THIS SESSION — CLEAR. Everything else means we could not
         * ASK, so the last answer we have is still the best one we have and we keep it.
         *
         * ⚠️ The route itself answers 200 `{ user: null }` for a guest and never 401s — but the
         * route is not the only thing that can reply. Cloudflare, the load balancer or a WAF rule
         * sits in front of it and can, and treating one of those as "just a blip" would keep owner
         * controls alive on a session that has already been refused. Two reviewers made this exact
         * point; the earlier version of this branch asserted the 401 could not happen, which was
         * true of the handler and not of the path in front of it.
         */
        if (e?.status === 401 || e?.status === 403) setIdentity(null)
      })
    return () => { cancelled = true }
  }, [user])

  // One-time onboarding gate: a signed-in user who hasn't picked individual vs
  // business is sent to /onboard (covers every sign-in method). We wait for the
  // identity fetch so we never bounce on a not-yet-loaded null, and we never
  // intercept the onboarding or auth-callback routes themselves.
  useEffect(() => {
    if (!user || !identityLoaded || accountType) return
    // ⚠️ THE EXEMPTION LIST LIVES IN src/lib/onboarding-gate.ts, WITH ITS REASONS AND ITS TESTS.
    // It is not inlined here because each entry is a defect that already happened — /signin
    // double-redirecting, and /post silently deleting people's first listing by unmounting the
    // draft-first wizard (and its in-memory photos) the instant in-dialog sign-in landed.
    // onboarding-gate.test.ts pins all of them, including that /post's exemption stays EXACT
    // and never widens to a look-alike route.
    if (!mayGateOnboarding(pathname)) return
    // Preserve the query string so the page we bounce from is restored intact.
    const here = pathname + (typeof window !== 'undefined' ? window.location.search : '')
    router.replace(`/onboard?next=${encodeURIComponent(here)}`)
  }, [user, identityLoaded, accountType, pathname, router])

  /**
   * UX3 J1 — A SIGN-IN THAT FOLLOWS A GATE'S METHOD WITHIN THE HOUR IS THAT GATE'S COMPLETION, counted
   * once on this device (signin-gates.ts spends the record). Every tab that sees the session asks; the
   * first one spends it.
   */
  useEffect(() => { if (user) settleGateSignIn() }, [user])

  /**
   * UX3 J5 — A CHAT OR OFFER STARTED FROM A CARD FINISHES ON ITS LISTING. A card has no composer, so a
   * guest who signed in from a card's quick action IN PLACE (the code in the popup, or /onboard handing
   * back to the feed) is taken to that listing once, where ContactComposer honours the intent: the
   * opener ready to send, or the offer with its amount — never sent by itself. The Google round trip
   * needs none of this: its `next` already is the listing. Only an ARMED intent (signed in inside its own
   * popup) moves anyone, and only once (`routed`).
   */
  useEffect(() => {
    if (!user || !identityLoaded || !accountType) return
    if (!pathname || /^\/(signin|auth|onboard)(\/|$)/.test(pathname)) return
    const it = readIntent()
    // `away` = asked from a card / row / video, finished on the listing: never a gate on that page itself.
    if (!it || (it.kind !== 'chat' && it.kind !== 'offer') || !it.armed || !it.away || it.routed) return
    if (pathnameOf(it.path) === pathname) return
    markIntentRouted(it.nonce)
    router.push(it.path)
  }, [user, identityLoaded, accountType, pathname, router])

  const signOut = useCallback(async (opts?: { scope?: 'global' | 'local' }) => {
    // ⛔ FIRST, AND ITS ANNOUNCEMENT IS SYNCHRONOUS: every undo window open in this tab (a deleted
    // conversation or listing, an offer answer) sends its write NOW, while the session cookie is still this
    // account's — and the session stays until those writes have answered (capped; a second sign-out waits
    // for the first one's). Later they would go out signed out, or as the next account
    // (src/lib/api/acting-account.ts).
    await flushBeforeSignOut()
    // Tear down Web Push FIRST so a shared device never keeps delivering the
    // previous user's reminders to the next person who signs in here.
    try {
      if ('serviceWorker' in navigator) {
        const reg = await navigator.serviceWorker.getRegistration()
        const sub = await reg?.pushManager.getSubscription()
        if (sub) {
          await fetch('/api/push/unsubscribe', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ endpoint: sub.endpoint }) }).catch(() => {})
          await sub.unsubscribe().catch(() => {})
        }
      }
    } catch { /* push not supported / no reg — nothing to tear down */ }

    const { createSupabaseBrowser } = await import('@/lib/supabase/browser')
    const auth = createSupabaseBrowser().auth
    // Where this session ends from (src/lib/sign-out-note.ts). Reading the token is instant unless it is due a refresh on a bad connection:
    // then the sign-out goes ahead without the note after a second.
    await Promise.race([
      auth.getSession().then(({ data }) => noteSigningOut(data.session?.access_token)).catch(() => {}),
      new Promise((resolve) => setTimeout(resolve, 1_000)),
    ])
    // `=== 'global'` only: a caller that hands `signOut` straight to an onClick passes a click event here, which must
    // mean the default. supabase-js's OWN default is global, so this always says which.
    const { error } = await auth.signOut({ scope: opts?.scope === 'global' ? 'global' : 'local' })
    setUser(null)
    setIdentity(null)
    // Clear the per-account device data (inbox + thread caches, saved, dashboard, notifications, the
    // AI chat, the /post and teacher drafts, the removed rental basket's leftovers) so the next account on
    // this device starts clean. ⛔ THE KEY LIST LIVES IN src/lib/sign-out-storage.ts, held to each
    // owner's source by its test: this used to remove `eno-convos` / `eno-thr:*` long after the chat
    // caches had moved to `eno-convos-v2` / `eno-thr2:*`, so the inbox survived every sign-out.
    // The unpublished /post draft is text in localStorage AND photos in IndexedDB. Both outlive a
    // closed tab for DRAFT_TTL_MS on purpose (they must survive the Google sign-in redirect), so
    // without this the next person to open /post on a shared device got the previous seller's draft
    // back, photos included. Lazy: the modules are only needed at sign-out, not in every page's bundle.
    clearAccountDeviceStorage()
    void import('@/lib/post-draft-photos').then((m) => m.clearDraftPhotos()).catch(() => {})
    // ⛔ "ALL DEVICES" MUST NOT LOOK DONE WHEN IT WAS NOT, AND THIS IS LAST ON PURPOSE. When the server refuses, supabase-js (auth-js 2.111
    // `_signOut`) STILL removes this browser's session and returns `{ error }`, measured in a real browser: so this device is signed
    // out and must be cleaned like any other, and what failed is the OTHER devices, which only the caller can tell the person.
    if (error && opts?.scope === 'global') throw new OtherDevicesNotSignedOut()
  }, [])

  /**
   * The user just chose their account type. Writes it into the stamp, ALWAYS for the user signed in
   * now — patching a held answer when it is theirs, minting one when it is not or when none exists.
   *
   * ⛔ AN EARLIER COMMENT HERE SAID THE OPPOSITE — that minting would be "asserting an answer we
   * never received", so a null `prev` should do nothing. That is wrong, and it is wrong in the
   * expensive direction: this is not a guess about the server's answer, it is a local mirror of a
   * write the user JUST MADE and that already persisted. Dropping it strands them in the /onboard
   * loop the gate exists to end. The rule and both failure directions live in
   * `stampAccountType` (auth-identity.ts), which is where the tests are.
   */
  /**
   * ⚠️ MINTS A STAMP IF THERE ISN'T ONE. Patching `prev` alone silently DROPPED the user's choice
   * whenever the identity fetch was still in flight or had failed — and the dropped write is the
   * one that tells the onboarding gate to stop redirecting, so the user bounces back to /onboard
   * forever. Reviewer-caught. `sellerId: null` is honest here: onboarding precedes any storefront,
   * and the next /api/me overwrites it either way.
   */
  const markOnboarded = useCallback((type: string) => {
    if (!user) return
    localWrites.current += 1
    setIdentity((prev) => stampAccountType(prev, user.id, type))
  }, [user])
  // ⚠️ BOOTS THE CLIENT AS IT OPENS. The dialog's own `getSupabase()` creates the singleton, but
  // only THIS provider holds the onAuthStateChange listener that closes the modal and redirects
  // after a verifyOtp (sign-in-form.tsx says so in both OTP handlers) — so the listener has to
  // exist before the code is typed, not after.
  // Sticky: flipped true on the first open and never back. See the render note below — it is what
  // lets the dialog's declared exit animation actually run, without loading its chunk up front.
  const [everOpened, setEverOpened] = useState(false)
  /**
   * Open THE popup. UX3: the gate is classified here (signin-gates.ts) and counted as an opening — the
   * timed prompt counts itself — and an ask that carries no `resume` supersedes any pending action, so
   * an earlier gate's intent can never be finished by an unrelated sign-in.
   */
  const openSignIn = useCallback((ctx?: SignInContext | null) => {
    /**
     * ⛔ NOT ON A SHOP'S OWN HOST (sweep, 2026-10-22). The session cookie is host-only and the proxy refuses a shop host's
     * writes, so the in-place popup offered methods that could not finish there: email and password answered "Something
     * went wrong" / "Wrong email or password", Apple and Facebook lost their PKCE verifier, Google landed on eno.vn after
     * a second trip. Sign-in happens on the apex instead — the move proxy.ts's storefront note promised. Every other page
     * path on a shop host already 302s to the apex (proxy.ts), so this is the shop's own `/`.
     */
    const apexSignIn = typeof window === 'undefined' ? null : apexSignInUrlFor(window.location.host, process.env.NEXT_PUBLIC_APP_URL)
    if (apexSignIn) {
      window.location.assign(apexSignIn)
      return
    }
    bootAuth.current?.()
    const c = ctx ?? null
    const gate = classifyGate({
      explicit: c?.gate,
      prompt: !!c?.prompt,
      listing: !!c?.listingTitle,
      pathname: typeof window === 'undefined' ? null : window.location.pathname,
      press: lastPress.current,
      now: Date.now(),
    })
    replacingPrompt(c?.prompt ?? null)
    if (!c?.resume) dropIntent()
    if (gate !== 'timed') noteGateOpen(gate)
    setSignInCtx({ ...(c ?? {}), gate })
    setEverOpened(true)
    setSignInOpen(true)
  }, [])
  // Memoized: opening/closing the sign-in dialog is signInOpen state on THIS
  // provider — without useMemo every useAuth consumer re-rendered on each toggle.
  const value = useMemo(() => ({ user, loading, accountType, sellerId, identityLoaded, signOut, openSignIn, markOnboarded }), [user, loading, accountType, sellerId, identityLoaded, signOut, openSignIn, markOnboarded])

  return (
    <AuthContext.Provider value={value}>
      {children}
      {/**
        * ⛔ `everOpened`, NOT `signInOpen` — AND THE DIFFERENCE IS THE EXIT ANIMATION. Gating on
        * `signInOpen` unmounts the Root on close, so the panel and its full-viewport scrim vanish
        * in a SINGLE FRAME. Measured by rAF-sampling a real Escape press: the panel was present at
        * opacity 1.0 on one frame and gone on the next, and `data-closed` was never observed on the
        * element across 193 sampled frames — so `data-closed:animate-out fade-out-0 zoom-out-95`
        * on dialog.tsx and the scrim's matching fade were declared and never ran.
        * ⚠️ THE ORIGINAL REASON IS PRESERVED: the comment here said "mounted only once opened, so
        * its chunk loads on demand", and that is still true — `everOpened` starts false, so nothing
        * loads until the first open. It only stops the component being TORN DOWN afterwards.
        * ⛔ Do not "simplify" this back to `{signInOpen && …}`: it looks equivalent, costs nothing
        * visible on open, and silently deletes every close animation in the dialog.
        */}
      {everOpened && (
        <SignInDialog
          open={signInOpen}
          /**
           * ⚠️ THE CONTEXT OUTLIVES THE CLOSE, ON PURPOSE. It used to be cleared here, in the same commit
           * that starts the exit animation — so the card's listing header or note blinked back to the
           * generic card for the 100ms it was fading out, and the join presentation would have jumped
           * from a bottom sheet to a centred card mid-exit. Every way IN sets it afresh instead:
           * `openSignIn(ctx)` writes it (null when none) and `eno:require-signin` clears it.
           * A close the VISITOR made (×, Esc, backdrop) is the prompt's dismissal.
           */
          onOpenChange={(o) => {
            setSignInOpen(o)
            if (!o) {
              // Closed by the visitor without signing in: the gate's pending action goes with it (J5).
              if (signInCtx?.resume) dropIntent(signInCtx.resume.nonce)
              signInCtx?.prompt?.onDismiss?.()
              signInCtx?.onDismiss?.()
            }
          }}
          listingTitle={signInCtx?.listingTitle}
          listingImage={signInCtx?.listingImage}
          sellerName={signInCtx?.sellerName}
          note={signInCtx?.note}
          publish={signInCtx?.publish}
          prompt={signInCtx?.prompt}
          gate={signInCtx?.gate}
          resume={signInCtx?.resume ?? null}
          emailLead={signInCtx?.emailLead}
          finalFocus={signInCtx?.finalFocus}
        />
      )}
    </AuthContext.Provider>
  )
}

export function useAuth() {
  const ctx = useContext(AuthContext)
  if (!ctx) throw new Error('useAuth must be used within an AuthProvider')
  return ctx
}

/** The auth context, or null outside an AuthProvider — for providers that tests mount on their own (FavoritesProvider). */
export function useAuthMaybe() {
  return useContext(AuthContext) ?? null
}

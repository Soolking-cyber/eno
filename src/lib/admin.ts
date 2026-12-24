import { cache } from 'react'
import { isAuthApiError, isAuthSessionMissingError } from '@supabase/supabase-js'
import { createSupabaseServer } from '@/lib/supabase/server'
import { after } from 'next/server'
import { headers } from 'next/headers'
import { db } from '@/lib/db'
import { ensureProfile } from '@/lib/profile'
import { recordPhoneVerified, BASE_SCORE, PHONE_VERIFIED_BONUS } from '@/lib/trust'
import type { Profile } from '@/generated/prisma/client'
import { normalizePhone } from '@/lib/phone'
import { logError } from '@/lib/log'
import { isAppleLinked } from '@/lib/apple-signin'
import { isFacebookLinked } from '@/lib/facebook-signin'
import { phoneConfirmationTrusted } from '@/lib/auth-policy'
import { noteSession } from '@/lib/sign-in-record'

/**
 * Comma-separated allowlist from ADMIN_EMAILS (server-only env).
 * ⛔ CHANGED IT? Re-run infra/vn-node/apply-facebook-signin.sh once "Continue with Facebook" is on: it copies this list
 * into the database guard that keeps a Facebook identity off an operator's address (auth.eno_facebook_refused_emails).
 */
export function adminEmails(): string[] {
  return (process.env.ADMIN_EMAILS || '')
    .split(',')
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean)
}

export function isAdminEmail(email: string | null | undefined): boolean {
  if (!email) return false
  return adminEmails().includes(email.toLowerCase())
}

/**
 * Server-side admin gate. Reads the Supabase session from cookies and checks
 * the verified user's email against ADMIN_EMAILS. Returns the admin email on
 * success, or null. Use in server components and route handlers.
 */
export async function getAdmin(): Promise<string | null> {
  const supabase = await createSupabaseServer()
  const { data } = await supabase.auth.getUser()
  const email = data.user?.email ?? null
  return isAdminEmail(email) ? email!.toLowerCase() : null
}

/**
 * getAdmin() for the native app's staff badges, which signs in with a bearer token and has no cookie. The same gate: the auth server
 * is asked, so a demoted or signed-out admin is refused at once. ⛔ ONLY FOR A ROUTE THAT ANSWERS A NUMBER (the two partner
 * counters): every admin action keeps getAdmin(), so a token alone never opens one.
 */
export async function getAdminForCount(): Promise<string | null> {
  const supabase = await createSupabaseServer()
  const { data } = await supabase.auth.getUser(await bearerToken())
  const email = data.user?.email ?? null
  return isAdminEmail(email) ? email!.toLowerCase() : null
}

/**
 * The caller's AUTH-CONFIRMED phone in canonical +84… form, or null.
 *
 * ⚠️ USE THIS — NOT `Profile.phone`, AND NEVER A NUMBER OUT OF A REQUEST BODY — WHENEVER A PHONE
 * NUMBER IS BEING USED AS PROOF OF IDENTITY.
 *
 * Claiming an unowned "guest" storefront is the case that matters: it re-parents the Seller row and
 * with it every listing, review and rating, it is irreversible (the claim is guarded by
 * `ownerId: null`, so the real owner can never take it back), and it silently redirects future buyer
 * conversations, because conversation creation resolves the seller side from `Seller.ownerId`.
 *
 * src/lib/profile.ts:71-77 has always done this correctly — "Verified phone only (never a self-typed
 * number)" — but two other paths reimplemented the same claim from `body.phone` with no verification
 * at all (the post-wizard's resolve-seller, and POST /api/profile/account-type). `phoneTakenByOther`
 * does not save them: it deliberately ignores unowned sellers, precisely because they are meant to be
 * claimable by whoever VERIFIES the number — so the one guard on the path cannot fire on the row
 * being stolen. Anyone who knew a guest seller's number — which sellers advertise on Facebook and
 * Zalo — could take the storefront.
 *
 * `Profile.phone` is NOT an acceptable substitute: PATCH /api/profile lets a user write that column
 * without an OTP, so trusting it would just move the same hole one table across.
 */
export async function getVerifiedPhone(): Promise<string | null> {
  try {
    const supabase = await createSupabaseServer()
    const { data } = await supabase.auth.getUser(await bearerToken())
    const u = data.user
    // Supabase stores a confirmed phone on user.phone (E164, no '+'); phone_confirmed_at is the
    // proof — but only one eno's own phone flow could have produced (phoneConfirmationTrusted).
    // Normalized identically to Seller.phone so the comparison is apples-to-apples.
    return u?.phone && phoneConfirmationTrusted(u.phone_confirmed_at) ? normalizePhone(u.phone) : null
  } catch {
    return null
  }
}

/**
 * The current authenticated user's app Profile (provisioning it on first call if
 * needed), or null if not signed in. Uses getUser() (JWT-revalidated). Use in
 * server components / route handlers that need the app account.
 */
export async function getCurrentProfile(): Promise<Profile | null> {
  const supabase = await createSupabaseServer()
  const { data } = await supabase.auth.getUser(await bearerToken())
  if (!data.user) return null
  // Lazily provision so a user who signed up before this existed still gets one.
  const existing = await db.profile.findUnique({ where: { id: data.user.id } })
  if (!existing) return ensureProfile(data.user)

  // ensureProfile credits the phone-verified gate (V +10) only at FIRST creation. A phone
  // verified later — or not yet confirmed at that first call (common for phone-OTP) —
  // would otherwise never get it, leaving a verified user stuck at the 60 base floor.
  // Credit it here: idempotent (recordPhoneVerified no-ops if already applied), only for
  // an auth-CONFIRMED phone (never a self-typed business number), only while the score is
  // still below the post-credit baseline (so credited accounts don't re-check), and after
  // the response flushes (zero added latency).
  if (phoneConfirmationTrusted(data.user.phone_confirmed_at) && existing.trustScore < BASE_SCORE + PHONE_VERIFIED_BONUS) {
    try { after(() => recordPhoneVerified(existing.id).catch((e) => logError(e, { op: 'admin.recordPhoneVerified' }))) } catch { /* no request scope */ }
  }

  // Presence heartbeat (powers the coarse "Active today/this week" bucket — see
  // src/lib/last-seen.ts). Rides this call because it already reads the row; NEVER
  // add it to getCurrentProfileId (hot messaging path, deliberately zero DB) or
  // proxy.ts (edge, no Prisma). The in-row check is only a cheap pre-filter — a
  // page load fans out parallel requests that all see the same stale value, so the
  // WRITE itself re-checks the throttle in its WHERE (updateMany): concurrent
  // stragglers match zero rows instead of stacking redundant updates. after() defers
  // past the response; fire-and-forget.
  const HEARTBEAT_MS = 5 * 60_000
  if (!existing.lastSeenAt || Date.now() - existing.lastSeenAt.getTime() > HEARTBEAT_MS) {
    try {
      after(() =>
        db.profile.updateMany({
          where: {
            id: existing.id,
            OR: [{ lastSeenAt: null }, { lastSeenAt: { lt: new Date(Date.now() - HEARTBEAT_MS) } }],
          },
          data: { lastSeenAt: new Date() },
        }).catch((e) => logError(e, { op: 'presence.heartbeat' })),
      )
    } catch { /* no request scope */ }
  }
  return existing
}

/** The auth-server STATUSES that mean "this token is no good": an invalid or expired JWT, a refused session. */
const TOKEN_REFUSED_STATUSES = new Set([401, 403])
/**
 * …and the explicit auth-js error CODES that say the session itself is gone, whatever status carries them.
 * ⛔ NOT `refresh_token_already_used`: that is the refresh-rotation race (two tabs refreshing at once), where
 * the session may be perfectly good — a 400 like it must read 'unavailable', never "your session expired".
 */
const SESSION_GONE_CODES = new Set(['session_not_found', 'session_expired', 'bad_jwt', 'refresh_token_not_found', 'user_not_found', 'no_authorization'])

/** getUser() found nobody: is that the auth server's answer (true), or could it not be asked (false)? */
export function sessionRefused(error: unknown): boolean {
  if (!error || isAuthSessionMissingError(error)) return true
  return isAuthApiError(error) &&
    (TOKEN_REFUSED_STATUSES.has(error.status) || (!!error.code && SESSION_GONE_CODES.has(error.code)))
}

/**
 * WHY `getCurrentProfile()` CAME BACK NULL — the one distinction it discards (it ignores getUser()'s error).
 *   · 'none'        — there is no session to resolve: no cookie / bearer at all, or the auth server REFUSED
 *                     the token — a 401/403, or an explicit session-gone code (SESSION_GONE_CODES: session not
 *                     found or expired, a bad JWT, an unknown refresh token, a deleted user). "Sign in again"
 *                     is the truth.
 *   · 'unavailable' — everything else: the auth server could not be ASKED (a network failure, a 5xx), it
 *                     asked us to slow down (429) or timed out (408), a 400 such as the refresh-rotation race
 *                     (refresh_token_already_used), or a second look finds the session after all. The session may be perfectly good; answering 401 there told a signed-in
 *                     person their session had expired over a blip, and the page's only offer was a full
 *                     sign-out they did not need. The caller should answer 503 (retry).
 * ⚠️ IT ASKS THE AUTH SERVER AGAIN, so call it ONLY on the failure path, after getCurrentProfile() returned
 * null — never on every request.
 */
export async function missingProfileReason(): Promise<'none' | 'unavailable'> {
  try {
    const supabase = await createSupabaseServer()
    const { data, error } = await supabase.auth.getUser(await bearerToken())
    if (data.user) return 'unavailable' // the first look's miss was transient: retrying will work
    return sessionRefused(error) ? 'none' : 'unavailable'
  } catch {
    return 'unavailable'
  }
}

/**
 * The current user's id (== Profile.id == auth.users.id), verified LOCALLY from
 * the JWT via getClaims() — NO network round-trip to the auth server and NO DB
 * hit. The project uses asymmetric (ES256) signing keys, so getClaims verifies
 * the signature with cached JWKS; a forged/tampered/expired/absent token all
 * fail-closed to null. Use on HOT messaging read/write paths that only need the
 * user id for participant checks.
 *
 * Trade-off vs getUser(): server-side revocation/ban takes effect at token
 * expiry (~1h) instead of instantly — acceptable for participant-gated 2-party
 * messaging, NOT for admin powers. Does NOT provision a Profile: use
 * getCurrentProfile() where the row must exist (admin, /api/me, account page,
 * conversation create / FK targets).
 */
/** Native-shell Phase 2 · M2: an explicit `Authorization: Bearer <supabase jwt>` is
 *  accepted alongside the cookie session — same JWKS verification, purely additive.
 *  This is what lets LOCAL shell pages (a different origin, no cookies) call the
 *  APIs. Absent header ⇒ the cookie path, byte-identical to before. */
async function bearerToken(): Promise<string | undefined> {
  try {
    const h = (await headers()).get('authorization')
    return h?.startsWith('Bearer ') ? h.slice(7) : undefined
  } catch {
    return undefined
  }
}

/**
 * The caller's verified JWT claims, resolved ONCE PER REQUEST.
 *
 * ⚠️ `cache()` IS NOT AN OPTIMISATION HERE, IT IS WHAT MAKES A SECOND READER FREE. Two callers now
 * want claims on the same request — `getCurrentProfileId()` for the id and
 * `isCurrentUserAdminByClaims()` for the email — and /api/notifications runs both, on a route polled
 * every 45s by every signed-in tab. React's per-request cache collapses them to one verification.
 * ⛔ AND IT IS THE INSURANCE FOR A KEY-TYPE CHANGE. `getClaims()` verifies locally only while the
 * project signs ASYMMETRICALLY; the SDK's own fallback is "if symmetric algorithm or WebCrypto is
 * unavailable, fall back to getUser()" — a call to the auth server. Measured 2026-09-18, this
 * project's JWKS serves an ES256 key, so verification is local today and the claim in
 * `isCurrentUserAdminByClaims()` holds. If anyone ever moves it back to an HS256 shared secret, this
 * dedupe is the difference between one round trip on that poll and two. A reviewer raised the
 * mechanism; the key type is what settles the cost, so both are written down.
 * ⚠️ IT MEMOISES `null` TOO, FOR THE WHOLE REQUEST. A request that MUTATES its own session — OTP
 * verify, a refresh, sign-out — and then asks again gets the answer from before the mutation, where
 * each call used to re-verify. Every such route resolves identity once today, so nothing regresses;
 * if one ever needs the post-mutation identity, read the new session directly rather than widening
 * this. A reviewer flagged the semantics change, which is why it is stated rather than implied.
 */
const currentClaims = cache(async (): Promise<Record<string, unknown> | null> => {
  try {
    const supabase = await createSupabaseServer()
    const { data, error } = await supabase.auth.getClaims(await bearerToken())
    const claims = error ? null : ((data?.claims as Record<string, unknown> | undefined) ?? null)
    // The address a session is first seen from (src/lib/sign-in-record.ts): on unless SIGN_IN_RECORD=0, one Set lookup once noted,
    // written after the response, and it never throws.
    if (claims) await noteSession(claims)
    return claims
  } catch {
    return null
  }
})

/** The caller's locally verified claims, for a route that must name the SESSION and not only the account (api/auth/signed-out). Opens no door. */
export async function getCurrentClaims(): Promise<Record<string, unknown> | null> {
  return currentClaims()
}

export async function getCurrentProfileId(): Promise<string | null> {
  const sub = (await currentClaims())?.sub
  return typeof sub === 'string' ? sub : null
}

/**
 * Is the caller an admin, judged from the LOCALLY VERIFIED JWT — no auth-server round trip.
 *
 * ⛔ THIS IS NOT AN ACCESS GATE AND MUST NEVER BECOME ONE. `getAdmin()` above is, and the difference
 * is revocation: it calls `getUser()`, which asks the auth server whether the session is still good,
 * so a demoted or signed-out admin loses access at once. This reads the `email` claim out of a token
 * this server verified against cached JWKS — signed by the same authority, but valid until it
 * expires. **Use it only where the answer changes a NUMBER, never where it opens a door.**
 *
 * ⚠️ IT EXISTS BECAUSE OF ONE CALLER'S COST, WHICH IS WORTH KNOWING BEFORE ADDING A SECOND.
 * `/api/notifications` is polled every 45s by every signed-in tab and deliberately runs in
 * `auth: 'userId'` mode precisely so it verifies the JWT locally and touches no network (the
 * handler wrapper spells this out). It needs admin-ness only to decide whether the support desk's
 * unread belongs in the badge total — a count. Reaching for `getAdmin()` there would put an
 * auth-server round trip on the app's most frequent request to answer a question about a number.
 */
export async function isCurrentUserAdminByClaims(): Promise<boolean> {
  const email = (await currentClaims())?.email
  return typeof email === 'string' && isAdminEmail(email)
}

/**
 * Does the caller's account carry an Apple identity? Read from `app_metadata` in the LOCALLY verified JWT (the
 * providers GoTrue stamped on the token), so it costs no auth-server round trip.
 * ⛔ THE SAME RULE AS ABOVE: it may only ever REMOVE something — today the email hash from a Meta conversion
 * event (Sign in with Apple D14, src/lib/meta-capi.ts) — never open a door. So NO VERIFIED CLAIMS ANSWER TRUE
 * (commit gate round 2, O5): "cannot tell" removes the hash too, rather than sending it for an account that is linked.
 */
export async function isCurrentUserAppleLinkedByClaims(): Promise<boolean> {
  const claims = await currentClaims()
  return claims ? isAppleLinked(claims.app_metadata) : true
}

/**
 * Does the caller's account carry a Facebook identity? The same locally verified claims and the same rule as the Apple
 * question above: it only REMOVES something — the email from a TikTok event (Meta's Platform Terms: an email Facebook
 * gave us is not passed to another ad network) — so no verified claims answer TRUE.
 */
export async function isCurrentUserFacebookLinkedByClaims(): Promise<boolean> {
  const claims = await currentClaims()
  return claims ? isFacebookLinked(claims.app_metadata) : true
}

/**
 * What the caller's LOCALLY verified token says that bears on Sign in with Apple: its subject, whether its
 * app_metadata names Apple, and its email claim — or null without verified claims. For the self-service deletion
 * (src/app/api/account/delete): they can only ADD the "remove eno in your Apple Account" notice, and a REPEATED request
 * uses the subject to find the account the first one already erased — never to act on one.
 */
export async function currentAppleClaims(): Promise<{ id: string; appleLinked: boolean; email: string | null } | null> {
  const claims = await currentClaims()
  if (!claims || typeof claims.sub !== 'string' || !claims.sub) return null
  return { id: claims.sub, appleLinked: isAppleLinked(claims.app_metadata), email: typeof claims.email === 'string' ? claims.email : null }
}

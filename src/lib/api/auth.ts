import 'server-only'
import { grantEligible, GRANT_MAX_AGE_SECONDS } from '@/lib/api/oauth-grant'
import { clientIp } from '@/lib/client-ip'
import crypto from 'crypto'
import { db } from '@/lib/db'
import { rateLimit, type RateLimitSnapshot } from '@/lib/ratelimit'
import { verifyAccessToken, looksLikeAccessToken } from '@/lib/api/oauth'
import { logError } from '@/lib/log'
import { LISTING_REMOVED } from '@/lib/listing-removed'

// ── /api/v1 machine authentication ───────────────────────────────────────────────
// The ONLY authn for the partner API. Keys are Bearer tokens of the form
// `eno_live_<32+ base62>`; only their sha256 hash is stored (the secret is shown once at
// mint). Resolving a key yields the shop (sellerId) it acts for + its scopes, and applies
// a per-key rate limit. The edge pin exempts /api/v1 precisely because THIS is its guard.

export const API_KEY_RE = /^eno_(live|test)_[A-Za-z0-9]{32,}$/
export const API_RATE_PER_MIN = 600
/**
 * The window those 600 requests are counted over, in seconds, as a NUMBER.
 * ⚠️ Exported so `/api/v1/status` can publish the authenticated budget without retyping it. That
 * endpoint had `window_seconds: 60` hardcoded beside the imported limit, which meant a change to
 * the window here would have left the one document whose job is to state the budget confidently
 * stating the old one. The `'1 m'` string below is what `rateLimit()` actually parses; this is its
 * value in the unit the RFC headers and the status document use. Keep them in step.
 */
export const API_RATE_WINDOW_SEC = 60

/**
 * What an UNAUTHENTICATED caller gets. Far below API_RATE_PER_MIN: this budget exists to bound
 * key-probing and to give an anonymous client an honest number, not to serve real traffic.
 *
 * ⚠️ 240, NOT 60, AND CGNAT IS WHY. This bucket is keyed by IP, and Vietnamese mobile ISPs put
 * thousands of subscribers behind one egress address — codex flagged that a tight per-IP budget
 * punishes a shared NAT rather than an attacker. It also changes the anonymous contract from
 * always-401 to sometimes-429, which a caller branching on `unauthorized` would not expect. 240/min
 * is still four orders of magnitude below what a probe wants and generous enough that a real client
 * behind a shared address never sees it.
 */
export const ANON_RATE_PER_MIN = 240

export function hashApiKey(raw: string): string {
  return crypto.createHash('sha256').update(raw).digest('hex')
}

// Mint a fresh key: returns the FULL secret (return to the user ONCE) + the parts to
// persist (prefix for display, hash for lookup).
/**
 * ⛔ THE BODY IS DRAWN FROM THE ACCEPTED ALPHABET, NOT STRIPPED DOWN TO IT. The previous version
 * took 24 random bytes (32 base64url characters) and REMOVED every `-` and `_` — so whenever the
 * encoding produced one, the body came out shorter than the 32 characters `API_KEY_RE` requires,
 * and the key the seller had just copied was rejected by every authenticated call. That is not
 * rare: P(no `-`/`_` in 32 base64url chars) = (62/64)^32 ≈ 36%, so roughly two keys in three were
 * dead on arrival (a 10,000-key sample in the 2026-09-05 review rejected 6,315). Keys are shown
 * once and stored hashed, so an invalid one cannot be repaired — only replaced.
 *
 * Rejection sampling: each byte is used only when it falls inside 62 × 4 = 248, so every
 * alphabet character is equally likely (a bare `% 62` would bias the first eight). 32 characters
 * of base-62 ≈ 190 bits.
 */
const KEY_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789'
export const API_KEY_BODY_LENGTH = 32
export function generateApiKey(env: 'live' | 'test' = 'live', random: (n: number) => Buffer = crypto.randomBytes): { secret: string; prefix: string; hashedKey: string } {
  let body = ''
  // Bounded: a broken `random` that only ever yields rejected bytes must fail loudly, not spin.
  for (let round = 0; body.length < API_KEY_BODY_LENGTH; round++) {
    if (round >= 64) throw new Error('api_key_generator_entropy_exhausted')
    for (const b of random(API_KEY_BODY_LENGTH)) {
      if (b >= 248) continue
      body += KEY_ALPHABET[b % 62]
      if (body.length === API_KEY_BODY_LENGTH) break
    }
  }
  const secret = `eno_${env}_${body}`
  // ⚠️ THE GENERATOR AND THE VALIDATOR ARE THE SAME CONTRACT. A key this function returns that
  // `API_KEY_RE` would refuse is a bug in one of them, and it must never reach a seller.
  if (!API_KEY_RE.test(secret)) throw new Error('api_key_generator_contract_violated')
  return { secret, prefix: secret.slice(0, 16), hashedKey: hashApiKey(secret) }
}

export type ApiAuth = { keyId: string; sellerId: string; profileId: string; scopes: Set<string> }
export type ApiAuthResult =
  | { ok: true; auth: ApiAuth; rate: RateLimitSnapshot }
  /**
   * ⚠️ `rate` IS OPTIONAL ON THE FAILURE SIDE BECAUSE MOST FAILURES HAPPEN BEFORE THE LIMITER.
   * A missing/malformed key is rejected without ever counting against a bucket, so there is no
   * honest budget to report — and inventing one (`limit=600, remaining=600`) would advertise a
   * quota to an unauthenticated caller. The 429 branches DO carry it: that is the one response
   * a self-throttling client most needs the numbers and `Retry-After` on, and until 2026-08-23
   * it was the only /api/v1 response that shipped none of them.
   */
  | { ok: false; status: number; code: string; message: string; rate?: RateLimitSnapshot; challenge?: AuthChallenge }

/**
 * What the refusal's `WWW-Authenticate` says (respond.ts apiAuthError, RFC 6750 §3.1): `invalid_token` when a credential
 * was sent and is bad, expired or revoked; `insufficient_scope` with the scope the call needed. Absent when no credential
 * was sent at all, which per §3.1 carries no error code.
 */
export type AuthChallenge = { error?: 'invalid_token' | 'insufficient_scope'; scope?: string }

/**
 * Resolve + authorize a partner request. Reads the `Authorization: Bearer <key>` header,
 * looks the key up by hash, rejects missing/invalid/revoked keys, enforces `requiredScope`,
 * and applies a per-key sliding-window rate limit (fail-OPEN — a Redis blip must not 500 a
 * partner; abuse stays bounded by revocability + the global breakers). Best-effort touches
 * lastUsedAt. NEVER throws.
 */
export async function resolveApiKey(req: Request, requiredScope?: string, opts: { resource?: string } = {}): Promise<ApiAuthResult> {
  const m = /^Bearer\s+(.+)$/i.exec((req.headers.get('authorization') || '').trim())
  const raw = (m?.[1] || '').trim()

  // OAuth2 access token (JWT from /api/v1/oauth/token). Scopes travel in the token; the key behind it is looked up on
  // every call. Rate-limit keyed by the underlying key id (shared with the key).
  if (raw && looksLikeAccessToken(raw)) {
    const tok = verifyAccessToken(raw, Math.floor(Date.now() / 1000))
    if (!tok) return { ok: false, status: 401, code: 'unauthorized', message: 'Invalid or expired access token.', challenge: { error: 'invalid_token' } }
    // ⛔ AUDIENCE (RFC 8707, MCP authorization): a token issued for one resource is refused at any other — a sign-in
    // token minted for the MCP server is not a REST token. Tokens without `aud` (client_credentials) are unchanged.
    if (tok.aud && tok.aud !== opts.resource) {
      return { ok: false, status: 401, code: 'unauthorized', message: 'This access token was issued for another resource.', challenge: { error: 'invalid_token' } }
    }
    // A SIGN-IN token (it carries `aud`) is checked against its grant on EVERY call — not only when it is refreshed — so
    // Disconnect in Dashboard › Developers, the 180-day limit, a suspension, leaving the business tier or losing the
    // shop all end access at once rather than within the token's hour (review 2026-11-13).
    if (tok.aud) {
      let live = false
      try {
        const grant = await db.apiKey.findUnique({ where: { id: tok.keyId }, select: { revokedAt: true, createdAt: true, profileId: true, sellerId: true } })
        if (grant && !grant.revokedAt && grant.createdAt.getTime() / 1000 + GRANT_MAX_AGE_SECONDS > Date.now() / 1000) {
          // A shop grant while its person still has THAT shop; a person-only grant (no shop) while the account may connect.
          live = await grantEligible(grant.profileId, grant.sellerId)
          // Revoked when a call sees it, not merely refused: restoring the account afterwards does not revive it (review).
          // (A change nobody's call or refresh sees in between is caught at the next one, which then revokes.)
          if (!live) await db.apiKey.updateMany({ where: { id: tok.keyId, revokedAt: null }, data: { revokedAt: new Date() } })
        }
      } catch {
        return { ok: false, status: 503, code: 'unavailable', message: 'Authentication is temporarily unavailable.' }
      }
      if (!live) return { ok: false, status: 401, code: 'unauthorized', message: 'This connection has ended. Sign in again.', challenge: { error: 'invalid_token' } }
    } else {
      // A token bought with an API key: it works while its key does.
      let live = false
      try {
        const key = await db.apiKey.findUnique({ where: { id: tok.keyId }, select: { revokedAt: true, sellerId: true } })
        live = !!key && !key.revokedAt && !!key.sellerId
      } catch {
        return { ok: false, status: 503, code: 'unavailable', message: 'Authentication is temporarily unavailable.' }
      }
      if (!live) return { ok: false, status: 401, code: 'unauthorized', message: 'Invalid or expired access token.', challenge: { error: 'invalid_token' } }
    }
    if (requiredScope && !tok.scopes.has(requiredScope)) {
      return { ok: false, status: 403, code: 'insufficient_scope', message: `This token is missing the "${requiredScope}" scope.`, challenge: { error: 'insufficient_scope', scope: requiredScope } }
    }
    const rl = await rateLimit('apiv1', tok.keyId, API_RATE_PER_MIN, '1 m')
    if (!rl.success) return { ok: false, status: 429, code: 'rate_limited', message: 'Rate limit exceeded. Slow down or back off.', rate: rl }
    return { ok: true, auth: { keyId: tok.keyId, sellerId: tok.sellerId, profileId: tok.profileId, scopes: tok.scopes }, rate: rl }
  }

  if (!raw || !API_KEY_RE.test(raw)) {
    /**
     * ⛔ THE ANONYMOUS 401 CARRIES REAL RATE-LIMIT HEADERS, AND IT IS BOTH A FIX AND A GUARD.
     *
     * The fix: the is-agentic audit scored "Rate limit response headers" 1/2 with "documented in
     * OpenAPI spec, but not observed on a live response (API requires authentication)". Every REST
     * endpoint it can reach without a credential rejects HERE, before any bucket was touched, so
     * the headers the spec promises were unobservable — true of every anonymous client, not just
     * an auditor. Now the budget an unauthenticated caller is actually subject to is stated on the
     * response that tells them they need a key.
     *
     * The guard: this path used to be free. An anonymous caller could probe the key space as fast
     * as the network allowed, because the limiter sat behind the credential check it was meant to
     * protect. Keyed by IP, since there is no key to key on.
     *
     * ⚠️ THIS IS NOT THE TOKEN ENDPOINT AND DOES NOT CHANGE IT. `/api/v1/oauth/token` builds its
     * own 401 through `oauthError()` and never reaches this function; the deliberate decision NOT
     * to disclose the credential endpoint's throttle to an anonymous caller (see the openapi
     * comment) is untouched.
     */
    const rl = await rateLimit('apiv1-anon', clientIp(req), ANON_RATE_PER_MIN, '1 m')
    if (!rl.success) {
      return { ok: false, status: 429, code: 'rate_limited', message: 'Too many unauthenticated requests. Slow down.', rate: rl }
    }
    // A credential of the wrong shape is a bad token; no credential at all is no error code (RFC 6750 §3.1).
    return { ok: false, status: 401, code: 'unauthorized', message: 'Missing or malformed API key. Send `Authorization: Bearer eno_live_…`.', rate: rl, challenge: raw ? { error: 'invalid_token' } : undefined }
  }
  let key: { id: string; sellerId: string | null; profileId: string; scopes: string; revokedAt: Date | null } | null = null
  try {
    key = await db.apiKey.findUnique({
      where: { hashedKey: hashApiKey(raw) },
      select: { id: true, sellerId: true, profileId: true, scopes: true, revokedAt: true },
    })
  } catch {
    return { ok: false, status: 503, code: 'unavailable', message: 'Authentication is temporarily unavailable.' }
  }
  // A raw key always has a shop; a row without one is a person-only sign-in grant, whose hash is never a key's anyway.
  if (!key || key.revokedAt || !key.sellerId) {
    /**
     * ⛔ THE SAME LIMITER AS THE MALFORMED PATH, AND CODEX WAS RIGHT THAT WITHOUT IT THE GUARD WAS
     * THEATRE. A real key-space probe does not send garbage — it sends WELL-FORMED `eno_live_…`
     * strings, which sail past `API_KEY_RE`, skip the branch above entirely, and land here after a
     * hash and a database lookup. Throttling only the malformed shape bounds the one attack nobody
     * mounts while leaving the one they do mount free, and the comment above claimed otherwise.
     * Same bucket as the malformed path on purpose: both are "an anonymous caller failing to
     * authenticate", and splitting them would let a prober alternate shapes for double the budget.
     */
    const rl = await rateLimit('apiv1-anon', clientIp(req), ANON_RATE_PER_MIN, '1 m')
    if (!rl.success) {
      return { ok: false, status: 429, code: 'rate_limited', message: 'Too many unauthenticated requests. Slow down.', rate: rl }
    }
    return { ok: false, status: 401, code: 'unauthorized', message: 'Invalid or revoked API key.', rate: rl, challenge: { error: 'invalid_token' } }
  }
  const scopes = new Set(key.scopes.split(/\s+/).filter(Boolean))
  if (requiredScope && !scopes.has(requiredScope)) {
    return { ok: false, status: 403, code: 'insufficient_scope', message: `This key is missing the "${requiredScope}" scope.`, challenge: { error: 'insufficient_scope', scope: requiredScope } }
  }
  // ⛔ strict: FAIL CLOSED. Without it a limiter backend error returns success:true and
  // every API key becomes unlimited for the duration of the outage — the one moment
  // the database is already unhealthy is the worst possible time to remove its only
  // throttle. A partner seeing 429s during an outage retries; an unthrottled partner
  // during an outage is what turns a blip into an incident.
  const rl = await rateLimit('apiv1', key.id, API_RATE_PER_MIN, '1 m', { strict: true })
  if (!rl.success) {
    return { ok: false, status: 429, code: 'rate_limited', message: 'Rate limit exceeded. Slow down or back off.', rate: rl }
  }
  void db.apiKey.update({ where: { id: key.id }, data: { lastUsedAt: new Date() } }).catch((e) => logError(e, { op: 'apiKey.touchLastUsed' }))
  // ⚠️ `rate: rl` — the limiter's own snapshot, not a re-derived `{ limit, remaining }` pair. The
  // reset it carries was measured by the same SQL statement that did the check (see
  // src/lib/ratelimit.ts), and rebuilding the object here is how that field silently gets lost.
  return { ok: true, auth: { keyId: key.id, sellerId: key.sellerId as string, profileId: key.profileId, scopes }, rate: rl }
}

// Confirm a listing belongs to the key's shop — the v1 write/mutate guard (RLS is
// bypassed, so ownership MUST be checked in app code). True iff the listing exists AND its
// sellerId matches; a non-owned/absent id is treated as 404 by the caller (no leak).
export async function listingOwnedBy(listingId: string, sellerId: string): Promise<boolean> {
  const l = await db.listing.findUnique({ where: { id: listingId }, select: { sellerId: true, status: true } }).catch(() => null)
  // ⛔ A tombstone (src/lib/listing-removed.ts) is "not found" to its own shop's API key and MCP client.
  return !!l && l.sellerId === sellerId && l.status !== LISTING_REMOVED
}

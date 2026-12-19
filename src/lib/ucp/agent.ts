import crypto from 'crypto'
import { kv, rateLimit } from '@/lib/ratelimit'
import { safeFetch } from '@/lib/ssrf'
import { readCapped } from '@/lib/core/read-capped'
import { logError } from '@/lib/log'

/**
 * ── WHO IS CALLING: THE `UCP-Agent` HEADER AND THE PLATFORM'S PROFILE (UCP 2026-08-25, checkout REST binding) ──
 *
 * Every checkout request names its platform: `UCP-Agent: profile="https://…"` (an RFC 8941 dictionary), or over MCP
 * `meta["ucp-agent"].profile`. The business MUST fetch and validate that profile (https, no redirects, no special-use
 * addresses, cached ≥ 60 s) and answer with the capability both sides support. What goes wrong has the spec's own code
 * (overview, "Error Codes"): `invalid_profile_url` 400, `profile_unreachable` 424, `profile_malformed` 422 — and only a
 * profile that was read and does not list eno.vn's one checkout version is `capabilities_incompatible`, at HTTP 200: a
 * platform whose server was slow must not be told it can never work here (plan review 2026-12-19).
 *
 * ⛔ AN OUTBOUND FETCH PER UNKNOWN URL IS A LEVER (plan review 2026-11-28): a caller inventing profile URLs could make this
 * server dial out on every request. So the fetch is the repo's SSRF-guarded one (safeFetch: public addresses only, the
 * dialled address pinned against DNS rebinding) with no redirects, 5 s and 64 KB at most; a good answer is cached for an
 * hour and a failure for 60 s; and one address may make this server fetch at most PROFILE_FETCHES_PER_MIN new profiles a minute.
 * ⛔ THE PROFILE IDENTIFIES, IT DOES NOT AUTHENTICATE. Nothing here is privileged (checkout.ts: the session is a quote; the
 * shop pays on eno.vn, signed in), so an unsigned header is accepted as the spec allows.
 */
export const UCP_CHECKOUT = 'dev.ucp.shopping.checkout'
export const CHECKOUT_VERSION = '2026-08-25'

const CACHE_SEC = 3600
const FAIL_CACHE_SEC = 60
const FETCH_TIMEOUT_MS = 5_000
const MAX_PROFILE = 64 * 1024
export const PROFILE_FETCHES_PER_MIN = 10
const PROFILE_FETCHES_ALL_PER_MIN = 120

type ProfileProblem = 'profile_unreachable' | 'profile_malformed' | 'capabilities_incompatible'
const PROBLEM_STATUS: Record<ProfileProblem, number> = { profile_unreachable: 424, profile_malformed: 422, capabilities_incompatible: 200 }
export type AgentCheck =
  | { ok: true; profile: string }
  | { ok: false; code: 'invalid_profile_url' | ProfileProblem; content: string; status: number }
  | { ok: false; code: 'rate_limited'; content: string; status: 429; resetSec: number }

/** The profile URL in a `UCP-Agent` header (`profile="https://…"`), or null when there is none or it is not https. */
export function agentProfileUrl(header: string | null): string | null {
  if (!header) return null
  const m = /(?:^|,)\s*profile\s*=\s*"([^"]{1,2048})"/.exec(header)
  return m ? platformProfileUrl(m[1]) : null
}

/** A platform profile URL as given (the header's, or MCP's `meta["ucp-agent"].profile`), normalised; null when it is not https. */
export function platformProfileUrl(raw: unknown): string | null {
  if (typeof raw !== 'string' || !raw || raw.length > 2048) return null
  try {
    const u = new URL(raw)
    if (u.protocol !== 'https:' || u.username || u.password) return null
    return u.toString()
  } catch {
    return null
  }
}

/** Does this platform profile (schemas/ucp.json platform_schema) support eno.vn's checkout version? */
export function supportsCheckout(doc: unknown): boolean {
  const ucp = (doc as { ucp?: { capabilities?: Record<string, unknown> } } | null)?.ucp
  const entries = ucp?.capabilities?.[UCP_CHECKOUT]
  return Array.isArray(entries) && entries.some((e) => (e as { version?: unknown } | null)?.version === CHECKOUT_VERSION)
}

type Cached = { ok: true } | { ok: false; code: ProfileProblem; reason: string }
const cacheKey = (url: string) => `ucp:agent:${crypto.createHash('sha256').update(url).digest('base64url')}`

async function fetchProfile(url: string): Promise<Cached> {
  try {
    const res = await safeFetch(url, { timeoutMs: FETCH_TIMEOUT_MS, followRedirects: false, headers: { accept: 'application/json' } })
    if (res.status !== 200) { await res.body?.cancel().catch((e) => logError(e, { op: 'ucp.agent.cancel' })); return { ok: false, code: 'profile_unreachable', reason: `the profile answered HTTP ${res.status} (redirects are not followed)` } }
    const buf = await readCapped(res, MAX_PROFILE, 'ucp.agent.read')
    if (!buf) return { ok: false, code: 'profile_malformed', reason: `the profile is larger than ${MAX_PROFILE} bytes` }
    let doc: unknown
    try { doc = JSON.parse(buf.toString('utf8')) } catch { return { ok: false, code: 'profile_malformed', reason: 'the profile is not JSON' } }
    const ucp = (doc as { ucp?: unknown } | null)?.ucp
    if (typeof ucp !== 'object' || ucp === null) return { ok: false, code: 'profile_malformed', reason: 'the profile has no `ucp` object' }
    return supportsCheckout(doc) ? { ok: true } : { ok: false, code: 'capabilities_incompatible', reason: `the profile does not list ${UCP_CHECKOUT} at version ${CHECKOUT_VERSION}` }
  } catch (e) {
    // A refused address (private, special-use), a timeout, a TLS failure: the profile cannot be read.
    logError(e, { op: 'ucp.agent.fetch' })
    return { ok: false, code: 'profile_unreachable', reason: 'the profile could not be fetched' }
  }
}

/** Read and check the calling platform. `ip` bounds the new profiles one address can make this server fetch. */
export async function checkAgent(req: Request, ip: string): Promise<AgentCheck> {
  return checkProfile(agentProfileUrl(req.headers.get('ucp-agent')), ip)
}

/** The same check for a profile URL already read (the MCP binding names it in the arguments, not in a header). */
export async function checkProfile(url: string | null, ip: string): Promise<AgentCheck> {
  if (!url) return { ok: false, code: 'invalid_profile_url', status: 400, content: 'Name your platform\'s UCP profile, an https:// address: the UCP-Agent header (profile="https://…"), or meta["ucp-agent"].profile over MCP.' }
  const key = cacheKey(url)
  let hit = await kv.get<Cached>(key).catch(() => null)
  if (!hit) {
    // Per address AND overall: many addresses minting fresh profile URLs must not turn this server into a fetcher of
    // arbitrary public hosts (commit gate 2026-11-28). The address first: a refused one never spends the shared budget.
    const mine = await rateLimit('ucp-agent-fetch', ip, PROFILE_FETCHES_PER_MIN, '1 m')
    const limit = mine.success ? await rateLimit('ucp-agent-fetch-all', 'all', PROFILE_FETCHES_ALL_PER_MIN, '1 m') : mine
    if (!limit.success) return { ok: false, code: 'rate_limited', status: 429, resetSec: limit.resetSec, content: 'Too many new platform profiles; retry shortly.' }
    hit = await fetchProfile(url)
    // A good profile is kept an hour (so the shared fetch budget is spent on unknown URLs, not on known platforms); a failure
    // only the spec's minimum of 60 s, so one blip does not lock a platform out.
    await kv.set(key, hit, { ex: hit.ok ? CACHE_SEC : FAIL_CACHE_SEC }).catch((e) => logError(e, { op: 'ucp.agent.cache' }))
  }
  if (!hit.ok) {
    // A failure cached by the code before 2026-12-19 carries no code; it lives 60 s.
    const code = hit.code ?? 'profile_unreachable'
    return { ok: false, code, status: PROBLEM_STATUS[code], content: `Checkout needs ${UCP_CHECKOUT} ${CHECKOUT_VERSION}: ${hit.reason}.` }
  }
  return { ok: true, profile: url }
}

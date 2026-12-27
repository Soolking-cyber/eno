import { NextResponse } from 'next/server'
import { route } from '@/lib/api/handler'
import { bodyTooLarge, readJsonCapped } from '@/lib/api/body'
import { clientIp } from '@/lib/client-ip'
import { rateLimit } from '@/lib/ratelimit'
import { logError } from '@/lib/log'
import { SUPABASE_INTERNAL_ORIGIN } from '@/lib/supabase/server-fetch'

/**
 * POST https://sb.eno.vn/auth/v1/verify, ANSWERED HERE. nginx sends that one address to this route (infra/vn-node/nginx/eno.conf,
 * the sb.eno.vn server), so the website, both apps and every older app version pass the same door without a change of theirs.
 *
 * What it adds to GoTrue's own check: attempts are counted per ACCOUNT, whatever address they come from and however often a new
 * code is sent (NIST SP 800-63B-4 §3.2.2 asks for a per-account count that a new code does not reset), and per IP before that.
 *  - ⛔ ONLY address + code. A `token_hash` names no account, so it cannot be counted: refused here. Our own emailed links do not
 *    use this door (/auth/confirm asks the gateway directly, for links we signed).
 *  - ⛔ GoTrue GETS A BODY BUILT HERE, never the caller's bytes. Go reads JSON names case-insensitively and takes the last of two,
 *    so `{"email":"a","Email":"b"}` would be counted for a and checked for b.
 *  - Attempts, not failures: counting before asking leaves no gap for parallel tries. Nobody signs in ten times an hour.
 *  - Full = 429 for that address until the window slides. The way in meanwhile: the emailed link, Google, Apple, Facebook, a password.
 *  - The count is on what was TYPED, whether or not such an account exists, so the 429 says nothing about that.
 * Answers keep GoTrue's shape and the gateway's CORS headers: supabase-js in the browser and the apps read both.
 */
const PER_ACCOUNT = 10
const PER_IP = 60
const TYPES = new Set(['email', 'magiclink', 'signup', 'recovery', 'invite', 'email_change', 'sms', 'phone_change'])
const PHONE_TYPES = new Set(['sms', 'phone_change'])
const PASS_REQUEST = ['apikey', 'authorization', 'x-client-info', 'x-supabase-api-version', 'user-agent']
const PASS_ANSWER = ['content-type', 'x-sb-error-code', 'x-supabase-api-version', 'access-control-allow-origin', 'access-control-allow-credentials', 'access-control-expose-headers', 'vary']

/** nginx moves it here from `Origin` (eno.conf says why). Any page may ask: no cookie is read, as at the gateway before. */
const pageOrigin = (req: Request) => req.headers.get('x-eno-origin')

function refuse(req: Request, status: number, error_code: string, msg: string, retryAfterSec?: number) {
  const res = NextResponse.json({ code: status, error_code, msg }, { status })
  const origin = pageOrigin(req)
  if (origin) {
    res.headers.set('access-control-allow-origin', origin)
    res.headers.set('access-control-allow-credentials', 'true')
    res.headers.set('access-control-expose-headers', '*')
  }
  res.headers.set('vary', 'Origin')
  res.headers.set('cache-control', 'no-store')
  if (retryAfterSec) res.headers.set('retry-after', String(retryAfterSec))
  return res
}

export const POST = route({ auth: 'public' }, async ({ req }) => {
  let body: Record<string, unknown> | null
  try {
    body = await readJsonCapped<Record<string, unknown> | null>(req)
  } catch (e) {
    return bodyTooLarge(e) ?? refuse(req, 400, 'bad_json', 'Could not parse request body as JSON')
  }
  const text = (name: string) => (typeof body?.[name] === 'string' ? (body[name] as string).trim() : '')
  const type = text('type'), token = text('token')
  const byPhone = PHONE_TYPES.has(type)
  const account = byPhone ? text('phone').replace(/\D/g, '') : text('email').toLowerCase()
  if (!TYPES.has(type) || !/^\d{6,10}$/.test(token) || !account || account.length > 254) {
    return refuse(req, 400, 'validation_failed', 'Verify requires an address, its code and a type')
  }

  // The address first: a run over many accounts must not get a fresh budget from each. strict: no limiter, no attempt.
  const ip = await rateLimit('auth-verify-ip', clientIp(req), PER_IP, '15 m', { strict: true })
  if (!ip.success) return refuse(req, 429, 'over_request_rate_limit', 'Request rate limit reached', ip.resetSec)
  const acct = await rateLimit('auth-verify-account', account, PER_ACCOUNT, '1 h', { strict: true })
  if (!acct.success) return refuse(req, 429, 'over_request_rate_limit', 'Request rate limit reached', acct.resetSec)

  // Never the public address: it leads back here.
  if (process.env.SUPABASE_INTERNAL_FETCH !== 'true') return refuse(req, 503, 'unexpected_failure', 'Sign-in is not available here')
  const headers = new Headers({ 'content-type': 'application/json' })
  for (const name of PASS_REQUEST) {
    const value = req.headers.get(name)
    if (value) headers.set(name, value)
  }
  const origin = pageOrigin(req)
  if (origin) headers.set('origin', origin)
  headers.set('x-forwarded-for', clientIp(req)) // GoTrue keeps it with the session
  try {
    const answer = await fetch(`${SUPABASE_INTERNAL_ORIGIN}/auth/v1/verify`, {
      method: 'POST', headers, redirect: 'manual', signal: AbortSignal.timeout(20_000),
      body: JSON.stringify({ type, token, ...(byPhone ? { phone: account } : { email: account }) }),
    })
    const out = new NextResponse(await answer.text(), { status: answer.status })
    for (const name of PASS_ANSWER) {
      const value = answer.headers.get(name)
      if (value) out.headers.set(name, value)
    }
    out.headers.set('cache-control', 'no-store') // it carries a session
    return out
  } catch (e) {
    logError(e, { op: 'auth.verify' })
    return refuse(req, 503, 'unexpected_failure', 'Sign-in did not answer')
  }
})

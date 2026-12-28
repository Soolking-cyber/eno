import { isIP } from 'node:net'
import { cookies } from 'next/headers'
import { isAuthApiError } from '@supabase/supabase-js'
import { getCurrentProfile, sessionRefused } from '@/lib/admin'
import { ApiError, route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { noteSession } from '@/lib/sign-in-record'
import { createSupabaseServer } from '@/lib/supabase/server'

export const dynamic = 'force-dynamic'

/**
 * WHOSE SESSION IS THIS, REFRESHED IF IT MUST BE — for the Rust service, which reads sessions and never refreshes one.
 * It sends the visitor's Cookie header as it came, and the visitor's address in `x-eno-visitor-ip` for the sign-in record
 * (sign-in-record.ts): this request has no edge headers to read it from.
 *
 * For a request of the native app it sends the app's `Authorization: Bearer` header instead, and no cookie: the token is verified and a
 * missing profile made, exactly as getCurrentProfile() does there. A token is never refreshed here, and no cookie is set.
 *
 *  - 200 { userId }        signed in; the profile exists
 *  - 200 { userId: null }  signed out, or the session is over
 *  - 503                   the auth server could not be asked: retry, never "signed out", and no cookie is cleared
 *
 * ⛔ THE CALLER PASSES ON EVERY Set-Cookie, WHATEVER THE STATUS: a refresh may have happened before a later step failed.
 * ⚠️ IT CAN TAKE 30 SECONDS: auth-js keeps trying a refresh that long while the auth server is down. A caller that gives up
 * sooner may lose the cookies of a refresh that succeeded, and with them the session.
 * ⛔ NO TOKEN IN THE BODY. The caller already holds these cookies, and a refreshed session is in the Set-Cookie headers.
 */
export const POST = neverStored(route({ auth: 'internal' }, async ({ req }) => {
  const ip = req.headers.get('x-eno-visitor-ip') ?? ''
  const authorization = req.headers.get('authorization')
  if (!isIP(ip)) throw new ApiError('bad_request', 400)
  if (authorization !== null) {
    // The session helpers read a Bearer token before the cookies, so the two never come together.
    const token = authorization.startsWith('Bearer ') ? authorization.slice(7) : ''
    if (!token || req.headers.has('cookie')) throw new ApiError('bad_request', 400)
    return { userId: await ofToken(token, ip) }
  }

  let held: Parameters<Hold>[0][] = []
  const setHeld = async () => {
    const jar = await cookies()
    for (const { name, value, options } of held.flat()) jar.set(name, value, options)
    held = []
  }
  const supabase = await createSupabaseServer((list) => { held.push(list) })
  const { data, error } = await supabase.auth.getUser().catch(async (e) => { await setHeld(); throw e })
  if (!data.user) {
    // ⛔ auth-js clears an expired session after ANY failed refresh it does not retry: a 429, a 409 for two at once, a proxy's
    // error page. Only an answer about the token itself ends the session; otherwise the clearing is dropped.
    const over = sessionOver(error)
    if (over || held.at(-1)?.some((c) => c.value)) await setHeld()
    if (over) return { userId: null }
    throw new ApiError('session_unavailable', 503)
  }
  await setHeld()
  const profile = await getCurrentProfile()
  if (!profile) throw new ApiError('session_unavailable', 503)
  const { data: verified } = await supabase.auth.getClaims()
  await setHeld() // a token that came within auth-js's 90 seconds since getUser() was refreshed just now
  await noteSession(verified?.claims, ip)
  return { userId: profile.id }
}))

/** The native app's token: whose it is, null when the auth server refused it. getCurrentProfile() reads the same header. */
async function ofToken(token: string, ip: string): Promise<string | null> {
  const supabase = await createSupabaseServer()
  const { data, error } = await supabase.auth.getUser(token)
  if (!data.user) {
    if (sessionRefused(error)) return null
    throw new ApiError('session_unavailable', 503)
  }
  const profile = await getCurrentProfile()
  if (!profile) throw new ApiError('session_unavailable', 503)
  const { data: verified } = await supabase.auth.getClaims(token)
  await noteSession(verified?.claims, ip)
  return profile.id
}

type Hold = NonNullable<Parameters<typeof createSupabaseServer>[0]>

/** The auth server refused this session. A 400 is its answer about the refresh token: unknown, malformed, or used before. */
function sessionOver(error: unknown): boolean {
  return sessionRefused(error) || (isAuthApiError(error) && error.status === 400)
}

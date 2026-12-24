import { isIP } from 'node:net'
import { cookies } from 'next/headers'
import { isAuthApiError, isAuthRetryableFetchError } from '@supabase/supabase-js'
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
  // The session helpers read a Bearer token before the cookies: the caller answers those requests itself.
  if (!isIP(ip) || req.headers.has('authorization')) throw new ApiError('bad_request', 400)

  let held: Parameters<Hold>[0][] = []
  const setHeld = async () => {
    const jar = await cookies()
    for (const { name, value, options } of held.flat()) jar.set(name, value, options)
    held = []
  }
  const supabase = await createSupabaseServer((list) => { held.push(list) })
  const { data, error } = await supabase.auth.getUser().catch(async (e) => { await setHeld(); throw e })
  // ⛔ auth-js clears an expired session on ANY refused refresh, a 429 or a 500 too: those say nothing about the session.
  const cleared = !!held.at(-1)?.every((c) => !c.value)
  const notAsked = couldNotAsk(error)
  if (!(cleared && notAsked)) await setHeld()
  if (!data.user) {
    if (!notAsked && (cleared || sessionRefused(error))) return { userId: null }
    throw new ApiError('session_unavailable', 503)
  }
  const profile = await getCurrentProfile()
  if (!profile) throw new ApiError('session_unavailable', 503)
  const { data: verified } = await supabase.auth.getClaims()
  await noteSession(verified?.claims, ip)
  return { userId: profile.id }
}))

type Hold = NonNullable<Parameters<typeof createSupabaseServer>[0]>

function couldNotAsk(error: unknown): boolean {
  return isAuthRetryableFetchError(error) || (isAuthApiError(error) && (error.status === 429 || error.status === 408 || error.status >= 500))
}

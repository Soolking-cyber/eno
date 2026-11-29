import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { logError } from '@/lib/log'
import { IS_SERVICES } from '@/lib/edition'
import { ODP_MEDIA, OdpError, problem } from './service'

/**
 * The ODP routes' shared door (src/lib/odp/service.ts has the protocol): eno.vn's edition only; per-address and global
 * limits (the MCP search server's); `Accept` honoured — a request that accepts neither `application/odp+json` nor a
 * wildcard is 406; answers in `application/odp+json`, errors as Problem Details in `application/problem+json`; English
 * (`Content-Language: en`); cacheable as ODP asks (HTTP cache directives are authoritative). Nothing here is private.
 */
// One list request reads at most two search pages (service.ts PAGE_ROWS_MAX): per address kept below the MCP search's 300.
const PER_IP_PER_MIN = 120
const GLOBAL_PER_MIN = 2400
const CORS = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Methods': 'GET, OPTIONS', 'Access-Control-Allow-Headers': 'Accept, Accept-Language, If-None-Match' }

// `application/json` too: ODP is JSON, and generic agents and checkers ask for it (commit gate 2026-11-29).
const accepts = (accept: string | null) => !accept || /application\/odp\+json|application\/json|application\/\*|\*\/\*/i.test(accept)

export async function odpGet(req: Request, maxAgeSec: number, run: (url: URL) => Promise<object | null>): Promise<Response> {
  const fail = (status: number, code: string, title: string, extra: Record<string, string> = {}, invalid?: OdpError['invalid']) =>
    Response.json(problem(status, code, title, undefined, invalid), { status, headers: { 'content-type': 'application/problem+json', 'cache-control': 'no-store', ...CORS, ...extra } })
  if (IS_SERVICES) return fail(404, 'NOT_FOUND', 'No ODP Service here.')
  if (!accepts(req.headers.get('accept'))) return fail(406, 'NOT_ACCEPTABLE', `This Service answers in ${ODP_MEDIA}.`)
  try {
    const ip = clientIp(req)
    const [one, all] = await Promise.all([rateLimit('odp-ip', ip, PER_IP_PER_MIN, '1 m'), rateLimit('odp-global', 'all', GLOBAL_PER_MIN, '1 m')])
    if (!one.success || !all.success) return fail(429, 'RATE_LIMITED', 'Too many requests; retry shortly.', { 'Retry-After': String((one.success ? all : one).resetSec) })
    const body = await run(new URL(req.url))
    if (!body) return fail(404, 'NOT_FOUND', 'No such Offering.')
    return new Response(JSON.stringify(body), {
      // `Vary: Accept`: a cache must not hand a 406 or this body to a request that negotiated differently.
      headers: { 'content-type': ODP_MEDIA, 'cache-control': `public, max-age=${maxAgeSec}`, 'content-language': 'en', vary: 'Accept', ...CORS },
    })
  } catch (e) {
    if (e instanceof OdpError) return fail(e.status, e.code, e.message, {}, e.invalid)
    logError(e, { op: 'odp.get' })
    return fail(500, 'INTERNAL_ERROR', 'Something went wrong on our side; retry.')
  }
}

export const odpOptions = () => new Response(null, { status: 204, headers: CORS })

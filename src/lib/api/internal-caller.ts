import 'server-only'
import { timingSafeEqual } from 'node:crypto'

/**
 * WHO MAY CALL /api/internal/*: the Rust service on this machine, and nobody else. Used by route()'s `auth: 'internal'`.
 *
 * Every test must pass, and a refusal never says which one failed:
 *  - ENO_INTERNAL_SECRET is set (32 characters or more) and `x-eno-internal` equals it. Unset = closed.
 *  - Nothing on the request says it came through the public proxy.
 *  - The Host is one only this machine uses: nginx always passes the public name on (proxy-params.conf `Host $host`).
 *
 * ⛔ NOT `Authorization: Bearer`: admin.ts reads that header as the VISITOR's own token and sends it to the auth server.
 * ⚠️ `x-forwarded-for` IS NOT A MARK: Next itself adds it, with host, port and proto, to every request that has none
 * (next/dist/server/base-server.js). Its proto is `http` on a plain socket; nginx always writes `https`.
 */
export const INTERNAL_SECRET_HEADER = 'x-eno-internal'
const MIN_SECRET_LENGTH = 32

/** nginx sets the first on every request it passes on; Cloudflare adds the others. */
const PUBLIC_MARKS = ['x-real-ip', 'x-eno-edge', 'cf-connecting-ip', 'cf-ray', 'cf-visitor', 'cdn-loop']
/** Loopback, and the app container's two names on the Docker network (infra/vn-node/apps.compose.yml). */
const INTERNAL_HOST = /^(?:localhost|127\.0\.0\.1|\[::1\]|eno-vn|eno-vn-app)(?::\d{1,5})?$/

function cameThroughPublicProxy(h: Headers): boolean {
  return PUBLIC_MARKS.some((name) => h.has(name))
    || /https/i.test(h.get('x-forwarded-proto') ?? '')
    || !INTERNAL_HOST.test(h.get('host') ?? '')
}

export function internalAuthorized(req: Request): boolean {
  const secret = process.env.ENO_INTERNAL_SECRET?.trim()
  if (!secret || secret.length < MIN_SECRET_LENGTH) return false
  if (cameThroughPublicProxy(req.headers)) return false
  const a = Buffer.from(req.headers.get(INTERNAL_SECRET_HEADER) ?? '')
  const b = Buffer.from(secret)
  return a.length === b.length && timingSafeEqual(a, b)
}

/** Every answer of an internal route, refusals and errors included, is for its caller alone. */
export function neverStored(handler: (req: Request) => Promise<Response>) {
  return async (req: Request): Promise<Response> => {
    const res = await handler(req)
    res.headers.set('Cache-Control', 'private, no-store')
    return res
  }
}

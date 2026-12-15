import { NextResponse, type NextRequest } from 'next/server'
import { isCurrentUserAdminByClaims } from '@/lib/admin'
import { isBotUserAgent } from '@/lib/bot-ua'
import { clientIp } from '@/lib/client-ip'
import { isCanonicalEnoHost, isProductionEnoHost } from '@/lib/consent-value'
import { MAIL_MARK, MAIL_REF, visitKey } from '@/lib/page-visits/shared'
import { recordVisit } from '@/lib/page-visits/store'
import { allowBeacon, limiterKey } from '@/lib/rum/store'
import { storefrontBaseHost } from '@/lib/storefront-host'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * POST { p: path, r?: 'mail' } — this page was opened. The numbers are not shown on any page (owner, 2026-12-15: "remove entirely we dont need that
 * metric shown"), so there is no way to read them from outside: they are read in the database (page_visits; email clicks are the rows ending in #mail).
 * The rules are /api/page-speed's, for its reasons (read that header): only the live sites count, the page's own origin only, no crawlers, no operator
 * of eno's (read on the apex alone), a declared small body, a limit held in memory, and always a bodyless 204.
 * Anyone can still send it, so the number is a friendly counter, not one to bill or report on.
 */
const PER_MINUTE = 60
const MAX_BODY_BYTES = 400
const noContent = () => new NextResponse(null, { status: 204, headers: { 'cache-control': 'no-store' } })
const base = () => storefrontBaseHost(process.env.NEXT_PUBLIC_APP_URL)

export async function POST(req: NextRequest) {
  const host = req.headers.get('host')
  if (process.env.NODE_ENV !== 'production' || !isProductionEnoHost(host)) return noContent()
  if (req.headers.get('origin') !== `https://${host}`) return noContent()
  const ua = req.headers.get('user-agent') || ''
  if (isBotUserAgent(ua)) return noContent()
  const declared = Number(req.headers.get('content-length'))
  if (!Number.isFinite(declared) || declared <= 0 || declared > MAX_BODY_BYTES) return noContent()
  let body: { p?: unknown; r?: unknown } | null
  try { body = JSON.parse(await req.text()) } catch { return noContent() }
  const page = visitKey(host, base(), body?.p)
  if (!page) return noContent()
  const ip = limiterKey(clientIp(req)) // an IPv6 home is one reader, whatever address in it is used
  if (!allowBeacon(`pv ${ip}`, PER_MINUTE)) return noContent()
  // ⛔ eno's own operators do not count, and the account is read ONLY on the apex/www (/api/page-speed's rule; proxy.test.ts pins it).
  const operator = isCanonicalEnoHost(req.headers.get('host')) ? await isCurrentUserAdminByClaims().catch(() => false) : false
  if (operator) return noContent()
  recordVisit(page, ip, ua)
  // Its own half hour: somebody who saw the page and then comes from an email is still one click of that email.
  if (body?.r === MAIL_REF) recordVisit(`${page}${MAIL_MARK}`, ip, ua)
  return noContent()
}

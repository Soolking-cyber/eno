import { clientIp } from '@/lib/client-ip'
import { isProductionEnoHost } from '@/lib/consent-value'
import { EDITION } from '@/lib/edition'
import { allowBeacon, limiterKey, recordRumOps } from '@/lib/rum/store'
import { vnDay } from '@/lib/signup-prompt'
import { WEBMCP_TOOL_NAMES } from '@/lib/webmcp-script'

/**
 * POST /api/webmcp/used { tool } — one more use of a WebMCP tool today (owner, 2026-12-31): a daily total per tool in `rum_daily`,
 * family `webmcp`, dims = the tool's name, bucket 0. Read it with
 *   select day, dims, n from rum_daily where family = 'webmcp' order by day desc, n desc;
 * ⛔ THE NAME AND NOTHING ELSE: sent without cookies, checked against the closed list, no account, input or address kept (/privacy,
 * "Page speed measurements"). Always a bodyless 204; the live site only, like /api/page-speed. Forgeable: a signal, not a figure to bill on.
 */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const PER_MINUTE = 60
const MAX_BODY_BYTES = 200
const noContent = () => new Response(null, { status: 204, headers: { 'cache-control': 'no-store' } })

export async function POST(req: Request) {
  const host = req.headers.get('host')
  if (process.env.NODE_ENV !== 'production' || !isProductionEnoHost(host) || req.headers.get('origin') !== `https://${host}`) return noContent()
  // A declared length is required, as on /api/page-speed: a chunked body would be buffered whole.
  const declared = Number(req.headers.get('content-length'))
  if (!Number.isFinite(declared) || declared <= 0 || declared > MAX_BODY_BYTES) return noContent()
  const body = (await req.json().catch(() => null)) as { tool?: unknown } | null
  const tool = body?.tool
  if (typeof tool !== 'string' || !WEBMCP_TOOL_NAMES.has(tool)) return noContent()
  if (!allowBeacon(`webmcp:${limiterKey(clientIp(req))}`, PER_MINUTE)) return noContent()
  recordRumOps(vnDay(Date.now()), EDITION, [{ family: 'webmcp', dims: tool, bucket: 0, delta: 1 }])
  return noContent()
}

import { IS_SERVICES } from '@/lib/edition'
import { clientIp } from '@/lib/client-ip'
import { logError } from '@/lib/log'
import { rateLimit } from '@/lib/ratelimit'
import { readCapped } from '@/lib/mcp/read-capped'
import { handleUcpMcp, rpcError, UCP_MCP_PROTOCOLS, type McpReply } from '@/lib/ucp/mcp'

/** UCP over MCP: POST /api/ucp/mcp, named in /.well-known/ucp (src/lib/ucp/mcp.ts has the protocol). One JSON-RPC message
 *  per request, answered as JSON; no session, no server stream. */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const MAX_BODY = 64 * 1024
/** Messages of any kind per address; tool calls also spend the REST routes' own budgets. */
const REQUESTS_PER_IP_PER_MIN = 600
const CORS = {
  'Access-Control-Allow-Origin': '*', // no credential exists on this server, so no origin can borrow one
  'Access-Control-Allow-Methods': 'POST, OPTIONS',
  'Access-Control-Allow-Headers': 'Content-Type, Accept, UCP-Agent, Idempotency-Key, Mcp-Session-Id, Mcp-Protocol-Version, Signature, Signature-Input, Content-Digest',
  'Access-Control-Max-Age': '86400',
}

const reply = (r: McpReply) =>
  Response.json(r.body, { status: r.status, headers: { 'cache-control': 'no-store', ...CORS, ...(r.retryAfter ? { 'Retry-After': String(r.retryAfter) } : {}) } })

export async function POST(req: Request) {
  if (IS_SERVICES) return reply(rpcError(null, -32601, 'Not found', 404))
  const version = req.headers.get('mcp-protocol-version')
  if (version && !UCP_MCP_PROTOCOLS.has(version)) return reply(rpcError(null, -32600, `Unsupported MCP-Protocol-Version: ${version.slice(0, 40)}`, 400))
  const ip = clientIp(req)
  const rl = await rateLimit('ucp-mcp-ip', ip, REQUESTS_PER_IP_PER_MIN, '1 m')
  if (!rl.success) return reply({ ...rpcError(null, -32000, 'Rate limit exceeded', 429, { code: 'rate_limited', retry_after: rl.resetSec }), retryAfter: rl.resetSec })
  const text = await readCapped(req, MAX_BODY, 'ucp.mcp.readBody')
  if (text === null) return reply(rpcError(null, -32600, `Request too large: at most ${MAX_BODY} bytes.`, 413))
  let msg: unknown
  try { msg = JSON.parse(text) } catch { return reply(rpcError(null, -32700, 'Parse error', 400)) }
  if (Array.isArray(msg)) return reply(rpcError(null, -32600, 'Send one message per request: batches are not supported.', 400))
  try {
    const out = await handleUcpMcp(msg, ip)
    return out ? reply(out) : new Response(null, { status: 202, headers: CORS })
  } catch (e) {
    logError(e, { op: 'ucp.mcp' })
    const id = (msg as { id?: unknown } | null)?.id
    return reply(rpcError(typeof id === 'string' || typeof id === 'number' ? id : null, -32603, 'Internal error', 500))
  }
}

export const OPTIONS = () => new Response(null, { status: 204, headers: CORS })
export const GET = () => new Response(JSON.stringify(rpcError(null, -32601, 'GET not supported; use POST.').body), { status: 405, headers: { 'content-type': 'application/json', Allow: 'POST, OPTIONS', ...CORS } })

import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { OAUTH_ISSUER } from '@/lib/api/oauth'
import { MCP_RESOURCE } from '@/lib/api/oauth-grant'
import { resolveApiKey } from '@/lib/api/auth'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { readCapped } from '@/lib/mcp/read-capped'
import { PILOT_SHOP_NAME, PilotError, allowed } from '@/lib/checkout-pilot/core'
import { PILOT_TOOLS_BY_NAME, pilotToolDescriptors } from '@/lib/checkout-pilot/tools'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * ── THE CHECKOUT PILOT's MCP ADDRESS (owner 2026-12-04; src/lib/checkout-pilot/core.ts) ──
 * An address of its own, so the published ChatGPT plugin's server (/api/mcp and its other addresses) does not change by a byte.
 * ⛔ EVERY MESSAGE NEEDS A SIGN-IN, discovery included (unlike /api/mcp): the 401's challenge is what makes ChatGPT start the
 *   sign-in, and a stranger learns nothing. ⛔ AND THE PERSON MUST BE AN ADMIN, read on every request: anyone else is refused
 *   with 403 before a message is looked at. Handshake-era protocol only, like /api/mcp/search. Linked from nowhere.
 */
const PROTOCOL_VERSION = '2025-11-25'
const SUPPORTED = new Set(['2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05'])
const MAX_BATCH = 8
const MAX_BODY_BYTES = 16 * 1024
const CALLS_PER_MIN = 60
// The smallest scope a sign-in here can ask for, so a person needs no shop to connect. The admin check is the real gate.
const CHALLENGE = `Bearer resource_metadata="${OAUTH_ISSUER}/.well-known/oauth-protected-resource/api/mcp/pilot", scope="messages:read"`
const CORS = {
  'Access-Control-Allow-Origin': '*', // bearer token only, no cookies
  'Access-Control-Allow-Methods': 'POST, OPTIONS',
  'Access-Control-Allow-Headers': 'Authorization, Content-Type, Mcp-Session-Id, Mcp-Protocol-Version',
  'Access-Control-Expose-Headers': 'WWW-Authenticate',
  'Access-Control-Max-Age': '86400',
}

type Rpc = { jsonrpc?: string; id?: string | number | null; method?: string; params?: Record<string, unknown> }
const rpcResult = (id: Rpc['id'], result: unknown) => ({ jsonrpc: '2.0', id: id ?? null, result })
const rpcError = (id: Rpc['id'], code: number, message: string) => ({ jsonrpc: '2.0', id: id ?? null, error: { code, message } })
const toolErr = (id: Rpc['id'], code: string, message: string) =>
  rpcResult(id, { content: [{ type: 'text', text: JSON.stringify({ error: { code, message } }) }], isError: true })
const reply = (body: unknown, status: number, extra: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', 'Cache-Control': 'private, no-store', ...CORS, ...extra } })

async function handleMessage(msg: Rpc, auth: { keyId: string; profileId: string }): Promise<object | null> {
  const validId = (id: unknown) => id === undefined || id === null || typeof id === 'string' || typeof id === 'number'
  if (!msg || typeof msg !== 'object' || Array.isArray(msg) || msg.jsonrpc !== '2.0' || typeof msg.method !== 'string' || !validId(msg.id)) {
    return rpcError(null, -32600, 'Invalid Request')
  }
  if (msg.id === undefined) return null // a notification runs nothing
  if (msg.params !== undefined && (msg.params === null || typeof msg.params !== 'object')) return rpcError(msg.id, -32602, 'Invalid params')
  switch (msg.method) {
    case 'initialize': {
      const asked = typeof msg.params?.protocolVersion === 'string' ? msg.params.protocolVersion : ''
      return rpcResult(msg.id, {
        protocolVersion: SUPPORTED.has(asked) ? asked : PROTOCOL_VERSION,
        capabilities: { tools: { listChanged: false } },
        serverInfo: { name: `${SITE_NAME} checkout pilot`, title: `${SITE_NAME} checkout pilot`, version: '0.1.0', icons: [{ src: `${OAUTH_ISSUER}/icon-512.png`, mimeType: 'image/png', sizes: ['512x512'] }] },
        instructions: `A staff test of buying from ${PILOT_SHOP_NAME} on ${SITE_NAME}. Find a product, start a checkout, show the person the product and the total, and give them continue_url: they pay there from their own bank app. Never ask for card or bank details, and never say an order is paid until get_checkout answers completed.`,
      })
    }
    case 'ping':
      return rpcResult(msg.id, {})
    case 'tools/list':
      return rpcResult(msg.id, { tools: pilotToolDescriptors() })
    case 'tools/call': {
      const name = typeof msg.params?.name === 'string' ? msg.params.name : ''
      const tool = PILOT_TOOLS_BY_NAME.get(name)
      if (!tool) return rpcError(msg.id, -32602, `Unknown tool: ${name.slice(0, 60)}`)
      const parsed = tool.input.safeParse(msg.params?.arguments ?? {})
      if (!parsed.success) return toolErr(msg.id, 'invalid_input', parsed.error.issues.map((i) => `${i.path.join('.') || '(root)'}: ${i.message}`).join('; '))
      const rl = await rateLimit('mcp-pilot-call', auth.keyId, CALLS_PER_MIN, '1 m', { strict: true })
      if (!rl.success) return toolErr(msg.id, 'rate_limited', 'Too many calls. Wait a minute and try again.')
      try {
        const result = await tool.handler(auth.profileId, parsed.data as Record<string, unknown>)
        return rpcResult(msg.id, { content: [{ type: 'text', text: JSON.stringify(result) }], structuredContent: result })
      } catch (e) {
        if (e instanceof PilotError) return toolErr(msg.id, e.code, e.message)
        console.error('[mcp-pilot] tool error', name, e)
        return toolErr(msg.id, 'internal_error', 'The tool failed. Try again shortly.')
      }
    }
    default:
      return rpcError(msg.id, -32601, `Method not found: ${msg.method.slice(0, 60)}`)
  }
}

export async function POST(req: Request) {
  if (IS_SERVICES) return new Response('Not found\n', { status: 404 })
  if (!req.headers.get('authorization')) {
    const rl = await rateLimit('mcp-pilot-anon', clientIp(req), 60, '1 m')
    if (!rl.success) return reply(rpcError(null, -32001, 'Too many requests. Slow down.'), 429, { 'Retry-After': String(rl.resetSec) })
    return reply(rpcError(null, -32001, 'Sign in to use this server.'), 401, { 'WWW-Authenticate': CHALLENGE })
  }
  // `messages:read` is a SIGN-IN-ONLY scope (oauth.ts MESSAGING_SCOPES), so an API key or a client_credentials token, which
  // no person approved on a screen and whose grant is not re-read per call, never passes.
  const r = await resolveApiKey(req, 'messages:read', { resource: MCP_RESOURCE })
  if (!r.ok) return reply(rpcError(null, -32001, r.message), r.status, r.status === 401 || r.status === 403 ? { 'WWW-Authenticate': CHALLENGE } : {})
  let admin: boolean
  try { admin = await allowed(r.auth.profileId) } catch { return reply(rpcError(null, -32001, 'Temporarily unavailable.'), 503) }
  if (!admin) return reply(rpcError(null, -32001, 'This server is not open to your account.'), 403)

  const text = await readCapped(req, MAX_BODY_BYTES, 'mcp-pilot.cancelBody')
  if (text === null) return reply(rpcError(null, -32600, `Request too large: at most ${MAX_BODY_BYTES} bytes.`), 413)
  let body: unknown
  try { body = JSON.parse(text) } catch { return reply(rpcError(null, -32700, 'Parse error'), 400) }
  const batch = Array.isArray(body)
  const messages = (batch ? body : [body]) as Rpc[]
  if (messages.length === 0 || messages.length > MAX_BATCH) return reply(rpcError(null, -32600, 'Invalid Request'), 400)
  const answers = (await Promise.all(messages.map((m) => handleMessage(m, r.auth)))).filter((x): x is object => x !== null)
  if (answers.length === 0) return new Response(null, { status: 202, headers: CORS })
  return reply(batch ? answers : answers[0], 200)
}

export async function OPTIONS() {
  return new Response(null, { status: 204, headers: CORS })
}

export async function GET() {
  return reply(rpcError(null, -32601, 'GET not supported; use POST.'), 405, { Allow: 'POST, OPTIONS' })
}

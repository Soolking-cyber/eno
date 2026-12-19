import { z } from 'zod'
import { SITE_NAME } from '@/lib/edition'
import { OAUTH_ISSUER } from '@/lib/api/oauth'
import { logError } from '@/lib/log'
import type { ToolAnnotations } from '@/lib/mcp/tool-types'
import { checkProfile, platformProfileUrl } from './agent'
import { ucpLookup, ucpProduct, ucpSearch, ucpError, UcpRequestError, UCP_LOOKUP, UCP_SEARCH } from './catalog'
import { cancelCheckout, completeCheckout, createCheckout, getCheckout, updateCheckout } from './checkout'
import { checkoutError, checkoutLimited, createLimited, idemFail, runCheckout } from './checkout-http'
import { catalogLimited } from './http'
import { idempotent, type Outcome } from './idempotency'

/**
 * ── UCP OVER MCP: https://eno.vn/api/ucp/mcp (owner 2026-12-19: "mcp with vietqr") ──
 *
 * The MCP binding of what /api/ucp already serves over REST (UCP 2026-08-25, "Checkout Capability - MCP Binding"): the
 * checkout for eno.vn's own ads and the catalog, one tool per operation, names and argument shapes from the spec's
 * mcp.openrpc.json. Not one of the site's own MCP servers (/api/mcp, /api/mcp/ads, /api/mcp/docs): a platform finds it in
 * /.well-known/ucp, and its tools follow UCP, not those servers' conventions.
 *
 * ⛔ NOTHING HERE THAT REST DOES NOT ALLOW: the same functions (checkout.ts, catalog.ts), the same budgets (checkoutLimited,
 *   createLimited, catalogLimited — one bucket for both transports), the same profile check and session binding. No sign-in,
 *   because nothing is privileged: a checkout is a quote, and the shop pays on eno.vn, signed in, by VietQR.
 * ⛔ THE AD TOOLS OF THE SITE'S OWN SERVERS STAY AT /api/mcp/ads (owner 2026-12-01); this address is the owner's exception of
 *   2026-12-19, for the UCP checkout only.
 * WHAT AN ANSWER LOOKS LIKE (the spec's error section): a business outcome — an item that cannot be sold, an unknown
 * checkout — is a result whose `structuredContent` (and the same JSON as text) is the UCP object; a transport failure is a
 * JSON-RPC error with the matching HTTP status: rate limit -32000/429, a reused key -32000/409, key storage down
 * -32000/503, a platform profile that is missing or cannot be
 * read -32001/400, 424 or 422, ours -32603/500. Arguments that do not fit the schema are a
 * tool result with `isError`, so the agent can fix them and retry.
 * ⛔ IDEMPOTENCY: the key is `meta["idempotency-key"]`, required by the spec for complete and cancel and honoured on create and
 *   update. Its scope names this transport, the tool and the checkout, so a key never replays another operation's answer.
 *   Complete is not replayed: it takes nothing, and must answer the checkout as it is now (as over REST).
 * ⛔ COMPLETE'S `checkout` IS NEVER REFUSED BY ITS SHAPE (`anyCheckout`; commit gate 2026-12-19): an odd `payment` on a paid order
 *   answered as a wrong-arguments error would read as "fix and retry" and hide the order. checkout.ts judges it.
 * ⛔ THE PLATFORM BEFORE THE OTHER ARGUMENTS: a checkout call that names no usable profile is the spec's discovery error
 *   (-32001), not a wrong-arguments result.
 */
export type McpReply = { status: number; body: object; retryAfter?: number }
type Id = string | number | null

const rpcResult = (id: Id, result: object): McpReply => ({ status: 200, body: { jsonrpc: '2.0', id, result } })
export const rpcError = (id: Id, code: number, message: string, status = 200, data?: object): McpReply =>
  ({ status, body: { jsonrpc: '2.0', id, error: { code, message, ...(data ? { data } : {}) } } })
const answer = (id: Id, body: object) => rpcResult(id, { content: [{ type: 'text', text: JSON.stringify(body) }], structuredContent: body })
const badArguments = (id: Id, body: object) => rpcResult(id, { content: [{ type: 'text', text: JSON.stringify(body) }], structuredContent: body, isError: true })
const discoveryError = (id: Id, status: number, code: string, content: string) => rpcError(id, -32001, 'UCP discovery failed', status, { code, content })
const limitedReply = (id: Id, resetSec: number): McpReply => ({ ...rpcError(id, -32000, 'Rate limit exceeded', 429, { code: 'rate_limited', retry_after: resetSec }), retryAfter: resetSec })

// ── Arguments ─────────────────────────────────────────────────────────────────────────────────────────────────────
// Loose objects: a UCP payload may carry fields and extensions this business does not read, and they are ignored.

const PROFILE = z.looseObject({ profile: z.string().describe('HTTPS address of your platform\'s UCP profile, e.g. "https://agent.example/.well-known/ucp"') }).describe('Who is calling')
const KEY = 'A new UUID for each change; send the same one again only to retry the same call'
const meta = z.looseObject({ 'ucp-agent': PROFILE, 'idempotency-key': z.string().trim().min(1).max(255).optional().describe(KEY) }).describe('Request metadata')
const metaWithKey = z.looseObject({ 'ucp-agent': PROFILE, 'idempotency-key': z.string().trim().min(1).max(255).describe(KEY) }).describe('Request metadata')
const metaOptional = z.looseObject({ 'ucp-agent': PROFILE.optional() }).optional().describe('Request metadata; not needed to read the catalog')
const CHECKOUT_ID = z.string().describe('The checkout\'s `id`, from create_checkout')
const context = z.looseObject({ language: z.string().optional().describe('"vi" for Vietnamese text; anything else answers in English') }).optional().describe('The buyer\'s context')
const checkoutInput = z.looseObject({
  line_items: z.array(z.looseObject({
    item: z.looseObject({ id: z.string().describe('"ad:<listing id>:week", ":month" or ":quarter"') }).describe('The ad to buy'),
    quantity: z.number().optional().describe('1: an ad is bought one at a time'),
  })).describe('Exactly one line'),
  context,
}).describe('The checkout')
const payment = z.looseObject({
  instruments: z.array(z.looseObject({
    id: z.string().optional().describe('Your own id for this instrument'),
    handler_id: z.string().optional().describe('"eno_vietqr"'),
    type: z.string().optional().describe('"vietqr_transfer"'),
  })).optional().describe('Empty, or one VietQR transfer. Never a card or any credential'),
}).optional().describe('How the buyer will pay; not needed')

// ── Results ───────────────────────────────────────────────────────────────────────────────────────────────────────

const ucpEnvelope = z.looseObject({ version: z.string().describe('The UCP version'), status: z.string().optional().describe('"error" when nothing could be done; see `messages`') }).describe('UCP metadata: the capability used and, on a checkout that can be paid, its payment handlers')
const messages = z.array(z.looseObject({ type: z.string().describe('"error", "warning" or "info"'), code: z.string().optional().describe('A short code, e.g. "item_unavailable"'), content: z.string().describe('What it means, in plain words'), severity: z.string().optional().describe('What to do: "recoverable" = fix and retry, "requires_buyer_input" = send the buyer to continue_url') })).optional().describe('What to know or fix')
const checkoutOutput = z.looseObject({
  ucp: ucpEnvelope,
  id: z.string().optional().describe('The checkout\'s id; absent when none was made'),
  status: z.string().optional().describe('"requires_escalation" until the transfer is confirmed, then "completed"; "canceled" when closed'),
  currency: z.string().optional().describe('Always "VND"'),
  line_items: z.array(z.looseObject({})).optional().describe('The ad, its price in whole đồng and its totals'),
  totals: z.array(z.looseObject({ type: z.string().describe('"subtotal" or "total"'), amount: z.number().describe('Whole đồng') })).optional().describe('What the buyer pays'),
  continue_url: z.string().optional().describe('The page on this site where the shop signs in and pays by VietQR'),
  expires_at: z.string().optional().describe('When the checkout lapses'),
  messages,
})
const productsOutput = z.looseObject({
  ucp: ucpEnvelope,
  products: z.array(z.looseObject({})).optional().describe('Products, each with `id`, `title`, `description`, `url`, `price_range`, `variants`, `tags` and `metadata`'),
  pagination: z.looseObject({}).optional().describe('`has_next_page`, `cursor` and `total_count`'),
  messages,
})
const productOutput = z.looseObject({ ucp: ucpEnvelope, product: z.looseObject({}).optional().describe('The product, with `id`, `title`, `description`, `url`, `price_range`, `variants`, `tags` and `metadata`'), messages })

// ── Tools ─────────────────────────────────────────────────────────────────────────────────────────────────────────

type Args = { meta?: { 'idempotency-key'?: string }; id?: string; checkout?: unknown; catalog?: unknown }
type Tool = {
  name: string
  title: string
  description: string
  annotations: ToolAnnotations
  input: z.ZodType
  output: z.ZodType
} & (
  | { kind: 'checkout'; creates?: boolean; keyed?: boolean; anyCheckout?: boolean; run: (a: Args, profile: string) => Promise<object | null> }
  | { kind: 'catalog'; capability: string; run: (a: Args) => Promise<object> }
)

const READ: ToolAnnotations = { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }
const WRITE: ToolAnnotations = { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false }

export const UCP_MCP_TOOLS: Tool[] = [
  {
    kind: 'checkout', name: 'create_checkout', title: 'Start a checkout', creates: true, keyed: true, annotations: WRITE,
    description: `Start a checkout for an ad on a ${SITE_NAME} listing: a week, a month or a quarter. Only ads are sold here; goods are bought from their seller on the listing's page.\n\nNothing is charged. The answer has the price and a \`continue_url\`: send it to the shop that owns the listing, which signs in there and pays by VietQR bank transfer. ${SITE_NAME} confirms the transfer by hand, then the ad starts.\n\nUse lookup_catalog with "ad:<listing id>" first to see the prices.`,
    input: z.looseObject({ meta, checkout: checkoutInput }), output: checkoutOutput,
    run: (a, profile) => createCheckout(a.checkout, profile),
  },
  {
    kind: 'checkout', name: 'get_checkout', title: 'See a checkout', annotations: READ,
    description: 'Read a checkout as it is now: its line, price and status. `completed` means the bank transfer was confirmed and the ad is on. Name the same platform profile that started it; any other gets `not_found`.',
    input: z.looseObject({ meta, id: CHECKOUT_ID }), output: checkoutOutput,
    run: (a, profile) => getCheckout(a.id!, profile),
  },
  {
    kind: 'checkout', name: 'update_checkout', title: 'Change a checkout', keyed: true, annotations: { ...WRITE, idempotentHint: true },
    description: 'Change which ad a checkout is for: another period or another listing. This replaces the line. It works until the shop presses Pay; after that the checkout is locked and the answer says so.',
    input: z.looseObject({ meta, id: CHECKOUT_ID, checkout: checkoutInput }), output: checkoutOutput,
    run: (a, profile) => updateCheckout(a.id!, a.checkout, profile),
  },
  {
    kind: 'checkout', name: 'complete_checkout', title: 'Finish a checkout', anyCheckout: true, annotations: { ...WRITE, idempotentHint: true },
    description: 'Ask whether a checkout is paid. This takes no money and no card: the shop pays by VietQR at `continue_url`. Until the transfer is confirmed the answer is `requires_escalation` with that link; afterwards it is `completed` with the order.',
    input: z.looseObject({ meta: metaWithKey, id: CHECKOUT_ID, checkout: z.looseObject({ payment }).optional().describe('May be left out') }), output: checkoutOutput,
    run: (a, profile) => completeCheckout(a.id!, a.checkout, profile),
  },
  {
    kind: 'checkout', name: 'cancel_checkout', title: 'Cancel a checkout', keyed: true, annotations: { ...WRITE, destructiveHint: true, idempotentHint: true },
    description: 'Cancel a checkout nobody has started to pay. It cannot be reopened; start a new one instead. Once the shop has pressed Pay, only the shop can cancel, signed in on this site, and the answer says so.',
    input: z.looseObject({ meta: metaWithKey, id: CHECKOUT_ID }), output: checkoutOutput,
    run: (a, profile) => cancelCheckout(a.id!, profile),
  },
  {
    kind: 'catalog', capability: UCP_SEARCH, name: 'search_catalog', title: 'Search goods for sale', annotations: READ,
    description: `Search the goods for sale on ${SITE_NAME}, new and second-hand, in Vietnam. Rentals, jobs and services are not products and are not here.\n\nEach product has its price in whole đồng, condition, place and page address. To buy, the person contacts the seller on that page. A product tagged "sponsored" is an ad.`,
    input: z.looseObject({
      meta: metaOptional,
      catalog: z.looseObject({
        query: z.string().optional().describe('What to look for, in English or Vietnamese'),
        filters: z.looseObject({
          categories: z.array(z.string()).optional().describe('One category, by name or slug, e.g. "electronics"'),
          price: z.looseObject({ min: z.number().optional().describe('Lowest price in whole đồng'), max: z.number().optional().describe('Highest price in whole đồng') }).optional().describe('A price range'),
        }).optional().describe('Narrow the search'),
        pagination: z.looseObject({ limit: z.number().optional().describe('Products per page, up to 20 (10 when left out)'), cursor: z.string().optional().describe('The `cursor` of the page before') }).optional().describe('Which page'),
        context,
      }).describe('The search'),
    }),
    output: productsOutput, run: (a) => ucpSearch(a.catalog),
  },
  {
    kind: 'catalog', capability: UCP_LOOKUP, name: 'lookup_catalog', title: 'Look up products by id', annotations: READ,
    description: 'Read up to 10 products by id. An id from search_catalog gives that product. "ad:<listing id>" gives the ad for a listing, with the price of a week, and "ad:<listing id>:month" or ":quarter" the other periods. Ids with nothing live are named in `messages`.',
    input: z.looseObject({ meta: metaOptional, catalog: z.looseObject({ ids: z.array(z.string()).describe('1 to 10 product ids'), context }).describe('What to look up') }),
    output: productsOutput, run: (a) => ucpLookup(a.catalog),
  },
  {
    kind: 'catalog', capability: UCP_LOOKUP, name: 'get_product', title: 'See one product', annotations: READ,
    description: 'Read one product in full by id: the seller\'s description, photos, price, condition and place. "ad:<listing id>" gives the ad for a listing with all three periods and prices. An id with nothing live answers `not_found`.',
    input: z.looseObject({ meta: metaOptional, catalog: z.looseObject({ id: z.string().describe('The product\'s id'), context }).describe('What to read') }),
    output: productOutput, run: async (a) => (await ucpProduct(a.catalog)).body,
  },
]
const BY_NAME = new Map(UCP_MCP_TOOLS.map((t) => [t.name, t]))

const schemaOf = (t: z.ZodType) => {
  const { $schema: _dialect, ...schema } = z.toJSONSchema(t) as Record<string, unknown>
  void _dialect
  return schema
}
export const ucpMcpDescriptors = () => UCP_MCP_TOOLS.map((t) => ({
  name: t.name, title: t.title, description: t.description, inputSchema: schemaOf(t.input), outputSchema: schemaOf(t.output), annotations: { ...t.annotations },
}))

// ── One message ───────────────────────────────────────────────────────────────────────────────────────────────────

export const UCP_MCP_PROTOCOL = '2025-11-25'
/** Only the revisions without JSON-RPC batches (removed in 2025-06-18): this server never takes one. */
export const UCP_MCP_PROTOCOLS: ReadonlySet<string> = new Set([UCP_MCP_PROTOCOL, '2025-06-18'])

type Rpc = { jsonrpc?: unknown; id?: unknown; method?: unknown; params?: unknown }
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
const isId = (v: unknown): v is Id => v === null || typeof v === 'string' || typeof v === 'number'

/** Answer one JSON-RPC message; null for a notification, which gets no reply and runs nothing. */
export async function handleUcpMcp(raw: unknown, ip: string): Promise<McpReply | null> {
  const msg: Rpc = isRecord(raw) ? raw : {}
  if (msg.jsonrpc !== '2.0' || typeof msg.method !== 'string' || (msg.id !== undefined && !isId(msg.id))) return rpcError(isId(msg.id) ? msg.id : null, -32600, 'Invalid Request', 400)
  if (msg.id === undefined) return null
  const id = msg.id as Id
  if (msg.params !== undefined && !isRecord(msg.params)) return rpcError(id, -32602, 'Invalid params')
  const params = isRecord(msg.params) ? msg.params : {}
  switch (msg.method) {
    case 'initialize':
      return rpcResult(id, {
        protocolVersion: typeof params.protocolVersion === 'string' && UCP_MCP_PROTOCOLS.has(params.protocolVersion) ? params.protocolVersion : UCP_MCP_PROTOCOL,
        capabilities: { tools: { listChanged: false } },
        serverInfo: {
          name: `${SITE_NAME} UCP`, title: `${SITE_NAME} UCP`, version: '1.0.0',
          description: `${SITE_NAME}'s Universal Commerce Protocol service: search goods for sale, and buy an ad on a listing, paid by VietQR. No sign-in.`,
          websiteUrl: OAUTH_ISSUER,
          icons: [{ src: `${OAUTH_ISSUER}/icon-512.png`, mimeType: 'image/png', sizes: ['512x512'] }],
        },
        instructions: `Find goods with search_catalog; the person buys them from the seller on the product's page. To advertise a listing, look up "ad:<listing id>", start a checkout, and give the shop its continue_url: it signs in on ${SITE_NAME} and pays by VietQR. Checkout tools need meta["ucp-agent"].profile, your platform's UCP profile address.`,
      })
    case 'ping':
      return rpcResult(id, {})
    case 'tools/list':
      return rpcResult(id, { tools: ucpMcpDescriptors() })
    case 'tools/call':
      return callTool(id, params, ip)
    default:
      return rpcError(id, -32601, `Method not found: ${msg.method.slice(0, 80)}`)
  }
}

async function callTool(id: Id, params: Record<string, unknown>, ip: string): Promise<McpReply> {
  const name = typeof params.name === 'string' ? params.name : ''
  const tool = BY_NAME.get(name)
  if (!tool) return rpcError(id, -32602, `Unknown tool: ${name.slice(0, 80)}`)
  // Counted before the arguments are read, so a malformed call costs its caller the same as over REST.
  const limited = await (tool.kind === 'checkout' ? checkoutLimited(ip) : catalogLimited(ip))
  if (limited) return limitedReply(id, limited.resetSec)
  const given = isRecord(params.arguments) ? params.arguments : {}
  const named = isRecord(given.meta) && isRecord(given.meta['ucp-agent']) ? given.meta['ucp-agent'].profile : undefined
  const url = platformProfileUrl(named)
  if (tool.kind === 'checkout' && !url) return discoveryError(id, 400, 'invalid_profile_url', 'meta["ucp-agent"].profile must be the https:// address of your platform\'s UCP profile.')
  const free = tool.kind === 'checkout' && !!tool.anyCheckout
  const parsed = tool.input.safeParse(free ? { ...given, checkout: undefined } : given)
  if (!parsed.success) {
    const what = parsed.error.issues.slice(0, 5).map((i) => `${i.path.join('.') || 'arguments'}: ${i.message}`).join('; ')
    return badArguments(id, tool.kind === 'checkout' ? checkoutError('invalid_request', what, 'recoverable') : ucpError(tool.capability, 'invalid_request', what))
  }
  const args = { ...(parsed.data as Args), ...(free ? { checkout: given.checkout } : {}) }
  if (tool.kind === 'catalog') {
    try {
      return answer(id, await tool.run(args))
    } catch (e) {
      if (e instanceof UcpRequestError) return badArguments(id, ucpError(tool.capability, e.code, e.message))
      logError(e, { op: `ucp.mcp.${tool.name}` })
      return rpcError(id, -32603, 'Something went wrong on our side; retry.', 500)
    }
  }

  const agent = await checkProfile(url, ip)
  if (!agent.ok) {
    if (agent.code === 'rate_limited') return limitedReply(id, agent.resetSec)
    if (agent.code === 'capabilities_incompatible') return answer(id, checkoutError(agent.code, agent.content))
    return discoveryError(id, agent.status, agent.code, agent.content)
  }
  if (tool.creates) {
    const many = await createLimited(ip, agent.profile)
    if (many) return limitedReply(id, many.resetSec)
  }
  const exec = () => runCheckout(() => tool.run(args, agent.profile))
  const key = args.meta?.['idempotency-key']
  if (!tool.keyed || !key) return fromOutcome(id, await exec())
  // The operation's own arguments, not the raw body: a retry carries a new JSON-RPC id. ⛔ Never `payment`: it is not read
  // here, and a credential sent by mistake must not be kept, not even as a hash.
  const asked = JSON.stringify([args.id ?? null, isRecord(args.checkout) ? { ...args.checkout, payment: undefined } : null])
  return fromOutcome(id, await idempotent(`${agent.profile} MCP ${tool.name} ${args.id ?? ''}`, key, asked, exec, idemFail))
}

/** The shared outcome (checkout-http.ts, idempotency.ts) in this transport's words. */
function fromOutcome(id: Id, out: Outcome): McpReply {
  if (out.status < 400 || out.status === 404) return answer(id, out.body)
  const first = (out.body as { messages?: { code?: string; content?: string }[] }).messages?.[0]
  return rpcError(id, out.status === 500 ? -32603 : -32000, first?.content ?? 'The request could not be completed.', out.status, { code: first?.code ?? 'internal_error' })
}

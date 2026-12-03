import 'server-only'
import { z } from 'zod'
import { rateLimit } from '@/lib/ratelimit'
import { MAX_QUANTITY, PILOT_SHOP_NAME, PilotError, assistantView, cancel, create, load, pilotItems } from './core'

/**
 * The pilot's four assistant tools (core.ts says what the pilot is and who may use it). Names and shapes follow OpenAI's
 * "Build a plugin" commerce guide. A checkout is read and cancelled only by the person whose assistant made it.
 */
const CREATES_PER_HOUR = 30
const id = z.object({ checkout_id: z.string().max(40).describe('The checkout id from create_checkout.') })

type Tool = {
  name: string
  title: string
  description: string
  input: z.ZodType
  annotations: { readOnlyHint: boolean; destructiveHint: boolean; idempotentHint: boolean; openWorldHint: boolean }
  handler: (profileId: string, args: Record<string, unknown>) => Promise<object>
}

const own = async (profileId: string, checkoutId: unknown) => {
  const s = await load(String(checkoutId))
  if (!s || s.session.profileId !== profileId) throw new PilotError('not_found', 'No such checkout, or it is too old.')
  return s
}

export const PILOT_TOOLS: readonly Tool[] = [
  {
    name: 'search_products', title: 'Find products',
    description: `Products on sale at ${PILOT_SHOP_NAME}: item_id, title, price in whole Vietnamese đồng (VND), picture, page. An empty query lists everything. This is a staff test shop.`,
    input: z.object({ query: z.string().max(120).optional().describe('Words from the product name. Leave out to list everything.') }),
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    handler: async (_p, a) => ({
      merchant: PILOT_SHOP_NAME,
      items: (await pilotItems(a.query as string | undefined)).map((i) => ({ item_id: i.id, title: i.title, price: i.priceVnd, currency: 'VND', availability: 'in_stock', image_url: i.image, url: i.url })),
    }),
  },
  {
    name: 'create_checkout', title: 'Start a checkout',
    description: 'Start a checkout for one product. It charges nothing. Returns the total and a continue_url: show the person the product and total, then give them that link. They pay there, on eno.vn, from their own bank app.',
    input: z.object({
      item_id: z.string().max(64).describe('From search_products.'),
      quantity: z.number().int().min(1).max(MAX_QUANTITY).default(1).describe(`How many, 1 to ${MAX_QUANTITY}.`),
    }),
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false },
    handler: async (profileId, a) => {
      const rl = await rateLimit('mcp-pilot-create', profileId, CREATES_PER_HOUR, '1 h', { strict: true })
      if (!rl.success) throw new PilotError('rate_limited', 'Too many checkouts this hour. Try again later.')
      return assistantView(await create(profileId, a.item_id as string, a.quantity as number))
    },
  },
  {
    name: 'get_checkout', title: 'Read a checkout',
    description: 'The state of a checkout: requires_escalation (not finished: follow its message; the person pays on continue_url only when one is given), completed (eno.vn confirmed the money) or canceled. Never say it is paid unless the status is completed, and never ask for a second payment.',
    input: id,
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    handler: async (profileId, a) => assistantView(await own(profileId, a.checkout_id)),
  },
  {
    name: 'cancel_checkout', title: 'Cancel a checkout',
    description: 'Cancel a checkout whose QR has not been shown yet. After that it lapses by itself when unpaid.',
    input: id,
    annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: true, openWorldHint: false },
    handler: async (profileId, a) => assistantView(await cancel((await own(profileId, a.checkout_id)).session.id)),
  },
]
export const PILOT_TOOLS_BY_NAME = new Map(PILOT_TOOLS.map((t) => [t.name, t]))

export const pilotToolDescriptors = () => PILOT_TOOLS.map((t) => {
  const { $schema: _dialect, ...inputSchema } = z.toJSONSchema(t.input, { io: 'input' }) as Record<string, unknown>
  void _dialect
  return { name: t.name, title: t.title, description: t.description, inputSchema, annotations: { ...t.annotations } }
})

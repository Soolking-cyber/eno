import 'server-only'
import { db } from '@/lib/db'
import { generateWebhookSecret } from '@/lib/webhooks'

/** Registering a webhook, for every door: the dashboard (/api/webhooks), the partner API (/api/v1/webhooks) and MCP (register_webhook). */
export const WEBHOOK_EVENTS = ['listing.created', 'listing.updated', 'listing.status_changed', 'listing.deleted'] as const
export const MAX_HOOKS_PER_SHOP = 10

/**
 * The requested events as stored: names separated by spaces, or "*" for all. Nothing asked for, "*" and ["*"] (how the lists
 * answer "all") are all of them. `unknown` is the first name that is none; null when `raw` is no list at all.
 */
export function webhookEvents(raw: unknown): { events: string } | { unknown: string | null } {
  if (raw == null) return { events: '*' }
  const list = Array.isArray(raw) ? raw : typeof raw === 'string' ? raw.split(/[\s,]+/) : null
  if (!list) return { unknown: null }
  const names = [...new Set(list.map((e) => String(e).trim()).filter(Boolean))]
  const unknown = names.find((e) => e !== '*' && !(WEBHOOK_EVENTS as readonly string[]).includes(e))
  if (unknown !== undefined) return { unknown }
  return { events: names.length === 0 || names.includes('*') ? '*' : names.join(' ') }
}

/** Counted and created under the shop's lock. Null when the shop has its MAX_HOOKS_PER_SHOP. */
export async function createWebhookEndpoint(sellerId: string, url: string, events: string) {
  const secret = generateWebhookSecret()
  return db.$transaction(async (tx) => {
    await tx.$executeRaw`select pg_advisory_xact_lock(hashtext(${`webhooks:${sellerId}`}))`
    if ((await tx.webhookEndpoint.count({ where: { sellerId } })) >= MAX_HOOKS_PER_SHOP) return null
    const hook = await tx.webhookEndpoint.create({
      data: { sellerId, url, events, secret },
      select: { id: true, url: true, events: true, enabled: true, failureCount: true, lastError: true, lastDeliveryAt: true, createdAt: true },
    })
    return { ...hook, secret }
  })
}

import 'server-only'
import { db } from '@/lib/db'
import { getCurrentProfile } from '@/lib/admin'

/**
 * The webhook, only if it belongs to the signed-in person's (business) shop — else null. ONE answer for three failures
 * (not signed in, not a business shop, someone else's webhook), so /api/webhooks/[id] is never an oracle for another shop's
 * endpoint ids (the why: src/app/api/webhooks/[id]/route.ts). Moved here from that route on 2026-12-01: a route file may
 * export only its handlers, and its GET (the signing secret) needs the same check.
 */
export async function ownedHook(id: string): Promise<{ sellerId: string; secret: string } | null> {
  const profile = await getCurrentProfile()
  if (!profile || profile.accountType !== 'business') return null
  const seller = await db.seller.findUnique({ where: { ownerId: profile.id }, select: { id: true } })
  if (!seller) return null
  const hook = await db.webhookEndpoint.findUnique({ where: { id }, select: { sellerId: true, secret: true } })
  return hook && hook.sellerId === seller.id ? hook : null
}

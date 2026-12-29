import { after } from 'next/server'
import { z } from 'zod'
import { ApiError } from '@/lib/api/api-error'
import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { syncBadgeToProfile } from '@/lib/native-push'
import { sendPushToProfile } from '@/lib/push'
import { rateLimit } from '@/lib/ratelimit'

export const dynamic = 'force-dynamic'

const BODY_CAP = 64 * 1024
/** Above what several chats at once send one person. */
const PER_PERSON = 60

/** The Rust service cuts its texts to these lengths itself (rust/crates/eno-trust/src/push.rs). */
const text = (max: number) => {
  const one = z.string().max(max)
  return z.union([one, z.strictObject({ vi: one, en: one })])
}
const push = z.strictObject({
  title: text(200), body: text(500).optional(),
  // A thread or a case, and nothing else that a tap could open.
  url: z.string().regex(/^\/(?:messages|disputes)\/[\w-]{1,64}$/).optional(), tag: z.string().regex(/^[\w-]{1,80}$/).optional(),
  badge: z.number().int().optional(), silent: z.boolean().optional(), ring: z.boolean().optional(),
})
const delivery = z.strictObject({
  urgency: z.enum(['very-low', 'low', 'normal', 'high']).optional(), ttlSec: z.number().int().nonnegative().optional(),
  topic: z.string().regex(/^[\w-]{1,32}$/).optional(), skipBadge: z.boolean().optional(),
})
/** Without `push`: only the number on the icon of the person's iPhones. */
const pushRequest = z.strictObject({ to: z.uuid(), push: push.optional(), delivery: delivery.optional() })

/**
 * The Rust service saved something a person hears of on their devices. The keys of the push services and the addresses of the devices stay
 * here, so every push leaves from one place, whichever server did the saving. Called once, after the commit.
 *
 * ⛔ NEVER REPEAT A CALL: it is not idempotent, and a device would ring twice. The answer comes before the push goes out, so a caller that
 * got none does not know: it leaves it at that.
 */
export const POST = neverStored(route(
  { auth: 'internal', body: pushRequest, maxBodyBytes: BODY_CAP },
  async ({ body }) => {
    // Each kind by itself: many chats must not use up what a case says.
    const kind = !body.push ? 'badge' : body.push.url?.startsWith('/disputes/') ? 'case' : 'chat'
    const { success } = await rateLimit('internal-push', `${body.to}:${kind}`, PER_PERSON, '1 m')
    if (!success) throw new ApiError('rate_limited', 429)
    after(async () => { await (body.push ? sendPushToProfile(body.to, body.push, body.delivery) : syncBadgeToProfile(body.to)) })
    return { ok: true }
  },
))

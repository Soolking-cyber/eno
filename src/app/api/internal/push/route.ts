import { after } from 'next/server'
import { z } from 'zod'
import { route } from '@/lib/api/handler'
import { neverStored } from '@/lib/api/internal-caller'
import { syncBadgeToProfile } from '@/lib/native-push'
import { sendPushToProfile } from '@/lib/push'

export const dynamic = 'force-dynamic'

const BODY_CAP = 64 * 1024

const text = z.union([z.string(), z.strictObject({ vi: z.string(), en: z.string() })])
const push = z.strictObject({
  title: text, body: text.optional(), url: z.string().optional(), tag: z.string().optional(),
  badge: z.number().int().optional(), silent: z.boolean().optional(), ring: z.boolean().optional(),
})
const delivery = z.strictObject({
  urgency: z.enum(['very-low', 'low', 'normal', 'high']).optional(), ttlSec: z.number().int().nonnegative().optional(),
  topic: z.string().optional(), skipBadge: z.boolean().optional(),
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
    after(async () => { await (body.push ? sendPushToProfile(body.to, body.push, body.delivery) : syncBadgeToProfile(body.to)) })
    return { ok: true }
  },
))

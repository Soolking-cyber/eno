// Who may open the ears: the other half of src/lib/concierge/own-ears.ts signEarsKey (its test runs both).
import { createHmac, timingSafeEqual } from 'node:crypto'

const used = new Map<string, number>()

/** `<open by>.<heard until>.<nonce>.<hmac>` (epoch ms) → until when this key's holder is heard, or null. */
export function admit(secret: string, key: string | undefined, now = Date.now()): number | null {
  const [by, until, nonce, sig, more] = (key ?? '').split('.')
  if (!by || !until || !nonce || !sig || more !== undefined) return null
  const want = createHmac('sha256', secret).update(`${by}.${until}.${nonce}`).digest(), got = Buffer.from(sig, 'hex')
  if (got.length !== want.length || !timingSafeEqual(got, want)) return null
  if (!(Number(by) >= now) || !(Number(until) > now)) return null
  for (const [n, t] of used) if (t < now) used.delete(n)
  if (used.has(nonce)) return null
  used.set(nonce, Number(by))
  return Number(until)
}

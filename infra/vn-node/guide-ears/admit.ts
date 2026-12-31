// Who may open the ears: the other half of src/lib/concierge/own-ears.ts signEarsKey (its test runs both).
import { createHmac, timingSafeEqual } from 'node:crypto'

const used = new Map<string, number>()
/** A visitor without an account, heard for one answer ("Say it", own-ears.ts guestEars): their key's nonce starts with this, under the signature. */
const GUEST = 'g'
/** One answer is 10 s, and its last words. */
export const GUEST_MS = 12_000
/**
 * ⛔ And this many messages, one of them "that was all". Each costs work however little sound it holds, and a reader still busy a minute
 * after its person left ends the server (LET_GO_MS), a member's talk with it: 190,000 tiny messages did (measured 2026-12-31).
 * The page sends about 125 (0.1 s each); 20 ms pieces are 600.
 */
export const GUEST_MESSAGES = 700

export const isGuest = (key: string | undefined): boolean => key?.split('.')[2]?.startsWith(GUEST) ?? false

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

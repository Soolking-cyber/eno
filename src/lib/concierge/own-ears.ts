import 'server-only'
import { createHmac, randomBytes } from 'node:crypto'
import { kv } from '@/lib/ratelimit'
import { logWarn } from '@/lib/log'
import { isStaffProfile } from '@/lib/user-blocks'
import { SITE_NAME } from '@/lib/edition'
import { STAFF_SESSION_MINUTES } from './config'

/**
 * THE GUIDE'S OWN EARS (owner, 2026-12-29: "replace eno apps assistant stt with it", then "open it for the admin account
 * only", and after trying it "enable it for everyone"): TinyASR on eno's server (infra/vn-node/guide-ears) in place of Soniox.
 * It speaks Soniox's protocol, so the page is given another address and nothing else. /privacy names both listeners.
 *
 * ⛔ SONIOX STANDS BEHIND IT: this gives a session its FIRST key only, and only while the server says it is free. A window
 * whose ears broke asks again (concierge-frame.tsx) and is given Soniox.
 * Off: unset GUIDE_EARS_URL, or stop the container.
 */
const HOST = /^(?:eno-guide-ears|localhost|127\.0\.0\.1)$/
/** The path nginx hands to the ears (infra/vn-node/nginx/eno.conf). Under /api, which no Worker counts. */
export const EARS_PATH = '/api/guide-ears'
const HEALTH_WAIT_MS = 400
const SITE = new URL(process.env.NEXT_PUBLIC_APP_URL || `https://${SITE_NAME}`).origin

function earsConfig(): { url: string; key: string } | null {
  const url = process.env.GUIDE_EARS_URL?.trim()
  const key = process.env.GUIDE_EARS_KEY?.trim()
  if (!url || !key || key.length < 32) return null
  try {
    const u = new URL(url)
    return u.protocol === 'http:' && HOST.test(u.hostname) ? { url: u.origin, key } : null
  } catch {
    return null
  }
}

/** `<open by>.<heard until>.<nonce>.<hmac>`, epoch ms; server.ts admit() reads it, once. */
export function signEarsKey(secret: string, openBy: number, until: number, nonce = randomBytes(12).toString('hex')): string {
  const claim = `${Math.round(openBy)}.${Math.round(until)}.${nonce}`
  return `${claim}.${createHmac('sha256', secret).update(claim).digest('hex')}`
}

/** How many more people (or guests) the ears can hear now, or null: they did not say. Ears from before guests say no `guests`. */
async function places(url: string, of: 'free' | 'guests' = 'free'): Promise<number | null> {
  const well = await fetch(`${url}/health`, { signal: AbortSignal.timeout(HEALTH_WAIT_MS), cache: 'no-store' })
  const free = well.ok ? ((await well.json()) as { free?: unknown; guests?: unknown })[of] : null
  return typeof free === 'number' ? free : null
}
/** Where the page finds them: nginx's path on this site. Ears on the same machine (a developer's) are asked directly. */
const address = (url: string) => `${(/\/\/(?:localhost|127\.0\.0\.1)(?::|$)/.test(url) ? url : SITE).replace(/^http/, 'ws')}${EARS_PATH}`

/** A guest's key opens within this, and is heard at most GUEST_MS from there (the ears cut it: infra/vn-node/guide-ears/admit.ts). */
const GUEST_OPENS_MS = 10_000
const GUEST_HEARD_MS = 12_000
/**
 * A key for ONE ANSWER of a visitor without an account (the mascot's "Say it", owner 2026-12-31), or null: not now. Never throws.
 * ⛔ No Soniox behind this one, and only where the ears say they have a place for a guest: the last is a member's, ears without a guest's limits (an older image)
 * offer none, and they themselves refuse a guest the last place
 * (the nonce's `g`, under the signature). Limits and the daily cap: api/concierge/guest-ears.
 */
export async function guestEars(): Promise<{ apiKey: string; url: string } | null> {
  const cfg = earsConfig()
  if (!cfg) return null
  try {
    if (((await places(cfg.url, 'guests')) ?? 0) < 1) return null
    const opens = Date.now() + GUEST_OPENS_MS
    return { apiKey: signEarsKey(cfg.key, opens, opens + GUEST_HEARD_MS, `g${randomBytes(12).toString('hex')}`), url: address(cfg.url) }
  } catch (e) {
    logWarn('[concierge] own ears did not answer a guest', { why: (e as Error)?.name ?? 'unknown' })
    return null
  }
}

/** A key and an address of eno's own ears for this session, or null: Soniox. Never throws. `stay`: the eno team's window has no idle
 *  close; a member's silent one gives its place to the next person. */
export async function ownEars(session: { id: string; deadline: number }, profileId: string): Promise<{ apiKey: string; url: string; stay: boolean } | null> {
  const cfg = earsConfig()
  if (!cfg) return null
  try {
    if ((await kv.set(`concierge:ears:${session.id}`, 1, { nx: true, ex: STAFF_SESSION_MINUTES * 60 + 60 })) !== 'OK') return null
    if (((await places(cfg.url)) ?? 0) < 1) { logWarn('[concierge] own ears are busy or not well: Soniox'); return null }
    return { apiKey: signEarsKey(cfg.key, Date.now() + 60_000, session.deadline), url: address(cfg.url), stay: await isStaffProfile(profileId).catch(() => false) }
  } catch (e) {
    logWarn('[concierge] own ears did not answer: Soniox', { why: (e as Error)?.name ?? 'unknown' })
    return null
  }
}

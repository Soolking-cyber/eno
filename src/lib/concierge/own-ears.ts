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

/** A key and an address of eno's own ears for this session, or null: Soniox. Never throws. `stay`: the eno team's window has no idle
 *  close; a member's silent one gives its place to the next person. */
export async function ownEars(session: { id: string; deadline: number }, profileId: string): Promise<{ apiKey: string; url: string; stay: boolean } | null> {
  const cfg = earsConfig()
  if (!cfg) return null
  try {
    if ((await kv.set(`concierge:ears:${session.id}`, 1, { nx: true, ex: STAFF_SESSION_MINUTES * 60 + 60 })) !== 'OK') return null
    const well = await fetch(`${cfg.url}/health`, { signal: AbortSignal.timeout(HEALTH_WAIT_MS), cache: 'no-store' })
    const free = well.ok ? ((await well.json()) as { free?: unknown }).free : 0
    if (typeof free !== 'number' || free < 1) { logWarn('[concierge] own ears are busy or not well: Soniox', { status: well.status }); return null }
    return { apiKey: signEarsKey(cfg.key, Date.now() + 60_000, session.deadline), url: `${SITE.replace(/^http/, 'ws')}${EARS_PATH}`, stay: await isStaffProfile(profileId).catch(() => false) }
  } catch (e) {
    logWarn('[concierge] own ears did not answer: Soniox', { why: (e as Error)?.name ?? 'unknown' })
    return null
  }
}

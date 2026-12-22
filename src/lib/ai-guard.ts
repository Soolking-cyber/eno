import { NextResponse } from 'next/server'
import { getCurrentProfileId } from '@/lib/admin'
import { kv, rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'

// Single gate for every paid AI endpoint (concierge, classify, rephrase, visual-search).
// AI is LOGIN-ONLY + a hard per-account hourly cap so a bad actor (or a bot crawling the
// concierge) can't drain the Vertex/Gemini credits. Keyed on the Profile id, not the IP —
// once login is required the account is the accountable unit, and per-IP is spoofable
// behind the edge anyway. STRICT (fail-closed): if Redis is unreachable we DENY rather
// than let paid calls through. The global daily budget breakers inside each route are the
// second line of defence (total spend ceiling regardless of how many accounts pile on).
//
// Default 10/h fits the DISCOVERY routes (concierge, visual-search) — the open-ended
// credit-drain surface. The post-wizard AUTHORING routes pass their own higher limits
// (classify 40, rephrase 60) since a seller legitimately polishes/classifies many items.
export const AI_HOURLY_LIMIT = 10
// One GLOBAL daily ceiling shared by the DIRECT-Gemini routes (classify, rephrase,
// visual-search). Per-account caps bound one account; many OTP-verified accounts could
// still aggregate real Gemini spend — this bounds the total regardless of account count.
// The per-account check runs FIRST so a capped account never consumes global slots.
// Concierge OPTS OUT ({ skipGlobal }): it has its own daily breakers with a GRACEFUL
// degrade (heuristic answers instead of a 429), and charging it here would both hard-fail
// chat at the cap and let a chatty day switch off the sellers' authoring AI.
//
// ⛔ ONE SHARED POOL LET A FEW ACCOUNTS SWITCH AI OFF FOR EVERYONE (security review 2026-10-22, item 19). One account
// could take ~110 calls/hour across the authoring routes against a 2,000/day pool — ~19 accounts emptied it in an hour,
// after which classify, rephrase, visual search, the teacher bio rewrite and CV import all answered 429 until 00:00 UTC.
// Three changes, with the TOTAL daily spend ceiling unchanged at 2,000:
//   · a per-account DAILY cap per feature (AI_ACCOUNT_DAILY_LIMIT), so one account cannot spend a day's budget;
//   · a per-feature SHARE of the shared pool (AI_FEATURE_DAILY_SHARE), so one feature cannot drain the others;
//   · teacher onboarding (bio rewrite, CV import) draws on its own RESERVE (AI_TEACHER_RESERVE_DAILY), carved out of the
//     old 2,000 — so the shared pool is now 1,500 and a busy authoring day can no longer block teacher sign-up.
export const AI_GLOBAL_DAILY_LIMIT = 1500
export const AI_TEACHER_RESERVE_DAILY = 500
export const AI_FEATURE_DAILY_SHARE = 750
export const AI_ACCOUNT_DAILY_LIMIT = 150

/**
 * Charge one call against the shared daily pool, through the feature's share first. A feature that has used its share
 * is refused without touching the pool, so it cannot starve the rest. Strict: a limiter outage refuses (paid calls).
 */
export async function chargeAiGlobal(feature: string): Promise<boolean> {
  const share = await rateLimit(`ai-global-${feature}`, 'global', AI_FEATURE_DAILY_SHARE, '1 d', { strict: true })
  if (!share.success) return false
  const pool = await rateLimit('ai-global', 'global', AI_GLOBAL_DAILY_LIMIT, '1 d', { strict: true })
  return pool.success
}

/** Teacher onboarding's reserved daily budget — not the shared pool (item 19). */
export async function chargeAiTeacherReserve(): Promise<boolean> {
  return (await rateLimit('ai-global-teachers', 'global', AI_TEACHER_RESERVE_DAILY, '1 d', { strict: true })).success
}

/**
 * ⛔ THE LISTING PHOTO CHECK HAS ITS OWN CEILING, OUTSIDE THE 2,000 ABOVE (owner, 2026-11-15: no flyers or contact details
 * in listing photos). It is moderation of what someone chose to publish, not a feature a member asks for, and one backfill
 * day alone needs more than the whole authoring pool. Three lanes, so a sweep cannot starve a Publish; together they ARE
 * the ceiling (16,000 a day). EVERY model call is charged — a hedge's backup and a confirming second read too
 * (listing-photo-check.ts). Strict: an unreachable limiter refuses.
 */
export const AI_LISTING_PHOTO_LANES = { upload: 3_000, pass: 3_000, sweep: 10_000 } as const
export type PhotoCheckLane = keyof typeof AI_LISTING_PHOTO_LANES
export const AI_LISTING_PHOTO_DAILY = AI_LISTING_PHOTO_LANES.upload + AI_LISTING_PHOTO_LANES.pass + AI_LISTING_PHOTO_LANES.sweep

// ⚠️ A UTC-day counter, not rl_check: rl_check counts a refused call too, so a sweep that kept asking held its lane shut.
const laneKey = (lane: PhotoCheckLane) => `ai-global-listing-photos-${lane}:${new Date().toISOString().slice(0, 10)}`

/** One listing-photo model call, charged to its lane; a refusal is not counted. */
export async function chargeAiPhotoCheck(lane: PhotoCheckLane): Promise<boolean> {
  try {
    if ((await kv.incrby(laneKey(lane), 1, 2 * 86_400)) <= AI_LISTING_PHOTO_LANES[lane]) return true
    await kv.incrby(laneKey(lane), -1, 2 * 86_400)
  } catch { /* strict */ }
  return false
}

/** Room left in the lane today — read, never charged (asked before a download). */
export async function photoLaneOpen(lane: PhotoCheckLane): Promise<boolean> {
  try { return Number((await kv.get<number>(laneKey(lane))) ?? 0) < AI_LISTING_PHOTO_LANES[lane] } catch { return false }
}

/**
 * A member's own Publish checks, per PHOTO, asked BEFORE the upload lane (item 19's lesson: a few accounts must not spend
 * everyone's lane). Over it, the photo is checked from the cache only and published; the pass decides. A guest gets no
 * paid check at all (/api/upload). Strict.
 */
export const AI_LISTING_PHOTO_ACCOUNT = { hour: 40, day: 120 } as const
export async function chargeAccountPhotoCheck(profileId: string): Promise<boolean> {
  if (!(await rateLimit('ai-listing-photos-account-h', profileId, AI_LISTING_PHOTO_ACCOUNT.hour, '1 h', { strict: true })).success) return false
  return (await rateLimit('ai-listing-photos-account-d', profileId, AI_LISTING_PHOTO_ACCOUNT.day, '1 d', { strict: true })).success
}

type Gate = { ok: true; profileId: string } | { ok: false; res: NextResponse }

/**
 * ⛔ A GUEST'S PHOTO FILL (owner, 2026-12-22, hub question 52: "for guests too … a few fills a day, so it cannot be abused").
 * The post form is filled before sign-in, so its photo fill is the one member feature a guest may use. Its budget is its
 * OWN, never the members' pool above: guests cannot spend a seller's fills, and the day's bill for them is capped (about
 * $0.01 a photo × 300). Counted per internet address, and higher than one person needs because a Vietnamese mobile network
 * puts many phones behind one. An address nobody can name (off the edge, or none) gets nothing.
 */
export const AI_GUEST_DAILY_LIMIT = 10
export const AI_GUEST_GLOBAL_DAILY = 300
async function guestMay(name: string, req: { headers: Headers }): Promise<boolean> {
  const ip = clientIp(req)
  if (ip === 'off-edge' || ip === 'anon') return false
  if (!(await rateLimit(`ai-guest-${name}`, ip, AI_GUEST_DAILY_LIMIT, '1 d', { strict: true })).success) return false
  return (await rateLimit(`ai-guest-global-${name}`, 'global', AI_GUEST_GLOBAL_DAILY, '1 d', { strict: true })).success
}

/** aiGuard for a feature a signed-out visitor may use too (guestMay); a member is held to aiGuard's own limits. */
export async function aiGuardOrGuest(name: string, req: { headers: Headers }, hourlyLimit: number = AI_HOURLY_LIMIT): Promise<{ ok: true } | { ok: false; res: NextResponse }> {
  if (await getCurrentProfileId()) return aiGuard(name, hourlyLimit)
  if (await guestMay(name, req)) return { ok: true }
  return { ok: false, res: NextResponse.json({ error: 'auth_required' }, { status: 401 }) }
}

export async function aiGuard(name: string, hourlyLimit: number = AI_HOURLY_LIMIT, opts?: { skipGlobal?: boolean }): Promise<Gate> {
  const profileId = await getCurrentProfileId()
  if (!profileId) return { ok: false, res: NextResponse.json({ error: 'auth_required' }, { status: 401 }) }
  const limit = await rateLimit(`ai-${name}`, profileId, hourlyLimit, '1 h', { strict: true })
  if (!limit.success) return { ok: false, res: NextResponse.json({ error: 'rate_limited' }, { status: 429 }) }
  // Per-account daily cap, BEFORE the global charge, so a capped account never consumes pool slots (item 19).
  const daily = await rateLimit(`ai-${name}-day`, profileId, AI_ACCOUNT_DAILY_LIMIT, '1 d', { strict: true })
  if (!daily.success) return { ok: false, res: NextResponse.json({ error: 'rate_limited' }, { status: 429 }) }
  if (!opts?.skipGlobal) {
    if (!(await chargeAiGlobal(name))) return { ok: false, res: NextResponse.json({ error: 'rate_limited' }, { status: 429 }) }
  }
  return { ok: true, profileId }
}

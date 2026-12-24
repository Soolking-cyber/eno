import 'server-only'
import { isIP } from 'node:net'
import { after } from 'next/server'
import { headers } from 'next/headers'
import { clientIp } from './client-ip'
import { logError } from './log'
import { prismaSql, type Sql } from './outcome-store'
import { isMissingTable } from './user-blocks'

/**
 * SIGN-IN RECORDS (2026-12-13, owner) — which address an account signed in and out from.
 *
 * WHY: Decree 333/2026/NĐ-CP Art 16.6(b)–(c) — system logs hold at least the account, the sign-in and sign-out times, the IP address and
 * the source port, retrievable for at least 12 months. GoTrue's own log (auth.audit_log_entries) already keeps the account and the times,
 * also after the account is deleted, but no address; `auth.sessions.ip` goes with the session, and for a sign-in our server completes it is
 * our server's address. This table adds the address. ⚠️ NOT the source port: Cloudflare gives the origin none.
 *
 * HOW: `noteSession` is called where every signed-in request's JWT is verified locally (src/lib/admin.ts currentClaims) and writes each
 * session once — in practice seconds after the sign-in, from the notifications read every page makes. `noteSignOut` is called by the
 * sign-out button's own request and by a self-service account deletion. A session ended any other way (from another device, by an
 * administrator) keeps `signed_out_at` null; GoTrue's log and compliance_audit hold those times. The daily sweep stamps `ended_seen_at` on both.
 *
 * ⛔ IT MAY NEVER BLOCK OR FAIL A REQUEST: every step is caught, the write runs after the response, and any failure pauses the
 * per-request writes for a minute (that hook sits on paths that are otherwise zero-database).
 * ⛔ ACCOUNT ERASURE DOES NOT TOUCH THIS TABLE (src/lib/core/account-erasure.ts): keeping it is the point, and /privacy says so.
 * ⛔ ON BY DEFAULT, because /privacy says it happens: run scripts/sign-in-record-ddl.mjs BEFORE the deploy. Without the table nothing is
 * written, one error a minute is logged and the daily sweep's cron answers 500. SIGN_IN_RECORD=0 is the emergency stop.
 */
const on = () => process.env.SIGN_IN_RECORD !== '0'

/** 12 months and a month of slack — the nginx logs' own 400 days (infra/vn-node/nginx/logrotate-nginx.conf). */
export const SIGN_IN_RETENTION_DAYS = 400
const PAUSE_MS = 60_000
const NOTED_MAX = 20_000
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

/** Sessions this process has written (or is writing). Bounded: cleared when full, and a repeat write changes nothing. */
const noted = new Set<string>()
let pausedUntil = 0
export function resetSignInRecordForTests(): void { noted.clear(); pausedUntil = 0 }

export type SessionRef = { sessionId: string; profileId: string; signedInAt: Date }
type Claims = Record<string, unknown> | null | undefined

/** The session a VERIFIED token names. The time is the earliest sign-in step in `amr` (kept across refreshes); `iat` only when there is none. */
export function sessionOf(claims: Claims): SessionRef | null {
  const { session_id: sessionId, sub, amr, iat } = claims ?? {}
  if (typeof sessionId !== 'string' || !UUID_RE.test(sessionId) || typeof sub !== 'string' || !UUID_RE.test(sub)) return null
  const steps = (Array.isArray(amr) ? amr : [])
    .map((s) => (s as { timestamp?: unknown } | null)?.timestamp)
    .filter((t): t is number => typeof t === 'number' && t > 0)
  const seconds = steps.length ? Math.min(...steps) : typeof iat === 'number' && iat > 0 ? iat : Math.floor(Date.now() / 1000)
  return { sessionId, profileId: sub, signedInAt: new Date(seconds * 1000) }
}

/** The visitor's own address, or null when the request cannot prove one (client-ip.ts 'off-edge' / 'anon'). */
export function addressOf(h: Headers): string | null {
  const ip = clientIp(h)
  return isIP(ip) ? ip : null
}

// The auth server's own creation time when the session is still there; the token's otherwise.
const SIGNED_IN = `COALESCE((SELECT s.created_at FROM auth.sessions s WHERE s.id = $1::uuid), $3::timestamptz)`

export async function insertSignIn(sql: Sql, s: SessionRef, ip: string): Promise<void> {
  await sql.exec(
    `INSERT INTO public.sign_in_record (session_id, profile_id, signed_in_at, first_seen_ip)
     VALUES ($1::uuid, $2::uuid, ${SIGNED_IN}, $4::inet) ON CONFLICT (session_id) DO NOTHING`,
    [s.sessionId, s.profileId, s.signedInAt.toISOString(), ip],
  )
}

/** An upsert: the sign-in row may not be there yet (both writes run after a response). The LATEST sign-out stands: one that
 *  failed leaves the person signed in, and the next is the real one. */
export async function insertSignOut(sql: Sql, s: SessionRef, ip: string | null): Promise<void> {
  await sql.exec(
    `INSERT INTO public.sign_in_record (session_id, profile_id, signed_in_at, first_seen_ip, signed_out_at, sign_out_ip)
     VALUES ($1::uuid, $2::uuid, ${SIGNED_IN}, $4::inet, now(), $4::inet)
     ON CONFLICT (session_id) DO UPDATE SET signed_out_at = now(), sign_out_ip = EXCLUDED.sign_out_ip
       WHERE sign_in_record.profile_id = EXCLUDED.profile_id`,
    [s.sessionId, s.profileId, s.signedInAt.toISOString(), ip],
  )
}

function paused(e: unknown, op: string): void {
  pausedUntil = Date.now() + PAUSE_MS
  logError(e, { op })
}

/**
 * Called with the claims of every locally verified request. One Set lookup for a session already written.
 * `address`: the visitor's, when the caller knows it from elsewhere than this request's headers (api/internal/session).
 */
export async function noteSession(claims: Claims, address?: string): Promise<void> {
  if (!on() || Date.now() < pausedUntil) return
  const s = sessionOf(claims)
  if (!s || noted.has(s.sessionId)) return
  // ⛔ BEFORE ANY AWAIT: a page load sends several requests at once, and only one of them may write.
  if (noted.size >= NOTED_MAX) noted.clear()
  noted.add(s.sessionId)
  try {
    // ⛔ READ HERE, NOT INSIDE after(): headers() throws there when the caller is a page render.
    const ip = address ?? addressOf(await headers())
    if (!ip) { noted.delete(s.sessionId); return } // no address, nothing this table adds: the next request may have one
    after(async () => {
      try { await insertSignIn(prismaSql, s, ip) } catch (e) { noted.delete(s.sessionId); paused(e, 'sign-in-record.signIn') }
    })
  } catch {
    noted.delete(s.sessionId) // outside a request (a script, a build): nothing to note
  }
}

/** The person signed out here, or deleted the account. Written after the response: nobody waits for it, and it never throws. */
export function noteSignOut(claims: Claims, h: Headers): void {
  if (!on()) return
  const s = sessionOf(claims)
  if (!s) return
  const ip = addressOf(h)
  const write = async () => { try { await insertSignOut(prismaSql, s, ip) } catch (e) { paused(e, 'sign-in-record.signOut') } }
  try { after(write) } catch { void write() } // no request scope: write now
}

/**
 * The daily sweep: stamp every session the auth server no longer holds, then delete what is past the period COUNTED FROM THAT STAMP — never
 * from a sign-out note, which a failed sign-out also leaves. A session still held has no stamp, so its row stays. The stamp is never earlier
 * than the real end, so nothing goes early. ⛔ No table = an error, never a quiet 0.
 */
export async function sweepSignInRecords(sql: Sql = prismaSql): Promise<number> {
  await sql.exec(
    `UPDATE public.sign_in_record r SET ended_seen_at = now()
     WHERE r.ended_seen_at IS NULL AND NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = r.session_id)`,
  )
  return sql.exec(`DELETE FROM public.sign_in_record WHERE ended_seen_at < now() - interval '${SIGN_IN_RETENTION_DAYS} days'`)
}

export type SignInExport = {
  /** This table: one row a session, since it began. */
  sessions: Array<{ signedInAt: Date; firstSeenAt: Date; ip: string | null; signedOutAt: Date | null; signOutIp: string | null; endedSeenAt: Date | null }>
  /** GoTrue's own log: every sign-in and sign-out it wrote down, older ones too — the time only (it holds no address). `user_signedup` is
   *  how it writes an account's first sign-in. Null when it cannot be read here — said, not hidden. */
  log: Array<{ action: string; at: Date }> | null
}
/** The person's own sign-in records, for the data export: both places /privacy speaks of. `sessions` is [] before the table exists. */
export async function signInExportOf(profileId: string, sql: Sql = prismaSql): Promise<SignInExport> {
  const sessions = await sql.query<SignInExport['sessions'][number]>(
    `SELECT signed_in_at AS "signedInAt", first_seen_at AS "firstSeenAt", host(first_seen_ip) AS ip, signed_out_at AS "signedOutAt",
            host(sign_out_ip) AS "signOutIp", ended_seen_at AS "endedSeenAt"
     FROM public.sign_in_record WHERE profile_id = $1::uuid ORDER BY signed_in_at`,
    [profileId],
  ).catch((e: unknown) => { if (isMissingTable(e)) return []; throw e })
  const log = await sql.query<NonNullable<SignInExport['log']>[number]>(
    `SELECT payload->>'action' AS action, created_at AS at FROM auth.audit_log_entries
     WHERE payload->>'actor_id' = $1 AND payload->>'action' IN ('login','logout','user_signedup') ORDER BY created_at`,
    [profileId],
  ).catch(() => null)
  return { sessions, log }
}

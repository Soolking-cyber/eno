import { logError } from './log'

/**
 * Tells the server a person is signing out HERE (POST /api/auth/signed-out → src/lib/sign-in-record.ts: the sign-out time and address the
 * law asks for). Call it just before supabase.auth.signOut(), with the session's own access token.
 * ⛔ NOT AWAITED, ON PURPOSE: on a shared device the sign-out must not wait for a note; `keepalive` lets it finish if the page goes away.
 * ⛔ THE TOKEN, NEVER THE COOKIE (`credentials: 'omit'`): a server client that reads the session cookie may refresh it and answer with a
 * NEW one, and that answer could land after the sign-out cleared the old (commit gate, 2026-12-13). The token alone names the session.
 */
export function noteSigningOut(accessToken: string | undefined): void {
  if (!accessToken) return
  try {
    void fetch('/api/auth/signed-out', { method: 'POST', keepalive: true, credentials: 'omit', headers: { authorization: `Bearer ${accessToken}` } }).catch((e) => logError(e, { op: 'sign-out-note' }))
  } catch { /* the sign-out goes ahead */ }
}

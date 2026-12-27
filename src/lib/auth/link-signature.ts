import 'server-only'
import crypto from 'node:crypto'

/**
 * The signature on an emailed sign-in link (`/auth/confirm?token_hash=…&sig=…`).
 *
 * GoTrue's `token_hash` for an emailed token is a plain digest of the address and the short code, so it is not a secret of its
 * own. The link therefore also carries a keyed signature over the hash and its type, and /auth/confirm asks GoTrue only when it
 * matches: a link counts because WE sent it. Same construction as src/lib/unsubscribe-token.ts (HKDF to a key of its own).
 * No key = nothing signs and nothing passes; api/auth/email-link needs the same variable to mint at all.
 */
let cached: { from: string; key: Buffer } | null = null
function signingKey(): Buffer | null {
  const from = process.env.SUPABASE_SECRET_KEY
  if (!from) return null
  if (cached?.from !== from) {
    cached = { from, key: Buffer.from(crypto.hkdfSync('sha256', Buffer.from(from), Buffer.from('eno-signin-link-v1'), Buffer.from('email-sign-in-link'), 32)) }
  }
  return cached.key
}

export function signSignInLink(tokenHash: string, type: string): string | null {
  const key = signingKey()
  return key && tokenHash && type ? crypto.createHmac('sha256', key).update(`${type}\n${tokenHash}`).digest('base64url') : null
}

export function signInLinkIsOurs(tokenHash: string, type: string, sig: string | null): boolean {
  const expected = signSignInLink(tokenHash, type)
  if (!expected || !sig) return false
  const a = Buffer.from(sig), b = Buffer.from(expected)
  return a.length === b.length && crypto.timingSafeEqual(a, b) // it throws on a length mismatch
}

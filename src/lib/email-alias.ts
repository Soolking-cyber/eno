// One mailbox, one account.
//
// Supabase Auth keys accounts on the literal address string, so an address that is only a mail
// redirect into another mailbox would mint a SECOND account for what is physically the same
// inbox. An alias here resolves such an address to its canonical account BEFORE anything keys off
// it: the token is minted for the canonical account and mailed to that address.
//
// ⛔ THE MAP IS EMPTY SINCE 2026-12-12 (owner: "do permanent fix"). It held
// 'support@eno.vn' → 'support@eno.forum' from 2026-07-22, when support@eno.vn was a Cloudflare
// Email Routing redirect into the eno.forum mailbox (and a one-character slip had created a blank
// twin account). Both premises are gone: since 2026-10-05 support@eno.vn is its own mailbox on the
// eno.vn mail server (Cloudflare rule → the inbound Worker → mailcow), and since 2026-11-30 it is
// its own account, the owner of the eno Trading store. With the line in place, typing
// support@eno.vn minted a code for the eno.forum admin account and mailed it to the eno.forum
// mailbox, so the eno Trading account could not sign in by email and the codes never reached the
// inbox the owner reads. The eno.forum admin account still signs in with its own address or Google.
//
// ⚠️ Deliberately a fixed map, NOT a rule like "rewrite every @eno.vn to @eno.forum".
// A rule would silently merge unrelated staff addresses into one login the moment
// someone adds sales@ or billing@. New alias, new line here — and the line is a
// statement about mail routing, so it must be changed IN STEP with the actual routing
// config, never ahead of it. Adding an entry for an address that does NOT redirect
// hands that account's access to whoever owns the real mailbox.
const ALIASES: Readonly<Record<string, string>> = {}

/**
 * The address an account is keyed on. Input should already be trimmed + lowercased.
 * Returns the input unchanged when it isn't an alias, which is the overwhelming case.
 */
export function canonicalEmail(email: string): string {
  return ALIASES[email] ?? email
}

/** True when `email` is only a redirect, so no account may be created under it. */
export function isAliasEmail(email: string): boolean {
  return email in ALIASES
}

/**
 * ── THE ACCOUNT AN APP ASKED FOR (`login_hint`) — 2026-12-06 ──
 *
 * Muse's sign-in test sends `login_hint=ai-review@eno.vn` (and `prompt=login`) so that each reviewer account signs in as
 * itself. eno's consent screen used to ignore both: a browser already signed in as the owner went straight to Allow, and
 * five "test user" sign-ins in a row granted Muse the OWNER's real shop (12-06 16:52, and the 12-01 tool listing before
 * it). Now, when the hint is an email and the signed-in account's email is not that one, the consent screen offers no
 * Allow: it says which account the app asked for and offers to switch (src/app/[lang]/oauth/authorize/page.tsx).
 *
 * A hint that is not a plain email address is opaque by design (OpenID Connect Core §3.1.2.1): not compared, and never
 * shown. ⛔ ONLY A PLAIN ADDRESS IS EVER PRINTED (review 2026-12-06): any app can send any login_hint, and the screen is
 * eno's own, so "support@eno.vn — your account is locked, call …" must never render under eno's name.
 */
const PLAIN_EMAIL = /^[a-z0-9._%+-]{1,64}@[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,24}$/

/** The address an app asked for, lowercased, or null when the hint is not a plain email address (then it is ignored). */
export function emailLoginHint(loginHint: string | null | undefined): string | null {
  const hint = (loginHint || '').trim().toLowerCase()
  return hint.length <= 254 && PLAIN_EMAIL.test(hint) ? hint : null
}

export function wrongAccountForHint(loginHint: string | null | undefined, signedInEmail: string | null | undefined): boolean {
  const hint = emailLoginHint(loginHint)
  if (!hint) return false
  return (signedInEmail || '').trim().toLowerCase() !== hint
}

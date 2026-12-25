import { NextResponse } from 'next/server'
import { createSupabaseServer } from '@/lib/supabase/server'
import { rateLimit, kv } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { canonicalEmail } from '@/lib/email-alias'
import { normalizePhoneForRouting } from '@/lib/phone'
import { verifyTurnstile } from '@/lib/turnstile-verify'
import { db } from '@/lib/db'
import { route } from '@/lib/api/handler'
import { bodyTooLarge, readJsonCapped } from '@/lib/api/body'

// Password sign-in — eno.vn's own endpoint, deliberately NOT the client SDK's
// signInWithPassword.
//
// ⚠️ WHY THIS IS A SERVER ROUTE AND NOT A ONE-LINE CLIENT CALL. Both external reviewers
// landed on the same point at plan stage, and it is the whole reason this file exists:
// calling supabase.auth.signInWithPassword() from the browser hands the visitor GoTrue's
// raw error, and GoTrue distinguishes "no such user" from "wrong password". This app has
// spent real effort making account existence unknowable to an unauthenticated caller —
// api/auth/email-link returns a generic 200 for every outcome, and a wrong emailed code
// returns a byte-identical 403 whether or not the account exists. A client-side password
// call would have handed that back in a single line, and it would have been an ORACLE FOR
// EVERY EMAIL AND PHONE NUMBER ON THE PLATFORM, which is worse than the feature is worth.
// Routing it here means one generic failure for every cause, and our own rate limits.
//
// ⚠️⚠️ WE VERIFY THE CAPTCHA OURSELVES AND AUTHENTICATE WITH THE SERVICE-ROLE KEY, and the
// reason is the whole story of this route. The first version forwarded the token for Supabase
// to check. That could never have worked on this project, and it took three wrong guesses and
// finally the PRODUCTION LOGS to see it:
//
//   [auth/password] sign-in failed — email captcha_failed      (x8, every real attempt)
//
// The widget was fine and the token was real. Supabase validates it against the Turnstile
// SECRET held in its own dashboard, and that secret does not match this project's widget.
// Nothing else in the app exercises it — api/auth/email-link verifies Turnstile itself with
// TURNSTILE_SECRET_KEY — so the mismatch stayed invisible until a feature depended on it.
// Measured: OUR secret is valid (siteverify answers `invalid-input-response`, not
// `invalid-input-secret`, and site key + secret share the 0x4AAAAAADvY prefix).
//
// Rather than block on a dashboard change that cannot be made from here, this route owns the
// check, exactly as the email sender already does. Measured 2026-08-10: the password grant
// called with SERVICE-ROLE auth answers `invalid_credentials` rather than `captcha_failed` —
// GoTrue does not gate a service-role caller on its captcha — so verifying with our own secret
// and authenticating as the service role is a complete path with no second owner.
//
// ⚠️ THAT MAKES THIS ROUTE THE ONLY CAPTCHA ENFORCER ON THIS PATH. verifyTurnstile fails
// CLOSED once a secret is configured, the per-IP ceiling and per-identifier lockout still sit
// in front, and the partner gate below still admits one account — but if that call is ever
// deleted, nothing else stops automated password guessing at the platform's own rate.
//
// SESSION HANDLING. createSupabaseServer() is the @supabase/ssr cookie client, so a
// successful sign-in writes the auth cookies from here and the browser singleton picks the
// same session up — the password never passes through the client SDK, and no tokens travel
// back in this response body for a script to scrape.

/** Same ceiling the email sender uses for a typed address. */
const MAX_IDENTIFIER = 254
/** Long enough for a passphrase, bounded so a megabyte body cannot reach bcrypt. */
const MAX_PASSWORD = 200

// ⚠️ THE LOCKOUT COUNTS FAILURES, NOT ATTEMPTS — and it is NOT escalatingCooldown().
// The first version of this route reached for escalatingCooldown() because that is what
// api/auth/email-link uses, and it was wrong here in a way that only shows up on the happy
// path: rl_cooldown_claim() CLAIMS a step on every call, so it does not distinguish a
// failed sign-in from a successful one. A user who simply signed in five times would have
// been told to wait half an hour. Sends are the right shape for that helper (every send
// costs money and every send is the thing being limited); sign-ins are not, because the
// successful ones must be free.
//
// So: a counter in kv, incremented ONLY on failure and DELETED on success, carrying its own
// unlock deadline so the 429 can name a real wait.
// ⚠️ A FIXED WINDOW, NOT AN ESCALATING LADDER — AND THE LADDER WAS DEAD CODE.
// Round 2 of review said the counter must not grow forever (one wrong password per expiry
// pins a known address at the top step permanently — a denial of service on any account
// whose address you can spell). Round 3 then showed that the reset I added to fix that made
// the ladder UNREACHABLE: a lock always lands at n=5, waiting it out resets n to 1, so
// 300/900/1800 could never occur and an attacker simply got five fresh guesses every minute.
// I verified it by simulating the sequence rather than reasoning about it — n never exceeded 5.
//
// Those two findings are not both satisfiable by an escalating per-identifier lock: either
// serving a lock clears the run (ladder dead) or it does not (permanent lockout by a third
// party). So the escalation is gone. Five failures inside a fifteen-minute window locks the
// PASSWORD PATH for the remainder of that window, and the window then expires on its own.
//
// What makes that enough: this lock is defence in depth, not the primary control. Ahead of it
// sit Supabase's own captcha on the grant, Supabase's own rate limits, the project's password
// policy, and the per-IP ceiling above. And behind it, the account is never actually locked —
// a code or a magic link still signs the real owner in, which is the property that makes a
// bounded, non-escalating window the right trade here rather than a timid one.
const FAILURES_BEFORE_LOCK = 5
/** Failures are counted, and a lock lasts, within one window of this length. */
const FAILURE_WINDOW_SEC = 900

/**
 * A single failure shape for EVERY cause: no such account, no password set on the
 * account, wrong password, unconfirmed identity, phone provider disabled upstream.
 * ⚠️ Do not add a `reason` field, and do not vary the status. The whole point is that a
 * caller cannot tell these apart. `bad_credentials` is what the client renders as
 * "Wrong email or password" — the copy names both fields precisely so it implies nothing
 * about which one was recognised.
 */
const GENERIC_FAILURE = { error: 'bad_credentials' } as const

/**
 * Floor every failed attempt at the same wall-clock cost.
 *
 * ⚠️ A UNIFORM BODY IS NOT A UNIFORM ANSWER — codex raised this at plan stage and it is
 * the non-obvious half. GoTrue only reaches the bcrypt comparison when the account
 * actually exists, so "no such user" returns measurably FASTER than "wrong password", and
 * the difference is a timing oracle that says exactly what the status code refuses to. A
 * fixed floor costs a real user nothing (they are already waiting on a network round trip)
 * and removes the signal. The floor must sit ABOVE the slow path, not the fast one.
 *
 * ⚠️ THE BASELINE IS TAKEN IMMEDIATELY BEFORE THE UPSTREAM CALL, NOT AT THE TOP OF THE
 * HANDLER — and that distinction is the whole control. The first version started the clock
 * on entry, which a reviewer correctly identified as self-defeating: an attacker who
 * slow-drips the request body for a second (trivial, and the body is read before any of
 * this) exhausts the floor budget before the sign-in even starts, `failAfterFloor` then
 * pads by zero, and the raw fast-vs-slow difference is handed straight back. Measuring only
 * the span this function is actually trying to mask means body timing, rate-limit lookups
 * and lockout reads cannot eat it.
 */
const FAILURE_FLOOR_MS = 900

async function failAfterFloor(startedAt: number) {
  const elapsed = Date.now() - startedAt
  if (elapsed < FAILURE_FLOOR_MS) {
    await new Promise((r) => setTimeout(r, FAILURE_FLOOR_MS - elapsed))
  }
  return NextResponse.json(GENERIC_FAILURE, { status: 401 })
}

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/

/**
 * Is this account one we are willing to issue a session for?
 *
 * ⚠️ THE IDENTITY MUST BE CONFIRMED AND THE ACCOUNT MUST NOT BE BANNED, and we assert both here
 * rather than trusting the grant to have done it. The service-role call that lets us past
 * GoTrue's captcha may also put the request on its admin path, where those checks are reported
 * to be skipped. Unverified either way from outside — so this route does not rely on the answer.
 *
 * The stake is precisely the pre-hijacking case the whole feature is shaped around: an attacker
 * plants a password on victim@example.com, the victim never confirms, and without this an
 * unconfirmed account would still mint a session. That would make this route the delivery
 * mechanism for the attack it was written to narrow.
 *
 * A phone identity confirms via `phone_confirmed_at`, an email one via `email_confirmed_at`;
 * `confirmed_at` covers both on older shapes. Missing user object → refuse, because an
 * unknown account state is not a safe one.
 */
function isUsableAccount(user: unknown, viaEmail: boolean): boolean {
  if (!user || typeof user !== 'object') return false
  const u = user as { email_confirmed_at?: string | null; phone_confirmed_at?: string | null; banned_until?: string | null }
  if (u.banned_until && new Date(u.banned_until).getTime() > Date.now()) return false
  // ⚠️ THE CREDENTIAL USED MUST ITSELF BE CONFIRMED — "either one" is not good enough, and a
  // reviewer caught the first version accepting exactly that. An account whose EMAIL is
  // confirmed but whose phone never was would have been able to sign in BY PHONE, which is the
  // pre-hijacking shape wearing a different identifier: whoever attached that unverified phone
  // number is not established to be the account's owner. `confirmed_at` is gone from this check
  // for the same reason — it says "something was confirmed", not "this was".
  return viaEmail ? !!u.email_confirmed_at : !!u.phone_confirmed_at
}

/**
 * One phone number → one string, using the app's OWN normaliser rather than a second copy.
 *
 * ⚠️ THIS FILE USED TO HAND-ROLL IT, AND THAT WAS THE BUG. The local version did
 * `startsWith('0') ? '+84'+rest : '+'+digits`, which a reviewer showed mangles foreign
 * numbers — and because the result also KEYS THE LOCKOUT, an Australian mistyping
 * `0455 123 456` five times would have locked a real Vietnamese account out of password
 * sign-in. Exactly the cross-account denial of service the `@`-branch fix above exists to
 * stop, reached through a different door. Two normalisers is the actual defect; there is now
 * one, shared with the OTP path, so the string this produces is the same string the account
 * was created under.
 *
 * normalizePhoneForRouting returns bare digits; GoTrue wants E.164, hence the '+'.
 */
function canonicalPhone(input: string): string {
  const d = normalizePhoneForRouting(input)
  return d ? `+${d}` : ''
}

export const POST = route({ auth: 'public' }, async ({ req }) => {
  let body: { identifier?: string; password?: string; captchaToken?: string }
  try {
    // Capped (64 KB) before it is parsed: this runs before the captcha and every limiter.
    body = await readJsonCapped<typeof body>(req)
  } catch (e) {
    return bodyTooLarge(e) ?? NextResponse.json({ error: 'Bad request' }, { status: 400 })
  }
  // ⚠️ `null` IS VALID JSON. req.json() parses the body `null` successfully, and the very next
  // property read then throws — a 500 where a 400 was intended. Caught by a reviewer; the
  // `catch` above only covers UNPARSEABLE bodies, which is a different thing.
  if (!body || typeof body !== 'object') {
    return NextResponse.json({ error: 'Bad request' }, { status: 400 })
  }

  const typed = String(body.identifier || '').trim()
  const password = String(body.password || '')
  if (!typed || typed.length > MAX_IDENTIFIER || !password || password.length > MAX_PASSWORD) {
    // The caller's own input is malformed — safe to name, and it never reached an account.
    return NextResponse.json({ error: 'invalid_request' }, { status: 400 })
  }

  const ip = clientIp(req)

  // 1) Per-IP ceiling FIRST — the limit an attacker cannot shed by varying the identifier,
  //    and checking it before the per-account lockout means a spray across many accounts
  //    does not get a fresh lockout budget for each one. Same ordering, and the same
  //    reasoning, as api/auth/email-link. strict: a limiter outage DENIES, because the
  //    thing being protected here is every password on the platform.
  const ipLimit = await rateLimit('auth-password-ip', ip, 20, '15 m', { strict: true })
  if (!ipLimit.success) {
    return NextResponse.json({ error: 'rate_limited' }, { status: 429 })
  }

  // Normalise to the SAME string the account is keyed on before it is used for the lockout
  // or the upstream call. An email alias (support@eno.vn → support@eno.forum) must consume
  // the real account's lockout budget rather than getting its own.
  // ⚠️ AN "@" MAKES IT AN EMAIL, FULL STOP — IT MUST NEVER FALL THROUGH TO THE PHONE BRANCH.
  // A reviewer found a cross-account denial of service here: `84901234567@gmail` fails
  // EMAIL_RE (no dot in the domain), dropped to the phone branch, had its digits extracted to
  // `+84901234567`, and so burned the LOCKOUT BUDGET OF A PHONE ACCOUNT THE ATTACKER DOES NOT
  // OWN. Anyone could lock any number out of password sign-in by typing it into the email box
  // with a junk domain. Deciding the branch on "@" — rather than on whether the whole string
  // is a valid address — means a malformed email can only ever be rejected as a malformed
  // email, and can never be re-read as somebody else's identifier.
  const looksLikeEmail = typed.includes('@')
  if (looksLikeEmail && !EMAIL_RE.test(typed)) {
    return NextResponse.json({ error: 'invalid_request' }, { status: 400 })
  }
  const isEmail = looksLikeEmail
  const identifier = isEmail ? canonicalEmail(typed.toLowerCase()) : canonicalPhone(typed)
  // ⚠️ REJECT AN IDENTIFIER THAT NORMALISED TO NOTHING. A reviewer pointed out that the form
  // gates the password button on `email.includes('@')` while EMAIL_RE here also wants a dotted
  // domain, so `a@b` reaches this line, falls to the phone branch, strips to '' — and then
  // every such caller would share the single lockout key `pwfail:` and send an empty phone
  // upstream. Two disagreeing validators is the actual defect; this makes the stricter one
  // fail loudly instead of silently pooling unrelated callers into one bucket.
  if (!identifier) {
    return NextResponse.json({ error: 'invalid_request' }, { status: 400 })
  }

  // 2) Per-identifier failure lockout. Protects ONE account from a stuffing run that
  //    rotates IPs, which the per-IP ceiling cannot see. Four failures are free (a real
  //    person mistyping), then it climbs.
  //
  //    ⚠️ THE LOCKOUT IS NOT AN ORACLE, because it is keyed on the identifier the CALLER
  //    typed and applies whether or not that account exists. Locking only real accounts
  //    would have made the 429 itself the answer to "does this address exist?".
  //
  //    ⚠️ FAILS CLOSED. kv throws on a backend outage rather than returning a default, and
  //    a password endpoint with its lockout silently disabled is exactly the state an
  //    attacker wants. The passwordless routes stay up either way, so denying here costs a
  //    user one alternative rather than their account.
  const lockKey = `pwfail:${identifier}`
  let record: { n: number; until: number; startedAt?: number } | null
  try {
    record = await kv.get<{ n: number; until: number; startedAt?: number }>(lockKey)
  } catch (e) {
    console.error('[auth/password] lockout backend unavailable — denying', e)
    return NextResponse.json({ error: 'rate_limited' }, { status: 429 })
  }
  const now = Date.now()
  // The run is only current within one window; an older record is a fresh start, which is
  // what stops a slow drip from accumulating indefinitely.
  if (record && record.until <= now && record.until > 0) record = null
  if (record && now - (record.startedAt ?? 0) > FAILURE_WINDOW_SEC * 1000) record = null
  if (record && record.until > now) {
    const retryAfterSec = Math.ceil((record.until - now) / 1000)
    return NextResponse.json(
      { error: 'rate_limited', retryAfterSec },
      { status: 429, headers: { 'retry-after': String(retryAfterSec) } },
    )
  }

  // ⚠️ REQUIRE THE CAPTCHA TOKEN TO EXIST BEFORE THE PARTNER LOOKUP RUNS, and answer the same
  // 403 the upstream would. Found by live-testing the gate rather than reasoning about it: a
  // caller sending NO token got 401 for a non-partner (rejected locally) but 403 for a partner
  // (rejected by Supabase's captcha, further down the path) — so the pair of status codes was a
  // free "is this address an official partner?" enumerator for anyone with curl. Answering 403
  // for every token-less request removes that, and costs a real user nothing: the widget always
  // supplies one, and the client already refuses to post without it.
  //
  // ⚠️ THIS IS NOT A COMPLETE FIX AND SHOULD NOT BE READ AS ONE. A caller who sends a GARBAGE
  // token still gets 401-vs-403, because only Supabase can adjudicate the token and it is
  // single-use so we cannot check it first. Fully equalising would mean moving the partner gate
  // AFTER the upstream call — which would mean verifying planted passwords and then discarding
  // the resulting session, giving up the property that makes this gate worth having. The residual
  // leak is partner status, which is already public: partners carry a visible badge on their
  // storefront. Leaking "is public information" is an acceptable trade; leaking "does this
  // account exist" would not be.
  // ⚠️ THIS ROUTE REQUIRES TURNSTILE TO BE CONFIGURED, unlike every other caller of
  // verifyTurnstile. That helper returns TRUE when TURNSTILE_SECRET_KEY is unset — deliberate,
  // so an unconfigured preview is not bricked — which means a route relying on it alone has NO
  // captcha at all wherever the secret is missing. My first attempt to compensate was a check
  // that `body.captchaToken` is merely non-empty, and a reviewer immediately pointed out that
  // an attacker supplies "x". Presence proves nothing; only verification does.
  //
  // A password endpoint is the one place that trade is wrong: it is the only unauthenticated
  // path that accepts a guessable secret, so an unconfigured environment must lose the FEATURE
  // rather than lose the protection. Passwordless sign-in still works everywhere.
  if (!process.env.TURNSTILE_SECRET_KEY?.trim()) {
    console.error('[auth/password] TURNSTILE_SECRET_KEY not configured — refusing password sign-in')
    return NextResponse.json({ error: 'captcha_failed' }, { status: 403 })
  }
  if (!body.captchaToken) {
    return NextResponse.json({ error: 'captcha_failed' }, { status: 403 })
  }
  // ⚠️ OUR OWN SECRET, AND IT CONSUMES THE TOKEN — which is correct now rather than a problem,
  // because the token is no longer forwarded anywhere. A missing token and an invalid one get
  // the same 403: both mean "the check did not pass", and neither says anything about an account.
  if (!(await verifyTurnstile(body.captchaToken, ip, req.headers.get('host')))) {
    console.warn('[auth/password] captcha rejected —', body.captchaToken ? 'token present but INVALID (secret/sitekey mismatch?)' : 'NO token from the widget')
    return NextResponse.json({ error: 'captcha_failed' }, { status: 403 })
  }

  // ⚠️ THE TIMING BASELINE STARTS HERE, BEFORE THE PARTNER LOOKUP — NOT BEFORE THE UPSTREAM
  // CALL. A reviewer caught that gating on partner status creates a NEW timing oracle if the
  // floor only covers the Supabase round trip: a non-partner is rejected after one local DB
  // read while a partner pays a network call, so the two are trivially distinguishable by
  // latency even though the bodies are identical. Starting the clock before the read makes
  // "not a partner", "no such account" and "wrong password" cost the same wall time.
  // It still sits AFTER the body is read, so slow-dripping the body cannot exhaust the budget —
  // which is the separate attack an earlier round of review found.
  const startedAt = Date.now()

  // ⚠️⚠️ PASSWORD SIGN-IN IS RESTRICTED TO OFFICIAL PARTNER ACCOUNTS (owner, 2026-08-10).
  //
  // Partners are companies eno onboards and whose accounts eno creates itself. Everyone else
  // keeps magic link / emailed code / phone OTP / Google, which is how every account on this
  // platform is created anyway. The point is blast radius: a password planted on an ordinary
  // user's address cannot be spent HERE.
  //
  // ⛔ DO NOT MISREAD THIS AS CLOSING THE PRE-HIJACKING HOLE. IT DOES NOT, AND ONE OF THE TWO
  // REVIEWERS SAID IT DID. Supabase's own /auth/v1/token?grant_type=password is reachable with
  // the PUBLIC anon key — measured 2026-08-10, it answers `captcha_failed`, which proves it is
  // live and unauthenticated — and it never consults this flag. A Supabase session IS an eno
  // session (the app reads @supabase/ssr cookies and trusts getUser()), so an attacker holding
  // a planted password can authenticate around this route entirely. This gate narrows what OUR
  // surface will do; only the Supabase dashboard can narrow what Supabase will do.
  //
  // ⚠️ THE LOOKUP IS AN EXACT STRING MATCH, so the format we normalise TO must equal the format
  // Profile stores. Two reviewers flagged this as an untested assumption that would silently
  // deny the only account the feature exists for. Measured against production 2026-08-10 rather
  // than assumed: every Profile with a phone (10/10) stores it WITH a leading '+', which is what
  // canonicalPhone emits; zero profiles have a non-lowercase email, which is what the lowercase
  // + canonicalEmail path emits; and the one partner's address is already lowercase. The formats
  // agree today. If Profile ever starts storing a bare `84…`, this gate denies that partner
  // silently — they would fall back to a magic link, so it degrades rather than breaks, but the
  // symptom would be "password stopped working for one account" with nothing in the logs.
  //
  // FAILS CLOSED: a DB error denies. A partner whose Profile row is missing its mirrored email
  // is denied too, and that is the correct trade — they fall back to a magic link, which always
  // works, rather than us loosening the gate to catch a case that should not occur.
  let isPartner = false
  try {
    const owner = await db.profile.findFirst({
      where: isEmail ? { email: identifier } : { phone: identifier },
      select: { seller: { select: { officialPartner: true } } },
    })
    isPartner = owner?.seller?.officialPartner === true
  } catch (e) {
    console.error('[auth/password] partner lookup failed — denying', e)
    return failAfterFloor(startedAt)
  }
  if (!isPartner) {
    // ⚠️ NOT COUNTED TOWARD THE LOCKOUT, and both reviewers agreed on why: no credential was
    // checked, so there is nothing to throttle — and counting it would hand an attacker a
    // trivial way to lock ORDINARY users out of a path they never use, purely by naming them.
    return failAfterFloor(startedAt)
  }

  // ⚠️ THE GRANT IS CALLED DIRECTLY WITH THE SERVICE-ROLE KEY, not through the anon client,
  // because that is precisely what skips GoTrue's captcha — the one this project cannot
  // satisfy (see the header). The SSR cookie client still establishes the session afterwards,
  // so the browser ends up with exactly the cookies any other sign-in would have written.
  const sb = await createSupabaseServer()
  const grantBody = isEmail ? { email: identifier, password } : { phone: identifier, password }
  let session: { access_token: string; refresh_token: string } | null = null
  // `fault`: the answer says nothing about the account or the password (see the count below).
  let error: { code?: string; message?: string; fault?: boolean } | null = null
  // ⚠️ FAIL CLOSED ON MISSING CONFIG. Without this the headers below interpolate the string
  // "undefined", every sign-in breaks, and the failure is a generic 401 that looks like a wrong
  // password — an outage disguised as user error. A reviewer caught that the test even asserted
  // the broken state by expecting "undefined".
  const serviceKey = process.env.SUPABASE_SECRET_KEY
  const supabaseUrl = process.env.NEXT_PUBLIC_SUPABASE_URL
  if (!serviceKey || !supabaseUrl) {
    console.error('[auth/password] SUPABASE_SECRET_KEY or NEXT_PUBLIC_SUPABASE_URL missing — denying')
    return failAfterFloor(startedAt)
  }
  try {
    const res = await fetch(`${supabaseUrl}/auth/v1/token?grant_type=password`, {
      method: 'POST',
      headers: {
        apikey: serviceKey,
        Authorization: `Bearer ${serviceKey}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(grantBody),
    })
    const json = await res.json().catch(() => ({}))
    // ⚠️ BOTH TOKENS, NOT JUST THE ACCESS ONE. setSession needs the refresh token too; accepting
    // a partial response would create a session that cannot be refreshed and dies in an hour.
    if (!res.ok || !json.access_token || !json.refresh_token) {
      // 401 = the auth server refused OUR key; an accepted password whose answer lacks a token is its fault too.
      error = { code: json.error_code || `http_${res.status}`, message: json.msg, fault: res.ok || res.status === 401 || res.status === 429 || res.status >= 500 }
    } else if (!isUsableAccount(json.user, isEmail)) {
      // ⚠️⚠️ WE CHECK CONFIRMATION AND BANS OURSELVES — DO NOT DELETE THIS BECAUSE "GoTrue DOES
      // IT". A reviewer's claim that a service-role grant SKIPS GoTrue's own email-confirmed and
      // banned checks is exactly the kind of thing that is catastrophic if true and unverifiable
      // from here: it would mean an attacker who planted a password on an address the real owner
      // has never confirmed could sign in as them — turning this route from a narrowing of the
      // pre-hijacking risk into the thing that delivers it. Rather than depend on the answer,
      // the route enforces it. If GoTrue also enforces it, this is redundant and free.
      error = { code: 'account_not_usable' }
    } else {
      const { error: setErr } = await sb.auth.setSession({
        access_token: json.access_token,
        refresh_token: json.refresh_token,
      })
      if (setErr) error = { code: 'set_session_failed', message: setErr.message, fault: true }
      else session = { access_token: json.access_token, refresh_token: json.refresh_token }
    }
  } catch (e) {
    error = { code: 'network', message: (e as Error)?.message, fault: true }
  }
  const data = { session }

  if (error || !data.session) {
    // ⚠️ LOG THE CAUSE, RETURN NONE OF IT. Operators need to tell "wrong password" from
    // "phone logins are disabled on this project" — the second is a dashboard state that
    // would otherwise look exactly like every user suddenly forgetting their password.
    console.warn('[auth/password] sign-in failed —', isEmail ? 'email' : 'phone', error?.code || error?.message || 'no session returned')

    // ⚠️⚠️ A CAPTCHA REJECTION IS NOT A FAILED PASSWORD, AND COUNTING IT WAS A DENIAL OF
    // SERVICE ON EVERY ACCOUNT. Found by a reviewer on the finished diff, and it is the worst
    // bug this route has had. Supabase validates the Turnstile token BEFORE it looks at any
    // credential, so an attacker could curl this endpoint five times with a junk password and
    // an empty captchaToken — never solving a challenge, never guessing anything — and lock
    // the real owner out of password sign-in. The victim needs only to have an address the
    // attacker can spell, and every seller's is effectively public.
    //
    // The response is UNCHANGED (same 401, same body, same floor) — only our own counter
    // learns the difference, so this cannot become an oracle. It also fixes the honest case:
    // a visitor whose widget fails no longer burns one of their five attempts.
    // ⚠️ A CAPTCHA REJECTION IS TOLD TO THE USER, AND THAT IS SAFE. Every other cause collapses
    // into one 401, but this one gets its own 403 — because a captcha verdict is about the
    // REQUEST, not the account, so it reveals nothing about whether an identity exists. Keeping
    // it generic was actively harmful: a reviewer pointed out that a visitor whose token is
    // rejected upstream (low trust score, expiry, a blocked widget) would be told "Wrong email
    // or password" no matter how carefully they retyped a password that was correct all along.
    // It also must not count toward the lockout, for the DoS reason below.
    const captchaRejected = error?.code === 'captcha_failed' || /captcha/i.test(error?.message || '')
    if (captchaRejected) return NextResponse.json({ error: 'captcha_failed' }, { status: 403 })

    // ⛔ A FAULT IS NOT A FAILED GUESS. An outage, the upstream's own rate limit, a time-out or a session that could not be
    // set says nothing about the password: counted, five tries during a blip locked out a correct one. Everything that IS
    // about the account counts, an unconfirmed or unusable one included. The answer is the same 401 either way, and the
    // per-IP ceiling above still bounds every attempt.
    if (error?.fault) return failAfterFloor(startedAt)

    // Count within the current window; the window's own expiry is what ends a run, so
    // there is no reset rule here to get wrong (see FAILURE_WINDOW_SEC).
    // ⚠️ `windowStartedAt`, not `startedAt` — the latter is the TIMING-FLOOR baseline a few
    // lines up and the two mean completely different things. tsc caught the collision; the
    // distinct name is what stops a future edit from silently flooring against the window.
    const windowStartedAt = record?.startedAt ?? Date.now()
    const n = (record?.n ?? 0) + 1
    // Locked for the REMAINDER of the window the run began in — never longer than one window.
    const until = n >= FAILURES_BEFORE_LOCK ? windowStartedAt + FAILURE_WINDOW_SEC * 1000 : 0
    try {
      // One TTL, one window: the record cannot outlive the window it counts.
      await kv.set(lockKey, { n, until, startedAt: windowStartedAt }, { ex: FAILURE_WINDOW_SEC + 60 })
    } catch (e) {
      // ⚠️ FAIL CLOSED HERE TOO. A reviewer pointed out that only the kv READ failing closed
      // leaves a real hole: if reads succeed while writes fail, failures stop being counted
      // and the lockout silently stops existing while still looking healthy. Answering 429
      // when we cannot record the attempt means an outage costs users a slow path rather
      // than costing everyone their account. (The per-IP ceiling above is a backstop, but it
      // is 20 per 15 minutes — enough guesses to matter against one weak password.)
      console.error('[auth/password] could not record failure — denying', e)
      return NextResponse.json({ error: 'rate_limited' }, { status: 429 })
    }
    return failAfterFloor(startedAt)
  }

  // Success CLEARS the failure run. Without this a user who mistypes four times and then
  // gets it right stays one slip away from a lockout for the rest of the window.
  try {
    await kv.del(lockKey)
  } catch (e) {
    console.error('[auth/password] could not clear failure record', e)
  }

  // createSupabaseServer already wrote the auth cookies. The client re-reads its session
  // rather than receiving tokens it would have to store itself.
  return NextResponse.json({ ok: true })
})

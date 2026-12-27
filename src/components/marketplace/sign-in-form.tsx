'use client'

import { Fragment, useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { resumesInPlace } from '@/lib/onboarding-gate'
import { Mail, Phone, Loader2, ExternalLink, Eye, EyeOff, ChevronDown } from '@/components/ui/icons'
import { STROKE_DISPLAY } from '@/lib/icon-tokens'
import { useLanguage } from '@/context/language-context'
import { InputOTP, InputOTPGroup, InputOTPSlot } from '@/components/ui/input-otp'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Input } from '@/components/ui/input'
import { Tabs, TabsList, TabsTrigger, TabsContent } from '@/components/ui/tabs'
import { cn } from '@/lib/utils'
import { escapeInAppBrowser, googleOauthBlocked, inAppHost, isIOS, isNativeTabs, openInSystemBrowser, uaOs } from '@/lib/in-app-browser'
import { CARRY_PARAM, teacherCarry } from '@/lib/auth/in-app-carry'
import { PHONE_OTP_ENABLED } from '@/lib/auth-policy'
import { noteGateChoice, noteGateMethod } from '@/lib/signin-gates'
import { lastSignInMethod } from '@/lib/last-signin-method'
import { armIntent, withResume, type PendingIntent } from '@/lib/pending-intent'
import type { SignInGate, SignInMethod } from '@/lib/signup-prompt'
import { HANDOFF_NEXT_KEY, handoffNonce } from '@/lib/auth/handoff-client'
import { isNativeApp, nativeAppleSignIn, nativeAuthErrorCode, nativeOAuth, type NativeOAuthProvider } from '@/lib/native-auth'
import { appReviewGate, inAppSheetDocument } from '@/lib/app-review-gates'
import { appleAvailableHere, appleFlagSet, appleSignInTokens, appleWebEnabled, iosGoogleHidden, iosNativeAppleReady, iosSignInPluginPresent } from '@/lib/apple-signin'
import { facebookAvailableHere, facebookSignInInIosApp } from '@/lib/facebook-signin'
import { useFacebookSignInOn } from '@/lib/facebook-flag'
import { googleFirstPartyEnabled } from '@/lib/google-identity'
import { useTurnstile } from './turnstile'
import { canonicalEmail } from '@/lib/email-alias'
import { EMAIL_TYPO_PAUSE_MS, emailLooksComplete, suggestEmailDomain, webmailFor, withEmailDomain } from '@/lib/email-typo'
import { isVietnamesePhone, normalizePhoneForRouting } from '@/lib/phone'
import { clearStalePkceCookies } from '@/lib/auth-pkce'
import { AUTH_USES_REQUEST_ORIGIN } from '@/lib/auth-origin'
import { GoogleG } from './google-g'
import { isComposingEnter } from '@/lib/ime-enter'

const RESEND_SECONDS = 60
// SMS resend cooldown escalates per send (mirrors the server schedule in
// api/auth/send-sms — the server is the enforcement; this keeps the button
// honest so it never invites a tap that would be rejected).
const SMS_RESEND_STEPS = [60, 300, 900, 1800]
// Same contract for email, mirroring RESEND_STEPS_SEC in api/auth/email-link.
const EMAIL_RESEND_STEPS = [30, 60, 300, 900]
/**
 * ⛔ SIX, AND IT WAS EIGHT UNTIL 2026-08-26 — WHICH BROKE EMAILED-CODE SIGN-IN COMPLETELY.
 * These gate `disabled={code.length < …}` and render that many slots, so with the constant at 8
 * and Supabase minting 6, the Verify button could never enable and `onComplete` never fired. Not a
 * cosmetic mismatch: there was no way to submit an emailed code at all.
 *
 * ⚠️ TWO CONSTANTS, NOT ONE, THOUGH BOTH ARE 6 TODAY. Three reviewers pushed back on folding them
 * together and they are right: these lengths are owned by different systems that have never agreed
 * to move together — the email code is GoTrue's `MAILER_OTP_LENGTH` on our own Supabase box, the
 * phone code is whatever Zalo ZNS / SMS sends. Equal today is a coincidence, and one constant would
 * mean the next email-side change silently reshapes the phone input.
 *
 * ⚠️ EMAIL_OTP_LEN MIRRORS A SERVER SETTING WE DO NOT OWN, which is exactly why it drifted with no
 * commit here. RE-MEASURE rather than trusting this comment:
 *   admin.auth.admin.generateLink({ type: 'magiclink', email })  →  data.properties.email_otp.length
 * ⛔ Mint only for an address that ALREADY EXISTS and is NOT in ADMIN_EMAILS — generateLink CREATES
 * the account otherwise, and creating a live admin that way is the trap in the auth notes.
 *
 * ⛔ THE DROP FROM 8 TO 6 IS A SECURITY CHANGE NOBODY DECIDED, AND THIS CONSTANT ONLY REFLECTS IT.
 * It coincides with the move to self-hosted sb.eno.vn, where GoTrue defaults to
 * `MAILER_OTP_LENGTH=6` and `MAILER_OTP_EXP=86400` (24h) unless set. Six digits is a 100x smaller
 * brute-force space than eight (since 2026-12-27 `verifyOtp` passes api/auth/verify, which counts per account), and every magic-link send also mints a live `email_otp`. ⚠️ OPEN QUESTION
 * FOR THE BOX, not for this file: confirm `GOTRUE_MAILER_OTP_EXP` is short (minutes, not 24h) and
 * that /auth/v1/verify is rate-limited. Raising `MAILER_OTP_LENGTH` back to 8 there is a one-line
 * change — and then this constant must move with it, or sign-in breaks the same way again.
 *
 * ⚠️ Leading zeros are real (00730251 was an actual code): string end to end, never Number().
 *
 * ⛔ SINCE 2026-10-22 THIS IS ONLY THE DEFAULT (security review item 2). api/auth/email-link answers every send with
 * `codeLength` — the length GoTrue actually minted — and the code screen sizes itself from that (`emailOtpLen`). So
 * the box can raise MAILER_OTP_LENGTH back to 8 on its own, with no release in lockstep; this value only covers an
 * answer that carries no length (an older server).
 */
const EMAIL_OTP_LEN = 6
/** Zalo ZNS / SMS code length — independent of the email one, see above. */
const PHONE_OTP_LEN = 6
const fmtCountdown = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`

/**
 * ⚠️ AN ERROR CODE, NOT A SENTENCE — and that refactor IS the fix, not scaffolding around it.
 *
 * This state used to hold a pre-translated string. That made every error indistinguishable from
 * every other error, so "clear the captcha message when the widget succeeds" was not expressible:
 * the only available move was to wipe `error` wholesale, which would also erase a rate-limit or
 * cooldown message the visitor still needs to read. A code can be asked what it is.
 *
 * `raw` is the escape hatch for provider text we have no mapping for (GoTrue messages, a thrown
 * Error). It is shown verbatim, exactly as before, and is deliberately NOT clearable by the widget.
 */
export type SignInErrorCode =
  | 'captcha'
  | 'network'
  | 'email_unreachable'
  | 'invalid_email'
  | 'cooldown'
  | 'rate_limited'
  | 'send_failed'
  | 'bad_code'
  | 'unknown'
  /** Sign in with Apple did not finish: the network, a refused token, the native sheet failed (a cancel is silent). */
  | 'apple_failed'
  /** Sign in with Apple cannot run here: no Apple Account on the device (ASAuthorizationError 1000), or this
   *  deployment is not configured for it (the server's 503). */
  | 'apple_unavailable'
  /** "Continue with Facebook" could not start (GoTrue refused the authorize request). */
  | 'facebook_failed'

export type SignInError =
  /** `detail` is Cloudflare's widget-error code on a captcha failure — see signInErrorText.
   *  ⚠️ It rides ALONGSIDE `code`, never replaces it. An earlier version switched the whole
   *  error to `code:'raw'` to append the number, which silently broke retraction: the
   *  `onSolved` hook clears only `code === 'captcha'`, so the message would have stayed on
   *  screen after the visitor solved the challenge — reintroducing the red-above-green state
   *  this whole area exists to prevent. Caught in review. */
  | { code: SignInErrorCode; retryAfterSec?: number; detail?: string }
  | { code: 'raw'; message: string }
  | null

/**
 * What the error becomes once Turnstile hands us a token.
 *
 * ⚠️ ONLY the captcha message clears, and the asymmetry is the point of the task rather than an
 * optimisation. A widget event says nothing about whether the account is rate-limited, whether a
 * resend is still on cooldown, or whether the last typed code was wrong — wiping those because a
 * checkbox got ticked would delete the one instruction the visitor needs.
 *
 * Exported and pure so the behaviour is testable without a DOM; this repo has no component-render
 * harness (vitest runs `environment: 'node'`, and there is no @testing-library).
 */
export function errorAfterCaptchaSolved(current: SignInError): SignInError {
  return current?.code === 'captcha' ? null : current
}

/** The visitor-facing sentence for an error, resolved at RENDER time in their language. */
export function signInErrorText(e: SignInError, t: (en: string, vi?: string) => string): string {
  if (!e) return ''
  switch (e.code) {
    case 'raw':
      // ⚠️ An auth-provider sentence we have no code for, shown VERBATIM and never sent to the translator:
      // these can quote the visitor's own e-mail address, and the translation cache is shared and keyed
      // by the exact text. Known messages are mapped to codes (authErrorToCode) and translated there.
      return e.message
    case 'captcha': {
      const base = t("The security check didn't complete — try again, and tick the verification box if one appears.", 'Kiểm tra bảo mật chưa hoàn tất — thử lại và đánh dấu ô xác minh nếu nó hiện ra nhé.')
      return 'detail' in e && e.detail ? `${base} (${e.detail})` : base
    }
    case 'network':
      return t('Connection problem — check your network and try again.', 'Sự cố kết nối — kiểm tra mạng và thử lại.')
    case 'email_unreachable':
      return t('Could not reach eno.vn — check your connection and try again.', 'Không kết nối được tới eno.vn — kiểm tra kết nối và thử lại nhé.')
    case 'invalid_email':
      return t('That email address doesn’t look right.', 'Địa chỉ email này có vẻ không đúng.')
    case 'cooldown': {
      const n = Math.max(1, Number(e.retryAfterSec) || 30)
      // Placeholder + .replace, never a template literal: gen-ui-strings.mjs harvests string
      // LITERALS only, so an interpolated t() silently ships untranslated.
      return t('Just sent one — try again in {n} seconds.', 'Vừa gửi rồi — thử lại sau {n} giây nhé.').replace('{n}', String(n))
    }
    case 'rate_limited':
      return t('Too many sign-in attempts. Try again in an hour.', 'Quá nhiều lần thử đăng nhập. Vui lòng thử lại sau một giờ.')
    case 'send_failed':
      // ⚠️ NO "OR USE YOUR PHONE" WHILE PHONE SIGN-IN IS OFF (UX3 J2) — the tab beside this reads "soon".
      return PHONE_OTP_ENABLED
        ? t("We couldn't send the email just now. Try again in a moment, or sign in with your phone.", 'Chúng tôi chưa gửi được email lúc này. Thử lại sau giây lát, hoặc đăng nhập bằng số điện thoại nhé.')
        : t("We couldn't send the email just now. Try again in a moment.", 'Chúng tôi chưa gửi được email lúc này. Thử lại sau giây lát nhé.')
    case 'bad_code':
      return t('That code is wrong or has expired. Send a new one and try again.', 'Mã không đúng hoặc đã hết hạn. Hãy gửi mã mới rồi thử lại nhé.')
    case 'unknown':
      return t('Something went wrong. Please try again.', 'Đã có lỗi xảy ra. Vui lòng thử lại.')
    // "Sign in with Apple" is Apple's own name for the feature, and "Đăng nhập bằng Apple" its own Vietnamese.
    case 'apple_failed':
      return t('Sign in with Apple didn’t finish. Try again, or use another way to sign in.', 'Đăng nhập bằng Apple chưa hoàn tất. Hãy thử lại hoặc dùng cách đăng nhập khác.')
    case 'facebook_failed':
      return t('Facebook sign-in didn’t start. Try again, or use another way to sign in.', 'Chưa bắt đầu được đăng nhập bằng Facebook. Hãy thử lại hoặc dùng cách đăng nhập khác.')
    case 'apple_unavailable':
      return t('Sign in with Apple isn’t available right now. Check that this device is signed in to an Apple Account, or use another way to sign in.', 'Hiện chưa thể Đăng nhập bằng Apple. Hãy kiểm tra thiết bị đã đăng nhập Tài khoản Apple, hoặc dùng cách đăng nhập khác.')
  }
}

/** Cryptic GoTrue captcha errors → our captcha code; anything else stays verbatim. */
export function authErrorToCode(message: string): SignInError {
  return /captcha/i.test(message) ? { code: 'captcha' } : { code: 'raw', message }
}

/** OUR server's email-send codes → ours. Unlike the provider path these are a closed set. */
export function emailSendErrorToCode(code: unknown, retryAfterSec?: number): SignInError {
  if (code === 'captcha_failed') return { code: 'captcha' }
  if (code === 'invalid_email') return { code: 'invalid_email' }
  if (code === 'cooldown') return { code: 'cooldown', retryAfterSec }
  if (code === 'rate_limited') return { code: 'rate_limited' }
  if (code === 'send_failed') return { code: 'send_failed' }
  return { code: 'unknown' }
}

/**
 * Where a sign-in returns to: the page it was opened from (or, on /signin, its `?next=`) — and, when a
 * gate asked for its action to be finished after sign-in (UX3 J5), that gate's page with
 * `resume=<kind>`, so the page reached by the Google round trip, the in-app hand-off or /onboard knows a
 * resume was asked for. One function for every way out of this form (Google first-party and Supabase,
 * the in-app hand-off, the native app, the magic link), so they cannot disagree.
 */
export function signInNextPath(loc: { pathname: string; search: string }, resume?: Pick<PendingIntent, 'kind' | 'path'> | null): string {
  let base: string
  if (loc.pathname === '/signin') base = new URLSearchParams(loc.search).get('next') || '/'
  else if (loc.pathname.startsWith('/auth') || loc.pathname.startsWith('/onboard')) base = '/'
  else base = loc.pathname + loc.search
  return resume ? withResume(resume.path || base, resume.kind) : base
}

/**
 * Where the visitor is, for the Google hand-off's copy in the REAL browser (handoff-confirm/-launch):
 * the app whose built-in browser this is, or `pwa` for the home-screen app. Carried as `via=` on the
 * escape URL and the OAuth callback — an allow-listed word, never free text (parseHandoffVia).
 */
function handoffVia(): string | null {
  const host = inAppHost()
  if (host) return host
  try {
    if (isIOS() && (navigator as Navigator & { standalone?: boolean }).standalone === true) return 'pwa'
  } catch { /* not a PWA */ }
  return null
}

/** All sign-in logic + UI, with NO outer chrome — rendered by both the modal
 *  (SignInDialog) and the dedicated /signin page so they share identical
 *  handlers (Google OAuth, email magic-link, phone OTP). */
/** The "or" rule between sign-in ways — one shape wherever it shows. */
function OrRule({ label, className }: { label: string; className?: string }) {
  return (
    <div className={cn('flex items-center gap-3', className)}>
      <span className="h-px flex-1 bg-border" />
      <span className="text-xs text-ink-4">{label}</span>
      <span className="h-px flex-1 bg-border" />
    </div>
  )
}

export function SignInForm({ className, onMethod, gate = 'page', resume = null, emailLead = false, facebookAction, publishing = false }: {
  className?: string
  /** Told which method the visitor reached for — Google, Apple or Facebook pressed, or a first email send. Analytics only. */
  onMethod?: (method: SignInMethod) => void
  /**
   * Which gate opened this sign-in (UX3 J1's per-gate counters). The /signin page passes nothing and is
   * the `page` gate; the popup passes what auth-context classified. `timed` (the join prompt) counts
   * itself through `onMethod`.
   */
  gate?: SignInGate
  /** The action a gate asked to finish after sign-in (UX3 J5) — rides the `next` as `resume=<kind>`. */
  resume?: PendingIntent | null
  /** Facebook just shared no email — no Facebook button here (see SignInContext.emailLead in auth-context.tsx). */
  emailLead?: boolean
  /**
   * ONE ACTION FIRST (owner 2026-11-20, the Facebook ad landing: the sign-in wall was shown 449 times in four days, a method
   * was tapped twice, nobody signed up). The label of a single brand CTA that IS "Continue with Facebook" (pressFacebook: the
   * same OAuth, `next`, resume and gate counter) — named for what the visitor came to do ("Connect Facebook to import": it signs in
   * and connects; the import's own notice and button still come after it). Under it a quiet "Other ways to
   * sign in" opens today's whole form in place; the terms line stays. ⛔ The caller passes it only where Facebook sign-in
   * can run (src/components/marketplace/facebook-import-landing.tsx asks /api/fb-import/available, which requires it):
   * this form paints it before its own flags arrive, so the server's HTML and the first frame already show it.
   */
  facebookAction?: string
  /** A guest is publishing a finished listing (SignInCard `publish`): Google's button says "Publish with Google". */
  publishing?: boolean
}) {
  const { tr, lang } = useLanguage()
  const t = (en: string, vi?: string) => tr(en, vi)

  // ⛔ PHONE OTP IS OFF AND SAYS SO — the constant and its reasons live in src/lib/auth-policy.ts
  // (PHONE_OTP_ENABLED) since UX3 J2, because copy outside this form must ask it too. The tab was the
  // DEFAULT one — a visitor landed on the only method that could not work, in front of the two that do.
  //
  // ⚠️ DISABLED, NOT REMOVED. Deleting the tab would make the form silently re-flow to a single
  // method and lose the signal that phone sign-in is coming; a disabled tab that reads "soon" is
  // the honest version, and it keeps the code path warm rather than rotting behind a deleted UI.
  /**
   * APP STORE GATES (src/lib/app-review-gates.ts) — dormant until the owner sets the token.
   *  · `ios-hide-google` (Guideline 4.8): an iOS app that offers Google must also offer Sign in with
   *    Apple. Since Sign in with Apple (2026-10-08) it means "no Google in the iOS app UNLESS Apple shows
   *    beside it" — a binary with the `EnoSignIn` plugin (build 3 on) and `ios` in NEXT_PUBLIC_APPLE_SIGNIN
   *    (`iosGoogleHidden()`). Build 2 keeps showing neither; its Google users sign in with an emailed code to
   *    the same address. Android and the web keep Google.
   *  · `app-signin-tidy`: in either app, drop the disabled "Phone · soon" strip (App Review reads a
   *    disabled method as unfinished UI, 2.1) and open the legal links in the app, not in Safari.
   * The CSS hooks (`ios-nosiwa-hidden` / `apple-native-only` for the providers, `native-app-hidden`,
   * globals.css) hide the server-rendered first frame; the state below is what the logic reads once mounted.
   */
  const gateGoogle = appReviewGate('ios-hide-google')
  const gateTidy = appReviewGate('app-signin-tidy')
  const ugcSafety = appReviewGate('ugc-safety')
  /**
   * SIGN IN WITH APPLE — the rollout flag (src/lib/apple-signin.ts), a build-time value like the gates.
   * ⛔ EMPTY FLAG ⇒ THIS FORM'S MARKUP IS TODAY'S: no Apple node on any render, and Google keeps its old look.
   *  · `restyleGoogle` — any token: Google takes Apple's look and title beside it (GOOGLE_BUTTON; plan B3/B4).
   *  · `appleSsr` — the server renders an Apple button when `ios` or `web` is in the flag; it is the FIRST
   *    render here too, so hydration matches, and the mount effect then keeps it only where Apple can run
   *    (`appleAvailableHere()`). With `web-test` alone there is no server node: a tester's browser renders
   *    it after mount.
   *  · `appleWebAll` — `web`: the server node is for everyone. Without it the node carries
   *    `apple-native-only` (shown only in the iOS binary that can run Apple natively) until the mount effect
   *    finds a `web-test` tester here (`appleWebHere`).
   */
  const appleTokens = appleSignInTokens()
  const restyleGoogle = appleFlagSet()
  const appleWebAll = appleTokens.has('web')
  const appleSsr = appleTokens.has('ios') || appleWebAll
  /**
   * The legal links open in a NEW WINDOW everywhere. In the app that window is the app's own page sheet
   * (src/lib/app-sheet.ts, owner 2026-10-29: "pages should show like native app"): the page over this form, which stays
   * exactly as it was — the typed email, the sent code, the Turnstile token. Until then they went to the in-app browser
   * (SFSafariViewController / a Custom Tab), which showed the whole site again and iOS's "Open in the eno app" banner.
   */

  const [tab, setTab] = useState<'email' | 'phone'>(PHONE_OTP_ENABLED ? 'phone' : 'email')
  const [email, setEmail] = useState('')
  const [phone, setPhone] = useState('')
  const [code, setCode] = useState('')
  // The emailed code's length as the server reports it (api/auth/email-link `codeLength`); EMAIL_OTP_LEN until it answers.
  const [emailOtpLen, setEmailOtpLen] = useState(EMAIL_OTP_LEN)
  // ⚠️ PASSWORD IS A STAGE, NOT A TAB. The owner's decision (2026-08-10) is that the code /
  // link path stays primary and password is the alternative reached from inside whichever
  // tab you are already on — so the identifier the visitor already typed carries straight
  // over, and someone who never sets a password never sees a password field at all. Making
  // it a third tab would have put a credential most accounts do NOT have on equal footing
  // with the two that always work.
  const [password, setPassword] = useState('')
  // Show-password in the password stage. Top-level, not inside the stage branch (rules of hooks), and
  // reset to hidden on every way in or out of the stage — and on submit, so the field is type=password
  // when the browser offers to save the credential.
  const [reveal, setReveal] = useState(false)
  const [stage, setStage] = useState<'input' | 'code' | 'sent' | 'password'>('input')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<SignInError>(null)
  const [countdown, setCountdown] = useState(0)
  // Which channel the code actually landed on (telegram/whatsapp/zalo/sms) —
  // written by the delivery hook, read back so we can point at ONE inbox.
  const [sentChannel, setSentChannel] = useState<string | null>(null)
  // ⚠️ WHICH CHANNELS THE SERVER CAN ACTUALLY SEND THROUGH — capability, not preference.
  // null = not asked yet. Fetched once on mount so the pre-send warning is honest on FIRST paint:
  // with SpeedSMS gone a wrong promise is a dead end (the hook answers 200 even when every channel
  // fails), and today production has only Telegram configured, so naming Zalo would be a lie.
  const [configured, setConfigured] = useState<{ telegram: boolean; whatsapp: boolean; zalo: boolean } | null>(null)
  const smsSends = useRef(0) // client-side mirror of the server's escalation counter
  const emailSends = useRef(0) // same, for the magic-link ladder
  // In the native shells a magic LINK is a dead end: it opens in the system browser, so the
  // session lands in Safari's cookie jar and the app stays logged out. /auth/* is excluded
  // from the AASA allowlist on purpose, so Universal Links cannot bring it back either.
  // There we email a numeric code (EMAIL_OTP_LEN digits) and verify it in-app, exactly like phone OTP.
  const [emailCode, setEmailCode] = useState(false)
  /**
   * What the AUTO-detect decided, kept separately from `emailCode` so the delivery toggle below can
   * be one-way exactly where it must be. An in-app-browser / native / PWA visitor is forced to the
   * code because a magic LINK lands in the system browser's cookie jar and signs in a window they
   * have already left — offering them "send a link instead" would be offering a dead end. Everyone
   * else may switch freely in both directions.
   */
  const [autoCode, setAutoCode] = useState(false)
  const lastSubmitted = useRef('')
  // A popular-domain typo in a complete address ('gmial.com' → 'gmail.com'), offered under the CTA (auth-06).
  // ⚠️ ONLY ONCE TYPING PAUSES (EMAIL_TYPO_PAUSE_MS): every Gmail address is 'gmail.co' one keystroke before
  // it is done, and a per-keystroke check flashed "@gmail.com?" at nearly everyone. Any keystroke hides it
  // at once (`settledEmail === email`), so a stale suggestion never sits under a newer address.
  const [settledEmail, setSettledEmail] = useState('')
  useEffect(() => {
    const id = window.setTimeout(() => setSettledEmail(email), EMAIL_TYPO_PAUSE_MS)
    return () => window.clearTimeout(id)
  }, [email])
  // The address whose suggestion the visitor dismissed: their domain is real, and we stop asking for it.
  const [typoDismissedFor, setTypoDismissedFor] = useState('')
  const suggestedDomain = settledEmail === email && typoDismissedFor !== email ? suggestEmailDomain(email) : null
  // Google blocks OAuth inside in-app browsers / iOS PWAs (403 disallowed_useragent).
  // Detect that client-side and hand off to the real browser instead of dead-ending.
  // ⚠️ EXCEPT in the native Capacitor app: its WebView UA also contains "wv" (so googleOauthBlocked
  // is true), but oauth() routes native taps through nativeOAuth — a Custom Tab /
  // SFSafariViewController, or ASWebAuthenticationSession on iOS build 3, all of which Google DOES allow.
  // So treat native as NOT blocked: show the normal
  // "Continue with Google" button, not the "open in your browser" fallback + hint.
  const [oauthBlocked, setOauthBlocked] = useState(false)
  // Inside Facebook's own in-app browser: Facebook leads there (see `facebookLeads`).
  const [inFacebookApp, setInFacebookApp] = useState(false)
  // …and of those, an APP'S BUILT-IN BROWSER (Facebook's, Zalo's, a raw Android WebView — inAppHost): Google continues in
  // the phone's own browser there (continueGoogleInBrowser), never the pairing hand-off, which stays for the one context
  // with no app around it to leave — eno.vn on an iPhone's home screen.
  const [inAppGoogle, setInAppGoogle] = useState(false)
  // "Continue with Google" opened the phone's own browser — the notice under the button (and whether answers went too).
  // `n`: each hand-over is its own notice (keyed) — its own timer and its own "Still here?", for its own token (codex).
  const [googleInBrowser, setGoogleInBrowser] = useState<{ carried: boolean; token: string | null; n: number } | null>(null)
  const [iosHint, setIosHint] = useState(false)
  // Native iOS app's embedded tabs: Google can't work there at all (no escape
  // hatch, no session handoff) — hide it and lead with Phone/Email.
  const [hideGoogle, setHideGoogle] = useState(false)
  // Sign in with Apple — see `appleSsr` above for the first render; the mount effect decides the rest.
  // With `web`, the server node paints for everyone, and the mount effect removes it where Apple cannot run (an
  // in-app browser, an iOS home-screen web app, the shelved tabs, the in-app sheet). Its first frame there is
  // decided before paint: `apple-web` + the `no-apple-web` script (src/lib/apple-web-head.ts) — no flash. The iOS
  // binary never needed it (`native-siwa` decides the first frame there).
  const [showApple, setShowApple] = useState(appleSsr)
  const [appleWebHere, setAppleWebHere] = useState(false)
  // CONTINUE WITH FACEBOOK (src/lib/facebook-signin.ts): GoTrue has it on (src/lib/facebook-flag.ts — warmed app-wide on
  // page load by auth-context, so `state` is known before this popup opens) AND this context can run it (never inside the
  // eno apps). `facebookHere` seeds from navigator at mount: on the client-only popup that is the real answer at first
  // paint (no late jump); on the SSR'd /signin form navigator is undefined → false, matching the server, and the effect
  // below fills it in — so no server node disagrees with the mount.
  const facebookOn = useFacebookSignInOn()
  // The iOS app counts too, through its web sign-in sheet and only beside Apple (facebookSignInInIosApp, owner 2026-11-06).
  const [facebookHere, setFacebookHere] = useState(
    () => typeof navigator !== 'undefined' && (facebookAvailableHere() || facebookSignInInIosApp()),
  )
  // ⛔ NOT RIGHT AFTER FACEBOOK SHARED NO EMAIL (`emailLead`): a second tap ends the same way.
  const showFacebook = facebookOn && facebookHere && !emailLead
  // Any provider is offered here. The divider, and the join presentation's fold, key on this.
  const providersShown = !hideGoogle || showApple || showFacebook
  /**
   * ⛔ ONE BUTTON, THE REST UNDER "More options" (owner 2026-12-06: "leave top sign up option and hide rest under an arrow
   * with small more options message", acting on the counts). Measured 11-07..12-06 (signin-gates.ts, signup-prompt-report.ts):
   * of 96 finished sign-ins, Google 67, email 18, Apple 6, Facebook 5. So wherever Google can finish (a real browser, the
   * Android app, the iOS app beside Apple) Google is the one button, and Apple, Facebook and the emailed code fold under it.
   * · The iOS app keeps Apple BESIDE Google (Guideline 4.8 + HIG: Apple no less prominent than Google) — `appleLeads`.
   * · Not where Google cannot run (`emailFirst`: in-app browsers, an iOS home-screen app) or is hidden (`hideGoogle`): there
   *   the form is as it was. Those browsers finished 2 sign-ins in 30 days, too few to pick a lead by.
   * · Opens by itself for a visitor whose last sign-in here was a folded way (the "Last used" tag), after Facebook withheld an
   *   email (`emailLead`), and from "Other ways to sign in".
   * Replaces the join prompt's "Use email instead" fold, which hid only the email.
   * ⚠️ Known first frames (commit gate, opus): the server cannot know the context, so it renders the closed fold; an in-app
   * browser re-lays to the email-first form after mount (it always re-laid), and an iOS build-2 binary (no EnoSignIn) shows
   * no button until then. ⚠️ From this change the join prompt counts `email` at the first send, not at opening the fold.
   */
  const [moreOpen, setMoreOpen] = useState(emailLead)
  /**
   * Apple sits beside Google, outside the fold, only in the iOS app. TRUE until mount, so the server's first frame carries the
   * lead node, hidden by `apple-native-only` everywhere but that binary (globals.css); the mount effect settles it, and on the
   * web the node goes (it never showed) and Apple renders inside the fold.
   */
  const [appleLeads, setAppleLeads] = useState(true)
  // `facebookAction`'s one-button presentation, until "Other ways to sign in" (one-way), Facebook withholds an email, or a start
  // fails — then today's whole form, which is where every error and notice is printed (commit gate, opus: a failed tap here
  // showed nothing).
  const [otherWays, setOtherWays] = useState(false)
  const actionLeads = !!facebookAction && !otherWays && !emailLead && !error
  // ⛔ AN ERROR IS A LATCH, NOT A STATE (commit gate, opus): once a start has failed, the whole form stays, even after the next
  // send or start clears `error` — the visitor must never be pulled back to the one button mid-flow.
  useEffect(() => { if (error && facebookAction) setOtherWays(true) }, [error, facebookAction])
  /**
   * ⛔ WHERE GOOGLE CANNOT FINISH HERE, THE EMAILED CODE LEADS (UX3 J2, 2026-10-05) — Facebook, Zalo,
   * Instagram, TikTok, the Google app, an Android WebView, an iOS home-screen app (`googleOauthBlocked`;
   * never the Capacitor app, which signs in with Google through its own browser tab). The form opens on
   * the email field and "Send code"; Google moves below it as a text link that says it opens the browser
   * and that the visitor brings a code back. Measured from the audit: 4 screens in place against 9–11 for
   * the hand-off. The code (not a link) is already forced here — see `autoCode`.
   */
  const emailFirst = oauthBlocked
  // The fold above ("More options"): wherever Google is the button.
  const foldOthers = !hideGoogle && !emailFirst
  /**
   * ⛔ FACEBOOK LEADS INSIDE FACEBOOK'S OWN BROWSER (owner 2026-11-17, "Facebook first in FB's browser", after the measured ad
   * funnel: the eno_fb_marketplace_import_10d visitors are almost all in Facebook's browser, already signed in to Facebook,
   * and met a disabled phone tab and an emailed code first). There "Continue with Facebook" goes above the code, which
   * stays right under it as the fallback; the disabled "Phone · soon" tab is not shown. Facebook's app ONLY — not Messenger
   * or Instagram, whose users may have no Facebook account and would meet a password (commit gate, opus); everywhere else
   * is unchanged (Zalo's and other webviews keep the code first — Meta stopped Facebook Login in other Android webviews). This lifts
   * the 2026-10-16 "offered, not leading, until seen to finish" hold (src/lib/facebook-signin.ts) by the owner's word;
   * the per-method completion counts (signin-gates.ts `completed_facebook`) now show whether it finishes there.
   * First frame: the SSR'd /signin paints the real-browser order (providers on top), and in-app browsers re-lay it after the
   * effect, as they always have; with Facebook leading, the top keeps one button and the rule instead of losing both, so the
   * code field moves less than before, not more.
   */
  const facebookLeads = emailFirst && showFacebook && inFacebookApp
  const googleNoteId = useId()
  // The form's own box, so the fold can find its email field (ui/input takes no ref).
  const formRef = useRef<HTMLDivElement>(null)
  /**
   * The email field is FOCUSED where it leads (J2) — on the /signin page here; inside the popup the
   * dialog's own `initialFocus` does it (sign-in-dialog.tsx), because Base UI moves focus after this
   * effect and on a touch open would otherwise park it on the popup itself.
   */
  useEffect(() => {
    if (!emailFirst) return
    const form = formRef.current
    if (!form || form.closest('[role="dialog"]')) return
    form.querySelector<HTMLInputElement>('input[type="email"]')?.focus({ preventScroll: true })
  }, [emailFirst])
  /** Email is reported ONCE per form, at its first send (opening "More options" is not a choice of email). */
  const emailReported = useRef(false)
  /**
   * The gate's method (UX3 J1): the FIRST choice in this form only, as the prompt counts one outcome per
   * ask — a visitor who taps Google, comes back and sends a code is one start, not two. It also leaves
   * the device record (signin-gates.ts) that credits the sign-in which follows to this gate.
   */
  const gateMethodReported = useRef(false)
  const reportGateMethod = (m: SignInMethod) => {
    // A later choice is not a second start, but the sign-in that follows is credited to the way LAST chosen (signin-gates.ts).
    if (gateMethodReported.current) { noteGateChoice(gate, m); return }
    gateMethodReported.current = true
    noteGateMethod(gate, m)
  }
  const reportEmail = () => { reportGateMethod('email'); if (emailReported.current) return; emailReported.current = true; onMethod?.('email') }
  // "Last used" (src/lib/last-signin-method.ts). After mount, as the page's HTML cannot know this device; the tag is absolute, so nothing
  // moves when it appears. Not in the apps: Apple reviews the look of its button there, and an app stays signed in anyway.
  const [lastMethod, setLastMethod] = useState<SignInMethod | null>(null)
  useEffect(() => {
    if (isNativeApp()) return
    const m = lastSignInMethod()
    setLastMethod(m)
    // Their way was folded: open it, so the "Last used" tag is on screen.
    if (m && m !== 'google') setMoreOpen(true)
  }, [])
  const lastUsedTag = (m: SignInMethod) => lastMethod === m && <LastUsedTag label={t('Last used', 'Dùng lần trước')} />
  // ⚠️ ONLY ON THE BUTTON THAT WEARS THE TAG: ui/button is `relative` only while loading, and without a tag the markup stays as it was
  // (sign-in-app-gates.test.tsx holds Google's classes byte for byte).
  const tagAnchor = (m: SignInMethod) => lastMethod === m && 'relative'
  useEffect(() => {
    setOauthBlocked(googleOauthBlocked() && !isNativeApp())
    setInFacebookApp(inAppHost() === 'facebook')
    setInAppGoogle(googleOauthBlocked() && !isNativeApp() && inAppHost() !== null)
    // ⛔ ONE ANSWER FOR BOTH PROVIDERS IN THE iOS APP: `iosGoogleHidden()` and `appleAvailableHere()` both come
    // from `iosNativeAppleReady()`, so Google can never show there without Apple (Guideline 4.8). The app's
    // in-app sheet is a plain browser (IN_APP_SHEET_PARAM) — no provider there (plan B8): a sign-in inside it would
    // land in the sheet's browser jar, not the app. ⚠️ The one change here with the flag EMPTY (commit gate B2): it
    // holds whatever the flag says, and only with `app-signin-tidy` on (the gate that opens the sheet at all).
    setHideGoogle((isNativeTabs() && !isNativeApp()) || iosGoogleHidden() || inAppSheetDocument())
    const appleHere = appleAvailableHere()
    setShowApple(appleHere)
    setAppleLeads(iosNativeAppleReady())
    setFacebookHere(facebookAvailableHere() || facebookSignInInIosApp())
    setAppleWebHere(appleWebEnabled())
    // ⛔ RECONCILE THE PRE-PAINT CLASS (commit gate, codex + opus): `no-apple-web` is set once per document
    // (src/lib/apple-web-head.ts), but the in-app sheet's marker belongs to ONE URL — a client-side navigation away
    // from it would otherwise keep hiding a button appleAvailableHere() now allows. Every mount re-syncs it.
    if (appleWebAll) document.documentElement.classList.toggle('no-apple-web', !appleHere)
    // ⚠️ EVERY CONTEXT WITH A SEPARATE COOKIE JAR NEEDS THE CODE, NOT THE LINK — and the set of
    // those is exactly `googleOauthBlocked()`, which is why it now drives both.
    //
    // A magic LINK opens in the system browser, so the session lands in the BROWSER'S jar and the
    // in-app browser / PWA the visitor is actually looking at stays signed out. That is the same
    // wrong-jar failure as the Google one — on the path we offer as the ALTERNATIVE to Google. So a
    // Facebook or Zalo in-app visitor had Google refused by Google, email silently signing in a
    // window they had already left, and only phone OTP genuinely working in place — and phone
    // delivery is Telegram-only in production today. That is close to no way in at all.
    //
    // The emailed code is typed where the visitor already is, so it cannot care about jars.
    // The previous comment noted the iOS PWA \"has the same broken-link problem\" and deferred it to
    // limit blast radius; the blast radius of NOT doing it is a visitor who cannot sign in.
    // …and a page that must keep its place across the sign-in (onboarding-gate.ts resumesInPlace — the teacher form,
    // owner 2026-10-11): a link opens a NEW tab, which shows that form empty. Apple, Google and password stay offered.
    // ⚠️ ONCE PER MOUNT IS RIGHT: the popup mounts a fresh form on every open (sign-in-dialog.tsx — Base UI unmounts a
    // closed dialog's content, and SignInCard is keyed per ask), and a mounted form never outlives its page. Re-deciding on
    // navigation would overwrite the visitor's own link/code choice (commit gate, opus, rounds 4 and 5).
    const auto = isNativeApp() || isNativeTabs() || googleOauthBlocked() || resumesInPlace(window.location.pathname)
    setAutoCode(auto)
    // Publishing a listing starts on the code too (a link opens another tab, away from the form); the toggle still offers a link.
    setEmailCode(auto || publishing)
  }, [])

  // supabase-js (~248 KB) is loaded on demand, per handler, instead of at module
  // scope: /signin must render its form without shipping the auth SDK first. The
  // client is a SINGLETON (src/lib/supabase/browser.ts), so calling this in each
  // handler costs one dynamic import and returns the same instance every time —
  // which is what keeps Realtime on a single socket and auth in sync.
  // Fails SOFT and returns null: a dynamic import can reject where a static one
  // never could — offline, or a stale chunk 404ing after a deploy. Left to throw,
  // it would escape the handler as an unhandled rejection, so the button would
  // keep spinning (setLoading(false) is never reached) and the user would be told
  // nothing. Every caller must therefore bail on null. (codex + Gemini both
  // flagged exactly this on the first cut of this change.)
  const getSupabase = async () => {
    try {
      return (await import('@/lib/supabase/browser')).createSupabaseBrowser()
    } catch {
      setError({ code: 'network' })
      setLoading(false)
      // Unlock the OTP auto-submit latch. The verify handlers bail on `!sb` BEFORE their own
      // `lastSubmitted.current = ''` reset, so without this a failed chunk load leaves the
      // typed code latched and onCodeComplete swallows the identical re-entry — the user
      // retypes the same digits and nothing happens. Resetting here means every future
      // caller inherits the unlock. (Integration review, 2026-07-25.)
      lastSubmitted.current = ''
      return null
    }
  }
  // Cloudflare Turnstile — mints a fresh single-use token for each OTP send so Supabase
  // Auth CAPTCHA can gate SMS/email OTP against spam + SMS-pumping toll fraud. Only the
  // send steps (signInWithOtp) are gated; verifyOtp and OAuth are not (per Supabase).
  // ⚠️ `onSolved` IS THE FIX. The widget produces a token whether or not a send is waiting for one,
  // so this is what retracts a captcha message the moment it stops being true — see the hook.
  // A function updater, so it reads the error that is actually on screen rather than one captured
  // when this callback was created.
  //
  // ⚠️ IT CLEARS THE MESSAGE BUT IT DOES NOT FINISH THE JOB, WHICH IS WHY THE RETRY EXISTS.
  // Reported from production on the password path: the widget demands a visible challenge,
  // getToken() gives up before the visitor finishes ticking it, the form says "the security
  // check didn't complete" — and then Cloudflare shows "Success!" underneath. Pressing Sign in
  // again does NOT recover, because getToken() calls reset() before execute(), which THROWS AWAY
  // the token that was just solved and starts another challenge. So the visitor loops: solve,
  // press, discarded, solve again. onSolved retracting the message only made the loop quieter.
  // `retryOnCaptchaSolvedRef` lets the stage that is waiting resume itself with the token that
  // actually arrived. The email send arms it too (2026-12-22); the phone send does not.
  const retryOnCaptchaSolvedRef = useRef<(() => void) | null>(null)
  // ⚠️ READ AT SUBMIT TIME, NOT CAPTURED AT RENDER TIME. All three reviewers found the same
  // defect in the first version of the resume: it stored the closure from the render that
  // FAILED, so it carried that render's `password`/`email`/`phone`. The visible challenge is up
  // for seconds and the form stays interactive, so the realistic sequence is — visitor mistypes,
  // presses Sign in, sees the challenge, fixes the typo while it is up, ticks it — and the resume
  // then submits the TYPO, fails, and spends one of their five lockout attempts on a password
  // they had already corrected. This ref always holds what is on screen now.
  const liveRef = useRef({ tab, email, phone, password, stage, emailCode })
  liveRef.current = { tab, email, phone, password, stage, emailCode }
  /** Tokens the widget has produced so far: tells an email send that one landed while its refusal was on the way back. */
  const captchaSolves = useRef(0)
  /** The newest email send. An older one still waiting for its check posts nothing and touches nothing on screen. */
  const emailSendGen = useRef(0)
  const { getToken: getCaptchaToken, Widget: Turnstile, lastErrorRef: captchaErrorRef } = useTurnstile({
    onSolved: () => {
      captchaSolves.current++
      setError(errorAfterCaptchaSolved)
      // ⚠️ NO TOKEN PASSES THROUGH HERE, DELIBERATELY. The hook BANKS the solved token and
      // getToken() spends it on the next call, so the resume just retries normally. Handing the
      // token to a listener as well was a double-spend: one single-use token reaching two
      // consumers, the loser rejected as `timeout-or-duplicate` — which looks exactly like the
      // loop this fixes. One token, one consumer, one path.
      const resume = retryOnCaptchaSolvedRef.current
      if (resume) {
        retryOnCaptchaSolvedRef.current = null
        resume()
      }
    },
  })
  // Return the user to the page they triggered sign-in from (continuum of their
  // action) — not always home. Phone OTP stays in place (no redirect; the modal
  // just closes); OAuth + magic-link round-trip through /auth/callback, which
  // honors this ?next (and threads it through onboarding).
  // Round-trip through the CANONICAL origin, not window.location.origin: a visitor on www.eno.vn
  // or a preview host must still land on the eno.vn/auth/callback that's in Supabase's redirect
  // allow-list (and whose session cookies are scoped to eno.vn) — otherwise OAuth returns to a host
  // where the cookie doesn't apply and the login never sticks. Dev keeps the local origin.
  // AUTH_USES_REQUEST_ORIGIN covers `next dev` AND `bun run preview:*` (a production build that
  // opted in via NEXT_PUBLIC_LOCAL_AUTH=1) — without the second case, signing in on localhost:3100
  // bounced to https://eno.vn. src/lib/auth-origin.ts explains why the flag is explicit.
  const authOrigin = (() => {
    if (typeof window === 'undefined') return ''
    if (AUTH_USES_REQUEST_ORIGIN) return window.location.origin
    return process.env.NEXT_PUBLIC_APP_URL || window.location.origin
  })()
  // Where to resume after signing in — the page the visitor triggered sign-in from (on /signin, its
  // `?next=`), or the gate's own page with `resume=<kind>` when it asked for its action back (J5).
  const nextPath = typeof window === 'undefined' ? '/' : signInNextPath(window.location, resume)
  // OAuth still round-trips through Supabase, so it needs the full allow-listed callback
  // URL. The magic link does not: it is minted and delivered by us, and lands on
  // /auth/confirm, so that path only needs `nextPath`.
  const redirectTo = typeof window === 'undefined' ? undefined : `${authOrigin}/auth/callback?next=${encodeURIComponent(nextPath)}`

  // Resend countdown tick.
  useEffect(() => {
    if (countdown <= 0) return
    const id = setTimeout(() => setCountdown((c) => c - 1), 1000)
    return () => clearTimeout(id)
  }, [countdown])

  // Re-open the sign-in page in the device's real browser (escaping the in-app
  // webview), preserving where the user wanted to go.
  /**
   * Google, from a context Google refuses and that has no app around it to leave: since 2026-10-25 that is eno.vn on an
   * iPhone's home screen alone — an app's built-in browser and a raw Android WebView take continueGoogleInBrowser below
   * (this pairing signed in 2 of the 62 visitors who started it there).
   *
   * ⚠️ THIS USED TO SEND THEM TO THE BROWSER AND STOP, WHICH SIGNED IN THE WRONG BROWSER. It opened
   * `${authOrigin}/signin` in the system browser; the visitor signed in fine — in the BROWSER'S
   * cookie jar — and this context stayed logged out with no way back. The file said so itself.
   *
   * Now it runs the native app's trick: ask Supabase for the Google URL WITHOUT navigating, so the
   * PKCE code_verifier is written HERE. Whatever browser finishes can only park an authorization
   * code, which is worthless without that verifier — and the visitor carries a short code back from
   * the browser to prove the two halves belong to the same person. See src/lib/auth/handoff.ts.
   *
   * ⚠️ THE BROWSER IS OPENED BEFORE THE AWAITS, NOT AFTER. `openInSystemBrowser` needs the live user
   * gesture; three awaits later the activation is gone and nothing opens. So the escape URL is
   * launched first with a nonce we have already chosen, and the row is written behind it.
   */
  const openGoogleInBrowser = () => {
    if (typeof window === 'undefined') return
    const next = signInNextPath(window.location, resume)

    const nonce = handoffNonce()
    try { localStorage.setItem(HANDOFF_NEXT_KEY, next) } catch { /* private mode */ }

    // ⚠️ `via` NAMES WHERE THE VISITOR IS, FOR THE REAL BROWSER'S COPY (UX3 J2). The confirm and launch
    // screens run in Safari/Chrome, which cannot see that the visitor came from Facebook or Zalo, and
    // used to tell them to "go back to the eno app". An allow-listed word, never free text.
    const via = handoffVia()
    const viaQ = via ? `&via=${encodeURIComponent(via)}` : ''

    // Synchronous, inside the gesture. The browser lands on /auth/escape, which will not have the
    // row yet — it re-checks, so a moment of "expired" is not possible; see the escape page.
    const escapePath = `/auth/escape?h=${encodeURIComponent(nonce)}${viaQ}`
    const handed = openInSystemBrowser(`${authOrigin}${escapePath}`)
    if (!handed) setIosHint(true)

    void (async () => {
      const sb = await getSupabase()
      if (!sb) return
      // Same reason as the main OAuth path below — this is also a flow start, so it also has to
      // begin from a clean slate rather than adding to whatever previous attempts left behind.
      clearStalePkceCookies()
      const { data, error } = await sb.auth.signInWithOAuth({
        provider: 'google',
        options: { redirectTo: `${authOrigin}/auth/callback?handoff=${encodeURIComponent(nonce)}${viaQ}`, skipBrowserRedirect: true },
      })
      if (error || !data?.url) { setError({ code: 'raw', message: error?.message || 'Google sign-in failed' }); return }
      await fetch('/api/auth/handoff/open', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ nonce, authUrl: data.url }),
      })
      // The app moves to the waiting room, which doubles as the manual-escape URL on iOS.
      window.location.assign(escapePath)
    })()
  }

  /**
   * ⛔ INSIDE AN APP'S BUILT-IN BROWSER, GOOGLE CONTINUES IN THE PHONE'S OWN BROWSER (owner, 2026-10-25: "Full fix").
   * The pairing hand-off above signed in 2 of the 62 visitors who started it there (measured on Cloudflare, 10-11 → 10-25:
   * 41 finished Google in their real browser and never typed the code back), so in Facebook's, Zalo's and the other apps'
   * browsers the PAGE moves instead: the visitor signs in with Google in the phone's own browser — where 82–92% of those who
   * choose a way to sign in finish — and carries on there. Every page but one carries nothing: its sign-in opens there
   * with `next` (an action waiting for sign-in, a typed message, is asked again there). The teacher join form's step-1
   * answers go too: an Android intent cannot carry its `#d=` fragment, so they wait on the server under a token
   * the address carries (src/lib/auth/carry.ts), and the form there takes them back (teacher-form.tsx). The pairing
   * hand-off stays for eno.vn on an iPhone's home screen, which has no app around it to leave.
   * ⚠️ ALL INSIDE THE TAP, IN THIS ORDER: the answers' POST is dispatched first (keepalive — it outlives the app switch),
   * then the browser is opened (escapeInAppBrowser — the live "Open in your browser" screen's helper; Facebook drops an
   * escape that is not inside a tap). ⛔ The token goes on THIS tab's own address only once the notice says how to leave by
   * hand (the app's ⋯ "Open in browser" then carries it), not at the tap: a link copied or shared from this tab could hand
   * a friend the answers (commit gate, opus) — and once the phone's browser has them they are dropped, so it reads nothing.
   * Accepted: on a page that is not the teacher form, the ⋯ way opens this page, not its sign-in (no `resume=`).
   */
  // ⛔ Only from the canonical origin: the answers' POST goes to THIS origin, and proxy.ts holds writes to the canonical
  // one — from anywhere else it would be refused and the answers lost without a word (commit gate, opus). One answer for
  // the tap and for the line under the button, so the line never promises answers the tap will not carry.
  const carryHere = () => {
    if (typeof window === 'undefined') return null
    try { return new URL(authOrigin).origin === window.location.origin ? teacherCarry() : null } catch { return null }
  }
  const continueGoogleInBrowser = () => {
    if (typeof window === 'undefined') return
    // A token an earlier try put on THIS tab's address is over ("Try again" mints a new one, shown only if needed again).
    try {
      const here = new URL(window.location.href)
      if (here.searchParams.has(CARRY_PARAM)) {
        here.searchParams.delete(CARRY_PARAM)
        history.replaceState(history.state, '', `${here.pathname}${here.search}${here.hash}`)
      }
    } catch { /* no history API */ }
    const carry = carryHere()
    let url = `${authOrigin}/signin?next=${encodeURIComponent(nextPath)}`
    if (carry) {
      const token = handoffNonce()
      void fetch('/api/auth/carry', {
        method: 'POST', keepalive: true, headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ t: token, carry: carry.answers }),
      }).catch(() => { /* the form there asks again for a while, then says the answers did not arrive */ })
      const q = new URLSearchParams(carry.search)
      q.set(CARRY_PARAM, token)
      url = `${authOrigin}/teachers/join?${q.toString()}`
    }
    escapeInAppBrowser(url, inAppHost())
    setGoogleInBrowser((prev) => ({ carried: !!carry, token: carry ? new URL(url).searchParams.get(CARRY_PARAM) : null, n: (prev?.n ?? 0) + 1 }))
  }

  // ⛔ PROVIDER-SPECIFIC, BECAUSE `loading` IS FORM-WIDE. Reusing `loading` for this button's label
  // made it announce "Signing you in…" whenever ANY flow was in flight — send a magic link and two
  // controls claim progress, one of them falsely. Caught by review. `loading` still governs
  // `disabled`; only the busy state (the button's `loading` spinner) is per provider.
  const [googleBusy, setGoogleBusy] = useState(false)
  const [appleBusy, setAppleBusy] = useState(false)
  const [facebookBusy, setFacebookBusy] = useState(false)

  // ⛔ BACK FROM GOOGLE (OR APPLE) RESTORES THIS PAGE WITH ITS JS STATE INTACT. Both web flows are a
  // full-page navigation, so a visitor who reaches the provider's account chooser and presses Back gets
  // /signin from the bfcache with `loading` and the busy flag still true — every control disabled
  // and the button spinning forever. iOS Safari bfcaches every time, so
  // this is not an edge case. The old popup-based flow never navigated and never had it; caught by
  // review. `persisted` is what distinguishes a bfcache restore from a normal load.
  useEffect(() => {
    const onShow = (e: PageTransitionEvent) => {
      if (!e.persisted) return
      setLoading(false)
      setGoogleBusy(false)
      setAppleBusy(false)
      setFacebookBusy(false)
    }
    window.addEventListener('pageshow', onShow)
    return () => window.removeEventListener('pageshow', onShow)
  }, [])

  // ⚠️ `?g=fallback` — THE FIRST-PARTY FLOW GAVE UP AND HANDED BACK. /auth/google/start and its
  // callback never show an error: a visitor who has already chosen a Google account and then lands
  // on an error page does not come back. They bounce here instead and we run the OLD
  // signInWithOAuth immediately — an unbranded consent screen rather than no sign-in at all. Both
  // external reviewers refuted the first plan for having no way back from a bad secret or an
  // unregistered redirect URI; this is that way back.
  const fallbackFired = useRef(false)
  useEffect(() => {
    if (fallbackFired.current) return
    if (new URLSearchParams(window.location.search).get('g') !== 'fallback') return
    fallbackFired.current = true
    // ⛔ STRIP THE MARKER BEFORE FIRING. `fallbackFired` is a ref, so it only guards ONE mount — a
    // reload, a bookmark, or Back onto this URL would re-fire the redirect and trap the visitor in
    // a loop they cannot leave. Removing it from the URL first makes the retry a one-shot.
    const u = new URL(window.location.href)
    u.searchParams.delete('g')
    window.history.replaceState(null, '', u.toString())
    void oauth('google', true)
    // Runs once on mount; `fallbackFired` makes that explicit rather than relying on the dep array.
    // `oauth` is redefined every render and must not be a dep — depending on it would re-fire the
    // fallback on every keystroke in the email field.
  }, [])

  /**
   * @param skipFirstParty  Force supabase.auth.signInWithOAuth, skipping our own round-trip.
   *
   * ⛔ AN ARGUMENT, NEVER INFERRED FROM STATE. /auth/google/start bounces back to /signin?g=fallback
   * when it cannot run, and the handler that catches that calls straight back in here — reading a
   * piece of state to decide would either loop or go stale in a closure. Passing the intent
   * explicitly cannot do either.
   */
  const oauth = async (provider: NativeOAuthProvider, skipFirstParty = false) => {
    // ⛔ `ios-hide-google` (Guideline 4.8): NO GOOGLE IN THE iOS APP BY ANY PATH, NOT JUST NO BUTTON —
    // unless Apple can run beside it (build 3 with `ios`, `iosGoogleHidden()`). The `?g=fallback` retry
    // above calls in here on mount with no tap at all, so hiding the controls left that way open. Ask the
    // helper itself, never `hideGoogle`: that effect holds the FIRST render's closure, where the state is
    // still false. Android and the web keep Google (the helper is iOS only).
    if (provider === 'google' && iosGoogleHidden()) return
    // The same rule for Apple: only where it can run (the iOS binary's native sheet, the Android app's tab,
    // a real browser — never an in-app browser, the iOS home-screen app or the in-app sheet, D7/B8).
    if (provider === 'apple' && !appleAvailableHere()) return
    // In-flight guard + synchronous `loading`, the same way sendPhone/sendEmail do it. The
    // client is now a dynamic import, so there is a real chunk-fetch gap between the tap and
    // signInWithOAuth — long enough to tap twice. Two concurrent calls both reach
    // signInWithOAuth, which writes the PKCE verifier under ONE shared storage key, so the
    // second overwrites the first; on iOS-Capacitor the second Browser.open is then swallowed
    // (SFSafariViewController is already presented) and the user is left on an authorize page
    // whose verifier is gone. Recoverable by re-tapping, but it should not happen.
    // (Integration review, 2026-07-25.)
    if (loading) return
    if (provider === 'apple') { await startApple(); return }
    // Native app (Capacitor): Google rejects OAuth in the embedded WebView, so open it in a real
    // browser surface and finish via the callback hop (src/lib/native-auth.ts). `googleOauthBlocked`
    // does NOT catch the Capacitor WebView (it's not a known in-app browser UA), so gate on isNativeApp.
    if (isNativeApp()) {
      setError(null)
      setLoading(true)
      const next = signInNextPath(window.location, resume)
      // iOS build 3: ASWebAuthenticationSession hands its callback back and this WebView FOLLOWS it — the
      // document is going away, so `loading` stays set (a second tap there would clear the PKCE verifier the
      // callback is about to use). The Custom Tab / SFSafariViewController path resolves once the sheet is up,
      // and the deep link finishes it, so the form must come back to life for a visitor who closes the sheet.
      const navigates = iosSignInPluginPresent()
      const sb = await getSupabase()
      if (!sb) return // getSupabase already cleared loading and set the error
      try {
        await nativeOAuth(sb, 'google', next)
        if (navigates) return
      } catch (e) {
        const code = nativeAuthErrorCode(e)
        // Closing the sheet is the visitor's answer, not an error; a sheet that failed gets the generic line.
        if (code !== 'canceled') setError(code ? { code: 'unknown' } : { code: 'raw', message: e instanceof Error ? e.message : 'Google sign-in failed' })
      }
      setLoading(false)
      return
    }
    // In an in-app browser / iOS PWA, OAuth is rejected (disallowed_useragent) — break
    // out to the real browser instead of letting Google show its block page. Stays BEFORE any
    // await on purpose: openInSystemBrowser needs the live user gesture.
    if (oauthBlocked) { if (inAppGoogle) continueGoogleInBrowser(); else openGoogleInBrowser(); return }
    setError(null)
    setLoading(true)
    // ⚠️ THE SAME BUTTON, SO THE SAME PROGRESS. This path (GIS unmounted, or a keyboard
    // activation) also runs "Google sign-in" from the visitor's point of view; leaving it without
    // the spinner meant the one control that DID show progress was the one they were less likely
    // to be on. Cleared on the error branch below — the success branch navigates away.
    setGoogleBusy(true)

    // ── OUR OWN OAUTH ROUND-TRIP ──────────────────────────────────────────────────────────────
    // Hand off to /auth/google/start, which sends the visitor to Google with redirect_uri on OUR
    // domain — the whole reason the consent screen can read eno.vn instead of
    // xihiryllwmjoouipkyhw.supabase.co. The callback trades the code for an ID token and Supabase
    // issues the session, so nothing downstream changes.
    //
    // ⛔ BEFORE `await getSupabase()`, AND THAT ORDER IS THE FIX. This flow is entirely
    // server-side, so waiting on the client supabase-js chunk gave it a dependency it does not
    // have: an ad-blocker or a flaky network that failed that chunk killed a sign-in which would
    // otherwise have worked, and added its latency to a plain navigation. Two reviewers caught it.
    //
    // ⚠️ NO await AND NO try — a full-page navigation. `loading` stays set deliberately: the
    // document is going away, and a second tap in that window would start a second transaction.
    // ⛔ `skipFirstParty` IS SET BY THE FALLBACK and must not be inferred from state: the flow
    // bounces back with ?g=fallback when it cannot run, and re-entering here would loop.
    if (!skipFirstParty && googleFirstPartyEnabled()) {
      window.location.assign(`/auth/google/start?next=${encodeURIComponent(nextPath)}`)
      return
    }

    const sb = await getSupabase()
    if (!sb) return

    // ⚠️ IMMEDIATELY BEFORE THE NEW FLOW, NEVER EARLIER. Abandoned attempts leave their PKCE
    // verifier cookies behind forever and the legacy single key disagrees with them — measured, and
    // Supabase logged the resulting "code challenge does not match previously saved code verifier"
    // in production. See src/lib/auth-pkce.ts for the measurement and for why this instant is the
    // only safe one to clear at.
    clearStalePkceCookies()
    const { error } = await sb.auth.signInWithOAuth({ provider, options: { redirectTo } })
    // On success supabase-js calls location.assign and this document is going away — leave
    // `loading` set so the button cannot be tapped again during the navigation.
    if (error) { setError({ code: 'raw', message: error.message }); setLoading(false); setGoogleBusy(false) }
  }

  /**
   * SIGN IN WITH APPLE — three routes, one per place it can run (plan §7.3a; `oauth` has already checked
   * `appleAvailableHere()` and the in-flight guard):
   *   · the iOS app (build 3, `ios`) → Apple's own sheet, redeemed by our server (nativeAppleSignIn);
   *   · the Android app → GoTrue's Apple web flow in a Custom Tab, back through the `native=1` hop (nativeOAuth);
   *   · a real browser → GoTrue's Apple web flow, a full-page navigation. Never the Google-only first-party
   *     round trip (/auth/google/start).
   * ⛔ `&p=apple` ON THE BROWSER'S CALLBACK IS REQUIRED, not a label: /auth/callback keeps Apple's refresh token
   * (for revocation when the account is deleted, TN3194) only when it sees it. nativeOAuth adds its own.
   * A cancel is SILENT on every route; anything else is `apple_failed` / `apple_unavailable`, never Apple's text.
   */
  const startApple = async () => {
    setError(null)
    setLoading(true)
    setAppleBusy(true)
    const fail = (code: 'apple_failed' | 'apple_unavailable' | null) => {
      if (code) setError({ code })
      setLoading(false)
      setAppleBusy(false)
    }
    const next = signInNextPath(window.location, resume)
    if (iosNativeAppleReady()) {
      try {
        // Resolves once this WebView is on its way to the server's `to` — the document is going away, so the
        // busy state stays (as on the web route) rather than inviting a second sheet.
        await nativeAppleSignIn(next)
      } catch (e) {
        const code = nativeAuthErrorCode(e)
        fail(code === 'canceled' ? null : code === 'apple_unavailable' ? 'apple_unavailable' : 'apple_failed')
      }
      return
    }
    const sb = await getSupabase()
    if (!sb) { setAppleBusy(false); return } // getSupabase already cleared loading and set the error
    if (isNativeApp()) {
      try {
        await nativeOAuth(sb, 'apple', next)
      } catch (e) {
        fail(nativeAuthErrorCode(e) === 'canceled' ? null : 'apple_failed')
        return
      }
      // The tab is up; the deep link finishes the sign-in, and a visitor who closes it gets the form back.
      fail(null)
      return
    }
    // Same instant as Google's: clear what abandoned attempts left, immediately before the new flow.
    clearStalePkceCookies()
    const { error } = await sb.auth.signInWithOAuth({ provider: 'apple', options: { redirectTo: `${redirectTo}&p=apple` } })
    // On success supabase-js navigates to Apple — leave the busy state set for the navigation.
    if (error) fail('apple_failed')
  }

  /** Google pressed — in either place it is shown. One outcome per ask for the prompt; the gate's first method. */
  const pressGoogle = () => { onMethod?.('google'); reportGateMethod('google'); void oauth('google') }
  /** Apple pressed — the same accounting as Google. */
  const pressApple = () => { onMethod?.('apple'); reportGateMethod('apple'); void oauth('apple') }

  /**
   * CONTINUE WITH FACEBOOK — GoTrue's Facebook web flow, a full-page navigation like Apple's, in every browser it is
   * offered in (in-app browsers included: Facebook does not refuse its own, or any other, webview). `&p=facebook` labels
   * the return for the callback's logs and its strip of Facebook's token (/auth/callback stripFacebookToken). The
   * teacher form's answers survive the round trip like Google's and Apple's (its stored draft + return marker).
   */
  const startFacebook = async () => {
    if (loading) return
    setError(null)
    setLoading(true)
    setFacebookBusy(true)
    const sb = await getSupabase()
    if (!sb) { setFacebookBusy(false); return } // getSupabase already cleared loading and set the error
    // THE iOS APP: Facebook's dialog never runs in the app's WebView, so it opens in the same web sign-in sheet as Google and comes back through
    // the `native=1` hop (nativeOAuth). The sheet captures its return and this WebView follows it, so the busy state stays on success. A closed
    // sheet is the visitor's answer: silent.
    if (facebookSignInInIosApp()) {
      try {
        await nativeOAuth(sb, 'facebook', signInNextPath(window.location, resume), { auth_type: 'rerequest' })
        return
      } catch (e) {
        if (nativeAuthErrorCode(e) !== 'canceled') setError({ code: 'facebook_failed' })
      }
      setLoading(false)
      setFacebookBusy(false)
      return
    }
    // Same instant as Google's and Apple's: clear what abandoned attempts left, immediately before the new flow.
    clearStalePkceCookies()
    // ⚠️ auth_type=rerequest: once a visitor has authorised the app, Facebook does a SILENT re-login and returns only the
    // scopes already granted — so anyone who connected during the pre-App-Review window (when `email` could not be granted)
    // keeps coming back with no email, GoTrue 500s "Error getting user email from external provider", and the account can
    // never be made. rerequest forces the consent to re-ask for the still-missing email; a visitor who already granted it
    // is not re-prompted. (email itself is requested via GoTrue's default facebook scope + EMAIL_OPTIONAL=off.)
    const { error } = await sb.auth.signInWithOAuth({ provider: 'facebook', options: { redirectTo: `${redirectTo}&p=facebook`, queryParams: { auth_type: 'rerequest' } } })
    // On success supabase-js navigates to Facebook — the busy state stays for the navigation.
    if (error) { setError({ code: 'facebook_failed' }); setLoading(false); setFacebookBusy(false) }
  }
  /** Facebook pressed — the same accounting as Google and Apple. */
  const pressFacebook = () => { onMethod?.('facebook'); reportGateMethod('facebook'); void startFacebook() }

  // Magic link goes through OUR endpoint, not supabase.auth.signInWithOtp — see the
  // header of api/auth/email-link for why (Supabase's SMTP credentials silently expired
  // and took email sign-in down for three days). The captcha token and the redirect are
  // the same values signInWithOtp received; only the sender changed.
  /** The visitor left the email send behind: whatever it still waits for changes nothing, and the next screen is not busy. */
  const dropEmailSend = () => {
    emailSendGen.current++
    retryOnCaptchaSolvedRef.current = null
    setLoading(false)
  }
  // ⛔ A TICK THAT LANDS LATE STILL SENDS THE EMAIL (2026-12-22): the resume the password path already had.
  // ⛔ ONLY TO THE ADDRESS THAT WAS SUBMITTED, and only while it is still the one on screen (commit gate, opus): the check can
  // take two minutes, and an address half corrected by then ("lan@gmail.co") is somebody else's inbox. Changed → press again.
  // ⛔ AND ONLY FROM THE SCREEN IT WAS PRESSED ON: a visitor who went to "Use a password" meanwhile asked for no email.
  const sendEmail = async () => {
    const mine = ++emailSendGen.current
    retryOnCaptchaSolvedRef.current = null
    const to = liveRef.current.email.trim()
    const from = liveRef.current.stage
    // `emailCode` is this press's: a link asked for and then switched to a code (or back) is not what is on screen any more.
    const stillAsked = () => liveRef.current.stage === from && liveRef.current.emailCode === emailCode && liveRef.current.tab === 'email' && liveRef.current.email.trim() === to
    reportEmail()
    setLoading(true); setError(null)
    const captchaToken = await getCaptchaToken()
    if (mine !== emailSendGen.current) return
    if (!stillAsked()) { setLoading(false); return }
    const solvesBefore = captchaSolves.current
    try {
      const res = await fetch('/api/auth/email-link', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          email: to, captchaToken, next: nextPath, lang, deliver: emailCode ? 'code' : 'link',
          // Cloudflare's own code, for the server log: why there is no token.
          ...(captchaToken ? {} : { captchaError: captchaErrorRef.current ?? 'none' }),
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (mine !== emailSendGen.current || liveRef.current.stage !== from) return
      if (!res.ok) {
        const err = emailSendErrorToCode(data?.error, data?.retryAfterSec)
        if (err?.code !== 'captcha' || captchaToken) { setError(err); return }
        setError({ code: 'captcha', detail: captchaErrorRef.current ?? undefined })
        // Never from the code screen: a new code replaces the one the visitor may be typing. There, Resend is pressed again.
        if (from === 'code') return
        const resume = () => { if (stillAsked()) void sendEmail() }
        // The token landed while this refusal was on its way back: nothing will announce it again, so spend it now.
        if (captchaSolves.current !== solvesBefore) resume()
        else retryOnCaptchaSolvedRef.current = resume
        return
      }
      // The code's length rides on the answer (see EMAIL_OTP_LEN) — only a sane one is taken; anything else keeps the default.
      const len = Number(data?.codeLength)
      if (Number.isInteger(len) && len >= 6 && len <= 10) setEmailOtpLen(len)
      // Native gets the code-entry screen; web keeps the "check your inbox" screen.
      if (emailCode) { setCode(''); lastSubmitted.current = ''; setStage('code') } else setStage('sent')
      setCountdown(EMAIL_RESEND_STEPS[Math.min(emailSends.current, EMAIL_RESEND_STEPS.length - 1)])
      emailSends.current += 1
    } catch {
      if (mine === emailSendGen.current) setError({ code: 'email_unreachable' })
    } finally {
      if (mine === emailSendGen.current) setLoading(false)
    }
  }


  // The hook finishes before signInWithOtp resolves, so one read usually hits;
  // the retry covers replication lag. Fire-and-forget — unknown just means the
  // code screen shows no inbox hint, never a blocked login.
  // Ask once on mount — no phone needed, the endpoint answers `configured` regardless.
  useEffect(() => {
    let off = false
    fetch('/api/auth/otp-channel?phone=')
      .then((r) => r.json())
      .then((d) => { if (!off && d?.configured) setConfigured(d.configured) })
      .catch(() => { /* leave null → the copy falls back to the generic line */ })
    return () => { off = true }
  }, [])

  const fetchChannel = async (p: string) => {
    setSentChannel(null)
    for (let i = 0; i < 2; i++) {
      try {
        const r = await fetch(`/api/auth/otp-channel?phone=${encodeURIComponent(p)}`)
        const { channel } = await r.json()
        if (channel) { setSentChannel(channel); return }
      } catch {}
      await new Promise((res) => setTimeout(res, 1200))
    }
  }

  // ⚠️ THE SAME NORMALIZER *AND* THE SAME PREDICATE THE SERVER ROUTES ON (lib/phone.ts), because
  // the form PROMISES which app the code arrives in and there is no SMS fallback to cover a wrong
  // guess. It used normalizePhoneNoPlus until 2026-08-03, which DIVERGES on a bare 9-digit mobile
  // ('912345678' stays as-is there but becomes '84912345678' for routing) — both external reviewers
  // caught the split. normalizePhoneForRouting is the one the hook uses.
  const phoneWantsZalo = isVietnamesePhone(normalizePhoneForRouting(phone))

  /**
   * ⚠️ NAMES ONLY APPS THAT CAN ACTUALLY RECEIVE THE CODE — capability ∩ preference.
   *
   * Both external reviewers refuted the first version of this line for the same reason: it named
   * the PREFERRED channel, so a Vietnamese user was told "check Zalo" while production has no Zalo
   * keys and the server would skip it. With SpeedSMS gone that is not a slower path, it is silence
   * — the hook returns 200 even when nothing was delivered, so the user waits forever with no error.
   *
   * So: intersect what this deployment has configured with what this number can use (Zalo is
   * Vietnam-only; WhatsApp is for everyone else). Three outcomes, all honest:
   *   · some apps usable       → name exactly those
   *   · capability unknown yet → the generic line (fetch failed / still in flight)
   *   · none usable            → say so plainly, and point at email, which always works
   */
  const otpAppHint = (() => {
    if (!configured) {
      return t('The code arrives in a messaging app — Zalo, WhatsApp or Telegram.', 'Mã sẽ được gửi qua ứng dụng nhắn tin — Zalo, WhatsApp hoặc Telegram.')
    }
    const usable: string[] = []
    /**
     * ⛔ `preferredOtpChannel` DECIDES ORDER, NOT AVAILABILITY, AND READING IT AS AVAILABILITY TOLD
     * VIETNAMESE USERS A FALSEHOOD. The hook's VN path is Zalo -> Telegram -> WHATSAPP
     * (api/auth/send-sms), so a +84 number with WhatsApp installed can absolutely receive the code
     * there. This line excluded WhatsApp whenever the number was Vietnamese, so with no Zalo keys
     * in production a VN user with only WhatsApp was told no app could reach them and pushed to
     * email — while the server would have delivered. Zalo stays conditional because it genuinely is
     * Vietnam-only; WhatsApp is not.
     */
    /**
     * ⚠️ PUSHED IN THE ORDER THE HOOK ACTUALLY TRIES THEM, because this list is read left to right
     * as "where your code will arrive". api/auth/send-sms cascades
     *   VN      -> Zalo, Telegram, WhatsApp
     *   foreign -> WhatsApp, Telegram        (Zalo is Vietnam-only, so it is never reached)
     * An earlier version of this fix pushed WhatsApp second for VN numbers, which named the wrong
     * app first for exactly the user it was written to help — the same "the hint lies about
     * delivery" bug in a smaller size.
     */
    if (phoneWantsZalo) {
      if (configured.zalo) usable.push('Zalo')
      if (configured.telegram) usable.push('Telegram')
      if (configured.whatsapp) usable.push('WhatsApp')
    } else {
      if (configured.whatsapp) usable.push('WhatsApp')
      if (configured.telegram) usable.push('Telegram')
    }
    if (usable.length === 0) {
      // The dead end, said out loud instead of discovered by waiting. Email needs no app at all.
      return t('Phone codes are unavailable right now — please sign in with email instead.', 'Hiện chưa gửi được mã qua điện thoại — vui lòng đăng nhập bằng email nhé.')
    }
    if (usable.length === 1) {
      return t('The code arrives on {app} — you need it on this number.', 'Mã sẽ được gửi qua {app} — bạn cần có ứng dụng này trên số máy đó.').replace('{app}', usable[0])
    }
    // The joiner is copy too — 'WhatsApp or Telegram' inside a Vietnamese sentence was
    // the one untranslated word on the /signin screenshot.
    return t('The code arrives on {apps} — you need one of them on this number.', 'Mã sẽ được gửi qua {apps} — bạn cần có một trong số đó trên số máy đó.').replace('{apps}', usable.length > 1 ? usable.slice(0, -1).join(', ') + t(' or ', ' hoặc ') + usable[usable.length - 1] : usable[0] ?? '')
  })()

  const sendPhone = async () => {
    dropEmailSend()
    setLoading(true); setError(null)
    const d = phone.replace(/\D/g, '')
    const intl = d.startsWith('0') ? `+84${d.slice(1)}` : d.startsWith('84') ? `+${d}` : `+${d}`
    const captchaToken = await getCaptchaToken()
    const sb = await getSupabase()
    if (!sb) return
    const { error } = await sb.auth.signInWithOtp({ phone: intl, options: { captchaToken } })
    setLoading(false)
    if (error) { setError(authErrorToCode(error.message)); return }
    setPhone(intl); setCode(''); lastSubmitted.current = ''
    setStage('code')
    setCountdown(SMS_RESEND_STEPS[Math.min(smsSends.current, SMS_RESEND_STEPS.length - 1)])
    smsSends.current += 1
    fetchChannel(intl)
  }

  const verifyPhone = async (c = code) => {
    setLoading(true); setError(null)
    const sb = await getSupabase()
    if (!sb) return
    const { error } = await sb.auth.verifyOtp({ phone, token: c.trim(), type: 'sms' })
    setLoading(false)
    if (error) { setError({ code: 'raw', message: error.message }); lastSubmitted.current = '' }
    // success → auth-context onAuthStateChange closes the modal / the page redirects
  }

  // The emailed numeric code, verified through the SAME client SDK the phone flow uses —
  // no custom endpoint. Measured 2026-07-22: type:'email' is a superset that accepts both
  // 'magiclink'-minted (existing account) and 'signup'-minted (new account) codes, so the
  // client never has to be told which it got — which is exactly what keeps this free of an
  // account-existence oracle. A wrong code returns the byte-identical 403 either way, and
  // does NOT create a user. Rate limiting is GoTrue's own.
  //
  // ⚠️ Verify against the CANONICAL address. The send route mints for canonicalEmail(),
  // so a visitor who typed an alias (src/lib/email-alias.ts; none since 2026-12-12) holds a token
  // issued to a different string; verifying the typed one fails every time.
  const verifyEmailCode = async (c = code) => {
    setLoading(true); setError(null)
    const sb = await getSupabase()
    if (!sb) return
    const { error } = await sb.auth.verifyOtp({
      email: canonicalEmail(email.trim().toLowerCase()),
      token: c.trim(),
      type: 'email',
    })
    setLoading(false)
    if (error) {
      setError(error.status === 429 ? { code: 'rate_limited' } : /expired|invalid/i.test(error.message) ? { code: 'bad_code' } : authErrorToCode(error.message))
      lastSubmitted.current = '' // unlock retry, same as verifyPhone
    }
    // success → auth-context's onAuthStateChange closes the modal / redirects / hands the
    // session to the native shell. Nothing else to do here.
  }

  // Auto-submit once the code is complete (guarded so a failed code can be retried,
  // and the same code never double-submits).
  const onCodeComplete = (val: string) => {
    if (loading || val === lastSubmitted.current) return
    lastSubmitted.current = val
    if (tab === 'email') verifyEmailCode(val); else verifyPhone(val)
  }

  // WebOTP: on Android Chrome, read the incoming SMS one-time code and auto-fill +
  // submit it — zero typing. Progressive enhancement only: unsupported browsers
  // (iOS/desktop) are unaffected and still get keyboard autofill via the input's
  // autocomplete="one-time-code". The request is aborted when leaving the code
  // stage so it never lingers.
  useEffect(() => {
    // `tab !== 'phone'` is load-bearing: an SMS-transport OTPCredential request opened on
    // the EMAIL code screen can never resolve, and would sit pending until aborted.
    if (stage !== 'code' || tab !== 'phone') return
    if (typeof window === 'undefined' || !('OTPCredential' in window)) return
    const ac = new AbortController()
    navigator.credentials
      .get({ otp: { transport: ['sms'] }, signal: ac.signal } as CredentialRequestOptions)
      .then((cred) => {
        const otp = (cred as { code?: string } | null)?.code
        if (otp) { setCode(otp); onCodeComplete(otp) }
      })
      .catch(() => { /* aborted, no SMS, or denied — manual entry still works */ })
    return () => ac.abort()
  }, [stage])

  // Escalation counter resets too — the server tracks it PER NUMBER, so a
  // different number legitimately starts back at 60s.
  // Both ladders reset: the server keys its cooldowns per channel, so leaving an armed
  // phone countdown behind would disable the email tab's resend for no reason.
  const reset = () => { dropEmailSend(); setStage('input'); setCode(''); setPassword(''); setReveal(false); setError(null); lastSubmitted.current = ''; smsSends.current = 0; emailSends.current = 0; setCountdown(0) }

  /**
   * Password sign-in — posts to OUR route, never supabase.auth.signInWithPassword().
   *
   * ⚠️ THE CLIENT SDK CALL IS THE BUG, not a shortcut. GoTrue answers "no such user" and
   * "wrong password" differently, so a browser-side call would turn this form into an
   * account-existence oracle for every address and phone number on the platform — undoing
   * the effort api/auth/email-link spends returning a generic 200 for every outcome. The
   * route normalises every cause to one 401 and adds our own per-IP and per-identifier
   * limits. Both external reviewers raised this independently at plan stage.
   *
   * The captcha token is minted here and FORWARDED by the route rather than verified by it:
   * Supabase enforces a captcha on the password grant itself (measured), and a Turnstile
   * token is single-use, so it can only be spent once — upstream.
   *
   * On success the route has already written the auth cookies, which the browser client
   * shares; getSession() makes it notice, and auth-context's onAuthStateChange does the
   * rest exactly as it does for OTP.
   */
  const signInWithPassword = async () => {
    setReveal(false)
    // ⚠️ DISARM FIRST. A manual retry must cancel any pending resume, or a visitor who presses
    // Sign in again while the challenge is still up gets TWO submissions racing — one with the
    // token they just solved and one from the resume — and the loser burns a lockout attempt.
    retryOnCaptchaSolvedRef.current = null
    emailSendGen.current++ // an email send still waiting for its check gives way to this one
    setLoading(true); setError(null)
    const live = liveRef.current
    const identifier = live.tab === 'email' ? live.email.trim().toLowerCase() : live.phone.trim()
    const password = live.password
    try {
      // ⚠️ INSIDE THE try, AND THE RESULT IS CHECKED. Two separate bugs a reviewer found
      // here, both of which stranded the user on a spinner:
      //  · getCaptchaToken() REJECTING escaped the function, so setLoading(false) never ran
      //    and the CTA span forever with no error and no way back. This project has already
      //    shipped a live Turnstile 110200 on one edition, so that is a real state.
      //  · a token that resolves UNDEFINED (widget blocked, or a password manager
      //    autofilling and submitting before the widget finished mounting) used to be
      //    posted anyway. Supabase rejects it, the route collapses every cause to
      //    bad_credentials, and the user is told their correct password is wrong — while
      //    burning one of their five lockout attempts. Bail before the request instead.
      // getToken() returns the token the visitor already solved if one is banked — see the
      // hook. That is what lets a retry succeed instead of resetting into a new challenge.
      const captchaToken = await getCaptchaToken()
      if (!captchaToken) {
        setLoading(false)
        // ⚠️ NAME THE CAUSE WHEN CLOUDFLARE GAVE US ONE. Two reports of this exact sentence
        // blocking sign-in were indistinguishable from each other, because a widget ERROR
        // (which resolves the token as undefined immediately, so the resume below never arms —
        // no token ever arrives) and a challenge the visitor simply has not finished produce
        // the same message. 110200 means the hostname is not on the widget's Cloudflare
        // allow-list and is a dashboard fix, not a code one; a 3xxxxx/6xxxxx is a challenge
        // failure. Appended in small print so a screenshot is a diagnosis.
        setError({ code: 'captcha', detail: captchaErrorRef.current ?? undefined })
        // ⚠️ ARM THE RESUME. Without this the visitor is stuck in the loop described at the
        // useTurnstile call site: every retry resets the widget and throws away the token they
        // just solved. Armed only while they are actually waiting on this screen — cleared on
        // success, on any other error, and whenever they leave the password stage.
        retryOnCaptchaSolvedRef.current = () => { void signInWithPassword() }
        return
      }
      const res = await fetch('/api/auth/password', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ identifier, password, captchaToken }),
      })
      retryOnCaptchaSolvedRef.current = null
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setLoading(false)
        if (res.status === 429) {
          // ⚠️ STATIC STRINGS WITH THE VALUE APPENDED, NOT A TEMPLATE LITERAL INSIDE t().
          // scripts/gen-ui-strings.mjs harvests tr()/t() call sites by STATIC analysis, so
          // `t(\`… ${x} …\`)` is invisible to it and ships untranslated — the Vietnamese
          // half never reaches the dictionary. Caught by a reviewer reading the generated
          // ui-strings.ts in the same diff and noticing these were absent from it.
          setError({ code: 'raw', message: data?.retryAfterSec
            ? `${t('Too many attempts. Try again in', 'Quá nhiều lần thử. Thử lại sau')} ${fmtCountdown(data.retryAfterSec)}.`
            : t('Too many attempts. Try again later.', 'Quá nhiều lần thử. Thử lại sau.') })
          return
        }
        // ⚠️ THE 403 MUST NOT BE FLATTENED INTO "wrong password" — I DID EXACTLY THAT AND TWO
        // REVIEWERS CAUGHT IT INDEPENDENTLY. The route goes out of its way to separate a
        // captcha verdict from a credential verdict, precisely because a visitor whose token
        // is rejected upstream would otherwise be told their correct password is wrong, retype
        // it, and be told the same thing again. Special-casing only 429 here re-collapsed them
        // and defeated the server-side fix in the same commit that made it. `captcha` renders
        // the existing "the security check didn't complete" copy, which names something the
        // user can actually act on.
        if (res.status === 403 && data?.error === 'captcha_failed') {
          setError({ code: 'captcha' })
          return
        }
        // ⚠️ ONE MESSAGE FOR EVERY CAUSE, and it names BOTH fields on purpose. "We don't
        // recognise that email" would leak exactly what the route refuses to say.
        setError({ code: 'raw', message: live.tab === 'email'
          ? t('Wrong email or password.', 'Email hoặc mật khẩu không đúng.')
          : t('Wrong phone number or password.', 'Số điện thoại hoặc mật khẩu không đúng.') })
        return
      }
      // ⚠️ RELOAD IN PLACE — NOT a navigation to `next`, and NOT getSession().
      //
      // Two separate corrections live in this one line. First, the session was created by
      // the ROUTE, which wrote the auth cookies server-side, so nothing happened inside this
      // tab's supabase client and there is no guarantee it emits SIGNED_IN — the event every
      // other path in this form relies on to close the modal or redirect. Reading the cookie
      // back with getSession() is not reliably enough to wake the rest of the app.
      //
      // Second, the fix for that must not be `assign(next || '/')`. A reviewer caught that
      // this form is ALSO rendered in a modal, opened from a listing, where the URL has no
      // `?next=` — so every modal password sign-in would have hard-navigated to the HOMEPAGE,
      // losing the listing entirely.
      //
      // ⚠️ To be accurate about what this does and does not save, because an earlier version of
      // this comment over-claimed and a reviewer called it: a reload keeps the PAGE, not the
      // React state on it. A half-written message in the composer is gone either way. What it
      // buys is that the user is still looking at the listing they were buying, instead of the
      // homepage. Matching OTP exactly would mean waking auth-context in place rather than
      // reloading, which is the better end state and needs the SIGNED_IN question settled
      // first — see above.
      //
      // Reloading the current URL is correct in BOTH places without a branch: in the modal it
      // re-renders the same listing, signed in; on /signin the page's own effect sees `user`
      // and performs the ?next= redirect it already owns. One behaviour, no special case.
      // ⚠️ UX3 J5: the reload means auth-context never sees this sign-in happen inside the dialog, which
      // is what arms a gate's pending action — so it is armed here, before the page goes.
      if (resume) armIntent(resume.nonce)
      window.location.reload()
    } catch {
      retryOnCaptchaSolvedRef.current = null
      setLoading(false)
      setError({ code: 'raw', message: t('Could not sign in. Check your connection and try again.', 'Không thể đăng nhập. Kiểm tra kết nối và thử lại.') })
    }
  }

  // ⚠️ RENDERED AS ITS OWN STAGE RATHER THAN INSIDE BOTH <TabsContent>s. The block is
  // identical for email and phone apart from one label, so putting it in each tab would have
  // been the same markup twice, drifting the moment one is edited. It keeps `tab` for the
  // wording and for which identifier it reads.
  if (stage === 'password') {
    const identifier = tab === 'email' ? email : phone
    return (
      <div className={cn(className, 'space-y-2')}>
        {/* ⚠️ "Change" BESIDE THE IDENTIFIER. The only way back used to be the "Forgot it?" link at the
            bottom — which reads as a password-recovery action, not "I typed the wrong email". The
            identifier is kept (the input stage still holds it), exactly as Forgot does. `relative` is
            REQUIRED for tap-44: its ::before covers the nearest positioned ancestor otherwise
            (globals.css, the tap-target trap). */}
        <div className="flex items-center justify-between gap-3">
          <p className="min-w-0 truncate text-sm text-muted-foreground">
            {t('Signing in as', 'Đăng nhập với')} <span className="font-semibold text-foreground">{identifier}</span>
          </p>
          <Button
            variant="bare"
            size="none"
            onClick={() => { retryOnCaptchaSolvedRef.current = null; setStage('input'); setPassword(''); setError(null); setReveal(false) }}
            className="relative shrink-0 text-xs font-semibold text-accent-foreground hover:underline cursor-pointer tap-44"
          >
            {t('Change', 'Đổi')}
          </Button>
        </div>
        {/* ⚠️ THE HIDDEN USERNAME FIELD IS REQUIRED, NOT BELT-AND-BRACES. A reviewer caught
            that rendering the identifier as static text leaves a password input with no
            username anywhere in the form, and every password manager — 1Password, Chrome,
            Safari Keychain — keys on that pairing. Without it they cannot reliably offer the
            saved credential, and crucially cannot offer to SAVE one after a successful
            sign-in, so the feature quietly fails for exactly the people most likely to use a
            password. It stays hidden because the visible identifier is not editable here.
            autoComplete="username" is the documented hook; readOnly stops it becoming a
            second source of truth. */}
        <input
          type="text"
          name="username"
          autoComplete="username"
          value={identifier}
          readOnly
          hidden
          aria-hidden
          tabIndex={-1}
        />
        {/* autoComplete="current-password" (not new-password) so a password manager offers the
            SAVED credential here rather than proposing a fresh one. */}
        {/* ⚠️ SHOW PASSWORD — the house reveal (set-password-form.tsx), one difference on purpose: the
            toggle STAYS in the tab order, because this is a single field and there is no second one for
            Tab to reach first. The label is constant and `aria-pressed` carries the state (the app's
            toggle convention), so a screen reader hears "Show password, toggle button, pressed".
            onMouseDown+preventDefault keeps the field focused (and the keyboard up) through the tap. */}
        <div className="relative">
          <Input
            type={reveal ? 'text' : 'password'}
            autoComplete="current-password"
            enterKeyHint="go"
            aria-label={t('Password', 'Mật khẩu')}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && !isComposingEnter(e) && !loading && password) void signInWithPassword() }}
            placeholder={t('Password', 'Mật khẩu')}
            className="pr-11"
          />
          <Button
            type="button"
            variant="bare"
            size="none"
            aria-label={t('Show password', 'Hiện mật khẩu')}
            aria-pressed={reveal}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => setReveal((v) => !v)}
            className="absolute inset-y-0 right-0 flex w-11 items-center justify-center rounded-r-xl text-muted-foreground hover:text-foreground cursor-pointer"
          >
            {reveal ? <EyeOff className="size-4" aria-hidden /> : <Eye className="size-4" aria-hidden />}
          </Button>
        </div>
        <Button
          variant="cta"
          size="none"
          onMouseDown={(e) => e.preventDefault()}
          // Arrow kept even though the parameter is gone: it is one character of insurance
          // against re-introducing the bug tsc caught when this took an optional first argument
          // and onClick fed React's MouseEvent straight into it as the captcha token.
          onClick={() => signInWithPassword()}
          disabled={loading || !password}
          className="flex min-h-11 w-full items-center justify-center gap-2 rounded-xl py-2.5 text-sm disabled:opacity-100 disabled:bg-muted disabled:text-ink-4 transition-colors cursor-pointer"
        >
          {loading && <Loader2 className="h-4 w-4 animate-spin" />} {t('Sign in', 'Đăng nhập')}
        </Button>
        {error && <p role="alert" className="text-xs font-semibold text-destructive">{signInErrorText(error, t)}</p>}
        {/* ⚠️ THIS LINK IS ALSO THE FORGOT-PASSWORD FLOW, AND THAT IS WHY THERE ISN'T ONE.
            The plan carried a fourth workstream — mint a recovery token, send a reset email,
            build a set-new-password screen — and it turned out to be entirely redundant.
            Every account on this platform can ALWAYS sign in with a code or a link, because
            that is the only way accounts are created in the first place. So the recovery path
            for a forgotten password already exists, is already the most-tested flow in the
            app, and is one tap away: sign in with a code, then change the password in
            Settings. A bespoke reset flow would have added a second credential-bearing email
            template, another token type to expire correctly, and another anti-enumeration
            surface to get right — to reach a screen the user can already reach.
            The copy therefore names BOTH jobs, so someone who has simply forgotten their
            password recognises the way out instead of hunting for the words "forgot".
            ⚠️ It is also not optional for a second reason: password is opt-in from Settings,
            so most visitors who land here never set one at all. */}
        <Button
          variant="bare"
          size="none"
          onClick={() => { retryOnCaptchaSolvedRef.current = null; setStage('input'); setPassword(''); setError(null); setReveal(false) }}
          className="w-full pt-1 text-center text-sm font-semibold text-accent-foreground hover:underline cursor-pointer whitespace-normal"
        >
          {tab === 'email'
            ? t('Forgot it? Use a code or link instead', 'Quên mật khẩu? Dùng mã hoặc liên kết')
            : t('Forgot it? Use a code instead', 'Quên mật khẩu? Dùng mã đăng nhập')}
        </Button>
        {/* Mounted so signInWithPassword() can mint a token — Supabase enforces a captcha on
            the password grant, so without this every attempt would fail as bad credentials. */}
        <Turnstile />
      </div>
    )
  }

  if (stage === 'sent') {
    const webmail = webmailFor(email)
    return (
      // className FIRST so this stage's text-center beats the page's text-left
      // (tailwind-merge: last conflicting class wins).
      <div className={cn(className, 'text-center')}>
        {/* Anchored success mark — the chrome coin (icon-language §6), byte-matching
            ui/empty-state's recipe: brand-50 disc + h-8 glyph at the display stroke.
            bg-tint (a gray) made this the one off-family coin in the app; the blue
            disc is what keeps "check your email" looking like eno, in both themes. */}
        <span className="mx-auto flex h-16 w-16 items-center justify-center rounded-full bg-brand-50">
          <Mail className="h-8 w-8 text-brand" strokeWidth={STROKE_DISPLAY} />
        </span>
        <p className="mt-4 text-lg font-bold text-foreground">{t('Check your email', 'Kiểm tra email của bạn')}</p>
        <p className="mt-1.5 text-sm text-muted-foreground">{t('We sent a magic link to', 'Chúng tôi đã gửi liên kết đăng nhập tới')}</p>
        <p className="text-sm font-semibold text-foreground [overflow-wrap:anywhere]">{email}</p>
        {/* "Open Gmail" / "Open Outlook" by the address's domain (auth-06): one tap to the inbox the link
            went to, instead of leaving the visitor to find it. A new tab, so this screen (and resend) stays. */}
        {webmail && (
          <Button asChild variant="outline" size="sm" className="mt-3 gap-1.5 font-semibold">
            <a href={webmail.url} target="_blank" rel="noopener noreferrer">
              {webmail.name === 'Gmail' ? t('Open Gmail', 'Mở Gmail') : t('Open Outlook', 'Mở Outlook')}
              <ExternalLink className="size-3.5" aria-hidden />
            </a>
          </Button>
        )}
        <p className="mt-3 text-xs text-muted-foreground">
          {t("Didn't get it? Check spam, or", 'Không thấy email? Kiểm tra spam, hoặc')}{' '}
          {/* text-xs: the base is text-sm and this button lives in a text-xs <p> — without it the label jumps 12→14px. disabled:opacity-100 cancels the base's disabled:opacity-50 so it doesn't double-dim against disabled:text-ink-4. */}
          <Button variant="bare" size="none" onClick={sendEmail} disabled={countdown > 0 || loading} className="text-xs font-semibold text-accent-foreground hover:underline disabled:opacity-100 disabled:text-ink-4 disabled:no-underline cursor-pointer disabled:cursor-default">
            {countdown > 0 ? `${t('resend in', 'gửi lại sau')} ${fmtCountdown(countdown)}` : t('resend', 'gửi lại')}
          </Button>
        </p>
        {error && <p role="alert" className="mt-2 text-xs font-semibold text-destructive">{signInErrorText(error, t)}</p>}
        <Button variant="bare" size="none" onClick={reset} className="mt-3 text-sm font-semibold text-accent-foreground hover:underline cursor-pointer">
          {t('Use another method', 'Dùng cách khác')}
        </Button>
        {/* Kept mounted here too so the email "resend" above can mint a fresh token. */}
        <Turnstile />
      </div>
    )
  }

  // Apple's button: beside Google (no fold, or the iOS app) or inside "More options" (the web). `hooks`: its first-frame classes.
  const appleButton = (hooks: string) => (
    <Button variant="bare" size="none" disabled={loading} loading={appleBusy} onClick={pressApple} className={cn(APPLE_BUTTON, hooks, tagAnchor('apple'))}>
      <AppleIcon />
      <span className={PROVIDER_TITLE}>{t('Continue with Apple', 'Tiếp tục với Apple')}</span>
      {lastUsedTag('apple')}
    </Button>
  )
  // "More options" (`foldOthers`): a Base UI disclosure under Google; its panel unmounts while closed. A plain call, never a
  // component, so the email form keeps its identity across renders. `ios-nosiwa-hidden` like Google's: never alone in that app.
  const fold = (body: ReactNode) => !foldOthers ? body : (
    <Collapsible open={moreOpen} onOpenChange={setMoreOpen} className="space-y-3">
      <CollapsibleTrigger render={<Button variant="bare" size="none" type="button" className={cn('group flex min-h-11 w-full items-center justify-center gap-1 text-sm font-medium text-muted-foreground cursor-pointer', gateGoogle && 'ios-nosiwa-hidden')} />}>
        {t('More options', 'Thêm tùy chọn')}
        <ChevronDown className="size-4 transition-transform duration-200 group-data-[panel-open]:rotate-180" aria-hidden />
      </CollapsibleTrigger>
      <CollapsiblePanel className="space-y-3">{body}</CollapsiblePanel>
    </Collapsible>
  )

  return (
    <div ref={formRef} className={cn('space-y-3', className)}>
      {/* `facebookAction`: the one action, then a quiet way to everything else (see the prop). */}
      {/* `web-only`: the eno apps never paint it, not even before the script runs (commit gate, codex + opus: Facebook signs
          in there only beside Apple, Guideline 4.8) — html.native is set by the head script; the landing then drops the prop. */}
      {actionLeads ? (
        <div className="web-only space-y-3">
          <Button variant="cta" size="lg" disabled={loading} loading={facebookBusy} onClick={pressFacebook} className="w-full min-h-11 whitespace-normal text-center" data-provider="facebook">
            {facebookAction}
          </Button>
          <Button variant="bare" size="none" onClick={() => { setOtherWays(true); setMoreOpen(true) }} className="flex min-h-11 w-full items-center justify-center text-sm font-medium text-muted-foreground cursor-pointer">
            {t('Other ways to sign in', 'Cách đăng nhập khác')}
          </Button>
        </div>
      ) : (
      <>
      {/* OAuth — in an in-app browser / iOS PWA, Google rejects OAuth, so it hands off to the real
          browser, and since UX3 J2 it is not the lead there: the email code is (see `emailFirst`), and
          Apple is not offered at all (D7). In the native app's embedded tabs it's hidden outright
          (isNativeTabs). ⛔ FIXED ORDER, GOOGLE THEN APPLE (D6), and both are the same Button shape —
          `min-h-11 w-full rounded-xl`, the same `loading` busy state — so neither outweighs the other
          (Apple HIG: "no smaller than other sign-in buttons"; Google: "approximately the same size"). */}
      {providersShown && !emailFirst && (
          <ProviderPair pair={restyleGoogle} firstFrameHook={gateGoogle}>
            {/* ⛔ OUR OWN BUTTON, AND OUR OWN OAUTH FLOW BEHIND IT — the third and final shape.
                Google prints the redirect HOST on its consent screen, so the only way to have both
                our design and our name on it is to own the redirect: /auth/google/start sends the
                visitor to Google with redirect_uri on eno.vn, and /auth/google/callback trades the
                code for an ID token that Supabase turns into the usual session.
                Google Identity Services got the NAME right but rendered a cross-origin iframe we
                could not style, and refused to accept a click while hidden. See
                src/lib/auth/google-oauth.ts for the whole history. */}
            {/* ⚠️ A REAL BUTTON, NOT A GHOST TEXT ROW. It rendered with no fill and no border (measured on
                /signin at 390: 342x40, background transparent, border 0) — the one sign-in method most
                visitors reach for read LESS like a button than the disabled email CTA beneath it.
                Google's own branding asks for exactly this: a neutral fill, a 1px stroke and the
                full-colour G. 44px tall (min-h-11) like every CTA in this form.
                `variant="bare"`, NOT ghost/outline: both force `hover:text-accent-foreground`, which
                would turn the label brand-blue on hover. The G is `size-5` (20px) — ui/button's base
                clamps any svg WITHOUT a `size-` class to 16px, so h-5/w-5 would silently lose. */}
            {/* SIGN IN WITH APPLE (2026-10-08). With ANY token in the flag Google takes Apple's look —
                PROVIDER_BUTTON: white, a black outline and label, no outline in dark mode — and Apple's title
                typography (PROVIDER_TITLE: 19px bold), so the pair reads as one; it may wrap rather than overflow
                under the apps' text zoom. ⛔ With the flag EMPTY the first branch keeps the old
                button's classes byte-for-byte (B4: the restyle must not leak into the dark deploy). The one
                change there is the busy state, on purpose: `loading` replaces the old hand-built Loader2 swap
                (design-language §5 — commit gate B1 asked); the label still turns into "Signing you in…" for a
                screen reader, as it did. `ios-nosiwa-hidden` (was `ios-app-hidden`): hidden in the iOS app
                before hydration unless the head script marked it `native-siwa` — Google only beside Apple. */}
            {!hideGoogle && (
              <Button variant="bare" size="none" disabled={loading} loading={googleBusy} onClick={pressGoogle} className={cn(restyleGoogle ? GOOGLE_BUTTON : OAUTH_BUTTON_LEGACY, gateGoogle && 'ios-nosiwa-hidden', tagAnchor('google'))}>
                <GoogleIcon />
                {googleBusy ? t('Signing you in…', 'Đang đăng nhập…') : publishing ? t('Publish with Google', 'Đăng tin với Google') : t('Continue with Google', 'Tiếp tục với Google')}
                {lastUsedTag('google')}
              </Button>
            )}
            {/* ⛔ APPLE'S OWN LOOK, PER THE HIG (D6) — App Review evaluates a custom Sign in with Apple button:
                white fill, black logo and title, a 1px black outline in light mode and none in dark mode (an inset
                ring, which takes no height: exactly 44px, like Google); Apple's own logo artwork at the button's height,
                never cropped (AppleIcon); the title at 43% of the height (PROVIDER_TITLE, shared with Google's label) and ALWAYS "Continue with Apple" — the
                busy state is the spinner over it, never a different label. It may grow rather than clip under
                text zoom (B3: no nowrap).
                `ios-nosiwa-hidden` ALWAYS: in the iOS app Apple exists only as the native sheet, so before
                hydration it shows only where the head script found the plugin and `ios` (`native-siwa`).
                `apple-native-only` while `web` is not in the flag: the server's node is then for that iOS
                binary alone, until the mount effect finds a `web-test` tester here. */}
            {showApple && (!foldOthers || appleLeads) && appleButton(foldOthers
              ? 'ios-nosiwa-hidden apple-native-only'
              : cn('ios-nosiwa-hidden', appleWebAll && 'apple-web', !appleWebAll && !appleWebHere && 'apple-native-only'))}
          </ProviderPair>
      )}
      {fold(<>
      {providersShown && !emailFirst && (
        <>
          {showApple && foldOthers && !appleLeads && appleButton('')}
          {/* CONTINUE WITH FACEBOOK, after Google and Apple in a real browser (src/lib/facebook-signin.ts: offered, not
              leading, until it is seen to finish in Facebook's own browser). Google's shape and type, so no provider
              outweighs another (D6); Facebook's own blue "f" on it. In the eno apps only the iOS app's, beside Apple (facebookSignInInIosApp). */}
          {showFacebook && (
            <Button variant="bare" size="none" disabled={loading} loading={facebookBusy} onClick={pressFacebook} className={cn(restyleGoogle ? GOOGLE_BUTTON : OAUTH_BUTTON_LEGACY, tagAnchor('facebook'))} data-provider="facebook">
              <FacebookIcon />
              {t('Continue with Facebook', 'Tiếp tục với Facebook')}
              {lastUsedTag('facebook')}
            </Button>
          )}

          {/* The divider shows whenever a provider does, with Google's own first-frame hook: under the gate
              in the iOS app, a provider can only paint with `native-siwa`. */}
          <div className={cn('flex items-center gap-3 py-1', gateGoogle && 'ios-nosiwa-hidden')}>
            <span className="h-px flex-1 bg-border" />
            <span className="text-xs text-ink-4">{t('or', 'hoặc')}</span>
            <span className="h-px flex-1 bg-border" />
          </div>
        </>
      )}

      {facebookLeads && (
        <>
          <Button variant="bare" size="none" disabled={loading} loading={facebookBusy} onClick={pressFacebook} className={cn(restyleGoogle ? GOOGLE_BUTTON : OAUTH_BUTTON_LEGACY, tagAnchor('facebook'))} data-provider="facebook" data-leads="">
            <FacebookIcon />
            {t('Continue with Facebook', 'Tiếp tục với Facebook')}
            {lastUsedTag('facebook')}
          </Button>
          <OrRule label={t('or', 'hoặc')} className="py-1" />
        </>
      )}

      {/* Email / Phone tabs — real tab semantics (role=tablist/tab/tabpanel, aria-selected,
          roving arrow-key focus) via ui/tabs, CONTROLLED by our own `tab` state: the OTP
          flow below is driven by that state + `stage`, not by Tabs' internal value.
          Two rules govern the classes here, and both are load-bearing:
          1. These className strings hit the PRIMITIVE's own cn(), so tailwind-merge DELETES
             the conflicting base class outright (inline-flex/w-fit/rounded-lg/p-[3px]/bg-muted
             on the list; h-[calc(100%-1px)]/border/px-1.5/py-0.5/font-medium/transition-all on
             the tab). Never pass these via a `render` child — Base UI CONCATENATES a child's
             className, so `font-semibold` would silently lose to the base `font-medium`.
          2. The ACTIVE branch must be written as `data-active:*`, not a JS ternary: Base UI
             emits data-active, and the primitive's `.data-active\:bg-background[data-active]`
             is specificity (0,2,0) — it would beat a plain `.bg-card` (0,1,0). Same-modifier
             overrides make tailwind-merge drop the base ones instead of racing them.
          `group-data-horizontal/tabs:h-auto` drops the list's h-8 (which would squash the
          40px strip to 32px); `outline-none` + duration-100 + active:scale-[0.97] restore
          exactly what ui/button's base was giving these buttons before. */}
      {/* Deliberate behaviour change (2026-07-14), noted so nobody "restores" it: the old strip ran
          reset() on EVERY click, including a re-tap of the tab you were already on — so brushing
          "Phone" while an OTP code was half-typed threw you back to the number field and wiped it.
          onValueChange only fires on an actual change, so a re-tap is now a no-op. "Change number"
          is still the way back. This is the one place the tabs migration is not pixel/behaviour
          identical, and it is an improvement. */}
      <Tabs value={tab} onValueChange={(v) => { setTab(v as 'email' | 'phone'); reset() }} className="gap-3">
        {/* Inside Meta's browsers (facebookLeads) the strip's only working tab is email: no disabled "Phone · soon" there. */}
        <TabsList className={cn('flex w-full items-stretch rounded-full bg-tint p-1 text-sm font-semibold group-data-horizontal/tabs:h-auto', gateTidy && !PHONE_OTP_ENABLED && 'native-app-hidden', facebookLeads && !PHONE_OTP_ENABLED && 'hidden')}>
          {(['phone', 'email'] as const).map((m) => (
            // Selecting a method is LOCATION state (icon-language §5): the active glyph takes
            // the soft duotone — SAME line, plus the brand-100 interior wash (more wash, same
            // line, exactly the bottom nav's active treatment). The washes are LOCAL per-glyph
            // classes (lead ruling, R2 — icon-tokens stays untouched).
            // ⚠️ Mail washes its FLAP PATH, not its rect, and the reason is PAINT ORDER, verified
            // in the rendered DOM: this lucide version emits <path d="m22 7-8.991…"/> (the flap)
            // BEFORE <rect …/> (the body), and SVG paints in document order — so an opaque
            // fill-brand-100 on the rect lands ON TOP of the flap line and deletes it (measured:
            // the glyph became a lineless washed box). §0's signature is "one ink line OVER a
            // soft wash"; a wash that erases the line fails the law it serves. The flap region
            // (the fill an open V encloses) tints the envelope's upper interior and leaves every
            // ink line intact. Phone's single handset path has no such hazard.
            // The condition lives in cn() because the tabs are controlled by our own `tab` state
            // (`tab === m` IS Base UI's data-active), and a runtime `data-active:`-prefixed
            // template string would never be seen by Tailwind's scanner. One closed region each,
            // never the whole silhouette (§0).
            <TabsTrigger key={m} value={m}
              // ⚠️ `disabled`, WHICH THE PRIMITIVE ALREADY STYLES — ui/tabs carries
              // `disabled:pointer-events-none disabled:opacity-50`, so the tab dims and stops
              // responding without a single new class. It also keeps the button focusable-skippable
              // rather than merely looking dead, which a `pointer-events-none` div would not.
              disabled={m === 'phone' && !PHONE_OTP_ENABLED}
              className="flex h-auto cursor-pointer rounded-full border-0 px-0 py-1.5 text-sm font-semibold outline-none transition-colors duration-100 active:scale-[0.97] text-muted-foreground hover:text-muted-foreground dark:text-muted-foreground dark:hover:text-muted-foreground data-active:bg-popover data-active:text-accent-foreground data-active:shadow-sm dark:data-active:bg-popover dark:data-active:text-accent-foreground">
              {m === 'email'
                ? <Mail className={cn('h-4 w-4', tab === m && '[&>path]:fill-brand-100')} />
                : <Phone className={cn('h-4 w-4', tab === m && '[&>path]:fill-brand-100')} />}
              {m === 'email'
                ? tr('Email')
                : PHONE_OTP_ENABLED
                  ? t('Phone', 'Điện thoại')
                  // ⚠️ THE WORD RIDES THE TAB ITSELF, not a tooltip or a line underneath. A
                  // disabled control with no reason on it reads as broken; "soon" is the whole
                  // explanation and it fits.
                  : t('Phone · soon', 'Điện thoại · sắp có')}
            </TabsTrigger>
          ))}
        </TabsList>

        <TabsContent value="email" className="space-y-2">
          {stage === 'input' && (
            <>
              {/* Enter submits, and the on-screen keyboard's return key SAYS so (enterKeyHint) —
                  identical to the phone field below. The guard mirrors the button's `disabled`
                  exactly, so Enter can never fire a send the button itself would refuse. */}
              <Input type="email" inputMode="email" autoComplete="email" enterKeyHint="send" aria-label={tr('Email')} value={email} onChange={(e) => setEmail(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !isComposingEnter(e) && !loading && emailLooksComplete(email)) sendEmail() }} placeholder="you@email.com" />
              {/* onMouseDown+preventDefault holds the email field's focus through the tap. On the
                  native code path this is a focus TRANSFER into the code strip inside one keyboard
                  session — the same invariant the phone "Send code" button documents. Never
                  onPointerDown: that fires before the browser's focus handling and loses the field.
                  Disabled = bg-muted + text-ink-4 (here and on every full-width CTA in this flow,
                  onboarding included), NOT the base's opacity fade: cta's white-on-brand at 40%
                  opacity was white on ~brand-200 — far below AA and still reading as tappable.
                  A flat gray field is unmistakably inert; disabled:opacity-100 cancels the base. */}
              {/* ⚠️ ENABLED ON A COMPLETE ADDRESS, NOT ON AN "@" (auth-06): "an@gmail" was sendable and simply
                  never arrived. emailLooksComplete wants a '.' after the '@' — the Enter guard above is the same test. */}
              <Button variant="cta" size="none" onMouseDown={(e) => e.preventDefault()} onClick={sendEmail} disabled={loading || !emailLooksComplete(email)} className={cn('flex min-h-11 w-full items-center justify-center gap-2 rounded-xl py-2.5 text-sm disabled:opacity-100 disabled:bg-muted disabled:text-ink-4 transition-colors cursor-pointer', tagAnchor('email'))}>
                {loading && <Loader2 className="h-4 w-4 animate-spin" />} {emailCode ? t('Send code', 'Gửi mã') : t('Send magic link', 'Gửi liên kết đăng nhập')}
                {lastUsedTag('email')}
              </Button>
              {/* DELIVERY TOGGLE — link vs code, chosen by the visitor.
                  ⛔ ONLY THE CLIENT MAY DECIDE THIS, and that is why the switch lives here rather
                  than in a server heuristic. api/auth/email-link takes `deliver` from the request
                  precisely so the sender and the screen can never disagree: a server that sniffed
                  the UA and chose differently would show a code box to someone holding only a link,
                  which is a dead end with no way back.
                  ⚠️ LEFT OUT WHEN THE AUTO-DETECT FORCED CODE, because for that cohort — in-app
                  browsers, native, iOS PWA — the link genuinely does not work: it opens in the
                  system browser and signs in a window they have already left. A toggle offering it
                  would be offering the broken path. Everyone else gets it in both directions.
                  ⚠️ Codes are the WEAKER credential today (six digits, and /auth/v1/verify is
                  outside our Postgres rate limiter), which is why this is opt-in rather than the
                  new default — see EMAIL_OTP_LEN for the expiry question that governs that. */}
              {/* ⛔ ONE ROW, RENDERED ALWAYS, INVISIBLE UNTIL THERE IS AN "@" — and the reserve is ONE
                  line now, not two. The delivery toggle and "Use a password" used to be two stacked
                  SecondarySwitch rows, each reserving its line while hidden, so the dialog carried ~84px
                  of blank space between the CTA and the legal line (measured on prod). Side by side,
                  with the short labels, they fit ONE line in both languages at ≥360px — so typing the
                  "@" still moves nothing (the tap-target-under-a-travelling-thumb failure this reserve
                  exists to prevent), at half the cost.
                  ⚠️ THE autoCode ITEM IS DROPPED FROM THE ROW, NOT MADE INVISIBLE — and the old reason
                  for keeping it rendered no longer applies. `autoCode` flips in the mount effect, and
                  when the toggle was its own row that flip unmounted a line and moved the CTA (measured
                  on an in-app UA at 390: 546px → 541px, CLS 0.0068). Inside one row it only shortens
                  that row, which stays one line either way, so nothing below it moves. */}
              {/* ⛔ "DID YOU MEAN @gmail.com?" TAKES THIS SAME RESERVED LINE — it never adds one (auth-06, review
                  2026-10-04). Shown under the CTA in normal flow, it arrived ~700ms after typing stopped and
                  pushed the legal line down and re-centred the dialog, moving the CTA ~12px under a thumb
                  already on its way to it. While a suggestion stands, the row's switches give way to it (one
                  text-xs line either way); "Dismiss" — or taking the fix, or any keystroke — brings them back,
                  so a visitor whose real domain we flagged is never cut off from "Use a password".
                  `announce` is the always-mounted polite live region a screen reader hears it through. */}
              <SecondarySwitchRow
                show={email.includes('@')}
                announce={suggestedDomain ? `${t('Did you mean', 'Bạn muốn nhập')} @${suggestedDomain}?` : ''}
                replaceWith={suggestedDomain ? (
                  <>
                    <span data-email-suggestion="" className="text-xs text-muted-foreground">
                      {t('Did you mean', 'Bạn muốn nhập')}{' '}
                      <Button variant="bare" size="none" onMouseDown={(e) => e.preventDefault()} onClick={() => setEmail(withEmailDomain(email, suggestedDomain))} className="relative tap-44 text-xs font-semibold text-accent-foreground hover:underline cursor-pointer">
                        @{suggestedDomain}
                      </Button>
                      ?
                    </span>
                    <span aria-hidden className="text-xs text-ink-4">·</span>
                    <Button variant="bare" size="none" onMouseDown={(e) => e.preventDefault()} onClick={() => setTypoDismissedFor(email)} className="relative tap-44 text-xs font-semibold text-muted-foreground hover:text-accent-foreground hover:underline cursor-pointer">
                      {t('Dismiss', 'Bỏ qua')}
                    </Button>
                  </>
                ) : null}
                items={[
                  {
                    key: 'deliver',
                    hidden: autoCode,
                    /* ⛔ `disabled: loading`, AND IT IS NOT COSMETIC. The CTA beside it already had
                       this; the toggle did not, so a tap during the in-flight send flipped `emailCode`
                       between the request leaving and `sendEmail` reading it back — the request went
                       with deliver=link and the resolve then rendered the CODE box. That is precisely
                       the "code box with only a link in the inbox" dead end the comment above claims
                       this design prevents. Found in review; the comment was true of the server
                       contract and false of my own switch. */
                    disabled: loading,
                    onClick: () => { setEmailCode((v) => !v); setError(null) },
                    /* ⚠️ "Use a …", matching the password switch, NOT "Send …". The Vietnamese for "Send
                       a magic link instead" is `Gửi liên kết đăng nhập` — character for character the
                       CTA's own label — so in Vietnamese the two read as two send buttons stacked.
                       `Dùng liên kết` stays distinct from the CTA in both languages. */
                    label: emailCode ? t('Use a link', 'Dùng liên kết') : t('Use a code', 'Dùng mã qua email'),
                  },
                  /* Secondary by construction: a text button beside the delivery toggle, shown only
                     once the field holds something that could BE an account. Password is opt-in from
                     Settings, so most visitors have none — leading with it, or making it a third tab,
                     would put a credential most accounts lack beside the two that always work. */
                  {
                    key: 'password',
                    onClick: () => { dropEmailSend(); setStage('password'); setPassword(''); setError(null) },
                    label: t('Use a password', 'Dùng mật khẩu'),
                  },
                ]}
              />
            </>
          )}

          {/* Native only (emailCode) — a link cannot deliver a session into the app, so the
              code lands here instead. Structurally identical to the phone code stage now that both
              are six slots at the same width;
              the two are deliberately NOT yet extracted into one component because the phone
              block carries a dense set of load-bearing comments (autoFocus/keyboard behaviour,
              the disabled= progress-cue tradeoff) that a refactor would have to relocate
              verbatim. Worth doing; not worth doing in the same change that introduces the flow. */}
          {stage === 'code' && (
            <div className="space-y-3">
              <p className="text-center text-xs text-muted-foreground">
                {emailOtpLen === 6 ? t('Enter the 6-digit code sent to', 'Nhập mã 6 số gửi tới')
                  : emailOtpLen === 8 ? t('Enter the 8-digit code sent to', 'Nhập mã 8 số gửi tới')
                  : t('Enter the code sent to', 'Nhập mã gửi tới')} <strong className="text-foreground [overflow-wrap:anywhere]">{email}</strong>
              </p>
              <p className="-mt-1.5 text-center text-2xs text-ink-4">{t('Check spam if it is not there in a minute.', 'Nếu chưa thấy sau một phút, hãy kiểm tra thư rác.')}</p>
              {/* ⚠️ w-10 ON BOTH STRIPS, AND THE OLD ONE OVERFLOWED — MEASURED, NOT REASONED.
                  The rule here was "match the phone strip's total width so the panel never reflows
                  between tabs", satisfied by 8 × 36px == 6 × 48px == 288px. But 288px does not FIT:
                  injected into this card at a 320px viewport it pushes documentElement.scrollWidth
                  from 320 to 336 — and the outgoing 8 × w-9 strip did exactly the same, so the
                  overflow predates this change and simply survived the arithmetic that only ever
                  compared the two strips to EACH OTHER. Six slots at w-10 is 240px: it fits the
                  272px content box, and because both strips are six slots now they still match, so
                  the no-reflow property is kept rather than traded away.
                  ⚠️ A LONGER CODE NARROWS ITS SLOTS: when the server reports more than six digits (emailOtpLen), each slot is
                  w-8, so eight are 256px — inside the same measured 272px box, where eight at w-9 (288px) overflowed. */}
              <InputOTP maxLength={emailOtpLen} value={code} onChange={setCode} onComplete={onCodeComplete} autoFocus autoComplete="one-time-code" inputMode="numeric" containerClassName="justify-center" disabled={loading}>
                <InputOTPGroup>
                  {Array.from({ length: emailOtpLen }, (_, i) => (
                    <InputOTPSlot key={i} index={i} className={`h-12 ${emailOtpLen > 6 ? 'w-8' : 'w-10'} text-base font-semibold data-[active=true]:border-brand data-[active=true]:ring-brand/30`} />
                  ))}
                </InputOTPGroup>
              </InputOTP>
              <Button variant="cta" size="none" onClick={() => verifyEmailCode()} disabled={loading || code.length < emailOtpLen} className="flex min-h-11 w-full items-center justify-center gap-2 rounded-xl py-2.5 text-sm disabled:opacity-100 disabled:bg-muted disabled:text-ink-4 transition-colors cursor-pointer">
                {loading && <Loader2 className="h-4 w-4 animate-spin" />} {t('Verify', 'Xác nhận')}
              </Button>
              <div className="flex items-center justify-between px-1 text-xs">
                <Button variant="bare" size="none" onClick={reset} className="text-xs font-semibold text-muted-foreground hover:text-accent-foreground cursor-pointer">{t('Change email', 'Đổi email')}</Button>
                <Button variant="bare" size="none" onClick={sendEmail} disabled={countdown > 0 || loading} className="text-xs font-semibold text-accent-foreground hover:underline disabled:opacity-100 disabled:text-ink-4 disabled:no-underline cursor-pointer disabled:cursor-default">
                  {countdown > 0 ? `${t('Resend in', 'Gửi lại sau')} ${fmtCountdown(countdown)}` : t('Resend code', 'Gửi lại mã')}
                </Button>
              </div>
            </div>
          )}
        </TabsContent>

        {/* One phone panel, two stages (input → code) — the panel only mounts while the
            Phone tab is active, so the old `tab === 'phone' &&` guards are now implicit. */}
        <TabsContent value="phone">
          {stage === 'input' && (
            <div className="space-y-2">
              <Input type="tel" inputMode="tel" autoComplete="tel" enterKeyHint="send" aria-label={t('Phone', 'Điện thoại')} value={phone} onChange={(e) => setPhone(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !isComposingEnter(e) && !loading && phone.replace(/\D/g, '').length >= 9) sendPhone() }} placeholder="0901 234 567" />
              {/* onMouseDown + preventDefault — the composer focus-hold invariant (see
                  messages/[id]/page.tsx + CLAUDE.md). Tapping this button would otherwise blur
                  the number field, so iOS tears the keyboard down mid-send; the OTP field then
                  mounts and autoFocuses OUTSIDE any user gesture, which on iOS focuses the field
                  without ever re-opening the keyboard. Holding focus here keeps the keyboard up
                  across the handoff. NEVER onPointerDown — that fires before focus and does not
                  hold it. Click is unaffected (preventDefault on mousedown does not cancel it),
                  and keyboard activation goes through keydown, so Tab+Enter is untouched. */}
              <Button variant="cta" size="none" onMouseDown={(e) => e.preventDefault()} onClick={sendPhone} disabled={loading || phone.replace(/\D/g, '').length < 9} className="flex min-h-11 w-full items-center justify-center gap-2 rounded-xl py-2.5 text-sm disabled:opacity-100 disabled:bg-muted disabled:text-ink-4 transition-colors cursor-pointer">
                {loading && <Loader2 className="h-4 w-4 animate-spin" />} {t('Send code', 'Gửi mã')}
              </Button>
              {/* ⚠️ SET EXPECTATIONS BEFORE THE SEND — THERE IS NO SMS FALLBACK ANY MORE.
                  SpeedSMS was removed on 2026-08-02 ("remove speed sms from both"), and it was the
                  only channel that needed nothing installed. A code can now only land in Zalo,
                  WhatsApp or Telegram, so someone with none of them gets NOTHING and no error
                  worth acting on: the hook deliberately answers 200 even when every channel fails,
                  because a non-200 would abort a login Supabase has already recorded.
                  A line the user reads BEFORE tapping is therefore the only honest place to say it.
                  The app named follows the same country rule the server routes on — Zalo for a
                  Vietnamese number, WhatsApp for a foreign one — so the two cannot disagree. */}
              <p className="text-2xs leading-snug text-muted-foreground">{otpAppHint}</p>
              {/* Sits BELOW the delivery warning, not above it: with no SMS fallback the
                  warning is the thing a visitor most needs to read before tapping send, and
                  password is the rarer path. Same 9-digit threshold as the CTA. */}
              <SecondarySwitch
                show={phone.replace(/\D/g, '').length >= 9}
                onClick={() => { dropEmailSend(); setStage('password'); setPassword(''); setError(null) }}
                label={t('Use a password', 'Dùng mật khẩu')}
              />
            </div>
          )}

          {stage === 'code' && (
            <div className="space-y-3">
              <p className="text-center text-xs text-muted-foreground">{t('Enter the 6-digit code sent to', 'Nhập mã 6 số gửi tới')} <strong className="text-foreground">{phone}</strong></p>
              {/* Point at the ONE inbox the hook actually delivered to — shown only
                  once /api/auth/otp-channel confirms it, never a guess. */}
              {sentChannel && (
                <p className="-mt-1.5 text-center text-2xs text-ink-4">
                  {sentChannel === 'sms'
                    ? t('Sent by SMS — check your messages.', 'Đã gửi qua SMS — kiểm tra tin nhắn của bạn.')
                    : `${t('Sent to your', 'Đã gửi tới')} ${sentChannel === 'telegram' ? 'Telegram' : sentChannel === 'whatsapp' ? 'WhatsApp' : 'Zalo'}.`}
                </p>
              )}
              {/* autoFocus lands in the commit that swaps input→code — i.e. AFTER the awaited send,
                  outside any user gesture. Two DIFFERENT platforms, and the difference is why this
                  is written down (an earlier reading of it was wrong in both directions):
                   · NATIVE (Capacitor): the keyboard opens anyway. @capacitor/ios swizzles
                     WKContentView's _elementDidFocus and calls
                     setKeyboardShouldRequireUserInteraction(false) on every WebView it builds
                     (CAPBridgeViewController.swift) — so a programmatic .focus() raises the
                     keyboard with no gesture. Nothing to fix here.
                   · MOBILE SAFARI / iOS PWA (web): it does NOT. There the only reason the keyboard
                     survives is that the keyboard is ALREADY up — the Send button holds the number
                     field's focus (see its comment), making this a focus TRANSFER inside one
                     keyboard session. So don't "fix" the autoFocus (focusing earlier, or on a
                     timer, can't help on web and isn't needed on native) — protect the focus-hold.
                  KNOWN GAP on both, deliberately not papered over: `disabled={loading}` blurs this
                  field for the length of a verify (and of a resend), so a REJECTED code returns to a
                  field that is enabled but unfocused — no keyboard until the user taps a slot. The
                  obvious "fix" is to drop `disabled`; don't. It is also the only PROGRESS cue here
                  (ui/input-otp dims the whole strip via has-disabled:opacity-50), so the strip would
                  sit inert and identical while the network call runs. Note what is NOT the reason:
                  a concurrent verify is already blocked by onCodeComplete's own `loading` guard, so
                  dropping `disabled` would cost the feedback, not the guard. One extra tap after a
                  wrong code is the cheaper bug. */}
              <InputOTP maxLength={PHONE_OTP_LEN} value={code} onChange={setCode} onComplete={onCodeComplete} autoFocus autoComplete="one-time-code" inputMode="numeric" containerClassName="justify-center" disabled={loading}>
                {/* w-10, matching the email strip — see the measurement above: the shared 288px
                    width both strips used overflows a 320px viewport. NB a JSX comment cannot live
                    inside the map callback below: that is expression position, not child position,
                    and it is a syntax error. Nor can one be nested inside another — the inner
                    close-marker ends the outer. Both recorded in CLAUDE.md; I hit both here. */}
                <InputOTPGroup>
                  {Array.from({ length: PHONE_OTP_LEN }, (_, i) => (
                    <InputOTPSlot key={i} index={i} className="h-12 w-10 text-base font-semibold data-[active=true]:border-brand data-[active=true]:ring-brand/30" />
                  ))}
                </InputOTPGroup>
              </InputOTP>
              <Button variant="cta" size="none" onClick={() => verifyPhone()} disabled={loading || code.length < PHONE_OTP_LEN} className="flex min-h-11 w-full items-center justify-center gap-2 rounded-xl py-2.5 text-sm disabled:opacity-100 disabled:bg-muted disabled:text-ink-4 transition-colors cursor-pointer">
                {loading && <Loader2 className="h-4 w-4 animate-spin" />} {t('Verify', 'Xác nhận')}
              </Button>
              <div className="flex items-center justify-between px-1 text-xs">
                {/* text-xs on both: the base is text-sm and this row is text-xs. disabled:opacity-100 cancels the base's disabled:opacity-50 (would double-dim with disabled:text-ink-4). */}
                <Button variant="bare" size="none" onClick={reset} className="text-xs font-semibold text-muted-foreground hover:text-accent-foreground cursor-pointer">{t('Change number', 'Đổi số')}</Button>
                {/* Deliberately NO onMouseDown focus-hold here, unlike "Send code" above — it would
                    be theatre. sendPhone() flips `loading`, which DISABLES the OTP field above, and
                    disabling the focused element blurs it anyway; holding focus through the tap only
                    delays the same blur by one render. The hold is worth it exactly where the field
                    it protects stays ENABLED across the await — the number field in the input
                    stage — and nowhere else. */}
                <Button variant="bare" size="none" onClick={sendPhone} disabled={countdown > 0 || loading} className="text-xs font-semibold text-accent-foreground hover:underline disabled:opacity-100 disabled:text-ink-4 disabled:no-underline cursor-pointer disabled:cursor-default">
                  {countdown > 0 ? `${t('Resend in', 'Gửi lại sau')} ${fmtCountdown(countdown)}` : t('Resend code', 'Gửi lại mã')}
                </Button>
              </div>
            </div>
          )}
        </TabsContent>
      </Tabs>
      </>)}

      {error && <p role="alert" className="text-center text-xs font-semibold text-destructive">{signInErrorText(error, t)}</p>}

      {/* ⛔ IN AN IN-APP BROWSER THE EMAILED CODE LEADS, AND THE PROVIDERS FOLLOW AS REAL BUTTONS (UX3 J2, 2026-10-05;
          owner 2026-10-16: "in facebook browser sign in doesnt show google sign in … we have to fix it"). The code finishes
          right here in four screens; Google refuses webviews outright, so its button opens the real browser — the note
          under it says so, and that the visitor brings a code back, before they tap. Until 2026-10-16 Google was a quiet
          text link here, which the owner could not see as a way to sign in at all. Facebook (src/lib/facebook-signin.ts)
          runs in place, and sits first under the code: it is offered, not leading, until it is seen to finish in
          Facebook's own browser. No Apple here (D7): inside a webview Apple's web sign-in means typing the Apple Account
          password, and the browser hand-off cannot carry it (Apple's refresh token is kept only by the server-side
          callback exchange — TN3194). */}
      {emailFirst && ((showFacebook && !facebookLeads) || !hideGoogle) && (
        // `ios-hide-google`: the server-rendered first frame must not show Google in the iOS app either — the same
        // `ios-nosiwa-hidden` hook as the main button. Facebook is never in the apps, so it needs no hook.
        <div className="space-y-2.5 pt-1">
          <OrRule label={t('or', 'hoặc')} className={cn('pb-1', !showFacebook && gateGoogle && 'ios-nosiwa-hidden')} />
          {showFacebook && !facebookLeads && (
            <Button variant="bare" size="none" disabled={loading} loading={facebookBusy} onClick={pressFacebook} className={cn(restyleGoogle ? GOOGLE_BUTTON : OAUTH_BUTTON_LEGACY, tagAnchor('facebook'))} data-provider="facebook">
              <FacebookIcon />
              {t('Continue with Facebook', 'Tiếp tục với Facebook')}
              {lastUsedTag('facebook')}
            </Button>
          )}
          {!hideGoogle && (
            <div className={cn('space-y-1 text-center', gateGoogle && 'ios-nosiwa-hidden')}>
              <Button
                variant="bare"
                size="none"
                disabled={loading}
                loading={googleBusy}
                onClick={pressGoogle}
                aria-describedby={googleNoteId}
                className={cn(restyleGoogle ? GOOGLE_BUTTON : OAUTH_BUTTON_LEGACY, tagAnchor('google'))}
                data-provider="google"
              >
                <GoogleIcon />
                {t('Continue with Google', 'Tiếp tục với Google')}
                {lastUsedTag('google')}
              </Button>
              {googleInBrowser ? (
                // "Try again" runs the whole hand-over again — a NEW token and the answers sent again (commit gate, opus: the same
                // token could already be spent by a first browser tab, or its POST lost).
                <GoogleInBrowserNotice key={googleInBrowser.n} id={googleNoteId} carried={googleInBrowser.carried} onRetry={continueGoogleInBrowser} onStillHere={() => {
                  // The way by hand is being shown: the app's ⋯ "Open in browser" opens THIS address, so it carries the token now.
                  const token = googleInBrowser.token
                  if (!token) return
                  try {
                    const here = new URL(window.location.href)
                    here.searchParams.set(CARRY_PARAM, token)
                    history.replaceState(history.state, '', `${here.pathname}${here.search}${here.hash}`)
                  } catch { /* "Try again" still carries it */ }
                }} />
              ) : (
                <p id={googleNoteId} className="text-2xs leading-relaxed text-muted-foreground">
                  {inAppGoogle
                    ? (carryHere()
                        ? t('Google opens your browser — your answers go with you, and you carry on there.', 'Google sẽ mở trình duyệt — câu trả lời của bạn đi cùng, và bạn tiếp tục ở đó.')
                        : t('Google opens your browser — you carry on there.', 'Google sẽ mở trình duyệt — bạn tiếp tục ở đó.'))
                    : iosHint
                      ? t('Tap ••• at the top and choose “Open in Safari/Browser” to continue with Google. Or use the code above — it works right here.', 'Chạm ••• ở trên rồi chọn “Mở trong Safari” để tiếp tục với Google. Hoặc dùng mã ở trên — vẫn hoạt động ngay tại đây.')
                      : t('Google opens your browser — then you bring a short code back here.', 'Google sẽ mở trình duyệt — sau đó bạn mang một mã ngắn về đây.')}
                </p>
              )}
            </div>
          )}
        </div>
      )}
      </>
      )}
      {/* Invisible Turnstile — renders a visible challenge only if one is required. Only the email/phone
          SENDS need its token (OAuth is not gated), so the one-action form leaves it unmounted.
          ⛔ MOUNTED WHILE "More options" IS CLOSED (commit gate, opus): getToken() answers undefined while the widget is not up
          yet, so mounting it on open let an autofilled Send in the first second go out with no token; and outside the panel,
          closing the fold never remounts it mid-code. */}
      {!actionLeads && <Turnstile />}
      <p className="pt-1 text-center text-2xs text-ink-4">
        {t('By continuing you confirm you are 18 or older and agree to our', 'Tiếp tục nghĩa là bạn xác nhận đủ 18 tuổi và đồng ý với')}{' '}
        {/* ⚠️ THE QUY CHẾ IS PART OF WHAT IS ACCEPTED (2026-10-01). Opening an account binds the user to the
            platform's Operating regulations (/regulations — the Quy chế hoạt động the sàn TMĐT publishes), so
            the assent line links it beside the Terms and the Privacy Policy, as onboard-client.tsx does. */}
        <a href="/terms" target="_blank" rel="noreferrer" className="font-medium underline underline-offset-2 hover:text-accent-foreground">{t('Terms', 'Điều khoản')}</a>
        {', '}
        <a href="/regulations" target="_blank" rel="noreferrer" className="font-medium underline underline-offset-2 hover:text-accent-foreground">{t('Operating regulations', 'Quy chế hoạt động')}</a>
        {' '}{t('and', 'và')}{' '}
        <a href="/privacy" target="_blank" rel="noreferrer" className="font-medium underline underline-offset-2 hover:text-accent-foreground">{t('Privacy Policy', 'Chính sách bảo vệ dữ liệu cá nhân')}</a>.
        {/* ⛔ THE TERMS' NO-TOLERANCE RULE, SAID BEFORE ANYONE SIGNS IN (App Store Guideline 1.2: "users must agree to
            terms (EULA) and these terms must make it clear that there is no tolerance for objectionable content or
            abusive users"; Apple's 2026-10-28 rejection asks to see it on camera before registering or logging in). The
            sentence is the Terms' own (/terms, "We have no tolerance for objectionable content or abusive users"). */}
        {ugcSafety && (
          <>
            {' '}
            <span className="font-semibold text-muted-foreground">{t('We have no tolerance for objectionable content or abusive users.', 'Chúng tôi không khoan nhượng với nội dung phản cảm và người dùng có hành vi lạm dụng.')}</span>
          </>
        )}
      </p>
    </div>
  )
}

/** How long the page may still be in front after the tap before the notice says how to leave by hand (open-in-browser.tsx). */
const GOOGLE_STILL_HERE_MS = { android: 1500, ios: 4000 } as const

/**
 * Under "Continue with Google" once it has opened the phone's own browser (continueGoogleInBrowser): where to carry on,
 * a retry for the same address, and — while this page is still in front a moment later, so the app did not let go — the
 * way by hand through the app's ⋯, as the live "Open in your browser" screen says it. The emailed code above still works
 * right here. ⛔ Never "it did not open": the app's own "Open in Safari?" leaves this page visible too (open-in-browser.tsx).
 */
function GoogleInBrowserNotice({ id, carried, onRetry, onStillHere }: { id: string; carried: boolean; onRetry: () => void; onStillHere: () => void }) {
  const { tr } = useLanguage()
  const [stillHere, setStillHere] = useState(false)
  useEffect(() => {
    const os = uaOs(navigator.userAgent || '')
    const timer = setTimeout(() => { if (document.visibilityState === 'visible') setStillHere(true) }, GOOGLE_STILL_HERE_MS[os === 'ios' ? 'ios' : 'android'])
    // ⛔ …and BACK IN FRONT SOON AFTER the tap (commit gate, codex): the timer can fire while the app's own sheet or the
    // browser hides this page, and a visitor who comes back must still be told the way by hand (open-in-browser.tsx does
    // the same). Only soon after: one who finished there and opens the app minutes later is told nothing.
    const at = Date.now()
    const back = () => { if (document.visibilityState === 'visible' && Date.now() - at <= 60_000) setStillHere(true) }
    document.addEventListener('visibilitychange', back)
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', back) }
  }, [])
  // Once per showing (each hand-over is its own keyed notice); the handler reads its own token.
  useEffect(() => { if (stillHere) onStillHere() }, [stillHere])
  return (
    <div id={id} role="status" className="space-y-1.5 text-2xs leading-relaxed text-muted-foreground">
      <p className="font-semibold text-foreground">
        {carried
          ? tr('Your browser is opening — sign in with Google there. Your answers go with you.', 'Trình duyệt đang mở — hãy đăng nhập bằng Google ở đó. Câu trả lời của bạn đi cùng.')
          : tr('Your browser is opening — sign in with Google there.', 'Trình duyệt đang mở — hãy đăng nhập bằng Google ở đó.')}
      </p>
      {/* Not every app has the ⋯ (a raw WebView has no menu): the emailed code is said as the way that always works — never
          "above", which a folded form may not show (commit gate, opus). */}
      {stillHere && <p>{tr('Still here? Tap ⋯ at the top right, then “Open in browser” — or sign in right here with a code sent to your email.', 'Vẫn ở đây? Bấm ⋯ ở góc trên bên phải, rồi chọn “Mở bằng trình duyệt” — hoặc đăng nhập ngay tại đây bằng mã gửi qua email.')}</p>}
      <Button variant="link" size="none" type="button" className="text-2xs font-semibold" onClick={onRetry}>
        {tr('Try again', 'Thử lại')}
      </Button>
    </div>
  )
}

/**
 * A secondary text switch under the CTA. Used for "use a password instead" on both tabs and for
 * the link/code delivery toggle on the email tab — same shape, same layout contract, so it stays
 * one component rather than two that drift.
 *
 * ⚠️ IT RESERVES ITS SPACE WHEN HIDDEN. Rendering `show && <Button/>` made the whole form
 * grow by a row the moment the visitor typed an "@", which pushed the CTA out from under a
 * thumb already travelling toward it — the tap-target-moves-mid-gesture failure the app has
 * hit before. `invisible` keeps the row in the layout at all times, and `pointer-events-none`
 * + `tabIndex -1` + `aria-hidden` keep the hidden state genuinely unreachable rather than
 * merely unseen: an invisible button that a screen reader still announces, or that Tab still
 * lands on, is worse than one that is simply absent.
 */
function SecondarySwitch({ show, onClick, label, disabled }: { show: boolean; onClick: () => void; label: string; disabled?: boolean }) {
  return (
    <div className={cn('pt-0.5 text-center', !show && 'invisible pointer-events-none')} aria-hidden={!show}>
      <Button
        variant="bare"
        size="none"
        disabled={disabled}
        tabIndex={show && !disabled ? undefined : -1}
        onMouseDown={(e) => e.preventDefault()}
        onClick={onClick}
        className="text-xs font-semibold text-muted-foreground hover:text-accent-foreground hover:underline cursor-pointer"
      >
        {label}
      </Button>
    </div>
  )
}

/**
 * Several secondary switches on ONE line — the email tab's delivery toggle and "Use a password". Same
 * reserve-when-hidden contract as SecondarySwitch above (invisible + no pointer + tabIndex -1 +
 * aria-hidden while `show` is false), so the form never grows when an "@" is typed; one row is simply
 * half the reserved space of two. A `hidden` item is left out rather than made invisible — the row is
 * one line either way, so leaving an item out moves nothing (see the call site).
 */
function SecondarySwitchRow({ show, items, replaceWith = null, announce = '' }: {
  show: boolean
  items: { key: string; label: string; onClick: () => void; disabled?: boolean; hidden?: boolean }[]
  /** One text-xs line shown INSTEAD of the switches (the email-typo suggestion), in the line already reserved. */
  replaceWith?: ReactNode
  /** Read out by the always-mounted polite live region below; '' says nothing. */
  announce?: string
}) {
  return (
    <div className={cn('relative flex flex-wrap items-center justify-center gap-x-2 gap-y-1 pt-0.5 text-center', !show && 'invisible pointer-events-none')} aria-hidden={!show}>
      {/* ⚠️ MOUNTED BEFORE THERE IS ANYTHING TO SAY — a live region only announces CHANGES to a region that
          already exists. Absolute (sr-only), so it takes no flex slot and no gap. */}
      <p role="status" aria-live="polite" data-email-suggestion-status="" className="sr-only">{announce}</p>
      {replaceWith ?? items.filter((i) => !i.hidden).map((i, idx) => (
        <Fragment key={i.key}>
          {idx > 0 && <span aria-hidden className="text-xs text-ink-4">·</span>}
          <Button
            variant="bare"
            size="none"
            disabled={i.disabled}
            tabIndex={show && !i.disabled ? undefined : -1}
            // The focus-hold: a tap must not blur the email field and drop the keyboard.
            onMouseDown={(e) => e.preventDefault()}
            onClick={i.onClick}
            className="text-xs font-semibold text-muted-foreground hover:text-accent-foreground hover:underline cursor-pointer"
          >
            {i.label}
          </Button>
        </Fragment>
      ))}
    </div>
  )
}

// BOTH PROVIDER TITLES, ONE TYPOGRAPHY (owner, 2026-10-09: "match typography continue with google and continue with
// apple") — Google's 16px bold beside Apple's 19px regular read as two different kinds of button.
// ⛔ THE SIZE IS APPLE'S, AND IT IS NOT FREE. The HIG lets a custom button change its title's font, weight and size,
// but "regardless of the font you choose, the title and button height of your custom button need to use the same
// proportions that the system uses": the title 43% of the height — 19px at our 44px, between the canon's 18 and 20
// steps, so it is the one arbitrary size here. A smaller Apple title breaks that, and a shorter Apple button would be
// "smaller than other sign-in buttons" — so Google's label takes Apple's size, never the reverse.
// Bold: the weight IS free (HIG), and every other control in this form is bold. ⚠️ The canon loads Open Runde in 400
// and 700 only, and maps `font-medium` to 400 — the old Apple title asked for medium and rendered regular.
// ⚠️ A UNITLESS LEADING (1.25 — 23.75px at 19px). The apps' text zoom (native-text-zoom.ts, up to 175%) grows the
// glyphs but never a px/rem line box, so a fixed `leading-6` kept 24px lines under 28px+ glyphs and a wrapped title
// (B3 lets it wrap) overlapped itself.
// Wrapping is real, not hypothetical: in the Join dialog at 320px (a 248px button, 216px inside its padding) English
// needs 231px for Google and 221px for Apple, so BOTH take two lines there; Vietnamese needs 209 and 199 and fits. At
// 360px (256px inside), and on /signin at 320px (240px), both fit (measured in Chromium, 2026-10-09). Longer languages
// (fr, ru, ms, th) wrap at 320px too. Whatever wraps, ProviderPair keeps the two buttons the same height.
const PROVIDER_TITLE = 'text-[19px] font-bold leading-tight' // design-lint-allow: Apple HIG custom button — title = 43% of the 44px height (19px)
/**
 * THE TWO PROVIDER BUTTONS AS ONE PAIR (`pair`: the flag is set) — a grid whose rows are always equal (`auto-rows-fr`),
 * so when one label wraps the other button grows with it. At one shared size "Continue with Google" is ~10px longer
 * than Apple's title, so between the widths where both fit and both wrap — and anywhere under the apps' text zoom —
 * Google alone would take two lines: a 49.5px Google beside a 44px Apple (measured in Chromium, form 255px wide,
 * 2026-10-09; commit gate, codex + opus). `gap-3` is the form's own `space-y-3` (both callers pass only `mt-4`), so
 * the spacing does not move. With the flag EMPTY there is no wrapper at all: the dark deploy's markup stays
 * byte-for-byte (B4).
 * ⛔ THE PAIR CARRIES ITS BUTTONS' FIRST-FRAME HOOK (`firstFrameHook`, commit gate round 2, opus). Under
 * `ios-hide-google` both buttons are `ios-nosiwa-hidden` — so in an iOS binary without the plugin both are hidden
 * before hydration — and an empty grid would still be a block in the form's `space-y-3`: 12px of margin that the
 * email form then jumps out of. Hidden by the same rule, the pair takes no space either. After mount it is never
 * empty: the whole block renders only while a provider does (`providersShown`).
 */
/** On the button's top edge. Inside it, so a screen reader hears it with the button's name. Its button carries `tagAnchor`. */
function LastUsedTag({ label }: { label: string }) {
  return <Badge variant="brand" className="pointer-events-none absolute -top-2 right-3 z-10">{label}</Badge>
}

function ProviderPair({ pair, firstFrameHook, children }: { pair: boolean; firstFrameHook: boolean; children: ReactNode }) {
  if (!pair) return <>{children}</>
  return <div className={cn('grid auto-rows-fr gap-3', firstFrameHook && 'ios-nosiwa-hidden')}>{children}</div>
}
/**
 * BOTH PROVIDER BUTTONS, ONE LOOK (owner, 2026-10-09: "these signin buttons dont share same style, one faded one has
 * more contrast make sure they look same have same contrast"). Apple's colours are the fixed ones — the HIG's custom
 * button is white with a black title and logo, OUTLINED in black on a light background and plain white on a dark
 * one — so Google takes them: a black outline and label, and no outline in dark mode. Google keeps its full-colour G,
 * and drops its Light theme's #747775 stroke and #1F1F1F label, which read as faded beside Apple's black (and its
 * grey stroke stayed on in dark mode, where Apple has none).
 * ⛔ THE OUTLINE IS AN INSET RING, NEVER A BORDER. Under border-box a 1px border sits INSIDE `min-h-11`, so Apple's
 * 44px logo pushed its box to 46px (measured in Chromium, review 2026-10-08). `inset-ring` is a box-shadow: it takes
 * no space, and the focus ring (an outer ring) still draws around it. The hover is a fixed light grey because the tint
 * token turns dark in dark mode, under a black label. `whitespace-normal`: under the apps' text zoom a label wraps
 * inside its button instead of spilling out (B3: grow, never clip). No `transition-colors`: ui/button drops it and
 * keeps its own transition list (the press scale included).
 */
const PROVIDER_BUTTON = 'flex min-h-11 w-full items-center justify-center whitespace-normal rounded-xl inset-ring inset-ring-black bg-white px-4 text-center text-black hover:bg-neutral-100 disabled:opacity-50 cursor-pointer dark:inset-ring-transparent'
/** Google beside Apple (only while NEXT_PUBLIC_APPLE_SIGNIN has a token — plan B3/B4): the shared look, the G 10px
 *  from its label, and Apple's title typography on the label. */
const GOOGLE_BUTTON = `${PROVIDER_BUTTON} gap-2.5 ${PROVIDER_TITLE}`
/** Google's button with the flag EMPTY (byte-for-byte the old classes, B4) — and Facebook's beside it, the same shape. */
const OAUTH_BUTTON_LEGACY = 'flex min-h-11 w-full items-center justify-center gap-2.5 rounded-xl border border-line-strong bg-popover px-4 text-sm font-bold text-foreground transition-colors hover:bg-tint disabled:opacity-50 cursor-pointer'
/**
 * Apple (HIG, Sign in with Apple → Creating a custom button): the shared look; the logo file's height equals the
 * button's, so no vertical padding (AppleIcon's frame carries the logo's own margins, hence `gap-0`).
 */
const APPLE_BUTTON = `${PROVIDER_BUTTON} gap-0`

/**
 * Apple's logo for the custom button, as the HIG requires it: Apple's glyph in the frame Apple ships for a logo
 * beside a title at a 44pt button height — 31 × 44, centred, its padding PART of the artwork (the margin to the
 * button's leading edge and to the title). Never crop it, never scale it apart from the button, never recolour it:
 * `currentColor`, the button's black.
 * ⛔ CHECK THIS PATH AGAINST APPLE'S OWN FILE BEFORE THE iOS FLIP (I11), NOT THE WEB FLIP: it was typed in, not taken
 * from the downloadable "Sign in with Apple" logo files (Apple Design Resources, left-aligned, medium) — the only
 * artwork the HIG allows — and build 3 shows this very button to App Review, which evaluates every custom Sign in
 * with Apple button, before the web ever does (docs/ios-appstore-release.md P9).
 */
function AppleIcon() {
  return (
    <svg className="h-11 w-[31px] shrink-0" viewBox="0 0 31 44" fill="currentColor" aria-hidden="true"><path d="M15.7099491,14.8846154 C16.5675461,14.8846154 17.642562,14.3048315 18.28274,13.5317864 C18.8625238,12.8312142 19.2852829,11.852829 19.2852829,10.8744437 C19.2852829,10.7415766 19.2732041,10.6087095 19.2490464,10.5 C18.2948188,10.5362365 17.1473299,11.140178 16.4588366,11.9494596 C15.9152893,12.56548 15.4200572,13.5317864 15.4200572,14.5222505 C15.4200572,14.6671964 15.4442149,14.8121424 15.4562937,14.8604577 C15.5166879,14.8725366 15.6133185,14.8846154 15.7099491,14.8846154 Z M12.6902416,29.5 C13.8618881,29.5 14.3812778,28.7148761 15.8428163,28.7148761 C17.3285124,28.7148761 17.6546408,29.4758423 18.9591545,29.4758423 C20.2395105,29.4758423 21.0971074,28.2919142 21.9063891,27.1321538 C22.8123013,25.8034827 23.1867451,24.4989691 23.2109027,24.4385749 C23.1263509,24.4144173 20.6743484,23.4119966 20.6743484,20.5972773 C20.6743484,18.1573535 22.6069612,17.0579 22.7156707,16.9733482 C21.4353147,15.1382709 19.4906239,15.0899556 18.9591545,15.0899556 C17.5217737,15.0899556 16.3501271,15.9596309 15.6133185,15.9596309 C14.8161157,15.9596309 13.7652575,15.1382709 12.521138,15.1382709 C10.1532818,15.1382709 7.74950381,17.0941365 7.74950381,20.7905386 C7.74950381,23.0855165 8.64333654,25.513591 9.74278991,27.0838388 C10.6849473,28.4126271 11.5063073,29.5 12.6902416,29.5 Z" /></svg>
  )
}

/**
 * Facebook's logo (Meta brand resources, 2023: the blue #0866FF circle, its "f" white): the path is the circle with the
 * "f" cut out, laid over a white disc so the "f" stays white on a dark button too. Never recoloured, never cropped.
 */
function FacebookIcon() {
  return (
    <svg className="size-5 shrink-0" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="12" fill="#fff" /><path fill="#0866FF" d="M9.101 23.691v-7.98H6.627v-3.667h2.474v-1.58c0-4.085 1.848-5.978 5.858-5.978.401 0 .955.042 1.468.103a8.68 8.68 0 0 1 1.141.195v3.325a8.623 8.623 0 0 0-.653-.036 26.805 26.805 0 0 0-.733-.009c-.707 0-1.259.096-1.675.309a1.686 1.686 0 0 0-.679.622c-.258.42-.374.995-.374 1.752v1.297h3.919l-.386 2.103-.287 1.564h-3.246v8.245C19.396 23.238 24 18.179 24 12.044c0-6.627-5.373-12-12-12s-12 5.373-12 12c0 5.628 3.874 10.35 9.101 11.647Z" /></svg>
  )
}

function GoogleIcon() {
  return <GoogleG className="size-5" />
}

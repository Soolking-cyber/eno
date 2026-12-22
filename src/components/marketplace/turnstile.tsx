'use client'

import { useCallback, useEffect, useRef } from 'react'

// Cloudflare Turnstile — invisible bot check that gates Supabase Auth's SMS/email OTP
// send (signInWithOtp). The token is single-use, so we run the widget in `execute` mode
// and mint a FRESH token on each send (and each resend). appearance:'interaction-only'
// means legit users see nothing; a visible challenge appears only for suspicious traffic.
//
// The SECRET key is NOT here — it lives only in the Supabase dashboard (Auth → Attack
// Protection), where Supabase verifies the token server-side. Only the PUBLIC site key
// is embedded (it's visible in the rendered widget anyway), matching how the public
// GA/Pixel IDs are hardcoded — no Vercel env write needed.
// ⚠️ NO hardcoded fallback. There used to be one, and it is what made a total sign-in
// outage invisible: NEXT_PUBLIC_TURNSTILE_SITE_KEY was never set in production, so every
// build silently used a key that Cloudflare rejects on this hostname (challenges.cloudflare.com
// answered 401, no token was ever issued). Supabase captcha was meanwhile switched ON, so
// every email-magic-link and phone-OTP send waited the full 15s for a token that could not
// arrive, then failed `captcha_failed`. Nobody could sign in except via Google.
//
// A fallback that CANNOT work is worse than no fallback: it turns "not configured" into
// "configured and mysteriously broken". Unset now means unset — getToken() resolves
// undefined immediately, so the failure is instant and legible instead of a 15s hang, and
// the app behaves exactly as it did before captcha existed.
const SITE_KEY = process.env.NEXT_PUBLIC_TURNSTILE_SITE_KEY?.trim() || null
const SCRIPT_SRC = 'https://challenges.cloudflare.com/turnstile/v0/api.js'

type TurnstileApi = {
  render: (el: HTMLElement, opts: Record<string, unknown>) => string
  execute: (id: string, opts?: Record<string, unknown>) => void
  reset: (id: string) => void
  remove: (id: string) => void
}
declare global {
  interface Window {
    turnstile?: TurnstileApi
  }
}

/** The silent path's budget: a trusted visitor has a token in well under a second. */
const SILENT_MS = 15_000
/** After a failure Cloudflare retries by itself, every 8 s: room for three of its tries. */
const RETRY_MS = 30_000
/** From the moment a visible challenge appears: a person has to notice it, reach it and tick it. */
const INTERACTIVE_MS = 120_000

/**
 * ⛔ A WIDGET ERROR IS NOT THE END OF THE ATTEMPT (server logs, 23 Nov – 21 Dec 2026: 18 of about 43 visitors who tried
 * email sign-in were refused `captcha_failed`). The widget runs with Cloudflare's default `retry: 'auto'`, but its first
 * error used to settle getToken() with nothing, so the request left without a token and could only be refused, while the
 * widget was still retrying behind it.
 * These are the codes Cloudflare's table marks "Retry: Yes"
 * (developers.cloudflare.com/turnstile/troubleshooting/client-side-errors/error-codes). Every other code — a bad site
 * key, a hostname not on the list, a wrong clock — will not mend itself, so it still ends the attempt at once.
 */
export function turnstileRetries(code: unknown): boolean {
  return /^(110600|110620|200500|300\d*|600\d*)$/.test(String(code ?? ''))
}

let scriptPromise: Promise<void> | null = null
function loadScript(): Promise<void> {
  if (typeof window === 'undefined') return Promise.resolve()
  if (window.turnstile) return Promise.resolve()
  if (scriptPromise) return scriptPromise
  scriptPromise = new Promise((resolve, reject) => {
    const s = document.createElement('script')
    s.src = SCRIPT_SRC
    s.async = true
    s.defer = true
    s.onload = () => resolve()
    s.onerror = () => {
      scriptPromise = null
      reject(new Error('turnstile script failed to load'))
    }
    document.head.appendChild(s)
  })
  return scriptPromise
}

/**
 * `onSolved` fires whenever the widget produces a token, WHETHER OR NOT a getToken() call is
 * waiting for one — and that "whether or not" is the whole reason it exists.
 *
 * ⚠️ THE STATE IT FIXES IS NOT A STALE-STATE BUG, it is an unconsumed token. In `execute` mode a
 * visitor who has to solve a visible challenge can finish AFTER the in-flight getToken() has already
 * timed out and resolved undefined. The send then went out tokenless, the server answered 403, and
 * the form put "the security check didn't complete" on screen — and only THEN does the widget's own
 * `callback` arrive with a good token and flip itself to a green "Success!". Nothing was listening,
 * so the red text sat above the green tick until the next submit. The owner read that as still
 * broken and said "same" twice while the challenge was in fact passing (screenshot, 2026-07-27).
 *
 * So the signal has to be the callback ITSELF, not the promise: by the time a token exists, the
 * promise that asked for it may be long gone.
 *
 * useTurnstile — render <Widget/> once inside the form, then `await getToken()` right
 * before each OTP send. Resolves with a fresh single-use token, or `undefined` if the
 * script is blocked / errors / times out (in which case the auth call proceeds without
 * a token — a no-op while Supabase CAPTCHA is disabled, and a clean surfaced error once
 * it's enabled). The widget container must stay in the DOM (not display:none) so a
 * visible challenge can render on the rare occasions one is required.
 */
// ⚠️ `onSolved` TAKES NO TOKEN, and the type says so on purpose. A previous revision passed the
// solved token to the listener; that was a double-spend, because the hook also banks it for the
// next getToken() and a Turnstile token is single-use — the loser of the race is rejected as
// `timeout-or-duplicate`, which is indistinguishable from the bug the banking exists to fix.
// Reviewers pointed out that leaving the wider `(token?: string) => void` signature in place
// while the runtime stopped passing one lets a consumer compile fine and receive `undefined`
// only after an interactive challenge — a failure that appears months later, in the rarest path.
// The narrow type makes that a compile error instead. Sole consumer today: sign-in-form.tsx
// (apps/forum has its own separate copy of this file and is unaffected).
export function useTurnstile(opts?: { onSolved?: () => void }) {
  const widgetIdRef = useRef<string | null>(null)
  /** Held in a ref, and updated in an effect rather than during render, so a changing callback never
   *  re-runs `attach` — re-attaching would tear down and re-render the live widget, losing an
   *  in-progress challenge. */
  /** Cloudflare's last widget-error code, kept so a failure can name itself. Cleared on success. */
  const lastErrorRef = useRef<string | null>(null)
  /**
   * A token the widget produced that NOBODY HAS SPENT YET.
   *
   * ⚠️ THIS IS WHAT BREAKS THE SOLVE-PRESS-DISCARD LOOP, and that loop is the actual reported
   * bug. getToken() begins with reset()+execute(), so a visitor who completes a visible
   * challenge and then presses the button has their fresh token THROWN AWAY and is handed
   * another challenge. Solve, press, discarded, solve again — reported twice as "same", and
   * neither retraction of the message nor an automatic resume fixed it, because both left the
   * next press resetting the widget.
   *
   * The callback banks the token here; getToken() spends it instead of resetting when one is
   * waiting. Cleared the instant it is handed out, so it can never be sent twice — a Turnstile
   * token is single-use and a replayed one is rejected upstream, which would look exactly like
   * the bug it fixes.
   */
  const unspentTokenRef = useRef<{ token: string; at: number } | null>(null)
  const onSolvedRef = useRef(opts?.onSolved)
  useEffect(() => { onSolvedRef.current = opts?.onSolved }, [opts?.onSolved])
  const resolverRef = useRef<((t: string | undefined) => void) | null>(null)
  /** Set by the in-flight getToken() call; the widget invokes it when a challenge is about to be
   *  shown, so the timeout can be re-based to human time. See the note in getToken. */
  const interactiveRef = useRef<(() => void) | null>(null)
  /** Set by the in-flight getToken() call; the widget invokes it when it failed and will try again by itself. */
  const retryingRef = useRef<(() => void) | null>(null)
  /** The mounted container, and the render in progress for it: a press can come before the script has loaded. */
  const elRef = useRef<HTMLDivElement | null>(null)
  const readyRef = useRef<Promise<void> | null>(null)

  // Callback ref so the widget re-attaches wherever <Widget/> mounts — the sign-in form
  // has separate branches (input / code / email-sent) and the widget must survive stage
  // changes so `resend` in the email-sent view can still mint a token.
  const attach = useCallback((el: HTMLDivElement | null) => {
    elRef.current = el
    if (!el) {
      readyRef.current = null
      const id = widgetIdRef.current
      if (id && typeof window !== 'undefined' && window.turnstile) {
        try {
          window.turnstile.remove(id)
        } catch {
          /* already gone */
        }
      }
      widgetIdRef.current = null
      resolverRef.current = null
      unspentTokenRef.current = null // do not carry a token across a widget teardown
      return
    }
    if (widgetIdRef.current) return // already attached to a live node
    if (!SITE_KEY) return // unconfigured — render nothing, getToken() resolves undefined
    readyRef.current = loadScript()
      .then(() => {
        // el may have unmounted while the script loaded, or another mount won the race.
        if (!window.turnstile || widgetIdRef.current || !el.isConnected) return
        widgetIdRef.current = window.turnstile.render(el, {
          sitekey: SITE_KEY,
          execution: 'execute',
          appearance: 'interaction-only',
          callback: (token: string) => {
            // BEFORE resolving, so a listener sees "solved" even when nothing is waiting — see the
            // note on onSolved in the hook's doc comment. Guarded because a throw from a consumer's
            // callback here would run inside Turnstile's own callback and lose the token.
            lastErrorRef.current = null
            // ⚠️ EXACTLY ONE CONSUMER PER TOKEN — a Turnstile token is single-use and a replay is
            // rejected upstream as `timeout-or-duplicate`, which looks EXACTLY like the bug this
            // banking exists to fix. The first version exposed one token through three paths at
            // once (banked, passed to onSolved, and handed to the waiting resolver); all three
            // reviewers caught it. If someone is waiting, they get it and nothing is banked.
            // Otherwise it is banked for the next getToken(), and onSolved is told WITHOUT the
            // token so a listener cannot spend it behind the bank's back.
            const waiting = resolverRef.current
            if (waiting) {
              unspentTokenRef.current = null
              resolverRef.current = null
              waiting(token)
              try { onSolvedRef.current?.() } catch (e) { console.warn('[turnstile] onSolved threw', (e as Error)?.message) }
              return
            }
            unspentTokenRef.current = { token, at: Date.now() }
            try {
              // Notified WITHOUT the token — see the note on the hook's signature. The listener's
              // job is to retract a stale message and, if it wants, retry; the retry gets the
              // token from the bank via getToken(), so there is exactly one consumer.
              onSolvedRef.current?.()
            } catch (e) {
              console.warn('[turnstile] onSolved threw', (e as Error)?.message)
            }

          },
          // ⚠️ LOG THE CODE. This used to swallow it, and that is why a total email sign-in
          // outage took a dozen browser probes to pin down on 2026-07-27 instead of one glance at
          // a console: the widget failed, getToken() resolved undefined, the server answered 403
          // captcha_failed, and the only thing anyone could see was "the security check didn't
          // complete". Cloudflare's code says WHICH failure it is — 110200 is "this hostname is
          // not on the widget's allow-list", 400020 is a bad sitekey, 300xxx/600xxx are challenge
          // failures — and those demand completely different fixes, one of them not in this repo.
          // It stays a console.warn rather than surfacing to the visitor: the code is diagnostic,
          // not something a person signing in can act on.
          // Fires the moment the widget decides this visitor must solve something visible. The
          // in-flight getToken() uses it to stop counting in machine time — see the note there.
          'before-interactive-callback': () => {
            interactiveRef.current?.()
          },
          'error-callback': (code?: string) => {
            // ⚠️ KEEP THE CODE, DO NOT JUST LOG IT. The comment above says the code is
            // diagnostic and not something a visitor can act on, and that is true — but it is
            // also the ONLY thing that separates causes needing completely different fixes, and
            // throwing it away means every one of them reaches the user as the same sentence.
            // Twice now a blocking sign-in failure has been reported as "same", and the only way
            // to tell "hostname not allow-listed" (110200, a dashboard fix) from a plain
            // challenge failure was to ask someone to open a console. Retaining it lets the form
            // show it in small print, so a screenshot is a diagnosis.
            lastErrorRef.current = code ?? null
            unspentTokenRef.current = null // a failed widget's banked token is not trustworthy
            console.warn('[turnstile] widget error', code ?? '(no code)')
            // The widget is about to try again: keep waiting for it (turnstileRetries).
            if (turnstileRetries(code)) {
              retryingRef.current?.()
              return true
            }
            resolverRef.current?.(undefined)
            resolverRef.current = null
            return true
          },
        })
      })
      .catch(() => {
        /* blocked (adblock/CSP/offline) — getToken() resolves undefined */
      })
  }, [])

  const getToken = useCallback((): Promise<string | undefined> => {
    return new Promise((resolve) => {
      // ⚠️ SPEND A BANKED TOKEN BEFORE TOUCHING THE WIDGET. Checked first, and deliberately
      // ahead of the `!api || !id` guard, so a token the visitor already solved is usable even
      // if the widget has since been torn down by a stage change.
      // ⚠️ FRESHNESS MATTERS: a Turnstile token lives ~300s and a stale one is rejected as
      // `timeout-or-duplicate` — the same symptom as the loop. 120s is deliberately well inside
      // that, so a banked token is either comfortably valid or discarded in favour of a fresh
      // challenge. Cleared as it is handed out, so it can only ever be spent once.
      const banked = unspentTokenRef.current
      unspentTokenRef.current = null
      if (banked && Date.now() - banked.at < 120_000) {
        resolve(banked.token)
        return
      }
      // Unconfigured, or nothing on the page to render into: no token can ever come.
      const el = elRef.current
      if (!SITE_KEY || !el) {
        resolve(undefined)
        return
      }
      // ⚠️ THE CODE IS **NOT** CLEARED HERE, AND THAT IS THE SECOND ANSWER TO THIS QUESTION.
      // Round one of review said clear it per attempt, so a stale code cannot be pinned on a
      // later failure. I did, and round two showed that erases the very case worth reporting:
      // a hostname rejection (110200) fires from `error-callback` at WIDGET RENDER time, before
      // anyone presses anything, so clearing at the start of getToken() wiped it and the visitor
      // got the generic sentence again after a 15s hang. The two rounds are both right about
      // their own case, and only one of them is about a bug someone can act on.
      // So it is cleared on SUCCESS alone: a token proves the widget works, and until one
      // arrives an unreset error code is still TRUE. The residual imprecision — a challenge
      // failure from an earlier attempt shown against a later timeout — mislabels one challenge
      // failure as another, which changes nobody's next move.
      let settled = false
      let timer = setTimeout(() => finish(undefined), SILENT_MS)
      let interactive = false
      let retried = false
      function finish(token: string | undefined) {
        if (settled) return
        settled = true
        clearTimeout(timer)
        if (interactiveRef.current === extend) interactiveRef.current = null
        if (retryingRef.current === retrying) retryingRef.current = null
        if (resolverRef.current === finish) resolverRef.current = null
        resolve(token)
      }
      /**
       * ⚠️ A HUMAN CANNOT TICK A CHECKBOX IN 15 SECONDS THEY HAVE NOT SEEN YET.
       *
       * 15s is the right budget for the SILENT path — the widget is `interaction-only`, so a
       * trusted visitor gets a token in well under a second and a hung network should not stall
       * sign-in. But when Cloudflare decides this visitor must solve something, that same 15s
       * starts running against a person who has to notice a checkbox appear low in the form, move
       * to it and click. Miss the window and getToken() resolves undefined, the send goes out with
       * no token, and the server answers 403 — surfaced as "the security check didn't complete,
       * tick the verification box if one appears". The copy was describing a box the timeout was
       * pulling out from under them.
       *
       * `before-interactive-callback` fires exactly when the widget is about to demand interaction,
       * so that is the moment to stop counting like a machine and start counting like a person.
       * The clock is not removed — an abandoned challenge must still settle rather than leaving the
       * button spinning forever — it is re-based to two minutes from the moment the challenge
       * appears.
       */
      const extend = () => {
        interactive = true
        clearTimeout(timer)
        timer = setTimeout(() => finish(undefined), INTERACTIVE_MS)
      }
      interactiveRef.current = extend
      // Once per attempt, and never over the longer human clock: a widget that keeps failing must still settle.
      const retrying = () => {
        if (interactive || retried) return
        retried = true
        clearTimeout(timer)
        timer = setTimeout(() => finish(undefined), RETRY_MS)
      }
      retryingRef.current = retrying
      // Settle any superseded caller immediately (instead of leaving it to its 15s timeout).
      resolverRef.current?.(undefined)
      resolverRef.current = finish
      const run = () => {
        if (settled) return
        const api = window.turnstile
        const id = widgetIdRef.current
        if (!api || !id) { finish(undefined); return }
        try {
          // reset() before execute() so subsequent sends always mint a new token rather
          // than replay the consumed one.
          api.reset(id)
          api.execute(id)
        } catch {
          finish(undefined)
        }
      }
      if (widgetIdRef.current && window.turnstile) { run(); return }
      // ⛔ PRESSED BEFORE THE WIDGET WAS UP (a slow phone, a password manager): this used to answer "no token" on the spot.
      // Wait for the script inside the same budget; a script that failed to load is asked for once more by attach().
      void (readyRef.current ?? Promise.resolve()).then(() => {
        if (widgetIdRef.current || settled || elRef.current !== el) { run(); return }
        attach(el)
        void (readyRef.current ?? Promise.resolve()).then(run)
      })
    })
  }, [attach])

  const Widget = useCallback(
    () => <div ref={attach} className="flex justify-center empty:hidden" />,
    [attach],
  )

  return { getToken, Widget, lastErrorRef }
}

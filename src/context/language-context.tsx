'use client'

import React, { createContext, useContext, useState, useMemo, useEffect, useLayoutEffect, useRef, useSyncExternalStore, use } from 'react'
import { detectContentLang } from '@/lib/detect-lang'
import { LANGS, LANGUAGES, matchLanguageTag, type Language } from '@/lib/i18n/langs'
import { TR_OVERRIDES } from '@/lib/i18n/glossary'
import { safeTemplate } from '@/lib/i18n/placeholders'
import { EN, STATIC } from '@/lib/i18n/static-dicts'
import {
  hashStrings,
  trCache,
  trInflight,
  viDict,
  viLoaded,
  loadViOverrides,
  viDictForHydration,
  emitTrChange,
  subscribeTr,
  getTrSnapshot,
  translateText,
  seedViDict,
  waitForTranslation,
  wakeTranslationWaiters,
  drainMtSeed,
  mtSeedScript,
} from '@/lib/i18n/mt-client'
// Next's own hook, from the module next/navigation re-exports it from: importing it there would break every test that mocks
// next/navigation without it, and it is the same module (and context) either way. A no-op outside a Next server render.
import { useServerInsertedHTML } from 'next/dist/shared/lib/server-inserted-html.shared-runtime'
// The same reason: next/navigation's usePathname is this context.
import { PathnameContext } from 'next/dist/shared/lib/hooks-client-context.shared-runtime'
import { readUiDictSlot, type UiDict } from '@/lib/i18n/ui-dict-slot'
import { LANG_COOKIE, variantOfLanguage } from '@/lib/lang-variant'
import { liveFolderOf, pilotOnHost, pinnedPair, pinnedVariant } from '@/lib/lang-pinned'
import { pageInLanguage } from '@/lib/page-in-language'
import { endJourney, followJourney, journeyAt, journeyLanguage } from '@/lib/lang-journey'
import { SIGNED_IN_ACCOUNT_EVENT, signedInAccount } from '@/lib/signed-in-account'

// Re-exported so the many existing importers of the roster keep working
// (the canonical definition now lives in the isomorphic @/lib/i18n/langs).
export { LANGUAGES }
export type { Language }

// Map a browser BCP-47 tag (navigator.language) to a supported Language, or null.
// The shared table (src/lib/i18n/langs.ts LANG_TAG_TABLE): Chinese by script then region, tl/iw/in aliases.
function matchLanguage(raw: string): Language | null {
  return matchLanguageTag(raw, LANGS)
}

// Mirror the active language into a cookie so the server can read it for SSR
// translation / <html lang> / hreflang (a later phase). Purely additive today.
/**
 * ⚠️ AN EXPLICIT CHOICE ALSO LEAVES A MARKER COOKIE, FOR BROWSERS THAT BLOCK localStorage. The `lang`
 * cookie alone cannot say whether the visitor CHOSE a language or it was only detected, and only a
 * choice may outrank the device language. Without this, choosing English where storage is blocked
 * reloaded, found no stored choice, re-detected Vietnamese and reloaded straight back (a reviewer's catch).
 */
const LANG_CHOICE_COOKIE = 'lang-choice'
function writeChoiceCookie() {
  if (typeof document === 'undefined') return
  endJourney() // a choice outranks the language of the pages read so far (lang-journey.ts)
  document.cookie = `${LANG_CHOICE_COOKIE}=1;path=/;max-age=31536000;samesite=lax`
}
function readCookie(name: string): string | null {
  if (typeof document === 'undefined') return null
  const m = document.cookie.match(new RegExp(`(?:^|; )${name}=([^;]*)`))
  return m ? decodeURIComponent(m[1]) : null
}
/**
 * A language picked on a page that does not go through setLang (ucp.<base>'s picker, src/components/ucp/lang-picker.tsx, where
 * the address is the language): the same three records setLang leaves, so the next negotiated page (`/` there) renders it.
 * Without them a visitor whose browser asks for Vietnamese picked English, landed on `/`, and got Vietnamese again.
 */
export function rememberLanguageChoice(lang: Language) {
  writeLangCookie(lang)
  writeChoiceCookie()
  safeSetItem('lang', lang)
}
function chosenCookieLanguage(): Language | null {
  if (readCookie(LANG_CHOICE_COOKIE) !== '1') return null
  const v = readCookie(LANG_COOKIE)
  return v && LANGUAGES.some((l) => l.code === v) ? (v as Language) : null
}

// ⛔ THE SERVER READS THIS NOW (src/proxy.ts → src/lib/lang-variant.ts). It decides which HTML the
// NEXT request renders, so it must always hold the language the visitor is actually reading.
function writeLangCookie(lang: Language, session = false): boolean {
  if (typeof document === 'undefined') return false
  document.cookie = `${LANG_COOKIE}=${lang};path=/;${session ? '' : 'max-age=31536000;'}samesite=lax`
  // ⛔ READ IT BACK — THIS IS THE LOOP GUARD. A reload only helps if the server will SEE the cookie,
  // and it is the one condition that makes a second reload impossible: the next render matches the
  // variant and reconciliation stops. Where cookies are blocked the write silently does nothing, so
  // reloading would land on the same variant forever; that visitor keeps the client-side swap instead.
  return readCookie(LANG_COOKIE) === lang
}

// localStorage access can throw (Safari private mode, storage-blocked WebViews,
// quota) — never let a preference read/write take down the provider.
function safeGetItem(key: string): string | null {
  try { return localStorage.getItem(key) } catch { return null }
}
function safeSetItem(key: string, value: string) {
  try { localStorage.setItem(key, value) } catch { /* storage unavailable — non-fatal */ }
}

// Pick the device language: walk the user's ordered preference list, first match
// wins; English if none of the supported languages appear.
function detectDeviceLanguage(): Language {
  if (typeof navigator === 'undefined') return 'en'
  const prefs = navigator.languages?.length ? navigator.languages : [navigator.language]
  for (const p of prefs) {
    const m = matchLanguage(p)
    if (m) return m
  }
  return 'en'
}

// True inside the Capacitor native shell (iOS/Android WebView). There, navigator.language can lag
// the real DEVICE language (WKWebView especially), so we confirm the locale via @capacitor/device.
function isNativePlatform(): boolean {
  if (typeof window === 'undefined') return false
  const cap = (window as unknown as { Capacitor?: { isNativePlatform?: () => boolean } }).Capacitor
  return !!cap?.isNativePlatform?.()
}

/**
 * ⛔ IS THE PAGE ON SCREEN A FIXED-LANGUAGE GUIDE THAT THE SERVER RENDERED IN ITS OWN LANGUAGE? (SEO wave
 * B, V1 — src/lib/lang-pinned.ts). Such a page cannot change variant by a reload: the proxy pins it
 * again, so a reload is a wasted load at best and a loop at worst, and a client swap into the other
 * variant is exactly the mixed page (Vietnamese prose, English chrome) the pin exists to end.
 * ⚠️ READ ONLY INSIDE EFFECTS AND HANDLERS, never during render: the server has no `window`, and a
 * render that read it would hydrate differently from the HTML.
 * ⚠️ AND ONLY WHEN THE SERVER'S VARIANT IS THE PINNED ONE, which is the whole host rule. The proxy skips
 * the pin on a storefront host (`apple.eno.vn/<guide>` negotiates), so there the variant can differ
 * from the pin, and such a page keeps today's behaviour, reload included. Where a negotiated variant
 * happens to EQUAL the guide's, treating it as pinned is harmless: the page is already consistent (the
 * article's language throughout), and the only thing withheld is a reload into the other variant.
 * ⚠️ NO CLIENT-SIDE HOST TEST, DELIBERATELY. An earlier cut copied the proxy's storefront rule into
 * this file, and reviewers showed the copy could disagree with `storefrontHandleFromHost` (reserved,
 * infra and nested labels); the proxy's own rule cannot ship here without the guide registries it
 * imports. The variant the server actually rendered is the one signal both sides share.
 * ⚠️ THE `/vi` PILOT USES THE SAME RULE (SEO wave B, V3a; dormant until V5): a piloted plain path is pinned
 * to `en` and its `/vi` twin to `vi`, so the mount never reloads across them, even when the visitor's
 * stored choice differs — the banner (lang-suggestion-banner.tsx) offers the twin instead — and
 * `setLang` goes to the twin with `location.assign` (pinnedPair), as on a paired guide. A phase-1 family's
 * `/vi…` twin is pinned to `vi` the same way; its PLAIN path is not pinned (it negotiates, so the mount
 * reconciles there as on any page), and a Vietnamese choice on it goes to the twin (setLang, D2).
 */
function pinnedHere(serverVariant: 'en' | 'vi'): boolean {
  if (typeof window === 'undefined') return false
  return pinnedVariant(window.location.pathname) === serverVariant
}

/**
 * Follows the language of the pages a reader moves through (src/lib/lang-journey.ts). Renders nothing. ⚠️ A CHILD of the provider, so its
 * effect runs before the mount's own decision, which reads what it wrote. It re-runs on a soft navigation; the path itself is read from
 * the window, because a rewritten page's context can hold the internal one.
 */
function JourneyLanguage({ onEnd }: { /** A soft navigation ended it: back to the device's language. */ onEnd: (device: Language) => void }) {
  const path = useContext(PathnameContext)
  const loaded = useRef(false)
  useEffect(() => {
    const soft = loaded.current
    loaded.current = true
    if (safeGetItem('lang') || chosenCookieLanguage()) return
    const device = detectDeviceLanguage()
    // ⚠️ A Korean listing to /price/… is English to English for the server, so nothing else here would see the change. (A load decides for itself.)
    if (followJourney(window.location.pathname, device) && soft) onEnd(device)
  }, [path])
  return null
}

/** The visitor's own language: a stored choice, then a chosen cookie, then the device. */
function preferredLanguage(): Language {
  const stored = safeGetItem('lang') as Language | null
  if (stored && LANGUAGES.some((l) => l.code === stored)) return stored
  return chosenCookieLanguage() ?? detectDeviceLanguage()
}

interface LanguageContextProps {
  lang: Language
  setLang: (lang: Language) => void
  t: (key: string) => string
  // Inline UI-string helper: tr('English', 'Tiếng Việt?'). Returns the English
  // source for en, the hand-authored Vietnamese for vi (if given), and a cached
  // machine translation for every other language (and for vi when no hand
  // translation is supplied). Safe to call anywhere tr is in scope.
  tr: (en: string, vi?: string, ctx?: string) => string
  /**
   * SERVER ONLY, ON A LANGUAGE FOLDER'S PAGE: the folder language's UI translation of `en`, recorded for the browser (see
   * MtDictGate). Undefined everywhere else — useTr's first render reads it so a <Tr> renders translated on the server.
   */
  ssrMt?: (en: string) => string | undefined
}

const LanguageContext = createContext<LanguageContextProps | undefined>(undefined)

/** A language folder's UI dictionary for this server render (MtDictGate); null in the browser and on en|vi pages. */
const MtSsrContext = createContext<UiDict | null>(null)

/**
 * ⛔ A LANGUAGE FOLDER'S PAGE RENDERS ITS INTERFACE IN ITS LANGUAGE ON THE SERVER (src/lib/lang-pinned.ts LIVE_FOLDERS) — the
 * point of the folder: a crawler reads `/ko/c/rentals` in Korean. The root layout primed the language's dictionary
 * (ui-dict.server.ts) before rendering the providers; this gate reads it with use() and hands it to the provider, whose tr()
 * and useTr() look strings up in it and RECORD each one used; the provider ships exactly those to the browser in inline
 * scripts (useServerInsertedHTML), which the browser's tr() drains into trCache before its first lookup — so hydration
 * sees the server's text, and the page carries only its own strings in only its own language (owner 11-25 page weight).
 * ⚠️ NO PRIMED DICTIONARY IS A FAILED RENDER, not an English page: ISR would keep English under `/ko/` for hours.
 * ⚠️ HOOKLESS, like ViDictGate (React #467 note there). The provider element is rendered on both sides (value null in the
 * browser) so the tree has one shape.
 */
function MtDictGate({ initialLang, children }: { initialLang: Language; children: React.ReactNode }) {
  let dict: UiDict | null = null
  if (typeof window === 'undefined' && initialLang !== 'en' && initialLang !== 'vi') {
    const primed = readUiDictSlot(initialLang)
    if (!primed) throw new Error(`[i18n] no UI dictionary was primed for ${initialLang} (src/app/[lang]/layout.tsx)`)
    dict = use(primed as Promise<UiDict>)
  }
  return <MtSsrContext.Provider value={dict}>{children}</MtSsrContext.Provider>
}

/**
 * ⛔ A VIETNAMESE PAGE NEEDS THE DICTIONARY BEFORE ITS FIRST RENDER — ON THE SERVER AND IN
 * HYDRATION ALIKE — OR THE CLIENT'S TEXT DISAGREES WITH THE SERVER'S HTML. It used to arrive as a
 * prop from the root layout, which serialized all 2,060 entries (171 KB, 53 KB gz) into the RSC
 * payload of EVERY Vietnamese document — 66% of a static page's gzipped HTML, re-sent on every
 * full load because inline flight data cannot be cached (audit #1).
 *
 * Now this gate SUSPENDS on the lazy dictionary chunk instead (loadViOverrides — a content-hashed
 * Next chunk the browser caches across pages). On the server that is a one-time module load per
 * process. In hydration React keeps the server HTML on screen and resumes once the chunk lands, so
 * nothing mismatches and nothing is render-blocking: the page PAINTS from its HTML exactly as
 * before and becomes interactive after the chunk (cached after the first page).
 *
 * ⚠️ IT IS ITS OWN HOOKLESS COMPONENT ABOVE THE PROVIDER, AND THAT IS LOAD-BEARING. The first cut
 * called `use()` at the top of LanguageProvider, before its `useState`s. A component that suspends
 * on its first mount is REPLAYED when the promise settles, and that replay threw React #467
 * ("Update hook called on initial render") in the production build — measured in the browser on
 * /about. A component with no hooks has nothing to replay, and the provider below it mounts once,
 * with the dictionary already there, exactly as it did when it arrived as a prop.
 * `use()` is given a memoized promise (viDictForHydration), so every retry sees the same object. On
 * the client it never rejects — a failed chunk degrades the page (English and machine-translated
 * strings, see viDictForHydration) instead of taking it down; on the server a failure fails the
 * render rather than caching English at a Vietnamese URL.
 *
 * ⚠️ THE TRADE, MEASURED: on a cold cache the whole tree hydrates only after this chunk arrives
 * (53 KB gz — the same bytes the inline dictionary used to add to the document, so a first visit
 * costs about what it did). Every LATER full page load is ~54 KB gz lighter and the chunk comes from
 * cache: /about in Vietnamese 75.7 → 21.6 KB gz, home 111.6 → 57.8 KB gz.
 */
function ViDictGate({
  initialLang,
  initialViDict,
  children,
}: {
  initialLang: Language
  initialViDict?: Record<string, string>
  children: React.ReactNode
}) {
  if (initialViDict) seedViDict(initialViDict)
  else if (initialLang === 'vi' && !viLoaded) use(viDictForHydration())
  return children
}

/** The provider. `initialViDict` remains for tests and any caller that already holds the dictionary. */
export function LanguageProvider(props: {
  children: React.ReactNode
  initialLang?: Language
  initialViDict?: Record<string, string>
}) {
  return (
    <ViDictGate initialLang={props.initialLang ?? 'en'} initialViDict={props.initialViDict}>
      <MtDictGate initialLang={props.initialLang ?? 'en'}>
        <LanguageProviderInner initialLang={props.initialLang}>{props.children}</LanguageProviderInner>
      </MtDictGate>
    </ViDictGate>
  )
}

/**
 * ⛔ `initialLang` IS THE LANGUAGE THE SERVER ALREADY RENDERED, AND STARTING ANYWHERE ELSE UNDOES THE
 * FEATURE. This provider used to start at 'en' on every request and switch after hydration, so a
 * Vietnamese visitor read English for 4–6 s on a throttled phone and watched the layout shift as it
 * swapped. The proxy now picks the variant from the `lang` cookie / Accept-Language and the root layout
 * passes it here, so the first paint is already in the right language and hydration agrees with it.
 * The nine machine-translated languages still arrive on the English variant and swap client-side.
 */
function LanguageProviderInner({
  children,
  initialLang = 'en',
}: {
  children: React.ReactNode
  initialLang?: Language
}) {
  const [lang, setLangState] = useState<Language>(initialLang)
  // The variant THIS page was rendered in. Server text, data and every router-cache entry are in it,
  // whatever the client state says later, so every "does this need a reload" question is asked against
  // it — not against `lang`, which can already have been swapped client-side.
  const serverVariant = variantOfLanguage(initialLang)
  /**
   * ⛔ A LANGUAGE FOLDER'S PAGE (`/ko/…`): the server rendered a machine-translated language, which only a live folder does
   * (lang-pinned.ts). Its language is its URL's, like a pinned guide's: the mount never reloads it, swaps it or writes a
   * cookie for it — a Googlebot with an en-US navigator, or a reader who stored `fr`, still gets the Korean page the URL
   * names (gate review 2026-12-02: `serverVariant` alone reads it as English) — and a pick goes to that language's URL.
   */
  const folderPage = initialLang !== 'en' && initialLang !== 'vi'
  const [dicts, setDicts] = useState<Partial<Record<Language, Record<string, string>>>>(STATIC)

  // The folder page's server-side dictionary and what this render used of it (MtDictGate). The record is per mounted
  // provider — one per server request — and each entry is shipped once, by whichever inserted-HTML callback runs first.
  const ssrDict = useContext(MtSsrContext)
  const seed = useRef<{ seen: Set<string>; pending: Map<string, string> } | null>(null)
  if (ssrDict && !seed.current) seed.current = { seen: new Set(), pending: new Map() }
  const ssrMt = ssrDict
    ? (en: string): string | undefined => {
        const v = ssrDict[en]
        const rec = seed.current!
        if (v != null && !rec.seen.has(en)) { rec.seen.add(en); rec.pending.set(en, v) }
        return v
      }
    : undefined
  useServerInsertedHTML(() => {
    const rec = seed.current
    if (!rec || !rec.pending.size) return null
    const entries = Object.fromEntries(rec.pending)
    rec.pending.clear()
    return <script dangerouslySetInnerHTML={{ __html: mtSeedScript(initialLang, entries) }} />
  })

  useEffect(() => {
    // A saved preference always wins; otherwise fall back to the device language
    // (navigator.languages), then English.
    // ⚠️ A STORED CHOICE, THEN THE DEVICE — and state changes only when that differs from what the
    // server already rendered, so a correctly-served page never swaps. A DETECTED cookie is deliberately
    // not read back here: it only records the LAST detection, and letting it win would pin a visitor to
    // their old browser language after they change it. A CHOSEN one is (see chosenCookieLanguage). The server's first
    // render can be one page stale in that case; this corrects it and rewrites the cookie.
    /**
     * ⛔ A MOUNT THAT NEEDS THE OTHER VARIANT RELOADS ONCE — A CLIENT SWAP WOULD LEAVE A MIXED PAGE.
     * Server-rendered text (a category lede, listing data) cannot follow a state change, so switching
     * here left Vietnamese server text beside English client labels. It happens when the cookie the
     * server read is gone but the stored choice is not — Safari expires JS-written cookies after 7 days —
     * or when the device language changed since the cookie was written. The cookie is rewritten first,
     * so the reload renders the right variant; a per-session marker stops a loop where cookies are
     * blocked, and that visitor keeps the old client-side swap.
     */
    // A language folder's page is its URL's language (folderPage above): nothing to reconcile.
    if (folderPage) return
    const reconcile = (next: Language, session = false) => {
      /**
       * ⛔ ON A PINNED GUIDE THE MOUNT NEVER CROSSES VARIANTS (V1). An English reader on a Vietnamese guide
       * keeps the Vietnamese page: no reload (the proxy would pin it again), no client swap (English
       * chrome around Vietnamese prose), and no cookie write, so the pages they go to next still render
       * in their language.
       * ⚠️ A MACHINE-TRANSLATED LANGUAGE ON AN ENGLISH GUIDE IS ADOPTED, AS ON EVERY ENGLISH PAGE. The pin is
       * a server-variant contract (en | vi); the nine machine-translated languages are a client layer over
       * the English variant everywhere, guides included, exactly as before V1. Refusing them here was tried
       * and every review round found a new path around it (a soft navigation between two English pages, a
       * choice made on a guide not following the reader onward) — so this rule stays at the variant.
       */
      if (variantOfLanguage(next) !== serverVariant && pinnedHere(serverVariant)) return
      const cookieHeld = writeLangCookie(next, session)
      const marker = `lang-reload:${next}`
      if (variantOfLanguage(next) === serverVariant) {
        // Agreement: forget any earlier attempt, so a LATER mismatch in this tab can reload again
        // rather than inheriting a spent guard and leaving a mixed page (a reviewer's catch).
        try { sessionStorage.removeItem(marker) } catch { /* no storage */ }
        if (next !== initialLang) setLangState(next)
        return
      }
      let already = false
      // Storage may be unavailable; the cookie read-back above is the guard that cannot be missing.
      try { already = sessionStorage.getItem(marker) === '1'; sessionStorage.setItem(marker, '1') } catch { already = false }
      if (cookieHeld && !already) { window.location.reload(); return }
      setLangState(next)
    }
    const stored = safeGetItem('lang') as Language | null
    if (stored && LANGUAGES.some((l) => l.code === stored)) {
      reconcile(stored)
      return
    }
    const chosen = chosenCookieLanguage()
    if (chosen) {
      reconcile(chosen)
      return
    }
    // Then the language they are shopping in (lang-journey.ts), which outranks the device's for this browser session.
    const journey = journeyLanguage()
    if (journey) {
      reconcile(journey, true)
      return
    }
    /**
     * ⛔ NATIVE: ONE SOURCE OF TRUTH, OR THE APP RELOADS TWICE ON EVERY LAUNCH. WKWebView's
     * navigator.language can be the APP's locale while @capacitor/device reports the OS's; reconciling
     * with the first and then the second flipped the cookie between them and reloaded for each
     * (a reviewer's catch). The native shell waits for the device answer and uses only that, falling
     * back to the navigator if the plugin is missing. Until it resolves, the server-rendered language
     * (from last launch's cookie) is what shows.
     */
    if (isNativePlatform()) {
      void (async () => {
        let dev: Language | null = null
        try {
          const { Device } = await import('@capacitor/device')
          dev = matchLanguage((await Device.getLanguageTag()).value)
        } catch { /* plugin missing / not synced — fall back below */ }
        // The user may have picked a language explicitly while this resolved.
        if (safeGetItem('lang') || chosenCookieLanguage()) return
        reconcile(dev ?? detectDeviceLanguage())
      })()
      return
    }
    reconcile(detectDeviceLanguage())
  }, [])

  /**
   * ⛔ ADOPT THE VARIANT A SOFT NAVIGATION ARRIVED IN (V1). Next 16.3.6 treats `/[lang]` with another
   * value as the SAME root layout (is-navigating-to-new-root-layout.js compares the param's name, not
   * its value), so following a link from an English page to a Vietnamese guide is a SOFT navigation.
   * If React keeps this provider mounted through it, `useState` keeps 'en' while `initialLang` becomes
   * 'vi', and the page shows Vietnamese server text inside English client chrome. (Measured on the
   * production build, 4× and 6× CPU: the soft navigation ends with the same header and footer text as a
   * direct load of the guide, and Back with the English page's.) So when `initialLang` changes after mount,
   * the state moves to it — or to the visitor's own language when that shares the new variant (a
   * machine-translated choice on an English page).
   * ⚠️ NO RELOAD AND NO COOKIE WRITE HERE: the server already rendered this variant for this request,
   * so there is nothing to correct, only state to catch up.
   * ⚠️ HERE, NOT IN ViDictGate. That component must stay hookless (see its note, React #467); it
   * already suspends on the dictionary when the new variant is Vietnamese.
   */
  // ⚠️ A LAYOUT EFFECT, SO THE CATCH-UP LANDS BEFORE PAINT: a passive effect let the first frame of the
  // navigation show English client chrome around Vietnamese server text (a reviewer's catch).
  // ⚠️ IT NEEDS NO PATH: the variant the server rendered is the whole answer. (Where a path IS read in an
  // effect — pinnedHere — it is current: Next's HistoryUpdater pushes the URL in a useInsertionEffect,
  // which runs in the same commit before any layout or passive effect; app-router.js, Next 16.3.6.)
  const adopted = useRef(initialLang)
  useLayoutEffect(() => {
    if (adopted.current === initialLang) return
    adopted.current = initialLang
    // The language they are shopping in before the device's (lang-journey.ts; a choice ends it), but not on a page pinned to English.
    const own = (journeyAt(window.location.pathname) === 'end' ? null : journeyLanguage()) ?? preferredLanguage()
    // Into a language folder's page: its language (folderPage). Out of one: the reader's own where it shares the variant.
    setLangState(!folderPage && variantOfLanguage(own) === variantOfLanguage(initialLang) ? own : initialLang)
  }, [initialLang])

  // Persist the chosen language to the signed-in user's Profile so SERVER-sent messages
  // (e.g. moderation notifications, which the recipient can't supply a cookie for) reach
  // them in this language. Debounced so only the settled language is written (the mount
  // effect above may flip en→vi first). GUESTS ARE SKIPPED (no Supabase auth cookie):
  // firing anyway 401s, and although .catch() swallows the JS error the browser still
  // logs the failed request to console — Lighthouse flags that on every guest page load
  // (Best Practices 100→96), and each one burned a function invocation for nothing.
  //
  // ⛔ THE "ALREADY SAVED" MARKER IS PER ACCOUNT. It used to hold only the language, per browser, so
  // after an account switch in the same browser the new account matched the old one's marker and was
  // never saved — its Profile.locale stayed whatever it was, and a chat partner's translate strip
  // compared against that stale value (owner test, 2026-10-20). AuthProvider announces the account
  // (src/lib/signed-in-account.ts); until it has, nothing is sent.
  const [account, setAccount] = useState<string | null | undefined>(undefined)
  useEffect(() => {
    const onAccount = (e: Event) => setAccount((e as CustomEvent<{ userId: string | null }>).detail.userId)
    window.addEventListener(SIGNED_IN_ACCOUNT_EVENT, onAccount)
    // An announcement made before this listener attached (AuthProvider is a CHILD, so its effects run first).
    setAccount(signedInAccount())
    return () => window.removeEventListener(SIGNED_IN_ACCOUNT_EVENT, onAccount)
  }, [])
  useEffect(() => {
    if (typeof document === 'undefined' || !/(^|;\s*)sb-[^=]*-auth-token/.test(document.cookie)) return
    if (!account) return
    // ⛔ THE VISITOR'S LANGUAGE, NOT THE ARTICLE'S (V1): on a pinned guide `lang` can be the article's, and
    // syncing it would switch an English member's notifications to Vietnamese for reading one guide. So
    // there the locale is their own preference — which also carries a choice made on the guide itself,
    // even one the page cannot show (English on an unpaired Vietnamese guide).
    // A journey's language is the pages', not theirs (lang-journey.ts): the same answer there.
    const locale = folderPage || pinnedHere(variantOfLanguage(initialLang)) || journeyLanguage() ? preferredLanguage() : lang
    // Skip when THIS ACCOUNT's settled language was already synced (persisted marker), so a
    // hard load doesn't re-POST the same locale on every visit.
    const marker = `${account}|${locale}`
    if (safeGetItem('lang-synced') === marker) return
    const id = setTimeout(() => {
      fetch('/api/profile/locale', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ locale }) })
        .then((r) => { if (r.ok) safeSetItem('lang-synced', marker) })
        .catch(() => {})
    }, 800)
    return () => clearTimeout(id)
  }, [lang, account])

  // Seed BOTH translation systems (t() dictionary + <Tr>/tr cache) from one map
  // of {englishSource: translation}, then repaint consumers.
  const seedFromMap = (target: Language, map: Record<string, string>) => {
    for (const [en, val] of Object.entries(map)) trCache.set(`${target} ${en}`, val)
    // vi has a hand-authored t() dictionary (STATIC.vi) — never overwrite it with
    // machine translations; only its <Tr> cache (above) gets warmed.
    if (target !== 'vi') {
      const dict: Record<string, string> = {}
      for (const k of Object.keys(EN)) dict[k] = map[EN[k]] ?? EN[k]
      setDicts((d) => ({ ...d, [target]: dict }))
    }
    emitTrChange() // repaint tr() consumers now that the cache is warm
    wakeTranslationWaiters() // and a <Tr>/useTr text an earlier failed request left in English
  }

  // Warm EVERY static UI string for the active language in ONE batch (then cache
  // to localStorage), so the in-language swap is instant — no per-string lazy
  // /api/translate cascade. Repeat visits seed synchronously from localStorage.
  useEffect(() => {
    if (lang === 'en') return // source language — nothing to translate
    // Vietnamese is hand-authored (the lazily-imported vi-overrides dict in tr()/useTr());
    // skip the machine-translation prefetch entirely. Any string not yet in the
    // overrides falls back to lazy per-string machine translation via tr()/useTr().
    if (lang === 'vi') return
    let cancelled = false
    // Lazy-load the big UI string list ONLY for a third language (en/vi already
    // returned above), so it never ships in the en/vi first-load bundle.
    /**
     * ⚠️ TWO CATALOGUES, MERGED HERE, AND THE SERVICES ONE IS ALIASED AWAY ON eno.vn.
     *
     * The combined list used to carry 26 e-Visa strings into every marketplace client. Splitting it
     * is not enough on its own — a runtime `IS_SERVICES ?` around the import would NOT keep the
     * services file out of the bundle, because the flag is not dead-code-eliminated across module
     * boundaries (measured; see src/lib/edition.ts). next.config.ts therefore aliases
     * `@/generated/ui-strings.services` to an empty stub on a marketplace build, so this import
     * resolves to `[]` and the words are not in the artifact at all.
     *
     * Both stay lazy: neither ships in the en/vi first-load bundle, which is what the early return
     * above is for.
     */
    Promise.all([
      import('@/generated/ui-strings'),
      import('@/generated/ui-strings.services'),
    ]).then(([core, services]) => {
      const UI_STRINGS = [...core.UI_STRINGS, ...services.UI_STRINGS_SERVICES]
      if (cancelled) return
      // Key the cache by a hash of the CURRENT string set, so adding/changing any
      // UI copy auto-invalidates stale caches (otherwise new strings stay English).
      // The version segment busts every client's cached UI dictionary when the
      // *translations* change (not the source) — g2: Azure→Google re-translate;
      // g3: 2026-07-06 purge of half-English dictionaries persisted while the prod
      // translate key was dead + the curated category glossary.
      const cacheKey = `ui-dict:g3:${hashStrings(UI_STRINGS)}:${lang}`
      const cached = typeof localStorage !== 'undefined' ? localStorage.getItem(cacheKey) : null
      if (cached) {
        try { seedFromMap(lang, JSON.parse(cached)); return } catch { /* refetch */ }
      }
      // Fetch the dictionary in chunks so a not-yet-warmed language (many cache
      // misses) stays under the endpoint's per-request billable cap; an already
      // cached language just resolves in a few cheap parallel hits.
      const CHUNK = 100
      const chunks: string[][] = []
      for (let i = 0; i < UI_STRINGS.length; i += CHUNK) chunks.push(UI_STRINGS.slice(i, i + CHUNK))
      Promise.all(
        chunks.map((texts) =>
          fetch('/api/translate', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ texts, target: lang }),
          })
            .then((r) => (r.ok ? r.json() : null))
            // A partial answer (the route's degraded rate-limited path) seeds the UI but
            // must not be PERSISTED: under the current cache key a 99%-complete dict
            // would freeze its English stragglers until the harvest hash next changes.
            .then((d) => (d && Array.isArray(d.translations) ? { translations: d.translations as string[], partial: d.partial === true } : null))
            .catch(() => null),
        ),
      ).then((results) => {
        if (cancelled) return
        const map: Record<string, string> = {}
        let anyFail = false
        results.forEach((res, ci) => {
          if (!res || res.partial) anyFail = true
          // ⛔ A FAILED CHUNK KEEPS WHAT IS ALREADY CACHED (2026-12-09): a language folder's page seeds trCache with the
          // server's own translations (drainMtSeed), and writing the English over them here flipped a rendered German page
          // back to English the moment one chunk failed (a 403 or 429) — found on ucp.eno.vn's preview. Unknown strings
          // still fall back to the English, as before, so a failure never starts a per-string request cascade.
          chunks[ci].forEach((s, i) => { map[s] = res ? (res.translations[i] ?? s) : (trCache.get(`${lang} ${s}`) ?? s) })
        })
        seedFromMap(lang, map)
        // Cache only a COMPLETE, actually-translated dictionary — never persist a
        // partial result. `anyFail` only catches HTTP-level chunk failures; a dead
        // provider 200s with per-string ENGLISH passthroughs, and the old "at least
        // one translated" guard froze half-English dictionaries into localStorage
        // for every visitor (2026-07-06 audit: 573/1051 ru strings were English).
        // Require ≥95% of strings to actually differ from source before persisting
        // (a few legit source-identical strings — brand names, "OK" — always exist).
        const translated = UI_STRINGS.reduce((n, s) => (map[s] !== s ? n + 1 : n), 0)
        if (!anyFail && translated >= UI_STRINGS.length * 0.95) {
          try {
            localStorage.setItem(cacheKey, JSON.stringify(map))
            // Evict superseded dictionaries (old hash/generation, other languages'
            // stale copies) — nothing else ever deletes 'ui-dict:' keys, and each
            // is a full ~100KB dictionary.
            for (let i = localStorage.length - 1; i >= 0; i--) {
              const k = localStorage.key(i)
              if (k && k.startsWith('ui-dict:') && k !== cacheKey) localStorage.removeItem(k)
            }
          } catch { /* ignore */ }
        }
      })
    })
    return () => { cancelled = true }
  }, [lang])

  // Keep <html lang> in sync so screen readers use the right voice (WCAG 3.1.1).
  // ⚠️ ONLY WHEN IT DIFFERS. The server already wrote this value, and Chromium restyles the whole
  // document on any write to it, the same value included: on mount that was one full-page style recalc
  // inside the longest hydration task (~50-165 ms at 4x CPU; WebKit and Firefox skip it themselves).
  useEffect(() => {
    if (document.documentElement.lang !== lang) document.documentElement.lang = lang
  }, [lang])

  /**
   * ⛔ A SWITCH ACROSS SERVER VARIANTS RELOADS THE PAGE, AND A CLIENT-SIDE SWAP IS NOT ENOUGH.
   * Server-rendered text and data are in the old variant, and Next's router cache keeps serving the
   * old variant for every route already visited — measured on Next 16.3.1: after the cookie changed,
   * soft navigation back to a visited page still rendered the previous language; only a reload
   * fetched the new one. Switching between two languages on the SAME variant (English and a
   * machine-translated one) stays instant, as before.
   */
  const setLang = (newLang: Language) => {
    // ⛔ A NEW LANGUAGE BRINGS ITS OWN CURRENCY (currency-context.tsx): an earlier currency pick ends here, before any reload.
    if (newLang !== lang) { try { localStorage.removeItem('eno-currency') } catch { /* storage blocked */ } }
    safeSetItem('lang', newLang)
    const cookieHeld = writeLangCookie(newLang)
    writeChoiceCookie()
    /**
     * ⛔ LANGUAGE FOLDERS (lang-pinned.ts LIVE_FOLDERS): on a folder's page every pick goes to this page's URL in that language
     * — English to the plain path (the cookie above makes it English), Vietnamese to the `/vi` twin, a live folder to its
     * folder, any other language to the plain path (its cookie) — and a live folder's language picked on any page with a
     * folder copy goes to that copy, so the address names the language as a `/vi` twin's does (D2). The query rides along.
     * ⚠️ ONLY WHERE THE HOST HAS THE PILOT (a shop's host has no folders: the proxy sends them to the apex).
     */
    const here = typeof window === 'undefined' ? '' : window.location.pathname
    // This page's address in the language (page-in-language.ts); `here` where it has none, or the host has no such addresses.
    const to = typeof window !== 'undefined' && pilotOnHost(window.location.hostname, process.env.NEXT_PUBLIC_APP_URL) ? pageInLanguage(newLang) : here
    if (typeof window !== 'undefined' && pilotOnHost(window.location.hostname, process.env.NEXT_PUBLIC_APP_URL)) {
      if (folderPage || (to !== here && liveFolderOf(newLang))) {
        if (to !== here) { window.location.assign(to + window.location.search); return }
        setLangState(newLang)
        return
      }
    }
    /**
     * ⛔ ON A PINNED GUIDE EVERY CHOICE IS A FULL DOCUMENT LOAD (V1). The page's variant is fixed by its
     * path, so it need not match the visitor's cookie, and the router cache holds the header's and
     * footer's links in whatever variant the cookie gave when they were prefetched. Any in-place switch
     * therefore left the next soft navigation serving the old language (reviewers found three routes to
     * that in three rounds). One rule closes all of them: a choice of the other variant goes to the
     * guide's translation when it has one; every other choice stores itself and reloads — the proxy pins
     * this page again, the mount adopts the choice if it shares the page's variant (a machine-translated
     * language on an English guide), and the router cache starts empty.
     * ⚠️ WHERE THE COOKIE CANNOT HOLD THE CHOICE, nothing reloads (the next document would not know it);
     * a same-variant choice then switches in place, as it always has for that visitor.
     * ⚠️ THE QUERY STRING GOES ALONG to the pair (a campaign tag, say); the hash does not, because section
     * ids are written in each article's own language and do not match across the pair.
     */
    /**
     * ⛔ PINNED ONLY WHERE THE HOST HAS THE PILOT (gate review, 2026-10-18 — the desktop header's language button made
     * this one tap). On a shop's own host (`<shop>.eno.vn`) the path `/` is the SHOP, yet it is a pilot path, so this
     * branch took it for pinned and `pinnedPair('/')` said `/vi` — which the proxy answers there with a 308 to the
     * apex (proxy.vi-pilot.test.ts): "Tiếng Việt" on a shop's home page sent the reader out of the shop to eno.vn/vi.
     * The proxy pins NOTHING on a shop's host, so there the page is an ordinary one and takes the path below — the
     * choice shows at once, and reloads where the cookie holds (the proxy then serves the shop in Vietnamese); with
     * cookies blocked it stays the in-place swap (a first fix skipped only the twin, which left that reader with a
     * dead tap: no twin, no reload, no swap — codex, the same day). `pilotOnHost` is the click-time host test
     * lang-pinned.ts keeps for exactly this (hereVariant uses it); the mount's `pinnedHere` stays host-blind, as noted
     * there.
     */
    if (typeof window !== 'undefined' && pinnedHere(serverVariant) && pilotOnHost(window.location.hostname, process.env.NEXT_PUBLIC_APP_URL)) {
      const pair = variantOfLanguage(newLang) !== serverVariant ? (to !== here ? to : pinnedPair(here)) : null
      if (pair) { window.location.assign(pair + window.location.search); return }
      if (cookieHeld) { window.location.reload(); return }
      if (variantOfLanguage(newLang) === serverVariant) setLangState(newLang)
      return
    }
    /**
     * ⛔ A VIETNAMESE CHOICE ON A PLAIN PAGE THAT HAS A `/vi` TWIN GOES TO THE TWIN (owner's D2, 2026-11-19 — the
     * phase-1 families in lang-pinned.ts: categories, category×district, help, schools; listings since 2026-12-28). The plain URL negotiates,
     * so a reload would also come back Vietnamese, but at an address that does not say so; the twin's address
     * names the language, and what the reader shares from there stays Vietnamese. The choice is already stored
     * (storage and cookie, above), so the plain links they follow next negotiate to Vietnamese too. The way back —
     * English or a machine-translated language on `/vi…` — is the pinned branch above (`pinnedPair` → the plain
     * path). The query rides along, as to a guide's pair. ⚠️ ONLY WHERE THE HOST HAS THE PILOT (`pilotOnHost`): on a
     * shop's host a `/vi…` 308s to the apex and out of the shop, so there the choice takes the path below.
     */
    if (variantOfLanguage(newLang) === 'vi' && to !== here) {
      window.location.assign(to + window.location.search)
      return
    }
    // State first, so the choice shows immediately; the reload then replaces server-rendered text
    // and the router cache with the new variant.
    setLangState(newLang)
    // ⛔ ONLY RELOAD IF THE CHOICE WILL SURVIVE IT (a reviewer's catch). With cookies blocked the
    // reload would come back in the OLD language and the mount effect would find nothing to restore,
    // silently discarding the choice — worse than the client-side swap this otherwise replaces.
    if (typeof window !== 'undefined' && cookieHeld && variantOfLanguage(newLang) !== serverVariant) {
      window.location.reload()
    }
  }

  // Inline UI-string translation (see interface). English source is the cache
  // key; results are shared with <Tr>/useTr via the same module cache.
  // `ctx` names the SENSE of a short English word whose meanings differ in other languages ("Home" the
  // homepage vs "Home" the furniture category): the glossary is consulted under `${en}@${ctx}` first.
  const tr = (en: string, vi?: string, ctx?: string): string => {
    if (!en) return en
    if (lang === 'en') return en
    if (lang === 'vi') {
      if (vi != null) return vi
      const hv = viDict[en]
      if (hv != null) return hv
      if (!viLoaded) { void loadViOverrides().catch(() => {}); return en } // dict inbound — emitTrChange repaints
    }
    const override = (ctx ? TR_OVERRIDES[`${en}@${ctx}`]?.[lang] : undefined) ?? TR_OVERRIDES[en]?.[lang]
    if (override) return override
    const ck = `${lang} ${en}`
    // A language folder's page (MtDictGate): on the server the string comes from the folder's dictionary and is recorded for
    // the browser; in the browser what the server shipped is drained into trCache before the lookup, so hydration agrees.
    if (typeof window !== 'undefined') drainMtSeed()
    else if (ssrMt && lang === initialLang) {
      const sv = ssrMt(en)
      if (sv != null) return safeTemplate(sv, en)
    }
    const hit = trCache.get(ck)
    // A cached machine translation whose {placeholders} no longer match the English is repaired or
    // replaced by the English (safeTemplate) — a caller's `.replace('{n}', …)` must never print "{н}".
    if (hit != null) return safeTemplate(hit, en)
    // Machine translation is a browser fetch; during SSR there is nothing to fetch from.
    if (typeof window !== 'undefined' && !trInflight.has(ck)) {
      trInflight.add(ck)
      // `true`: flush() calls emitTrChange() when this lands, which repaints subscribers — no other asker gets that.
      translateText(en, lang, true).finally(() => trInflight.delete(ck))
    }
    return en // optimistic source fallback until the translation lands
  }

  /**
   * ⛔ t(key) IS A KEYED tr(), NOT A SEPARATE LOOKUP. It used to read `dicts[lang]`, which is filled
   * ONLY from the batch-warmed UI dictionary — and the harvest stopped seeing the EN dictionary when it
   * moved to static-dicts.ts, so the header's "Free Post" (the one t() caller) rendered in English in
   * all nine machine-translated languages, with no lazy fallback to rescue it. Through tr() it gets the
   * same chain as every other string: English, the authored Vietnamese, then glossary → cache → MT.
   */
  // An unknown key prints as itself, as it always did — never sent to the translator as if it were copy.
  const t = (key: string): string => (EN[key] != null ? tr(EN[key], STATIC.vi?.[key]) : key)

  // t/tr read module-level caches at call time, so [lang, dicts] deps are enough —
  // async translation arrivals repaint via the external store, not new closures.
  // ⚠️ `initialLang` TOO: `setLang` reads `serverVariant`, which a soft navigation into the other variant
  // changes (the adopt effect above), and a memo keyed on `lang` alone could hand out the old one.
  const value = useMemo(() => ({ lang, setLang, t, tr, ssrMt }), [lang, dicts, initialLang, ssrDict])

  return (
    <>
      <JourneyLanguage onEnd={(device) => setLangState(!folderPage && variantOfLanguage(device) === variantOfLanguage(initialLang) ? device : initialLang)} />
      <LanguageContext.Provider value={value}>
        {children}
      </LanguageContext.Provider>
    </>
  )
}

export function useLanguage() {
  // Subscribe to the inline-translation cache so this consumer repaints when a
  // tr() batch resolves (called before the guard to satisfy rules-of-hooks).
  // ⛔ THE SAME READ FOR THE HYDRATION RENDER, NOT `() => 0` (speed audit, 2026-11-03). The Vietnamese dictionary is seeded before hydration, so the version is already 1 and React,
  // seeing it differ from the server snapshot's 0 right after the commit, re-rendered EVERY consumer of this hook synchronously: every card, price and label, inside the
  // longest task of each Vietnamese load, to redraw identical text. The value is never rendered, only a signal to repaint, so there is nothing for it to mismatch.
  useSyncExternalStore(subscribeTr, getTrSnapshot, getTrSnapshot)
  const context = useContext(LanguageContext)
  if (!context) throw new Error('useLanguage must be used within a LanguageProvider')
  return context
}

/**
 * Translate an arbitrary string to the active language. Pass the best source:
 * for fields with a native Vietnamese variant, pass the vi field when lang==='vi'
 * (it will be echoed). English is returned unchanged (it is the source language).
 */
export function useTr(text: string | null | undefined, ctx?: string): string {
  const { lang, ssrMt } = useLanguage()
  // A sense-tagged glossary entry (see tr()) wins over the plain one for this word.
  const ctxOverride = ctx && text ? TR_OVERRIDES[`${text}@${ctx}`] : undefined
  const safe = text ?? ''
  const cacheKey = `${lang} ${safe}`
  const [val, setVal] = useState<string>(() => {
    if (lang === 'en' || !safe) return safe
    if (lang === 'vi' && viDict[safe] != null) return viDict[safe]
    // Curated glossary wins over the MT cache — same precedence as tr(). Without
    // this, <Tr>-rendered category tiles kept serving a stale WRONG cache row
    // (ru "Свойства" for Property) that the glossary couldn't override.
    const override = ctxOverride?.[lang] ?? TR_OVERRIDES[safe]?.[lang]
    if (override) return override
    // A language folder's page, as in tr(): the server's dictionary (recorded for the browser), the browser's drained copy.
    if (typeof window !== 'undefined') drainMtSeed()
    else if (ssrMt) {
      const sv = ssrMt(safe)
      if (sv != null) return safeTemplate(sv, safe)
    }
    return safeTemplate(trCache.get(cacheKey) ?? safe, safe)
  })

  useEffect(() => {
    if (!safe || lang === 'en') { setVal(safe); return }
    let cancelled = false
    let stopWaiting: (() => void) | undefined
    // An answer that is the English itself — a failed request, or a text the provider leaves as it is — waits for the
    // text to land later (a retry, another batch, the UI dictionary) instead of keeping the English for the visit.
    // Only this component re-renders then (mt-client waitForTranslation).
    const ask = () => translateText(safe, lang).then((tr) => {
      if (cancelled) return
      setVal(safeTemplate(tr, safe))
      if (tr === safe) stopWaiting = waitForTranslation(safe, lang, (later) => { if (!cancelled) setVal(safeTemplate(later, safe)) })
    })
    const cleanup = () => { cancelled = true; stopWaiting?.() }
    // Hand-authored Vietnamese wins over machine translation.
    if (lang === 'vi' && !viLoaded) {
      // Dict inbound — wait for it before falling back to machine translation.
      // Settles either way: a dictionary chunk that failed to load falls back to machine translation.
      const settle = () => {
        if (cancelled) return
        const hv = viDict[safe]
        if (hv != null) setVal(hv)
        else void ask()
      }
      loadViOverrides().then(settle, settle)
      return cleanup
    }
    if (lang === 'vi') { const hv = viDict[safe]; if (hv != null) { setVal(hv); return } }
    // Curated glossary before the MT cache (mirrors tr()).
    const override = ctxOverride?.[lang] ?? TR_OVERRIDES[safe]?.[lang]
    if (override) { setVal(override); return }
    const ck = `${lang} ${safe}`
    const hit = trCache.get(ck)
    if (hit != null) { setVal(safeTemplate(hit, safe)); return }
    void ask()
    return cleanup
  }, [safe, lang, ctx])

  return val
}

/** Renders a string translated to the active language (safe to use inside .map()).
 *  When the resolved text is in a DIFFERENT language than the page (e.g. an
 *  untranslated Vietnamese title on an English page), it's wrapped in
 *  `<span lang>` so assistive tech voices it correctly (WCAG 3.1.2). Detection only
 *  fires on unambiguous scripts / VI-exclusive letters, so chrome in the page
 *  language is never wrapped. */
export function Tr({ text, ctx }: { text?: string | null; ctx?: string }) {
  const { lang } = useLanguage()
  const out = useTr(text, ctx)
  const cl = detectContentLang(out)
  return cl && cl !== lang ? <span lang={cl}>{out}</span> : <>{out}</>
}

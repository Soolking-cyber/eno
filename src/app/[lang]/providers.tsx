import { Suspense } from "react";
import { AuthErrorToast } from "@/components/marketplace/auth-error-toast";
import { SiwaTestFlag } from "@/components/marketplace/siwa-test-flag";
import { appleSignInTokens } from "@/lib/apple-signin";
import { ThemeProvider } from "@/context/theme-context";
import { LanguageProvider } from "@/context/language-context";
import type { Language } from "@/lib/i18n/langs";
import { CurrencyProvider } from "@/context/currency-context";
import { AuthProvider } from "@/context/auth-context";
import { ChatProvider } from "@/context/chat-context";
import { NotificationsProvider } from "@/context/notifications-context";
import { FavoritesProvider } from "@/context/favorites-context";
import { QueryProvider } from "@/components/marketplace/query-provider";
import { MobileNav } from "@/components/marketplace/mobile-nav";
import { FrozenUntilNear } from "@/components/ui/frozen-until-near";
import { NavProgress } from "@/components/ui/nav-progress";
import { BottomNavSpacer } from "@/components/marketplace/bottom-nav-spacer";
import { KeyboardViewportSync } from "@/components/marketplace/keyboard-viewport-sync";
import { BackToTop } from "@/components/marketplace/back-to-top";
import { SkipLink } from "@/components/marketplace/skip-link";
import { Toaster as SonnerToaster } from "@/components/ui/sonner";
import { SaveSignupSheet } from "@/components/marketplace/save-signup-sheet";
import { CookieConsent } from "@/components/marketplace/cookie-consent";
import { SignupPrompt } from "@/components/marketplace/signup-prompt";
import { AiConsentHost } from "@/components/marketplace/ai-consent-host";
import { AppleDeletionNoticeHost } from "@/components/marketplace/apple-deletion-notice";
import { AppSplash } from "@/components/marketplace/app-splash";
import { InstallHint } from "@/components/marketplace/install-hint";
import { ImageShield } from "@/components/marketplace/image-shield";
import { PrelaunchNotice } from "@/components/marketplace/prelaunch-notice";
import { AccountPanelShell } from "@/components/marketplace/account-panel";
import { NativeBootstrap } from "@/components/native/native-bootstrap";
import { IosShellBridge } from "@/components/native/ios-shell-bridge";
import { AppSheetHost } from "@/components/native/app-sheet-host";
import { NativePush } from "@/components/native/native-push";
import { NativeBadge } from "@/components/native/native-badge";
import { PwaBadge } from "@/components/native/pwa-badge";
import { CallHost } from "@/components/calls/call-host";
import { ConciergeHost } from "@/components/concierge/concierge-host";
import { MascotHelper } from "@/components/concierge/mascot-helper";
import { OutsideConciergeFrame } from "@/components/concierge/outside-frame";

/** globals.css `@custom-variant pc` — the width and pointer at which <MobileNav> is `pc:hidden`. */
const PC_MEDIA = "(min-width: 64rem) and (pointer: fine)";

// The app's provider pyramid + persistent chrome, extracted VERBATIM from
// src/app/[lang]/layout.tsx (audit §E) so the layout keeps only document concerns
// (fonts, metadata, viewport, head). Server component composing client
// providers — module boundary has no RSC effect. Nesting ORDER is load-bearing
// (each inline comment explains its own constraint); don't reorder casually.
export function Providers({
  children,
  lang,
  fxSeed = null,
}: {
  children: React.ReactNode
  lang: Language
  /** Dollars per đồng for the first paint (lib/fx-seed.ts). */
  fxSeed?: Record<string, number> | null
}) {
  return (
    <>
      <PrelaunchNotice />
      <ThemeProvider>
        <LanguageProvider initialLang={lang}>
          {/* Native-shell (Capacitor) bootstrap — a no-op on web; on iOS/Android it hides the
              splash, theme-matches the status bar, bridges the native keyboard, handles back,
              and (needs LanguageProvider) localizes the long-press action sheet. Still inside
              ThemeProvider, so status-bar theming is unchanged. */}
          <NativeBootstrap />
          <IosShellBridge />
          <SkipLink />
          {/* THE AMENDMENT STRIP (tos-change-notice.tsx) IS NOT MOUNTED: every amendment is immediate — the Terms'
              version 3 (2026-10-07) and, since the owner's "apply from now no need for warning" (2026-10-15),
              /prohibited's own — so there is no window to announce. legal-amendment.test.ts holds the mount to
              "some record has a window"; a windowed amendment mounts it here again, after SkipLink (the skip link
              stays the first tab stop) and inside LanguageProvider (it renders the visitor's language). */}
          <CurrencyProvider seed={fxSeed}>
          <AuthProvider>
            {/* Native push registration — no-op on web + until the plugin is wired (dormant). */}
            <OutsideConciergeFrame><NativePush /></OutsideConciergeFrame>
            <NotificationsProvider>
              <ChatProvider>
                {/* App-icon badge. Must sit INSIDE both providers — it reads the notification
                    and chat unread counts — and inside AuthProvider so sign-out clears it.
                    Two mutually-exclusive halves: NativeBadge (Capacitor build, no-op on web) and
                    PwaBadge (installed Safari/desktop PWA via the Web Badging API, no-op in the
                    native shell and in a plain browser tab). */}
                <OutsideConciergeFrame>
                  <NativeBadge />
                  <PwaBadge />
                </OutsideConciergeFrame>
                {/* In-app calls: a tiny host that loads the call runtime (ring listener, engine, call screen) only for
                    people calls are on for — inside AuthProvider (it needs the user) and ChatProvider (order only). */}
                <OutsideConciergeFrame><CallHost /></OutsideConciergeFrame>
                <FavoritesProvider>
                  <QueryProvider>
                    {/* ⛔ BEFORE THE PAGE IN THE DOCUMENT (speed audit, 2026-11-03): it is `fixed`, so the order moves nothing, and it paints with the header. After
                        {children} it waited for the whole page's HTML: the bar appeared ~6 s after first paint on a slow phone. */}
                    {/* ⚡ NEVER HYDRATED ON A DESKTOP (desktop speed, 2026-11-30): the bar is `pc:hidden`, so the wrapper is too — a
                        hidden region never nears the screen, and its 35 components (auth, chat, favourites, scroll and keyboard
                        listeners) stopped running at every desktop load. A touch tablet and a phone hydrate it as before; a window
                        narrowed below `pc` shows the wrapper and wakes it (ui/frozen-until-near.tsx). */}
                    <FrozenUntilNear className="pc:hidden" frozenWhen={PC_MEDIA}><MobileNav /></FrozenUntilNear>
                    <AccountPanelShell>
                    {children}
                    {/* Inside the shell so it can READ the panel state (it portals to
                        <body>, so nesting costs it no positioning): the floating
                        controls are fixed, which means the shell's lg:mr-[440px] can't
                        move them — they'd sit on top of the open dashboard rail. They
                        shift themselves instead. */}
                    <BackToTop />
                    </AccountPanelShell>
                    {/* GLOBAL status-bar backdrop. The app is EDGE-TO-EDGE in the native
                        WebView (capacitor.config ios.contentInset:'never') and in the
                        installed PWA, so the web side owns the top safe area. #app-header
                        pads itself by env(safe-area-inset-top) — but it AUTO-HIDES on
                        scroll-down, and that is exactly when scrolling content would show
                        through the Dynamic Island strip. Only /dashboard used to cover it
                        (its own copy, dashboard/layout.tsx); this covers EVERY route.
                        Deliberately AFTER {children} in the DOM so it paints over the
                        page's own z-30 sticky bars, and styled at z-30 in globals.css so it
                        stays under the header (z-40) and every overlay (z-50+). Height is
                        env(safe-area-inset-top) → 0 on desktop/browser web, i.e. a no-op
                        there. Presentational only: aria-hidden + pointer-events:none. */}
                    <div aria-hidden id="status-bar-backdrop" />
                    {/* Reserve room for the fixed mobile bottom-nav. A WHITE
                        spacer (not body padding) so when the nav auto-hides at
                        the page bottom it blends with the footer instead of
                        exposing a grey band. Collapses when the keyboard is up
                        (the nav hides then) so it doesn't leave a gap under the
                        chat composer. */}
                    <BottomNavSpacer />
                    <KeyboardViewportSync />
                    {/* The app's page sheet: a new-window link to an eno page opens over the screen, never in a browser (src/lib/app-sheet.ts). */}
                    <AppSheetHost />
                    {/* The voice concierge's floating window (2026-10-27): tiny until the ✨ opens it; the window itself is a frame. */}
                    <OutsideConciergeFrame><ConciergeHost /></OutsideConciergeFrame>
                    {/* The mascot (2026-12-31): walks in 3-5 s after the page opens and stays until its ✕. A timer until then. */}
                    <OutsideConciergeFrame><MascotHelper /></OutsideConciergeFrame>
                    {/* The app-wide navigation progress bar (FAST-2): a thin top line for a client navigation
                        still pending after 400ms — fast ones show nothing. Here because this layout never
                        unmounts, so one instance sees every navigation. Needs no provider; renders null when
                        idle (and on the server). See ui/nav-progress.tsx. */}
                    <NavProgress />
                    {/* ⛔ THE LAZY-LOADED <AmbientChrome> BOUNDARY THAT USED TO WRAP THESE IS GONE.
                        Owner, 2026-08-13: "lazyload whats not important" — and this WAS the honest
                        attempt at it: the cookie banner, the install hint, the save-signup sheet,
                        the image shield and sonner's <Toaster> all render nothing at first paint,
                        so deferring them behind next/dynamic looked free. It was not, and it cost
                        two separate regressions before it was measured properly:
                          1. Waking the group on the first pointerdown meant a visitor's first click
                             anywhere summoned the cookie-consent dialog on the spot.
                          2. Worse, and the reason the whole idea is reverted: while the deferred
                             chunk was still landing, QueryProvider's window online/offline listeners
                             stopped responding. e2e/guest/offline.spec.ts caught it — a dismissed
                             offline banner never returned on the next drop. Isolated by measurement:
                             with no settle the re-arm failed 3/3, with a 4s settle it passed 3/3,
                             on a route (/about) that this work never touched. An ancestor provider
                             losing its event listeners because a DESCENDANT suspends is not a
                             trade worth ~380 lines of deferred component.
                        ⚠️ Anything mounted here is global chrome that other code talks to through
                        window events and context. Do not wrap this group in a Suspense/lazy boundary
                        again without re-running e2e/guest/offline.spec.ts against the BUILT app —
                        it is the only gate that saw either failure, and both were invisible to tsc,
                        lint and the unit suite. The load-speed wins that survived (two font weights,
                        the carousel's load gate, the off-screen banner art) are all elsewhere. */}
                    {/* The launch reveal. FIRST in this group so its overlay is early in the DOM, and
                        server-rendered so it covers the first paint rather than arriving after
                        hydration — in the native shell that is what Capacitor's own splash hands over
                        to. It removes itself once the page is actually ready; see app-splash.tsx.
                        ⛔ NATIVE APP ONLY (owner, 2026-09-25): it is still in every page's server HTML
                        (ISR cannot tell the app from a browser), but the web never paints it
                        (`html:not(.native) #app-splash` in globals.css) and it unmounts there at
                        hydration without arming its clock. */}
                    <AppSplash />
                    <OutsideConciergeFrame><SaveSignupSheet /></OutsideConciergeFrame>
                    <ImageShield />
                    <OutsideConciergeFrame><CookieConsent /></OutsideConciergeFrame>
                    {/* The "Join eno" prompt (owner, 2026-10-01: ask after a minute of browsing; dismissible,
                        and it returns). Renders nothing — it counts visible time across client navigations,
                        which is why it lives here under the layout that never unmounts, and opens THE
                        sign-in popup (AuthProvider above) in its join presentation. Both editions. */}
                    <OutsideConciergeFrame><SignupPrompt /></OutsideConciergeFrame>
                    {/* App Store gate `app-ai-notice`: the one-time "Use Google AI for …?" question, asked in the apps before
                        a feature first sends what someone typed or a photo to Google (src/lib/ai-consent.ts). Inside Auth +
                        Language for the account and the words. Gate off ⇒ renders null and registers nothing. */}
                    <OutsideConciergeFrame><AiConsentHost /></OutsideConciergeFrame>
                    {/* Sign in with Apple: the notice a deletion hands to the page it lands on (apple-deletion-notice.tsx). */}
                    <OutsideConciergeFrame><AppleDeletionNoticeHost /></OutsideConciergeFrame>
                    {/* ⛔ THE FIRST-RUN TOUR IS GONE (owner, 2026-09-16: "remove onboarding autoplay
                        where it shows top seach bar and taps the category brand too jittery"). It typed
                        into the header search itself and then pointed at the category/brand chips for the
                        visitor to tap; the movement read as jitter on the first screen anyone sees.
                        Deleted rather than disabled: intro-tour.tsx, src/lib/intro-tour.ts, their tests,
                        the `eno:start-tour` dispatch in cookie-consent.tsx and the `eno:search-preview`
                        listener in header.tsx all went with it. Recover from git if it is ever wanted
                        back — it is 1,340 lines and a behaviour, not a flag. */}
                    <InstallHint />
                    {/* ⚠️ MOUNTED GLOBALLY BECAUSE THE FAILURE LANDS ON THE HOME PAGE, NOT ON
                        /signin. /auth/callback redirects a failed sign-in to `/?auth_error=…`, so
                        the only component that could report it is one that renders on every route.
                        It renders null and reads one search param. ⚠️ It needs useSearchParams, so
                        it must sit under a Suspense boundary or it opts every route into dynamic
                        rendering — the boundary is inside the component's own file's consumer here,
                        see below. */}
                    <Suspense fallback={null}><AuthErrorToast /></Suspense>
                    {/* Sign in with Apple's tester switch (`?siwa_test=1|0` on any page — see siwa-test-flag.tsx).
                        Mounted ONLY while `web-test` is in NEXT_PUBLIC_APPLE_SIGNIN (inlined at build), so the dark
                        deploy's markup is unchanged. Same Suspense reason as the toast above. */}
                    {appleSignInTokens().has('web-test') && <Suspense fallback={null}><SiwaTestFlag /></Suspense>}
                  </QueryProvider>
                </FavoritesProvider>
              </ChatProvider>
            </NotificationsProvider>
          </AuthProvider>
          </CurrencyProvider>
          {/* Inside ThemeProvider so toasts follow the in-app theme toggle.
              ⚠️ IT WAS DEFERRED FOR ~66 KB AND PUT BACK, on measurement rather than principle: sonner
              drops any toast published before this subscribes, and `load` on this app under 4x CPU +
              slow 4G lands at 6.8–8.5s — seconds after the page is interactive. See ambient-chrome.tsx.
              ⛔ AND INSIDE LanguageProvider (2026-10-05): the toaster names its live region in the reader's
              language (ui/sonner.tsx calls useLanguage), which throws outside the provider. */}
          {/* data-clarity-mask: Microsoft Clarity hides toasts — they can quote messages and offers (src/lib/clarity.ts).
              `contents`: the wrapper adds no box; sonner renders in place (no portal), so the mask covers it. */}
          <div data-clarity-mask="true" className="contents">
            <SonnerToaster position="top-center" closeButton />
          </div>
        </LanguageProvider>
      </ThemeProvider>
    </>
  );
}

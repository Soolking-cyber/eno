'use client'

import { startTransition, useEffect, useState } from 'react'
import { usePathname, useRouter } from 'next/navigation'
import Link, { useLinkStatus } from 'next/link'
import dynamic from 'next/dynamic'
import { useFavorites } from '@/context/favorites-context'
import { useLanguage } from '@/context/language-context'
import { preloadSignIn, useAuth } from '@/context/auth-context'
import { useChat } from '@/context/chat-context'
import { useVirtualKeyboard } from '@/hooks/use-virtual-keyboard'
import { useHideOnScroll } from '@/hooks/use-hide-on-scroll'
import { setTabBarGone } from '@/lib/tab-bar-gone'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { isPostFlowPath } from '@/lib/post-flow-path'
import { useVisitorEngaged } from '@/lib/visitor-engaged'
import { hapticTap } from '@/lib/haptics'
import { BarePlus, Compass, Heart, User, MessageSquare } from '@/components/ui/icons'
import { STROKE_NAV } from '@/lib/icon-tokens'
// ⚠️ FROM category-glyph, NOT category-icons — importing the renderer from the registry file
// drags its 99-icon map into this route's chunk (see category-glyph.tsx's header).
import { CategoryGlyphArt } from './category-glyph'
import { scrollBehavior } from '@/lib/reduced-motion'
import { localizedHref, stripViPrefix } from '@/lib/lang-pinned'
import { isBrowseSurface } from '@/lib/browse-surface'
import { useSiteHref } from '@/components/marketplace/site-href'

/** The signed-in tools outside /dashboard that the Account tab owns (it lights there; see `accountToolHere`). */
const ACCOUNT_TOOL_PATHS = ['/account', '/account-deletion', '/disputes', '/teachers/edit', '/teachers/check-in', '/teachers/cover', '/teachers/cover-zalo', '/teachers/job-messages']

/**
 * The guest Account sheet (O-09) — loaded on demand: only a signed-out visitor who touches the Account
 * tab ever needs it, and the tab bar is on every page. The chunk starts on the finger's DOWN
 * (`onGuestIntent`), the same ~100ms head start preloadSignIn gives the sign-in card.
 */
const GuestAccountSheet = dynamic(() => import('./guest-account-sheet').then((m) => m.GuestAccountSheet), { ssr: false })
const preloadGuestSheet = () => { void import('./guest-account-sheet') }

/**
 * ⛔ SOLAR v2 GLYPHS AGAIN, NOT THE 3D ART — owner, 2026-09-14: "on mobile bottom navbar icons move back to solar v2
 * version". The five `NavArt` rasters (793d05d2, 2026-08-28) are gone from this bar; the glyphs are the ones it drew
 * before them (Outline at rest, Bold + brand when the link is `aria-current`, via the sprite's .i-rest/.i-on layers).
 * `nav-art.tsx` and `/icons/nav/*` stay: the iOS app's tab bar still paints that artwork (ae94af3b).
 * ⚠️ WHAT THE 3D ERA DECIDED AND THIS KEEPS: colour means "you are here" and nothing else (owner, 2026-08-28, 05eb62fe).
 * The pre-art glyphs filled the Heart when anything was saved and the bubble on unread; those fills are NOT restored —
 * the count badges carry that signal.
 * One uniform stroke across the bar (STROKE_NAV, docs/icon-language.md §2, shared with the header) keeps all five
 * tabs at one visual weight.
 *
 * ⛔ A DOCKED BAR (owner-approved 2026-11-14, cook r05: "after this cook round build all best options and
 * deploy"). This REVERSES the floating pill (owner, 2026-09-26: "minimal and sleek pill shaped"), its tinted "you are
 * here" capsule and the Post coin's orange plate. What the redesign's System section asks, and what it keeps:
 *   · DOCKED: full width at bottom 0, 56px + the home-indicator band (`--tabbar-inset`, globals.css), which it PADS by
 *     instead of floating over it. White, a top hairline, the soft `shadow-bar` lift the sticky action bars share, no
 *     blur, no radius. On a touch tablet the five tabs sit centred in a `max-w-md` row inside the full-width bar.
 *   · "YOU ARE HERE" IS THE ACCENT BOLD CUT: idle glyphs and labels are muted, the current tab's glyph turns accent and goes
 *     Bold (the sprite's .i-on layer on `aria-current`) and its label turns accent at 600. No capsule.
 *   · ⛔ LABELS UNDER THE GLYPHS, ON ALL FIVE TABS (owner, 2026-11-16, hub Q12: "yes if they are related to visual change";
 *     cook r11 home-lab +0.13 to +0.24 — the still shows "Post" labelled too). It REVERSES 2026-09-26's "no visible labels".
 *     Each tab prints the words of its own `aria-label` (no new copy) at 11px, 500, under its glyph, the five labels on one
 *     baseline (the label slot's note, below); the label is aria-hidden, so the name is said once.
 *   · ⛔ POST IS A 32px GREY DISC WITH AN INK + (owner, 2026-11-16, hub Q14; cook r12 H6 — YouTube's centre slot), its label
 *     under it like every tab's. It reverses build 8's outline add-circle (owner-approved 2026-11-15), itself after r05's bold
 *     add-circle and 09-18's orange plate. The mock's disc was 40px with no label; 32 is what lets disc + label stand in the
 *     bar's 56px with the label on the others' baseline (the Post tab's note, below).
 *   · KEPT: it auto-hides on scroll like a native app (owner 2026-07-16) and steps aside for the keyboard.
 *   · ⚠️ THE FOOTPRINT STILL FITS: 56px + inset sits inside the 4.5rem (72px) + inset that <BottomNavSpacer/>, the
 *     `html.native` spacer rule, the sticky action bars, the install hint, the offline banner and the back-to-top /
 *     rental-check cluster all reserve, so none of those ~43 consumers had to learn a new number.
 */
const STROKE = STROKE_NAV

// Spring release (bouncy settle) instead of a linear snap; touch-action kills the tap delay. The press is the
// redesign's glyph .92 (owner-approved 2026-11-14). ⚠️ The focus ring's INSET lives in globals.css
// (`.mobile-nav :is(a,button):focus-visible`, offset -4px): the global focus rule is unlayered, and on the guest
// <Button> tabs its `[tabindex]` branch is (0,6,0), so no utility here can pull the ring inside the bar.
// ⚠️ `relative` + the `after:` strip: THE TAP AREA RUNS DOWN TO THE SCREEN EDGE. The bar pads by the home-indicator band
// (`--tabbar-inset`), and each tab's invisible strip fills that band, so a thumb landing under Explore opens Explore,
// never the listing scrolling past. `pointer-events: none` on the retracted <nav> is inherited, so the strips go dead with it.
// ⚠️ `min-w-0`: a flex item's automatic minimum is its min-content, i.e. its whole one-line label, so without it a long
// machine-translated label widened its tab past a fifth of the bar (at 320px) instead of ending in the label's ellipsis.
const TAB = 'relative flex min-w-0 flex-1 cursor-pointer after:absolute after:inset-x-0 after:top-full after:h-(--tabbar-inset) transition-transform duration-[240ms] [transition-timing-function:var(--ease-spring-snappy)] active:scale-[0.92] active:duration-[60ms] [touch-action:manipulation]'

// PREFETCH (2026-07-21): every tab used to carry `prefetch={false}`, so the five most-travelled
// destinations in the app were the only ones that paid a full cold round-trip on tap — the
// opposite of what a bottom bar is for. They now use Next's DEFAULT (auto) prefetch, deliberately
// NOT `prefetch={true}`:
//   · auto warms the route's static shell / loading boundary, so the tap paints instantly, while
//     dynamic data is still fetched fresh on navigation (staleTimes.dynamic = 0) — for /, /c/* and the
//     legal pages that fetch can be the edge's copy, never older than 5 minutes, the same as a hard load
//     (speed plan item 10c, infra/cloudflare/eno-html-edge-cache.js). On a marketplace
//     that difference is a correctness one — `prefetch={true}` would park the payload under
//     staleTimes.static (5 min), and a 5-minute-old inbox or price is a bug, not a cache hit.
//   · the bar is on every mobile page and always in the viewport, so `true` would also fire five
//     full RSC renders per page view at the server.
// Back/forward navigation is instant regardless (Next restores those from the Router Cache).
//
// REFINEMENT (2026-07-25): a tab carries `prefetch={false}` only when the current route IS that
// tab's href. That does not walk back the above — every other tab still gets auto prefetch, which
// is the whole point of the bar. It drops the one prefetch that cannot pay off: warming the shell
// of the page already on screen, once per mobile page view, from a bar that is always in viewport.
// ⚠️ Keyed on an EXACT href match (`onHref`), NOT on `active`. Two tabs are active by PREFIX while
// pointing somewhere else — Messages is active across /messages/* but hrefs /messages, and Account
// is active across /dashboard/* but hrefs /dashboard/account. For those, "active" taps are real
// navigations to a different route, so using `active` here would have killed a prefetch that DOES
// pay off. (codex caught exactly that; Gemini's pass confirmed the diff and missed it.)
//
// ⚠️ SAVED WARMS ON INTENT, NOT ON SIGHT, AND POST ONLY WHEN THE CONNECTION CAN SPARE IT (speed audit 2026-11-01). The bar is
// on every mobile page, so auto prefetch has every visitor to every page paying for both: 6 RSC renders at the origin, then 10
// chunks, 127 KB on the wire. /post is 4 of those renders and 112 KB of those bytes; /saved costs far less and gains far less.
// ⛔ POST KEEPS IT ANYWAY, MEASURED on a mid-phone profile (finger down to URL change): with no prefetch at all Post's first tap
// went from ~345 ms to ~1,100 ms, Saved's only from ~370 ms to ~410-460 ms. Link prefetches can only start after hydration, so
// neither delays tap-ready. Only a visitor who asked to save data, or on a 2G/3G connection, stops paying (`connectionIsLean`);
// the finger's DOWN or the keyboard's focus still warms it for them (`useWarmOnIntent`), the way the sign-in dialog does.
// ⛔ AND POST'S WAITS FOR THE VISITOR TO DO SOMETHING (PageSpeed, 2026-11-04: src/lib/visitor-engaged.ts): 4 origin renders, 22 KB of
// payload and 98 KB of chunks on every page, the top of its "unused JavaScript", went to whoever looked and left too. The trade: a
// visitor who taps this tab before scrolling, or just after, gets the unwarmed tap above, warmed only by that finger.
// Explore, Messages and Account keep auto: they get walked between.

// ⛔ THE LABEL SLOT IS BACK (owner, 2026-11-16, hub Q12 — the note at the top; it reverses 2026-09-26's removal). Each tab is
// its glyph over its label, the pair BOTTOM-anchored (`justify-end pb-1`), so the five labels share one baseline whatever
// stands over them: the 24px glyphs, and the Post tab's 32px disc rising 8px above them — 32 + 16 = 48 of the tab's 55px (the
// bar's 56 less its top hairline), 3px clear of the hairline and 4 over the home-indicator band.
// ⚠️ THE LABEL'S LINE BOX IS 16px FOR 11px TYPE (`leading-4`), AND THAT IS NOT AIR: `truncate` is `overflow: hidden`, which
// clips at the line box, and Open Runde's stacked capitals (Ẫ Ổ Ữ) ink 11.3px above the baseline in a 14px content area —
// measured in Chromium at 11px: a 12px line clipped them by 1.3px and every descender (Explore, Đăng tin) by 0.4; 15 is the
// first that clips nothing, 16 the step on the scale. No gap between glyph and label: the box's 1px half-leading puts the
// text exactly where r11's 2px gap over a 12px line did.
// ⚠️ THE ACCESSIBLE NAME STAYS THE TAB'S `aria-label`, and the label is aria-hidden: the visible words ARE that name
// (WCAG 2.5.3, label in name), so a voice user says what they see and a screen reader hears it once.
// ⚠️ The glyph's wrapper stays `relative`: it is the anchor the count badges hang off.
function TabGlyph({ icon }: { icon: React.ReactNode }) {
  return <span className="relative flex items-center justify-center">{icon}</span>
}

const STACK = 'relative flex h-full w-full flex-col items-center justify-end pb-1 transition-colors'

type TabIcon = React.ReactNode | ((on: boolean) => React.ReactNode)

/** What a tab PAINTS: the glyph over its label, bottom-anchored (STACK); muted at rest, accent + wash when `on`.
 *  Presentational only, so the navigating tab (TabBody) and the sign-in-gated button share it. */
function TabFace({ on, icon, label, stack = STACK }: { on: boolean; icon: TabIcon; /** The tab's own aria-label words, shown under the glyph. */ label?: string; stack?: string }) {
  // Location-active = soft duotone (icon-language §5): the ink turns accent AND the glyph fills
  // its whole body with brand-100 — the same rule the category tiles and the dashboard rail
  // follow, so one selection language runs across every nav surface. The
  // `:not([class*=fill-])` guard skips any icon already carrying an explicit fill-* class, so a
  // user-state fill always wins over mere location. The Bold cut itself comes from the link's `aria-current`
  // (globals.css .i-rest/.i-on), recoloured accent there by the (0,4,0) rule.
  // ⛔ NO CAPSULE (owner-approved 2026-11-14; the tinted `bar-in` capsule of 2026-09-26 is retired with the pill).
  // `useLinkStatus`'s `pending` still lights the tab on the TAP, before the destination has loaded.
  return (
    <span className={cn(stack, on ? cn('text-accent-foreground', '[&_svg:not([class*=fill-])]:fill-brand-100', 'wash-in') : 'text-muted-foreground')}>
      <TabGlyph icon={typeof icon === 'function' ? icon(on) : icon} />
      {/* `truncate`: a machine-translated label longer than the tab's fifth of the bar ends in an ellipsis, never a second line
          (TAB's `min-w-0` is what holds the tab to that fifth). `leading-4`: the line box the stacked marks need (the slot's note). */}
      {label && <span aria-hidden data-tab-label="" className={cn('max-w-full truncate px-0.5 text-2xs leading-4', on ? 'font-semibold' : 'font-medium')}>{label}</span>}
    </span>
  )
}

/** Content of a navigating tab. Lives INSIDE <Link> so useLinkStatus lights it the instant it's
 *  tapped — feedback before the destination loads. */
function TabBody({ active, ...face }: { active: boolean; icon: TabIcon; label?: string; stack?: string }) {
  const { pending } = useLinkStatus()
  return <TabFace on={active || pending} {...face} />
}

/** The visitor asked to save data, or the connection is 2G/3G: nothing speculative. Chromium's Network Information API; Safari
 *  and iOS WebViews report neither, and read as not lean. */
function connectionIsLean(): boolean {
  if (typeof navigator === 'undefined') return false
  const c = (navigator as Navigator & { connection?: { saveData?: boolean; effectiveType?: string } }).connection
  return c?.saveData === true || /^(slow-2g|2g|3g)$/.test(c?.effectiveType ?? '')
}

/** Warm a route the moment someone reaches for it: the finger's DOWN, ~100 ms before the click, or the keyboard's focus.
 *  `here`: the page already on screen has nothing to warm. router.prefetch dedupes a second reach by itself. */
function useWarmOnIntent(href: string, here: boolean) {
  const router = useRouter()
  const warm = () => { if (!here) router.prefetch(href) }
  return { onPointerDown: warm, onFocus: warm }
}

/** A tab that needs sign-in (Messages / Account — Post left this list 2026-09-25, see the Post tab
 *  below: the wizard is draft-first, so a guest belongs IN it). When auth has resolved to
 *  logged-out, tapping opens the standardized sign-in modal instead of navigating
 *  to a page that would gate inconsistently — so every gated action on mobile
 *  meets the SAME card. While auth is still resolving (or signed in) it's a normal
 *  Link, so a logged-in user is never wrongly shown the modal. */
function GatedTab({ href, active, onHref, icon, label, gate, onClick, prefetch, stack, signInNote, onGuest, onGuestIntent }: { href: string; active: boolean; onHref?: boolean; icon: TabIcon; label: string; gate: boolean; onClick: (e: React.MouseEvent<HTMLAnchorElement>) => void; prefetch?: false; stack?: string; /** The sign-in card's context line — what this tab is FOR (SignInContext.note). */ signInNote?: string;
  /** What a GUEST's tap does instead of opening the sign-in card — the Account tab's sheet (O-09). Used
   *  for the resolved-guest tap AND for a boot-window tap replayed once auth says "guest". */
  onGuest?: () => void
  /** The finger's DOWN on the guest tab — warm whatever `onGuest` will open. */
  onGuestIntent?: () => void }) {
  const { openSignIn, user, loading } = useAuth()
  const router = useRouter()
  // The tab's link names eno.vn on a shop's or the teacher host (site-href.tsx); `href` itself stays the app path.
  const siteHref = useSiteHref()
  // ⚠️ THE BOOT WINDOW WAS A DOUBLE REDIRECT TO A SECOND LOGIN PAGE (owner, 2026-08-03: "mobile
  // login issue with 2 redirects … user can log/signup in directly from popup").
  // `gate` is `!loading && !user`, so while auth is still resolving this tab is a plain <Link>. A
  // guest who taps in that window — which is most first taps, the bar paints long before Supabase
  // answers — navigated, and the destination's own guard bounced them onward:
  //     /  →  /dashboard/account  →  /signin?next=/dashboard/account      (measured on :3100)
  // They landed on the full sign-in PAGE, never seeing the popup, having burned two navigations.
  // Simply gating on `loading` too would show a LOGGED-IN user the sign-in modal during boot, which
  // is the failure the original Link was there to avoid — so instead the tap is DEFERRED: swallow it,
  // remember it, and once auth resolves either navigate (member) or open the popup in place (guest).
  // Nobody leaves the page to find out whether they are signed in.
  // ⚠️ A DEFERRED TAP EXPIRES, AND IT IS BOUND TO WHERE IT WAS MADE. codex, agy and qwen all three
  // independently flagged the naive boolean, which is about as strong a signal as this stack gives.
  // The failure: tap Account during boot, immediately tap Explore and navigate away — the bottom nav
  // never unmounts, so when auth resolves the stale intent fires and YANKS the user back to Account
  // from wherever they went. A tap is a statement about a moment, so it has to carry that moment:
  // replay only if they are still on the page where they tapped, and only if it is still recent.
  // Without the age check a tap could also sit indefinitely if auth never resolves, then fire on a
  // much later reconnect.
  const [deferred, setDeferred] = useState<{ at: number; path: string } | null>(null)
  const pathname = usePathname()
  useEffect(() => {
    if (!deferred || loading) return
    setDeferred(null)
    if (deferred.path !== pathname) return          // they moved on — the intent is stale
    if (Date.now() - deferred.at > 10_000) return   // too old to still be what they meant
    if (user) router.push(href)
    else if (onGuest) onGuest()
    else openSignIn(signInNote ? { note: signInNote } : undefined)
  }, [deferred, loading, user, href, router, openSignIn, pathname, signInNote, onGuest])
  if (gate) {
    return (
      // onPointerDown={preloadSignIn}: the dialog's chunk starts downloading on the finger's
      // DOWN, ~100ms before the click that opens it — see preloadSignIn in auth-context.tsx.
      // `focus-visible:ring-0`: ui/button's base adds a 3px `ring-ring/50` halo on top of the global
      // outline, so these two tabs showed a different focus style from the three links beside them.
      // ⚠️ IT STILL SHOWS LOCATION. A guest can stand on /messages (the page renders its own sign-in
      // prompt), and an idle tab there left nothing saying where they were (the bar was icon-only
      // then). The accent ink + `aria-current` come back; the tap still opens the card.
      <Button type="button" variant="bare" size="none" onPointerDown={() => { preloadSignIn(); onGuestIntent?.() }} onClick={() => (onGuest ? onGuest() : openSignIn(signInNote ? { note: signInNote } : undefined))} aria-haspopup={onGuest ? 'dialog' : undefined} aria-label={label} aria-current={active ? 'page' : undefined} className={cn(TAB, 'focus-visible:ring-0')}>
        <TabFace on={active} icon={icon} label={label} stack={stack} />
      </Button>
    )
  }
  // The <Link> performs the ACTUAL navigation (see the note on the bar below); onClick only
  // handles the taps that are NOT a navigation, and preventDefault()s those.
  return (
    <Link
      href={siteHref(href)}
      // nofollow (Seobility crawl 4, 2026-11-25): Messages and Account are signed-in pages; on a shop or teacher host the
      // bar's links are the apex's and redirect there before the client knows its origin. Crawlers skip them.
      rel="nofollow"
      // ⚠️ `loading` GATES THE PREFETCH, not just the tap. While auth is unresolved the tap handler
      // below already swallows the tap and replays it — so during that exact window the tab is not
      // a navigation at all, yet Next was still prefetching /post, /messages and /dashboard/account.
      // Three RSC payloads fetched on the slowest part of a cold mobile load, for destinations the
      // user cannot reach yet and which may resolve to a different route once auth lands. The
      // prefetch resumes by itself the moment `loading` flips.
      prefetch={onHref || loading ? false : prefetch}
      aria-label={label}
      aria-current={active ? 'page' : undefined}
      className={TAB}
      onClick={(e) => {
        // Auth unresolved: swallow this tap and replay it once we know who they are (see above).
        if (loading) { e.preventDefault(); hapticTap(); setDeferred({ at: Date.now(), path: pathname ?? "" }); return }
        onClick(e)
      }}
    >
      <TabBody active={active} icon={icon} label={label} stack={stack} />
    </Link>
  )
}

/** Mobile-only bottom tab bar (Airbnb pattern). Rendered UNCONDITIONALLY from
 *  app/providers.tsx — including on listing detail pages. (It used to be hidden
 *  there, behind a sticky contact CTA; that bar was deleted and the tab bar came
 *  back, so any layout that still reserves its own clearance on a PDP is stale.) */
export function MobileNav() {
  // Saved and Post name eno.vn on a shop's or the teacher host (site-href.tsx).
  const siteHref = useSiteHref()
  // `/vi` + a piloted path is that path for every tab check (SEO wave B, V3a; the identity while the
  // pilot is off) — Explore stays lit on `/vi`.
  const pathname = stripViPrefix(usePathname())
  const { count } = useFavorites()
  const { tr, lang } = useLanguage()
  const { user, loading } = useAuth()
  const { unread } = useChat()
  // The bar auto-hides on scroll like a native app (owner 2026-07-16, reversing the earlier
  // "permanent anchor"): it retracts DOWN off-screen while the user scrolls down to browse and
  // slides back on any scroll-up / near the top — the same useHideOnScroll signal the top header
  // uses, so the two chrome bars move together. It ALSO steps aside whenever the on-screen keyboard
  // is up (iOS lifts a fixed bottom bar ABOVE the keyboard, so it would wedge between a chat
  // composer and the keyboard; a typing user doesn't need the tabs).
  const { open: keyboardOpen } = useVirtualKeyboard()
  const scrolledAway = useHideOnScroll()
  useEffect(() => { setTabBarGone(scrolledAway); return () => setTabBarGone(false) }, [scrolledAway])

  // Don't apply the active-tab state until after mount. On a STATICALLY prerendered
  // page (the home feed), usePathname() in the build-time render can differ from the
  // client's, so the active tab's colour + indicator <span> would mismatch → React #418
  // hydration error. Rendering every tab inactive on the server + first client paint
  // keeps them identical; the active tab lights up a frame later (imperceptible).
  const [mounted, setMounted] = useState(false)
  // ⚡ In a transition (phone home, 2026-11-25): a mount flag set in a plain effect right after hydration re-rendered this inside the
  // page's long post-hydration task; a transition render is time-sliced. Nothing reads it before the next frame matters.
  useEffect(() => { startTransition(() => setMounted(true)) }, [])

  /**
   * ⛔ ON A PAGE THAT PINS ITS OWN ACTION THE BAR STARTS RETRACTED (owner-approved 2026-11-14, cook r06 "item": a goods
   * listing page is a pushed screen — and a home to rent whose action is Chat now alone since owner-approved 2026-11-15 (build 7),
   * cook r07 "rental"; globals.css, the goods tier block, hides the bar there until this says otherwise). It
   * reverses on those pages the 2026-07-18 "the tab-nav stays on the PDP" (below) and NAV-3's first-render show
   * (use-hide-on-scroll.ts); every other page is untouched, since the stylesheet rule needs `#contact[data-pin-action]`.
   * `data-scrolled-up` = this visit has seen the reader scroll down and then back up (the bar's own hide, then its own
   * reveal), or the page cannot scroll at all (a short page must never strand the reader without the tabs). Focus inside
   * the bar shows it too (the rule's `:not(:focus-within)`). After mount only, so the server HTML and the first client
   * render agree (absent in both).
   */
  const [hidOn, setHidOn] = useState<string | null>(null)
  useEffect(() => { if (scrolledAway) setHidOn(pathname) }, [scrolledAway, pathname])
  const [shortPage, setShortPage] = useState(false)
  useEffect(() => {
    // Only a page that pins anything needs the measure (one cheap query everywhere else); read in a frame, after layout.
    if (!document.querySelector('#contact[data-pin-action]')) { setShortPage(false); return }
    let raf = 0
    const check = () => {
      cancelAnimationFrame(raf)
      raf = requestAnimationFrame(() => setShortPage(document.documentElement.scrollHeight - window.innerHeight < 80))
    }
    check()
    window.addEventListener('resize', check, { passive: true })
    return () => { cancelAnimationFrame(raf); window.removeEventListener('resize', check) }
  }, [pathname])

  // ⛔ THE GUEST ACCOUNT TAB OPENS A SHEET, NOT THE SIGN-IN CARD (owner, O-09 "Guest chrome"): Sign in on
  // top, then Language, Currency, Help, Safety — see guest-account-sheet.tsx. `guestSheet` mounts the
  // (lazy) sheet on the first touch and keeps it mounted, so its close animation always has a tree to
  // run in; `guestSheetOpen` is the drawer's own open state.
  const [guestSheet, setGuestSheet] = useState(false)
  const [guestSheetOpen, setGuestSheetOpen] = useState(false)
  const warmGuestSheet = () => { preloadGuestSheet(); setGuestSheet(true) }
  const openGuestSheet = () => { setGuestSheet(true); setGuestSheetOpen(true) }

  // ⚠️ NO MORE OVERLAY STATE. The Account tab used to open a full-screen rail that never
  // changed the route, so this component had to track that surface through a CustomEvent pair
  // just to know which tab to light. Account is a real page now (/dashboard/account), so every
  // tab's active state comes from the ONE source it should: the pathname.
  const at = (p: string) => mounted && pathname === p
  // Not behind `mounted`: `prefetch` never reaches the DOM, so there is nothing to mismatch, and a remount must not prefetch once.
  const leanConnection = connectionIsLean()
  const engaged = useVisitorEngaged()
  const warmSaved = useWarmOnIntent('/saved', at('/saved'))
  const warmPost = useWarmOnIntent('/post', at('/post'))
  const atPrefix = (p: string) => mounted && (pathname?.startsWith(p) ?? false)
  // ⛔ EXPLORE LIGHTS ACROSS THE BROWSE SURFACES, NOT ONLY ON `/` (NAV-5, UX3 2026-10-05): a category, a
  // listing, a seller, a storefront or /brands is where exploring took you, and on the icon-only bar of the time
  // nothing else said so (research R9; the labels came back 2026-11-16 and the light stays). Only the LIGHT widened: the tab still links the home root, its
  // prefetch and its re-tap-to-top stay keyed on the EXACT home path (`at('/')`), and `aria-current` says
  // "page" only there — elsewhere "true", the current item of the bar, not the current page.
  // src/lib/browse-surface.ts holds the list.
  const exploreHere = mounted && isBrowseSurface(pathname)
  // Account owns the whole /dashboard/** subtree, so it stays lit while you are inside any
  // section you reached from it (codex, plan review).
  const accountActive = mounted && (pathname?.startsWith('/dashboard') ?? false)
  // ⚠️ …AND IT LIGHTS (ONLY LIGHTS) ON THE ACCOUNT TOOLS REACHED FROM IT OUTSIDE /dashboard (UI climb 2026-11-09, phone UX
  // hunt): on /disputes, /account, /account-deletion and a teacher's own tools no tab said where you were, and on the
  // icon-only bar of the time nothing else did. Like `accountActive` on /dashboard it says which SECTION this is, signed in or not (a
  // guest there meets the sign-in prompt, and the tab opens the guest sheet). The LIGHT only: a tap there still goes to /dashboard/account — the way back — instead of
  // scrolling to the top, so `accountActive` (re-tap) is untouched. Exact segments: /teachers/join (public sign-up) is not one.
  const accountToolHere = mounted && ACCOUNT_TOOL_PATHS.some((p) => pathname === p || (pathname?.startsWith(`${p}/`) ?? false))

  // ⚠️ The <Link> does the navigating. Every tab used to preventDefault() its own Link and
  // router.push() instead — which silently killed the useLinkStatus() pending highlight the
  // bar is built around (a Link that never navigates never reports `pending`), so a tap gave
  // NO feedback until the next page painted. That indirection existed for a directional slide
  // transition that was reverted, so it bought nothing. This handler now only intercepts the
  // taps that are genuinely NOT a navigation, and cancels the Link for exactly those.
  const onTabClick = (e: React.MouseEvent, isActive: boolean) => {
    // Native staple: re-tapping the tab you're already on scrolls that view to the top (with a
    // haptic tick) instead of a no-op navigation — iOS/Android users reach for this reflexively.
    if (isActive && typeof window !== 'undefined' && window.scrollY > 0) {
      e.preventDefault()
      hapticTap()
      window.scrollTo({ top: 0, behavior: scrollBehavior() })
      return
    }
  }

  // Hidden only on the full-screen sign-in page. (The PDP used to hide it and show its own fixed
  // Chat / Make-offer bar instead; owner reverted that 2026-07-18 — the tab-nav stays on the PDP and
  // buyers use the in-page contact composer. ⛔ Except, since 2026-11-14 (owner-approved, cook r06 "item"), a goods page that
  // pins its own action — and a rental's, owner-approved 2026-11-15 (build 7): there the bar starts retracted — `data-scrolled-up` above.) In a chat thread the nav stays put when the keyboard is
  // CLOSED (composer sits right above it, no gap — the existing good state); when the keyboard
  // OPENS it's hidden reliably by `html.kb-open .mobile-nav` (globals.css), driven by the
  // frame-accurate kb-open class — not the old laggy React boolean that let it wedge above it.
  if (pathname?.startsWith('/signin')) return null

  // Gate auth-only tabs once auth has resolved logged-out. During the brief boot
  // window (loading) leave them as Links so a logged-in user is never flashed the
  // modal; the destination page is a backstop. Saved/Explore are public (a guest's
  // saves live on the device), and Post is draft-first (sign-in at Publish), so none of those
  // three is ever gated.
  const gate = !loading && !user

  // translate-y-full + opacity-0 + pointer-events-none slide the bar out of SIGHT, but not out of
  // the TAB ORDER or the accessibility tree — a keyboard user could tab straight into five invisible,
  // off-screen tabs. `inert` removes the whole subtree from focus, pointer and a11y in one go, and it
  // has to sit on the <nav>, not the tabs, because the focusable elements are the descendants.
  //
  // ⚠️ NO aria-hidden HERE, and that is deliberate — it is NOT a safe fallback for engines without
  // `inert`. aria-hidden removes a subtree from the accessibility tree but does NOT remove anything
  // from the tab order. So on an engine without inert (older Android WebView, the Zalo and Facebook
  // in-app browsers — a real slice of VN traffic), the seven links stay tabbable AND become invisible
  // to AT: the user lands focus on a control that announces nothing. That is strictly worse than the
  // bug it was meant to patch, and it is the aria-hidden-focus violation by definition. Where `inert`
  // IS supported it already hides the subtree from AT, so aria-hidden buys nothing there either.
  // (back-to-top.tsx can pair aria-hidden with tabIndex={-1} because it is a SINGLE button; here the
  // focusable nodes are descendants, so there is no one element to make untabbable.)
  //
  // `off` = the VISUAL retract (scroll-down OR keyboard). `inert` is applied for the KEYBOARD case
  // ONLY: a keyboard user tabbing down the page makes the browser auto-scroll, which trips
  // scrolledAway — inert-ing the nav mid-scroll would drop it out of the tab order right as they
  // try to reach it. So while merely scroll-hidden it stays reachable, and `focus-within:` (in the
  // className) instantly un-retracts it the moment focus lands on a tab — so a keyboard user never
  // focuses an invisible off-screen control (the :focus-within pseudo out-specificities the `off`
  // transform, so no JS state is needed). When the keyboard is up the tabs are genuinely not a
  // destination (you're typing), so inert there is correct and focus can't enter anyway.
  const off = keyboardOpen || scrolledAway
  // The reveal on a pinned page (the note at `hidOn` above): never while the bar is retracting for its own reasons.
  const scrolledUp = mounted && !off && (hidOn === pathname || shortPage)

  return (
    <nav
      inert={keyboardOpen}
      data-scrolled-up={scrolledUp ? '' : undefined}
      // A page that cannot scroll keeps both bars (globals.css): with the tabs always up, the tier stepping away would hide the action.
      data-short-page={scrolledUp && shortPage ? '' : undefined}
      className={cn(
        // ⛔ POSTING IS A FOCUSED TASK ON A PHONE (UI climb 2026-11-05): Publish alone holds the bottom edge, with Exit at the top of the form.
        // The Publish bar stacked on the tab bar took ~130px of a phone's height and left the form clipped between layers. The
        // same subject-position hook as the header's Post button (header.tsx): the wizard's success screen brings the bar back.
        isPostFlowPath(pathname) && '[html:not([data-post-done])_&]:hidden',
        // ⛔ DOCKED, FULL WIDTH (owner-approved 2026-11-14 — the note at the top of this file). `bottom-0`, 56px + the
        // home-indicator band, padded by it (`--tabbar-inset`); `border-box`, so the height includes that padding and the
        // top hairline. SURFACE: white `bg-background`, `border-t border-border`, the `shadow-bar` lift; no blur.
        // ⚠️ `html.native .mobile-nav` no longer exists (globals.css): it restated the pill's `bottom`, and on this bar it
        // would lift it 34px off the edge in the apps. `--tabbar-inset` carries Capacitor's injected fallback itself.
        // ⚠️ BOTH `translate` AND `transform`, AND THE PAIR IS NOT REDUNDANT — the bar is moved by
        // two different mechanisms. Tailwind's `translate-y-*` compile to the standalone `translate`
        // property in v4 (see the note on #app-header), so naming only `transform` made the bar
        // teleport in a single frame on every scroll reversal while its opacity faded over 250ms.
        // But `html.kb-open .mobile-nav` in globals.css retracts it with a real `transform` when the keyboard opens, so
        // dropping `transform` here would trade one snap for another. `ease-out`, not the house spring: a docked bar
        // rests exactly on the screen edge, and an overshoot there opens a gap (globals.css, the motion contract).
        // `pc:hidden`, not `lg:hidden` (break-ui decision, 2026-10-05): a touch tablet at ≥64rem has no account
        // rail (account-panel.tsx) and its header Post button is `mobile:hidden` — with the tab bar width-gated it
        // had neither, so a landscape iPad had no persistent Post entry (measured: none at all on /messages).
        // Touch follows the mobile UI.
        'mobile-nav pc:hidden fixed inset-x-0 bottom-0 z-nav h-[calc(3.5rem+var(--tabbar-inset))] pb-(--tabbar-inset) border-t border-border bg-background shadow-bar [--tab-surface:var(--color-background)] transition-[translate,transform,opacity] duration-[250ms] ease-out [will-change:translate,transform,opacity] motion-reduce:transition-none',
        // Reveal-on-focus: if a keyboard user tabs into the (scroll-hidden) bar, :focus-within
        // out-specificities the retract below and slides it back into view — never an invisible,
        // focused control. (Harmless while docked; a no-op when inert during keyboard-up.)
        'focus-within:translate-y-0 focus-within:opacity-100 focus-within:pointer-events-auto',
        // Slides DOWN off-screen + fades while scrolling down to browse (returns on scroll-up /
        // near the top) and while the on-screen keyboard is open (so a chat composer sits flush
        // above it); visible otherwise. Docked at bottom 0, its own height is the whole travel.
        off ? 'translate-y-full opacity-0 pointer-events-none' : 'translate-y-0 opacity-100',
      )}
    >
      {/* Five equal tabs, each the FULL height above the home-indicator band — the tap target is the whole
          tab, never just the glyph. `max-w-md mx-auto`: on a touch tablet the five sit centred in the
          full-width bar instead of stretching into a strip. */}
      <div className="mx-auto flex h-full max-w-md items-stretch">
      {/* ⚡ `prefetch` reads the pathname directly, NOT at() (2026-11-29, phone home): at() waits for `mounted`, which flips in a
          transition after hydration, so on the home the tab registered an auto prefetch of the page already on screen first — three
          RSC segment requests (5 + 11 + 42 KB) at ~1.5 s, racing the first card photo on a phone link. `prefetch` never reaches the
          DOM, so the client's own pathname is safe to read on the first render (no hydration mismatch). `pathname` is already
          stripped of /vi (stripViPrefix above), so '/' is the home in both languages; leaving it re-enables the prefetch. */}
      <Link href={localizedHref('/', lang)} prefetch={pathname === '/' ? false : undefined} aria-label={tr('Explore', 'Khám phá')} aria-current={at('/') ? 'page' : exploreHere ? 'true' : undefined} className={TAB} onClick={(e) => onTabClick(e, at('/'))}>
        {/* ⚠️ COMPASS RENDERS AS THE TWO-LAYER DUOTONE, not a single filled svg. The glyph draws
            the needle FIRST and the outer circle SECOND, so a fill applied to the whole svg
            paints the circle over the needle and the glyph collapses into a solid disc (owner,
            2026-08-07: "mobile explore icon when filled inside disappears"). CategoryGlyphArt
            paints the tint UNDERNEATH an untouched ink layer, so the needle survives the fill —
            the same reason the category tiles never had this problem. The other three tabs
            (Heart, MessageSquare, User) have no self-covering child and stay single-svg. */}
        <TabBody
          active={exploreHere}
          label={tr('Explore', 'Khám phá')}
          icon={(on) => <CategoryGlyphArt Icon={Compass} selected={on} stroke={STROKE} className="h-6 w-6" />}
        />
      </Link>

      {/* Saved is public — a guest's saves live on the device (a signed-in person's also on the
          account), so a logged-out visitor can save and review listings without an account. */}
      <Link href={siteHref('/saved')} rel="nofollow" prefetch={false} {...warmSaved} aria-label={tr('Saved', 'Đã lưu')} aria-current={at('/saved') ? 'page' : undefined} className={TAB} onClick={(e) => onTabClick(e, at('/saved'))}>
        <TabBody
          active={at('/saved')}
          label={tr('Saved', 'Đã lưu')}
          icon={(
            <>
              {/* ⛔ COLOUR MEANS "YOU ARE HERE", AND NOTHING ELSE — owner, 2026-08-28: "only blue if button
                  is pressed not when has noticification or saved counter increases". The pre-2026-08-28
                  glyph carried `count > 0 && 'fill-brand text-brand'`; it is not restored with the glyph.
                  The COUNT BADGE says there is something to see. Location comes from TabBody's wash and the
                  link's aria-current (Solar Bold). */}
              <Heart className="h-6 w-6" strokeWidth={STROKE} />
              {/* `ring-(--tab-surface)` — a 2px cut-out in the colour of the bar under the badge (set on the <nav>). */}
              {/* (HISTORY — reverted below) GREY, NOT RED (owner, O-08 G-SAVED-BADGE): the Saved count is a tally of a list the visitor
                  built, not news — `counter-neutral`. Red stays for the one count that IS news, Messages.
                    ⛔ REVERTED 2026-09-30 (owner: "the counter for saved and messages is gray … make it red as before"): red `counter` again. */}
              {count > 0 && (
                <Badge variant="counter" size="count" className="absolute -right-2 -top-1 ring-2 ring-(--tab-surface)">
                  {count}
                </Badge>
              )}
            </>
          )}
        />
      </Link>

      {/* ⛔ POST IS NOT A GATED TAB — owner, 2026-09-25: "Draft first, sign in at Publish". A guest's
          tap goes straight into the wizard, exactly as the desktop header's Post button and /post
          itself already did; the wizard keeps the draft and asks for sign-in at Publish, after the
          sunk cost. Before this, the phone — where this coin is THE way in — was the one entry
          that met guests with the sign-in modal instead (measured on eno.vn: the URL stayed on /
          and the dialog opened).
          ⚠️ A PLAIN <Link>, NOT <GatedTab gate={false}>. GatedTab swallows a tap made while auth
          is still resolving and REPLAYS it afterwards as `user ? push(href) : openSignIn()`, so a
          guest's first tap — most first taps land in that window — would still have opened the
          modal. /post is the same page for a guest and a member, so there is nothing to wait for.
          PREFETCH: off during that window for the reason GatedTab gives (it is the slowest part of a
          cold mobile load); after it, a guest gets the same auto prefetch a member always had, unless the
          connection is lean (the note at the top of this file). Before, a resolved guest's coin was a
          <button> and prefetched nothing, because it went nowhere; now it goes to /post, which is what
          makes the tap paint at once. Same rule as Explore.
          Only this link's own props changed hands: GatedTab's `onHref` fed nothing but this prefetch
          rule, the pending highlight (useLinkStatus) lives in TabBody, and its only haptic belonged
          to the swallowed boot-window tap that no longer exists here.
          Re-tapping never scrolls to top (`false`), as before. */}
      <Link
        href={siteHref('/post')}
        rel="nofollow"
        prefetch={at('/post') || loading || leanConnection || !engaged ? false : undefined}
        {...warmPost}
        aria-label={tr('Post', 'Đăng tin')}
        aria-current={at('/post') ? 'page' : undefined}
        className={cn(TAB, 'group/post')}
        onClick={(e) => onTabClick(e, false)}
      >
        <TabBody
          active={at('/post')}
          label={tr('Post', 'Đăng tin')}
          icon={
            /* ⛔ A 32px GREY DISC WITH AN INK +, LABELLED (owner, 2026-11-16, hub Q14: "yes if they are related to visual change";
               cook r12 H6, YouTube's centre slot — and hub Q12's r11 still, where "Post" is labelled like its neighbours). It
               REVERSES build 8's outline add-circle at 26px in `text-ink-3` (owner-approved 2026-11-15, cook r08 home), after r05's
               bold add-circle and 09-18's orange plate. The field grey (`bg-tint`), no ring, no orange, a step deeper under the
               press (`line-strong`). 32px, not the mock's 40: disc + label (32 + 16) is what stands in the tab with the label on
               the other four's baseline (the label slot's note). The plus is the sprite's BARE LINE mark (`BarePlus` — add-circle's
               own centreline without its ring, re-reached and thinned to the mock's 16x2 at 40 scaled to this disc:
               scripts/lucide-solar-map.mjs), drawn at the disc's own 32px, in ink at rest and the accent on the current page like
               every tab. */
            (on) => (
              <span data-post-disc="" className="flex size-8 items-center justify-center rounded-full bg-tint transition-colors duration-100 group-active/post:bg-line-strong">
                <BarePlus className={cn('size-8 shrink-0', !on && 'text-foreground')} />
              </span>
            )
          }
        />
      </Link>

      <GatedTab
        href="/messages"
        active={atPrefix('/messages')}
        // EXACT, not the prefix `active`: inside a thread (/messages/<id>) this tab is still
        // "active", but its href is a DIFFERENT route and the tap is a real navigation out to
        // the inbox — so that prefetch is the opposite of dead and must stay on.
        onHref={at('/messages')}
        gate={gate}
        // Scroll-to-top only on the inbox itself (pathname === '/messages'), never inside a
        // thread — the tab is "active" for every /messages/* route, but from a thread the tap
        // must navigate back OUT to the inbox.
        onClick={(e) => onTabClick(e, pathname === '/messages')}
        label={tr('Messages', 'Tin nhắn')}
        signInNote={tr('Chat with sellers in the app — your phone number stays private.', 'Nhắn tin với người bán ngay trong ứng dụng — số điện thoại của bạn được giữ kín.')}
        icon={(
          <>
            {/* Same rule as Saved: colour is location only — the pre-2026-08-28 unread fill is not restored;
                unread is the badge's job. */}
            <MessageSquare className="h-6 w-6" strokeWidth={STROKE} />
            {user && unread > 0 && (
              <Badge variant="counter" size="count" className="absolute -right-2 -top-1 ring-2 ring-(--tab-surface)">
                {unread > 9 ? '9+' : unread}
              </Badge>
            )}
          </>
        )}
      />

      {/* Account = the dashboard nav rail. On mobile the rail is a launcher: tapping this OPENS
          it (full-screen menu) via a window event the shell listens for, then picking a section
          navigates to its /dashboard/* page and the rail closes. Active on any dashboard page. */}
      {/* ⚠️ AN ORDINARY TAB AGAIN (owner 2026-07-24, dashboard native-feel). This used to
          preventDefault its own Link and dispatch `eno:open-account`, opening a body-locked,
          focus-trapped full-screen overlay that re-tapping dismissed. Because the route never
          changed, Android hardware-back and browser-back could not close it, the URL never said
          where you were, and nothing was linkable. /dashboard/account is a real page, so all of
          that comes free and this tab behaves exactly like the other four. */}
      <GatedTab
        href="/dashboard/account"
        active={accountActive || accountToolHere}
        // Same trap as Messages: accountActive is startsWith('/dashboard'), so on
        // /dashboard/listings this tab is active while its href is another route.
        onHref={at('/dashboard/account')}
        gate={gate}
        // Same handler as every other tab now: re-tapping Account while already inside the
        // dashboard scrolls to top, exactly like the other four.
        onClick={(e) => onTabClick(e, accountActive)}
        label={tr('Account', 'Tài khoản')}
        signInNote={tr('Sign in to manage your listings, messages and alerts.', 'Đăng nhập để quản lý tin đăng, tin nhắn và thông báo của bạn.')}
        onGuest={openGuestSheet}
        onGuestIntent={warmGuestSheet}
        icon={<User className="h-6 w-6" strokeWidth={STROKE} />}
      />
      </div>
      {/* Portaled by ui/drawer, so its place inside the <nav> costs it nothing — and it does not inherit
          the nav's `inert` (a portal is not a DOM descendant). Only ever mounted for a guest. */}
      {guestSheet && !user && (
        <GuestAccountSheet
          open={guestSheetOpen}
          onOpenChange={setGuestSheetOpen}
          signInNote={tr('Sign in to manage your listings, messages and alerts.', 'Đăng nhập để quản lý tin đăng, tin nhắn và thông báo của bạn.')}
        />
      )}
    </nav>
  )
}

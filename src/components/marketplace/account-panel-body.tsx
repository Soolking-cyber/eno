'use client'

import { fillTemplate } from '@/lib/i18n/placeholders'
// The account panel BODY — everything below the shell's mount gate, split into its
// own chunk (perf Phase 1): the shell's lazy `mounted` flag already kept guests from
// RENDERING this, but the module still shipped in the root bundle (nav resolver,
// dashboard cache hook, icons, prefs, trust UI). Now the chunk only downloads when
// the panel first opens (mobile launcher) or a signed-in desktop session mounts it.
import { Fragment, useEffect, useState } from 'react'
import Link from 'next/link'
import { usePathname } from 'next/navigation'
import { LogIn, LogOut } from '@/components/ui/icons'
import { ICON_SIZE, STROKE_NAV, STROKE_UI } from '@/lib/icon-tokens'
// ⚠️ FROM category-glyph, NOT category-icons — importing the renderer from the registry file
// drags its 99-icon map into this route's chunk (see category-glyph.tsx's header).
import { CategoryGlyphArt } from './category-glyph'
import { Tooltip } from '@/components/ui/tooltip'
import { Badge } from '@/components/ui/badge'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { IS_MARKETPLACE, SITE_NAME } from '@/lib/edition'
import { useChat } from '@/context/chat-context'
import { useFavorites } from '@/context/favorites-context'
import { PreferencesInline } from './preferences-inline'
import { TrustScore } from './trust-score'
import { Avatar } from '@/components/ui/avatar'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { cn } from '@/lib/utils'
import { useFocusTrap } from '@/lib/use-focus-trap'
import { useDashboard } from '@/hooks/use-dashboard'
import { usePartnerUnread } from '@/hooks/use-partner-unread'
import { usePartnerLeads } from '@/hooks/use-admin-count'
import { useSignInAgain } from './dashboard-fetch-error'
import { DASHBOARD_NAV } from './dashboard-nav'
import { resolveNavGroups, type ResolvedNavItem } from './dashboard-nav-resolve'
import { useAccountPanel } from './account-panel'
import { LocalizedLink } from '@/components/marketplace/localized-link'

export function AccountPanel({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { user, signOut } = useAuth()
  const { tr } = useLanguage()
  const pathname = usePathname()
  // ONE shared cache-first source, identical to what the /dashboard/* pages read — so the
  // rail's stats/identity and the section pages never diverge or double-fetch.
  // The SUMMARY (speed plan R13): the rail reads no listing, and the full answer was 16.5 MB for one account on every page.
  const { dash, error: dashError } = useDashboard('summary')
  // A refused session (the dashboard answered 401 — inbox-10): the identity row becomes the way back in.
  // Sign in returns to the page the person is on.
  const signInAgain = useSignInAgain(pathname || '/dashboard/listings')
  // Live counters for the Messages + Saved rail items — same sources the (now-removed) header
  // icons used, so the counts stay real-time and consistent.
  const { unread } = useChat()
  const { count: savedCount } = useFavorites()
  // Admin > Partner inbox's badge: live, in memory only, admins only (src/hooks/use-partner-unread.ts). Above every early
  // return (rules of hooks); the server's own isAdmin, as the rail's admin group reads it.
  const partnerUnread = usePartnerUnread(dash?.isAdmin === true)
  const partnerLeads = usePartnerLeads(dash?.isAdmin === true)

  // DESKTOP expand — HOVER-DRIVEN (owner 2026-07-23; the pinned toggle it replaced is gone). The
  // aside's onMouseEnter/Leave flip this; when collapsed, a hovered icon still shows its NAME as a
  // tooltip (see renderNav). Desktop-only. State lives in the SHELL (via context) so it survives
  // this body's re-renders and the shell can reset it on close — the shell no longer reserves
  // 280px, so an expanded rail overlays the feed instead of pushing it.
  const { expanded, setExpanded } = useAccountPanel()

  // While open on MOBILE, freeze the page behind the overlay — without this the background keeps
  // scrolling under the panel (same body-lock recipe as the gallery lightbox). Desktop squeezes the
  // page instead (72px), so it stays scrollable.
  useEffect(() => {
    if (!open) return
    const mq = window.matchMedia('(min-width: 64rem)')
    if (mq.matches) return
    const body = document.body
    const prevOverflow = body.style.overflow
    const prevOverscroll = body.style.overscrollBehavior
    body.style.overflow = 'hidden'
    body.style.overscrollBehavior = 'none'
    return () => {
      body.style.overflow = prevOverflow
      body.style.overscrollBehavior = prevOverscroll
    }
  }, [open])

  // Esc closes the rail. (No drill levels — sections are their own pages.)
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [open, onClose])

  // MOBILE the panel is a full-screen MODAL (fixed inset, body-locked), so focus MUST be trapped
  // inside it — otherwise Tab walks into the page behind, which is still in the DOM (the panel
  // toggles visibility, it never unmounts). DESKTOP it's a persistent non-modal rail (the feed just
  // squeezes to make room), so NO trap there. Decide modal-vs-rail at open and freeze it for the
  // session (the SAME matchMedia-at-open pattern the body-lock uses, so the two never disagree).
  // Recompute on EVERY open/close so it is always FALSE while closed.
  const [modalThisOpen, setModalThisOpen] = useState(false)
  useEffect(() => {
    setModalThisOpen(open && !window.matchMedia('(min-width: 64rem)').matches)
  }, [open])
  const trapRef = useFocusTrap<HTMLElement>(modalThisOpen)

  // Belt-and-braces collapse: mouseleave already closes the hover-expanded rail, but a pointerdown
  // OUTSIDE it collapses too, so a tap that never triggers mouseleave (touch on a hybrid device, or
  // focus moving away) can't leave it stuck open. Desktop-only — `expanded` is never set on mobile.
  //
  // ⚠️ A press inside a PORTALED popup counts as INSIDE. The prefs language/currency
  // selects (bottom cluster) render their menus in a base-ui portal on <body> — DOM-wise
  // outside the aside. Collapsing on that press hides the popup's ANCHOR (the cluster is
  // `expanded ? lg:block : lg:hidden`) mid-interaction; floating-ui flags anchor-hidden
  // and parks the open menu at the VIEWPORT ORIGIN, so the user watches their menu fly
  // to the top-left corner and the mouseup lands on nothing (owner report, proven
  // mid-press 2026-07-23: (16,550) → (0,47) with data-anchor-hidden set).
  useEffect(() => {
    if (!expanded) return
    const onDown = (e: PointerEvent) => {
      const node = trapRef.current
      const target = e.target as Node | null
      if ((target as Element | null)?.closest?.('[data-base-ui-portal]')) return
      if (node && target && !node.contains(target)) setExpanded(false)
    }
    document.addEventListener('pointerdown', onDown)
    return () => document.removeEventListener('pointerdown', onDown)
  }, [expanded, trapRef])

  if (!user) return null
  const isBusiness = dash?.tier === 'business'
  // Admin-ness comes from the SERVER (isAdminEmail over the session email, shipped as
  // `isAdmin` on the /api/dashboard payload) — the client never decides it. False while the
  // payload hasn't loaded, when signed out, or when the user simply isn't an admin.
  const isAdmin = dash?.isAdmin === true
  const displayName = dash?.profile.businessName || dash?.profile.displayName || user.email || user.phone

  // On mobile the rail is a launcher — tapping an item navigates and the rail must close (a route
  // CHANGE already closes it, but re-tapping the current route wouldn't, so close here too).
  const closeOnMobile = () => { if (typeof window !== 'undefined' && !window.matchMedia('(min-width: 64rem)').matches) onClose() }
  // ⚠️ A ROUTE WITH NO ROW OF ITS OWN LIGHTS THE ROW IT BELONGS TO (2026-11-06 audit: on these the rail said nothing
  // about where you were). Verify-your-identity is step 1 of Verification; the availability review is My listings'.
  // Settings and the account hub have no row either: the identity card below is their door, so it lights for them.
  const here = pathname === '/dashboard/account/verify' ? '/dashboard/verification'
    : pathname === '/dashboard/availability' ? '/dashboard/listings'
    : pathname
  const onSettings = pathname === '/dashboard/settings'
  const onIdentity = onSettings || pathname === '/dashboard/account'
  const active = (href: string, exact?: boolean) =>
    exact ? here === href : here === href || (here?.startsWith(href + '/') ?? false)

  // Ghost pill (borderless, tactile). On the collapsed desktop rail the icon sits CENTRED in the
  // 72px column with no label; expanded, it left-aligns with the revealed label. bg-secondary/60 on
  // hover, filled bg-secondary when active.
  // Active = LOCATION state (icon-language §5): the row's ink turns accent-foreground and
  // its glyph FILLS. The bg-secondary pill stays the rail's "you are here" fill; never a
  // solid fill-brand — that tier is user-state (§5).
  // ⚠️ THE GLYPH FILL NO LONGER LIVES IN THIS CLASS STRING. It used to: `wash` named a
  // verified region per row (WASH_ACTIVE / WASH_ACTIVE_TWIN) and any row without one — Help
  // center, View storefront, Listings, Brands — stayed line-only when selected, which is the
  // bug the owner reported (2026-08-07: "help icon, storefront icons on select should be
  // filled"). The fill is now `<CategoryGlyphArt selected>` in renderNav: one rule, every
  // row, driven by the SAME `isOn` that paints this pill.
  const navItem = (isOn: boolean) => cn(
    // `active:bg-secondary`: hover never fires on a phone, so a tap on a rail row showed nothing.
    // ⚠️ ONE ROW SHAPE IN BOTH RAIL STATES (lg:px-3, left-aligned). It used to switch justify, gap and
    // padding the instant the rail began to expand, so every icon hopped sideways before the width
    // moved. 12px in a 48px row puts the 24px glyph dead centre of the collapsed 72px rail, and it
    // stays exactly there when the rail opens; the label beyond it is clipped by the row until then.
    'flex w-full items-center gap-3 rounded-2xl px-3.5 py-2.5 text-sm font-medium transition-colors hover:bg-secondary/60 active:bg-secondary cursor-pointer lg:overflow-hidden lg:px-3',
    isOn ? 'bg-secondary hover:bg-secondary text-accent-foreground' : 'text-foreground',
  )
  // Label that reveals as the rail expands. FULL on mobile. On desktop the RAIL'S OWN WIDTH does the
  // reveal: the label is a flex item with overflow-hidden, so it sizes to the room its row has and is
  // clipped (never ellipsized) while the rail is narrow. The label itself animates only opacity and a
  // 4px slide. ⚠️ It used to ALSO animate `max-width` 0 → 180px — a second layout animation running
  // against the rail's — and the rows switched justify/padding on the first frame (see navItem).
  // Asymmetric on purpose: it arrives a beat after the rail starts to open (50ms delay, 150ms) and
  // leaves at once (100ms). Under reduced motion the global guard makes it instant (after the delay).
  const labelCls = cn(
    'max-w-[180px] overflow-hidden whitespace-nowrap transition-[opacity,translate] ease-out',
    expanded ? 'lg:translate-x-0 lg:opacity-100 lg:duration-150 lg:delay-50' : 'lg:-translate-x-1 lg:opacity-0 lg:duration-100',
  )

  // Plain render fn (NOT a nested component — that would remount the subtree each render). Reused
  // for the middle routing AND the Settings/Help rows in the bottom cluster.
  type RailItem = ResolvedNavItem
  const renderNav = (it: RailItem) => {
    const Icon = it.icon
    const isOn = active(it.href, it.exact)
    const badgeLabel = it.badge && it.badge > 0 ? (it.badge > 9 ? '9+' : String(it.badge)) : null
    // ⛔ Saved is GREY (`counter-neutral`, a tally), Messages stays RED (`counter`, news) — owner, O-08
    // G-SAVED-BADGE, the same split the mobile tab bar makes. The tone comes from the resolver, so the
    // rail and the config cannot disagree about which count is which.
    const badgeVariant = it.badgeTone === 'neutral' ? 'counter-neutral' : 'counter'
    // aria-label REPLACES the element's content for AT, which silenced the badge count — fold it in.
    const named = badgeLabel ? fillTemplate(tr('{label}, {badgeLabel} new', '{label}, {badgeLabel} mới'), '{label}, {badgeLabel} new', { label: String(it.label), badgeLabel: String(badgeLabel) }) : it.label
    // The hint line ("Step 3 of 6 · Continue" — an unfinished teacher profile) is part of the row's name too.
    const accessibleName = it.hint ? `${named}, ${it.hint}` : named
    const inner = (
      <>
        {/* `flex`, not the bare inline box it used to be: the child is now an inline-flex
            <span> (the duotone's two-layer box) instead of a bare <svg>, and an inline-level
            child would sit on a text baseline and add descender space under it — which would
            drift the absolutely-positioned badge below off the icon's corner. As a flex
            container this span is exactly the glyph's 24px, in both states. */}
        <span className="relative flex shrink-0">
          {/* ⚠️ h-6 + STROKE_NAV IS THE PLATFORM WEIGHT, not a bump for its own sake (owner,
                2026-08-03: "icons sizes to platform ui now it seems too small"). The header bell and
                the mobile bottom nav render the same tier, so the rail reads as the same control
                set. The width now comes from icon-tokens (§2) instead of a hand-typed 2.25 —
                hand-typed numbers are how tiers drift.
                ⚠️ `selected={isOn}` IS THE WHOLE FILL RULE (owner, 2026-08-07: "use icons filling
                only when selected, not as default"). Idle rows are pure ink line; the row you are
                on gets the brand-100 body inside its own line. Same `isOn` as the pill and the
                aria-current below, so "you are here" cannot disagree with itself, and every row
                obeys it — no per-glyph allowlist to fall off. */}
          <CategoryGlyphArt Icon={Icon} selected={isOn} stroke={STROKE_NAV} className={cn(ICON_SIZE.xl, 'shrink-0')} />
          {/* Collapsed desktop rail (icon-only): the count overlaps the icon's corner like the bottom
              nav — so Messages/Saved counters stay visible without expanding. Hidden on mobile + when
              expanded, where the inline pill below shows instead.
              ⚠️ VIA THE PRIMITIVE — owner, 2026-08-13: "make the saved and message counters red
              on desktop dashboard"; SAVED THEN WENT GREY (O-08, 2026-09-30 — `badgeVariant` above),
              Messages stays red. These two bubbles were the ONE place in the app that hand-rolled
              a counter in `bg-primary` blue; the mobile bottom nav (mobile-nav.tsx) and the header
              bell already render `variant="counter"`, which is the destructive token. So this closes
              a divergence rather than expressing a colour preference — and it goes through ui/badge
              instead of swapping the utility, so the next tone change lands in one place.
              `hidden`/`lg:flex` ride on className: Badge's base is inline-flex and its own cn() puts
              the caller's className last, so the display toggle merges cleanly. */}
          {badgeLabel && (
            <Badge aria-hidden variant={badgeVariant} size="count" className={cn('pointer-events-none absolute -right-1.5 -top-1.5 hidden', expanded ? 'lg:hidden' : 'lg:flex')}>{badgeLabel}</Badge>
          )}
        </span>
        <span className={labelCls}>
          {it.label}
          {it.hint && <span className="block text-2xs font-normal text-muted-foreground">{it.hint}</span>}
        </span>
        {/* The expanded-rail pill: same counter, bigger box. h-5/min-w-5/px-1.5/text-2xs are the
            override ui/badge's `count` size documents for exactly this case ("callers that want a
            bigger bubble pass a hard height"), so the geometry is unchanged from the span this
            replaces — only the tone moves from brand blue to the destructive token. */}
        {badgeLabel && (
          <Badge aria-hidden variant={badgeVariant} size="count" className={cn('ml-auto h-5 min-w-5 px-1.5 text-2xs', expanded ? 'lg:flex' : 'lg:hidden')}>{badgeLabel}</Badge>
        )}
      </>
    )
    // `ios-app-hidden`: an App Store review gate hides this row in the iOS app (dashboard-nav.tsx).
    const rowCls = cn(navItem(isOn), it.iosAppHidden && 'ios-app-hidden')
    const el = it.external ? (
      <a href={it.href} aria-current={isOn ? 'page' : undefined} aria-label={accessibleName} onClick={closeOnMobile} className={rowCls}>{inner}</a>
    ) : (
      <Link href={it.href} aria-current={isOn ? 'page' : undefined} aria-label={accessibleName} onClick={closeOnMobile} className={rowCls}>{inner}</Link>
    )
    // Collapsed desktop rail: hovering an icon reveals its NAME as a tooltip to the right (Gemini
    // model). Expanded → label already visible, so no tooltip. Mobile never hovers (Base UI Tooltip
    // stays closed on touch) and shows the label inline anyway, so it's inert there.
    return <Tooltip key={it.href} content={expanded ? undefined : it.label} side="right">{el}</Tooltip>
  }

  // MIDDLE — core routing, rendered from THE single navigation configuration (dashboard-nav.tsx;
  // owner spec: one config for desktop + mobile + every role — eno.forum carries no rail at all,
  // this is THE one dashboard).
  // Visibility is ROLE-gated, never path-switched: admins see the Admin group appended on EVERY
  // page (the old /admin pathname fork — and its 'Back to site' row — is gone; the regular
  // Marketplace/Community groups are always present to navigate back with). Settings + Help +
  // Sign out stay in the bottom cluster.
  // The role-gating + storefront-URL + label/badge resolution is a PURE function
  // (dashboard-nav-resolve.ts) so its branches are unit-testable outside the authed e2e.
  const GROUPS = resolveNavGroups(DASHBOARD_NAV, {
    isBusiness,
    isAdmin,
    // Server-computed; hides the "My e-Visa" row until the viewer has a case. Undefined while
    // the dashboard payload loads → false → the row simply appears once it resolves.
    hasVisa: dash?.hasVisa === true,
    hasTeacher: dash?.hasTeacher === true,
    teacherDraft: dash?.teacherDraft ?? null,
    seller: dash?.seller ?? null,
    counters: { unread, saved: savedCount, partnerUnread, partnerLeads },
    label: tr,
  })

  return (
    <aside
      ref={trapRef}
      // Microsoft Clarity hides everything in it — the signed-in person's name, photo and account links show on public
      // pages too (src/lib/clarity.ts).
      data-clarity-mask="true"
      // DESKTOP HOVER-OPEN (owner 2026-07-23). Entering the collapsed rail reveals the labels;
      // leaving collapses them. It only sets the desktop `expanded` state — the shell no longer
      // reserves 280px, so this overlays the feed rather than reflowing it. Mobile never fires
      // these (the panel there is the full-screen `open` overlay, and touch has no hover), and
      // every expanded visual is lg-gated anyway.
      onMouseEnter={() => setExpanded(true)}
      // Same portal rule as the pointerdown collapse above: leaving INTO a portaled
      // menu (a wide currency popup can overflow the 280px rail) must not collapse
      // the rail out from under the menu's anchor.
      onMouseLeave={(e) => {
        const to = e.relatedTarget as Element | null
        if (to?.closest?.('[data-base-ui-portal]')) return
        setExpanded(false)
      }}
      role="dialog"
      aria-label={tr('Account', 'Tài khoản')}
      // Modal ONLY on mobile (full-screen, focus-trapped); a plain non-modal rail on desktop.
      aria-modal={modalThisOpen ? true : undefined}
      className={cn(
        // Base (MOBILE): full-screen OPAQUE overlay (bg-background) — anything less lets the page
        // bleed through. left-0 + w-full, so the L/R move is moot on phones. overflow-hidden clips
        // the label reveal on desktop; the inner div owns the y-scroll.
        // pt-[env(safe-area-inset-top)]: the native WebView is edge-to-edge (contentInset 'never'),
        // so top-0 sits under the Dynamic Island — the opaque bg still fills behind the status bar
        // while the CONTENT starts below it (the iOS-native look). 0 on web, so desktop is untouched.
        // 4.5rem tracks <BottomNavSpacer/> — the tab bar's footprint (was a stale 4rem).
        'fixed top-0 bottom-[calc(4.5rem+env(safe-area-inset-bottom))] left-0 z-50 flex w-full flex-col overflow-hidden bg-background pt-[env(safe-area-inset-top)] motion-reduce:transition-none lg:bottom-0',
        /**
         * ⛔ THE HOME PAGE'S WASH, CARRIED ONTO THE SHEET (owner, 2026-09-19: "add the background blue
         * here too sontinuation of homepage"). `bg-background` above stays as the opaque floor — the
         * gradient paints over it, and between opaque stops, so the "anything less lets the page
         * bleed through" rule in the note above still holds. `.wash-surface` is defined in globals.css
         * beside `.home-wash` and both read ONE `--wash-image`, so the sheet cannot drift from the
         * page it is continuing.
         * ⛔ AT EVERY WIDTH, INCLUDING THE DESKTOP RAIL — the phone-only version lasted one round.
         * Owner, on a signed-in desktop screenshot: "do you see sides are white center blue background
         * make sure blue all page even dashboar background". The rail was the white side.
         * ⚠️ SO THE DESKTOP BACKGROUND-COLOURS BELOW ARE NOW DECORATION UNDER AN OPAQUE GRADIENT.
         * `lg:bg-muted/10` (collapsed) and `lg:bg-background` (expanded) still compute; the image
         * simply paints over them. They are left in place deliberately rather than deleted: they are
         * what the rail falls back to if the wash is ever removed, and `lg:bg-background` documents
         * the expanded panel's need to cover page content outright — a need the gradient now meets,
         * since every stop in it is opaque.
         * ⚠️ THE RAIL LOSES ITS EDGE CUE, AND THAT IS THE ASK. A reviewer's earlier catch was that the
         * 10% tint is the only thing separating this borderless, shadowless rail from the page. Now
         * that the page is washed too, matching it IS the instruction — "blue all page" — so the rail
         * is meant to read as continuous rather than as a panel.
         */
        'wash-surface',
        // DESKTOP: a LEFT rail. BORDERLESS + SHADOWLESS — no divider, no edge shadow (owner
        // 2026-07-17). Collapsed = 72px of icons over a whisper tint (lg:bg-muted/10); toggled open it
        // expands to 280px and FLOATS over the content on an OPAQUE bg-background (so the content
        // behind is cleanly covered without needing a shadow). Click-outside collapses it. Width /
        // colour / transform ease together; position:fixed so the width change never reflows the page.
        'lg:transition-[width,background-color,transform] lg:duration-200 lg:ease-out',
        expanded
          ? 'lg:w-[var(--account-w-open)] lg:bg-background'
          : 'lg:w-[var(--account-w)] lg:bg-muted/10',
        // Entrance is SPLIT by breakpoint: MOBILE fades like a page (opacity+visibility,
        // transition-discrete so the fade-out finishes before it leaves the a11y tree; max-lg:starting
        // gives the first lazy-mount fade WITHOUT slowing desktop); DESKTOP slides in from the LEFT.
        'transition-[opacity,visibility] transition-discrete duration-150 ease-out',
        open
          ? 'opacity-100 max-lg:starting:opacity-0 lg:translate-x-0'
          : 'invisible opacity-0 lg:visible lg:opacity-100 lg:-translate-x-full',
      )}
      style={{ transitionTimingFunction: 'var(--ease-spring)' }}
    >
      {/* TOP — MOBILE ONLY: close the full-screen launcher. The desktop rail is persistent (no
          close). "Post a listing" was REMOVED here (owner 2026-07-17) — the header/bottom-nav Post
          button is the single entry point, so the rail no longer duplicates it. */}
      {/* MIDDLE + BOTTOM share ONE scroll area so nothing is ever unreachable on a short viewport or
          under text zoom. The bottom cluster gets mt-auto — pinned to the bottom when there's room to
          spare, scrolling with the rest when there isn't. pt-3 gives the first nav item top air on the
          desktop rail (whose mobile-only close row above collapses to nothing at lg). */}
      {/* ⚠️ THE BRAND LIVES AT THE TOP OF THE RAIL NOW (owner, 2026-08-03, referencing the
          Alibaba/QwenCloud console): "close only logo, open logo and wordmark eno.vn on hover".
          Collapsed shows the square mark alone; expanding reveals the full lockup beside it on the
          SAME max-width/opacity transition the nav labels use, so the wordmark slides open in step
          with them rather than popping in.

          ⚠️ DESKTOP ONLY (`hidden lg:flex`) — the mobile rail is a full-screen launcher with its own
          chrome, and the phone header keeps its mark. See header.tsx for why the header cannot
          simply drop the logo at every breakpoint.

          ⚠️ THE WORDMARK IS PER-EDITION: /logo-dotvn.svg spells out "eno.vn" and must never render
          on eno.forum, which is a separate operator. Same rule the deleted SITE_WORDMARK encoded —
          see the note in src/lib/edition.ts. */}
      <LocalizedLink
        href="/"
        prefetch={false}
        aria-label={SITE_NAME}
        // ⚠️ CENTERED WHEN COLLAPSED so the mark sits on the same vertical axis as every icon below
        // it (owner, 2026-08-03: "center the logo mark"). The nav rows centre their 24px icons in
        // the 72px rail; a left-aligned 32px mark broke that column and read as misplaced.
        className={cn(
          // Centred in BOTH states (owner, 2026-08-03: "center the logo mark", then "also center
          // eno.vn"). Collapsed, the mark shares the vertical axis of every icon below it;
          // expanded, the wordmark sits centred in the 240px rail rather than hugging the left edge.
          // ⚠️ EACH IMAGE IS PINNED AT ITS OWN FIXED X, so neither moves while the rail's width does:
          // the mark on the icons' axis (36px = the centre of the collapsed 72px rail), the wordmark
          // on the centre of the OPEN rail (--account-w-open / 2). Centring them in the live width
          // made the mark slide sideways as it faded out. `overflow-hidden` clips the wordmark while
          // the rail is narrow, so it cannot take clicks beside the collapsed rail.
          'relative hidden h-12 shrink-0 overflow-hidden lg:block',
        )}
      >
        {/* ⚠️ THEY SWAP, THEY DO NOT STACK — and that is the whole fix (owner: "remove it when its
            open looks weird, or try to use logo mark as the beginning letter e in eno.vn").
            /logo-dotvn.svg ALREADY BEGINS WITH AN "e". Showing the square mark beside it rendered
            "e" + "eno.vn" — the letter twice, which is what looked wrong.

            The owner's other idea — use the mark AS the leading e — was not taken: it would need a
            second wordmark asset drawn without its "e", and the mark is a white glyph on a blue
            rounded square, so butting it against flat blue letterforms gives two different e's
            pretending to be one. Swapping keeps ONE brand object visible at a time and needs no new
            artwork.

            Both are always mounted; opacity is the only thing that animates (they used to trade
            max-width 0 ↔ 32/160px, a layout animation). STAGGERED so they never show together: the
            outgoing one leaves in 100ms, the incoming one starts 75ms later. */}
        {/* `?v=` is a content stamp that earns this file `max-age=31536000, immutable`
            (next.config.ts gates the year on the query being present). It is repeated at four call
            sites and MUST be bumped at all four when the mark is redrawn — the full reasoning and
            the recompute command live in footer.tsx. */}
        <img
          src="/logo-mark.svg?v=2b609517"
          alt=""
          aria-hidden
          width={1024}
          height={1024}
          className={cn('absolute top-1/2 left-5 h-8 w-8 -translate-y-1/2 transition-opacity ease-out', expanded ? 'opacity-0 duration-100' : 'opacity-100 duration-150 delay-75')}
        />
        <span
          className={cn(
            // `w-max`: an absolute box with only `left` set shrinks to the room right of it (120px),
            // narrower than the 127px wordmark, which would then centre 3.5px off.
            'absolute top-1/2 left-[calc(var(--account-w-open)/2)] w-max -translate-x-1/2 -translate-y-1/2 transition-opacity ease-out',
            expanded ? 'opacity-100 duration-150 delay-75' : 'opacity-0 duration-100',
          )}
        >
          <img
            src={IS_MARKETPLACE ? '/logo-dotvn.svg?v=50550388' : '/logo.svg'}
            // i18n-invariant: the edition's name rather than "" (Seobility 2026-11-23 counts an empty alt as missing, and this is
            // on every page); still aria-hidden, so a screen reader hears the brand once, from the mark beside it.
            alt={SITE_NAME}
            aria-hidden
            // ⚠️ THESE ARE THE ASSETS' OWN viewBox NUMBERS AND THEY MUST TRACK IT. They only
            // supply the intrinsic ratio the browser reserves before the SVG loads; a stale pair
            // reserves the wrong width and the rail twitches on first paint. eno.vn's wordmark was
            // re-set in Open Runde Bold (2026-08-13) and its box changed from 1431x300 to
            // 9357x2069. Its VERTICAL padding is matched to the old asset (ink fills 76.7% of the
            // box in both), so `h-7` still puts 21.5px-tall letters on screen; measured, the whole
            // element renders 126.6px wide against the old 133.6px — narrower, and clear of the
            // 160px max-width above. /logo.svg (eno.forum) is still the hand-drawn one.
            width={IS_MARKETPLACE ? 9357 : 823}
            height={IS_MARKETPLACE ? 2069 : 300}
            className="h-7 w-auto max-w-none"
          />
        </span>
      </LocalizedLink>

      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden px-3 pt-3 pb-3 lg:pt-2">
        {/* MIDDLE — the core routing */}
        <nav aria-label={tr('Dashboard', 'Bảng điều khiển')} className="space-y-1">
          {GROUPS.map((g, gi) => (
            <Fragment key={g.caption ?? gi}>
              {/* Group caption (mobile + expanded desktop): the quiet sentence-case label the filter
                  panels use (no tracked capitals: owner-approved 2026-11-14). The COLLAPSED 72px rail
                  has no room for text — a hairline separator marks the group break there instead
                  (between groups only, so gi > 0). */}
              {g.caption && (
                <>
                  <div className={cn('px-3.5 pb-1 text-2xs font-bold text-muted-foreground', gi > 0 && 'pt-3', expanded ? 'lg:block' : 'lg:hidden')}>{g.caption}</div>
                  {gi > 0 && <div aria-hidden className={cn('mx-4 my-2 hidden h-px bg-border', !expanded && 'lg:block')} />}
                </>
              )}
              {g.items.map(renderNav)}
            </Fragment>
          ))}
        </nav>

        {/* BOTTOM — the account: the identity snippet (which IS the Settings link), then prefs · Sign out. */}
        <div className="mt-auto space-y-1 pt-3">
          {/* The identity snippet IS the Settings link (owner, 2026-07-22: "when user clicks on
              profile settings should open, no need for separate icon"). The separate Settings
              row that used to sit under this is gone with it.
              ⚠️ STRETCHED LINK, not a wrapper <Link>. This block already contains an anchor —
              the trust badge links to /trust — and an <a> inside an <a> is invalid HTML that
              browsers silently un-nest, which would break BOTH targets. So the link is an
              absolutely-positioned overlay covering the row, and the trust badge is lifted
              above it with relative z-10 so it stays independently clickable. */}
          {/* ⛔ A REFUSED SESSION (inbox-10): the dashboard answered 401, so the rail stops presenting an identity
              this browser no longer holds — and never sits on an empty one — but offers the one way back:
              ONE button, the same box as the identity row (36px coin where the avatar sat), so neither the
              collapsed nor the open rail moves. The text block hides with the rail's labels when collapsed;
              it stays in the button's accessible name either way. */}
          {dashError === 'auth' ? (
            <Button
              variant="bare"
              size="none"
              data-rail-session-expired=""
              onClick={() => { onClose(); void signInAgain() }}
              className="group flex w-full items-center gap-3 rounded-2xl px-3 py-2 text-left transition-colors hover:bg-tint lg:px-1.5 cursor-pointer"
            >
              <span aria-hidden className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-tint text-accent-foreground">
                <LogIn className="size-5" />
              </span>
              <span className={cn('min-w-0 max-w-[180px] flex-1 overflow-hidden transition-[opacity,translate] ease-out', expanded ? 'lg:translate-x-0 lg:opacity-100 lg:duration-150 lg:delay-50' : 'lg:-translate-x-1 lg:opacity-0 lg:duration-100')}>
                <span className="block truncate text-sm font-bold text-foreground">{tr('Your session has expired', 'Phiên đăng nhập hết hạn')}</span>
                <span className="block truncate text-xs font-semibold text-accent-foreground">{tr('Sign in', 'Đăng nhập')}</span>
              </span>
            </Button>
          ) : (
          /* Fixed shape like the nav rows: `lg:px-1.5` centres the 36px avatar in the collapsed 48px
             row — on the same vertical axis as the icons above — and it stays put when the rail opens. */
          <div className={cn('group relative flex items-center gap-3 rounded-2xl px-3 py-2 transition-colors lg:px-1.5', onIdentity ? 'bg-secondary' : 'hover:bg-tint')}>
            <Link
              href="/dashboard/settings"
              aria-label={tr('Settings', 'Cài đặt')}
              aria-current={onSettings ? 'page' : undefined}
              className="absolute inset-0 rounded-2xl focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
            />
            {/* `pointer-events-none` on the avatar AND the text block: both paint ABOVE the stretched
                Settings link — the avatar is positioned, and the text block's `translate` (the rail's
                label slide) puts it in the same painting layer — so a click on the avatar or on the name
                landed on them and did nothing (measured). The trust badge inside is the one deliberate
                exception: `pointer-events-auto` + relative z-10, so it stays its own link. */}
            <Avatar url={dash?.profile.avatarUrl} name={displayName} color={dash?.profile.avatarColor} size="sm" className="pointer-events-none" />
            <div className={cn('pointer-events-none min-w-0 max-w-[180px] flex-1 overflow-hidden transition-[opacity,translate] ease-out', expanded ? 'lg:translate-x-0 lg:opacity-100 lg:duration-150 lg:delay-50' : 'lg:-translate-x-1 lg:opacity-0 lg:duration-100')}>
              <span className="flex items-center gap-1.5">
                <p className="truncate text-sm font-bold text-foreground group-hover:text-accent-foreground">{displayName}</p>
                {typeof dash?.profile.trustScore === 'number' && (
                  <span className="pointer-events-auto relative z-10 inline-flex"><TrustScore score={dash.profile.trustScore} size="sm" href="/trust" /></span>
                )}
              </span>
              {dash?.profile.email && <p className="truncate text-xs text-ink-4">{dash.profile.email}</p>}
            </div>
          </div>
          )}

          {/* Language + theme — quiet device prefs. Only meaningful expanded (a horizontal control has
              no collapsed icon form), so it's hidden on the collapsed desktop rail; full on mobile.
              MOBILE (owner 2026-07-18): sign-out rides THIS row, right of the theme toggle — the
              full-width destructive row below is desktop-only. */}
          <div className={cn('flex items-center gap-2 px-1 pt-1 lg:block', expanded ? 'lg:block' : 'lg:hidden')}>
            <PreferencesInline compact className="min-w-0 flex-1 lg:w-full" />
            <IconButton
              onClick={() => { onClose(); signOut() }}
              aria-label={tr('Sign out', 'Đăng xuất')}
              // QUIET AT REST (R2 critic; §6 "chrome inherits surface ink"): red idle chrome
              // sits outside the sanctioned color roles, so the glyph rests in surface ink
              // and only turns destructive under an expressed intent (hover on hybrids).
              className="shrink-0 hover:bg-destructive/10 hover:text-destructive lg:hidden"
            >
              {/* Compact utility button beside the prefs row — UI tier (§2), not nav chrome. */}
              <LogOut className={ICON_SIZE.lg} strokeWidth={STROKE_UI} />
            </IconButton>
          </div>

          <Tooltip content={expanded ? undefined : tr('Sign out', 'Đăng xuất')} side="right">
            <Button
              variant="bare"
              size="none"
              onClick={() => { onClose(); signOut() }}
              aria-label={tr('Sign out', 'Đăng xuất')}
              // QUIET AT REST (R2 critic, 2026-08-06; §6 "everything else inherits surface
              // ink"): the R1 rail painted this row danger-red idle, which made the least-used
              // destructive action the loudest pixel in PERMANENT navigation — a craft miss by
              // Vinted/Carousell standards and outside the sanctioned color roles. navItem(false)
              // already rests it in surface ink like every row above; the destructive tint now
              // appears only under expressed intent (hover/focus), which is when the "this one
              // is different" signal actually earns its hue.
              className={cn(navItem(false), 'max-lg:hidden hover:bg-destructive/10 hover:text-destructive focus-visible:text-destructive')}
            >
              {/* Same tier as the nav rows above it (h-6 @ STROKE_NAV) — the sign-out row sits IN
                  the rail's control set; rendering it a step smaller/lighter read as debug chrome
                  (foundation critic, 2026-08-06). */}
              <LogOut className={cn(ICON_SIZE.xl, 'shrink-0')} strokeWidth={STROKE_NAV} />
              <span className={labelCls}>{tr('Sign out', 'Đăng xuất')}</span>
            </Button>
          </Tooltip>
        </div>
      </div>
    </aside>
  )
}

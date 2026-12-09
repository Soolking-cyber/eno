// PURE resolution of the dashboard nav config (dashboard-nav.tsx, data-only) into concrete
// rail rows: role gating, per-seller storefront URL, label localization, live badge binding.
// Extracted from account-panel.tsx so the gating branches are unit-testable without React or
// the authed e2e harness — keep this module free of React imports (IconComponent below is a
// type-only pass-through). account-panel.tsx is the renderer; any future surface (native
// shell, forum mirror) can call resolveNavGroups() with its own ctx.

import { IS_SERVICES } from '@/lib/edition'
import { fillTemplate } from '@/lib/i18n/placeholders'
import { teacherSurfaceHref } from '@/lib/teachers/host'
import type { NavGroup, NavItem, NavRole } from './dashboard-nav'

/** A concrete, renderable rail row (account-panel's RailItem shape). */
export type ResolvedNavItem = {
  href: string
  label: string
  icon: NavItem['icon']
  exact?: boolean
  external?: boolean
  badge?: number
  /**
   * The count bubble's tone: `alert` (red, ui/badge `counter`) for news — unread messages; `neutral`
   * (grey, `counter-neutral`) for a tally — the Saved count (owner, O-08 G-SAVED-BADGE). Set only
   * where `badge` is.
   */
  badgeTone?: 'alert' | 'neutral'
  /** Hide inside the iOS app — the renderer adds the `ios-app-hidden` CSS hook (globals.css). */
  iosAppHidden?: boolean
  /** A second, quieter line under the label — "Step 3 of 6 · Continue" on an unfinished teacher profile (2026-10-11). */
  hint?: string
}

export type ResolvedNavGroup = { caption: string; items: ResolvedNavItem[] }

export type NavResolveCtx = {
  /** dash.tier === 'business' */
  isBusiness: boolean
  /** SERVER-computed (isAdminEmail → /api/dashboard payload) — the client never decides it. */
  isAdmin: boolean
  /** Does the viewer hold any e-Visa case? Gates the `requiresVisa` row (chat-only apply flow). */
  hasVisa: boolean
  /** Does the viewer have a teacher profile? Gates the `requiresTeacher` row (/teachers/edit). */
  hasTeacher: boolean
  /**
   * ⛔ AN UNFINISHED TEACHER PROFILE ALSO SHOWS THAT ROW (owner, 2026-10-11: "show in the dashboard teacher profile even
   * if they didnt finish … so they can continue setting up"): with no profile, a saved draft turns it into "Teacher
   * profile — Step X of Y · Continue" → /teachers/join, where the form reopens on it. `hasTeacher` keeps meaning a
   * profile EXISTS (the chips and tests read it). Absent/null: no draft.
   */
  teacherDraft?: { index: number; total: number } | null
  /** The signed-in user's seller profile, when one exists (drives 'seller' role + storefront). */
  seller: { id: string; handle: string | null } | null
  /** Live badge counters, bound to config `badge` keys. */
  counters: { unread: number; saved: number; /** Admins: chats waiting in the partner shops (src/lib/partner-inbox.ts). */ partnerUnread?: number; /** Admins: ucp.eno.vn leads not yet contacted (src/lib/partner-leads.ts). */ partnerLeads?: number }
  /**
   * Localizer for {en, vi} label pairs — pass the app's tr(). Only called when `vi` exists;
   * vi-less labels (admin chrome, EN-only by convention) render `en` verbatim.
   */
  label: (en: string, vi: string) => string
}

/** Visibility is ROLE-gated, never path-switched (admins see Admin appended on EVERY page). */
const roleOk = (ctx: NavResolveCtx, role: NavRole = 'all') =>
  role === 'all' || (role === 'business' ? ctx.isBusiness : role === 'seller' ? !!ctx.seller : ctx.isAdmin)

// Config item → concrete rail row: resolve the storefront href for THIS seller, localize the
// label (vi absent → EN verbatim, the admin-chrome convention), bind the live badge counters.
const toRail = (it: NavItem, ctx: NavResolveCtx): ResolvedNavItem | null => {
  let href = it.href
  if (it.dynamic === 'storefront') {
    if (!ctx.seller) return null // role-gated already; belt-and-braces so the placeholder href never renders
    /**
     * ⛔ `/{handle}`, WHICH REDIRECTS — ONE PLACE DECIDES THE CANONICAL URL, NOT TWO. Building the
     * subdomain here directly looked right and duplicated a decision that has three guards on it:
     * the seller must not be hidden on this edition, the destination must actually resolve
     * (`/s/<handle>` 404s for a handle that matches a brand slug), and the base host must be a real
     * domain rather than localhost or an IP. A pure resolver cannot run any of them — it has no
     * database and no request — so a shop with a brand-slug handle got a "View storefront" button
     * that led to a 404. Routing through `/[handle]` means the page that owns those checks answers,
     * and the seller lands on the subdomain whenever it is genuinely the right place.
     *
     * ⚠️ IN-APP, SO THE RAIL KEEPS ITS CLIENT-SIDE TRANSITION — the property the 2026-08-07 note
     * below in dashboard-nav.tsx asked for. The cross-origin hop, when there is one, happens at the
     * redirect rather than on the click.
     */
    href = ctx.seller.handle ? `/${ctx.seller.handle}` : `/sellers/${ctx.seller.id}`
  }
  // The teacher row with no profile yet but a saved draft: back into the form, where it reopens (see teacherDraft above).
  const draft = it.requiresTeacher && ctx.hasTeacher !== true ? ctx.teacherDraft ?? null : null
  if (draft) href = '/teachers/join'
  // ⛔ On eno.forum the teacher pages are eno.vn's (the forum 308s them — src/lib/teachers/surface.ts): that row links them
  // there directly, so its <Link> is a plain cross-site navigation, not an in-app one answered by a redirect. Every other
  // row, and every row on eno.vn, keeps its href (teacherSurfaceHref hands back anything that is not a teacher page).
  href = teacherSurfaceHref(href)
  return {
    ...(draft && it.draftHint ? {
      hint: fillTemplate(it.draftHint.vi ? ctx.label(it.draftHint.en, it.draftHint.vi) : it.draftHint.en, it.draftHint.en, { n: String(draft.index), total: String(draft.total) }),
    } : {}),
    href,
    label: it.vi ? ctx.label(it.en, it.vi) : it.en,
    icon: it.icon,
    exact: it.exact,
    external: it.external,
    badge: it.badge === 'unread' ? ctx.counters.unread : it.badge === 'saved' ? ctx.counters.saved : it.badge === 'partnerUnread' ? ctx.counters.partnerUnread : it.badge === 'partnerLeads' ? ctx.counters.partnerLeads : undefined,
    // Saved went grey on 2026-09-30 (O-08) and back to red the same day (owner: "make it red as before").
    badgeTone: it.badge === 'unread' || it.badge === 'saved' || it.badge === 'partnerUnread' || it.badge === 'partnerLeads' ? 'alert' : undefined,
    ...(it.iosAppHidden ? { iosAppHidden: true } : {}),
  }
}

/** Resolve the nav config into renderable groups for the given viewer context. */
export function resolveNavGroups(nav: NavGroup[], ctx: NavResolveCtx): ResolvedNavGroup[] {
  return nav
    .filter((g) => roleOk(ctx, g.role))
    .map((g) => ({
      // Caption tolerates vi-less groups (Admin renders its EN caption verbatim).
      caption: g.vi ? ctx.label(g.en, g.vi) : g.en,
      items: g.items
        // ⚠️ `servicesOnly` IS SEPARATE FROM `requiresVisa`, and that is why all THREE rows go.
        // requiresVisa only ever gated "My e-Visa" — "My Trips" had NO gate at all, and the admin
        // "Visas" row was missed by the first sweep entirely. An explicit edition predicate is
        // checkable by reading the item; inferring it from requiresVisa was not.
        .filter((it) => roleOk(ctx, it.role) && (!it.requiresVisa || ctx.hasVisa) && (!it.requiresTeacher || ctx.hasTeacher === true || !!ctx.teacherDraft) && (!it.servicesOnly || IS_SERVICES))
        .flatMap((it) => { const r = toRail(it, ctx); return r ? [r] : [] }),
    }))
}

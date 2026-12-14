/**
 * VISITS TO EACH PAGE (owner, 2026-12-14: "put visit counter on all pages including the above mentioned ones"; "shown on every page").
 * One browser signal per page opened (components/marketplace/page-visit-ping.tsx) → /api/page-visits → store.ts → table page_visits; the footer
 * shows the number beside the site-wide ones (footer-stats.tsx). This file is what both sides share: which pages count, and what a page is called.
 */
export const PAGE_VISITS_ENDPOINT = '/api/page-visits'

/** An email's link carries ?ref=mail (Reach's first emails): those visits are also counted apart, so an email's clicks can be read. Never shown. */
export const MAIL_REF = 'mail'
export const MAIL_MARK = '#mail'

// Pages behind an account, one person's own business, or with a code in the address: never counted, never shown.
const PRIVATE = /^\/(?:admin|account|appeal|api|auth|classroom|concierge|dashboard|disputes|messages|oauth|onboard|post|reports|saved|signin|unsubscribe)(?:\/|$)|^\/teachers\/(?!join$)|\/edit$/
const SHAPE = /^\/[A-Za-z0-9\-._~%/]{0,180}$/
const LABEL = /^[a-z0-9][a-z0-9-]{0,62}$/

/** Is this page counted at all? The browser asks first, so the address of a private page is not even sent. Null: no; else the path as it is counted. */
export function countedPath(path: unknown): string | null {
  if (typeof path !== 'string' || !SHAPE.test(path) || path.includes('//')) return null
  const p = path.replace(/\/+$/, '') || '/'
  return PRIVATE.test(p) ? null : p
}

/**
 * The page's name in the table: its public path, one for all its languages (the caller passes the path without its language folder), with the
 * subdomain in front on any site but eno.vn itself ("ucp:/", "jhouse:/"). Null: a page that is not counted.
 */
export function visitKey(host: string | null | undefined, baseHost: string, path: unknown): string | null {
  const p = countedPath(path)
  if (!p || !host || !baseHost) return null
  const h = host.toLowerCase().replace(/:(?:80|443)$/, '')
  if (h === baseHost || h === `www.${baseHost}`) return p
  const label = h.endsWith(`.${baseHost}`) ? h.slice(0, -baseHost.length - 1) : ''
  return LABEL.test(label) ? `${label}:${p}` : null
}

/**
 * BROWSERS GA MUST NOT COUNT (2026-12-10). CLIENT-SAFE.
 *
 * Measured in GA4 property 553789942, the 28 days to 2026-12-09: staff browsers made most of what GA saw — the home page's
 * 4,689 views came from 112 users, every /admin page was in the top 30, 173 "eno.forum / referral" sessions came from ONE
 * user — and a local preview sent 17 page views as host `localhost` (plus a `localhost:3010` referral). GA only ever sees
 * visitors who said yes to Analytics, roughly one in ten of Search Console's clicks, so a handful of staff browsers decide
 * what its reports say. GA's own "internal traffic" filter keys on an IP address, which the team does not have.
 *
 * Two cases, checked in the browser before gtag.js is loaded (src/components/marketplace/analytics-tags.tsx), in GA's kill
 * switch for a gtag.js already running in the tab (src/lib/consent-runtime.ts applyConsentMode), and before any event is
 * pushed (src/lib/analytics.ts ga()):
 *  · a host that is not the site — a local preview runs the PRODUCTION bundle, so only the address tells it apart. The host
 *    is fixed here, not read from NEXT_PUBLIC_APP_URL: a preview built with a localhost app URL would count itself as the site;
 *  · a staff browser — marked by markStaffBrowser() when an admin page renders for a signed-in admin
 *    (src/app/[lang]/admin/layout.tsx → <StaffBrowserMark/>). The mark stays in that browser, so the admin's own browsing of
 *    the public site afterwards is not counted either. Clearing site data removes it; the next admin page sets it again.
 *    ⚠️ ONE ORIGIN ONLY: localStorage is per host, and admin pages live on eno.vn alone, so a staff visit to teacher.eno.vn or a
 *    `<shop>.eno.vn` storefront is still counted. A cookie on `.eno.vn` would cover them, and /privacy names every cookie the
 *    site sets — that is a legal-copy change, not made here.
 */

const STAFF_KEY = 'eno-staff'

/** The marketplace's own host. eno.forum is the Reach app since 2026-11-26 and builds none of this. */
const SITE_HOST = 'eno.vn'

/** The site itself or one of its subdomains (www, teacher., alex., ucp., every storefront `<shop>.eno.vn`). */
export function isProductionHost(host: string, base: string = SITE_HOST): boolean {
  const h = host.toLowerCase().replace(/\.$/, '')
  return h === base || h.endsWith(`.${base}`)
}

export function markStaffBrowser(): void {
  try {
    localStorage.setItem(STAFF_KEY, '1')
  } catch {
    /* storage blocked: this browser stays counted */
  }
}

export function isStaffBrowser(): boolean {
  try {
    return localStorage.getItem(STAFF_KEY) === '1'
  } catch {
    return false
  }
}

/** True when this browser's visits must not reach GA. */
export function analyticsExcluded(): boolean {
  if (typeof window === 'undefined') return true
  return !isProductionHost(window.location.hostname) || isStaffBrowser()
}

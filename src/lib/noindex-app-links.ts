/**
 * THE `rel` FOR A SAME-SITE LINK INTO ONE OF THE APP'S NOINDEX PAGES (Bing Webmaster Tools, 2026-12-08).
 *
 * /post, /saved, /signin, /messages, /dashboard… are noindex on purpose (robots.txt explains why they are not disallowed).
 * Bing still listed them as "important pages using meta robots tag that need review", because sitewide links it followed
 * led there. The header's Sign in, the bottom bar and its Saved already said `nofollow`; this is the one rule for the rest.
 *
 * /disputes is not in that list of noindex pages: robots.txt disallows it, and the footer of every page linked it followed
 * (Search Console "Blocked by robots.txt", 2026-12-28).
 *
 * ⛔ SAME-SITE PATHS ONLY: an absolute URL (a cross-site link to eno.forum, a partner, a shop) always gets `undefined` here,
 * so this can never add nofollow to a cross-site link (src/lib/cross-site-links.test.ts bans that in the footer's source).
 */
const NOINDEX_APP_PATHS = ['/post', '/saved', '/signin', '/messages', '/dashboard', '/onboard', '/account', '/disputes'] as const

export function appPageRel(href: string): 'nofollow' | undefined {
  if (!href.startsWith('/') || href.startsWith('//')) return undefined
  const path = href.split(/[?#]/, 1)[0]
  return NOINDEX_APP_PATHS.some((p) => path === p || path.startsWith(`${p}/`)) ? 'nofollow' : undefined
}

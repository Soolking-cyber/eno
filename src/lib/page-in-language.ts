import { hreflangOf, pathInLanguage } from '@/lib/lang-pinned'

/**
 * THE ADDRESS OF THE OPEN PAGE IN `lang`, for the language picker (owner, 2026-12-28: a pick on a listing stayed on the plain address).
 * First what the page's own head declares (`<link rel="alternate" hreflang>`, the set Google reads): only the head knows a guide's
 * Vietnamese address, which has another name (/guides/x ↔ /huong-dan/y). Then the path rule (pathInLanguage). The path itself when the
 * page has no address in that language.
 * ⛔ THE HEAD COUNTS ONLY WHEN IT NAMES THIS PAGE: after a soft navigation, or under a page opened over another, it can still be the
 * previous page's. Every page with languages lists itself.
 * Paths only, so a preview host stays on itself. Browser only; call it on the tap.
 */
export function pageInLanguage(lang: string): string {
  const here = window.location.pathname
  const declared = new Map<string, string>()
  for (const link of document.querySelectorAll<HTMLLinkElement>('link[rel="alternate"][hreflang]')) {
    try { declared.set(link.hreflang.toLowerCase(), new URL(link.href).pathname) } catch { /* not an address */ }
  }
  if ([...declared.values()].includes(here)) {
    const to = declared.get(hreflangOf(lang).toLowerCase()) ?? declared.get(lang.toLowerCase())
    if (to) return to
  }
  return pathInLanguage(here, lang)
}

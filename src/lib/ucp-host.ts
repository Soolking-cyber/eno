import { storefrontBaseHost } from '@/lib/storefront-host'
import { LIVE_FOLDERS, folderOf, type FolderLang } from '@/lib/lang-pinned'

/**
 * ucp.<base> — "eno for business", the page that sells eno to Vietnamese shops as the way AI assistants find them (owner,
 * 2026-12-09: "drop it under ucp.eno.vn"). Import-light: the proxy (edge) and the page both read it.
 *
 * The host serves ONE page in every language, at one address each: `/` (English, or Vietnamese for a Vietnamese browser —
 * it negotiates like any eno.vn plain path), `/vi` (Vietnamese for everyone) and `/<folder>` for the 21 language folders
 * (lang-pinned.ts LIVE_FOLDERS). Every other page path is the apex's and 301s there, as teacher.<base> does; `/api/*` passes.
 * `eno.vn/ucp` 308s here, so the page has one home. The route itself is src/app/[lang]/ucp.
 */
export const UCP_SUBDOMAIN = 'ucp'
/** The internal route the host's pages render (src/app/[lang]/ucp). */
export const UCP_ROUTE = '/ucp'

export function ucpHost(appUrl: string | null | undefined): string {
  const base = storefrontBaseHost(appUrl)
  return base ? `${UCP_SUBDOMAIN}.${base}` : ''
}

/**
 * This build's ucp host (ucp.eno.vn on eno.vn), from the same base the layout uses (NEXT_PUBLIC_APP_URL, else eno.vn). The page
 * there is light only (owner, 2026-12-10): theme-context.tsx and the pre-paint script in [lang]/layout.tsx both read this, so
 * they never disagree. `UCP_HOST_JS` is it as a JS string literal for that script.
 */
export const UCP_HOST = ucpHost(process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn')
export const UCP_HOST_JS = JSON.stringify(UCP_HOST)

/** Is this Host header the ucp host? Port and case ignored. */
export function isUcpHost(hostHeader: string | null | undefined, appUrl: string | null | undefined): boolean {
  const want = ucpHost(appUrl)
  if (!want || !hostHeader) return false
  return hostHeader.toLowerCase().replace(/:\d+$/, '') === want
}

/** https://ucp.<base>, or '' when the build has no app URL. */
export function ucpOrigin(appUrl: string | null | undefined): string {
  const host = ucpHost(appUrl)
  if (!host || !appUrl) return ''
  try { return `${new URL(appUrl).protocol}//${host}` } catch { return '' }
}

/** The page's path in a language: '/' (English), '/vi', '/<folder>'. */
export function ucpPath(lang: string): string {
  if (lang === 'vi') return '/vi'
  const folder = LIVE_FOLDERS.find((l) => l === lang || folderOf(l) === lang)
  return folder ? `/${folderOf(folder)}` : '/'
}

/** The page's absolute URL in a language (canonical, hreflang, sitemap). Falls back to the path alone. */
export function ucpUrl(lang: string, appUrl: string | null | undefined = process.env.NEXT_PUBLIC_APP_URL): string {
  const origin = ucpOrigin(appUrl)
  const p = ucpPath(lang)
  return origin ? (p === '/' ? `${origin}/` : `${origin}${p}`) : p
}

/**
 * What the proxy does with a GET/HEAD page path on the ucp host: render the page in a language (`variant`: 'vi', a folder
 * segment, or null = negotiate en|vi), or send it to the apex. `/en` is the English page's other spelling: back to `/`.
 */
export type UcpRoute = { render: 'negotiate' | 'vi' | FolderLang } | { home: true } | { apex: true }
export function ucpRoute(pathname: string): UcpRoute {
  const p = pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname
  if (p === '/') return { render: 'negotiate' }
  if (p === '/vi') return { render: 'vi' }
  if (p === '/en') return { home: true }
  const seg = p.slice(1)
  const folder = LIVE_FOLDERS.find((l) => folderOf(l) === seg)
  return folder ? { render: folder } : { apex: true }
}

/** Client only: is this document served on the ucp host? (Nothing here can sign in: cookies are host-scoped.) */
export function onUcpHost(): boolean {
  try { return typeof window !== 'undefined' && isUcpHost(window.location.host, process.env.NEXT_PUBLIC_APP_URL) } catch { return false }
}

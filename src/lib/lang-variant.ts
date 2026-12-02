import { LANGS, matchLanguageTag, type Language } from '@/lib/i18n/langs'
import { VI_PILOT, folderOf, type ViPilot } from '@/lib/lang-pinned'

/**
 * WHICH SERVER-RENDERED LANGUAGE A REQUEST GETS — the one decision behind Vietnamese-first HTML.
 *
 * Owner, 2026-09-17: "it should read browser language first then render html — vietnamese should see
 * fast load too just as english speakers". Until then every HTML response was English and Vietnamese
 * arrived only after hydration (measured: 4–6 s on a throttled phone, and a layout shift as it
 * swapped). src/proxy.ts calls this for every page request and rewrites into the hidden `[lang]`
 * segment, so the public URL never changes while the ISR cache holds one copy per variant.
 *
 * ⚠️ TWO VARIANTS, ELEVEN LANGUAGES. Only English and Vietnamese are hand-authored, so only they are
 * rendered on the server. The nine machine-translated languages get the ENGLISH variant and the client
 * swaps them exactly as before — rendering them server-side would need the MT cache at render time.
 *
 * ⛔ IT MUST AGREE WITH THE CLIENT, OR THE PAGE SWAPS ANYWAY. language-context.tsx decides the same way:
 * an explicit choice (the `lang` cookie it writes on every change) wins, otherwise the FIRST supported
 * language in the browser's preference order, otherwise English. "First supported" is the rule, not
 * "first Vietnamese": `zh-CN, vi;q=0.5` is a Chinese visitor who reads Vietnamese second, and the
 * client shows them Chinese — so the server must pick English (the zh fallback), not Vietnamese.
 */
export type LangVariant = 'en' | 'vi'
export const LANG_VARIANTS: readonly LangVariant[] = ['en', 'vi']
export const LANG_COOKIE = 'lang'

/** Map a BCP-47 tag to a supported language — same rules as the client's matchLanguage(). */
export function matchSupportedLanguage(raw: string): Language | null {
  return matchLanguageTag(raw, LANGS)
}

/**
 * Accept-Language in preference order: q-value descending, header order breaking ties (a stable sort),
 * `q=0` dropped because it means "not acceptable".
 */
export function acceptLanguageOrder(header: string | null | undefined): string[] {
  if (!header) return []
  return header
    .split(',')
    .map((part, i) => {
      const [tag, ...params] = part.trim().split(';')
      const q = params.map((p) => p.trim()).find((p) => p.startsWith('q='))
      const qv = q ? Number(q.slice(2)) : 1
      return { tag: tag.trim(), q: Number.isFinite(qv) ? qv : 0, i }
    })
    .filter((x) => x.tag && x.tag !== '*' && x.q > 0)
    .sort((a, b) => b.q - a.q || a.i - b.i)
    .map((x) => x.tag)
}

export function langVariantFor(cookie: string | null | undefined, acceptLanguage: string | null | undefined): LangVariant {
  // An explicit or previously-detected choice. Any SUPPORTED code counts — a `ko` cookie is a Korean
  // reader, served English and swapped client-side — but garbage falls through to the header rather
  // than silently pinning English.
  if (cookie && (LANGS as string[]).includes(cookie)) return cookie === 'vi' ? 'vi' : 'en'
  for (const tag of acceptLanguageOrder(acceptLanguage)) {
    const hit = matchSupportedLanguage(tag)
    if (hit) return hit === 'vi' ? 'vi' : 'en'
  }
  return 'en'
}

/**
 * ⛔ THE PUBLIC PATH, WHICHEVER SIDE OF THE REWRITE READ IT. src/proxy.ts serves the public `/` from
 * `/<variant>` and every other public path P from `/<variant>P`, so a prerendered or ISR render (no
 * request, so no public URL) sees `usePathname() === '/en'` while the browser sees `/`. An href built
 * from the raw value ships `/en?category=…` in the cached HTML, React does not patch an attribute on
 * hydration, and the proxy 404s every public `/en…` (measured 2026-09-29: the home build's en.html
 * carried `href="/en?category=jobs"`). Stripping the variant gives both sides the same public path —
 * header.tsx's `hydrated` note is the same trap. A public `/en…` never renders a page that links: it
 * is the 404.
 */
// ⚠️ AND EVERY LIVE LANGUAGE FOLDER (src/lib/lang-pinned.ts LIVE_FOLDERS): `/ko/c/x` is both the public URL and the internal
// render path, so it strips to `/c/x` on both sides — as `/vi/c/x` already does. ONLY THE LIVE ONES, so with none live this
// is exactly the old rule (a public `/ko` that 404s is not read as the home page by the nav). Lower case, a folder's spelling.
const prefixOf = (lists: ViPilot) => new RegExp(`^/(?:${[...LANG_VARIANTS, ...(lists.folders ?? []).map(folderOf)].join('|')})(?=/|$)`)
const VARIANT_PREFIX = prefixOf(VI_PILOT)
export function publicPathname(pathname: string, lists: ViPilot = VI_PILOT): string {
  return pathname.replace(lists === VI_PILOT ? VARIANT_PREFIX : prefixOf(lists), '') || '/'
}

/** The server variant a client-side language maps to — used to decide whether a switch needs a reload. */
export function variantOfLanguage(lang: Language): LangVariant {
  return lang === 'vi' ? 'vi' : 'en'
}

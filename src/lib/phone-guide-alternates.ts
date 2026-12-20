/**
 * The hreflang set of a hand-written phone guide (phone-guides.ts).
 * ⛔ KEPT OUT OF phone-guides.ts ON PURPOSE: next.config.ts loads phone-guides.ts (root-segments.ts → handle-format.ts) with its own
 * loader before the tsconfig `@/` aliases exist, and lang-pinned.ts imports through them, so importing it there fails the build
 * ("Cannot find module './src/lib/edition'", deploy of 2026-12-15). tsc, eslint and vitest all pass on it; next-config-chain.test.ts
 * is the check.
 */
import { PHONE_GUIDES, phoneGuidePair } from '@/lib/phone-guides'
import { VI_PILOT, folderPath, hreflangOf, indexedFolderTwins, type ViPilot } from '@/lib/lang-pinned'

/**
 * Canonical + reciprocal hreflang for one guide, so a page file cannot get the pair wrong.
 *
 * ⛔ `x-default` POINTS AT THE ENGLISH ARTICLE, deliberately. It is what Google serves a searcher
 * whose language matches neither tag, and leaving it out lets Google pick — which on a .vn domain
 * means the Vietnamese page for everyone. ⚠️ The alternates must be RECIPROCAL: a one-way pair is
 * ignored outright, which is why both sides read from this one function.
 *
 * ⛔ ONE SET FOR THE WHOLE SUBJECT (2026-12-15, step 2 of the phone-guides plan): the English article, its Vietnamese pair, and
 * each language-folder copy of the English Google may index (lang-pinned.ts indexedFolderTwins: a folder in INDEXED_FOLDERS whose
 * translation is complete; a copy that answers 307 to English, or that is `noindex` in a folder outside INDEXED_FOLDERS, is not
 * named), then `x-default`. The English page, the Vietnamese page and every indexed folder copy declare this
 * same set (a folder copy's head takes it and sets its own canonical: phone-guide.tsx; a `noindex` copy declares none: folderIndexing). With no folder copy live — every guide
 * today — it is exactly the three entries it always was.
 */
export function phoneGuideAlternates(slug: string, lists: ViPilot = VI_PILOT): { canonical: string; languages?: Record<string, string> } {
  const self = PHONE_GUIDES.find((g) => g.slug === slug)
  const pair = phoneGuidePair(slug)
  if (!self || !pair) return { canonical: `/${slug}` }
  const en = self.lang === 'en' ? self.slug : pair.slug
  const vi = self.lang === 'vi' ? self.slug : pair.slug
  const folders = indexedFolderTwins(`/${en}`, lists)
  return {
    canonical: `/${slug}`,
    languages: { en: `/${en}`, 'vi-VN': `/${vi}`, ...Object.fromEntries(folders.map((f) => [hreflangOf(f), folderPath(f, `/${en}`)])), 'x-default': `/${en}` },
  }
}

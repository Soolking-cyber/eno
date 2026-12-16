import { FIXED_LANG } from '@/lib/lang-pinned'

/**
 * ⛔ ON A VIETNAMESE GUIDE, A LINK TO AN ENGLISH PAGE THAT HAS A VIETNAMESE PAIR GOES TO THE PAIR (owner, 2026-12-16: "yes").
 *
 * Reach translates a guide's links as they are, except `/guides/<slug>` → `/huong-dan/<twin>` (its `relink`), and refuses a translation
 * whose addresses differ from the English. So 43 Vietnamese guides (69 links, measured 2026-12-16) sent a Vietnamese reader to the English
 * Saigon rental, eSIM and second-hand furniture pages, whose Vietnamese pairs are on eno.vn (lang-pinned.ts FIXED_LANG: the Hanoi rental
 * guide linked /motorbike-rental-ho-chi-minh-city where its earlier Vietnamese text linked /thue-xe-may-tphcm).
 *
 * - Only a root page FIXED_LANG names as English with a `pair`; every other address is returned as it is.
 * - A link the text marks as English stays: its words say "tiếng Anh" ("[hướng dẫn thuê xe máy bằng tiếng Anh](…)"), or the text right
 *   after it opens with a bracket that does ("… (tiếng Anh)", "(bản tiếng Anh)"). 8 of the 69 are written so.
 * - The #section is dropped: the pair's sections have ids of their own, and a missing one lands at the top anyway.
 */
const SAYS_ENGLISH = /tiếng anh/iu
const ENGLISH_AFTER = /^\s*\([^)]*tiếng anh[^)]*\)/iu

export function viPairHref(href: string, label: string, after: string): string {
  const m = /^\/([a-z0-9]+(?:-[a-z0-9]+)*)(?:#[^?]*)?$/.exec(href)
  if (!m || !Object.hasOwn(FIXED_LANG, m[1])) return href
  const e = FIXED_LANG[m[1]]
  if (e.lang !== 'en' || !e.pair) return href
  if (SAYS_ENGLISH.test(label.normalize('NFC')) || ENGLISH_AFTER.test(after.normalize('NFC'))) return href
  return `/${e.pair}`
}

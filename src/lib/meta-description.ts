import { DESCRIPTION_MAX_PX, TITLE_MAX_PX, descriptionPx, titlePx } from './serp-width'

/**
 * A META DESCRIPTION LONG ENOUGH TO SAY WHAT THE PAGE IS (Bing Webmaster Tools, 2026-11-20: "Meta descriptions on many of
 * your pages are too short" — 21 pages, from a 28-character seller page to ~90-character category pages; owner "yes").
 * The page's own words come first; then the given facts, in order, only until the text reaches `min` — an extra that would
 * pass `max` (search engines show ~150–160 characters) is skipped whole, never cut mid-sentence; only a lead that is itself
 * too long is cut, at a word. Nothing is invented here: every extra is a fact the caller already shows on the page.
 */
export function fillDescription(lead: string, extras: readonly (string | null | undefined | false)[], opts: { min?: number; max?: number } = {}): string {
  const min = opts.min ?? 120
  // 155, not 160 (Seobility, 2026-11-23: listing descriptions cut at ~160 characters measured ~1030 px against the ~1000 px a
  // result shows, ~6.4 px a character). Bing's floor (`min`) is unchanged, so callers keep their extras short enough to reach it.
  const max = opts.max ?? 155
  let s = lead.replace(/\s+/g, ' ').trim()
  for (const raw of extras) {
    if (s.length >= min) break
    const e = (raw || '').replace(/\s+/g, ' ').trim()
    if (!e) continue
    const next = !s ? e : `${s}${/[.!?…:]$/.test(s) ? ' ' : '. '}${e}`
    if (fitsDescription(next, max) || !s) s = next
  }
  return clipDescription(s, max)
}

/**
 * ⛔ CHARACTERS AND PIXELS BOTH (Seobility crawl 3, 2026-11-24): 136 listing titles within 60 characters still measured past
 * 580 px — capitals, "Đ", "—" are wide — and 85 descriptions within 155 characters past 1,000 px. A title or description
 * fits when it is within the caller's character limit AND within the result's width (serp-width.ts, Seobility's own measure).
 * The pixel test only ever makes a limit stricter.
 */
export function fitsTitle(s: string, max = 60): boolean {
  return s.length <= max && titlePx(s) <= TITLE_MAX_PX
}
export function fitsDescription(s: string, max = 155): boolean {
  return s.length <= max && descriptionPx(s) <= DESCRIPTION_MAX_PX
}

/** clip() to `max` characters, then a word at a time shorter until `width(s)` is within `maxPx`. */
function clipToWidth(s: string, max: number, width: (t: string) => number, maxPx: number): string {
  let out = clip(s, max)
  for (let m = Math.min(max, out.length); width(out) > maxPx && m > 12; m--) out = clip(s, m)
  return out
}
/** A title cut at a word to fit `max` characters and, by default, the result's width (`maxPx`). */
export function clipTitle(s: string, max = 60, maxPx = TITLE_MAX_PX): string {
  return clipToWidth(s, max, titlePx, maxPx)
}
/** A description cut at a word to fit `max` characters and the result's width. */
export function clipDescription(s: string, max = 155): string {
  return clipToWidth(s, max, descriptionPx, DESCRIPTION_MAX_PX)
}

/**
 * A description that fits (fitsDescription), cut after a sentence where it can be: the longest run of its own whole
 * sentences that fits and is still as long as fillDescription's floor (120 characters, Bing's "too short"), otherwise
 * clipDescription's cut at a word — never shorter than that cut would be by much (gate review, 2026-11-25: a 72-character
 * first sentence must not replace a ~150-character clip). Seobility crawl 4 (2026-11-25): 29 hand-written guide
 * descriptions at 1,006–1,591 px of 1,000.
 * A sentence ends at ".", "!" or "?" followed by a space and a capital or digit (or the end), and not after an abbreviation
 * or a single letter: "TP.HCM", "2.5", "TP. Hồ Chí Minh", "Q. 1", "e.g. this" are not ends (gate review).
 * ⚠️ Scanned, not a lookbehind regex (the marketplace build refuses those).
 */
const SENTENCE_MIN = 120
const NOT_AN_END = new Set(['tp', 'q', 'p', 'tx', 'st', 'mr', 'mrs', 'ms', 'dr', 'no', 'vs', 'e.g', 'i.e', 'etc', 'approx'])
function endsSentence(s: string, i: number): boolean {
  if (!'.!?'.includes(s[i])) return false
  if (i + 1 < s.length) {
    if (!/\s/.test(s[i + 1])) return false
    const next = s.slice(i + 1).trimStart()[0]
    if (next && !(/[0-9"“(]/.test(next) || next !== next.toLowerCase())) return false
  }
  if (s[i] !== '.') return true
  // The word before the stop, without an opening bracket or quote: "(TP. Hồ Chí Minh)" is not an end.
  const word = s.slice(s.lastIndexOf(' ', i - 1) + 1, i).toLowerCase().replace(/^[("“‘'[]+/, '')
  return word.length > 1 && !NOT_AN_END.has(word)
}
export function sentenceDescription(s: string, max = 155): string {
  if (fitsDescription(s, max)) return s
  let best = ''
  for (let i = 0; i < s.length; i++) {
    if (!endsSentence(s, i)) continue
    const cut = s.slice(0, i + 1)
    if (!fitsDescription(cut, max)) break
    best = cut
  }
  return best.length >= SENTENCE_MIN ? best : clipDescription(s, max)
}

/** At most `max` characters, cut at the last word boundary and closed with "…". */
export function clip(s: string, max = 160): string {
  if (s.length <= max) return s
  const cut = s.slice(0, max - 1)
  const at = cut.lastIndexOf(' ')
  return `${(at > max * 0.6 ? cut.slice(0, at) : cut).replace(/[\s,;:·—-]+$/, '')}…`
}

/**
 * A page title with the site's name only when it fits (Bing, 2026-11-20: "Title too long" — a 79-character guide title):
 * "<title> | <site>" while that is at most `max` characters, otherwise the title alone (itself cut at a word if longer).
 */
export function titleWithSite(title: string, siteName: string, max = 70): string {
  const full = `${title} | ${siteName}`
  return fitsTitle(full, max) ? full : clipTitle(title, max)
}

/**
 * A listing's <title>: "<title> — <price> | <site>" within `max` characters (Seobility, 2026-11-23: imported titles measured
 * 953–1045 px against the ~580 px a result shows, ~60 characters). The site's name goes first, then the title is cut at a word;
 * the price is never cut. ⚠️ A tail too long to share the line — a salary in words ("Competitive salary based on experience
 * and qualifications", 55 characters) or a long range ("15.000.000 – 25.000.000 đ / tháng") — is DROPPED, not kept: it left the
 * title a stump at 76 characters ("Science Teacher… — Competitive salary …", Bing site scan 2026-11-27), and a title that says
 * nothing is worse than one without its price. The description still leads with the price or salary.
 */
export function titleWithPrice(title: string, price: string, siteName: string, max = 60, shop?: string): string {
  const tail = price ? ` — ${price}` : ''
  /**
   * ⛔ AN OFFICIAL PARTNER'S LISTING NAMES ITS SHOP IN PLACE OF THE SITE (owner 2026-11-30, "shop name ok"): two shops list the same
   * phone at the same price ("iPhone 18 Pro 512GB — 44,490,000 đ | eno.vn" twice, Seobility duplicate titles + identical anchors), and
   * the shop is the useful word ("… · CellphoneS"). The shop takes the site name's place, never the price's; a title too long for
   * both is cut first (the same floor as below); a shop that still does not fit falls back to the rule without it.
   */
  const shopName = shop?.replace(/\s+/g, ' ').trim()
  if (shopName) {
    const withShop = `${tail} · ${shopName}`
    if (fitsTitle(`${title}${withShop}`, max)) return `${title}${withShop}`
    // ⛔ THE PRODUCT'S OWN WORDS COME BEFORE THE SHOP (commit gate, opus): a whole "title — price" is kept rather than cut to fit the shop,
    // or one shop's "… Deep Blue" and "… Cosmic Orange" at one price would both end "iPhone 17 Pro Max 256GB…". The shop goes on a title
    // that was going to be cut anyway.
    // A title that fits whole with its price keeps the rule below ("| site" when it fits too).
    if (!fitsTitle(`${title}${tail}`, max)) {
      const clipped = `${clipTitle(title, Math.max(24, max - withShop.length), Math.max(200, TITLE_MAX_PX - titlePx(withShop)))}${withShop}`
      if (fitsTitle(clipped, max)) return clipped
    }
  }
  const withSite = `${title}${tail} | ${siteName}`
  if (fitsTitle(withSite, max)) return withSite
  if (fitsTitle(`${title}${tail}`, max)) return `${title}${tail}`
  // The title gets what the price leaves, in characters and in pixels — never under 24 characters / 200 px (the note above).
  const shared = `${clipTitle(title, Math.max(24, max - tail.length), Math.max(200, TITLE_MAX_PX - titlePx(tail)))}${tail}`
  return fitsTitle(shared, max) ? shared : titleWithSite(title, siteName, max)
}

/**
 * A shop's <title>: "<name> — listings on <site>" (Seobility, 2026-11-23: "CellphoneS | eno.vn" measured under the ~200 px a title
 * needs to say what the page is). A name too long for the phrase keeps the old "<name> | <site>" rule (titleWithSite).
 */
export function shopTitle(name: string, siteName: string, lang: string | undefined, max = 60): string {
  const full = `${name} — ${lang === 'vi' ? 'tin đăng trên' : 'listings on'} ${siteName}`
  return fitsTitle(full, max) ? full : titleWithSite(name, siteName, max)
}

/**
 * The first of `candidates` (longest first: the whole title, then shorter forms of it) that fits `max`, else the last
 * (Seobility, 2026-11-23: "Apartments & Houses for Rent in Binh Thanh District, HCMC | eno.vn" measured 621 px against ~580).
 * Whole words dropped, never a word cut.
 */
export function firstThatFits(candidates: readonly string[], max = 60): string {
  return candidates.find((c) => fitsTitle(c, max)) ?? candidates[candidates.length - 1]
}

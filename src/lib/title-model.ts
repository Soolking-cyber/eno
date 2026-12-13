/**
 * THE BRAND AND MODEL A PHONE, LAPTOP OR WATCH TITLE NAMES, for a listing that was filed without them (2026-12-14: 604 of 1,523
 * phones, 167 laptops and 294 watches had no model, so the model filter and the price pages could not see them).
 *
 * ⛔ A TABLE OF KNOWN LINES, NEVER A GUESS: a title that names none of them returns null and the listing stays as it is. Each rule
 * needs the maker's own line AND a number or word that ends a model, so "HP laptop" or "Samsung phone" is null, not "HP".
 * ⛔ NOT THE DEVICE, NOT A MODEL: a spare screen, a case or a keyboard names the device it fits (NOT_DEVICE).
 * ⚠️ SPELLED AS THE CATALOGUE ALREADY SPELLS IT, because the filter matches the string: the brand is left out ("Find N6",
 * "Watch GT 5 Pro", "Xperia 1 VII"), and stays only where the model is a bare number ("Xiaomi 15" → "Honor 400").
 * `modelFor` (feed-model.ts) answers first where it knows the line, so the two can never spell one product twice.
 * ⚠️ 4G/5G, sizes and storage are left out: the catalogue files "Reno15 5G" as "Reno15".
 */
import { modelFor } from './feed-model'

export type TitleModel = { brandSlug: string; model: string }

/** ⚠️ NO `\b`: to JavaScript "ố" is no letter, so `\bốp` never matched a Vietnamese case. The edges are spelled out (and no
 *  lookbehind: it fails the build). */
const NOT_DEVICE = /(^|[^\p{L}\p{N}])(screen model|spare|replacement|keyboard|case|cover|protector|charger|cable|strap only|dock|stand|(?:battery|strap|band|glass|film|screen) for|fits|for iphone|for ipad|for galaxy|ốp|bao da|bàn phím|cáp|sạc|dán|cường lực)(?=[^\p{L}\p{N}]|$)/iu
/** …and words that mean an accessory only when they come BEFORE the device: "Dây đeo Garmin Forerunner 265", while "Galaxy Watch
 *  Ultra, orange strap" is the watch. */
const ACCESSORY_FIRST = /(^|[^\p{L}\p{N}])(straps?|battery|screen|lens|glass|dây|quai|kính|màn hình|pin|vỏ|linh kiện|hộp)(?=[^\p{L}\p{N}]|$)/iu

const UNREAD_TIER = /^(\+|\s?[gt]b\b|\s+(pro|max|plus|ultra|fe|lite|mini|flip|fold|neo|turbo)\b)/i

/** "pro max" → "Pro Max", "fe" → "FE", "x9d" → "X9d" (a code keeps its capital and its small suffix). */
const word = (w: string): string =>
  /^(fe|se|xl|ii|iii|iv|vi|vii|viii|oled|xps|loq|rog|tuf|s)$/i.test(w) ? w.toUpperCase()
  : /^[a-z]{1,2}\d+[a-z]?$/i.test(w) ? w.replace(/^[a-z]+/i, (a) => a.toUpperCase()).replace(/[A-Z]$/, (z) => z.toLowerCase())
  : /^\d/.test(w) ? w
  : w.charAt(0).toUpperCase() + w.slice(1).toLowerCase()
const tidy = (s: string): string => s.replace(/[\s-]+/g, ' ').trim().split(' ').map(word).join(' ')

type Rule = { subs: 'phone' | 'laptop' | 'watch'; re: RegExp; brand: string; name: (m: RegExpMatchArray) => string }
const r = (subs: Rule['subs'], brand: string, re: RegExp, name: (m: RegExpMatchArray) => string): Rule => ({ subs, brand, re, name })
const opt = (s: string | undefined, sep = ' ') => (s ? `${sep}${tidy(s)}` : '')

/** First match wins: the longer line before the shorter one it contains. */
const RULES: readonly Rule[] = [
  // ── phones and tablets ──
  r('phone', 'samsung', /\bsamsung\s+(?:galaxy\s+)?tab\s+([as]\d{1,2})(\s?\+|\s+(?:fe|lite|plus|ultra)\b)?(?![a-z0-9])/i, (m) => `Galaxy Tab ${m[1].toUpperCase()}${m[2]?.trim() === '+' ? ' Plus' : opt(m[2])}`),
  r('phone', 'xiaomi', /\bredmi\s+(pad\s+\d|a\d{1,2})(\s+pro)?\b/i, (m) => `Redmi ${tidy(m[1])}${opt(m[2])}`),
  r('phone', 'xiaomi', /\bpoco\s+([a-z]\d{1,2})(\s+(?:pro|ultra))?\b/i, (m) => `Poco ${m[1].toUpperCase()}${opt(m[2])}`),
  r('phone', 'xiaomi', /\bxiaomi\s+pad\s+(\d)(\s+(?:pro|ultra))?\b/i, (m) => `Pad ${m[1]}${opt(m[2])}`),
  r('phone', 'oppo', /\boppo\b.*?\breno\s?(\d{1,2})(\s+(?:pro|f))?\b/i, (m) => `Reno${m[1]}${opt(m[2])}`),
  r('phone', 'oppo', /\boppo\b.*?\bfind\s+([nx]\d{1,2})(\s+(?:ultra|pro|flip|fold|s))?\b/i, (m) => `Find ${m[1].toUpperCase()}${opt(m[2])}`),
  r('phone', 'oppo', /\boppo\b.*?\b(a\d{1,2}[a-z]?)(\s+(?:pro|x))?\b/i, (m) => `${tidy(m[1])}${opt(m[2])}`),
  r('phone', 'honor', /\bhonor\s+(pad\s+x?\d{1,2}[a-z]?|x\d{1,2}[a-z]?)(\s+(?:pro|plus))?\b/i, (m) => `${tidy(m[1])}${opt(m[2])}`),
  r('phone', 'honor', /\bhonor\s+(\d{2,3})(?!\s?[gt]b|\d)(\s+(?:pro|lite))?\b/i, (m) => `Honor ${m[1]}${opt(m[2])}`),
  r('phone', 'sony', /\bxperia\s+(1|5|10)\s+(ii|iii|iv|v|vi|vii|viii)\b/i, (m) => `Xperia ${m[1]} ${m[2].toUpperCase()}`),
  r('phone', 'huawei', /\bhuawei\s+matepad\s+(12)\s+x\b/i, () => 'MatePad 12 X'),
  r('phone', 'vivo', /\bvivo\s+([vxy]\d{2,3}[a-z]?)(\s+(?:lite|pro|plus|ultra|fe))?\b/i, (m) => `${tidy(m[1])}${opt(m[2])}`),
  r('phone', 'nubia', /\bnubia\s+air\b/i, () => 'Nubia Air'),
  r('phone', 'realme', /\brealme\s+(?![45]g\b)(\d{1,2}[a-z]?)(\s+(?:pro|t))?\b(?!\s?[gt]b)/i, (m) => `Realme ${m[1]}${opt(m[2])}`),
  r('phone', 'tecno', /\btecno\s+(camon|spark|pova\s+curve)\s+(\d{1,2})(\s+pro)?\b/i, (m) => `${tidy(m[1])} ${m[2]}${opt(m[3])}`),
  r('phone', 'tcl', /\btcl\s+(\d{2,3})(\s?se|\s+nxtpaper)?\b(?!\s?[gt]b)/i, (m) => `TCL ${m[1]}${/se/i.test(m[2] ?? '') ? ' SE' : m[2] ? ' NXTPAPER' : ''}`),
  r('phone', 'itel', /\bitel\s+(it\d{4}|p\d{2})(\s+plus)?\b/i, (m) => `${/^it/i.test(m[1]) ? m[1].toLowerCase() : m[1].toUpperCase()}${opt(m[2])}`),
  r('phone', 'lenovo', /\blenovo\s+idea\s+tab(\s+pro)?\b/i, (m) => `Idea Tab${opt(m[1])}`),

  // ── laptops and desktops ──
  r('laptop', 'apple', /\bmacbook\s+neo\b/i, () => 'MacBook Neo'),
  r('laptop', 'apple', /\bmac\s+mini\s+(m\d)(\s+pro)?\b/i, (m) => `Mac mini ${m[1].toUpperCase()}${opt(m[2])}`),
  r('laptop', 'thinkpad', /\bthinkpad\s+(x1\s+(?:carbon|yoga)|[etxlp]\d{2}s?)(\s+gen\s+\d{1,2})?\b/i, (m) => `ThinkPad ${tidy(m[1])}${opt(m[2])}`),
  r('laptop', 'lenovo', /\bideapad\s+slim\s+(\d)\b/i, (m) => `IdeaPad Slim ${m[1]}`),
  r('laptop', 'lenovo', /\bideapad\s+(\d)\b/i, (m) => `IdeaPad ${m[1]}`),
  r('laptop', 'lenovo', /\bloq\s+(essential\s+)?(15|17)/i, (m) => `LOQ${m[1] ? ' Essential' : ''} ${m[2]}`),
  r('laptop', 'lenovo', /\byoga\s+duet\s+(\d)\b/i, (m) => `Yoga Duet ${m[1]}`),
  r('laptop', 'lenovo', /\blenovo\s+(v1[4-7])\s+(g\d)\b/i, (m) => `${m[1].toUpperCase()} ${m[2].toUpperCase()}`),
  r('laptop', 'dell', /\bdell\b.*?\b(latitude|precision|vostro)\s+(?!20[12]\d\b)(\d{4})\b/i, (m) => `${tidy(m[1])} ${m[2]}`),
  r('laptop', 'dell', /\bdell\b.*?\binspiron\s+(\d{2})\s+(?:laptop\s+)?(?!20[12]\d\b)(\d{4})\b/i, (m) => `Inspiron ${m[1]} ${m[2]}`),
  r('laptop', 'dell', /\bdell\b.*?\binspiron\s+(?!20[12]\d\b)(\d{4})\b/i, (m) => `Inspiron ${m[1]}`),
  r('laptop', 'dell', /\bdell\b.*?\bxps\s+(\d{2})\s+(?!20[12]\d\b)(\d{4})\b/i, (m) => `XPS ${m[1]} ${m[2]}`),
  r('laptop', 'dell', /\bdell\b.*?\b(dc1[56]250)\b/i, (m) => m[1].toUpperCase()),
  r('laptop', 'hp', /\bhp\s+(250r?)\s+(g\d{1,2})\b/i, (m) => `HP ${m[1].toUpperCase()} ${m[2].toUpperCase()}`),
  r('laptop', 'hp', /\belitebook\s+(\d{3})\s+(g\d{1,2})\b/i, (m) => `EliteBook ${m[1]} ${m[2].toUpperCase()}`),
  r('laptop', 'hp', /\b(pavilion|victus)\s+(1[3-7])\b/i, (m) => `${tidy(m[1])} ${m[2]}`),
  r('laptop', 'hp', /\bomnibook\s+(\d)(\s+aero)?(?:\s+(1[3-7]))?/i, (m) => `OmniBook ${m[1]}${opt(m[2])}${m[3] ? ` ${m[3]}` : ''}`),
  r('laptop', 'hp', /\benvy\s+x360\s+(1[3-7])\b/i, (m) => `Envy x360 ${m[1]}`),
  r('laptop', 'hp', /\bhp\s+(1[45]s?)[\s-](?:fd|fq|ep|dq)\d{4}/i, (m) => `HP ${m[1].toLowerCase()}`),
  r('laptop', 'asus', /\btuf\s+gaming\s+([af]1[4-8])\b/i, (m) => `TUF Gaming ${m[1].toUpperCase()}`),
  r('laptop', 'asus', /\brog\s+strix\s+(g\d{2})\b/i, (m) => `ROG Strix ${m[1].toUpperCase()}`),
  r('laptop', 'asus', /\bvivobook\s+go\s+(1[3-7])\b/i, (m) => `Vivobook Go ${m[1]}`),
  r('laptop', 'asus', /\bvivobook\s+(1[3-7]x?)\b/i, (m) => `Vivobook ${m[1].toUpperCase()}`),
  r('laptop', 'asus', /\bzenbook\s+(s\s+)?(1[3-7])\b/i, (m) => `Zenbook ${m[1] ? 'S ' : ''}${m[2]}`),
  r('laptop', 'acer', /\baspire\s+(go|lite)\s+(1[3-7])\b/i, (m) => `Aspire ${tidy(m[1])} ${m[2]}`),
  r('laptop', 'acer', /\baspire\s+([357])\b/i, (m) => `Aspire ${m[1]}`),
  r('laptop', 'acer', /\bnitro\s+v(?:\s+(?:1[3-7]|anv)|\b)/i, () => 'Nitro V'),
  r('laptop', 'msi', /\bmsi\b.*?\b(modern|bravo|cyborg|katana)\s+(1[4-7])\b/i, (m) => `${tidy(m[1])} ${m[2]}`),
  r('laptop', 'microsoft', /\bsurface\s+laptop\s+(go\s+\d|go|\d)\b/i, (m) => `Surface Laptop ${tidy(m[1])}`),
  r('laptop', 'microsoft', /\bsurface\s+pro\s+(\d{1,2})(\+)?(?!\d|\.\d|[\s-]*(?:inch|in\b|"))/i, (m) => `Surface Pro ${m[1]}${m[2] ?? ''}`),
  r('laptop', 'huawei', /\bmatebook\s+(1[3-6])\b/i, (m) => `MateBook ${m[1]}`),
  r('laptop', 'lg', /\blg\s+gram\b/i, () => 'Gram'),

  // ── watches and bands ──
  r('watch', 'samsung', /\bgalaxy\s+watch\s?ultra\s?2\b(?!\d)/i, () => 'Galaxy Watch Ultra 2'),
  r('watch', 'samsung', /\bgalaxy\s+watch\s+(ultra|fe)\b/i, (m) => `Galaxy Watch ${tidy(m[1])}`),
  r('watch', 'garmin', /\bgarmin\s+(forerunner)\s+(\d{2,3})(s?)\b/i, (m) => `Forerunner ${m[2]}${m[3].toUpperCase()}`),
  r('watch', 'garmin', /\bgarmin\s+instinct\s+(\d)(s|x)?\b/i, (m) => `Instinct ${m[1]}${(m[2] ?? '').toUpperCase()}`),
  r('watch', 'garmin', /\bgarmin\s+venu\s+sq\s+(\d)\b/i, (m) => `Venu Sq ${m[1]}`),
  r('watch', 'garmin', /\bgarmin\s+venu\s+(\d)(s)?\b/i, (m) => `Venu ${m[1]}${(m[2] ?? '').toUpperCase()}`),
  r('watch', 'garmin', /\bgarmin\s+lily\s+(\d)\b/i, (m) => `Lily ${m[1]}`),
  r('watch', 'huawei', /\bhuawei\b.*?\bultimate\s+(\d)\b/i, (m) => `Watch Ultimate ${m[1]}`),
  r('watch', 'huawei', /\bhuawei\b.*?\bfit\s+(\d)(\s+pro)?\b/i, (m) => `Watch Fit ${m[1]}${opt(m[2])}`),
  r('watch', 'huawei', /\bhuawei\b.*?\bgt\s?(\d)(\s+pro)?\b/i, (m) => `Watch GT ${m[1]}${opt(m[2])}`),
  r('watch', 'huawei', /\bhuawei\s+band\s+(\d{1,2})\b/i, (m) => `Band ${m[1]}`),
  r('watch', 'amazfit', /\bamazfit\s+(active|balance|cheetah|t-?rex)\s+(\d)(\s+pro)?\b/i, (m) => `${/^t/i.test(m[1]) ? 'T-Rex' : tidy(m[1])} ${m[2]}${opt(m[3])}`),
  r('watch', 'coros', /\bcoros\s+(pace|apex|vertix)\s+(\d)(\s+pro)?\b/i, (m) => `${tidy(m[1])} ${m[2]}${opt(m[3])}`),
  r('watch', 'oppo', /\boppo\s+watch\s+(x\d?)\b/i, (m) => `Watch ${m[1].toUpperCase()}`),
  r('watch', 'xiaomi', /\bredmi\s+watch\s+(\d)(\s+(?:active|lite))?\b/i, (m) => `Redmi Watch ${m[1]}${opt(m[2])}`),
  r('watch', 'xiaomi', /\bxiaomi\s+watch\s+(s?\d)(\s+pro)?\b/i, (m) => `Watch ${m[1].toUpperCase()}${opt(m[2])}`),
  r('watch', 'xiaomi', /\bxiaomi\s+(?:smart\s+|mi\s+)?band\s+(\d{1,2})(\s+(?:pro|active))?\b/i, (m) => `Smart Band ${m[1]}${opt(m[2])}`),
]

const KIND: Record<string, Rule['subs']> = { 'phones-tablets': 'phone', 'laptops-pcs': 'laptop', smartwatch: 'watch' }
/** Which maker each line `modelFor` knows belongs to. */
const CANON_BRAND: [RegExp, string][] = [[/^(iPhone|iPad|MacBook|Apple Watch)/, 'apple'], [/^Galaxy/, 'samsung'], [/^(Redmi|Xiaomi)/, 'xiaomi']]

export function titleModel(title: string, subcategorySlug: string | null): TitleModel | null {
  const kind = subcategorySlug ? KIND[subcategorySlug] : undefined
  const t = title.normalize('NFC').replace(/[‑–—]/g, '-').replace(/\s+/g, ' ')
  if (!kind || NOT_DEVICE.test(t)) return null
  for (const rule of RULES) {
    if (rule.subs !== kind) continue
    const m = t.match(rule.re)
    // A "+" or a tier word the rule did not read is another product ("realme 12 Pro+", "vivo Y500 Max"), and a unit means the
    // number was memory ("Victus 16 GB"): no name beats a wrong one.
    if (m && (ACCESSORY_FIRST.test(t.slice(0, m.index)) || UNREAD_TIER.test(t.slice((m.index ?? 0) + m[0].length)))) return null
    if (m) return { brandSlug: rule.brand, model: rule.name(m).replace(/\s+/g, ' ').trim() }
  }
  const known = modelFor(t)
  const brand = known && CANON_BRAND.find(([re]) => re.test(known))?.[1]
  // A phone title under watches, or the reverse, is a misfiled row: leave it alone.
  if (known && ACCESSORY_FIRST.test(t.slice(0, t.search(/iphone|ipad|macbook|apple watch|galaxy|redmi|xiaomi/i)))) return null
  if (!known || !brand || (kind === 'watch') !== /Watch/.test(known) || (kind === 'laptop') !== /^MacBook/.test(known)) return null
  return { brandSlug: brand, model: known }
}

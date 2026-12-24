import { fillTemplate } from './i18n/placeholders'
import { formatInteger, moneyLocale, type MoneyLocale } from './vnd'

/**
 * A JOB'S STATED PAY, FOR ITS CARD (owner-approved 2026-12-24, hub question 72: "show every pay the ad states"). `price` holds
 * one đồng figure or 0, so a card said nothing about "1800 - 2000USD/month", "1,000,000 VND/ teaching hour" or "Up to VND
 * 650K/hour" — 7 of the 14 live jobs that state a pay. This reads such a line; the card prints it in the posting's own terms.
 * ⛔ DISPLAY ONLY: never a price, a filter value or structured data (job-listing.ts parseJobPay is that reading, and still takes
 * neither a ceiling nor a dollar). ⛔ NEVER GUESSED: a line with no currency or no period, two different figures, or an amount no
 * such pay can be, reads as null and the card says nothing.
 */
export type JobPayLabel = {
  lo: number
  /** The upper end, only where it differs. */
  hi?: number
  /** Dollars; absent = đồng. */
  usd?: true
  per: 'month' | 'hour' | 'teaching-hour'
  /** "Up to …" / "From …". A ceiling is not a wage: the word is never dropped. */
  bound?: 'max' | 'min'
}

const NUM = String.raw`(\d[\d.,]*)\s?(k|mil|million|m|triệu|tr)?`
const CUR = String.raw`(us\$|\$|usd|vnđ|vnd|đồng|đ|₫|dong)`
const END = String.raw`(?!\p{L})`
/** "$400–$800/month", "VND 650K/hour", "25–28 million VND/month", "1800 - 2000USD per month": what follows a figure can only be its scale, its currency or its period. */
const FIGURE = String.raw`(?:${CUR}\s?)?${NUM}(?:\s?(?:[-–—]|to|đến)\s?(?:${CUR}\s?)?${NUM})?\s?${CUR}?\s?(?:\/|(?:per|mỗi|một|an|a)${END})\s?(teaching hour|teaching hr|giờ dạy|hour|hr|h|giờ|month|mo|tháng)${END}`
const MAX = String.raw`(?:up to|tối đa|lên đến|lên tới|đến|max(?:imum)?(?: of)?)`
const MIN = String.raw`(?:from|starting (?:at|from)|từ|min(?:imum)?(?: of)?)`
const LEAD = String.raw`(?:(?:salary|pay|income|(?:mức )?lương|thu nhập)\s?:?\s)?`
/**
 * ⛔ A WHOLE LINE OR NOTHING (commit review, three rounds: searching a sentence for a figure read a district as a range, a class
 * size as a ceiling and a housing allowance as the wage). The line is: a word for pay, a bound, the figure and its period, a "maximum";
 * and it ends. A word this does not know, before or after the figure, means no pay is shown — "gross" and "net" too (the tag has no word for them), and a "tiết", which is not an hour.
 */
const LINE = new RegExp(String.raw`^${LEAD}(?:(${MAX})|(${MIN}))?\s?${FIGURE}\s?(?:$|([,(]?\s?(?:max(?:imum)?|tối đa)\)?$))`, 'iu')
const BOUNDS = { vnd: { month: [1_000_000, 500_000_000], hour: [20_000, 5_000_000] }, usd: { month: [50, 20_000], hour: [2, 200] } } as const

function amount(digits: string, scale: string | undefined, usd: boolean): number {
  const s = digits.replace(/[.,]+$/, '')
  // "1,800" and "500.000" are grouped thousands; "13.5" and "1,2" are decimals.
  const n = /^\d{1,3}(?:[.,]\d{3})+$/.test(s) ? Number(s.replace(/[.,]/g, '')) : /^\d+(?:[.,]\d{1,2})?$/.test(s) ? Number(s.replace(',', '.')) : NaN
  const u = scale?.toLowerCase()
  const v = n * (!u ? 1 : u === 'k' ? 1_000 : 1_000_000)
  // "$12.50/hour" keeps its cents: rounded up, the card would offer more than the ad.
  return usd ? Math.round(v * 100) / 100 : Math.round(v)
}

function readFigure(m: RegExpExecArray): JobPayLabel | null {
  const [, max, min, c1, n1, s1, c2, n2, s2, c3, unit, maxAfter] = m
  const cur = [c1, c2, c3].filter(Boolean).map((c) => /\$|usd/i.test(c) ? 'usd' : 'vnd')
  const million = [s1, s2].some((s) => /^(?:tr|triệu)$/i.test(s ?? ''))
  if (!cur.length && !million) return null
  if (new Set(cur).size > 1) return null
  const usd = cur[0] === 'usd'
  // "25–28 million": the scale after the range is both ends'.
  const lo = amount(n1, s1 ?? (n2 && Number(n1.replace(',', '.')) < 1000 ? s2 : undefined), usd)
  const hi = n2 ? amount(n2, s2, usd) : lo
  const per = /teach|dạy/i.test(unit) ? 'teaching-hour' : /^(?:month|mo|tháng)$/i.test(unit) ? 'month' : 'hour'
  const [least, most] = BOUNDS[usd ? 'usd' : 'vnd'][per === 'month' ? 'month' : 'hour']
  if (!(lo >= least && hi >= lo && hi <= most)) return null
  return { lo, ...(hi > lo ? { hi } : {}), ...(usd ? { usd } : {}), per, ...(max || maxAfter ? { bound: 'max' as const } : min && hi === lo ? { bound: 'min' as const } : {}) }
}

/** The pay a line states, or null: none, or a line that says anything more. */
export function readJobPayLabel(text: string | null | undefined): JobPayLabel | null {
  const t = text?.normalize('NFC').replace(/\s+/g, ' ').trim()
  if (!t || t.length > 200) return null
  const m = LINE.exec(t)
  return m ? readFigure(m) : null
}

/**
 * A TITLE is read part by part, between its spaced dashes: "English Teacher – District 7 – 20 million VND/month" is a place and a
 * pay, never "7–20 million" (commit review). ⛔ But a spaced dash also writes a range ("$400 – $800/month"), and the two look alike:
 * a pay after a part that ends in a number says nothing here.
 */
function readTitlePay(title: string): JobPayLabel | null {
  const parts = title.split(DASH)
  const said = parts.map((part, i) => i ? readJobPayLabel(part) : null)
  const pays = said.filter((p) => p !== null)
  if (!pays.length || !pays.every((p) => sameFigures(p, pays[0])) || said.some((p, i) => p && !p.bound && ENDS_IN_NUMBER.test(parts[i - 1]))) return null
  return pays.find((p) => p.bound) ?? pays[0]
}
/** A limit on money, in words this could not place. */
const LIMIT = new RegExp(String.raw`(?:^|\P{L})${MAX}\s?(?:${CUR}\s?)?\d`, 'iu')
const ENDS_IN_NUMBER = new RegExp(String.raw`${NUM}\s?${CUR}?$`, 'iu')
const DASH = /\s+[–—-]\s+/

const sameFigures = (a: JobPayLabel, b: JobPayLabel) => a.lo === b.lo && (a.hi ?? a.lo) === (b.hi ?? b.lo) && !a.usd === !b.usd && (a.per === 'month') === (b.per === 'month')

/**
 * What a job card's payload carries: the pay its posting states, from the stored pay line or else the title — or null when
 * there is none or `price` already says it whole ("500,000 VND / hour" at 500,000). A title's "Up to 40,000,000 VND/month" makes
 * the same bare figure in the pay line a ceiling. A price that disagrees (edited since) wins: null.
 */
export function cardJobPay(l: { title: string; salaryText: unknown; price: number; priceUnit: string }): JobPayLabel | null {
  const line = typeof l.salaryText === 'string' ? l.salaryText.trim() : ''
  const stated = readJobPayLabel(line)
  const titled = readTitlePay(l.title)
  // A pay line with a figure this cannot read may limit the title's: neither is shown. "Negotiable" limits nothing.
  let pay = stated ?? (/\d/.test(line) ? null : titled)
  if (!pay || (!titled && !pay.bound && LIMIT.test(l.title))) return null
  if (stated && !stated.bound && titled?.bound && sameFigures(stated, titled)) pay = { ...stated, bound: titled.bound }
  if (l.price > 0) {
    if (pay.usd || pay.lo !== l.price || (pay.per === 'month') !== /month/.test(l.priceUnit)) return null
    if (!pay.hi && !pay.bound && pay.per !== 'teaching-hour') return null
  }
  return pay
}

type Tr = (en: string, vi: string) => string

/** "$1,800–2,000 / month", "Up to 650,000 đ / hour", "25–28M đ / month"; vi "25–28 triệu / tháng", "Đến 650.000 đ / giờ". */
export function jobPayText(pay: JobPayLabel, lang: string, tr: Tr): string {
  const locale: MoneyLocale = moneyLocale(lang)
  const hi = pay.hi ?? pay.lo
  const millions = !pay.usd && pay.lo >= 1_000_000 && pay.lo % 100_000 === 0 && hi % 100_000 === 0
  const n = (v: number) => millions ? String(v / 1_000_000).replace('.', locale === 'vi' ? ',' : '.') : Number.isInteger(v) ? formatInteger(v, locale) : v.toFixed(2).replace('.', locale === 'vi' ? ',' : '.')
  const span = pay.hi ? `${n(pay.lo)}–${n(pay.hi)}` : n(pay.lo)
  const money = pay.usd ? (locale === 'vi' ? `${span} USD` : `$${span}`) : millions ? (locale === 'vi' ? `${span} triệu` : `${span}M đ`) : `${span} đ`
  const unit = pay.per === 'month' ? tr('month', 'tháng') : pay.per === 'hour' ? tr('hour', 'giờ') : tr('teaching hour', 'giờ dạy')
  const rate = `${money} / ${unit}`
  if (pay.bound === 'max') return fillTemplate(tr('Up to {pay}', 'Đến {pay}'), 'Up to {pay}', { pay: rate })
  if (pay.bound === 'min') return fillTemplate(tr('From {pay}', 'Từ {pay}'), 'From {pay}', { pay: rate })
  return rate
}

/**
 * A card title without the pay its tag already shows: "Full time Secondary Math teacher – Up to VND 650K/hour – Up to VND
 * 650K/hour" → the role. Only a whole part between spaced dashes that states THAT pay and nothing else; never the first part.
 */
export function dropStatedPay(title: string, shown: JobPayLabel | null): string {
  // Only a title that states one pay, plainly (readTitlePay): half of a range is never cut off.
  if (!shown || !readTitlePay(title)) return title
  const parts = title.split(/(\s+[–—-]\s+)/)
  let out = parts[0]
  for (let i = 1; i < parts.length; i += 2) {
    const said = readJobPayLabel(parts[i + 1])
    if (!(said && sameFigures(said, shown) && said.per === shown.per && (!said.bound || said.bound === shown.bound))) out += parts[i] + parts[i + 1]
  }
  return out
}

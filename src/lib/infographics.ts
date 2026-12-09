import { DATA_LICENCE_URL, LICENCE_HTML } from '@/lib/data-licence'
import { SITE_NAME } from '@/lib/edition'
import { organizationId } from '@/lib/site-identity'
import { OPERATORS } from '@/lib/site-legal'
import { formatInteger, formatMoneyFull, type MoneyLocale } from '@/lib/vnd'
import { MIN_CELL_N, roundForDisplay, type RentIndex } from '@/lib/rent-index'
import { hasMovement, isDefectLot, type DayPrice } from '@/lib/coffee-prices'

/**
 * INFOGRAPHICS (owner, 2026-12-09: "yes of course where it makes sense, start with ones on eno already, seamless integration
 * with detailed meta tag"). A chart drawn from a data page's OWN figures — the same snapshot the page prints, never a second
 * query, never a model's picture (numbers must be exact) — served as a PNG at /og/charts/<page>[.vi].png
 * (src/app/og/charts/[file]/route.tsx), used as the page's share picture, described by an ImageObject in its Dataset, and,
 * on a page with a "Cite this data" box, offered there as an embed. Reuse is what it is for: each copy carries the credit.
 * ⛔ THE TERMS ARE THE PAGE'S: CC BY 4.0 (owner, 2026-12-09, reversing ruling R-f; src/lib/data-licence.ts). The ImageObject
 * names the licence, and `acquireLicensePage` is the cite box where the page has one (Google Images' "Licensable" details).
 * ⛔ A BRAND ANCHOR IN THE EMBED, NEVER A KEYWORD ONE (decision 9): the picture is not wrapped in a link (its alt would be
 * the anchor); the one link is "eno.vn" in the credit line.
 * Pure: the route draws a spec, the pages read paths and JSON-LD from here, and the tests check both without a renderer.
 */

/** The share-card shape (site-identity SHARE_CARD): what every preview crops to, and wide enough for Google Discover. */
export const CHART_SIZE = { width: 1200, height: 630 } as const

/**
 * The chart's colours, here and not in the route: design-lint keeps raw colour values out of `.tsx`. The site's own tokens
 * (globals.css) — the mark's blue for the data, the ink and body greys for the words, the field grey for the ranges.
 */
export const CHART_COLORS = {
  ground: '#ffffff',
  ink: '#141414',
  body: '#3d3d3d',
  muted: '#5e5e5e',
  line: '#ebebeb',
  brand: '#0a66c2',
  brand100: '#cfe3f5',
  tint: '#f3f3f3',
} as const

export const CHARTS = ['hcmc-rent-index', 'robusta-coffee-price-vietnam'] as const
export type ChartName = (typeof CHARTS)[number]
/** Only English and Vietnamese are drawn: the folder languages read the English picture, as they read the English page. */
export type ChartLang = 'en' | 'vi'
export const chartLang = (lang: string): ChartLang => (lang === 'vi' ? 'vi' : 'en')

/** /og/charts/hcmc-rent-index.png, /og/charts/hcmc-rent-index.vi.png: outside `[lang]`, like the share cards and the CSV. */
export const chartPath = (name: ChartName, lang: string) => `/og/charts/${name}${chartLang(lang) === 'vi' ? '.vi' : ''}.png`

/** The route's file segment back to a chart, or null for anything else (a 404). */
export function parseChartFile(file: string): { name: ChartName; lang: ChartLang } | null {
  const m = /^([a-z0-9-]+?)(\.vi)?\.png$/.exec(file)
  if (!m || !(CHARTS as readonly string[]).includes(m[1])) return null
  return { name: m[1] as ChartName, lang: m[2] ? 'vi' : 'en' }
}

const money = (n: number, locale: MoneyLocale) => formatMoneyFull(n, '₫', locale)
const dayIn = (iso: string, lang: ChartLang, opts: Intl.DateTimeFormatOptions) =>
  new Date(iso).toLocaleDateString(lang === 'vi' ? 'vi-VN' : 'en-GB', { ...opts, timeZone: 'Asia/Ho_Chi_Minh' })
const LONG: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long', year: 'numeric' }

// ── The rent index ─────────────────────────────────────────────────────────────
/** How many districts the bars show: the ones with the most listings, so every bar stands on the most data. */
export const RENT_CHART_ROWS = 14
/** Fewer than this many districts with a published median is no comparison: no chart. */
const RENT_CHART_MIN_ROWS = 3

export type BarRow = { label: string; median: number; p25: number; p75: number; text: string }
export type BarChart = {
  kind: 'bars'
  eyebrow: string
  title: string
  subtitle: string
  rows: BarRow[]
  /** The scale's right end: the widest upper quartile shown. */
  max: number
  /** City-wide median: a reference line across the bars. */
  reference: { value: number; text: string } | null
  source: string
  alt: string
  /** The snapshot the picture shows: its JSON-LD dateModified. */
  asOf: string
}

/**
 * Median monthly asking rent for apartments by district, the middle half of listings as a band behind each bar. The index's
 * own figures (`cells.apartment`), rounded the way the page prints them (`roundForDisplay`); a district shows only where
 * the page prints its median (n ≥ MIN_CELL_N), and the RENT_CHART_ROWS with the most listings are kept, highest median first.
 */
export function rentChart(index: RentIndex, lang: string): BarChart | null {
  const l = chartLang(lang)
  const locale: MoneyLocale = l
  const shown = index.districts
    .map((d) => ({ d, s: d.cells.apartment }))
    .filter(({ s }) => s.n >= MIN_CELL_N && s.median != null && s.p25 != null && s.p75 != null)
    .sort((a, b) => b.s.n - a.s.n)
    .slice(0, RENT_CHART_ROWS)
    .sort((a, b) => b.s.median! - a.s.median! || a.d.slug.localeCompare(b.d.slug))
  if (shown.length < RENT_CHART_MIN_ROWS) return null
  const rows = shown.map(({ d, s }) => {
    const median = roundForDisplay(s.median!)
    return { label: l === 'vi' ? d.name : d.nameEn, median, p25: roundForDisplay(s.p25!), p75: roundForDisplay(s.p75!), text: money(median, locale) }
  })
  const city = index.cityWide.apartment
  const reference = city.median != null ? { value: roundForDisplay(city.median), text: money(roundForDisplay(city.median), locale) } : null
  // A district inside an umbrella row that is also shown (District 2 inside Thu Duc City) is counted once, in the umbrella.
  const shownSlugs = new Set(shown.map(({ d }) => d.slug))
  const listings = shown.reduce((n, r) => n + (r.d.partOf && shownSlugs.has(r.d.partOf) ? 0 : r.s.n), 0)
  const date = dayIn(index.computedAt, l, LONG)
  return l === 'vi'
    ? {
        kind: 'bars',
        eyebrow: 'Chỉ số giá thuê TP.HCM',
        title: 'Giá thuê căn hộ theo quận',
        subtitle: `Ngày ${date}. Giá chào thuê trung vị mỗi tháng; dải nhạt là nửa giữa các tin đăng. ${shown.length} quận có nhiều tin nhất (${formatInteger(listings, locale)} tin).`,
        rows,
        max: Math.max(...rows.map((r) => r.p75)),
        reference: reference && { ...reference, text: `Toàn thành phố ${reference.text}` },
        source: `Nguồn: ${SITE_NAME}/hcmc-rent-index`,
        alt: `Biểu đồ: giá chào thuê căn hộ trung vị mỗi tháng tại ${shown.length} quận của TP.HCM, ${date}, theo ${SITE_NAME}.`,
        asOf: index.computedAt,
      }
    : {
        kind: 'bars',
        eyebrow: 'HCMC Rent Index',
        title: 'Apartment rents by district, Ho Chi Minh City',
        subtitle: `${date}. Median monthly asking rent; the pale band is the middle half of listings. The ${shown.length} districts with the most listings (${formatInteger(listings, locale)}).`,
        rows,
        max: Math.max(...rows.map((r) => r.p75)),
        reference: reference && { ...reference, text: `City-wide ${reference.text}` },
        source: `Source: ${SITE_NAME}/hcmc-rent-index`,
        alt: `Chart: median monthly asking rent for apartments in ${shown.length} Ho Chi Minh City districts, ${date}, from ${SITE_NAME}.`,
        asOf: index.computedAt,
      }
}

// ── Green coffee prices ────────────────────────────────────────────────────────
/** The lots the page charts (coffee-price-sections.tsx re-exports this): graded, and whose price moved. */
export const chartLots = <T extends { title: string; series: readonly DayPrice[] }>(lots: readonly T[]) =>
  lots.filter((l) => !isDefectLot(l.title) && hasMovement(l.series))

export type LineSeries = { n: number; points: readonly DayPrice[]; legend: string }
export type LineChart = {
  kind: 'lines'
  /** Lots that moved beyond the COFFEE_CHART_LOTS drawn: the legend's last line says so. */
  more: string | null
  eyebrow: string
  title: string
  subtitle: string
  series: LineSeries[]
  days: string[]
  lo: number
  hi: number
  loText: string
  hiText: string
  firstDay: string
  lastDay: string
  source: string
  alt: string
  asOf: string
}

const LEGEND_NAME_MAX = 40
/**
 * The most lots one picture draws. Ten: their stacked numbers (10 × LABEL_STEP = 170 px) still fit the plot the legend
 * leaves (five lines plus the "more" line: 202 px); twelve would not (gate review). The page numbers its lots in this same
 * order, so the picture's 1–10 are the page's 1–10; any more are named as a count.
 */
export const COFFEE_CHART_LOTS = 10

type CoffeeLotLike = { id: string; title: string; titleVi: string | null; kind: string; price: number; series: readonly DayPrice[] }

/**
 * One line per COMMERCIAL lot whose price changed, as the page's chart (page.tsx charts `chartLots(commercial)`: a specialty
 * lot's far higher price would flatten every commercial line). Null when nothing moved — the page draws no chart then, and
 * so no picture, share image or ImageObject may claim one. ⛔ The page's wording rules: "as listed on eno.vn", a seller's
 * asking price, never "Vietnam's price"; đồng only. `keep` drops any character the renderer's face lacks from a lot title
 * (seller text): an unknown glyph would send the renderer to fetch a font at request time.
 */
export function coffeeChart(list: { lots: readonly CoffeeLotLike[]; pricedAt: string }, lang: string, keep: (char: string) => boolean = () => true): LineChart | null {
  const l = chartLang(lang)
  const all = chartLots(list.lots.filter((x) => x.kind === 'commercial'))
  if (!all.length) return null
  const moving = all.slice(0, COFFEE_CHART_LOTS)
  const extra = all.length - moving.length
  const days = [...new Set(moving.flatMap((x) => x.series.map((p) => p.day)))].sort()
  const prices = moving.flatMap((x) => x.series.map((p) => p.price))
  const lo = Math.min(...prices), hi = Math.max(...prices)
  // A lot's name, clipped so its line in the two-column legend keeps the price at its end. The seller's titles run
  // "Robusta S18 Clean 2% Black & Broken - Robusta Coffee Screen 18 …": the grade before " - " usually tells lots apart.
  // Where two lots share a grade (two live lots did, 2026-12-09), each keeps the end of its own title as well, where the
  // screen and the province are.
  const tidy = (s: string) => [...s].filter(keep).join('').replace(/\s+/g, ' ').trim()
  const headOf = (s: string) => { const h = tidy(s.split(' - ')[0]); return h.length >= 8 ? h : tidy(s) }
  const clip = (t: string) => (t.length > LEGEND_NAME_MAX ? `${t.slice(0, LEGEND_NAME_MAX - 1).trimEnd()}…` : t)
  const titleOf = (x: CoffeeLotLike) => (l === 'vi' && x.titleVi ? x.titleVi : x.title)
  const heads = moving.map((x) => headOf(titleOf(x)))
  const clean = (x: CoffeeLotLike, i: number) => {
    const head = heads[i]
    if (heads.filter((h) => h === head).length === 1) return clip(head)
    const full = tidy(titleOf(x))
    if (full === head) return clip(head)
    const tail = full.slice(-(LEGEND_NAME_MAX - 18)).replace(/^\S*\s/, '')
    return `${head.slice(0, 16).trimEnd()}… ${tail}`
  }
  const dayLabel = (d: string) => dayIn(`${d}T12:00:00Z`, l, { day: 'numeric', month: 'short' })
  const series = moving.map((x, i) => {
    const last = x.series[x.series.length - 1]
    return { n: i + 1, points: x.series, legend: `${i + 1}  ${clean(x, i)}: ${money(last.price, l)}` }
  })
  const firstDay = dayLabel(days[0]), lastDay = dayLabel(days[days.length - 1])
  const date = dayIn(list.pricedAt, l, LONG)
  return l === 'vi'
    ? {
        kind: 'lines',
        more: extra ? `+${extra} lô khác trên ${SITE_NAME}` : null,
        eyebrow: 'eno Trading · Robusta nhân xanh',
        title: 'Giá chào bán cà phê Robusta nhân xanh bán sỉ',
        subtitle: `Giá mỗi kg niêm yết trên ${SITE_NAME}, mỗi đường là một lô đã đổi giá. Giá người bán đưa ra, không phải giá thị trường.`,
        series, days, lo, hi, loText: money(lo, l), hiText: money(hi, l), firstDay, lastDay,
        source: `Nguồn: ${SITE_NAME}/vi/robusta-coffee-price-vietnam`,
        alt: `Biểu đồ: giá chào bán mỗi kg của ${extra ? `${moving.length} trong số ${all.length}` : moving.length} lô cà phê Robusta nhân xanh bán sỉ niêm yết trên ${SITE_NAME}, ${firstDay} – ${lastDay}, cập nhật ${date}.`,
        asOf: list.pricedAt,
      }
    : {
        kind: 'lines',
        more: extra ? `+${extra} more lot${extra === 1 ? '' : 's'} on ${SITE_NAME}` : null,
        eyebrow: 'eno Trading · Green Robusta',
        title: 'Wholesale green Robusta asking prices',
        subtitle: `Price per kg as listed on ${SITE_NAME}, one line per lot whose price changed. A seller's asking prices, not a market benchmark.`,
        series, days, lo, hi, loText: money(lo, l), hiText: money(hi, l), firstDay, lastDay,
        source: `Source: ${SITE_NAME}/robusta-coffee-price-vietnam`,
        alt: `Chart: asking price per kg of ${extra ? `${moving.length} of ${all.length}` : moving.length} wholesale green Robusta lots listed on ${SITE_NAME}, ${firstDay} – ${lastDay}, updated ${date}.`,
        asOf: list.pricedAt,
      }
}

/** A line-end number's height: two numbers never sit closer than this. */
export const LABEL_STEP = 17

/**
 * Where each line's number goes: as near its line's end as it can be with no two overlapping. Lots that end at nearly the
 * same price would print their numbers on top of each other (eleven live lots did, 2026-12-09), and pushing each down from
 * the top drifted the low numbers far from their lines. So numbers that would collide form a group, stacked LABEL_STEP apart
 * and centred on their lines' mean; groups that then touch merge, and the result is kept on the plot. ⚠️ Kept on the plot
 * only while every number fits in its height: COFFEE_CHART_LOTS is set so they do; raise it only with the route's room.
 */
export function endLabels(series: readonly LineSeries[], x: (day: string) => number, y: (v: number) => number, plotH: number) {
  const ends = series
    .map((s) => { const e = s.points[s.points.length - 1]; return { n: s.n, x: x(e.day), want: y(e.price) - LABEL_STEP / 2 } })
    .sort((a, b) => a.want - b.want || a.n - b.n)
  type Group = { items: typeof ends; top: number }
  const place = (items: typeof ends): Group => {
    const mean = items.reduce((t, e) => t + e.want, 0) / items.length
    const top = Math.min(Math.max(0, mean - ((items.length - 1) * LABEL_STEP) / 2), Math.max(0, plotH - items.length * LABEL_STEP))
    return { items, top }
  }
  let groups = ends.map((e) => place([e]))
  for (let merged = true; merged; ) {
    merged = false
    for (let i = 0; i + 1 < groups.length; i++) {
      if (groups[i].top + groups[i].items.length * LABEL_STEP > groups[i + 1].top) {
        groups = [...groups.slice(0, i), place([...groups[i].items, ...groups[i + 1].items]), ...groups.slice(i + 2)]
        merged = true
        break
      }
    }
  }
  return groups.flatMap((g) => g.items.map((e, k) => ({ n: e.n, x: e.x, top: Math.round(g.top + k * LABEL_STEP) })))
}

// ── What the pages say about the picture ───────────────────────────────────────
/**
 * The picture as schema.org describes an image: what it shows, who made it and how to credit it. Nested in the page's Dataset
 * (`image`) rather than a node of its own: the data pages' JSON-LD tests pin their top-level nodes.
 * `license` is the data's (header); `acquireLicensePage` and `usageInfo` the cite box, where the page has one. `copyrightNotice` names
 * the company as its registration does (site-legal.ts); `creditText` is the credit the licence asks for.
 */
export function chartImageObject(opts: { origin: string; name: ChartName; lang: string; chart: { title: string; alt: string; asOf: string }; usageInfo?: string }): Record<string, unknown> {
  const contentUrl = `${opts.origin}${chartPath(opts.name, opts.lang)}`
  return {
    '@type': 'ImageObject',
    '@id': `${contentUrl}#image`,
    contentUrl,
    name: opts.chart.title,
    caption: opts.chart.alt,
    encodingFormat: 'image/png',
    width: CHART_SIZE.width,
    height: CHART_SIZE.height,
    inLanguage: chartLang(opts.lang),
    dateModified: opts.chart.asOf,
    creator: { '@id': organizationId(opts.origin) },
    creditText: SITE_NAME,
    copyrightNotice: `© ${new Date(opts.chart.asOf).getUTCFullYear()} ${OPERATORS.marketplace.nameEn}`,
    // The licence only beside the page that writes its terms out (the nofollow allowance included: src/lib/data-licence.ts).
    ...(opts.usageInfo ? { license: DATA_LICENCE_URL, usageInfo: opts.usageInfo, acquireLicensePage: opts.usageInfo } : {}),
  }
}

/** The page's og:image / twitter:image for its chart (pageShare `images`). */
export const chartShareImage = (name: ChartName, lang: string, alt: string) => ({ url: chartPath(name, lang), ...CHART_SIZE, alt })

/**
 * The embed the cite box offers: the English picture (the snippet is English on every page, like the citation), its size so
 * the citing page does not jump, and a credit line whose one link is the brand. Not wrapped in a link: see the header.
 */
export function chartEmbedSnippet(opts: { origin: string; name: ChartName; pageUrl: string; alt: string }): string {
  return `<img src="${opts.origin}${chartPath(opts.name, 'en')}" alt="${opts.alt.replace(/"/g, '&quot;')}" width="${CHART_SIZE.width}" height="${CHART_SIZE.height}" loading="lazy">\n<p>Source: <a href="${opts.pageUrl}">${SITE_NAME}</a>, ${LICENCE_HTML}</p>`
}

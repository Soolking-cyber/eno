import { formatMoneyFull } from '@/lib/vnd'
import { TITLE_MAX_PX, titlePx } from '@/lib/serp-width'
import type { PriceSummary } from '@/lib/vehicle-hub-stats'
import type { VehicleHubData } from '@/lib/vehicle-hubs'

/**
 * The car-hire hub's meta description, answer first: what a day of self-drive hire costs, from the same cohorts the page
 * prints (vehicle-hub-stats.ts `carCohorts`: day prices only, a median and middle half from BAND_MIN rows, a low–high
 * range below that, nothing under RANGE_MIN). Owner 2026-11-22, "how to make it top ranked for ai": ChatGPT, asked "how
 * much do self-drive car rentals typically cost in Vietnam per day?", cited rental shops' own pages; this page has 40-odd
 * shops' day prices on one page and said only that it had "day prices by car size".
 *
 * ⚠️ `fallback` (the page's old wording) whenever the all-cars cohort has no figure, so the description never states a
 * price the page does not show. The 7-seat clause drops out on its own when that cohort has none.
 */
export function carHubDescription(data: VehicleHubData, lang: 'en' | 'vi', fallback: string): string {
  const cohort = (key: string) => data.cohorts.find((c) => c.key === key)?.summary
  const all = cohort('all')
  const seven = cohort('seats-7')
  const money = (n: number) => formatMoneyFull(n, '₫', lang)
  const count = new Intl.NumberFormat(lang === 'vi' ? 'vi-VN' : 'en-US').format(data.total)

  const allText = phrase(all, lang, money)
  if (!allText) return fallback
  const sevenText = phrase(seven, lang, money, true)

  if (lang === 'vi') {
    return `Thuê xe tự lái TP.HCM: ${allText}${sevenText ? `; xe 7 chỗ ${sevenText}` : ''}. ${count} xe từ các cửa hàng địa phương.`
  }
  return `Self-drive car hire in Ho Chi Minh City: ${allText}${sevenText ? `; 7-seaters ${sevenText}` : ''}. ${count} cars from local shops.`
}

/**
 * The car-hire hub's title, the search and a price (OpenSEO audit 2026-11-26, finding 6, the car page at #41 for "car rental in ho chi minh city"; Google's
 * page 1 on 2026-12-06 leads with a price: "Start from SGD 34 /day", "from £27 per day", "từ 750k/24h"). The figure is the page's own, as the description's:
 * the lowest it prints; `fallback` when the page prints none.
 */
export function carHubTitle(data: VehicleHubData, lang: 'en' | 'vi', fallback: string): string {
  const all = data.cohorts.find((c) => c.key === 'all')?.summary
  if (!all || all.kind === 'too-few') return fallback
  // From the lowest price in both (owner, 2026-12-25): the page prints a band's lowest beside its median, and page 1 says "chỉ từ 600K/ngày".
  const money = formatMoneyFull(all.min, '₫', lang)
  // Vietnamese without "4, 5 Và 7 Chỗ": with them the title passed what a result shows, and withinResult cut it to its head, "Thuê Xe Tự Lái TP.HCM", price gone (live 2026-12-06).
  // "Ô tô": "thuê xe ô tô tự lái hcm" is a search of its own, and the title said no kind of vehicle.
  return lang === 'vi' ? `Thuê Xe Ô Tô Tự Lái TP.HCM Từ ${money}/Ngày` : `Car Rental in Ho Chi Minh City from ${money} a Day`
}

/**
 * "from 600,000 đ a day (middle half 800,000 đ–1,000,000 đ)" · "800,000 đ–1,700,000 đ a day" · "about 1,000,000 đ" (`short`) · null — the page's own words
 * ("the middle half", "một nửa số xe"): p25–p75 is half the cars, never "most" of them (codex, diff review). `short` (the
 * 7-seat clause) drops the middle half and the unit the sentence already gave; two equal ends are printed once.
 */
function phrase(s: PriceSummary | undefined, lang: 'en' | 'vi', money: (n: number) => string, short = false): string | null {
  if (!s || s.kind === 'too-few') return null
  const span = (a: number, b: number) => (a === b ? money(a) : `${money(a)}–${money(b)}`)
  const unit = short ? '' : lang === 'vi' ? '/ngày' : ' a day'
  if (s.kind === 'range') return `${span(s.min, s.max)}${unit}`
  const middle = !short && s.p25 !== s.p75
  const lead = short ? s.median : s.min
  if (lang === 'vi') return `${short ? 'khoảng' : 'từ'} ${money(lead)}${unit}${middle ? ` (một nửa số xe ${span(s.p25, s.p75)})` : ''}`
  return `${short ? 'about' : 'from'} ${money(lead)}${unit}${middle ? ` (middle half ${span(s.p25, s.p75)})` : ''}`
}

/** Whether the hub's day block prints a figure: the description then leads with it, and the title may promise daily prices. */
export function printsDayFigure(data: VehicleHubData): boolean {
  const day = data.cohorts.find((c) => c.key === 'daily-all')?.summary
  return !!day && day.kind !== 'too-few'
}

/**
 * The lowest day or month price the hub's shop table prints, or null when it prints no table (vehicle-hub.tsx: two named shops
 * or more). Every other result for "thuê xe máy sài gòn" says "từ 50k–100k/ngày" (Google, 2026-12-25); this page said "khoảng
 * 400.000 đ/ngày", its median, over a table with a bike at 100.000 đ. The table prints every row, the unnamed one ("Other posts") too.
 * Null as well when it is not below `median`: "from" never says more than half the bikes cost.
 */
function shopTableLow(data: VehicleHubData, key: 'dayFrom' | 'monthFrom', median: number): number | null {
  const shops = data.shops ?? []
  if (shops.filter((s) => s.name).length < 2) return null
  const prices = shops.map((s) => s[key]).filter((n): n is number => n != null)
  const low = Math.min(...prices) // Infinity for none
  return low < median ? low : null
}

/**
 * The motorbike hub's meta description, a price first (OpenSEO audit 2026-11-26: every result above this page on Google's
 * first page for "thuê xe máy sài gòn" leads with one, "từ 50k/ngày"; this one named none). The lowest day price of the day
 * figures the page prints (vehicle-hub-stats.ts bikeCohorts `daily-all`: a range or band from RANGE_MIN bikes), so the
 * description never states a price the page does not show; `fallback` (the page's old wording) below that.
 * ⚠️ The Vietnamese one still opens with "Thuê xe máy Sài Gòn", the page's biggest search word for word (its page.tsx).
 */
export function bikeHubDescription(data: VehicleHubData, lang: 'en' | 'vi', fallback: string): string {
  const day = data.cohorts.find((c) => c.key === 'daily-all')?.summary
  if (!day || day.kind === 'too-few') return fallback // printsDayFigure's rule, kept inline so `day` narrows
  // ⛔ ONLY A FIGURE THE PAGE PRINTS (commit-gate review, Opus): a range prints its low end, so "from" it; a band prints its
  // median and middle half, never its minimum, so "from" only the lowest price the shop table prints, else "about" the median.
  const vi = lang === 'vi'
  const from = day.kind === 'range' ? day.min : shopTableLow(data, 'dayFrom', day.median)
  const money = formatMoneyFull(from ?? (day.kind === 'band' ? day.median : day.min), '₫', lang)
  const price = from != null ? (vi ? `từ ${money}/ngày` : `from ${money} a day`) : (vi ? `khoảng ${money}/ngày` : `about ${money} a day`)
  const n = new Intl.NumberFormat(vi ? 'vi-VN' : 'en-US').format(data.total)
  return vi
    ? `Thuê xe máy Sài Gòn (TP.HCM) ${price}: ${n} xe ga và xe số từ các cửa hàng, giá theo ngày và theo tháng từ các tin đang có.`
    : `Motorbike rental in Ho Chi Minh City (Saigon), ${price}: ${n} scooters and bikes from local shops, day and month prices from live listings.`
}

/**
 * The motorbike hub's answer, the sentence after its intro: what a bike costs a day and a month, in the figures its price block
 * prints (vehicle-hub.tsx summaryText: a range's two ends, a band's median), so it never states a price the page does not show;
 * '' when neither block prints one. AEO 2026-12-08: Claude, asked "how much is a motorbike rental per month in saigon", named no
 * site, while this page had the month prices only far down it.
 */
export function bikeHubAnswer(data: VehicleHubData, lang: 'en' | 'vi'): string {
  const vi = lang === 'vi'
  const money = (n: number) => formatMoneyFull(n, '₫', lang)
  const part = (key: string, per: string, col: 'dayFrom' | 'monthFrom'): string | null => {
    const s = data.cohorts.find((c) => c.key === key)?.summary
    if (!s || s.kind === 'too-few') return null
    // The lowest price the shop table prints, then the median, so "from" is never read as the usual price.
    const low = s.kind === 'band' ? shopTableLow(data, col, s.median) : null
    if (s.kind === 'band' && low != null) return vi ? `từ ${money(low)}/${per} (trung vị ${money(s.median)})` : `from ${money(low)} a ${per} (median ${money(s.median)})`
    if (s.kind === 'band') return vi ? `khoảng ${money(s.median)}/${per} (trung vị)` : `about ${money(s.median)} a ${per} (the median)`
    if (s.min === s.max) return vi ? `là ${money(s.min)}/${per}` : `${money(s.min)} a ${per}`
    return vi ? `từ ${money(s.min)} đến ${money(s.max)}/${per}` : `from ${money(s.min)} to ${money(s.max)} a ${per}`
  }
  const parts = [part('daily-all', vi ? 'ngày' : 'day', 'dayFrom'), part('monthly-all', vi ? 'tháng' : 'month', 'monthFrom')].filter((x): x is string => !!x)
  if (!parts.length) return ''
  return vi ? `Giá thuê xe máy tại đây ${parts.join(', hoặc ')}.` : `Renting a motorbike here costs ${parts.join(', or ')}.`
}

/** The models people search this page for (Search Console, 2026-12-18), most wanted first; the words a title can afford, without the maker. */
const SEARCHED_MODELS = ['ADV 160', 'XSR 155', 'SH 150i', 'Vision', 'PCX 160', 'Winner X'] as const

/**
 * The Vietnamese motorbike hub's title: the place, then the models the page has that people search for, as many as a result shows (owner, 2026-12-20). The page
 * is 2nd to 5th for "thuê xe adv 160" and "thuê xe xsr 155 tphcm" and past 30th for "thuê xe máy tphcm", while its title named no model. ⛔ Only a model
 * the page's own price table lists (vehicle-hub-stats.ts modelLines), so it drops out of the title with its last bike; fewer than two, and the title is `fallback`.
 */
export function bikeHubTitle(data: VehicleHubData, fallback: string): string {
  const has = SEARCHED_MODELS.filter((m) => data.models.some((x) => x.name.toLowerCase().endsWith(` ${m.toLowerCase()}`)))
  for (let n = has.length; n >= 2; n--) {
    const t = `Thuê Xe Máy Sài Gòn: ${has.slice(0, n).join(', ')}`
    if (titlePx(t) <= TITLE_MAX_PX) return t
  }
  return fallback
}

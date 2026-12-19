import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { formatMoneyFull, type MoneyLocale } from '@/lib/vnd'
import { changeOver } from '@/lib/coffee-prices'
import type { CoffeeLot } from './load-coffee-prices'
import { chartLots } from '@/lib/infographics'

const money = (v: number, locale: MoneyLocale) => formatMoneyFull(v, '₫', locale)

/**
 * One lot per row: its name (linked), price per kg, per 60 kg bag, per tonne, and the change over seven days once there is
 * a week of history. ⚠️ The lot's name in the reader's language where the seller wrote one (`titleVi`); the nine
 * machine-translated languages get the English render, like every listing name on the site.
 */
export function PriceTable({ lots, lang, locale, caption }: { lots: readonly CoffeeLot[]; lang: string; locale: MoneyLocale; caption: React.ReactNode }) {
  return (
    <div className="mt-4 overflow-x-auto">
      <table className="w-full min-w-[36rem] text-left text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="text-muted-foreground">
          <tr className="border-b border-border">
            <th scope="col" className="py-2 pr-4 font-semibold"><Bilingual en="Lot" vi="Lô hàng" /></th>
            <th scope="col" className="py-2 pr-4 text-right font-semibold"><Bilingual en="Per kg" vi="Mỗi kg" /></th>
            <th scope="col" className="py-2 pr-4 text-right font-semibold"><Bilingual en="Per 60 kg bag" vi="Mỗi bao 60 kg" /></th>
            <th scope="col" className="py-2 pr-4 text-right font-semibold"><Bilingual en="Per tonne" vi="Mỗi tấn" /></th>
            <th scope="col" className="py-2 text-right font-semibold"><Bilingual en="7 days" vi="7 ngày" /></th>
          </tr>
        </thead>
        <tbody>
          {lots.map((l) => {
            const week = changeOver(l.series, 7)
            return (
              <tr key={l.id} className="border-b border-border/60 align-top">
                <td className="py-2 pr-4">
                  <Link href={`/listings/${l.id}`} className="font-semibold text-foreground hover:underline">
                    {lang === 'vi' && l.titleVi ? l.titleVi : l.title}
                  </Link>
                  {' '}<span className="block text-t-meta text-muted-foreground">{l.sellerName}</span>
                </td>
                <td className="py-2 pr-4 text-right font-semibold tabular-nums text-foreground">{money(l.price, locale)}</td>
                <td className="py-2 pr-4 text-right tabular-nums text-body">{money(l.perBag, locale)}</td>
                <td className="py-2 pr-4 text-right tabular-nums text-body">{money(l.perTonne, locale)}</td>
                <td className="py-2 text-right tabular-nums text-body">
                  {week === null ? '–' : week === 0 ? '0' : `${week > 0 ? '+' : '−'}${money(Math.abs(week), locale)}`}
                </td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

const W = 640
const H = 240
const PAD = 10
/** Room above the lines for the end-of-line numbers, so the highest one is never clipped by the viewBox. */
const PAD_TOP = 28
/** In viewBox units: the chart is capped at max-w-3xl (768 px), so this prints about 11 px on a phone and 22 px at full width. */
const LABEL_SIZE = 18

/**
 * One line per lot whose price changed, each from its own first day to today, as a plain server-rendered SVG (no chart
 * library, no client JavaScript).
 * ⚠️ PER LOT, NOT AN AGGREGATE (gate review, round 3): a daily low/median/high over the lots moved whenever a lot was listed
 * or withdrawn, and a new lot cut the history to its own first day. A lot's own line moves only when its price does, so the
 * chart, the 7-day column and "last price change" can never disagree. Lots that never moved are the table's flat rows.
 * ⚠️ GRADED LOTS ONLY (`chartLots`): a defect lot's far lower price would set the scale and flatten every graded line.
 * ⚠️ NUMBERED, WITH A LEGEND: one colour token for every line, so each line ends in its number and the list under the chart
 * names it — a hover `<title>` alone names nothing on a phone (gate review, round 4).
 */
// The rule lives in src/lib/infographics.ts, so the page's chart and its picture (/og/charts) can never pick different lots.
export { chartLots }

export function PriceChart({ lots, lang, locale }: { lots: readonly CoffeeLot[]; lang: string; locale: MoneyLocale }) {
  const moving = chartLots(lots)
  if (!moving.length) return null
  const days = [...new Set(moving.flatMap((l) => l.series.map((p) => p.day)))].sort()
  const prices = moving.flatMap((l) => l.series.map((p) => p.price))
  const lo = Math.min(...prices)
  const span = Math.max(...prices) - lo || 1
  const at = new Map(days.map((d, i) => [d, i]))
  const x = (day: string) => PAD + ((at.get(day) ?? 0) / Math.max(1, days.length - 1)) * (W - 2 * PAD)
  const y = (v: number) => PAD_TOP + (1 - (v - lo) / span) * (H - PAD_TOP - PAD)
  // Lots ending on the same point would print their numbers on top of each other: the first sits above the line, each later
  // one a full line further down (up instead, where down would leave the chart). PAD_TOP keeps the first one inside.
  const taken = new Map<string, number>()
  const labelY = (day: string, price: number) => {
    const key = `${day}:${price}`
    const n = taken.get(key) ?? 0
    taken.set(key, n + 1)
    const base = y(price) - 6
    return base + n * LABEL_SIZE <= H - 4 ? base + n * LABEL_SIZE : base - n * LABEL_SIZE
  }
  const name = (l: CoffeeLot) => (lang === 'vi' && l.titleVi ? l.titleVi : l.title)
  const dayLabel = (d: string) =>
    new Date(`${d}T12:00:00Z`).toLocaleDateString(lang === 'vi' ? 'vi-VN' : 'en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' })
  const first = dayLabel(days[0])
  const last = dayLabel(days[days.length - 1])
  const chartTitle = `${first} – ${last}: ${money(lo, locale)} – ${money(lo + span, locale)} / kg`
  return (
    <figure className="mt-4 max-w-3xl">
      <svg viewBox={`0 0 ${W} ${H}`} className="h-auto w-full text-accent-foreground" role="img" aria-labelledby="coffee-chart-title">
        <title id="coffee-chart-title">{chartTitle}</title>
        {moving.map((l, i) => {
          const end = l.series[l.series.length - 1]
          return (
            <g key={l.id}>
              <polyline points={l.series.map((p) => `${x(p.day)},${y(p.price)}`).join(' ')} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round">
                <title>{name(l)}</title>
              </polyline>
              <text x={x(end.day) - 4} y={labelY(end.day, end.price)} textAnchor="end" fontSize={LABEL_SIZE} className="fill-current font-semibold">{i + 1}</text>
            </g>
          )
        })}
      </svg>
      <figcaption className="mt-2 text-t-meta text-muted-foreground">
        <span className="flex justify-between gap-2 tabular-nums">
          <span>{first}</span>
          <Bilingual en="Price per kg, one line per lot whose price changed" vi="Giá mỗi kg, mỗi đường là một lô đã đổi giá" />
          <span>{last}</span>
        </span>
        <ol className="mt-2 grid gap-1 sm:grid-cols-2">
          {moving.map((l, i) => (
            <li key={l.id} className="text-body">
              {/* The line's own last point, so the legend and the line's end can never name two prices. */}
              <span className="font-semibold tabular-nums">{i + 1}</span> {name(l)}: {money(l.series[l.series.length - 1].price, locale)}
            </li>
          ))}
        </ol>
      </figcaption>
    </figure>
  )
}

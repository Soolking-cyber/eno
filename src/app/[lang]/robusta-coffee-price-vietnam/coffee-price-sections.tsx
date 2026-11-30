import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { formatMoneyFull, type MoneyLocale } from '@/lib/vnd'
import { changeOver, hasMovement } from '@/lib/coffee-prices'
import type { CoffeeLot } from './load-coffee-prices'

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
                  <span className="block text-t-meta text-muted-foreground">{l.sellerName}</span>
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
const H = 220
const PAD = 10

/**
 * One line per lot whose price changed, each from its own first day to today, as a plain server-rendered SVG (no chart
 * library, no client JavaScript).
 * ⚠️ PER LOT, NOT AN AGGREGATE (gate review, round 3): a daily low/median/high over the lots moved whenever a lot was listed
 * or withdrawn, and a new lot cut the history to its own first day. A lot's own line moves only when its price does, so the
 * chart, the 7-day column and "last price change" can never disagree. Lots that never moved are the table's flat rows.
 */
export function PriceChart({ lots, lang, locale }: { lots: readonly CoffeeLot[]; lang: string; locale: MoneyLocale }) {
  const moving = lots.filter((l) => hasMovement(l.series))
  if (!moving.length) return null
  const days = [...new Set(moving.flatMap((l) => l.series.map((p) => p.day)))].sort()
  const prices = moving.flatMap((l) => l.series.map((p) => p.price))
  const lo = Math.min(...prices)
  const span = Math.max(...prices) - lo || 1
  const at = new Map(days.map((d, i) => [d, i]))
  const x = (day: string) => PAD + ((at.get(day) ?? 0) / Math.max(1, days.length - 1)) * (W - 2 * PAD)
  const y = (v: number) => PAD + (1 - (v - lo) / span) * (H - 2 * PAD)
  const name = (l: CoffeeLot) => (lang === 'vi' && l.titleVi ? l.titleVi : l.title)
  const chartTitle = `${days[0]} – ${days[days.length - 1]}: ${money(lo, locale)} – ${money(lo + span, locale)} / kg`
  return (
    <figure className="mt-4">
      <svg viewBox={`0 0 ${W} ${H}`} className="h-auto w-full text-accent-foreground" role="img" aria-labelledby="coffee-chart-title">
        <title id="coffee-chart-title">{chartTitle}</title>
        {moving.map((l) => (
          <polyline key={l.id} points={l.series.map((p) => `${x(p.day)},${y(p.price)}`).join(' ')} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round">
            <title>{name(l)}</title>
          </polyline>
        ))}
      </svg>
      <figcaption className="mt-2 flex flex-wrap justify-between gap-2 text-t-meta text-muted-foreground tabular-nums">
        <span>{days[0]}</span>
        <span><Bilingual en="One line per lot whose price changed; price per kg" vi="Mỗi đường là một lô đã đổi giá; giá mỗi kg" /></span>
        <span>{days[days.length - 1]}</span>
      </figcaption>
    </figure>
  )
}

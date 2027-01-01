'use client'

import { useLanguage } from '@/context/language-context'
import { Bilingual, fillBilingual } from '@/components/marketplace/bilingual'
import { formatCalendarDay } from '@/lib/calendar-day'
import { roundForDisplay } from '@/lib/rent-index'
import type { RentalSizeRents } from '@/lib/rental-size-pages'
import { compactVnd } from '@/lib/vnd'
import { formatCountFull, type LinkedTier } from '../category-copy'
import { rentalsLinkedLede } from '../category-text'

/**
 * THE WORDS AND THE TABLE OF A RENTALS PAGE BY DISTRICT AND BEDROOMS (src/lib/rental-size-pages.ts). Client components with no clock, as
 * district-rent.tsx: the server counts and dates, so the first HTML holds every figure. ⚠️ LITERAL `tr()` PAIRS, so the harvester sees each.
 */
type Place = { en: string; vi: string }
type Bedrooms = 1 | 2

/** "1 bedroom": the crumb and the chip, whose neighbours name the district. */
export function RentalSizeName({ bedrooms }: { bedrooms: Bedrooms }) {
  const { tr } = useLanguage()
  return <>{bedrooms === 1 ? tr('1 bedroom', '1 phòng ngủ') : tr('2 bedrooms', '2 phòng ngủ')}</>
}

export function RentalSizeHeading({ bedrooms, place }: { bedrooms: Bedrooms; place: Place }) {
  return bedrooms === 1
    ? <Bilingual en="1-bedroom apartments for rent in {place}" vi="Cho thuê căn hộ 1 phòng ngủ tại {place}" values={{ place: place.en }} valuesVi={{ place: place.vi }} />
    : <Bilingual en="2-bedroom apartments for rent in {place}" vi="Cho thuê căn hộ 2 phòng ngủ tại {place}" values={{ place: place.en }} valuesVi={{ place: place.vi }} />
}

/** How many, where their listings open, and who is left out. ⛔ The last sentence stays: the cheapest homes of the district are not here. */
export function RentalSizeLede({ bedrooms, place, total, linked }: { bedrooms: Bedrooms; place: Place; total: number; linked: LinkedTier }) {
  const { tr } = useLanguage()
  const values = { place: place.en, n: formatCountFull(total, 'en') }
  const valuesVi = { place: place.vi, n: formatCountFull(total, 'vi') }
  return (
    <>
      {bedrooms === 1
        ? <Bilingual en="1-bedroom apartments for rent in {place} now: {n}." vi="Căn hộ 1 phòng ngủ đang cho thuê tại {place}: {n} căn." values={values} valuesVi={valuesVi} />
        : <Bilingual en="2-bedroom apartments for rent in {place} now: {n}." vi="Căn hộ 2 phòng ngủ đang cho thuê tại {place}: {n} căn." values={values} valuesVi={valuesVi} />}
      {linked !== 'none' && <> {rentalsLinkedLede(linked, total === 1, tr)}</>}
      {' '}{tr('Homes marked for Vietnamese tenants only are not counted here.', 'Không tính các căn chỉ dành cho khách thuê Việt Nam.')}
    </>
  )
}

/** The lowest and the median asking rent, and how many of the page's homes fit each budget. */
export function RentalSizeBudgets({ bedrooms, place, rents, asOf }: { bedrooms: Bedrooms; place: Place; rents: RentalSizeRents; asOf: { en: string; vi: string; iso: string } }) {
  const { lang, tr } = useLanguage()
  if (rents.lowest === null) return null
  const money = (n: number) => compactVnd(roundForDisplay(n), lang)
  const date = lang === 'vi' ? asOf.vi : lang === 'en' ? asOf.en : formatCalendarDay(asOf.iso, lang)
  return (
    <section className="mt-6 max-w-3xl border-t border-border pt-4" aria-labelledby="size-rent">
      <h2 id="size-rent" className="text-base font-bold text-foreground">
        {bedrooms === 1
          ? <Bilingual en="1-bedroom rent in {place}" vi="Giá thuê căn hộ 1 phòng ngủ tại {place}" values={{ place: place.en }} valuesVi={{ place: place.vi }} />
          : <Bilingual en="2-bedroom rent in {place}" vi="Giá thuê căn hộ 2 phòng ngủ tại {place}" values={{ place: place.en }} valuesVi={{ place: place.vi }} />}
      </h2>
      <p className="mt-2 text-sm text-body">
        {rents.median === null
          ? <Bilingual en="Lowest asking rent a month: {low}." vi="Giá chào thấp nhất mỗi tháng: {low}." values={{ low: money(rents.lowest) }} />
          : <Bilingual en="Lowest asking rent a month: {low}. Median: {mid}." vi="Giá chào thấp nhất mỗi tháng: {low}. Trung vị: {mid}." values={{ low: money(rents.lowest), mid: money(rents.median) }} />}
      </p>
      {rents.budgets.length > 0 && (
        <table className="mt-3 w-full text-sm">
          <caption className="pb-2 text-left text-t-meta text-muted-foreground">
            <Bilingual en="Homes by monthly budget, {date}" vi="Số căn theo ngân sách mỗi tháng, {date}" values={{ date }} />
          </caption>
          <thead>
            <tr className="text-left text-foreground">
              <th scope="col" className="pb-2 pr-3 font-semibold">{tr('Rent a month', 'Giá thuê mỗi tháng')}</th>
              <th scope="col" className="pb-2 text-right font-semibold">{tr('Homes', 'Số căn')}</th>
            </tr>
          </thead>
          <tbody>
            {rents.budgets.map((b) => (
              <tr key={b.max} className="border-t border-border">
                <th scope="row" className="py-2 pr-3 text-left font-semibold text-foreground">
                  {fillBilingual(tr('{price} or less', '{price} trở xuống'), '{price} or less', { price: compactVnd(b.max, lang) })}
                </th>
                <td className="py-2 text-right tabular-nums text-body">{formatCountFull(b.n, lang)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <p className="mt-3 text-t-meta text-muted-foreground">
        {tr('Asking prices from live listings, not signed rents.', 'Giá chào từ các tin đang đăng, không phải giá thuê đã ký.')}
      </p>
    </section>
  )
}

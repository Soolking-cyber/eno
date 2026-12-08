'use client'

import Link from 'next/link'
import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { fillBilingual } from '@/components/marketplace/bilingual'
import { ChoiceField, MoneyField, ResultWell, SelectField, useFieldPhase } from '@/components/marketplace/rent-tool-fields'
import { localizedHref } from '@/lib/lang-pinned'
import { RENT_CHECK_KINDS, rentPosition, type RentCheckData, type RentCheckKind } from '@/lib/rent-check'
import { MAX_MONTHLY_VND, readMoney } from '@/lib/rent-tools/calc'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'

type Tr = ReturnType<typeof useLanguage>['tr']

/** The kind's name as a choice. Literal pairs, so the harvest sees each. */
export function kindChoice(kind: RentCheckKind, tr: Tr): string {
  switch (kind) {
    case 'studio': return tr('Studio', 'Studio')
    case 'br1': return tr('1 bedroom', '1 phòng ngủ')
    case 'br2': return tr('2 bedrooms', '2 phòng ngủ')
    case 'br3plus': return tr('3+ bedrooms', 'Từ 3 phòng ngủ')
    // All apartments together: the figure a listing with no bedroom count is read against (src/lib/area-rent.ts).
    case 'apartment': return tr('Apartment, any size', 'Căn hộ, mọi loại')
    case 'house': return tr('Whole house', 'Nhà nguyên căn')
    default: return tr('Room', 'Phòng trọ')
  }
}

/**
 * The live checker: a district, a kind of home there with printed figures, and the rent asked. Every figure is the page's
 * snapshot (src/lib/rent-check.ts); nothing typed leaves the browser.
 */
export function RentChecker({ data, start }: { data: RentCheckData; start: { district: string; kind: RentCheckKind } | null }) {
  const { tr, lang } = useLanguage()
  const locale = moneyLocale(lang)
  const d = (n: number) => formatMoneyFull(n, '₫', locale)
  const [slug, setSlug] = useState(start?.district ?? data.districts[0]?.slug ?? '')
  const [picked, setPicked] = useState<RentCheckKind>(start?.kind ?? 'br1')
  const [rent, setRent] = useState('')
  const phase = useFieldPhase()
  const district = data.districts.find((x) => x.slug === slug) ?? data.districts[0]
  if (!district) return <ResultWell><p className="text-base text-body">{tr('The rent figures cannot be read right now. Try again in a few minutes.', 'Hiện chưa đọc được số liệu giá thuê. Vui lòng thử lại sau ít phút.')}</p></ResultWell>
  // Every kind some district prints. The picked one stays as the district changes: where it has too few listings, the result says so
  // (the index's dash), never another kind's figures (review, 2026-12-08: a 2-bedroom read against studios).
  const kinds = RENT_CHECK_KINDS.filter((k) => data.districts.some((x) => x.cells[k]))
  const kind = kinds.includes(picked) ? picked : kinds[0]
  const cell = district.cells[kind]
  // i18n-invariant: place names are never machine-translated (the rent index prints them the same way)
  const place = lang === 'vi' ? district.vi : district.en
  const rentR = readMoney(rent, { optional: true, max: MAX_MONTHLY_VND })
  const position = cell && rentR.ok && rentR.value > 0 ? rentPosition(cell, rentR.value) : null
  const asked = { rent: d(rentR.ok ? rentR.value : 0) }

  return (
    <form noValidate onSubmit={(e) => e.preventDefault()} aria-label={tr('HCMC rent check', 'Kiểm tra giá thuê nhà TP.HCM')}>
      <div className="grid gap-4">
        {/* i18n-invariant: each district's own name, Vietnamese or English, never machine-translated */}
        <SelectField id="rc-district" label={tr('District', 'Quận')} value={district.slug} onChange={setSlug} choices={data.districts.map((x) => ({ value: x.slug, label: lang === 'vi' ? x.vi : x.en }))} />
        <ChoiceField id="rc-kind" label={tr('Home', 'Loại nhà')} value={kind} onChange={(v) => setPicked(v as RentCheckKind)} choices={kinds.map((k) => ({ value: k, label: kindChoice(k, tr) }))} />
        <MoneyField
          id="rc-rent"
          label={tr('Rent you were asked, a month (optional)', 'Giá thuê được báo mỗi tháng (không bắt buộc)')}
          value={rent}
          onChange={setRent}
          read={rentR}
          shown={phase.shown('rc-rent')}
          onEnter={phase.onEnter('rc-rent')}
          onLeave={phase.onLeave('rc-rent')}
        />
      </div>
      <ResultWell>
        {cell ? (
          <>
            <p className="text-t-figure text-foreground">{d(cell.low)} – {d(cell.high)}</p>
            <p className="text-base text-body">{fillBilingual(tr('a month: what the middle half of {n} listings ask. Median {median}.', 'mỗi tháng: giá chào thuê của một nửa ở giữa trong {n} tin. Trung vị {median}.'), 'a month: what the middle half of {n} listings ask. Median {median}.', { n: formatInteger(cell.n, locale), median: d(cell.median) })}</p>
          </>
        ) : (
          <p className="text-base text-body">{tr('Too few listings of this kind here for a figure. Try another kind of home or a nearby district.', 'Loại nhà này ở đây có quá ít tin để đưa ra số liệu. Hãy thử loại nhà khác hoặc quận lân cận.')}</p>
        )}
        {position && (
          <p className="mt-3 text-base font-semibold text-foreground">
            {position === 'below'
              ? fillBilingual(tr('{rent} is below the typical range here.', '{rent} thấp hơn mức phổ biến ở đây.'), '{rent} is below the typical range here.', asked)
              : position === 'above'
                ? fillBilingual(tr('{rent} is above the typical range here.', '{rent} cao hơn mức phổ biến ở đây.'), '{rent} is above the typical range here.', asked)
                : fillBilingual(tr('{rent} is within the typical range here.', '{rent} nằm trong mức phổ biến ở đây.'), '{rent} is within the typical range here.', asked)}
          </p>
        )}
        <p className="mt-3 text-base">
          <Link href={localizedHref(`/c/rentals/${district.slug}`, lang)} className="font-semibold text-accent-foreground hover:underline">
            {fillBilingual(tr('Homes for rent in {place}', 'Nhà cho thuê ở {place}'), 'Homes for rent in {place}', { place })}
          </Link>
        </p>
      </ResultWell>
    </form>
  )
}

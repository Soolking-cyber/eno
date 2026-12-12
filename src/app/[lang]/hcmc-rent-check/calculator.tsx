'use client'

import Link from 'next/link'
import { useEffect, useState } from 'react'
import { useRouter } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { fillBilingual } from '@/components/marketplace/bilingual'
import { ChoiceField, MoneyField, ResultWell, SelectField, regroup, useFieldPhase } from '@/components/marketplace/rent-tool-fields'
import { hasPurpose } from '@/lib/consent'
import { useJourneyPending } from '@/components/marketplace/rental-journey-pending'
import { confirmedBudget, hasJourneyKeys, journeyQuery, parseJourney, type JourneyState } from '@/lib/rental-journey'
import { localizedHref } from '@/lib/lang-pinned'
import { RENT_CHECK_KINDS, rentPosition, type RentCheckData, type RentCheckKind } from '@/lib/rent-check'
import { MAX_MONTHLY_VND, readMoney, type Field } from '@/lib/rent-tools/calc'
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
/**
 * ⛔ THE CONFIRMED PICK TRAVELS (task 18): a district or a kind is confirmed when chosen, a budget when the field is left with an amount
 * that reads and is in range. Each confirmation replaces the URL with the explorer's own filter names (rental-journey.ts: a noindex state,
 * never a new page) so the server can read what is listed for it, and is kept for this tab (sessionStorage) so a language switch or a
 * return in the same tab finds it; across visits it is kept only with the personalization purpose (consent.ts `p`).
 * The rent the reader was ASKED is never in the URL or in storage: it stays in this form.
 */
const KEEP_KEY = 'eno:rent-journey'
/** Release control (default OFF), build-time: off = no budget field, no state URL, no stored pick, no router.replace (the tool as before the journey). */
const journeyOn = () => process.env.NEXT_PUBLIC_RENT_CHECK_JOURNEY === '1'
function keep(qs: string) {
  try { sessionStorage.setItem(KEEP_KEY, qs) } catch { /* private mode */ }
  try { if (hasPurpose('p')) localStorage.setItem(KEEP_KEY, qs); else localStorage.removeItem(KEEP_KEY) } catch { /* private mode */ }
}
function kept(): string | null {
  try { return sessionStorage.getItem(KEEP_KEY) } catch { /* private mode */ }
  return null
}
function keptAcrossVisits(): string | null {
  try { return hasPurpose('p') ? localStorage.getItem(KEEP_KEY) : null } catch { return null }
}

export function RentChecker({ data, start, initial = { district: null, kind: null, budget: null } }: { data: RentCheckData; start: { district: string; kind: RentCheckKind } | null; initial?: JourneyState }) {
  const { tr, lang } = useLanguage()
  const locale = moneyLocale(lang)
  const d = (n: number) => formatMoneyFull(n, '₫', locale)
  const router = useRouter()
  const { start: startNav } = useJourneyPending()
  const [slug, setSlug] = useState(initial.district ?? start?.district ?? data.districts[0]?.slug ?? '')
  const [picked, setPicked] = useState<RentCheckKind>(initial.kind ?? start?.kind ?? 'br1')
  const [budgetText, setBudgetText] = useState(initial.budget ? regroup(initial.budget, moneyLocale(lang)) : '')
  const [budget, setBudget] = useState<number | null>(initial.budget)
  const budgetRead = readMoney(budgetText, { optional: true, max: MAX_MONTHLY_VND })
  // A figure that reads but cannot be confirmed (0, or outside the index's monthly range) is an error in the field, never a quiet no-op.
  const budgetOutOfRange = budgetRead.ok && budgetText.trim() !== '' && confirmedBudget(budgetRead.value) === null
  const budgetR: Field<number> = budgetOutOfRange ? { ok: false, error: 'tooLarge' } : budgetRead
  const [rent, setRent] = useState('')
  const phase = useFieldPhase()
  const districtSlugs = data.districts.map((x) => x.slug)
  /** Confirm a pick: keep it and let the server read what is listed for it. */
  function confirm(next: JourneyState) {
    if (!journeyOn()) return
    const qs = journeyQuery(next).toString()
    keep(qs)
    // A transition: the panel below holds the previous pick's server props, and reads it as pending until the new ones render.
    startNav(() => router.replace(window.location.pathname + (qs ? `?${qs}` : ''), { scroll: false }))
  }
  useEffect(() => {
    // A return (this tab, or a later visit with personalization on) to the bare tool finds the confirmed pick again.
    if (!journeyOn()) return
    if (hasJourneyKeys(new URLSearchParams(window.location.search))) return
    const qs = kept() ?? keptAcrossVisits()
    if (!qs) return
    const back = parseJourney(new URLSearchParams(qs), districtSlugs)
    if (!back.district && !back.kind && back.budget === null) return
    if (back.district) setSlug(back.district)
    if (back.kind) setPicked(back.kind)
    if (back.budget !== null) { setBudget(back.budget); setBudgetText(regroup(back.budget, moneyLocale(lang))) }
    confirm(back)
  }, [])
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
        <SelectField id="rc-district" label={tr('District', 'Quận')} value={district.slug} onChange={(v) => { setSlug(v); confirm({ district: v, kind: picked, budget }) }} choices={data.districts.map((x) => ({ value: x.slug, label: lang === 'vi' ? x.vi : x.en }))} />
        <ChoiceField id="rc-kind" label={tr('Home', 'Loại nhà')} value={kind} onChange={(v) => { setPicked(v as RentCheckKind); confirm({ district: slug, kind: v as RentCheckKind, budget }) }} choices={kinds.map((k) => ({ value: k, label: kindChoice(k, tr) }))} />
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
        {journeyOn() && <MoneyField
          id="rc-budget"
          label={tr('Your monthly budget (optional)', 'Ngân sách thuê mỗi tháng của bạn (không bắt buộc)')}
          value={budgetText}
          onChange={setBudgetText}
          read={budgetR}
          message={budgetOutOfRange ? tr('Enter a monthly budget from 1,000,000 to 500,000,000 đồng, or leave it empty.', 'Nhập ngân sách thuê mỗi tháng từ 1.000.000 đến 500.000.000 đồng, hoặc để trống.') : undefined}
          shown={phase.shown('rc-budget')}
          onEnter={phase.onEnter('rc-budget')}
          onLeave={() => {
            phase.onLeave('rc-budget')()
            // Confirmed only when it reads and is in range. An empty field, or one the field itself flags (out of range, unreadable),
            // clears the confirmed budget, so the field and the URL / stock / saved alert can never disagree.
            const b = budgetRead.ok ? confirmedBudget(budgetRead.value) : null
            if (b !== null) { setBudgetText(regroup(b, moneyLocale(lang))); if (b !== budget) { setBudget(b); confirm({ district: slug, kind, budget: b }) } } // the field shows the confirmed (100,000-stepped) figure
            else if (budget !== null) { setBudget(null); confirm({ district: slug, kind, budget: null }) }
          }}
        />}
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

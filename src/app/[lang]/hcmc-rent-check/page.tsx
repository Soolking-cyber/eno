import type { Metadata } from 'next'
import { headers } from 'next/headers'
import { notFound } from 'next/navigation'
import { isBotRequest } from '@/lib/bot-ua'
import { IS_SERVICES } from '@/lib/edition'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { longCalendarDate } from '@/lib/calendar-day'
import { folderText } from '@/lib/i18n/folder-copy'
import { rentCheckData, rentCheckExample, type RentCheckData } from '@/lib/rent-check'
import { RENT_TOOLS } from '@/lib/rent-tools/registry'
import { ExampleRows, Inputs, Limits, P, RentToolPage, rentToolMetadata } from '@/components/marketplace/rent-tool-page'
import { loadRentIndex } from '../hcmc-rent-index/load-rent-index'
import { RentChecker } from './calculator'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { JourneyPendingProvider } from '@/components/marketplace/rental-journey-pending'
import { RentalJourneyPanel } from '@/components/marketplace/rental-journey-panel'
import { decideJourney, hasJourneyKeys, journeySearch, parseJourney, rentCheckRobots, type JourneyState } from '@/lib/rental-journey'
import { probeStockCached } from '@/lib/rental-journey-stock'
import { FAQS, INTRO, INTRO_UNKNOWN, KIND_PHRASE, META } from './copy'

/**
 * /hcmc-rent-check — is this rent high or low for the district and the kind of home? (owner, 2026-12-08: a price check from
 * eno.vn's own listings). Every figure is a /hcmc-rent-index cell from the same cached snapshot (src/lib/rent-check.ts), read per
 * request like the index page, so the two never print different figures for one cell. MARKETPLACE ONLY, like the other tools.
 */
export const dynamic = 'force-dynamic'

const SLUG = 'hcmc-rent-check'
/** ⛔ Release control NEXT_PUBLIC_RENT_CHECK_JOURNEY=1, default OFF: budget, journey panel, saved requirement, stock probe, state URLs. Off = the tool as before. */
const JOURNEY_ON = process.env.NEXT_PUBLIC_RENT_CHECK_JOURNEY === '1'

type SearchParams = Promise<Record<string, string | string[] | undefined>>

/** ⛔ A calculator state (any journey filter in the URL) is noindex, follow, canonical on the bare tool: rental-journey.ts header. */
export async function generateMetadata({ params, searchParams }: { params: Promise<{ lang: string }>; searchParams?: SearchParams }): Promise<Metadata> {
  const { lang } = await params
  await primeFolderCopy(lang)
  return rentToolMetadata(SLUG, lang, META, JOURNEY_ON ? rentCheckRobots((await searchParams) ?? {}) : undefined)
}

export default async function Page({ params, searchParams }: { params: Promise<{ lang: string }>; searchParams?: SearchParams }) {
  if (IS_SERVICES) notFound()
  const { lang } = await params
  const sp = (await searchParams) ?? {}
  await primeFolderCopy(lang)
  const locale = moneyLocale(lang)
  const d = (n: number) => formatMoneyFull(n, '₫', locale)
  const lookup = await loadRentIndex()
  const data: RentCheckData = lookup.known ? rentCheckData(lookup.index) : { asOf: '', districts: [] }
  const ex = rentCheckExample(data)
  const vi = locale === 'vi'
  // The reader's confirmed pick, from the explorer's own filter names; anything the explorer would not accept reads as unset.
  const picked = JOURNEY_ON ? parseJourney(sp, data.districts.map((x) => x.slug)) : { district: null, kind: null, budget: null }
  const state: JourneyState | null = JOURNEY_ON && hasJourneyKeys(sp) && picked.district
    ? { district: picked.district, kind: picked.kind ?? ex?.kind ?? 'br1', budget: picked.budget }
    : null
  // What is listed NOW for that pick; a failed read is "unknown", never "none".
  // Up to 10 COUNTs per state: remembered ~60 s per state, and never run for a crawler (it reads "unknown", like a failed read).
  const probe = state && !isBotRequest({ headers: await headers() }) ? await probeStockCached(state, null).catch(() => null) : null
  const verdict = state ? decideJourney(data, state, probe) : null
  // Every curated district's name (alternatives may name a district the index prints no cell for); only printed districts have a followed page.
  const names = Object.fromEntries(DISTRICTS.filter((x) => x.slug !== 'all').map((x) => [x.slug, { en: x.nameEn, vi: x.name }]))
  // en and vi write the date their own way; a language folder gets its own month name (the index page's LocalizedDate does the same).
  const date = !ex ? '' : lang === 'en' || vi
    ? new Date(data.asOf).toLocaleDateString(vi ? 'vi-VN' : 'en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' })
    : longCalendarDate(data.asOf, lang)
  const values = ex
    ? {
        kind: vi ? KIND_PHRASE[ex.kind].vi : folderText(KIND_PHRASE[ex.kind].en, lang),
        district: vi ? ex.district.vi : ex.district.en, // place names are never machine-translated
        n: formatInteger(ex.cell.n, locale), low: d(ex.cell.low), high: d(ex.cell.high), median: d(ex.cell.median), date,
      }
    : undefined

  const checker = <RentChecker data={data} start={ex ? { district: ex.district.slug, kind: ex.kind } : null} initial={picked} />
  const panel = state && verdict ? <RentalJourneyPanel state={state} verdict={verdict} asOf={ex ? date : ''} names={names} pageSlugs={data.districts.map((x) => x.slug)} savedSearch={journeySearch(state) as Record<string, unknown>} /> : null
  // ⛔ ONE provider around BOTH: the checker starts the navigation as a transition, the panel reads whether it is still in flight. Flag off: none.
  const journeyTree = JOURNEY_ON ? <JourneyPendingProvider>{checker}{panel}</JourneyPendingProvider> : <>{checker}{panel}</>

  return (
    <RentToolPage
      slug={SLUG}
      lang={lang}
      h1={RENT_TOOLS[SLUG].label}
      intro={ex ? INTRO : INTRO_UNKNOWN}
      introValues={values}
      calculator={journeyTree}
      how={
        <>
          <P c={{ en: 'The tool reads the homes for rent listed on eno.vn in Ho Chi Minh City, the same figures as the HCMC rent index. For the district and the kind of home you pick, it lines up their asking rents and shows the middle half (from the cheapest quarter’s top to the dearest quarter’s bottom) and the median. A rent you enter is then below, within or above that range.', vi: 'Công cụ đọc các tin cho thuê nhà ở TP.HCM trên eno.vn, cùng số liệu với chỉ số giá thuê nhà TP.HCM. Với quận và loại nhà bạn chọn, công cụ xếp các giá chào thuê và cho thấy một nửa ở giữa (bỏ một phần tư rẻ nhất và một phần tư đắt nhất) cùng giá trung vị. Giá thuê bạn nhập sẽ được so: thấp hơn, nằm trong hay cao hơn khoảng đó.' }} />
          <Inputs
            items={[
              { term: { en: 'District', vi: 'Quận' }, def: { en: 'Where the home is. Only districts with enough listings appear.', vi: 'Nơi có căn nhà. Chỉ hiện những quận có đủ tin đăng.' } },
              { term: { en: 'Home', vi: 'Loại nhà' }, def: { en: 'An apartment by its bedrooms, a whole house or a room. Pick the bedrooms when you know them: “any size” mixes every size, and is what a listing with no bedroom count is read against.', vi: 'Căn hộ theo số phòng ngủ, nhà nguyên căn hoặc phòng trọ. Biết số phòng ngủ thì chọn theo số phòng: “mọi loại” gộp mọi diện tích, dùng cho tin không ghi số phòng ngủ.' } },
              ...(JOURNEY_ON ? [{ term: { en: 'Budget', vi: 'Ngân sách' }, def: { en: 'Your monthly budget, optional. It is used only to check which homes listed now fit it; the range and the median do not change.', vi: 'Ngân sách thuê mỗi tháng của bạn, không bắt buộc. Chỉ dùng để xem những căn đang đăng nào vừa ngân sách; khoảng giá và giá trung vị không đổi.' } }] : []),
              { term: { en: 'Rent you were asked', vi: 'Giá thuê được báo' }, def: { en: 'The monthly rent in the offer, optional. Without it you still see the range.', vi: 'Giá thuê mỗi tháng chủ nhà đưa ra, không bắt buộc. Không nhập vẫn xem được khoảng giá.' } },
            ]}
          />
          <Limits
            items={[
              { en: 'These are asking rents on eno.vn, not signed contracts.', vi: 'Đây là giá chào thuê trên eno.vn, không phải giá trong hợp đồng đã ký.' },
              { en: 'A figure appears only where at least 10 listings back it.', vi: 'Số liệu chỉ hiện khi có ít nhất 10 tin.' },
              { en: 'It knows the district and the size, not the building, the floor or the furniture.', vi: 'Công cụ biết quận và loại căn, không biết tòa nhà, tầng hay nội thất.' },
            ]}
          />
        </>
      }
      example={
        ex ? (
          <>
            <P c={{ en: 'For {kind} in {district} ({date}):', vi: 'Với {kind} ở {district} ({date}):' }} values={values} />
            <ExampleRows
              rows={[
                { label: { en: 'Middle half of asking rents', vi: 'Một nửa ở giữa của giá chào thuê' }, value: `${d(ex.cell.low)} – ${d(ex.cell.high)}`, strong: true },
                { label: { en: 'Median asking rent', vi: 'Giá chào thuê trung vị' }, value: d(ex.cell.median), strong: true },
                { label: { en: 'Listings', vi: 'Số tin' }, value: formatInteger(ex.cell.n, locale) },
              ]}
            />
          </>
        ) : (
          <P c={INTRO_UNKNOWN} />
        )
      }
      faqs={FAQS}
      related={['rentIndex', 'rentals']}
    />
  )
}

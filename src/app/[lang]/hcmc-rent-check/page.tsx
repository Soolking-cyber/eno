import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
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
import { FAQS, INTRO, INTRO_UNKNOWN, KIND_PHRASE, META } from './copy'

/**
 * /hcmc-rent-check — is this rent high or low for the district and the kind of home? (owner, 2026-12-08: a price check from
 * eno.vn's own listings). Every figure is a /hcmc-rent-index cell from the same cached snapshot (src/lib/rent-check.ts), read per
 * request like the index page, so the two never print different figures for one cell. MARKETPLACE ONLY, like the other tools.
 */
export const dynamic = 'force-dynamic'

const SLUG = 'hcmc-rent-check'

export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  await primeFolderCopy(lang)
  return rentToolMetadata(SLUG, lang, META)
}

export default async function Page({ params }: { params: Promise<{ lang: string }> }) {
  if (IS_SERVICES) notFound()
  const { lang } = await params
  await primeFolderCopy(lang)
  const locale = moneyLocale(lang)
  const d = (n: number) => formatMoneyFull(n, '₫', locale)
  const lookup = await loadRentIndex()
  const data: RentCheckData = lookup.known ? rentCheckData(lookup.index) : { asOf: '', districts: [] }
  const ex = rentCheckExample(data)
  const vi = locale === 'vi'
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

  return (
    <RentToolPage
      slug={SLUG}
      lang={lang}
      h1={RENT_TOOLS[SLUG].label}
      intro={ex ? INTRO : INTRO_UNKNOWN}
      introValues={values}
      calculator={<RentChecker data={data} start={ex ? { district: ex.district.slug, kind: ex.kind } : null} />}
      how={
        <>
          <P c={{ en: 'The tool reads the homes for rent listed on eno.vn in Ho Chi Minh City, the same figures as the HCMC rent index. For the district and the kind of home you pick, it lines up their asking rents and shows the middle half (from the cheapest quarter’s top to the dearest quarter’s bottom) and the median. A rent you enter is then below, within or above that range.', vi: 'Công cụ đọc các tin cho thuê nhà ở TP.HCM trên eno.vn, cùng số liệu với chỉ số giá thuê nhà TP.HCM. Với quận và loại nhà bạn chọn, công cụ xếp các giá chào thuê và cho thấy một nửa ở giữa (bỏ một phần tư rẻ nhất và một phần tư đắt nhất) cùng giá trung vị. Giá thuê bạn nhập sẽ được so: thấp hơn, nằm trong hay cao hơn khoảng đó.' }} />
          <Inputs
            items={[
              { term: { en: 'District', vi: 'Quận' }, def: { en: 'Where the home is. Only districts with enough listings appear.', vi: 'Nơi có căn nhà. Chỉ hiện những quận có đủ tin đăng.' } },
              { term: { en: 'Home', vi: 'Loại nhà' }, def: { en: 'An apartment by its bedrooms, a whole house or a room. Pick the bedrooms when you know them: “any size” mixes every size, and is what a listing with no bedroom count is read against.', vi: 'Căn hộ theo số phòng ngủ, nhà nguyên căn hoặc phòng trọ. Biết số phòng ngủ thì chọn theo số phòng: “mọi loại” gộp mọi diện tích, dùng cho tin không ghi số phòng ngủ.' } },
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

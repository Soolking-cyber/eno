import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { LocalizedDate } from '@/components/marketplace/localized-date'
import { ArrowRight } from '@/components/ui/icons'
import { formatMoneyFull, groupVnd, type MoneyLocale } from '@/lib/vnd'
import { roundForDisplay } from '@/lib/rent-index'
import { vnIsoDay } from '@/lib/calendar-day'
import { localizedHref } from '@/lib/lang-pinned'
import { districtPageHref, rentCheckHref, rentCheckJourneyOn } from '@/lib/rental-journey'
import {
  EXCLUDED_ORDER, REF_BANDS, derivedFigures, referenceFreshness, type RefAggregate, type RefBand, type RefCell, type RefExcluded,
} from '@/lib/rent-reference'
import type { Approval } from '@/lib/rent-reference-store'

/**
 * THE DATED DISTRICT x BEDROOM COMPARISON (task 21), rendered ONLY from a stored `RefAggregate` — every number on it is in the file the reader can
 * download (`?revision=<id>`), and the percentage differences are `derivedFigures(agg)`, recomputable from that file alone.
 * ⛔ Shown on /hcmc-rent-index only with RENT_REFERENCE_ASSET=1 AND an approved revision; the staff preview renders the same component with `preview`.
 * ⚠️ NUMBERS STAY OUTSIDE THE TRANSLATED SENTENCES (every `<Bilingual>` below is a fixed string).
 */
/** An approval's day in Ho Chi Minh City: `approvedAt` is a UTC timestamp, so its first ten characters name yesterday for anything approved before 07:00. */
const approvedDay = (iso: string): string => { const d = new Date(iso); return Number.isNaN(d.getTime()) ? iso.slice(0, 10) : vnIsoDay(d) }
/** The index page's own date format (page.tsx snapshotOpts): "13 December 2026" / vi-VN long. */
const ASOF_OPTS: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }

const BAND_LABEL: Record<RefBand, { en: string; vi: string }> = {
  studio: { en: 'Studio', vi: 'Studio' },
  br1: { en: '1 bedroom', vi: '1 phòng ngủ' },
  br2: { en: '2 bedrooms', vi: '2 phòng ngủ' },
  br3plus: { en: '3 or more bedrooms', vi: 'Từ 3 phòng ngủ' },
  nobed: { en: 'No bedroom count', vi: 'Không ghi số phòng ngủ' },
}
const EXCLUDED_LABEL: Record<keyof RefExcluded, { en: string; vi: string }> = {
  notResidential: { en: 'Not an apartment, house or room (offices, vehicles, nightly stays)', vi: 'Không phải căn hộ, nhà hay phòng (văn phòng, xe, lưu trú theo đêm)' },
  notForRent: { en: 'A renter looking for a place, not a place for rent', vi: 'Người cần thuê nhà, không phải nhà cho thuê' },
  currency: { en: 'Priced in a currency other than đồng', vi: 'Giá không tính bằng đồng' },
  unit: { en: 'Not a monthly price', vi: 'Không phải giá theo tháng' },
  commercial: { en: 'A house with no bedroom count (counted as commercial)', vi: 'Nhà không ghi số phòng ngủ (xem là mặt bằng kinh doanh)' },
  belowBand: { en: 'Below the monthly band (1,000,000 ₫)', vi: 'Dưới ngưỡng giá tháng (1.000.000 ₫)' },
  aboveBand: { en: 'Above the monthly band (500,000,000 ₫)', vi: 'Trên ngưỡng giá tháng (500.000.000 ₫)' },
  crossPosted: { en: 'Duplicates: the same home posted on a second source (counted once)', vi: 'Tin trùng: cùng một căn đăng ở nguồn thứ hai (chỉ tính một lần)' },
  importPastWindow: { en: 'Imported listings older than their source window', vi: 'Tin nhập từ trang khác đã quá thời hạn của nguồn' },
}

const money = (n: number, locale: MoneyLocale) => formatMoneyFull(roundForDisplay(n), '₫', locale)

function Figure({ c, pct, locale }: { c: RefCell; pct: number | null; locale: MoneyLocale }) {
  if (c.status !== 'published' || c.n === null) {
    return (
      <span className="text-muted-foreground" title="">
        <span aria-hidden="true">—</span>
        <span className="sr-only"><Bilingual en="Not shown: too few listings to publish" vi="Không hiển thị: quá ít tin để công bố" /></span>
      </span>
    )
  }
  return (
    <span className="block">
      {c.median !== null ? <span className="block font-semibold text-foreground">{money(c.median, locale)}</span> : null}{' '}
      <span className="block text-t-meta text-body">
        {groupVnd(String(c.n), locale)} <Bilingual en="listings" vi="tin" />
        {pct !== null && <> · {pct > 0 ? '+' : ''}{pct}%</>}
      </span>
    </span>
  )
}

export function RentReferenceSection({ aggregate: agg, approval, history, lang, locale, now, preview = false }: {
  aggregate: RefAggregate; approval: Approval | null; history: Approval[]; lang: string; locale: MoneyLocale; now: number; preview?: boolean
}) {
  const fresh = referenceFreshness(agg.period.asOf, now)
  const pct = new Map(derivedFigures(agg).map((d) => [`${d.district}|${d.band}`, d.vsCityPct]))
  const rows = [agg.city, ...agg.districts]
  const csv = `/hcmc-rent-index.csv?revision=${agg.revision}`
  return (
    <section className="mt-12" aria-labelledby="reference" data-revision={agg.revision}>
      <h2 id="reference" className="h-section h-phone-section text-foreground mb-1">
        <Bilingual en="Asking rent by district and bedrooms: dated comparison" vi="Giá thuê chào theo quận và số phòng ngủ: bảng so sánh theo ngày" />
      </h2>
      {preview && (
        <p role="note" className="mb-2 max-w-prose rounded-lg border border-border bg-muted px-3 py-2 text-sm font-semibold text-foreground">
          <Bilingual en="Staff preview: not public until a person approves this revision." vi="Bản xem trước cho nhân viên: chưa công khai cho đến khi có người duyệt bản này." />
        </p>
      )}
      <p className="mb-1 flex flex-wrap gap-x-4 gap-y-1 text-sm text-body">
        <span><Bilingual en="Data as of" vi="Số liệu tại ngày" />: <strong className="font-semibold text-foreground"><LocalizedDate iso={agg.period.asOf} options={ASOF_OPTS} enText={new Date(agg.period.asOf).toLocaleDateString('en-GB', ASOF_OPTS)} viText={new Date(agg.period.asOf).toLocaleDateString('vi-VN', ASOF_OPTS)} /></strong></span>
        <span><Bilingual en="Revision" vi="Bản số liệu" />: <code className="text-foreground">{agg.revision}</code></span>
        <span><Bilingual en="Rules version" vi="Phiên bản quy tắc" />: {agg.rulesVersion}</span>
      </p>
      {fresh.state === 'stale' && (
        <p role="alert" className="mb-3 max-w-prose rounded-lg border border-border bg-muted px-3 py-2 text-sm font-semibold text-foreground">
          <Bilingual en="Stale data: this comparison is older than the update limit. Treat it as history, not as current rents." vi="Số liệu đã cũ: bảng này quá hạn cập nhật. Hãy xem như số liệu lịch sử, không phải giá thuê hiện tại." />
          {' '}({fresh.ageDays} / {fresh.limitDays} <Bilingual en="days" vi="ngày" />)
        </p>
      )}
      <p className="mb-4 max-w-prose text-sm text-body">
        <Bilingual
          en="Median monthly asking rent of apartments by district and bedrooms, with the number of listings behind each figure and its difference from the city median. A dash means the figure is not shown: the group is under the publishing threshold, or a second figure is hidden so it cannot be worked out by subtraction."
          vi="Giá thuê chào trung vị theo tháng của căn hộ theo quận và số phòng ngủ, kèm số tin làm nên mỗi số liệu và mức chênh so với trung vị cả thành phố. Dấu gạch nghĩa là số liệu không được hiển thị: nhóm dưới ngưỡng công bố, hoặc một số liệu thứ hai bị ẩn để không thể tính ngược bằng phép trừ."
        />
      </p>
      <div className="relative max-w-5xl overflow-x-auto">
        <table className="w-full min-w-[40rem] text-sm">
          <thead>
            <tr className="text-left text-t-meta text-muted-foreground">
              <th scope="col" className="pb-2 pr-4 font-semibold"><Bilingual en="District" vi="Quận" /></th>
              {REF_BANDS.map((b) => (
                <th key={b} scope="col" className="pb-2 pl-3 text-right font-semibold"><Bilingual en={BAND_LABEL[b].en} vi={BAND_LABEL[b].vi} /></th>
              ))}
              <th scope="col" className="pb-2 pl-3 text-right font-semibold"><Bilingual en="All apartments" vi="Mọi căn hộ" /></th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const isCity = r.slug === 'all'
              const linkable = !isCity && r.total.status === 'published'
              const name = lang === 'vi' ? r.name : r.nameEn
              return (
                <tr key={r.slug} className="border-t border-border align-top">
                  <th scope="row" className="py-2 pr-4 text-left font-semibold text-foreground">
                    {linkable ? <Link href={districtPageHref(r.slug, lang)} className="text-accent-foreground hover:underline">{name}</Link> : name}
                    {/* Only while the rent check reads a state (rentCheckJourneyOn): off, this link could not open the row's district. */}
                    {linkable && rentCheckJourneyOn() && ' '}
                    {linkable && rentCheckJourneyOn() && (
                      <span className="mt-1 flex flex-wrap gap-x-3 text-t-meta font-semibold">
                        <Link href={rentCheckHref({ district: r.slug, kind: 'apartment', budget: null }, lang)} rel="nofollow" prefetch={false} className="text-accent-foreground hover:underline">
                          <Bilingual en="Check a rent" vi="Kiểm tra giá thuê" />
                        </Link>
                      </span>
                    )}
                  </th>
                  {r.cells.map((c) => (
                    <td key={c.band} className="py-2 pl-3 text-right"><Figure c={c} pct={isCity ? null : pct.get(`${r.slug}|${c.band}`) ?? null} locale={locale} /></td>
                  ))}
                  <td className="py-2 pl-3 text-right">
                    {r.total.status === 'published' && r.total.n !== null
                      ? <span className="text-t-meta text-body">{groupVnd(String(r.total.n), locale)} <Bilingual en="listings" vi="tin" /></span>
                      : <><span className="text-muted-foreground" aria-hidden="true">—</span><span className="sr-only"><Bilingual en="Not shown: too few listings to publish" vi="Không hiển thị: quá ít tin để công bố" /></span></>}
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-x-6 gap-y-2">
        <a href={csv} download className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
          <Bilingual en="Download this revision (CSV)" vi="Tải bản số liệu này (CSV)" /> <ArrowRight className="h-4 w-4" />
        </a>
        <a href={`${csv}&format=json`} download className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
          <Bilingual en="Full aggregate (JSON)" vi="Toàn bộ số liệu tổng hợp (JSON)" /> <ArrowRight className="h-4 w-4" />
        </a>
        <Link href={localizedHref('/c/rentals', lang)} className="inline-flex items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
          <Bilingual en="Browse rentals" vi="Xem nhà cho thuê" /> <ArrowRight className="h-4 w-4" />
        </Link>
      </div>

      <h3 className="mt-8 text-base font-bold text-foreground"><Bilingual en="How this comparison was made" vi="Cách lập bảng này" /></h3>
      <div className="mt-2 max-w-3xl space-y-2 text-sm leading-relaxed text-body">
        <p>
          <Bilingual en="Data period: all live, verified rental listings in Ho Chi Minh City on the date above. An imported listing counts only if it was posted inside its source's window:" vi="Kỳ số liệu: mọi tin cho thuê còn đăng và đã xác minh ở TP.HCM vào ngày nêu trên. Tin nhập từ trang khác chỉ được tính nếu đăng trong thời hạn của nguồn:" />
          {' '}{agg.period.defaultWindowDays}–{agg.period.longestWindowDays} <Bilingual en="days." vi="ngày." />
        </p>
        <p><Bilingual en="Duplicates: the same home posted by two sources is counted once, and only when their photos prove it is the same unit. Price and area alone never merge two homes." vi="Tin trùng: cùng một căn do hai nguồn đăng chỉ tính một lần, và chỉ khi ảnh chứng minh đó là cùng một căn. Chỉ trùng giá và diện tích thì không bao giờ gộp." /></p>
        <p>
          <Bilingual en="Cutoff: a group under" vi="Ngưỡng: nhóm dưới" /> {agg.floor} <Bilingual en="listings is never shown, and when hiding it would leave it recoverable by subtraction from a published total, one more figure on the same line is hidden too." vi="tin không bao giờ được hiển thị, và khi việc ẩn đó có thể bị tính ngược bằng phép trừ từ một tổng đã công bố, một số liệu khác cùng hàng hoặc cột cũng bị ẩn." />
        </p>
        <p><Bilingual en="Medians are of asking rents to the nearest 1,000 ₫ and are shown to the nearest 100,000 ₫. A studio is an apartment listed as Studio or Duplex with 1 bedroom. Houses and rooms are not part of this comparison." vi="Trung vị tính trên giá chào thuê theo mức 1.000 ₫ gần nhất và hiển thị theo mức 100.000 ₫ gần nhất. Studio là căn hộ đăng loại Studio hoặc Duplex với 1 phòng ngủ. Nhà và phòng không nằm trong bảng này." /></p>
        <p><strong className="font-semibold text-foreground"><Bilingual en="Limitations:" vi="Hạn chế:" /></strong>{' '}<Bilingual en="these are asking rents, not contract rents. Listings are a sample of what is advertised on eno.vn and its sources, not every home in the city, and a district with few listings is not shown." vi="đây là giá chào thuê, không phải giá trong hợp đồng. Tin đăng chỉ là mẫu các căn được quảng cáo trên eno.vn và các nguồn của nó, không phải mọi căn trong thành phố, và quận có ít tin sẽ không được hiển thị." /></p>
        <p><Bilingual en="To reproduce a figure, download the CSV or JSON of this revision: every number above, the totals, and the supply counts below are in it, and the revision code is a digest of its contents." vi="Để kiểm tra lại một số liệu, hãy tải CSV hoặc JSON của bản này: mọi số ở trên, các tổng và số tin ở dưới đều có trong đó, và mã bản số liệu là chuỗi băm của nội dung." /></p>
        <p><Bilingual en="Credit is welcome but optional: eno.vn Rent Index, with a link to this page (a nofollow link is fine), under CC BY 4.0." vi="Ghi nguồn được hoan nghênh nhưng không bắt buộc: eno.vn Rent Index, kèm liên kết đến trang này (liên kết nofollow cũng được), theo giấy phép CC BY 4.0." /></p>
      </div>

      <h3 className="mt-8 text-base font-bold text-foreground"><Bilingual en="Listings read and left out" vi="Số tin đã đọc và số tin bị loại" /></h3>
      <dl className="mt-2 grid max-w-3xl grid-cols-[1fr_auto] gap-x-6 gap-y-1 text-sm text-body">
        <dt><Bilingual en="Listings read" vi="Tin đã đọc" /></dt><dd className="text-right">{groupVnd(String(agg.supply.read), locale)}</dd>
        {EXCLUDED_ORDER.map((k) => (
          <div key={k} className="contents">
            <dt><Bilingual en={EXCLUDED_LABEL[k].en} vi={EXCLUDED_LABEL[k].vi} /></dt>
            <dd className="text-right">{groupVnd(String(agg.supply.excluded[k]), locale)}</dd>
          </div>
        ))}
        <dt className="font-semibold text-foreground"><Bilingual en="Counted (all kinds of home, city-wide)" vi="Được tính (mọi loại nhà, toàn thành phố)" /></dt>
        <dd className="text-right font-semibold text-foreground">{groupVnd(String(agg.supply.used), locale)}</dd>
      </dl>

      <h3 className="mt-8 text-base font-bold text-foreground"><Bilingual en="Approval and correction history" vi="Lịch sử duyệt và sửa" /></h3>
      {approval && (
        <p className="mt-2 max-w-3xl text-sm text-body">
          <Bilingual en="Approved on" vi="Được duyệt ngày" /> {approvedDay(approval.approvedAt)}.
        </p>
      )}
      {history.length === 0 ? (
        <p className="mt-2 text-sm text-body"><Bilingual en="No entries yet." vi="Chưa có mục nào." /></p>
      ) : (
        <ol className="mt-2 max-w-3xl space-y-2 text-sm text-body">
          {history.map((h) => (
            <li key={h.id} className="border-t border-border pt-2">
              <span className="font-semibold text-foreground">{approvedDay(h.approvedAt)}</span>{' · '}<code>{h.revision}</code>{' · '}
              {h.kind === 'initial'
                ? <Bilingual en="First publication" vi="Công bố lần đầu" />
                : (
                  <>
                    <Bilingual en="Correction" vi="Sửa số liệu" />{h.supersedes && <> (<Bilingual en="replaces" vi="thay thế" /> <code>{h.supersedes}</code>)</>}
                    {h.change.cellsChanged !== undefined && (
                      <> {' · '}{h.change.cellsChanged} / {h.change.cellsTotal} <Bilingual en="figures changed; listings read" vi="số liệu thay đổi; số tin đã đọc" /> {h.change.readBefore} → {h.change.readAfter}</>
                    )}
                    {h.reason && <> {' · '}<Bilingual en="Why" vi="Lý do" />: {h.reason}</>}
                  </>
                )}
            </li>
          ))}
        </ol>
      )}
    </section>
  )
}


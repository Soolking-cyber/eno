'use client'

import Link from 'next/link'
import * as React from 'react'
import { useEffect, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { fillBilingual } from '@/components/marketplace/bilingual'
import { kindChoice } from '@/app/[lang]/hcmc-rent-check/calculator'
import { districtPageHref, homesHref, hasJourneyKeys, journeyQuery, parseJourney, type JourneyState, type JourneyVerdict } from '@/lib/rental-journey'
import { useJourneyPending } from '@/components/marketplace/rental-journey-pending'
import { beaconJourney } from '@/lib/rental-journey-beacon'
import { MIN_CELL_N } from '@/lib/rent-index'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'

/**
 * WHAT IS LISTED NOW, FOR THE PICK ON THE RENT CHECK (task 18). Reads a verdict the server computed from live listings
 * (src/lib/rental-journey.ts decideJourney); it only chooses words and links.
 * ⛔ NEVER SILENT WIDENING: a result with no match says so first; nearby districts, the next size and a budget hint are offered as
 * clearly separate links the reader chooses, each carrying exactly the filters it names.
 * ⛔ A SAVED REQUIREMENT IS CONSENT-GATED: an unticked box, an explicit button, the reader's own account (the existing saved search
 * and its alerts, /api/saved-searches). Nothing is saved or shared by looking at this page; sellers never see it.
 * Every link to a calculator state is rel="nofollow" prefetch={false}: a state is not a page (rental-journey.ts header).
 */
export type PanelNames = Record<string, { en: string; vi: string }>

export function RentalJourneyPanel({ state, verdict, asOf, names, pageSlugs, savedSearch }: {
  state: JourneyState
  verdict: JourneyVerdict
  /** The index snapshot's day, formatted on the server; '' when the index is unreadable. */
  asOf: string
  /** Every curated district's name (a place name is never machine-translated). */
  names: PanelNames
  /** Districts whose page is at the indexing floor (the rent check prints a cell for them): the only ones linked as followed district pages. */
  pageSlugs: string[]
  /** The saved-search payload of this pick, built on the server from the same filters as the link. */
  savedSearch: Record<string, unknown>
}) {
  const { tr, lang } = useLanguage()
  const locale = moneyLocale(lang)
  const d = (n: number) => formatMoneyFull(n, '₫', locale)
  // i18n-invariant: place names are never machine-translated
  const place = (slug: string | null) => (slug && names[slug] ? (lang === 'vi' ? names[slug].vi : names[slug].en) : '')
  const kind = state.kind ?? 'apartment'
  // ⛔ The pickers above changed but this panel still holds the previous pick's props: nothing here may act on them until they land.
  const { pending } = useJourneyPending()

  useEffect(() => {
    if (verdict.stock === 'none') beaconJourney('empty_result', state.district, kind)
  }, [verdict.stock, state.district, kind])

  const homes = (s: JourneyState) => homesHref(s, lang)
  /** A district in `pageSlugs` has a printed cell (>= 10 listings), so its page is at the indexing floor and may be linked followed. */
  const hasPage = (slug: string | null): slug is string => !!slug && pageSlugs.includes(slug)
  const filteredLink = (s: JourneyState, label: React.ReactNode, onClick?: () => void) => pending ? (
    <span aria-disabled="true" className="font-semibold text-body">{label}</span>
  ) : (
    <Link href={homes(s)} rel="nofollow" prefetch={false} onClick={onClick} className="font-semibold text-accent-foreground hover:underline">{label}</Link>
  )
  // The district's own page is already linked from the result card above ("Homes for rent in X", same URL): only the filtered list is added here.
  const seeHomes = filteredLink(state, tr('See these homes with your filters', 'Xem các căn này theo bộ lọc của bạn'))

  return (
    <section className="mt-6 max-w-3xl" aria-labelledby="rj-title" aria-busy={pending} data-journey-stock={verdict.stock} data-journey-pending={pending ? '1' : undefined}>
      <h2 id="rj-title" className="text-base font-bold text-foreground">{tr('Homes listed now', 'Các căn đang được đăng')}</h2>

      {pending && <p role="status" className="mt-2 text-sm font-semibold text-foreground">{tr('Updating for your new pick…', 'Đang cập nhật theo lựa chọn mới của bạn…')}</p>}

      {verdict.stock === 'match' && (
        <p className="mt-2 text-base text-body">
          {fillBilingual(
            tr('Homes matching your pick are listed on eno.vn now. Check with the landlord that the one you like is still available before you go.', 'Hiện có các căn khớp với lựa chọn của bạn trên eno.vn. Hãy hỏi chủ nhà căn bạn thích còn trống không trước khi đi xem.'),
            'Homes matching your pick are listed on eno.vn now. Check with the landlord that the one you like is still available before you go.', {},
          )}{' '}
          {seeHomes}
        </p>
      )}

      {verdict.stock === 'unknown' && (
        <p className="mt-2 text-base text-body">
          {tr('We cannot check what is listed right now. The figures above still stand; try the list of homes directly.', 'Hiện chưa kiểm tra được các căn đang đăng. Số liệu phía trên vẫn đúng; bạn có thể xem thẳng danh sách.')}{' '}
          {seeHomes}
        </p>
      )}

      {verdict.stock === 'none' && (
        <div className="mt-2 grid gap-3 text-base text-body">
          <p className="font-semibold text-foreground">
            {tr('No active home matches exactly what you picked right now.', 'Hiện không có căn đang đăng nào khớp đúng lựa chọn của bạn.')}
          </p>
          <p>{tr('Nothing below has been added to your search. Each link opens its own list, and you choose.', 'Những gợi ý dưới đây chưa được thêm vào tìm kiếm của bạn. Mỗi liên kết mở một danh sách riêng, bạn tự chọn.')}</p>
          {verdict.alternatives.nearby.length > 0 && (
            <p>
              {tr('Nearby districts with homes in your budget:', 'Quận lân cận có căn trong ngân sách của bạn:')}{' '}
              {verdict.alternatives.nearby.map((a, i) => (
                <span key={a.slug}>
                  {i > 0 && ' · '}
                  {hasPage(a.slug) ? (
                    <>
                      <Link href={districtPageHref(a.slug, lang)} onClick={() => beaconJourney('alternative_opened', a.slug, kind)} className="font-semibold text-accent-foreground hover:underline">
                        {place(a.slug)}
                      </Link>{' ('}
                      {filteredLink({ ...state, district: a.slug }, `${formatInteger(a.n, locale)} ${tr('in your filters', 'theo bộ lọc')}`)}
                      {')'}
                    </>
                  ) : (
                    filteredLink({ ...state, district: a.slug }, `${place(a.slug)} (${formatInteger(a.n, locale)})`, () => beaconJourney('alternative_opened', a.slug, kind))
                  )}
                </span>
              ))}
            </p>
          )}
          {verdict.alternatives.adjacent.length > 0 && (
            <p>
              {tr('The next size, in the same district:', 'Cỡ căn kế bên, trong cùng quận:')}{' '}
              {verdict.alternatives.adjacent.map((a, i) => (
                <span key={a.kind}>
                  {i > 0 && ' · '}
                  {filteredLink({ ...state, kind: a.kind }, `${kindChoice(a.kind, tr)} (${formatInteger(a.n, locale)})`, () => beaconJourney('alternative_opened', state.district, a.kind))}
                </span>
              ))}
            </p>
          )}
          {verdict.alternatives.budgetHint && (verdict.alternatives.budgetHint.cheapestNow !== null || verdict.alternatives.budgetHint.middleHalfLow !== null) && (
            <p>
              {verdict.alternatives.budgetHint.cheapestNow !== null
                ? fillBilingual(tr('The cheapest matching home listed now asks {rent} a month, above your budget.', 'Căn khớp rẻ nhất đang đăng chào {rent} mỗi tháng, cao hơn ngân sách của bạn.'), 'The cheapest matching home listed now asks {rent} a month, above your budget.', { rent: d(verdict.alternatives.budgetHint.cheapestNow) })
                : fillBilingual(tr('The middle half of asking rents starts at {rent} a month.', 'Một nửa ở giữa của giá chào thuê bắt đầu từ {rent} mỗi tháng.'), 'The middle half of asking rents starts at {rent} a month.', { rent: d(verdict.alternatives.budgetHint.middleHalfLow as number) })}
            </p>
          )}
          {verdict.alternatives.unknownBedrooms > 0 && (
            <p>
              {fillBilingual(tr('{n} listed apartments in this district do not say how many bedrooms they have, so they are not counted as a match. Ask the landlord.', '{n} căn hộ đang đăng ở quận này không ghi số phòng ngủ nên không được tính là khớp. Hãy hỏi chủ nhà.'), '{n} listed apartments in this district do not say how many bedrooms they have, so they are not counted as a match. Ask the landlord.', { n: formatInteger(verdict.alternatives.unknownBedrooms, locale) })}
            </p>
          )}
          {/* keyed on the pick: a saved or ticked state belongs to ONE search, never to the next pick (router.replace keeps client state) */}
          <SaveRequirement key={JSON.stringify(savedSearch)} savedSearch={savedSearch} state={state} kind={kind} pending={pending} pageSlugs={pageSlugs} />
        </div>
      )}

      <Explain verdict={verdict} asOf={asOf} />
    </section>
  )
}

/** Asking rents, the data date, the sample, and why a live count differs from the index. */
function Explain({ verdict, asOf }: { verdict: JourneyVerdict; asOf: string }) {
  const { tr, lang } = useLanguage()
  const locale = moneyLocale(lang)
  return (
    <div className="mt-4 grid gap-2 text-sm text-body">
      <p>
        {tr('These are asking rents from listings on eno.vn, not signed contracts.', 'Đây là giá chào thuê từ các tin đăng trên eno.vn, không phải giá trong hợp đồng đã ký.')}
        {asOf && ' '}
        {asOf && fillBilingual(tr('The range is from the rent index of {date}.', 'Khoảng giá lấy từ chỉ số giá thuê ngày {date}.'), 'The range is from the rent index of {date}.', { date: asOf })}
      </p>
      {verdict.cell ? (
        <p>{fillBilingual(tr('It rests on {n} eligible listings: the same home posted by more than one seller counts once, and rents under 1 million or over 500 million đồng a month are left out.', 'Số liệu dựa trên {n} tin hợp lệ: một căn được nhiều người đăng chỉ tính một lần, giá dưới 1 triệu hoặc trên 500 triệu đồng mỗi tháng bị loại.'), 'It rests on {n} eligible listings: the same home posted by more than one seller counts once, and rents under 1 million or over 500 million đồng a month are left out.', { n: formatInteger(verdict.cell.n, locale) })}</p>
      ) : verdict.thin ? (
        <p className="font-semibold text-foreground">{fillBilingual(tr('Fewer than {min} eligible listings: too few for a range, so any figure here would be a guess. Treat it as uncertain.', 'Có ít hơn {min} tin hợp lệ: quá ít để đưa ra khoảng giá, nên mọi con số ở đây chỉ là phỏng đoán. Hãy coi là chưa chắc chắn.'), 'Fewer than {min} eligible listings: too few for a range, so any figure here would be a guess. Treat it as uncertain.', { min: formatInteger(MIN_CELL_N, locale) })}</p>
      ) : null}
      <p>{tr('The homes above are checked when this page loads and can differ from the range: the range is a daily snapshot with repeated posts removed, while the list shows what is on offer now, and a home can be taken during the day.', 'Các căn ở trên được kiểm tra lúc trang tải và có thể khác khoảng giá: khoảng giá là số liệu chụp mỗi ngày đã loại tin đăng trùng, còn danh sách là các căn đang được đăng lúc này, và một căn có thể đã có người thuê trong ngày.')}</p>
    </div>
  )
}

/** Save the pick as a requirement: unticked consent, explicit button, own account, nothing shared. */
function SaveRequirement({ savedSearch, state, kind, pending, pageSlugs }: { savedSearch: Record<string, unknown>; state: JourneyState; kind: string; pending: boolean; pageSlugs: string[] }) {
  const { tr } = useLanguage()
  const [agreed, setAgreed] = useState(false)
  const [phase, setPhase] = useState<'idle' | 'saving' | 'saved' | 'signin' | 'error'>('idle')
  async function save() {
    if (!agreed || pending) return
    // ⛔ ONE SOURCE: what is saved, and what is reported, is the state this panel shows (`savedSearch` is that state's search).
    // If the address bar names ANOTHER pick (a landed navigation never leaves that behind), nothing is posted: saving either one
    // would store a search the reader is not looking at. (The server re-validates every field: /api/saved-searches normalizeParams.)
    const url = new URLSearchParams(window.location.search)
    if (hasJourneyKeys(url)) {
      const bar = parseJourney(url, pageSlugs)
      if (journeyQuery({ ...bar, kind: bar.kind ?? state.kind }).toString() !== journeyQuery(state).toString()) { setPhase('error'); return }
    }
    setPhase('saving')
    try {
      const r = await fetch('/api/saved-searches', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ params: savedSearch }) })
      if (r.status === 401) setPhase('signin')
      else if (r.ok) { setPhase('saved'); beaconJourney('requirement_saved', state.district, kind) }
      else setPhase('error')
    } catch { setPhase('error') }
  }
  return (
    <div className="rounded-2xl border border-border p-4">
      <p className="font-semibold text-foreground">{tr('Tell us when one is listed', 'Báo cho tôi khi có căn phù hợp')}</p>
      <label className="mt-2 flex items-start gap-2 text-sm">
        <Checkbox checked={agreed} onChange={setAgreed} className="mt-0.5 h-5 w-5" aria-label={tr('I agree to save this search and be alerted', 'Tôi đồng ý lưu tìm kiếm này và nhận thông báo')} />
        <span>{tr('Save this search to my account and alert me about new matching homes. It is private to me and is not shared with sellers.', 'Lưu tìm kiếm này vào tài khoản và báo cho tôi khi có căn mới phù hợp. Chỉ mình tôi xem được, không chia sẻ với người bán.')}</span>
      </label>
      <Button type="button" variant="cta" onClick={save} disabled={!agreed || pending || phase === 'saving' || phase === 'saved'} className="mt-3">
        {tr('Save and alert me', 'Lưu và báo cho tôi')}
      </Button>
      <p className="mt-2 text-sm" role="status">
        {phase === 'saved' && tr('Saved. You can turn the alert off in your saved searches.', 'Đã lưu. Bạn có thể tắt thông báo trong mục tìm kiếm đã lưu.')}
        {phase === 'signin' && tr('Sign in to save a search, then come back to this page.', 'Hãy đăng nhập để lưu tìm kiếm, rồi quay lại trang này.')}
        {phase === 'error' && tr('We could not save it. Try again in a moment.', 'Chưa lưu được. Vui lòng thử lại sau ít phút.')}
      </p>
    </div>
  )
}

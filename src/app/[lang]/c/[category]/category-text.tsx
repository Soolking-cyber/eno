'use client'

import Link from 'next/link'
import { Tr, useLanguage } from '@/context/language-context'
import { Bilingual, fillBilingual } from '@/components/marketplace/bilingual'
import { ArrowRight } from '@/components/ui/icons'
import { Row, Rows } from '@/components/ui/rows'
import { cn } from '@/lib/utils'
import { IS_SERVICES } from '@/lib/edition'
import { localizedHref } from '@/lib/lang-pinned'
import type { CategoryGuide } from '@/lib/category-guides'
import {
  HCMC_NAME,
  RENTALS_PLACE_LABEL,
  REPORT_SENTENCE,
  TEACHERS_CONTACT_SENTENCE,
  districtLinkedSentence,
  formatCountFull,
  joinList,
  rentalKindNoun,
  type DistrictRentalsHeadline,
  type HomeFacts,
  type LinkedTier,
  type RentalsFacts,
  type RentalsHeadline,
  rentalsHeadlineHasShortForm,
} from './category-copy'

/**
 * The language-dependent copy of /c/<category> and /c/<category>/<district>.
 *
 * ⛔ CLIENT COMPONENTS FOR THE SAME REASON AS CategoryLede: the sentence must follow the visitor's
 * language even when the choice cannot be persisted (cookies blocked) and the page swaps language
 * client-side. The server passes numbers and names; the words are chosen here.
 *
 * ⚠️ VIETNAMESE IS WRITTEN WHOLE, ENGLISH IN LITERAL `tr()` FRAGMENTS. Vietnamese word order cannot
 * be assembled from English pieces, so the `vi` branch builds its own sentence; the English branch
 * keeps literal fragments because the nine machine-translated languages render from English and the
 * string harvester (scripts/gen-ui-strings.mjs) can only pre-translate a literal.
 */

/** A place name: English on every page but a Vietnamese one — never machine-translated. */
// i18n-invariant: a place name — never machine-translated. Shared with the listing page and the cards since 2026-11-10.
export { PlaceName } from '@/components/marketplace/place-name'

/**
 * /c/rentals H1 — the four strings category-copy.ts `RENTALS_H1` holds, as literals (tested equal).
 * ⚠️ IT TAKES THE VARIANT, NOT THE FACTS: `(index)/layout.tsx` renders it above the loading boundary
 * from the cached `loadRentalsHeadline`, the same value the `<title>` is built from.
 */
export function RentalsHeading({ headline }: { headline: RentalsHeadline }) {
  const { tr } = useLanguage()
  switch (headline) {
    case 'apartments-houses-hcmc':
      return <>{tr('Apartments & houses for rent in Ho Chi Minh City', 'Cho thuê căn hộ, chung cư và nhà tại TP. Hồ Chí Minh')}</>
    case 'apartments-hcmc':
      return <>{tr('Apartments for rent in Ho Chi Minh City', 'Cho thuê căn hộ, chung cư ở TP. Hồ Chí Minh')}</>
    case 'rentals-hcmc':
      return <>{tr('Rentals in Ho Chi Minh City', 'Cho thuê ở TP. Hồ Chí Minh')}</>
    case 'apartments-cities':
      return <>{tr('Apartments for rent in Vietnam', 'Cho thuê căn hộ, chung cư tại Việt Nam')}</>
    default:
      return <>{tr('Rentals in Vietnam', 'Cho thuê tại Việt Nam')}</>
  }
}

/**
 * The phone's painted line for a headline too long for its one line (owner, 2026-10-18), which cut the full name off mid-word
 * ("… in Ho C…"), the first thing a visitor read. The real H1 stays whole in the HTML, `max-sm:sr-only` there; this is decoration
 * for sighted phones, whole sentences so a machine-translated language keeps its own word order. Null for a headline that fits.
 */
export function RentalsHeadingShort({ headline, className }: { headline: RentalsHeadline; className?: string }) {
  const { tr } = useLanguage()
  if (!rentalsHeadlineHasShortForm(headline)) return null
  return (
    <p aria-hidden className={className}>
      {headline === 'apartments-houses-hcmc'
        ? tr('Apartments & houses for rent in HCMC', 'Cho thuê căn hộ và nhà tại TP.HCM')
        : headline === 'apartments-hcmc'
          ? tr('Apartments for rent in HCMC', 'Cho thuê căn hộ ở TP.HCM')
          : tr('Apartments in Vietnam', 'Căn hộ ở Việt Nam')}
    </p>
  )
}

/**
 * /c/rentals' heading line on a phone, drawn by THE PAGE ((index)/page.tsx), not the layout (UI climb batch 93, owner decision 5,
 * 2026-11-14): the count floats at its right end (heading-count.tsx), and the count is the page's to know — the layout awaits
 * no count (crawler contract). The layout's H1 stays whole in the HTML, `max-sm:sr-only` on rentals; this line is decoration
 * for sighted phones, so `aria-hidden`.
 * The words are the H1's own: the short form where the headline has one (RentalsHeadingShort), else exactly what the H1 says —
 * the headline variant, or with no live rental the generic "<name> in Vietnam" (the name from the row, never through <Tr>).
 * No new copy.
 */
export function RentalsPhoneHeading({ headline, name, nameVi, className }: { headline: RentalsHeadline | null; name: string; nameVi: string | null; className?: string }) {
  if (headline && rentalsHeadlineHasShortForm(headline)) return <RentalsHeadingShort headline={headline} className={className} />
  return (
    <p aria-hidden className={className}>
      {headline ? <RentalsHeading headline={headline} /> : <><Bilingual en={name} vi={nameVi || name} /> <Tr text="in Vietnam" /></>}
    </p>
  )
}

/**
 * /c/rentals lede: the live total, the kinds of home, and how much of it is linked from a portal.
 *
 * ⚠️ IT SAYS WHERE THE LISTING OPENS, NOT WHO HANDLES THE ENQUIRY. The importers' "enquiries and
 * viewings are handled there, not by eno" line was removed on the owner's word (2026-09-25,
 * import-viewing-disclaimer.ts) because the free availability check covered these rentals too. That check was removed on
 * 2026-11-25 (owner); the line was not brought back without the owner's word.
 */
export function RentalsLede({ total, allHcmc, kinds, linked, vehicles, homes, homesLinked }: Pick<RentalsFacts, 'total' | 'allHcmc' | 'kinds' | 'linked' | 'vehicles' | 'homes' | 'homesLinked'>) {
  const { lang, tr } = useLanguage()
  const n = formatCountFull(total, lang)
  /**
   * ⛔ WITH HOMES, THE LEDE COUNTS HOMES (SEO wave B, D1b; CS-2 D1b-2): it opened on "25,502 places
   * … and 2,270 offices", the same number and the same offices as the old description. It now leads
   * with the homes count the description and the preview use (one `loadRentalsFacts` per render);
   * offices sit behind the "Also here" link under the grid. D-f's sentence closes it in both
   * languages, from one set of `tr()` pairs (rentalsLinkedLede).
   */
  const homesShown = !!homes && homes.total > 0
  // The tier of what the sentence counts: the homes' own while it counts homes.
  const tier = homesShown ? homesLinked ?? linked : linked
  const tail = tier === 'none' ? null : rentalsLinkedLede(tier, (homesShown ? homes!.total : total) === 1, tr)
  if (homes && homesShown) {
    return (
      <>
        <HomesSentence homes={homes} place={allHcmc ? HCMC_NAME : { en: 'Vietnam', vi: 'Việt Nam' }} />
        {tail && <> {tail}</>}
        <VehicleHire vehicles={vehicles} />
      </>
    )
  }
  if (lang === 'vi') {
    const list = kinds.map((k) => `${formatCountFull(k.count, 'vi')} ${rentalKindNoun(k.slug, k.count, 'vi')}`)
    return <>{`${n} tin cho thuê tại ${allHcmc ? HCMC_NAME.vi : 'Việt Nam'}${list.length ? `, gồm ${joinList(list, 'vi')}` : ''}.${tail ? ` ${tail}` : ''}`}<VehicleHire vehicles={vehicles} /></>
  }
  // Literal tr() per form so the harvester can pre-translate each; singular at exactly 1.
  const kindWord = (slug: string, one: boolean) =>
    slug === 'apartment-rental' ? (one ? tr('apartment') : tr('apartments'))
    : slug === 'house-rental' ? (one ? tr('house') : tr('houses'))
    : slug === 'room-rental' ? (one ? tr('room') : tr('rooms'))
    : one ? tr('office') : tr('offices')
  const where =
    total === 1
      ? allHcmc ? tr('place for rent in Ho Chi Minh City') : tr('place for rent in Vietnam')
      : allHcmc ? tr('places for rent in Ho Chi Minh City') : tr('places for rent in Vietnam')
  return (
    <>
      {n} {where}
      {kinds.length > 0 && (
        <>
          , {tr('including')}{' '}
          {kinds.map((k, i) => (
            <span key={k.slug}>
              {i > 0 && (i === kinds.length - 1 ? <> {tr('and')} </> : <>, </>)}
              {formatCountFull(k.count, lang)} {kindWord(k.slug, k.count === 1)}
            </span>
          ))}
        </>
      )}
      .{tail && <> {tail}</>}
      <VehicleHire vehicles={vehicles} />
    </>
  )
}

/**
 * The lede's last sentence: car and motorbike hire, which share the rentals category but are not
 * "places" (category-copy.ts RentalsFacts.vehicles) and are not in the grid below — so each count
 * links to the explorer view that lists them. Nothing when there are none; a zero kind is omitted.
 */
function VehicleHire({ vehicles }: Pick<RentalsFacts, 'vehicles'>) {
  const { lang, tr } = useLanguage()
  const cars = vehicles?.cars ?? 0
  const bikes = vehicles?.motorbikes ?? 0
  if (cars + bikes === 0) return null
  /**
   * On eno.vn each count links to its HCMC hub (src/components/marketplace/vehicle-hub.tsx), in the
   * reader's language; on eno.forum to the explorer view instead — the hubs build there too, but a
   * forum surface must not promote its self-canonical COPY of an eno.vn page (the footer's rule).
   */
  const HUB: Record<string, { en: string; vi: string }> = {
    'car-rental': { en: '/car-rental-ho-chi-minh-city', vi: '/thue-xe-tu-lai-tphcm' },
    'motorbike-rental': { en: '/motorbike-rental-ho-chi-minh-city', vi: '/thue-xe-may-tphcm' },
  }
  // prefetch={false}: in view on arrival on a desktop /c/rentals, so auto prefetch fired both hubs on every view
  // (speed plan item 7, measured on production 2026-10-16).
  const link = (sub: string, label: string) => (
    <Link
      href={IS_SERVICES ? `/?category=rentals&subcategory=${sub}` : HUB[sub][lang === 'vi' ? 'vi' : 'en']}
      prefetch={false}
      className="font-semibold text-accent-foreground hover:underline"
    >
      {label}
    </Link>
  )
  // The sentence has the same shape in both languages ("Plus X and Y for hire." / "Ngoài ra còn X và
  // Y cho thuê."), so it is one branch of paired tr() literals; Vietnamese nouns take no plural.
  const carLabel = `${formatCountFull(cars, lang)} ${cars === 1 ? tr('car', 'xe ô tô') : tr('cars', 'xe ô tô')}`
  const bikeLabel = `${formatCountFull(bikes, lang)} ${bikes === 1 ? tr('motorbike', 'xe máy') : tr('motorbikes', 'xe máy')}`
  const parts = [cars > 0 ? link('car-rental', carLabel) : null, bikes > 0 ? link('motorbike-rental', bikeLabel) : null].filter(Boolean)
  return (
    <> {tr('Plus', 'Ngoài ra còn')} {parts[0]}{parts.length === 2 && <> {tr('and', 'và')} {parts[1]}</>} {tr('for hire.', 'cho thuê.')}</>
  )
}

/**
 * /c/rentals, below the grid: the busiest districts as links, by canonical slug, and the Rent Index.
 * ⚠️ THE RENT INDEX LINK LIVES HERE, NOT UNDER THE LEDE (C1-FOLD, 2026-09-29): above the grid it was
 * one more line between a phone's H1 and its first card. /c/rentals still links /hcmc-rent-index from
 * here; an HCMC district page keeps its own under its lede ([district]/page.tsx).
 */
export function RentalsDistricts({ allHcmc, top }: Pick<RentalsFacts, 'allHcmc' | 'top'>) {
  const { lang, tr } = useLanguage()
  if (!top.length) return null
  const links = top.map((d, i) => (
    <span key={d.slug}>
      {i > 0 && (i === top.length - 1 ? <> {tr('and', 'và')} </> : <>, </>)}
      <Link href={localizedHref(`/c/rentals/${d.slug}`, lang)} className="font-semibold text-accent-foreground hover:underline">
        {/* i18n-invariant: a district is a place name — never machine-translated (PlaceName's rule). */}
        {lang === 'vi' ? d.label.vi : d.label.en}
      </Link>
    </span>
  ))
  return (
    <section className="mt-12 border-t border-border pt-8">
      <h2 className="h-section h-phone-section text-foreground">
        {allHcmc ? tr('Renting in Ho Chi Minh City', 'Thuê nhà ở TP. Hồ Chí Minh') : tr('Renting in Vietnam', 'Thuê nhà tại Việt Nam')}
      </h2>
      <p className="mt-3 max-w-prose text-base leading-relaxed text-body">
        {tr('The most listings are in', 'Nhiều tin nhất ở')} {links}.
      </p>
      <RentIndexLink />
    </section>
  )
}

/** /c/<category>/<district> H1: "Rentals in District 2 (Thu Duc)" / "Cho thuê tại Quận 2 (Thủ Đức)". */
export function DistrictHeading({ name, nameVi, place }: { name: string; nameVi: string; place: { en: string; vi: string } }) {
  const { lang, tr } = useLanguage()
  if (lang === 'vi') return <>{`${nameVi} tại ${place.vi}`}</>
  // ⛔ ONE TEMPLATE, NOT "<name> <in> <place>" GLUED (Google audit 2026-12-21: folder hubs kept English or half-English H1s, and
  // word order is the translation's to decide — RentalsDistrictHeading's rule). The category's name through tr(name, nameVi), as
  // <Bilingual> renders it (never <Tr>: "Home" is also the home page); {place} is a place name (PlaceName's rule).
  return <>{fillBilingual(tr('{category} in {place}', '{category} tại {place}'), '{category} in {place}', { category: tr(name, nameVi), place: place.en })}</>
}

/**
 * /c/rentals/<district> H1 while the page lists homes (SEO wave B, D1; decision D-a; CS-2 D1-4/D1-5):
 * "Apartments & houses for rent in District 7 (Phu My Hung)". Literal `tr()` pairs, held equal to
 * category-copy.ts `DISTRICT_RENTALS_H1` by category-text.test.tsx. The place is the search label
 * (RENTALS_PLACE_LABEL), passed in by the page.
 */
export function RentalsDistrictHeading({ headline, place }: { headline: DistrictRentalsHeadline; place: { en: string; vi: string } }) {
  const { lang, tr } = useLanguage()
  // One template per heading — word order is the translation's to decide, not "lead" + a name glued on.
  // ⛔ LITERAL CALLS, NOT `tr(en, vi)` OVER A PAIR (Google audit 2026-12-21: /ms/c/rentals/d10 and /de/c/rentals/d7 kept English H1s):
  // the harvester (gen-ui-strings.mjs) reads `tr('…'` literals only, so the destructured pair never reached ui-strings.ts and no
  // language folder had a row for it.
  const homes = headline === 'apartments-houses'
  const en = homes ? 'Apartments & houses for rent in {place}' : 'Apartments for rent in {place}'
  const text = homes ? tr('Apartments & houses for rent in {place}', 'Cho thuê căn hộ, chung cư và nhà tại {place}') : tr('Apartments for rent in {place}', 'Cho thuê căn hộ, chung cư tại {place}')
  // i18n-invariant: {place} is a place name (PlaceName's rule); the heading around it translates.
  return <>{fillBilingual(text, en, { place: lang === 'vi' ? place.vi : place.en })}</>
}

/**
 * The D-f sentence (category-copy.ts RENTALS_LINKED_SENTENCE, CS-2 D1-14…17) as literal `tr()` pairs,
 * so the harvester pre-translates it; category-text.test.tsx holds each equal to the map.
 */
export function rentalsLinkedLede(tier: Exclude<LinkedTier, 'none'>, one: boolean, tr: (en: string, vi?: string) => string): string {
  if (one) return tr('It links to its original ad on another listing site.', 'Tin này dẫn tới tin gốc trên một trang đăng tin khác.')
  if (tier === 'all') return tr('Every listing links to its original ad on another listing site.', 'Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.')
  if (tier === 'most') return tr('Most listings link to their original ads on other listing sites.', 'Phần lớn tin dẫn tới tin gốc trên các trang đăng tin khác.')
  return tr('Some listings link to their original ads on other listing sites.', 'Một số tin dẫn tới tin gốc trên các trang đăng tin khác.')
}

/** "14,043 apartments, 5,331 houses and 3,289 rooms" — literal `tr()` per word; Vietnamese has no plural. */
function HomeKinds({ kinds }: { kinds: HomeFacts['kinds'] }) {
  const { lang, tr } = useLanguage()
  if (lang === 'vi') return <>{joinList(kinds.map((k) => `${formatCountFull(k.count, 'vi')} ${rentalKindNoun(k.slug, k.count, 'vi')}`), 'vi')}</>
  const word = (slug: string, one: boolean) =>
    slug === 'apartment-rental' ? (one ? tr('apartment') : tr('apartments'))
    : slug === 'house-rental' ? (one ? tr('house') : tr('houses'))
    : one ? tr('room') : tr('rooms')
  return (
    <>
      {kinds.map((k, i) => (
        <span key={k.slug}>
          {i > 0 && (i === kinds.length - 1 ? <> {tr('and')} </> : <>, </>)}
          {formatCountFull(k.count, lang)} {word(k.slug, k.count === 1)}
        </span>
      ))}
    </>
  )
}

/**
 * The homes sentence that opens a rentals lede while the page lists homes (CS-2 D1-8 / D1b-2):
 * "{homes} homes for rent in {place}, including {a} apartments, {h} houses and {r} rooms." Offices
 * and untyped rows are not in it; the page links offices below the grid instead (OtherRentalsLink).
 */
export function HomesSentence({ homes, place }: { homes: HomeFacts; place: { en: string; vi: string } }) {
  const { lang, tr } = useLanguage()
  const n = formatCountFull(homes.total, lang)
  if (lang === 'vi') return <>{`${n} chỗ ở cho thuê tại ${place.vi}, gồm `}<HomeKinds kinds={homes.kinds} />.</>
  return (
    <>
      {n} {homes.total === 1 ? tr('home for rent in') : tr('homes for rent in')} {place.en}, {tr('including')} <HomeKinds kinds={homes.kinds} />.
    </>
  )
}

/**
 * ⛔ THE THREE THỦ ĐỨC PAGES CROSS-LINK (SEO wave B, decision D-d; CS-2 D1-11…13). `thu-duc` is the
 * union of its own rows and d2 + d9 (district-canonical); each page keeps its own canonical because
 * the scopes differ, and says how they relate. ⚠️ A NAME IS LINKED ONLY WHILE ITS PAGE IS AT THE
 * INDEXING FLOOR — the page passes `linkable`, from the same chip tallies its "By area" row uses — so
 * no followed link ever points at a page that may be `noindex` (review, D1 round 3). Below the floor
 * the name stays, as plain text.
 * The history is past tense: Thủ Đức City itself was dissolved in the July 2025 ward reform, which
 * the rent index already says.
 */
export function ThuDucCrossLinks({ slug, linkable }: { slug: string; linkable: readonly string[] }) {
  const { lang, tr } = useLanguage()
  const a = (to: 'd2' | 'd9' | 'thu-duc') => {
    // i18n-invariant: a district is a place name — never machine-translated (PlaceName's rule).
    const name = lang === 'vi' ? RENTALS_PLACE_LABEL[to].vi : RENTALS_PLACE_LABEL[to].en
    if (!linkable.includes(to)) return <>{name}</>
    return (
      <Link href={localizedHref(`/c/rentals/${to}`, lang)} className="font-semibold text-accent-foreground hover:underline">
        {name}
      </Link>
    )
  }
  if (slug === 'thu-duc') {
    return (
      <>
        {' '}{tr('This page covers all of Thu Duc City, including listings still labelled', 'Trang này gồm toàn bộ TP Thủ Đức, kể cả các tin vẫn ghi')}{' '}
        {a('d2')} {tr('or', 'hoặc')} {a('d9')}.
      </>
    )
  }
  if (slug !== 'd2' && slug !== 'd9') return null
  const history = slug === 'd2'
    ? tr('District 2 became part of Thu Duc City in 2021.', 'Quận 2 được sáp nhập vào TP Thủ Đức năm 2021.')
    : tr('District 9 became part of Thu Duc City in 2021.', 'Quận 9 được sáp nhập vào TP Thủ Đức năm 2021.')
  return (
    <>
      {' '}{history} {tr('These listings are also on the', 'Các tin này cũng có trên trang')} {a('thu-duc')}
      {lang === 'vi' ? '.' : <> {tr('page.')}</>}
    </>
  )
}

/**
 * "Also here: 212 offices and shopfronts" under a homes-only grid (SEO wave B, D1/D1b; decision D-b;
 * CS-2 D1-9). `nofollow` into the explorer, which is canonicalised to /. ⚠️ `n` IS THE office-rental
 * COUNT ONLY — the rows the link opens — never `total − homes`. Nothing at 0.
 */
export function OtherRentalsLink({ n, href }: { n: number; href: string }) {
  const { lang, tr } = useLanguage()
  if (n <= 0) return null
  return (
    <p className="mt-6 text-sm text-body">
      <Link href={href} rel="nofollow" prefetch={false} className="font-semibold text-accent-foreground hover:underline">
        {tr('Also here:', 'Ngoài ra còn')} {formatCountFull(n, lang)}{' '}
        {/* English singular at 1 (review); Vietnamese has no plural, so both forms carry CS-2's one string. */}
        {n === 1 ? tr('office or shopfront', 'văn phòng, mặt bằng cho thuê') : tr('offices and shopfronts', 'văn phòng, mặt bằng cho thuê')}
      </Link>
    </p>
  )
}

/**
 * /c/<category>/<district> lede. Where nothing in scope is linked it closes on REPORT_SENTENCE — the
 * district description's own tail (category-copy.ts districtMetadata), so page and meta say one thing —
 * and teachers on TEACHERS_CONTACT_SENTENCE; a linked scope says where its listings open instead.
 *
 * ⚠️ SINGULAR AT EXACTLY 1, in the tail as well as the count: /c/rentals/can-gio (one rental,
 * 2026-09-27) read "1 place for rent in Can Gio District. Every one links…" (VI "Tất cả đều…").
 */
export function DistrictLede({
  total,
  name,
  nameVi,
  categorySlug,
  place,
  linked,
  homes,
  homesLinked = 'none',
  slug,
  linkable = [],
}: {
  total: number
  name: string
  nameVi: string
  categorySlug: string
  place: { en: string; vi: string }
  linked: LinkedTier
  /** Rentals (D1): the homes the page lists. With `homes.total > 0` the lede counts homes. */
  homes?: HomeFacts | null
  homesLinked?: LinkedTier
  /** The canonical district slug — the Thủ Đức pages cross-link (D-d). */
  slug?: string
  /** The district slugs whose rentals page is at the indexing floor: only those are linked. */
  linkable?: readonly string[]
}) {
  const { lang, tr } = useLanguage()
  const n = formatCountFull(total, lang)
  const rentals = categorySlug === 'rentals'
  const cross = rentals && slug ? <ThuDucCrossLinks slug={slug} linkable={linkable} /> : null
  if (rentals && homes && homes.total > 0) {
    return (
      <>
        <HomesSentence homes={homes} place={place} />
        {homesLinked !== 'none' && <> {rentalsLinkedLede(homesLinked, homes.total === 1, tr)}</>}
        {cross}
      </>
    )
  }
  if (rentals && linked !== 'none') {
    // No home in scope: every rental, as before, with D-f's sentence (CS-2 D1-14…17).
    const what = total === 1 ? tr('place for rent in') : tr('places for rent in')
    if (lang === 'vi') return <>{`${n} tin cho thuê tại ${place.vi}. ${rentalsLinkedLede(linked, total === 1, tr)}`}{cross}</>
    return <>{n} {what} {place.en}. {rentalsLinkedLede(linked, total === 1, tr)}{cross}</>
  }
  // ⛔ TEACHERS ARE PEOPLE, NOT LISTINGS (owner 2026-09-30): the /c/teachers lede's contact sentence,
  // never the listings sentence (TEACHERS_CONTACT_SENTENCE; CS-3 claim 6).
  const teachers = categorySlug === 'teachers'
  if (lang === 'vi') {
    const tail =
      linked !== 'none' ? districtLinkedSentence(linked, categorySlug, 'vi', total)
      : teachers ? TEACHERS_CONTACT_SENTENCE.vi
      : REPORT_SENTENCE.vi
    return <>{`${n} tin ${nameVi.toLowerCase()} tại ${place.vi}. ${tail}`}{cross}</>
  }
  // "3,741 rentals listings" read as a typo; rentals are counted as places, as /c/rentals does.
  const what = rentals ? (
    total === 1 ? tr('place for rent in') : tr('places for rent in')
  ) : (
    <>
      <Tr text={name.toLowerCase()} /> {total === 1 ? <Tr text="listing" /> : <Tr text="listings" />} <Tr text="in" />
    </>
  )
  // Literal tr() per sentence so the harvester can pre-translate each; the tests hold every one equal to
  // its category-copy.ts counterpart (REPORT_SENTENCE, TEACHERS_CONTACT_SENTENCE, sourceNoun).
  // ⛔ NO TRUST-SCORE CLAIM AND NO "— fewer fakes, fewer bait prices" (owner 2026-10-04; CS-3 claim 3):
  // REPORT_SENTENCE has the reasons.
  if (linked === 'none') {
    return (
      <>
        {n} {what} {place.en}.{' '}
        {teachers
          ? tr('Schools, companies and other members can message a teacher; their phone, email and CV are shared only when the teacher chooses to.')
          : tr('Members can report any listing that breaks the rules.')}
        {cross}
      </>
    )
  }
  // At 1 the tier is always "all". Rentals never reach here while linked (D-f's own sentences, above).
  // Never "a partner site" (2026-10-01) — category-copy.ts sourceNoun has the reason; jobs name "a job
  // site" (CS-3 V2-8), as their district description does.
  const tail =
    categorySlug === 'jobs' ? (
      total === 1 ? tr('It links to its original listing on a job site.')
      : linked === 'all' ? tr('Every one links to its original listing on a job site.')
      : linked === 'most' ? tr('Most link to their original listing on a job site.')
      : tr('Some link to their original listing on a job site.')
    )
    : total === 1 ? tr('It links to its original listing on a source site.')
    : linked === 'all' ? tr('Every one links to its original listing on a source site.')
    : linked === 'most' ? tr('Most link to their original listing on a source site.')
    : tr('Some link to their original listing on a source site.')
  return (
    <>
      {n} {what} {place.en}. {tail}
    </>
  )
}

/**
 * /c/rentals (under the grid, in RentalsDistricts) and /c/rentals/<district> (under the lede): one line
 * pointing at /hcmc-rent-index.
 *
 * ⚠️ MARKETPLACE EDITION ONLY — the rent index page is `notFound()` on eno.forum, so there this would
 * be a link to a 404. The gate lives here rather than at the two call sites so neither can forget it.
 * ⚠️ NO ROW FRAGMENT on a district page: the index's table rows carry no ids, so a `#<slug>` would
 * land at the top anyway.
 */
export function RentIndexLink() {
  const { lang, tr } = useLanguage()
  if (IS_SERVICES) return null
  return (
    <p className="mt-2 max-w-prose text-sm text-body">
      {tr('Median rent by district', 'Giá thuê trung vị theo quận')}:{' '}
      <Link href={localizedHref('/hcmc-rent-index', lang)} className="inline-flex items-center gap-1 font-semibold text-accent-foreground hover:underline">
        {tr('HCMC Rent Index', 'Chỉ số giá thuê nhà TP.HCM')} <ArrowRight className="h-4 w-4 shrink-0" />
      </Link>
    </p>
  )
}

/**
 * The "Guides" block — up to four long-form guides for this category (src/lib/category-guides.ts).
 *
 * ⚠️ FLAT: rows divided by hairlines under a ruled section, no card boxes (docs/design-language.md
 * §3b) — the same ruled-rows shape as SeoArticle's "Keep reading" list.
 * ⚠️ THE LINK TEXT IS THE GUIDE'S OWN LABEL IN THE GUIDE'S OWN LANGUAGE, never translated, and it
 * carries `lang` when that differs from the page's, so a screen reader pronounces it correctly.
 */
export function CategoryGuides({ guides, compactOnPhone = false, phoneGuidesHref }: {
  guides: CategoryGuide[]
  /**
   * ⛔ A GOODS CATEGORY ON A PHONE (owner-approved 2026-11-14, cook r06 goods; (index)/page.tsx `goods`): one heading, then PLAIN
   * ROWS — the guide's name in the body role (16/24 regular ink) with its arrow at the row's end, 48px tall, hairlines between,
   * pressed to the field grey — so a row reads as a link, not a heading. 32px under what precedes, with no rule over the
   * section; the heading the section role. It reverses there the 2026-11-06 audit's "the guide's name a step above its blurb
   * (16px over 14px)": the blurb is not displayed below sm — CSS only (display:none), never [hidden], so crawlers and every
   * width from sm keep it. From sm the audit's layout, unchanged.
   */
  compactOnPhone?: boolean
  /**
   * The guides hub's phone section (category-guides.ts categoryGuidesHub), linked under the rows: /c/electronics shows four of
   * eighteen phone guides (OpenSEO audit 2026-12-07). Absent on every other category and on folder pages.
   */
  phoneGuidesHref?: string
}) {
  const { lang, tr } = useLanguage()
  if (!guides.length) return null
  const c = compactOnPhone
  return (
    <section className={cn('mt-12 border-t border-border pt-8', c && 'max-sm:mt-8 max-sm:border-t-0 max-sm:pt-0')}>
      <h2 className={'h-section h-phone-section text-foreground'}>{tr('Guides', 'Cẩm nang')}</h2>
      {/* 2026-11-07 audit: two to a row from lg, across the content width. One column of up to four guides filled the left
          half of a desktop and left the right half empty under a four-across grid. Below lg the ruled list stays. Side by side
          the rules go, because `divide-y` rules every item but the last, which would leave one cell of a row ruled and its
          neighbour not; the gaps separate the guides. */}
      <Rows className={cn('mt-2 max-w-3xl lg:grid lg:max-w-none lg:grid-cols-2 lg:gap-x-12 lg:divide-y-0', c && 'max-sm:mt-1')}>
        {guides.map((g) => (
          <Row key={g.href} className={c ? 'max-sm:py-0' : undefined}>
            {/* ⚠️ THE LINK IS THE GUIDE'S NAME ONLY, stretched over the row by its ::after (Seobility, 2026-11-23: name + blurb in one
                <a> was an anchor text of 150+ characters on every category page). The whole row still opens the guide, as before. */}
            {/* `lang` on the row, so the blurb (outside the link now) is read in the guide's language too. */}
            <div lang={g.lang === lang ? undefined : g.lang} className={cn('group relative flex flex-col', c && 'max-sm:min-h-12 max-sm:flex-row max-sm:items-center max-sm:py-3 max-sm:has-[a:active]:bg-muted')}>
              {/* 2026-11-06 audit: the guide's name a step above its blurb (16px over 14px) and the blurb on the reading measure —
                  at one size and 700px wide the rail read as a block of footer links, not buying advice. ⛔ On a goods phone the
                  plain row instead (`compactOnPhone`, owner-approved 2026-11-14, cook r06 goods); from sm this, unchanged. */}
              <span className={cn('flex items-center gap-1 text-base font-semibold text-foreground group-hover:text-accent-foreground', c && 'max-sm:w-full max-sm:justify-between max-sm:gap-4 max-sm:font-normal')}>
                <Link href={g.href} className="outline-none after:absolute after:inset-0 after:rounded-lg focus-visible:after:ring-2 focus-visible:after:ring-ring">{g.label}</Link>{' '}
                <ArrowRight className={cn('h-4 w-4 shrink-0', c && 'max-sm:size-5 max-sm:text-muted-foreground')} />
              </span>
              <span className={cn('mt-1 max-w-prose text-sm leading-relaxed text-body', c && 'max-sm:hidden')}>{g.blurb}</span>
            </div>
          </Row>
        ))}
      </Rows>
      {/* The rest, in one line under the rows: a 24px target (WCAG 2.2 AA), in the link ink like the school page's links. */}
      {phoneGuidesHref && (
        <p className="mt-4">
          <Link href={phoneGuidesHref} className="inline-flex min-h-6 items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline">
            {tr('All phone guides', 'Tất cả hướng dẫn về điện thoại')} <ArrowRight className="h-4 w-4 shrink-0" />
          </Link>
        </p>
      )}
    </section>
  )
}

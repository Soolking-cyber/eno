'use client'

import { memo, type CSSProperties } from 'react'
import { Briefcase, Zap } from '@/components/ui/icons'
import { Badge as UiBadge } from '@/components/ui/badge'
import { Tr, useLanguage } from '@/context/language-context'
import { useRowPress } from '@/hooks/use-row-press'
import { cardJobType, cardTitle, rowTitle } from '@/lib/card-title'
import { jobPlaceEn } from '@/lib/city-short'
import { jobPayText, type JobPayLabel } from '@/lib/job-pay-label'
import { priceUnitSuffix } from '@/lib/price-unit'
import { cardCompactAbove, dropPercent } from '@/lib/vnd'
import { isModifiedClick } from '@/lib/plain-click'
import { cn } from '@/lib/utils'
import { Badge } from './card-badges'
import { FavoriteHeart } from './favorite-heart'
import { PartnerBadge } from './partner-badge'
import { ApproxPay, Price } from './price'
import { PostedAgo, useLocalized } from './listing-content'
import { mayHaveSavedRow } from '@/lib/i18n/mt-saved'
import type { CompactListingRowProps } from './compact-listing-row'

export type JobCardRowProps = CompactListingRowProps & {
  /**
   * The page's employer (a job page's "More from this employer" rail, same-seller-shelf.tsx): a row whose OWN employer is this
   * name (Unicode form, spacing and case aside) does not print it again — the rail's heading already says whose jobs these are.
   * ⚠️ PER ROW, NEVER PER RAIL: a job board's rail mixes employers, and each of those rows keeps its employer line. Only the
   * employer text goes; a stated pay, "Urgent hiring" and the badges stay.
   */
  hideEmployerNamed?: string
}

/** Not the locale's case rules: the tile's letter and hue are in the server's HTML, and a Turkish browser would print another. */
const nameKey = (s: string) => s.normalize('NFC').replace(/\s+/g, ' ').trim().toLowerCase()

/** The first letter or digit of a name, past a leading "The" or a Vietnamese legal form ("Công ty TNHH", "Công ty Cổ phần"…): what a reader would look the employer up by. */
export const employerLetter = (name: string | null | undefined) =>
  (name ?? '').normalize('NFC').trim().replace(/^(?:the|(?:công ty|cty)(?:\s+(?:tnhh|cổ phần|cp|mtv|một thành viên|hai thành viên))*)\s+(?=\S)/i, '').match(/[\p{L}\p{N}]/u)?.[0].toUpperCase() ?? null
/** One of six hues, the same for a name everywhere (globals.css `.employer-tile`). */
const employerHue = (name: string) => [255, 150, 75, 25, 305, 205][[...nameKey(name)].reduce((a, c) => a + c.charCodeAt(0), 0) % 6]

/**
 * The employer's logo, else its initial on a soft tint (from md: hub question 71; on a phone too since 2026-12-27, question 93); a job whose employer the card does not know shows a grey
 * briefcase, so every title starts on one line. Decorative: the card names the employer in words where it has one.
 */
function EmployerTile({ name, logo }: { name: string | null | undefined; logo?: string }) {
  const letter = employerLetter(name)
  // The 2:1 tile the school's own page shows, whole on white: a square would cut the words out of it.
  if (logo) return (
    // eslint-disable-next-line @next/next/no-img-element -- a 240×120 file of a few KB, already the drawn size at 2x
    <img src={`/schools/logos/${logo}`} alt="" width={64} height={32} loading="lazy" data-employer-tile="logo" className="absolute left-4 top-4 h-12 w-16 rounded-xl border border-border bg-white object-contain p-0.5 max-md:left-3 max-md:h-11 max-md:w-14 lg:top-1/2 lg:-translate-y-1/2" />
  )
  return (
    <span
      aria-hidden
      data-employer-tile=""
      style={letter ? ({ '--tile-hue': employerHue(name!) } as CSSProperties) : undefined}
      className={cn('absolute left-4 top-4 flex h-12 w-16 items-center justify-center rounded-xl text-lg font-bold max-md:left-3 max-md:h-11 max-md:w-14 lg:top-1/2 lg:-translate-y-1/2', letter ? 'employer-tile' : 'bg-muted text-muted-foreground')}
    >
      {letter ?? <Briefcase className="size-5" />}
    </span>
  )
}

/** A stated pay (or an employer's own "Negotiable"): the card's foot in bold ink below lg, the list's second column from lg. */
const PAY_LINE = 'min-w-0 lg:col-start-2 lg:row-start-1 lg:row-span-3 lg:self-center lg:justify-self-start'

/**
 * ⛔ A JOB IS ONE CARD (owner-approved 2026-11-14, cook r06 jobs — /c/jobs below sm and the two rails under a job page on a phone;
 * mock cook/final/jobs.css, stills cook/compare/r06/jobs__jobs.jpg). It REVERSES there batch 78's "A JOB ROW IS TEXT BETWEEN
 * HAIRLINES … THE LIST IS RULED" (owner 2026-11-12; canon §3b "lines, not boxes"): every job a white card with a 1px line-strong
 * border and 16px corners, 8px apart (JOB_CARD_LIST), Indeed's list. The explorer's /?category=jobs rows on a PHONE are
 * not this component: they keep CompactListingRow and the ruled list (listings-explorer.tsx; from `sm` it draws this, `jobCards`).
 * What batch 78 and b54 decided and this keeps, word for word (compact-listing-row.tsx has the record):
 *   · NO TILE: no thumbnail, no initials, no glyph. The role is the strongest line. ⛔ BELOW md ONLY SINCE 2026-12-24 (owner-approved,
 *     hub question 71: a small tile with the employer's initial, on a computer), AND NOWHERE SINCE 2026-12-27 (owner, question 93, from a
 *     picture: real logos on phones too): a tile (EmployerTile) opens the card at every width. ONE letter, never two: judges read "AI" for ASQ International as a word.
 *   · ONE MEANING OF "LINKED" — the flag. The slot line prints a linked job's EMPLOYER (beside its pay too since 2026-12-24) and the title then
 *     drops the importer's " — <employer>" tail (card-title.ts); a linked job with no pay and no employer prints NO slot; an
 *     employer's own job keeps <Price>'s "Negotiable" (cardWords).
 *   · The type ends the meta line ("Hanoi · 5d ago · Full-time"); the chat (with sign-in) only where there is someone to message.
 * What the card changes:
 *   · the ROLE is an h3 in the sub-section role (17/24, bold ink), WHOLE — not clamped (it reverses, here, the row's "TWO LINES,
 *     NOT truncate": both judges read the ellipsis as broken). h3: both lists sit under an h2 ("Listings", the rail's title);
 *   · a stated pay is a filled TAG (Indeed's pay chip; the tag look of the job page's Details), 14px bold ink; "Negotiable" the
 *     same tag in regular body ink; the employer plain 15px body ink;
 *   · "Urgent hiring" in words beside its bolt (the bolt alone was a guess), 13px bold ink;
 *   · the meta line wraps, never truncates, and a posting under a day old prints its age in bold ink (RelativeTime markFresh);
 *   · ONE action column: the heart top right on the role's first line, the chat under it on the meta line, each a 44px box
 *     centred on its line (`-my-2.5` = (44 − 24) / 2, `-my-3` ≈ (44 − 18) / 2) so the card is no taller for them.
 * DOM order = reading and Tab order: the row's link (stretched over the card, z-1, the card's own link rule), the role, the heart,
 * the slot line, the meta line, the chat. Controls sit above the link (z-2), never inside it.
 * ⛔ /c/jobs AT EVERY WIDTH since 2026-12-23 (owner-approved, hub question 62): from md two abreast (JOB_CARD_GRID), each as tall as
 * its row (`h-full`), its lines packed at the top (`content-start`).
 * ⛔ ONE LIST FROM lg SINCE 2026-12-25 (owner-approved, hub question 81; three of three blind judges, 6.96 → 8.02: two columns made the eye
 * zigzag and put each pay at another height): one bordered list (JOB_CARD_GRID), each job a row of fixed columns — the role over its
 * employer · the pay · the place and age · the heart. The slot line dissolves there (`lg:contents`) so its pay gets a column; its chips
 * stay under the employer. ⚠️ The heart and the place keep negative margins: taller than the role's line, they would stretch the empty
 * rows they span and push a lone role off centre. No chat in a row: it is on the job's own page. Below lg nothing changed.
 * ⛔ BELOW lg SINCE LAP 2 (25 Dec 2026): employer, place and type on one line under the role; the pay in bold ink at the foot, always at
 * the card's left edge, its ≈$ beside it, the age at the right end (with no pay stated the age ends the first line, and there is no foot). The grey tag is gone, and so is the chat (one card in many had it,
 * unexplained): messaging an employer starts on the job's own page, at every width.
 * ⚠️ job-card-row-skeleton.tsx carries this card's box and line heights: change both or neither.
 */
export const JobCardRow = memo(function JobCardRow({ listing: l, onOpen, onPrefetch, clockInHtml = false, hideEmployerNamed, employerLogo }: JobCardRowProps) {
  const { lang, tr } = useLanguage()
  const displayTitle = useLocalized(l.title, l.titleVi, l.titleI18n, 'title', mayHaveSavedRow(l.postedAt, l.sellerId))
  const stored = l.district || l.city || ''
  // The "By city" buttons' own spelling (hub question 73); a Vietnamese reader keeps the Vietnamese name.
  const place = lang === 'vi' ? stored : jobPlaceEn(stored)
  const linkedJob = l.isPartnerBooking === true
  // ⛔ THE EMPLOYER HAS ITS OWN WORDS WHETHER OR NOT A PAY IS STATED (owner-approved 2026-12-24, hub question 72: "show every pay the
  // ad states"): the employer, then the pay's tag, on one line that wraps; the title drops both where they only repeat.
  const employer = linkedJob ? (l.jobEmployer || null) : null
  const payStated = !!l.jobPay || l.price > 0
  const unit = priceUnitSuffix(l.priceUnit)
  const shownPay: JobPayLabel | null = l.jobPay ?? (l.price > 0 && (unit === 'hour' || unit === 'month') ? { lo: l.price, per: unit } : null)
  const titleInput = { title: displayTitle, lang, sellerId: l.sellerId, categorySlug: l.category?.slug, listingType: l.listingType, condition: l.condition, location: l.location }
  const lineTitle = employer || shownPay ? cardTitle({ ...titleInput, employer, storedTitle: l.title, shownPay }) : rowTitle(titleInput)
  const jobTypeText = cardJobType(l.jobType, tr)
  const showEmployer = !!employer && !(!!hideEmployerNamed && nameKey(employer) === nameKey(hideEmployerNamed))
  // A linked job that states no pay prints no pay slot at all; an employer's own says "Negotiable".
  const slot: 'pay' | 'words' | null = payStated ? 'pay' : linkedJob ? null : 'words'
  /** Below lg, on a job that prints no pay: the place and the type take the pay's place at the foot. */
  const footPlace = slot === null
  const drop = l.prevPrice != null ? dropPercent(l.prevPrice, l.price) : null
  const chips = l.urgent || !!drop || l.isSponsored || l.seller.officialPartner
  const { pending, open } = useRowPress(() => onOpen(l))
  const priceProps = { native: true, price: l.price, currency: l.currency, priceUnit: l.priceUnit, listingType: l.listingType, linked: l.isPartnerBooking, compact: true, compactAbove: cardCompactAbove(l), dual: true, unit: (priceUnitSuffix(l.priceUnit) ? true : 'sm') as true | 'sm', cardWords: true }

  return (
    <div
      data-sid={l.sellerId}
      // A modifier or middle click on the card's link is the browser's new tab or window: the card must not open it here too.
      onClick={(e) => { if (!isModifiedClick(e)) open() }}
      onMouseEnter={() => onPrefetch(l.id)}
      data-pending={pending || undefined}
      // The press belongs to what was pressed (the row's `has-[button:active]` rule): the heart or the chat press themselves.
      className="group relative grid h-full content-start cursor-pointer grid-cols-[minmax(0,1fr)_2.75rem] gap-x-1 lg:min-h-19 lg:content-center lg:grid-cols-[minmax(0,1fr)_13.5rem_13.5rem_2.75rem] xl:grid-cols-[minmax(0,1fr)_17rem_13rem_2.75rem] lg:gap-x-4 lg:rounded-none lg:border-0 lg:py-3.5 lg:pr-3 lg:active:scale-100 lg:data-pending:scale-100 rounded-2xl border border-line-strong bg-background py-4 pl-19 pr-1 text-left md:pl-24 lg:hover:bg-muted/50 lg:active:bg-muted transition-[background-color,scale] duration-100 active:scale-[0.99] active:bg-muted has-[button:active]:scale-100 has-[button:active]:bg-background data-pending:scale-[0.99]"
    >
      <a
        href={`/listings/${l.id}`}
        aria-label={displayTitle}
        data-row-link=""
        draggable={false}
        onClick={(e) => { if (!isModifiedClick(e)) e.preventDefault() }}
        className="absolute inset-0 z-[1] rounded-2xl focus:outline-none focus-visible:ring-2 focus-visible:ring-ring lg:rounded-none lg:focus-visible:ring-inset"
      >
        {/* The link's words in its text too, as the card link (listing-card.tsx): with only an aria-label a crawler reads an empty
            link (Seobility crawl 7, "empty links" to three job listings). The aria-label still names it; sr-only paints nothing. */}
        <span className="sr-only">{displayTitle}</span>
      </a>
      <EmployerTile name={l.jobEmployer} logo={employerLogo} />
      {/* ⛔ A LEVEL-3 HEADING BY ROLE, NOT AN <h3> TAG (owner, 2026-11-26: "ARIA headings"): screen readers still step through the
          roles by heading, but 48 cards made /c/jobs 58 document headings (Seobility's limit is ~25) and two imports of one job
          a "duplicate headline". Same look, same reading order. */}
      <div role="heading" aria-level={3} className="col-start-1 row-start-1 min-w-0 text-t-h3 text-foreground [overflow-wrap:anywhere] group-hover:underline">{lineTitle}</div>
      <FavoriteHeart id={l.id} className="relative z-[2] col-start-2 row-start-1 -my-2.5 size-11 lg:col-start-4 lg:row-span-3 lg:self-center" />
      {/* Below lg (lap 2, 25 Dec 2026): who and where on one line that wraps, then the pay and the age at the foot, so every pay starts at
          the same edge of its card — it stood beside a short employer and under a long one. */}
      {(showEmployer || !footPlace) && <p data-job-who="" className="col-start-1 row-start-2 mt-1 min-w-0 text-t-card text-body [overflow-wrap:anywhere] lg:hidden">
        {showEmployer ? employer : null}
        {place && !footPlace ? <>{showEmployer ? ' · ' : null}<Tr text={place} /></> : null}
        {jobTypeText && !footPlace ? <>{showEmployer || place ? ' · ' : null}{jobTypeText}</> : null}
      </p>}
      {showEmployer && <span data-job-employer="" className="hidden min-w-0 text-t-card text-body [overflow-wrap:anywhere] lg:col-start-1 lg:row-start-2 lg:block">{employer}</span>}
      {chips && (
        <div data-job-chips="" className="col-span-2 row-start-3 mt-1 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 pr-3 lg:col-span-1 lg:col-start-1">
          {l.urgent && (
            <span className="inline-flex items-center gap-0.5 text-t-meta font-bold text-foreground">
              <Zap aria-hidden className="size-3.5 shrink-0 fill-current" />
              {tr('Urgent hiring', 'Tuyển gấp')}
            </span>
          )}
          {drop && <Badge kind="drop" variant="inline" className="shrink-0">{drop}</Badge>}
          {/* "Ad" on a commission-bearing job, and the partner plate — the row's two chip slots, here on the slot line. Ad wins over
              the plate when both apply, the status still announced (listing-card.tsx has the note). */}
          {l.isSponsored && <UiBadge variant="neutral" size="sm" data-ad-marker="" className="shrink-0">{tr('Ad', 'Quảng cáo')}</UiBadge>}
          {l.seller.officialPartner ? (
            l.isSponsored
              ? <span className="sr-only">{tr('Official partner', 'Đối tác chính thức')}</span>
              : <PartnerBadge asLink={false} className="shrink-0" /> /* ⛔ never a link inside a card (partner-badge.tsx) */
          ) : null}
        </div>
      )}
      {/* No stated pay (lap 3, 26 Dec 2026): the place and the type stand at the foot, so the age keeps its corner and never wraps alone. */}
      <div data-job-foot="" className="col-span-2 row-start-4 mt-2 flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-0.5 pr-3 max-md:gap-x-2 lg:contents">
        {/* The figure in the cards' form (batch 94: "80M đ / month", "8,5 triệu / tháng"); its unit always (a rate). It may wrap
            at <Price>'s own break, never clip. */}
        {slot === 'pay' && <span className={PAY_LINE}>{l.jobPay ? <span data-job-pay="" className="text-t-card font-bold text-foreground">{jobPayText(l.jobPay, lang, tr)}{!l.jobPay.usd && <ApproxPay lo={l.jobPay.lo} hi={l.jobPay.hi} className="ml-1.5 text-t-meta font-medium text-muted-foreground lg:max-xl:hidden" />}</span> : <Price {...priceProps} className="text-t-card font-bold" />}</span>}
        {footPlace && <span data-job-foot-place="" className="min-w-0 flex-1 text-t-card text-body [overflow-wrap:anywhere] lg:hidden">{place ? <Tr text={place} /> : null}{jobTypeText ? <>{place ? ' · ' : null}<span className="whitespace-nowrap">{jobTypeText}</span></> : null}</span>}
        {slot === 'words' && <span className={PAY_LINE}><Price {...priceProps} className="text-t-card font-normal text-body" /></span>}
        <PostedAgo iso={l.postedAt} inHtml={clockInHtml} markFresh className="ml-auto shrink-0 whitespace-nowrap text-t-meta text-muted-foreground data-fresh:font-bold data-fresh:text-foreground lg:hidden" />
      </div>
      {/* From lg the place leads its column in body ink, its age and type under it. */}
      <p data-job-where="" className="hidden min-w-0 lg:col-start-3 lg:row-start-1 lg:row-span-3 lg:-my-2 lg:block lg:self-center">
        {place ? <span className="block text-t-card text-body [overflow-wrap:anywhere]"><Tr text={place} /></span> : null}
        <span className="block text-t-meta text-muted-foreground">
          <PostedAgo iso={l.postedAt} inHtml={clockInHtml} markFresh className="data-fresh:font-bold data-fresh:text-foreground" />
          {jobTypeText ? <>{' · '}<span className="whitespace-nowrap">{jobTypeText}</span></> : null}
        </span>
      </p>
    </div>
  )
})

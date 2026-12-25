'use client'

import { useLanguage, useTr } from '@/context/language-context'
import { useCurrency } from '@/context/currency-context'
import { approxCurrency } from '@/lib/fx-band'
import { compactVnd, compactVndStep, formatMoneyFull, HUGE_VND, moneyLocale } from '@/lib/vnd'
import { formatMoney } from '@/lib/currencies'
import { priceUnitSuffix } from '@/lib/price-unit'
import { cn } from '@/lib/utils'

type Props = {
  price: number
  /**
   * Listing.listingType, when the caller has it. ⛔ A JOB AT PRICE 0 IS NOT "FREE": it means the pay
   * is not given as one đồng figure (none stated, per hour in another currency, or a range the
   * listing keeps as text in its Details). The label is decided HERE, not at call sites — it was
   * first passed per call site and every surface that forgot it (list rows, map, search suggestions,
   * the jobs landing rail) printed "Free" on a job. Neutral on purpose: "negotiable" would be false
   * for a posting that states its pay.
   */
  listingType?: string | null
  /**
   * Whether the listing LINKS OUT to an original posting (SerializedListing.isPartnerBooking — an
   * imported job). Read only for a price-0 job, which means two different things: a LINKED job states
   * its pay elsewhere ("Salary: see details" — a range or another currency, on the posting), while an
   * employer's OWN job at 0 is one whose Salary was left empty in the post wizard, i.e. agreed with
   * the candidate ("Salary: negotiable" — what the wizard's preview and the listing page say; review,
   * 2026-10-01). ⚠️ Only an explicit `false` says negotiable: a caller that does not know keeps the
   * neutral "see details", which is true of both.
   */
  linked?: boolean
  /**
   * CARD ONLY: what a price-0 LINKED job prints instead of the salary label — since 2026-11-09 its EMPLOYER
   * (listing-card.tsx `jobMeta`, serialize.ts cardJobFacts), in the muted no-figure ink like the label it replaces, so a
   * real salary still stands out in price orange. `null` means the card looked and found no employer: the label stays.
   * Left out (every other surface: rows, map, suggestions) nothing changes. Ignored on anything but a LINKED job at 0.
   * (rentals-09 printed "Full-time · Hanoi" here in body ink; the 2026-11-07 audit moved the type to the info line.)
   * ⛔ NEVER ON AN EMPLOYER'S OWN JOB (`linked === false`). Its label is "Salary: negotiable" — a fact
   * about the pay that the type would drop, and on a phone the slot truncates, so even "Full-time ·
   * negotiable" would lose the one word that matters. The plan's target is the linked board's
   * uninformative "Salary: see details" only.
   */
  jobMeta?: string | null
  /**
   * CARD ONLY: mark the FIGURE — the amount and its unit — as `data-fab-avoid`, so the floating support
   * mark fades over it instead of covering it (back-to-top.tsx, the owner's 09-25 yield model).
   * ⚠️ THE FIGURE, NOT THE ROOT AND NOT THE CARD'S ROW. fab-clearance.ts reads any obstacle at least
   * min(60% of the viewport, 240px) wide as a BAR and RAISES the cluster over it instead of fading it.
   * The card's price row is full width (it is the "≈ $" container), and this root also holds the
   * estimate: measured with the real face, a large rent's root is 242–260px at 18px ("45.000.000 đ /
   * tháng ≈ $1,731"), and a wrapped one spans its whole 240–263px tablet row — a bar either way. The
   * figure alone is 202px at most (a nine-figure rent, 18px), so it is always a small obstacle. The
   * wrapper is an inline span, so the line breaks exactly as before; without the prop nothing renders.
   */
  fabAvoid?: boolean
  /**
   * CARD ONLY, ENGLISH ONLY (UI climb batch 81, 2026-11-13): the unit prints short and glued to the mark — "3.79M đ/mo",
   * "400,000 đ/hr" — so a rent keeps its "≈ $" on the same line on a 360px phone. Measured on live /c/rentals (48 rents):
   * the spaced "/ month" wrapped 40 at 360 and 47 at 320; the short form wraps 0 and 1. Blind A/B at 360, Opus 6.31 → 7.00.
   * ⛔ NEVER A HIDDEN UNIT (the `unit` note above): the short word is still on screen, a screen reader hears the full
   * "/ month" (the short run is aria-hidden, the long one sr-only), and an unknown unit keeps its long form.
   * Vietnamese and the nine MT languages are untouched ("/ tháng" — the owner's 10-18 "triệu" form, vnd.ts). The listing
   * page never passes it: its price has room for the whole word.
   * ⚠️ KNOWN TRADE — A MACHINE-TRANSLATED READER: their page is the English variant and their language is adopted after
   * mount (language-context.tsx), so a card first paints "đ/mo" and then swaps to the long translated unit. Where that
   * unit then needs a second line (a rent at 360px) the row grows once on that swap; the state it ends in is exactly
   * today's. English and Vietnamese never swap.
   */
  shortUnit?: boolean
  /**
   * CARDS AND ROWS ONLY (UI climb batch 87, 2026-11-13): an employer's own job with no figure reads "Negotiable" /
   * "Thỏa thuận" — on a job card the word "Salary" says what the slot already is. The listing page keeps "Salary: negotiable".
   */
  cardWords?: boolean
  currency: string
  priceUnit: string
  /** NARROW SURFACES ONLY (cards, dashboard rows, the chat strip): an amount of HUGE_VND or more shows
   *  in the reader's scale words — "95 tỷ đ" / "95 billion đ" / "950亿 đ" (src/lib/vnd.ts compactVnd). Below that, and everywhere
   *  without the prop (the PDP), every digit shows as before. */
  compact?: boolean
  /** With `compact`: the threshold, default HUGE_VND. A PAIR shown together (the card's price and its struck
   *  "was" price) passes one shared threshold so a drop across 10 tỷ never mixes "10,04 tỷ đ" with
   *  "9.990.000.000 đ". A CARD or ROW passes `cardCompactAbove(listing)` (src/lib/vnd.ts): RATE_COMPACT_VND for a
   *  per-unit price, so a rent reads "8.5M đ / month" / "8,5 triệu / tháng" (owner 2026-10-18), and since 2026-11-14
   *  for a sale price exact to the thousand, "12.8M đ" / "12,8 triệu" (owner-approved 2026-11-14, decision 4); below a tỷ
   *  the amount reads in millions. The PDP's sticky bar passes `rateCompactAbove(listing)`: per-unit only, so its sale
   *  price keeps every digit. With `native`, an English or MT millions figure is aria-hidden and screen readers hear every
   *  digit from an sr-only run (`spoken`, batch 94). ⚠️ No "đ" after "triệu": the owner's explicit exception for that one form
   *  (2026-10-18, Chợ Tốt's wording — at 390px it puts the "≈ $" back on the line for most rents under 10 triệu and
   *  the whole ones to 25 triệu; vnd.ts RATE_COMPACT_VND has the sweep and its exceptions); the tỷ words and
   *  every other language keep the mark. The record and the measurements are in vnd.ts RATE_COMPACT_VND. */
  compactAbove?: number
  /** Dual-currency approximation (user decision 2026-07-13): true = always show,
   *  'sm' = only at sm+ (one-line rows that fight for phone width), false = off.
   *
   *  ⚠️ 'sm' HIDES THIS SLOT ONLY WHEN IT REALLY IS AN APPROXIMATION — see `approxIsEstimate`. */
  dual?: boolean | 'sm'
  /** Unit suffix (" / service", " / month"): true = always, 'sm' = only at sm+, false = never.
   *  On a one-line ROW the suffix is the widest, least informative part (every visa row reads
   *  "/ service") and it is what pushed the price into the action icons — so a row may hide it,
   *  because a row carries a category, a district and other context that disambiguate.
   *
   *  ⛔ THERE IS DELIBERATELY NO 'fit' HERE, AND IT WAS WRITTEN AND THEN REMOVED. Hiding the
   *  suffix by container width would have dropped "/ month" from every card under 208px — all
   *  phones and every rail — so a rental at "15,000,000 VND / month" would render as
   *  "15,000,000 VND" and read as a SALE price. That is not a layout trade, it is a change of
   *  meaning, and it is exactly the case a marketplace cannot get wrong. A reviewer caught it
   *  before it shipped. If a card genuinely cannot fit the price, the price WRAPS — two truthful
   *  lines beat one misleading one. Only `dual` gets the container treatment, because an FX
   *  approximation is the one part that carries no meaning of its own. */
  unit?: boolean | 'sm'
  /** The STORED đồng amount always LEADS ("2,250,000 đ ≈ $87" — on a card "2.25M đ ≈ $87" since 2026-11-14,
   *  `compactAbove`), whatever display currency the viewer picked — for scan surfaces: feed cards, rows, map
   *  popups, search suggestions (owner, 2026-09-13). The "≈ $" approximation behaves exactly as on every other price (same rate band,
   *  same reserved slot while rates load, same `dual` control); only the PRIMARY figure changes.
   *  ⚠️ History, so it is not re-tried: a first cut dropped the approximation for the default viewer
   *  to make the card "clean", and the owner asked for it back the same day ("approximate price in
   *  usd disappeared add it back after d price"). A second cut showed the viewer's PICKED currency as
   *  the "≈" instead, which reviewers showed had no rate sanity check outside USD — so the "≈" stayed
   *  dollars for everyone and the picker did nothing here. ⛔ SINCE 2026-11-23 it IS the pick again
   *  ("the currency change is not working"), now behind a per-currency band (lib/fx-band
   *  `perVndRate`); a đồng viewer still gets "≈ $", and a pick whose rate fails falls back to it.
   *  ⚠️ For a ₫ listing this can never render a foreign-only figure (ND 340/2025). */
  native?: boolean
  className?: string
  /** Classes for the "≈" approximation slot only, merged AFTER its own 12px `text-xs` default (so a
   *  size here wins) and BEFORE the reserve/'sm' hiding (so nothing here can un-hide it). The slot used
   *  to be `0.8em` of the price, which put it off the type scale at every size: 12.8px on a card,
   *  14.4px at `sm:text-lg`, and 24px under the PDP's 30px headline. A fixed step is the canon; a
   *  surface whose price is far larger or smaller than a card's says so here — the PDP headline
   *  passes 16px (`text-base`, under its 30px figure), and every price at
   *  12px or below keeps its ≈ smaller than the figure it follows (`text-3xs`): the card's 11px struck
   *  "was" price, the map building card's unit tiles, and the search suggestions' rows (which inherit
   *  12px from their row — check the INHERITED size, not just the className, when adding a caller). */
  approxClassName?: string
  /** Classes for the unit suffix's wrapper (" / month") only — the span that holds the separating space and the suffix's own
   *  nowrap run, so the amount/unit break and the "never a lone /" rule below are untouched. The rental listing page sets
   *  its unit in body size and ink beside a 22px figure (owner-approved 2026-11-14, cook r05 rental-c; src/lib/rental-sheet.ts).
   *  Without it the markup is byte-identical. Where the unit is glued short (`shortUnit`: English "đ/mo") it lands on the
   *  visible short run ("/mo") instead — that run IS the unit there, and it sits inside the amount's nowrap run, so the wrap
   *  rules still cannot split it. The wide rental card sets its unit regular beside the bold figure (owner-approved
   *  2026-11-14, cook r06 rentals-a: "the figure is the price") in both shapes. */
  unitClassName?: string
}

/**
 * Renders a price in the viewer's chosen DISPLAY currency (live-converted from the
 * stored VND amount; defaults to VND), plus a QUIET dual-currency approximation for
 * every viewer in every language: "≈ $x" beside any non-USD display, and "≈ x đ"
 * beside a USD display — small and muted so it never overshadows the main price.
 * The unit suffix (e.g. "month") is translated; separators follow the language
 * ("12.000.000 đ" for vi). Locale-swap stays hydration-safe the tr() way. A rare
 * non-VND stored listing shows as-is, with no approximation (no reliable rate).
 */
/** Nominal đồng-per-dollar, expressed the way /api/fx publishes it (currency per 1 VND), used
 *  ONLY to size the invisible placeholder that reserves the approximation's slot before the real
 *  table arrives. It is never displayed and never used for a figure a viewer can read, so it does
 *  not need to be accurate — only the right order of magnitude, so the reserved box is the right
 *  number of digits wide. */
const FX_RESERVE_RATES = { USD: 1 / 26_000 }

/** The English units a card prints short (`shortUnit`, batch 81). A Map, so a stored 'VND/toString' finds nothing; any unit
 *  missing here keeps its long "/ <unit>". */
const SHORT_UNIT_EN: ReadonlyMap<string, string> = new Map([['month', 'mo'], ['week', 'wk'], ['day', 'day'], ['hour', 'hr']])

/** `fabAvoid`'s wrapper — a fragment without it, so every other surface renders exactly as before. */
function FigureRun({ fabAvoid, children }: { fabAvoid?: boolean; children: React.ReactNode }) {
  return fabAvoid ? <span data-fab-avoid="">{children}</span> : <>{children}</>
}

export function Price({ price, currency, priceUnit, compact = false, compactAbove = HUGE_VND, dual = true, unit: showUnit = true, native = false, className, approxClassName, unitClassName, listingType, linked, jobMeta, fabAvoid, shortUnit = false, cardWords = false }: Props) {
  const { lang, tr } = useLanguage()
  const { currency: displayCur, rates, ratesPending } = useCurrency()
  const locale = moneyLocale(lang)
  // A zero price is FREE, not "0 VND". Rendering the number was actively misleading on the one
  // surface that has one — the trip-planning service, where planning genuinely costs nothing and
  // the fee is quoted later in chat — because "0 VND" in 3xl bold reads as a broken card rather
  // than a deliberate offer. The unit suffix is dropped with it: "Free / service" is nonsense.
  // Guarded on price > 0 rather than truthiness so a negative never slips through as free.
  // Unit suffix is translatable; bare "VND"/empty has none.
  // ⚠️ "/ service" IS NOT SHOWN, ANYWHERE (owner, 2026-09-13: "remove /service from price on services
  // category"). Unlike "/ month" it carries no meaning a buyer could misread — a service is priced per
  // service by definition — and it was the widest, least informative run on every visa and trip card.
  // DISPLAY ONLY: the stored `priceUnit` stays 'VND/service', which openers.ts's isRatePrice() still
  // reads to avoid "can I collect it today?" openers on a service. "/ month" stays; see `unit` above.
  // The parse itself lives in `priceUnitSuffix` (lib/price-unit.ts), so nothing else that states a
  // listing's unit reads the column a second way.
  const unitRaw = priceUnitSuffix(priceUnit)
  const unit = useTr(unitRaw ?? '') // hook called unconditionally (no-op when empty)
  // VND-stored listings convert to the display currency; the rare non-VND listing
  // is shown in its own currency, unconverted.
  const isFree = price === 0
  // ⚠️ A PRICE-0 JOB CARRIES NO FIGURE, SO IT DOES NOT WEAR THE PRICE INK. "Salary: see details" is a
  // pointer to the posting, not an amount — and docs/design-language.md §3 is explicit that prices,
  // and ONLY prices, wear `text-price`. Rendered in the root span below, it came out in the commerce
  // orange at full price weight, the loudest words on the card for the one line that states nothing.
  // (Since 2026-11-14 `--price` is INK, owner-approved — the orange is retired — so what sets a price apart is its
  // weight and the card's `text-t-price` size; the muted/body ink here still keeps a non-figure out of that voice.)
  // Body ink instead, at the semibold tier — which this family renders at 700 (globals.css retargets
  // 600 onto the one bold cut it ships), so the colour is what sets it apart, and the price row keeps
  // its weight. Size stays the caller's (tailwind-merge keeps it), so the line box, and with it every
  // card skeleton, is unchanged. "Free" keeps the price ink: it IS the price.
  // A teacher profile reads like a job's salary line (plain, no price weight) — it is a person, not a price.
  const noFigure = isFree && (listingType === 'job' || listingType === 'teacher')
  // A LINKED job only — an employer's own job keeps "Salary: negotiable" (see `jobMeta`).
  const jobSlot = noFigure && listingType === 'job' && linked !== false && jobMeta !== undefined
  const step = compactVndStep(price)
  const compacted = compact && currency === '₫' && price >= compactAbove
  const shown = price % step === 0 ? price : Math.round(price / step) * step
  // ⚠️ SHORT ON SCREEN, EVERY DIGIT SPOKEN (UI climb batch 94, 2026-11-14 — batch 81's `shortUnit` pattern applied to the
  // figure): a native card's or row's millions figure, "12.8M đ" / "≈ 8.556M đ" / "1280万 đ", is aria-hidden and an sr-only
  // run in front of it says "12,800,000 đ" — the exact stored amount, never the rounded one. Only in the millions band (the
  // tỷ words are words already) and never in Vietnamese: "12,8 triệu" is how the market says it (vnd.ts RATE_COMPACT_VND).
  // `native` keeps it off every non-native compact surface — the PDP's sticky bar, the dashboard rows — whose DOM is unchanged.
  // English and the MT languages share the English grouping (moneyLocale), so the run cannot differ across hydration.
  const spoken = !isFree && compacted && native && lang !== 'vi' && shown < 1_000_000_000 ? formatMoneyFull(price, '₫', locale) : null
  const amount = isFree
    // A teacher profile (2026-09-30) has no price: it is a person, never "Free". Since 2026-11-09 it says the rate is asked
    // for, not "Teacher profile" — on /c/teachers every card is one (all21 phone hunt #4). ⚠️ "Thù lao" (pay, a fee), never
    // "Học phí" (tuition a student pays): the figure is a teacher's salary OR cover rate (profile.ts teacherCardPrice), and
    // a school reading the card is not paying tuition (commit review).
    ? (listingType === 'teacher' ? tr('Rate on request', 'Thù lao: liên hệ')
      : jobSlot && jobMeta ? jobMeta
      : noFigure ? (linked === false ? (cardWords ? tr('Negotiable', 'Thỏa thuận') : tr('Salary: negotiable', 'Lương: thỏa thuận'))
        // A caller that knows the job links out says where the pay is (codex all13: "see details" promised a figure the job
        // page does not have; that page says "Salary: see the original posting"); one that does not keeps the neutral words. As short as
        // "see details" (t35, both blind judges: "see the posting" took two lines on a phone card and broke the row's line).
        : linked === true ? tr('Salary: see posting', 'Lương: xem tin gốc')
        : tr('Salary: see details', 'Lương: xem chi tiết'))
      : tr('Free', 'Miễn phí'))
    // `compact`: a narrow surface shows HUGE_VND+ in words ("95 tỷ đ") — only while the figure shown is
    // đồng (`native`, or a VND viewer). A viewer in USD/EUR/KRW/… keeps their own currency (opus, 2026-10-05).
    // compactVnd prints a whole number of its step exactly — a million in tỷ, a thousand in millions (a card's
    // per-unit price, `compactAbove` RATE_COMPACT_VND — owner 2026-10-18; a card's exact sale price since 2026-11-14,
    // which cardCompactAbove never hands an odd figure, so a sale is never "≈" under 10 tỷ); an odd figure is rounded to the step
    // and MARKED "≈", so a card never states a falsely exact amount, yet still never paints a 12-digit run into
    // the next card (opus, two rounds, 2026-10-05). The PDP shows the exact digits either way.
    : compacted
      ? (price % step === 0 ? compactVnd(price, lang) : `≈ ${compactVnd(shown, lang)}`)
    // ⛔ ĐỒNG LEADS ON EVERY SURFACE (owner 2026-12-02, "vnd price alongside ruble"; NĐ 340/2025): a page that led with the pick
    // showed rubles and dollars and no đồng at all.
    : formatMoneyFull(price, currency, locale)
  // ⚠️ NO LEADING SPACE — the space that separates the suffix from the amount is rendered as its
  // own text node OUTSIDE both nowrap spans, because that space is the ONLY break opportunity the
  // price line has. See the suffix markup below.
  const suffix = !isFree && unitRaw && showUnit !== false ? `/ ${unit}` : null
  // `shortUnit` (batch 81): English glues the short unit to the mark INSIDE the amount's last nowrap run — "đ/mo" can never
  // split, and the line can still break before the "≈ $" (the <wbr> below). An 'sm'-only unit (a row) keeps its long form.
  const shortWord = suffix && shortUnit && lang === 'en' && showUnit === true && unitRaw ? SHORT_UNIT_EN.get(unitRaw) : undefined
  const glued = shortWord ? (
    <>
      <span aria-hidden="true" className={unitClassName}>/{shortWord}</span>
      <span className="sr-only"> {suffix}</span>
    </>
  ) : null

  // Approximation: USD unless the display already IS USD (then VND). Rendered only
  // once rates exist (prefetched + cached 12h by the provider) and for real prices.
  //
  // ⚠️ THE RATE IS PLAUSIBILITY-BANDED VIA vndPerUsd, not merely truthy. `rates.USD` arrives from
  // an upstream that publishes "currency per 1 VND"; a negative, infinite or wrongly-scaled value
  // is positive-but-absurd and would print a confidently wrong dollar figure beside a real price.
  // Shared with useDualMoney so the marketplace and the trip planner cannot disagree about when an
  // approximation is safe to show — a reviewer correctly pointed out that two copies of this rule
  // are only equal until one of them changes.
  let approx: string | null = null
  // ⚠️ TRUE WHEN `approx` HOLDS A STAND-IN, NOT A RATE. See the block below the assignment.
  let approxReserved = false
  // `dual`/`unit` of 'fit' are truthy here on purpose: the element is always RENDERED and hidden
  // by a container query in CSS. Deciding it in JS would need the container's width, which is not
  // known at render and would tear on resize.
  // The "≈" currency. ⛔ ON A `native` SURFACE IT IS THE VIEWER'S PICK (2026-11-23, owner: "the currency change is not
  // working"): đồng still leads, and a EUR viewer reads "2.25M đ ≈ €78" instead of a "≈ $" that ignored the picker — every
  // scan surface (cards, rows, popups) looked dead to a switch. Dollars for a đồng or USD viewer, and whenever the pick's
  // rate fails its band (approxCurrency).
  const est = approxCurrency(displayCur, rates)
  if (dual !== false && currency === '₫' && price > 0) {
    // An estimate that rounds to $0 says nothing — a "1 đ, contact me" price read "≈ $0" (break-ui,
    // 2026-10-05). Under half a dollar there is no approximation; the branch still CLAIMS the rate case,
    // so a tiny price never falls through to the reserve below.
    // (Half a unit of the "≈" currency: ₩0 and ¥0 say nothing either.)
    if (est) { if (price * est.rate >= 0.5) approx = formatMoney(price, est.code, rates, locale) }
    // ⚠️ ONLY WITH NO SERVER RATE SINCE 2026-11-03: the HTML normally carries the real one (lib/fx-seed.ts), and this is the fallback when that failed.
    // ⛔ THIS BRANCH RENDERS A FIGURE THAT IS NEVER SHOWN, AND THAT IS THE ENTIRE POINT.
    // /api/fx is deferred to an idle slot for the default VND viewer, so the "≈ $x" slot used to
    // appear ~620ms after paint and push everything under it down a line: on the PDP the whole
    // desktop buy box — H1, metadata and the Chat CTA — dropped 26px on every first visit, which
    // is a CLS hit on the most valuable page in the app. Rendering the slot from a FIXED nominal
    // rate reserves its width in the SSR HTML, so the real approximation lands into a box that is
    // already the right size and nothing moves.
    // ⚠️ IT IS `invisible`, NOT a rate we are willing to publish: visibility:hidden keeps the
    // geometry and paints nothing, and the span is aria-hidden below, so no viewer and no screen
    // reader ever meets this number. NĐ 340/2025 is about the figure a shopper SEES; a stand-in
    // that is never seen is a layout box, not a price. Do not "fix" it by making it visible, and
    // do not swap `invisible` for `opacity-0` (still hit-testable) or `text-transparent`
    // (selectable, and copied into the clipboard as a confidently wrong dollar figure).
    // ⚠️ IT RESERVES THE WIDTH FOR 99.7% OF PRICES, NOT ALL OF THEM, AND THE GAP IS MEASURED.
    // tabular-nums above makes every digit the same width, so the stand-in and the real
    // approximation differ only when the digit COUNT does. Swept every 10 000 ₫ from 50 000 to
    // 2bn against 25 000/25 500/26 000/26 500/27 000 ₫ per $ — 999 980 pairs: 99.67% identical
    // width, 0.30% off by one character, 0.03% off by two. The two-character case is a price that
    // straddles $1 000 ($961 vs $1,000 — the thousands comma arrives with the digit), which a
    // reviewer found after the first version of this comment claimed one character was the worst
    // case.
    // ⚠️ SO THE CLAIM IS 99.67%, NOT "NO SHIFT", and a second reviewer was right to press on the
    // difference: on a card narrow enough to have less than two characters of slack, a price in
    // that 0.33% can still cross the `<wbr>` when the real rate lands and take the second line
    // with it. That is the same failure this replaces, at 1/300th the frequency, and closing the
    // remainder needs a server-rendered rate rather than a nominal one. Do not restate this as
    // "exact", and do not widen the reserve to hide it — a wider box is a visible gap on the
    // 99.67%.
    // ⚠️ A STORED USD VIEWER IS NOT SERVED BY THIS AND CANNOT BE. `displayCur` is read from
    // localStorage in an effect, so on the server every viewer looks like a VND one and gets the
    // dollar-shaped stand-in; a viewer whose stored currency is USD then hydrates into branch one,
    // where the second slot holds the full đồng price and the box grows. That shift is older than
    // this code — the same viewer previously went from NO span to the đồng string, so the reserve
    // makes their jump smaller, not larger — and closing it needs the display currency in the SSR
    // response, not a better placeholder. Noted so the next reader does not re-derive it.
    else if (ratesPending && price * FX_RESERVE_RATES.USD >= 0.5) { approx = formatMoney(price, 'USD', FX_RESERVE_RATES, locale); approxReserved = true }
  }
  // ⛔ THE SECOND FIGURE IS NOT ALWAYS THE ESTIMATE, AND 'fit' MUST NOT HIDE IT WHEN IT IS NOT.
  // Read the branch above: for a viewer whose display currency is USD, `amount` is the CONVERTED
  // dollar figure and this second slot holds the stored ĐỒNG price — the authoritative number,
  // the one the buyer actually pays. Hiding it on a narrow card would leave a USD-viewing expat
  // looking only at an FX estimate, with the real price nowhere on the card.
  // ⚠️ It is also the legally load-bearing one: under NĐ 340/2025 a Vietnamese marketplace
  // displaying prices in USD is sanctionable, so the đồng figure is the last thing that may be
  // dropped for space. 'fit' therefore only ever hides a genuine approximation.
  // A reviewer caught this; the first version applied the container query unconditionally.
  // ⚠️ ALWAYS AN ESTIMATE SINCE 2026-12-02: đồng leads on every surface, so the second figure is never the stored price.
  const approxIsEstimate = true

  // A job's no-figure label is ONE line, truncated, never wrapped at its last space as a figure is (t35: a two-line label
  // pushed every title in a phone row out of line). It is words, not digits, so there is no unit to keep with it.
  // inline-block: some callers set the price inline beside other text, where a block would break it. After every hook above.
  if (noFigure && listingType === 'job') return <span title={amount} className={cn('inline-block max-w-full truncate align-bottom font-semibold text-body', jobSlot && 'text-muted-foreground', className)}><FigureRun fabAvoid={fabAvoid}>{amount}</FigureRun></span>

  return (
    // tabular-nums: fixed-width digits so price columns align across card grids.
    //
    // ⚠️ THE WEIGHT LIVES HERE, NOT AT THE CALL SITES (owner, 2026-08-11: "prices bolder on
    // products, make sure its implemented everywhere"). It was previously repeated as
    // `font-extrabold` at eight call sites, `font-semibold` at a ninth, and omitted at two —
    // which is exactly how a "make it consistent" instruction quietly becomes untrue again the
    // next time someone adds a surface. Owning it in the component means a new <Price /> is
    // correct by default and the audit cannot drift.
    //
    // ⚠️ A CALL SITE CAN STILL OVERRIDE IT, AND TWO MUST: the struck-through PREVIOUS price on
    // the PDP and the card is deliberately light — a heavy strikethrough competes with the
    // price that actually applies. Those pass an explicit weight, and cn()'s tailwind-merge
    // makes the later class win. Do not "tidy" those away.
    // ⚠️ 800, AND THE REASON IT LOOKED WRONG FOR SO LONG WAS NEVER THE NUMBER.
    // This value moved four times. The history is worth keeping because three of those moves
    // were chasing a symptom:
    //   · 800 originally, at eight call sites, with a ninth on 600 and two omitting it.
    //   · centralised here, still 800 — which changed nothing anyone could see, reported back
    //     three times as "prices are still not bold".
    //   · raised to 900, with a matching Be Vietnam Pro 900 cut added in layout.tsx — which ALSO
    //     changed nothing anyone could see, and was reported back again.
    //   · 800 (here), once the real cause was found and fixed.
    // ⚠️ THE REAL CAUSE WAS THAT NONE OF IT WAS RENDERING. Measured 2026-08-12 with CDP
    // `CSS.getPlatformFontsForNode`, which reports the font Chrome actually rasterised with:
    // price, heading and body all came back **Arial**. next/font's localFont had injected an
    // adjusted `local(Arial)` companion face into --font-inter-vn WITHOUT a unicode-range, and
    // that face sits first in --font-sans, so it matched every Latin character and the UI face
    // was never reached. Arial has no 900 — `font-black` collapsed to Arial Bold, and no weight
    // written here could ever have made a difference. The fix is `adjustFontFallback: false` in
    // layout.tsx; see the block there.
    // With the real face rendering the weight finally mattered: 900 read too heavy at price size
    // ("too bold try 800"), then the app moved to Open Runde, whose ceiling IS 700 — four static
    // cuts, no variable axis — and the owner settled on 700 ("make prices 700"). So this is Bold,
    // the heaviest the family has, and globals.css retargets 800/900 to 700 for the same reason.
    /* ⛔ THE COLOUR IS THE PRIMITIVE'S NOW, NOT EACH CALL SITE'S. Eight surfaces each passed
       `text-accent-foreground` — the brand blue — so "make prices red" would otherwise have meant
       eight edits and a ninth site rendering blue the day someone adds one. It is a default, so
       tailwind-merge still lets a caller override it where the price is NOT the headline number:
       the struck-through previous price stays `text-ink-4`, and the price over a video stays
       `text-white` for legibility on an image. 
 *
 *   ✅ BLAST RADIUS, ENUMERATED RATHER THAN ASSERTED — `grep -rn '<Price' src`, all 11 sites:
 *   listings/[id] 617 and 628 · availability-client 162 · listings-video-feed 378 · listing-card
 *   1036 and 1054 · dashboard-listing-row 196 and 220 · seo-landing 267 · search-suggest 235 ·
 *   compact-listing-row 168. ⚠️ GREP FOR `<Price` WITHOUT THE TRAILING SPACE — 628 opens a block
 *   comment on its own line and a `<Price ` pattern filtered against comments drops it, which is
 *   exactly how the first version of this list said "all 10" and then cited an eleventh.
 *   Three override the colour, all on Price's OWN className so tailwind-merge resolves it and the
 *   caller wins: `text-white drop-shadow` over video (378) and `text-ink-4 line-through` on the two
 *   struck "was" prices (628, 1054; the card's is `text-muted-foreground` since 2026-11-14, src/lib/card-text.ts CARD_WAS). None sits on a brand fill, and none inherits its colour from a
 *   wrapper — that is the case that would flip red silently, so re-run the grep before adding a
 *   twelfth.
 */
    <span className={cn('tabular-nums font-bold text-price', noFigure && 'font-semibold text-body', (jobSlot || (noFigure && listingType === 'teacher')) && 'text-muted-foreground', className)}>
      {/**
        * ⛔ THE AMOUNT AND ITS UNIT ARE ONE UNBREAKABLE RUN. Without this the price broke between
        * the number and the currency word on EVERY phone width — measured on the home feed, 12 of
        * 12 cards at 320px, 360px and 390px, 8 of 12 at 430px: the block rendered 45px tall against
        * a 23px line-height, i.e. "9,490,000" on line 1 and "VND ≈ $361" on line 2. On the
        * most-repeated element in the product.
        * ⚠️ IT IS NOT A WIDTH PROBLEM — "9,490,000 VND" measures 135px inside a 175px column. It was
        * pushed over only because the `≈ $361` sub-span shares the same inline run, so the line
        * filled and the break landed at the last space before it. Widening the column would not
        * have fixed it; this does, and leaves the conversion free to wrap, which is the wrap the
        * comment below deliberately keeps.
        * ⛔ IT WRAPS THE AMOUNT+UNIT ONLY, NOT THE WHOLE SPAN. `whitespace-nowrap` on the parent
        * would force "9,490,000 VND ≈ $361" onto one line and overflow the card instead.
        * ⚠️ HOW TO RE-MEASURE IT: `height > lineHeight * 1.6`. `getClientRects().length` returns 1
        * for this span even when the text occupies two lines — that metric is what made me refute
        * this bug as a false positive the first time it was reported.
        */}
      {/* ⛔ THE DIGITS ARE THE UNBREAKABLE RUN — THE CURRENCY WORD IS NOT, and that split is what
          stops a long price painting over the next card. Owner, 2026-09-06, from inside the iOS
          app: "103,000,000 VND" and "58,990,000 VND" touching in a 2-column feed.
          ⚠️ IT REPRODUCES ONLY UNDER OS TEXT SIZE, which is why the browser looked clean and the
          app did not. The native shell injects the device's text scale into the WebView (clamped
          to 1.75 in native-text-zoom.ts), and text zoom multiplies every computed size — no CSS
          ceiling can hold it. Measured at 430pt, "103,000,000 VND" inside a 199px card:
            1.00×  160px  fits (2px of slack — the state every browser test saw)
            1.30×  208px  overflows by 11px
            1.50×  240px  overflows by 43px
          ⚠️ THE OLD COMMENT ABOVE IS STILL RIGHT ABOUT ITS OWN BUG, AND THIS IS NOT THAT BUG. It
          describes the amount breaking from the currency at NORMAL text size because the `≈ $361`
          shared the same inline run and filled the line. That cause is gone: the approximation and
          the unit are each their own run now, so this space is used ONLY when the digits plus the
          currency genuinely cannot fit — at which point two truthful lines beat painting over the
          neighbouring card. The digits never split, and nothing is ever truncated.
          ⚠️ SPLIT AT THE LAST SPACE, not the first: "103,000,000 VND" and the vi form
          "12.000.000 đ" both put the currency last, and a thousands separator is never a space in
          either locale. The compact forms keep it so — "8.5M đ", "1,2 tỷ đ", "95 billion đ" cut before
          the mark — except a card's Vietnamese millions, which carry none (owner, 2026-10-18; vnd.ts
          RATE_COMPACT_VND): "8,5 triệu" and "≈ 8,556 triệu" cut before the scale word. Still never
          inside the digits, and used only when the figure and "triệu" cannot share a line — under OS
          text size: at 1.75× an odd "≈ 8,556 triệu" sums to 178px against the 173px column at 390 —
          where the old "… triệu đ" left "≈ 8,556 triệu" unbreakable. Two truthful lines, as with
          "103,000,000" / "VND". */}
      <FigureRun fabAvoid={fabAvoid}>
      {/* `spoken` (batch 94): the full figure for assistive tech FIRST, then each visible text run aria-hidden INSIDE its
          nowrap span — so the runs, the break between them and `glued`'s own sr-only "/ month" (never under an aria-hidden
          parent) are exactly as before. Without `spoken` the markup is byte-identical to before. */}
      {/* The trailing space is inside the sr-only run, so it paints nothing; without it a text extractor read the spoken
          figure glued to the visible one, "1,200,000 đ1.2M đ" (AEO checker, 2026-11-17). */}
      {spoken && <span className="sr-only">{spoken}{' '}</span>}
      {(() => {
        const run = (s: string) => (spoken ? <span aria-hidden="true">{s}</span> : s)
        const cut = amount.lastIndexOf(' ')
        if (cut < 0) return <span className="whitespace-nowrap">{run(amount)}{glued}</span>
        return (
          <>
            <span className="whitespace-nowrap">{run(amount.slice(0, cut))}</span>{' '}
            <span className="whitespace-nowrap">{run(amount.slice(cut + 1))}{glued}</span>
          </>
        )
      })()}
      {/* ⛔ THE UNIT SUFFIX IS ITS OWN NOWRAP RUN, SEPARATED FROM THE AMOUNT BY A REAL SPACE — so
          the price can wrap at the unit and NOWHERE else. Until 2026-09-05 the suffix sat INSIDE
          the amount's nowrap span, which made "2,370,000 VND / service" one unbreakable run; the
          `unit` doc above promised "if a card cannot fit the price, the price WRAPS" and the DOM
          could not deliver it. MEASURED on eno.vn ?q=visa, 2-column feed: 8 of 8 service cards
          overflowed — by 24–40px at 390 (179px column), 39–57px at 360, 73–77px at 320 — and the
          run painted straight over the neighbouring card. The owner reported it twice ("the text
          overlaps"); the first fix (`unit="sm"`, f780cc23) applied only to rows that PASS `unit`,
          and the card never did — hiding "/ month" on a card is the meaning change the doc above
          forbids anyway. After: "2,370,000 VND" on line 1, "/ service ≈ $91" on line 2, 45px tall —
          the two-line height the skeleton already reserves. Zero overflowing cards at 320–430.
          ⚠️ The suffix is nowrap on its own so "/ dịch vụ" never strands a lone "/" at a line end
          (the same fault the approximation below guards against). ⚠️ The separating space lives
          OUTSIDE both nowrap spans — a space at the start of a nowrap span is not a break
          opportunity, and two adjacent nowrap inlines with nothing between them cannot break at all
          (the `<wbr>` lesson below). For the 'sm' variant the space is inside the hidden wrapper so
          the compact row's one-line width is unchanged below sm. */}
      {suffix && !glued && (
        <span className={cn(showUnit === 'sm' && 'hidden sm:inline', unitClassName) || undefined}>
          {' '}
          <span className="whitespace-nowrap">{suffix}</span>
        </span>
      )}
      </FigureRun>
      {/* ⛔ A ZERO-WIDTH BREAK OPPORTUNITY, AND WITHOUT IT THIS ROW CANNOT WRAP AT ALL. Both spans
          carry `whitespace-nowrap` and JSX strips the newline between them, so there is no text
          node here — and two adjacent inline boxes with no intervening whitespace offer the line
          breaker NOWHERE to break. The comment above claims the amount+unit wrap "wraps the amount
          only, not the whole span"; that was true of the intent and false of the DOM. Measured on a
          real card: "58,990,000 VND ≈ $2,246" rendered 218px on ONE line inside a 164–199px column,
          overflowing by 21px at 430 and 56px at 360 and painting over the NEXT card in the grid.
          Owner reported it as "some overlap issue" with a screenshot of exactly that collision.
          ⚠️ `<wbr>`, NOT a space: a space would add to the 6px `ml-1.5` and widen the one-line case
          that fits today. `<wbr>` is invisible until the break is needed. Measured after: 195px on
          two lines at 430 (2px of slack), 45px tall — which is the two-line height
          listing-card-skeleton.tsx ALREADY reserves, so the grid's footer alignment is unaffected.
          ⛔ Do not "tidy" this away as a stray tag, and do not replace it with `truncate` — half a
          price reads as the whole price to a shopper, which price-drop code here already argues. */}
      {approx ? <wbr /> : null}
      {approx && (
        /**
         * ⛔ `aria-hidden` IS CONDITIONAL, AND THE CONDITION IS THE SAME ONE THAT GOVERNS THE
         * CONTAINER QUERY — this slot does not always hold an approximation. When the viewer's
         * display currency is USD, the amount above is the CONVERTED dollar figure and this span
         * holds the stored ĐỒNG price. Hiding it from assistive tech left a blind USD-viewing
         * user hearing "one hundred and fifteen dollars" and never the đồng price they would
         * actually pay — the same NĐ 340/2025 exposure the visual fix above addresses, reached
         * through the accessibility tree instead of the layout. Found by a reviewer immediately
         * after the visual half was fixed and the a11y half was not, which is the lesson: a rule
         * about "which figure is authoritative" has to be applied everywhere the figure is
         * suppressed, not just where it is hidden with CSS.
         *
         * ⚠️ WHEN IT IS A GENUINE ESTIMATE, THE WHOLE THING IS HIDDEN — NOT JUST THE OPERATOR.
         * A screen reader was announcing "eighty-one thousand VND ALMOST EQUAL TO three dollars"
         * — on every card in the feed, every rail, and every PDP. The `≈` is spoken, and the
         * conversion doubles the length of the single most-repeated string in the product.
         * It is a CONVENIENCE for sighted scanning, not information: the price is the amount
         * above it, and the converted figure is an estimate from a live FX rate that the copy
         * elsewhere is careful never to present as a price. Hiding the whole span leaves the
         * real amount announced once, cleanly.
         * ⚠️ Do NOT "fix" this by aria-hiding only the `≈` glyph — that leaves "eighty-one
         * thousand VND three dollars", two prices run together with nothing between them, which
         * is worse than the operator.
         *
         * ⚠️ `whitespace-nowrap` KEEPS THE OPERATOR WITH ITS NUMBER. On a narrow grid card the
         * price line is genuinely too long for one line — at 1024px the feed lays out cards at
         * 228px while "3,030,000 VND / service ≈ $115" measures ~271px at 18px — so it wraps,
         * and it used to break at the space INSIDE the approximation, stranding a lone "≈" at
         * the end of line one and "$115" on line two. That reads as a rendering fault rather
         * than a second currency. Now the whole approximation moves down together.
         * This does NOT stop the wrap itself, which predates the weight change.
         * ⚠️ A CORRECTION WORTH KEEPING, because the first version of this note was wrong in a
         * way that is easy to repeat: "tabular-nums, so 800 and 900 measure identically" was
         * measured on INTER, which is variable. `tabular-nums` equalises digit advances WITHIN a
         * face, not across weights, and Be Vietnam Pro is STATIC — 800 and 900 are separately
         * drawn files. Measured on the real face at 18px: "3.030.000 đ / dịch vụ ≈ $115" is
         * 258.16px at 800 and 261.04px at 900, so Vietnamese runs ~1.1% wider at 900. Not enough
         * to change any wrap decision recorded here (the grid card has ~48px of slack at 1280),
         * but do not reuse the "identical" claim — a reviewer caught it and was right.
         *
         * ⚠️ AND ON A NARROW ROW WITH A USD DISPLAY THIS SPAN IS NOT OPTIONAL, so it can run out
         * of room on a very large price. Measured at 390px, USD display, compact row:
         * "$115 ≈ 3,030,000 VND" is 139px inside a 162px column — comfortable. A nine-figure
         * property price is the case that would not fit. The alternative is worse (hiding the
         * đồng figure entirely, which is the compliance problem the guard above exists for), so
         * the real fix if that shows up is to make đồng the PRIMARY amount on narrow surfaces
         * for USD viewers — a product decision, not a styling one.
         */
        <span
          aria-hidden={approxIsEstimate || approxReserved}
          /** ⛔ INLINE, NOT ONLY THE UTILITY CLASS, AND A REVIEWER IS WHY. `invisible` lives in the
           *  stylesheet; the stand-in figure is real text in the SSR HTML. On any load where the
           *  stylesheet is blocked, fails or is stripped — a corporate proxy, a reader mode — the
           *  class does nothing and a fabricated dollar amount becomes visible and selectable
           *  beside a real đồng price.
           *  ⚠️ IT DOES NOT COVER A CLIENT THAT IGNORES CSS ALTOGETHER, and an earlier version of
           *  this comment claimed it did. Something that drops `style=` along with the stylesheet
           *  still sees the digits; so does anything reading `textContent`. What the inline style
           *  buys is the far more common case — the CSS never arrives — and nothing beyond it.
           *  Closing the remainder means not rendering the figure at all, which costs the
           *  reservation this whole branch exists for. That is the exact NĐ 340/2025
           *  exposure the rest of this component is built to avoid, so the hiding travels with the
           *  element itself. The class stays too: it is what tailwind-merge and any future variant
           *  reason about. */
          style={approxReserved ? { visibility: 'hidden' } : undefined}
          className={cn(
            // 12px (`text-xs`), a step on the canon scale — see `approxClassName` for why it is no
            // longer `0.8em` of the price and which surfaces size it themselves.
            // tracking-normal (owner, 2026-12-19, near-miss q41.2): letter-spacing inherits as a LENGTH, so a 32px figure's
            // −0.03em reached this small "≈ $" as −0.96px. A caller that shrinks the UNIT resets it the same way (SHEET_PRICE_UNIT,
            // WIDE_UNIT); an unshrunk unit keeps the figure's size and so its tracking.
            'ml-1.5 whitespace-nowrap text-xs font-medium tracking-normal text-muted-foreground',
            approxClassName,
            approxReserved && 'invisible',
            // ⛔ `approxIsEstimate` GUARDS THE HIDE, AND THE UNGUARDED VERSION WAS A LIVE LEGAL
            // BUG ON THE DEFAULT FEED. `dual="sm"` is passed by the compact row — the default
            // browse view — so on a phone this span was `display: none` unconditionally. For a
            // viewer whose display currency is USD that span holds the ĐỒNG price, so the
            // marketplace showed a USD-only price to every USD-viewing mobile user: exactly the
            // NĐ 340/2025 exposure this component is otherwise careful about. Found by a reviewer
            // after the identical hole was fixed in a sibling code path and this one was not,
            // which is the lesson — the rule is about the FIGURE, so it belongs on every branch
            // that can suppress the figure.
            dual === 'sm' && approxIsEstimate && 'hidden sm:inline',
          )}
        >
          {/* ⚠️ THE GLYPH IS HIDDEN SEPARATELY IN THE NON-ESTIMATE BRANCH, AND ONLY THERE.
              With the span exposed (USD display, so this is the real đồng price), a screen
              reader was reading "ALMOST EQUAL TO one million three hundred twenty thousand
              đồng" over the figure two lines of comment above call legally authoritative —
              announcing the exact price as an approximation. `≈` is a visual shorthand for
              "converted", not a claim about this number.
              ⚠️ This is NOT the "aria-hide only the operator" fix the block above forbids. That
              warning is about the ESTIMATE branch, where both figures are announced and dropping
              the operator runs two prices together. Here the span itself is already hidden in
              that branch, so this only ever applies when the second figure is exact. */}
          <span aria-hidden={!approxIsEstimate}>{'≈'}</span> {approx}
        </span>
      )}
    </span>
  )
}

/**
 * The "≈ $950–1,064" after a job's stated đồng pay (job-card-row.tsx), by <Price>'s own rate rule: both ends of a range, always marked
 * "≈", never without a sane rate, and never on a pay stated in dollars. aria-hidden, as <Price>'s estimate is.
 */
export function ApproxPay({ lo, hi, className }: { lo: number; hi?: number; className?: string }) {
  const { lang } = useLanguage()
  const { currency: displayCur, rates } = useCurrency()
  const est = approxCurrency(displayCur, rates)
  if (!est || lo * est.rate < 0.5) return null
  const money = (v: number) => formatMoney(v, est.code, rates, moneyLocale(lang))
  const from = money(lo), to = hi && hi > lo ? money(hi) : null
  return <span aria-hidden data-approx-pay="" className={cn('whitespace-nowrap', className)}>≈ {to && to !== from ? `${from}–${to.replace(/^\$/, '')}` : from}</span>
}

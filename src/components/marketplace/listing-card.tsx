'use client'

import { useEffect, useId, useLayoutEffect, useState, useRef, memo, type RefObject } from 'react'
import dynamic from 'next/dynamic'
import { useRouter } from 'next/navigation'
import { Heart, MapPin, MessageCircle, Tag, Play, ArrowRight } from '@/components/ui/icons'
import { OwnerEditButton } from '@/components/marketplace/owner-edit-button'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Tooltip } from '@/components/ui/tooltip'
import { IslandGuard } from '@/components/ui/island-guard'
import { PartnerBadge } from './partner-badge'
import { ImageMark } from './image-mark'
import { CardBadges } from './card-badges'
import { IdentityVerifiedMark } from './identity-verified-mark'
import { CardCollage } from './card-collage'
import { HomeFactsLine } from './home-facts-line'
import Image, { getImageProps } from 'next/image'
import { preload } from 'react-dom'
import { HELD_PHOTO_ATTR } from '@/lib/image-hold'
import type { SerializedListingCard } from '@/lib/types'
import { Price } from './price'
import { isBookingCategory } from '@/lib/affiliate-kind'
import { Badge as UiBadge } from '@/components/ui/badge'
import { isHomeRental } from '@/lib/rental-sheet'
import { formatMoneyFull, moneyLocale, dropPercent, cardCompactAbove } from '@/lib/vnd'
import { LISTING_CARD_SIZES } from './listing-grid'
import { CategoryIcon } from './category-icons'
import { CategoryTileGlyph } from './category-art'
import { cardSlots, isSwipe } from '@/lib/card-slots'
import { rubberBand } from '@/hooks/use-swipe-dismiss'
import { isMockImageUrl } from '@/lib/listing-image'
import { cn } from '@/lib/utils'
import { useLanguage } from '@/context/language-context'
import { usePlaceText } from './place-name'
import { cardArea, cardAreaEn, isHcmc } from '@/lib/city-short'
import { cardTitle, cardJobType, likeNewTitle } from '@/lib/card-title'
import { conditionChoice } from '@/lib/listing-condition'
import { CARD_APPROX, CARD_BODY, GOODS_CELL_FLOOR, CARD_META, CARD_PRICE, CARD_WAS, CARD_WAS_APPROX, GOODS_BODY, GOODS_CARD_META, GOODS_CARD_TITLE, GOODS_CARD_TITLE_DESK, GOODS_PRICE_ROW, GOODS_SALE_PRICE, LANE_BODY, LANE_META, TEACHER_BODY, TEACHER_NO_RATE, TEACHER_PROOF, TEACHER_RATE, TEACHER_RATE_UNIT, TEACHER_TITLE_LINE, TITLE_LINE, WIDE_BODY, DESK_FACTS, DESK_TITLE_OFF, WIDE_FACTS, WIDE_META, WIDE_PRICE, WIDE_PRICE_ROW, WIDE_TITLE, WIDE_TITLE_OFF, WIDE_UNIT } from '@/lib/card-text'
import { isGoodsCategory } from '@/lib/goods-surface'
import { priceUnitSuffix } from '@/lib/price-unit'
import { ICON_SIZE } from '@/lib/icon-tokens'
import { localizedHref } from '@/lib/lang-pinned'
// PostedAgo (not a bare timeAgo() call): the card's relative time is the SAME string the PDP prints, and it is safe on a cached page (relative-time.tsx).
import { useLocalized, PostedAgo } from './listing-content'
import { mayHaveSavedRow } from '@/lib/i18n/mt-saved'
import { useFavoriteMarks } from '@/context/favorites-context'
import { useAuth } from '@/context/auth-context'
// Perf Phase 1: both are OPTIONAL card features — the video enhancement mounts only
// on in-viewport video cards, the discount slider only inside the owner's popover —
// so neither belongs in the default card path every page pays for.
// ⚠️ The clip is decoration, so its chunk failing must cost the clip and nothing else (R22): the loader asks once more
// after 1.5 s (`withOneRetry`), and the card wraps it in an `IslandGuard`, which draws nothing if it still failed.
// Slider is the owner's discount control, not decoration: it gets neither.
const CardVideo = dynamic(() => withOneRetry(() => import('./card-video')).then((m) => m.CardVideo), { ssr: false })
const Slider = dynamic(() => import('@/components/ui/slider').then((m) => m.Slider), { ssr: false })

import { quickActionSignIn, stashQuickCompose } from '@/lib/quick-contact'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { properName } from '@/lib/teachers/proper-name'
import { teacherProofLine, teacherSubjectNames } from '@/lib/teachers/card-proof'
import { openerVoice, quickChatOpener } from '@/lib/teachers/first-message'
import { isModifiedClick } from '@/lib/plain-click'
import { warmListing } from '@/lib/warm-listing'
import { isFocusVisible } from '@/lib/focus-visible'
import { withOneRetry } from '@/lib/import-retry'
import { useSiteHref } from '@/components/marketplace/site-href'

/**
 * ⛔ THE BLUR PLACEHOLDER IS GONE, AND ITS OWN COMMENT IS WHY. It said "matches the card's bg" and
 * baked `#eef2f6` into a data URI — a fixed near-white tile. The card's background is `bg-tint`,
 * which is theme-aware (#f5f5f5 light / #262626 dark), so the two matched in light mode and could
 * not possibly match in dark: every card in a dark-mode grid painted a near-white rectangle until
 * its photo arrived. A constant cannot follow a class-based theme.
 * ⚠️ NOTHING REPLACES IT because nothing needs to: the media box already carries `bg-tint`, so the
 * pre-load state is now the correct grey in both themes — which is what the deleted comment was
 * trying to achieve.
 */

// Brand slug → label ("louis-vuitton" → "Louis Vuitton") for the card's brand line.
function prettyBrand(slug: string): string {
  return slug.split('-').map((w) => (w ? w[0].toUpperCase() + w.slice(1) : w)).join(' ')
}

/** Grace period before a hover-expanded card releases its extra slides (see `expanded`).
 *
 *  ⚠️ THIS DEFERS THE UNMOUNT; IT DOES NOT DEFER THE MOUNT. An earlier version of this comment
 *  claimed a graze "does not pay a mount/decode cycle" — untrue, and opus was right to call it:
 *  `onMouseEnter` expands synchronously with no dwell threshold, so brushing a card still mounts
 *  its extra slides and then holds them 400ms longer. What the window actually buys is the
 *  RE-entry case (clipping a corner, crossing one card to reach the next) not remounting.
 *
 *  Left as-is deliberately, because the direction of travel is what matters: before this change
 *  the same mouseenter mounted ALL of a listing's photos — a 12-photo card mounted twelve — and
 *  nothing ever released them, because `setExpanded(false)` did not exist. A graze now costs
 *  three lazy images and gets them back. A dwell timer would cut the graze cost to zero, but it
 *  would also mean a fast sweep arrives at slot 2 before slot 2 exists, and a blank slot under
 *  the pointer is a worse bug than a speculative fetch. */
const COLLAPSE_MS = 400

/** Upper bound on how long a tapped card holds its "opening" state if the next screen never paints
 *  (a failed navigation, a push that was superseded). The slowest tap → first PDP frame measured on
 *  the live feed was 2.3s at 4x CPU, so 4s outlasts every real navigation and still lets a stuck
 *  card recover on its own. */
const PENDING_MAX_MS = 4000

type Props = {
  listing: SerializedListingCard
  onOpen: (listing: SerializedListingCard) => void
  priority?: boolean
  // The single LCP card (first card of the first landing row): use next/image's
  // real `priority` so Next emits a <link rel=preload> for its image.
  /**
   * …OR A MEDIA QUERY: this card is the LCP only where the query matches (owner-approved 2026-11-14, cook r04 home-b — the
   * home page's first lane card on a phone, its first grid card from `sm`). Its first photo is then preloaded with that
   * `media` at high priority (React's preload(), built by next/image's getImageProps from the very props the <img> gets, so
   * the preload IS the img's request), and the <img> is eager with no `priority` and no `fetchpriority` of its own: where
   * the query does not match, nothing claims the page's one high-priority image slot.
   */
  lcp?: boolean | string
  /**
   * A home LANE's card (owner-approved 2026-11-14, cook r04 home-b; shelf.tsx LANE_*): below `sm` the text is flush with the
   * photo — the lane already puts the photo on the 12px text edge, so the feed's 8px inset would push the text off it — and
   * the info line's place no longer stretches, so the partner shield sits right after the place it qualifies. Inert from `sm`.
   * ⛔ Since build 7 (owner-approved 2026-11-15, cook r07 home: "calmer lane cards"), below `sm`: one text rhythm — 8px under
   * the photo, 4 between the price, the title and the info line (card-text.ts LANE_BODY / LANE_META, the same 76px body) —
   * and one overlay at most on the photo: the top-left badge and the heart stay, the video and "N saved" plates go
   * (CardStatusChips). A teacher card in a lane keeps its own block.
   */
  lane?: boolean
  /** From lg, a home's stored facts in the title line's place (card-text.ts DESK_FACTS): the home page's rentals row. */
  deskFacts?: boolean
  /** A main grid's card past the first screen: its photo waits for the page's scripts on a phone (src/lib/image-hold.ts). */
  holdPhoto?: boolean
  /**
   * ⛔ THE WIDE PHONE CARD (owner-approved 2026-11-14, cook r06 rentals-a): a card in a ONE-COLUMN phone grid
   * (listing-grid.ts LISTING_GRID_WIDE — /c/rentals and the rentals feed). Below `sm` only; every class it adds is `max-sm:`
   * or sits on an element that is `sm:hidden`, so from `sm` the card is byte-for-byte the grid card in every way that renders.
   * Below `sm`, under the 366px square photo (the ratio untouched — never smaller than the two-up card):
   *   · the text block is flush with the photo (the photo already sits on the 12px gutter), 12px under it;
   *   · ⛔ ONE FIXED TEXT ORDER ON EVERY CARD, AND THE ACTIONS ON THE PHOTO (owner-approved 2026-11-15 (build 8), cook r08 rentals —
   *     it reverses the r06/r07 "PRICE LINE is a 36px row … ONE SLOT (`data-trust-slot`) at its end … empty, it still holds the
   *     36px row"): the block is three lines, price · title · place and age, the price row 28px (card-text.ts WIDE_PRICE_ROW)
   *     on every card. The PHOTO'S TOP is one band (`data-photo-top`, below): STATUS top-left — the Urgent / price-drop
   *     badge, and a non-sponsored partner's "Official partner" plate (partner-badge.tsx `onPhoto`, since build 7) — and the
   *     save heart top-right (the availability-check plate beside it went with the feature, owner 2026-11-25). ⛔ EACH
   *     MEANING STILL HAS ONE PLACE (build 7): the info line's partner mark steps down below `sm`, so each width has one;
   *   · ⛔ the FIGURE 22/28 bold ink (owner-approved 2026-11-15 (build 7), cook r07 rentals — card-text.ts WIDE_PRICE; it
   *     reverses "ONE size at every width" here), its "/mo" / "/ tháng" 16 regular ink-3 (WIDE_UNIT), the ≈$ 14/20 muted;
   *   · the title in the body role, 16/24 in ink; the info line 14/20 muted, with the freshness the desktop card already
   *     shows ("place · 1d ago" — a 366px card has the room the two-up card did not);
   *   · on the photo: the heart's plate 36px (a 24px glyph on `plate-lg`'s 6px), the badge and status chips inset to 12px,
   *     and the slot pips shown.
   * One-line body: 12 + 28 + 2 + 24 + 2 + 20 = 88px (listing-card-skeleton.tsx `wide` reserves it; 96 in build 7). The card's
   * own press (scale .97) is the press; no second signal.
   */
  wide?: boolean
  /**
   * ⛔ THE GOODS PHONE CARD (owner-approved 2026-11-14, cook r06 goods: "after this cook round build all best options and
   * deploy"; src/lib/goods-surface.ts). A goods surface passes it — a search over every category, a goods category's grid
   * and its pages — and it applies only to a card whose OWN category sells things (`isGoodsCategory`), never a teacher, a
   * `wide` or a `lane` card: in a mixed search a rental or a job keeps the shell card beside it, its body floored at the goods
   * body's 104px (GOODS_CELL_FLOOR, card-text.ts), so a row stays level and never shrinks under its placeholder. Below `sm` only — every class it adds is `max-sm:` — so from `sm` the card is the shell card:
   *   · ⛔ ONE FIXED ORDER THAT ENDS ON THE PRICE (owner-approved 2026-11-15 (build 8), cook r08 goods — StockX's card; it
   *     reverses r06's "PRICE-LED TEXT (card-text.ts GOODS_*): a sale price at the heading cut, 22/28 ink, in a 28px row 8px
   *     under the photo" and, on this card, the 09-13 "PRICE → ONE-LINE TITLE → the info line"): the title (15/20, in ink, up to two lines),
   *     the info line, then the price LAST at the card's foot — a sale price still at the heading cut, 22/28 ink, a per-unit,
   *     salary or word price 17/22 in the same row. REAL DOM ORDER on a phone, as on a teacher card: the price row renders
   *     twice, the shell's place `max-sm:hidden` and the phone's after the info line `sm:hidden`, so each width has ONE in the
   *     box tree and the accessibility tree (the wide card's check is built the same way). 10 + 40 + 2 + 18 + 6 + 28 = 104px (two title lines since 25 Dec 2026).
   *   · ⛔ THE INFO LINE CARRIES THE POSTED TIME (owner-approved 2026-11-15 (build 7), cook r07 goods): "Used · HCM · 2h ago" —
   *     the time the card already holds for `sm`, shown below it too; the brand/model tail stays off the phone (the note at
   *     the info line). Same one line.
   *   · ⛔ THE "Ad" DISCLOSURE IS A WHITE PLATE ON THE PHOTO'S LOWER-LEFT EDGE (owner-approved 2026-11-15 (build 8), cook r08
   *     goods — it reverses, on this card below sm, "THE INFO LINE IS UNCHANGED, ON PURPOSE" for the Ad chip): the shell's
   *     `.photo-badge`, first in the photo's bottom-left status row (CardStatusChips `ad`), still on EVERY sponsored card; the
   *     info line's chip steps down below sm (`max-sm:hidden`), so each width has one, and the line keeps its width for the
   *     time.
   *   · ONE TILE: the photo multiplies onto the grey field tile (`bg-tint` on its slide), so a packshot's white becomes the
   *     tile and the grid reads as one system (a full photo is unchanged); never in dark mode, where it would black the
   *     photo. ⛔ The 5% `media-hairline` ring is off (it reverses the owner's 2026-10-18 ring there): the grey tile is the
   *     edge.
   *   · ⛔ NO FADE-IN ON SCROLL (the redesign's slop ban) — and since 2026-11-29 on no card at all (globals.css).
   * A primitive, so `memo` stays effective.
   * ⛔ 'tile' — THE GOODS LISTING PAGE'S SHELVES (owner-approved 2026-11-15 (build 7), cook r07 "item": "calmer shelves"; Shelf
   * `phoneGrid` passes it, src/lib/goods-sheet.ts). Below `sm`, on any card but a teacher, wide or lane card: ONLY the goods
   * card's ONE TILE above (the photo multiplied onto the field grey, light mode only; no 5% ring — it reverses there the
   * shell's r04 "5% inner ring") and the "Ad" disclosure as a plain label, 700 13 muted, at the meta line's end, still on
   * every sponsored card (it reverses there the neutral chip). The price, the title, the body and the photo's square and
   * size are the shell card's, unchanged.
   */
  look?: 'goods' | 'tile'
  /**
   * ⛔ A CARD INSIDE ITS OWN SHOP'S GRID (owner, 2026-11-16 — hub Q21b, UI climb r12 cook store-r12c S5): the storefront's
   * explorer passes it. No partner shield on the card — not the info line's, not the wide card's photo plate — because the
   * shop's header says "Official partner" once for every card under it. The name stays announced (the sr-only line), so a
   * screen reader still hears whose card it is. Every other surface keeps the 11-10 rule (the note at the info line's end).
   */
  ownShop?: boolean
  /** False for a card in HTML that lives for weeks (a listing page's shelf): its "x ago" waits for the clock, not a baked claim. ("Just in" is gone since 2026-11-14: card-badges.tsx.) */
  clockInHtml?: boolean
  // Accurate per-context sizing so the browser downloads card-sized images, not
  // full-width. Default = the result grid's own geometry (LISTING_CARD_SIZES, derived in
  // listing-grid.ts — a rail card is one grid column, so rails share it); map mode passes its own.
  sizes?: string
  // When set, a "locate on map" pin shows at the image bottom-right (mirrors the
  // heart) → jump to the map focused on this listing. Receives the listing so the
  // parent can pass ONE stable callback (keeps React.memo effective); `() => void`
  // callers stay compatible (they just ignore the arg).
  onLocate?: (listing: SerializedListingCard) => void
}


/**
 * The card's one-line title (the h3 below) and a teacher card's name line are TITLE_LINE / TEACHER_TITLE_LINE in
 * src/lib/card-text.ts since 2026-11-14 (owner-approved, cook r05: title 15/20 regular in ink-3, one line), shared with the
 * SEO tile and the skeleton. ONE string for both shapes of the line — the bare h3, and the marked teacher card's row,
 * which adds only `min-w-0` — so the two can never drift apart.
 * ⛔ A TEACHER CARD LEADS WITH THE NAME (owner, 2026-11-12: "go all" — after a blind A/B, +0.15 GPT / +0.39 Opus), bold
 * and in ink: TEACHER_TITLE_LINE, ABOVE the rate. Every other card keeps the 09-13 order (price → this line → the info
 * line).
 * Line boxes since 2026-11-15 (owner-approved, build 7 — cook r07 teachers): a teacher's name 17/24 on a phone (the h3 role;
 * 24.75 from sm) over its rate 16/22 (16/20 from sm), then ONE fixed 14/20 slot — the proof line, or its empty reserve in the
 * same place — and the info line with no top padding: 10 + 24 + 2 + 22 + 2 + 20 + 2 + 18 = 100px on a phone, every teacher
 * card. The skeleton reserves those bars only where it is told the cells are teachers (listing-card-skeleton.tsx `teacher`).
 */

/** The travel (px) after which a card's touch is judged sideways (the strip follows) or not (the page scrolls). */
const CARD_DRAG_LOCK_PX = 8
/** Sideways travel (px) at which a gesture that still leads horizontally locks sideways, however diagonal it is. */
const CARD_DRAG_DIAGONAL_PX = 24
/** Travel (px) past which a drag is not a tap. Browsers still deliver a click for a touch that slid less (~10–15px). */
const CARD_TAP_SLOP_PX = 16
/** The price row's own layout (the body's PRIMARY line — `priceRow` in the card). */
const PRICE_ROW = 'flex flex-wrap items-baseline gap-x-1.5'
/** "Ad" as a plain label below sm on a listing page shelf's card (`look="tile"`): no chip, 700 13 muted (Badge's own cn() merge). */
const AD_LABEL_PLAIN = 'max-sm:rounded-none max-sm:bg-transparent max-sm:px-0 max-sm:py-0 max-sm:text-t-meta max-sm:font-bold max-sm:text-muted-foreground'

function ListingCardImpl({
  listing,
  onOpen,
  priority = false,
  lcp = false,
  lane = false,
  deskFacts = false,
  holdPhoto = false,
  wide = false,
  look,
  ownShop = false,
  clockInHtml = true,
  sizes = LISTING_CARD_SIZES,
  onLocate,
}: Props) {
  const { lang, t, tr } = useLanguage()
  // On a shop's host the listing lives on eno.vn: the card links there, not to the 301 (site-href.tsx).
  const siteHref = useSiteHref()
  const images = listing.images
  /**
   * ⛔ THE MEDIA-SCOPED LCP PRELOAD (`lcp` as a media query — the prop's note). During render, like next/image's own
   * `priority` preload (React dedupes it by href and writes it into <head> from the server render). The srcset, sizes and
   * quality are the slide-0 <img>'s below, exactly — a preload that differs from the img fetches the photo twice.
   */
  const lcpMedia = typeof lcp === 'string' ? lcp : null
  if (lcpMedia && images.length > 0) {
    const { props: first } = getImageProps({ src: images[0], alt: '', fill: true, sizes, quality: 60, unoptimized: isMockImageUrl(images[0]) })
    preload(first.src, { as: 'image', imageSrcSet: first.srcSet, imageSizes: first.sizes, fetchPriority: 'high', media: lcpMedia })
  }
  /**
   * ⛔ A TEACHER'S NAME IS NEVER MACHINE-TRANSLATED, IN ANY LANGUAGE (2026-10-16) — "a name translated is a different
   * name" (seller-info.tsx), and the "Identity verified" tick sits beside it: a translated name under the tick would show
   * the tick beside a name nobody checked. A teacher row's title IS the TeacherProfile's name (projection.ts), so it is
   * printed as stored: the hook still runs (hooks are unconditional) with '', its no-op — no embedded translation is read
   * (a stored titleVi on a teacher row can only be a bulk translation) and no request is made. The home shelf pinned
   * its own cards this way first (src/lib/core/teacher-shelf.ts); this covers /c/teachers, Show-more, the explorer and
   * the storefronts too.
   */
  const isTeacher = listing.listingType === TEACHER_LISTING_TYPE
  // The card link's text carries the price after the title (see the card link below): two listings a seller titled alike are two anchors.
  const linkPrice = !isTeacher && listing.price > 0 ? formatMoneyFull(listing.price, listing.currency, moneyLocale(lang)) : null
  // The goods phone card (`look`, the prop's note): only a goods card on a goods surface, never a teacher, wide or lane card.
  const goods = look === 'goods' && !isTeacher && !wide && !lane && listing.listingType !== 'job' && isGoodsCategory(listing.category?.slug)
  // The field tile (the goods card's, or a listing page shelf's `look="tile"`): the photo on the grey, no ring, below sm.
  const tileLook = look === 'tile' && !isTeacher && !wide && !lane
  const tile = goods || tileLook
  // …and its price at the heading cut only when it is a SALE figure: no per-unit suffix (vnd.ts cardCompactAbove's own test) and
  // a figure at all — "Free", "Negotiable" and a rent keep the shell's 17px in the same 28px row.
  const goodsSalePrice = goods && listing.price > 0 && !priceUnitSuffix(listing.priceUnit)
  // How slide `i`'s photo loads when it is not the LCP preload (the photo's own comment says why slides 2..n are eager and why a later
  // card's first photo is held). Shared with its blurred fill (photo-fill.tsx), so the two load, and are held, together.
  const slideLoad = (i: number): { loading: 'eager' | 'lazy' } & Record<`data-${string}`, string> =>
    ({ loading: i === 0 ? (priority || lcpMedia ? 'eager' : 'lazy') : 'eager', ...(i === 0 && !priority && !lcpMedia && holdPhoto ? { [HELD_PHOTO_ATTR]: '' } : {}) })
  const localizedTitle = useLocalized(isTeacher ? '' : listing.title, isTeacher ? null : listing.titleVi, isTeacher ? null : listing.titleI18n, 'title', mayHaveSavedRow(listing.postedAt, listing.sellerId))
  const displayTitle = isTeacher ? properName(listing.title) : localizedTitle
  /**
   * ⚠️ THE VISIBLE ONE-LINE TITLE — and therefore also the card link's accessible name (WCAG 2.5.3 Label in
   * Name: a voice-control user says what they SEE, so the name must contain the visible text; commit-gate review
   * 2026-10-04). `displayTitle` stays the full title everywhere else: the h3's `title`, the photo alt and the
   * sign-in context. An importer's
   * "Cho thuê Căn hộ / Chung cư …" spent the whole line on boilerplate (48 of 48 VI rental cards); a
   * sale listing's "[Like New] …" / "[HCM] …" tag only repeats the info line's condition or city. The
   * rules — importer templates by seller id only; a goods tag only from an allowlist, and only when the
   * info line already says it — live in src/lib/card-title.ts.
   */
  /**
   * A price-0 LINKED job's price slot: its EMPLOYER, in the muted no-figure ink, when the payload carries one
   * (serialize.ts cardJobFacts); `null` otherwise, which <Price> prints as "Salary: see posting".
   * ⚠️ THE 2026-11-07 RULE WAS "PAY AND NOTHING ELSE" (judges: one bold line alternating between a salary, a type and city,
   * and a label could not be compared). The all21 phone hunt (#4) found what that left: 7 of 8 job cards in view said
   * "Salary: see posting", and the employer — the first thing a teacher looks for — was only inside the cover at ~6px.
   * The owner said "resolve with recommended" (2026-11-09): the employer is the SAME kind of fact on every no-pay card, a
   * real salary still stands out in price orange, and the type stays on the info line (`jobTypeText`, below).
   * The title then drops the importer's " — <employer>" tail (card-title.ts `employer`), so the role gets the line.
   */
  // ⛔ A LINKED job only (`isPartnerBooking`): an employer's own job keeps "Lương: thỏa thuận" in body ink — <Price>
  // ignores jobMeta there too (price.tsx `jobMeta`).
  const jobMeta = listing.listingType === 'job' && listing.price === 0 && listing.isPartnerBooking !== false ? (listing.jobEmployer || null) : undefined
  const fullTitle = cardTitle({
    title: displayTitle,
    lang,
    sellerId: listing.sellerId,
    categorySlug: listing.category?.slug,
    listingType: listing.listingType,
    // What the info line below prints — a bracket tag is only dropped when it repeats one of these.
    condition: listing.condition,
    location: listing.location,
    // What the price slot prints for a no-pay linked job (`jobMeta`, declared above) — its " — <employer>" tail goes.
    employer: jobMeta,
    storedTitle: listing.title,
  })
  // The info line already says "Used": "… Pre-Owned Likenew" reads "…, like new" there, the seller's claim kept.
  const lineTitle = listing.condition === 'used' ? likeNewTitle(fullTitle) : fullTitle
  // A SHORTENED line names the link (WCAG 2.5.3, above); the FULL title rides along as its description, so a
  // screen-reader user still hears the seller's whole title (commit-gate review 2026-10-04).
  const fullTitleId = useId()
  const titleShortened = lineTitle !== displayTitle
  /**
   * "IDENTITY VERIFIED" (owner, 2026-10-15; AUTOMATIC since 2026-10-16) — the SERVER's boolean only (serialize.ts
   * serializeListingCard: a teacher card whose teacher's identity check is live, the name within the ID's and the mark
   * not hidden by them, from the display cache identity-mark-card.ts keeps true), never a client clock or a guess; a
   * card that is not a teacher's never draws it, whatever its payload says. It is a SIBLING of the h3 — the h3 still reads
   * exactly the link's accessible name (WCAG 2.5.3, above) — and the link carries it as a description.
   * ⛔ AN UNMARKED CARD RENDERS BYTE-FOR-BYTE AS BEFORE: no wrapper, no description, the same h3 (`titleLine` —
   * TITLE_LINE, or TEACHER_TITLE_LINE on a teacher card since 2026-11-12).
   */
  const identityMarked = isTeacher && listing.identityMark === true
  const identityMarkId = useId()
  /**
   * THE PROOF LINE (owner, 2026-11-12, "build 2"): a teacher card's 1–2 strongest SELF-STATED facts ("CELTA · 5–10 yrs"),
   * from the server's slugs (serialize.ts `teacherProof`) through src/lib/teachers/card-proof.ts; null when there is
   * nothing to say, or on a payload that predates the key. Never computed for another card, whatever its payload says.
   */
  const proofLine = isTeacher ? teacherProofLine(listing.teacherProof, tr) : null
  // What they teach, after it (hub question 79). Each piece is a flex item on a one-line box that wraps: a subject that does not fit
  // whole goes to the hidden second line, so a phone shows one or none and a computer two, with nothing measured.
  const subjects = isTeacher ? teacherSubjectNames(listing.teacherSubjects, tr) : []
  const teacherLine = [...(proofLine ? [proofLine] : []), ...subjects.map((s, i) => `${i ? ', ' : proofLine ? ' · ' : ''}${s}`)]
  /**
   * ⚠️ ABBREVIATED ON THE CARD ONLY, AND ONLY FOR THE ONE CITY THAT NEEDS IT. Measured on the feed:
   * below `sm` this row renders just "New · Hồ Chí Minh", which needs 96px and had 67px at 320px
   * and 87px at 360px — so the city lost its tail ("New · Hồ C…"). 9,726 of 9,773 live listings
   * carry exactly this location, so one substitution fixes essentially every card.
   * ⚠️ `tr()`, not a literal, so the two forms stay with the rest of the copy — and they are the
   * app's OWN existing pair: the search placeholder already says "HCM" in English and "TP.HCM" in
   * Vietnamese. A third spelling here would be a new vocabulary for the same city.
   * ⛔ DISPLAY ONLY. `listing.location` is untouched — abbreviating the stored value would split
   * the location facet and break saved searches. See src/lib/city-short.ts.
   * ⚠️ THE HCMC VALUE IS REPLACED BELOW, SO IT IS NEVER SENT TO MACHINE TRANSLATION — the hook still
   * runs (hooks are unconditional) with '', its no-op. Translating it and throwing the answer away
   * was 54 requested texts per Vietnamese home view (2026-09-29).
   */
  // ⛔ A place name never goes through machine translation (place-name.tsx usePlaceText): a French card read "Huyện Nhà Bè"
  // as "La maison de la bête". Anything not wholly administrative is translated as before.
  const translatedLocation = usePlaceText(isHcmc(listing.location) ? '' : listing.location)
  // English reads the stored value through cardAreaEn, as always — it never went through machine translation.
  const displayLocation = isHcmc(listing.location) ? tr('HCM', 'TP.HCM') : lang === 'en' ? cardAreaEn(cardArea(listing.location)) : cardArea(translatedLocation)
  // The info line's condition: one of the three words (listing-condition.ts), else the seller's own words verbatim.
  const conditionWord = conditionChoice(listing.condition)
  const conditionLabel = conditionWord ? tr(conditionWord.label, conditionWord.labelVi) : listing.condition || null
  // Desktop quick-offer (hover bar): slide a discount, hand off to the PDP composer
  // in offer mode via ?offer=N#contact. null = collapsed.
  const [quickOffer, setQuickOffer] = useState<number | null>(null)
  const router = useRouter()
  const authNow = useRef<AuthValue | null>(null)
  const [quickBar, setQuickBar] = useState(false)

  // Quick actions land IN the conversation: stash the structured compose payload
  // and let /messages/pending create the thread + post it (same flow as the PDP
  // composer). Guests get the sign-in dialog with listing context — and (UX3 J5) the action is
  // remembered and finished on the listing's page after sign-in (quickActionSignIn), never sent by itself.
  const quickGo = (opts: { body?: string; offerAmount?: number | null }) => {
    const auth = authNow.current
    // Not read yet (it arrives with the bar, in an effect): the listing's own composer rather than a tap that does nothing.
    if (!auth) { router.push(`/listings/${listing.id}#contact`); return }
    if (!auth.user) { if (!auth.loading) auth.openSignIn({ listingTitle: displayTitle, listingImage: images[0] ?? null, ...quickActionSignIn(listing, opts) }); return }
    if (stashQuickCompose(listing, opts)) router.push('/messages/pending')
    else router.push(`/listings/${listing.id}#contact`)
  }
  // "Locate on map" is a default on every card (see card/feed standards). When a
  // parent that owns the map is on-screen (the explorer, its home rails) it passes
  // onLocate for an in-page focus; everywhere else (PDP related/recently-viewed,
  // AI results) we deep-link to the home map focused on this listing via ?focus=.
  // ⚠️ THROUGH localizedHref, so a Vietnamese reader lands on the `/vi` twin of the map rather than the
  // English-pinned plain `/` (A1's leak class) — `/vi?focus=…` today (`/` is piloted); the identity on
  // eno.forum, which never pilots.
  const locate = onLocate ?? ((l: SerializedListingCard) => router.push(localizedHref(`/?focus=${l.id}`, lang)))
  /**
   * ⚠️ "SHOW ON MAP" ONLY WHERE A PLACE IS THE POINT, AND ONLY WITH A PIN TO SHOW (quality-13). On a
   * phone case or a sofa the map answers nothing the city in the info line has not, and a listing with
   * no coordinates has no pin — the button used to open a map focused on nothing. Rentals (homes and
   * vehicle hire), services and jobs are where the buyer goes to the place.
   */
  const canLocate = listing.lat != null && listing.lng != null && ['rentals', 'services', 'jobs'].includes(listing.category?.slug ?? '')
  /**
   * The job type for the info line, after the place ("Part-time" / "Bán thời gian"), on any job whose card payload carries
   * the `jobType` projection (serializeListingCard) — every type but Full-time, the default (batch 87, cardJobType); null
   * otherwise, and the line reads as before. A Full-time job and one of unknown type now read the same, by choice.
   */
  const jobTypeText = listing.listingType === 'job' ? cardJobType(listing.jobType, tr) : null
  // Video-on-card: <CardVideo> autoplays the clip (muted, looping, cover-first fade-in) once
  // the card settles in the viewport — mobile finally sees video without hover. The hover
  // flag just makes desktop start INSTANTLY instead of waiting for the settle beat.
  const [hoverVideo, setHoverVideo] = useState(false)
  const [idx, setIdx] = useState(0)
  // Only the first image is in the DOM until the user engages the carousel
  // (hover/touch) — cuts initial DOM nodes + image bytes on the homepage grid.
  const [expanded, setExpanded] = useState(false)
  // True while the CURRENT slide was chosen by hovering rather than by swiping. Hover is
  // transient — the pointer leaves and the card must go back to its cover — but a touch swipe is
  // a deliberate, sticky choice. Without this flag a hybrid device (a touchscreen laptop) would
  // snap back to photo 1 the moment the mouse happened to leave, undoing a swipe the finger made.
  const hoverNav = useRef(false)
  // Deferred release of the hover-mounted slides. ⚠️ This is NOT a debounce on the visual —
  // `idx` resets instantly on mouse-out. It only delays UNMOUNTING, so a pointer that grazes a
  // card on its way somewhere else does not pay a mount/decode cycle. (Codex raised the
  // unbounded case at plan time: without it, one sweep across a 48-card grid leaves every card
  // holding its extra slides for the life of the page.)
  const collapseTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(() => () => { if (collapseTimer.current) clearTimeout(collapseTimer.current) }, [])
  // A live mirror of `idx` for the collapse timer to read when it FIRES, 400ms after the handler
  // that scheduled it closed over its own value. Codex argued a hybrid-device ordering — touchend
  // changes idx, a mouse-leave whose closure still sees idx === 0 schedules the release, and the
  // slides are unmounted while the strip is translated to -200%, i.e. a blank card. React flushes
  // discrete updates (touchend is one) before dispatching the next event, so I could not make it
  // happen; this makes the argument moot rather than winning it. The release decision belongs at
  // fire time regardless — nothing about "should this collapse?" is knowable 400ms in advance.
  const idxRef = useRef(0)
  idxRef.current = idx
  // Image-failure recovery. All FIRST slides on a feed fetch simultaneously on page
  // load (later slides lazy-load), and the mock host (picsum) rate-limits under that
  // burst — a single onError used to placeholder the slide for the whole session even
  // though a retry succeeds. Now: first failure → placeholder + ONE delayed retry
  // (key bump remounts the <Image> → fresh fetch); a second failure → placeholder for
  // good (genuinely dead URL). Timers cleared on unmount.
  const [slideDown, setSlideDown] = useState<Record<number, boolean>>({})
  const [slideTry, setSlideTry] = useState<Record<number, number>>({})
  const imgAttempts = useRef<Record<number, number>>({})
  const retryTimers = useRef<ReturnType<typeof setTimeout>[]>([])
  useEffect(() => () => { retryTimers.current.forEach(clearTimeout) }, [])
  const onImgError = (i: number) => {
    const n = (imgAttempts.current[i] ?? 0) + 1
    imgAttempts.current[i] = n
    setSlideDown((prev) => ({ ...prev, [i]: true }))
    if (n < 2) {
      // Jittered backoff so a whole grid of blipped cards doesn't re-stampede the host.
      retryTimers.current.push(setTimeout(() => {
        setSlideDown((prev) => ({ ...prev, [i]: false }))
        setSlideTry((prev) => ({ ...prev, [i]: n }))
      }, 1200 + Math.random() * 1500))
    }
  }
  const touchStartX = useRef<number | null>(null)
  /**
   * Start Y and time, so a decisive FLICK counts as a swipe. Distance alone meant a quick, short
   * gesture — the one people actually make on a photo — did nothing at all, while a slow 41px drag
   * paged. listing-gallery.tsx reached the same conclusion for the lightbox; this is the higher
   * traffic surface and it never got the fix.
   */
  const touchStartY = useRef<number | null>(null)
  const touchStartT = useRef<number>(0)
  /** The finger that began the gesture, so touchend measures against the same one. */
  const touchId = useRef<number | null>(null)
  /**
   * ⚠️ A TIMESTAMP, NOT A BOOLEAN, and that is the whole fix for two reviewer findings. A swipe
   * sets it so the release tap does not also open the listing — but that only works if a click
   * actually arrives to consume it. When the browser withholds the synthetic click (it does when
   * the gesture panned), a boolean flag survives and swallows the buyer's NEXT tap; and on a
   * hybrid device a finger-swipe followed by a real mouse click swallowed that instead. A window
   * expires on its own, so a stale suppression cannot outlive the gesture that set it.
   */
  const suppressClickAt = useRef(0)
  /**
   * ⛔ THE STRIP FOLLOWS THE FINGER (Emil audit, tier 3). A swipe used to be judged only at touchend, so 200px of drag
   * moved the photo 0px and then it jumped. Now a sideways drag (locked at CARD_DRAG_LOCK_PX) moves the strip with the
   * finger, rubber-banded past the first and last slot, and touchend hands it back to React with the transition on, so
   * it eases from the finger to wherever `isSwipe` lands. Written STRAIGHT to the strip's style, never through state: a feed
   * card re-rendering on every touchmove is the cost this surface cannot pay. React writes the same transform once the
   * index changes, and leaves it alone otherwise (its style prop did not change).
   */
  const stripRef = useRef<HTMLDivElement>(null)
  const dragAxis = useRef<'x' | 'y' | null>(null)
  /** The furthest the strip was dragged this gesture: past CARD_TAP_SLOP_PX it is not a tap, even if it came back. */
  const dragReach = useRef(0)
  const releaseStrip = (to: number) => {
    const strip = stripRef.current
    if (!strip) return
    strip.style.transition = ''
    strip.style.transform = `translateX(-${to * 100}%)`
    strip.closest('[data-card-root]')?.removeAttribute('data-swiping')
  }
  /**
   * ⚠️ SIZED TO THE SYNTHETIC CLICK, NOT TO "a while". The browser's touch-derived click follows
   * touchend within ~300ms (that is the legacy click delay's own ceiling), so 400ms covers it with
   * margin while staying well under a deliberate second tap — a reviewer rightly objected that a
   * 700ms window would eat a buyer who swipes a photo and immediately taps to open the listing.
   */
  const SWIPE_CLICK_WINDOW_MS = 400

  // Slot arithmetic — the hover-scan ceiling and the "+N" doorway. Lives in lib/card-slots.ts so
  // every count from 0 to 60 is covered by a test rather than by reading this line carefully.
  const { photoCount, overflow, moreCount, segments } = cardSlots(images.length)
  // Floored at 0 so an image-less listing (segments === 0) reports a sane upper bound rather than
  // -1. goTo's own Math.max already refuses to return a negative index, so this is belt-and-braces
  // — but `last` is read on its own below, and a -1 "last slide" is the kind of value that reads
  // as correct right up until someone compares against it.
  const last = Math.max(0, segments - 1)
  const goTo = (n: number) => setIdx(Math.max(0, Math.min(last, n)))
  // A live price-drop already signals "cheap" — don't also stack the below-market chip
  // (redundant, and it crowds the price row on a narrow card).
  const hasDrop = listing.prevPrice != null && !!dropPercent(listing.prevPrice, listing.price)
  // A REAL drop's price and struck "was" price share ONE format: when the old price reached HUGE_VND and the
  // new one is still 1 tỷ+, both read in tỷ (price.tsx `compactAbove`) — so a drop across 10 tỷ does not set
  // words beside digits. A drop below 1 tỷ (in practice a typo fix) keeps each figure in its own form. Only
  // with a visible drop — a stale prevPrice must not change how a lone price reads.
  // ⚠️ AND A PER-UNIT PRICE OF A MILLION OR MORE READS IN MILLIONS, its was-price with it — "8.5M đ / month",
  // "8,5 triệu / tháng" with no "đ" after "triệu" (owner, 2026-10-18; vnd.ts RATE_COMPACT_VND) — and since 2026-11-14 so
  // does a SALE price of a million or more that is a whole thousand, "12.8M đ ≈ $499" / "12,8 triệu ≈ $499" (owner-approved
  // 2026-11-14, decision 4; an odd one keeps every digit; the PDP keeps every digit). The rule lives in vnd.ts
  // `cardCompactAbove` because the SEO tile, a server component, and the list rows print the same card price.
  const pairCompactAbove = cardCompactAbove(listing)

  /**
   * ⛔ A TAPPED CARD HOLDS ITS PRESS UNTIL THE NEXT SCREEN PAINTS. `onOpen` is a router push, and
   * the PDP's first frame lands 0.5–0.7s after the tap on a fast phone and 1.1–2.3s at 4x CPU
   * (measured on the live feed). The `active:` press released at touchend (~110ms), so for the rest
   * of that wait the feed looked exactly as it did before the tap — the frame at +250ms was
   * pixel-identical to the pre-tap one, and a buyer who sees nothing happen taps again.
   * `pending` keeps the card pressed (scale 0.97, the same depth as the press, so the handoff is
   * seamless) and dims its photo, until the route unmounts this card. Transform and opacity only.
   * ⚠️ ONLY THE TWO NAVIGATING HANDLERS CALL `open()`. The heart, the quick actions and every other
   * in-card <button> stop propagation and never reach it — they do not navigate, so they must not
   * look like they do. A modifier/middle click opens a new tab and does not set it either: this
   * page is not going anywhere.
   * ⚠️ The timer is a floor under a navigation that never arrives, not the normal exit — the
   * normal exit is this component unmounting.
   */
  const [pending, setPending] = useState(false)
  const pendingTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(() => () => { if (pendingTimer.current) clearTimeout(pendingTimer.current) }, [])
  const open = () => {
    // Already opening: a second tap is the buyer asking "did it hear me?" — the pressed card is the
    // answer. Re-calling onOpen would push the same route again (a duplicate history entry, a second
    // feed snapshot). The 4s floor below still frees the card if the first push never lands.
    if (pending) return
    setPending(true)
    if (pendingTimer.current) clearTimeout(pendingTimer.current)
    pendingTimer.current = setTimeout(() => { pendingTimer.current = null; setPending(false) }, PENDING_MAX_MS)
    onOpen(listing)
  }

  // ONE line class for both shapes of the title (TITLE_LINE, above); a teacher card's is the name-first one (2026-11-12).
  // The wide phone card (`wide`, owner-approved 2026-11-14): the body role in ink (one column since build 8).
  // The goods phone card (`look`, build 8): the shell's line in ink, the line a reader scans first (card-text.ts GOODS_CARD_TITLE).
  /**
   * ⛔ THE WIDE CARD'S FACTS LINE (owner-approved 2026-12-20, the 10/10 hub's question 43, cook r14b "rentals-c1" — card-text.ts
   * WIDE_FACTS, src/lib/home-facts.ts): where the payload carries a home's stored facts (`homeFacts`: two of bedrooms, bathrooms
   * and area at least — serialize.ts sends none otherwise), the line under the price below sm is "2 bedrooms · 2 bathrooms ·
   * 70 m²" in the title line's box, and the title steps out of view there (WIDE_TITLE_OFF, screen-reader only). ⛔ THE SELLER'S
   * TITLE STAYS WHAT NAMES THE CARD: the level-3 heading, the link's name (`lineTitle`) and the photo's alt — the facts never
   * name it, and the title is never rewritten. At every width since 2026-12-23 (hub question 63; it was below sm only).
   */
  const homeFacts = wide && !isTeacher ? listing.homeFacts : undefined
  // The home page's rentals row (`deskFacts`, card-text.ts DESK_FACTS): the facts from lg, the title below it.
  const rowFacts = deskFacts && !wide && !isTeacher ? listing.homeFacts : undefined
  const titleLine = isTeacher ? TEACHER_TITLE_LINE : wide ? cn(TITLE_LINE, WIDE_TITLE, homeFacts && WIDE_TITLE_OFF) : goods || tileLook ? cn(TITLE_LINE, GOODS_CARD_TITLE, goods && GOODS_CARD_TITLE_DESK) : rowFacts ? cn(TITLE_LINE, DESK_TITLE_OFF) : TITLE_LINE
  /**
   * The wide card's check (`wide`, the prop's note): where it applies — the same gate as the photo's glyph chip — the labelled
   * plate at the photo's top-right below `sm` (build 8; the price line's slot in build 7). `photoPartner`: the partner plate on
   * the photo below `sm`, wherever the info line would show the partner shield (a non-sponsored partner, check or not); it
   * also tells that line to step its own partner mark down below `sm`, so the phone has one.
   */
  // `partnerMark`: the shield is drawn at all — not on a card inside its own shop's grid (`ownShop`, owner 2026-11-16).
  const partnerMark = listing.seller.officialPartner && !listing.isSponsored && !ownShop
  const photoPartner = wide && partnerMark
  // ⛔ THE WIDE RENTAL CARD'S COLLAGE ON A PHONE (owner 2026-11-24, hub round 17 — card-collage.tsx, src/lib/photo-collage.ts):
  // two or more photos show as a justified collage of up to four below `sm`; the swipe strip, its pips and its doorway are
  // the `sm`-and-up card's. One photo keeps the one large photo.
  const collage = wide && images.length >= 2
  // On a phone the collage IS the photo, so the hidden strip must not page under a sideways drag (and a drift must not
  // swallow the tap): the touch swipe skips it there, exactly as it skips a `lane` card (commit gate, opus).
  // `(width < 40rem)` is Tailwind v4's `max-sm` exactly (rem follows the browser's default size), so this agrees with the CSS
  // that shows the collage for every reader, a 20px default font included (commit gate, opus).
  const collageShown = () => collage && typeof window !== 'undefined' && window.matchMedia('(width < 40rem)').matches
  // The wide card's photo band (build 8): its top-left status and the partner plate in one grid — on a home (isHomeRental) or
  // where there is a plate to place; otherwise the badge alone, as on every card. Its top-right availability-check chip went
  // with the feature (owner 2026-11-25: "remove the check availability feature entirely"), but a home keeps the band, so its
  // badge keeps ending 12px clear of the heart's plate (`max-sm:right-15`) exactly as before.
  const photoTop = wide && (photoPartner || isHomeRental(listing.category?.slug, listing.subcategorySlug))
  /**
   * SECONDARY — title, ONE line (FIRST on a teacher card: the body note below). `truncate` rather than `line-clamp-1`: a
   * single-line clamp still reserves the second line's leading in some engines, and one line is the spec. The full title
   * is the h3's `title`, the card link's accessible name, and on the PDP; the line itself prints the card-title.ts
   * shortening (`lineTitle`). Built once here and rendered in ONE of the body's two slots, so the markup never forks.
   * "Identity verified" (owner, 2026-10-15): on a MARKED teacher card only, the line becomes a row — the truncating h3
   * (`min-w-0`, so the name ellipsises before the tick) and the tick after it, ~18px of the line. Same height: the 14px
   * glyph (16px since 2026-11-14) sits inside the teacher h3's 24px line box (24.75px from sm; 22 before 2026-11-14, 19 before the 2026-11-12 name-first card),
   * so the skeleton's one-line reserve holds. Every other card keeps the bare h3, byte-for-byte.
   */
  const titleBlock = (
    <>
      {identityMarked ? (
        <div className="flex min-w-0 items-center gap-1">
          <p role="heading" aria-level={3} title={displayTitle} className={cn(titleLine, 'min-w-0')}>
            {lineTitle}
          </p>
          {/* 16px on the card (owner-approved 2026-11-14, cook r04 teachers), inside the name's 24px line. */}
          <IdentityVerifiedMark id={identityMarkId} glyphClassName="size-4" />
        </div>
      ) : (
        // ⚠️ role="heading" aria-level={3}, NOT an <h3> tag (owner 2026-11-19, AEO "avg section length"): screen readers still
        // list every card title as a level-3 heading, but answer engines split a page into passages at heading TAGS, so a feed of
        // <h3> cards read as forty 15-word "sections". Same element styles (preflight resets both), same pixels.
        <p role="heading" aria-level={3} title={displayTitle} className={titleLine}>
          {lineTitle}
        </p>
      )}
      {/* The wide card's facts line, in the title line's place below sm (`homeFacts`, above): after the heading in the DOM, so a
          screen reader hears the seller's title, then the facts the eye reads. */}
      {homeFacts && <HomeFactsLine facts={homeFacts} className={WIDE_FACTS} />}
      {rowFacts && <HomeFactsLine facts={rowFacts} className={DESK_FACTS} />}
      {/* `hidden`, not sr-only: aria-describedby still reads a hidden element's text, and hidden keeps it out of the
          browse-mode reading flow (sr-only would read the title a second time after the h3). Right after the h3 block on
          every card, teacher or not. */}
      {titleShortened && <span id={fullTitleId} hidden>{displayTitle}</span>}
    </>
  )

  /**
   * PRIMARY — the price row (its notes are at its place in the body, below, and inside it). Built once here, like `titleBlock`,
   * because the goods phone card renders it TWICE (`look`, build 8): in the shell's place `max-sm:hidden`, and after the info
   * line `sm:hidden` — so a phone's DOM order is title, info line, price, and each width has ONE row in the box tree and the
   * accessibility tree. Every other card renders it once, in its place, byte-for-byte as before.
   */
  const priceRow = (rowClassName: string) => (
    <span className={rowClassName}>
      {/* ⚠️ "from" ONLY ON A PARTNER TICKET, and it is not decoration: the number we hold is the
          LOWEST adult ticket, while the price the visitor actually pays is set at the partner's
          checkout and varies by date. Without the qualifier the card states a price we do not
          control as if it were the price — the PDP already says "from" for the same reason.
          ⚠️ It is safe on the width budget documented above ONLY because partner tickets are
          short: a 5-6 digit đ price with no unit suffix. Do not extend this prefix to
          ordinary listings without re-measuring — "from 9,500,000,000 đ / month ≈ $361,000"
          is exactly the line that wraps and breaks the grid's mt-auto footer alignment. */}
      {listing.isPartnerBooking && isBookingCategory(listing.category?.slug) ? (
        // The meta role since 2026-11-14 (nothing under 13): it qualifies the 17px figure, it is not one.
        <span className="text-t-meta font-semibold text-body">{tr('from', 'từ')}</span>
      ) : null}
      {/* ⛔ `native`: the STORED đồng amount always LEADS. A card is a scan surface; for the
          price reads "2,250,000 đ ≈ $87" ("2.25M đ ≈ $87" since 2026-11-14, below) for every viewer, including one who picked USD — the
          dollar figure is always the quiet estimate after the đồng figure, never instead of it
          (the ND 340/2025-safe order).
          ⚠️ ONE LINE IS WHAT THE SKELETON RESERVES, AND IT IS MEASURED, NOT ASSUMED (preview build,
          "đ ≈ $" restored): 0 of 124 cards wrapped at 390px (home, vehicles, electronics) and 1 of
          182 at 360px ("41,990,000 đ ≈ $1,638"). The " VND" → " đ" change is what bought the room
          the old two-line reserve existed for. What can
          still wrap: a struck "was" price (0 of 36 feed cards carried one) and a long rent or
          property price with its unit — neither category had live cards to measure.
          ⚠️ RENTALS HAVE BEEN MEASURED SINCE (2026-09-29): 48 of 48 rental cards on /c/rentals
          wrap to two lines at 390px ("… đ / month" then "≈ $…"), one line from sm up. The estimate
          stays (owner, 2026-09-13 — see the row note above), so the cure was the FIGURE: since
          2026-10-18 a per-unit price of a million or more reads in millions (`pairCompactAbove`,
          vnd.ts RATE_COMPACT_VND) — "8.5M đ / month ≈ $332" is 166px against the 173px column, one
          line. ⛔ Vietnamese reads "8,5 triệu / tháng ≈ $332", NO "đ" after "triệu" — the owner's
          explicit exception (2026-10-18, "go on apply all recommended"; Chợ Tốt's form). With the
          mark only a whole single-digit rent fit at 390 ("8,5 triệu đ / tháng ≈ $332" was 187px).
          Measured in the preview: that line and "15 triệu / tháng" fit at 390; "12,5 triệu / tháng"
          wraps there and fits at 412 — the full record is in vnd.ts. The skeleton reserves one
          line; see listing-card-skeleton.tsx. */}
      {/* `jobMeta`: a price-0 LINKED job's slot holds pay only — `null`, the muted "Lương: xem chi tiết" (2026-11-07
          audit). rentals-09 printed its type and city here; the type is now on the info line below.
          `fabAvoid`: the floating support mark fades over the figure rather than covering it
          (home-03; the owner's 09-25 yield model) — on the figure, never the full-width row. */}
      {/* `compact` (break-ui, 2026-10-05): 10 billion đồng and up reads "95 tỷ đ" here — at 320px the
          API's ceiling, 1e12, painted its digits straight into the neighbouring card's price. A
          per-unit price reads in millions from a million (`pairCompactAbove`, above), and since 2026-11-14
          a whole-thousand sale price too: "12.8M đ ≈ $499", the "≈ $" kept (owner-approved 2026-11-14,
          decision 4 — it reverses vnd.ts's "PER-UNIT ONLY": a sale price kept its full figure). In
          English a screen reader hears every digit ("12,800,000 đ", price.tsx `spoken`). It only
          shortens the one line the skeleton reserves. */}
      <Price
        native
        compact
        compactAbove={pairCompactAbove}
        fabAvoid
        // Batch 81 (2026-11-13): English prints "3.79M đ/mo", so a rent's "≈ $" stays on its line at 360px (price.tsx `shortUnit`).
        shortUnit
        // Batch 87: an employer's own job with no figure reads "Negotiable" here (price.tsx `cardWords`).
        cardWords
        // The "≈ $" is the meta role, 4px after the figure (CARD_APPROX, 2026-11-14) — and in body ink from lg (2026-11-07
        // audit: it read as faint at desk distance); a phone keeps the quieter grey. A colour only, never a hiding class
        // (owner, 2026-09-13).
        approxClassName={wide ? cn(CARD_APPROX, 'max-sm:text-sm') : CARD_APPROX}
        // The wide phone card sets the unit regular beside the bold figure — "7M đ/day", "8,5 triệu / tháng" (owner-approved
        // 2026-11-14, cook r06 rentals-a: the figure is the price). Both shapes of the unit (price.tsx `unitClassName`).
        // Since build 7 (owner-approved 2026-11-15, cook r07 rentals) the body role, 16 regular ink-3 under the 22px figure
        // (card-text.ts WIDE_UNIT).
        // A teacher's unit is a 13 muted label beside the bold rate on a phone (TEACHER_RATE_UNIT, owner-approved 2026-11-15, build 7).
        unitClassName={isTeacher ? TEACHER_RATE_UNIT : wide ? WIDE_UNIT : undefined}
        price={listing.price}
        currency={listing.currency}
        priceUnit={listing.priceUnit}
        // ⛔ A teacher's rate is the name's lockup (owner-approved 2026-11-15, build 7 — it reverses cook r04's "14/20 bold,
        // 'Rate on request' the same weight, muted"): the figure 16/22 bold ink under the 17px name (TEACHER_RATE), and
        // "Rate on request" 14 muted REGULAR in the same 22px slot (TEACHER_NO_RATE) — never louder than a real rate. From sm
        // both are 16/20 bold as before. Every other card: the price role, 17/22 at every width since 2026-11-14 (CARD_PRICE —
        // it was 16, 18 from sm).
        // ⛔ A goods phone card's SALE price takes the heading cut, 22/28 (`look`, owner-approved 2026-11-14, cook r06 goods —
        // it reverses section-title.ts D-TYPE "always one step above the card price" there; card-text.ts GOODS_SALE_PRICE).
        // ⛔ …and so does the wide rental card's FIGURE (owner-approved 2026-11-15 (build 7), cook r07 rentals: "the price is the
        // card's one loud object"; card-text.ts WIDE_PRICE) — a figure only: a word price keeps 17/22 in the same 36px row.
        className={isTeacher ? (listing.price > 0 ? TEACHER_RATE : TEACHER_NO_RATE) : goodsSalePrice ? cn(CARD_PRICE, GOODS_SALE_PRICE) : wide && listing.price > 0 ? cn(CARD_PRICE, WIDE_PRICE) : CARD_PRICE}
        listingType={listing.listingType}
        linked={listing.isPartnerBooking}
        jobMeta={jobMeta}
      />
      {/* Struck-through "was" anchor — server-computed 30-day-min reference, present
          whenever the listing HAS a live drop.
          ⚠️ IT IS NO LONGER TIED TO THE DROP BADGE, AND MUST NOT BE RE-TIED TO IT. The badge
          is now a single winner (card-badges.tsx), so an urgent listing that also dropped
          shows no "-24%" chip — and this struck price is then the ONLY place the card states
          the drop. `hasDrop` is computed here, from prevPrice, exactly so this line survives
          a badge the overlay chose not to render.
          ⚠️ `whitespace-nowrap`, NOT `truncate` — half a number reads as the whole number.
          ⛔ `native`, NEVER `dual={false}`: đồng leads, so a USD viewer can never be left with a
          USD-only struck price (ND 340/2025).
          The meta role, regular and muted, figure and ≈ alike (CARD_WAS / CARD_WAS_APPROX, 2026-11-14 — it was 11px
          with a 10px ≈; nothing in the UI is under 13 since the redesign).
          `fabAvoid`: being the only place the drop is stated (above), it is a value the support
          mark must not cover either. */}
      {hasDrop && (
        <Price native compact compactAbove={pairCompactAbove} fabAvoid price={listing.prevPrice!} currency={listing.currency} priceUnit="VND" className={CARD_WAS} approxClassName={CARD_WAS_APPROX} />
      )}
    </span>
  )

  return (
    // `data-card-root` is the hook for the NATIVE long-press action sheet (native-bootstrap.tsx),
    // and it has to hang on the ROOT rather than on the card link: the stretched <a data-card-link>
    // is a SIBLING of the photo (see below — it deliberately sits UNDER the image so the image's own
    // buttons stay clickable), so a touch on the photo can never `closest()` its way to the anchor,
    // and the sheet was unreachable over the ~70% of the card the photo covers. The root IS an
    // ancestor of both, so the handler resolves the link from here and the whole card — photo
    // included — is one long-press target. Inert on web.
    <div
      data-card-root
      // Warm the listing's page on the way to a click, on every surface that draws this card (src/lib/warm-listing.ts):
      // a mouse over it or keyboard focus on it, NOT a finger — a touch is usually a scroll starting. The feed grid did
      // this alone before; the rails and shelves not at all. On a phone the feed warms the card at rest (src/lib/warm-resting.ts).
      // A finger counts for the quick bar only where it can show (`pc`: a touchscreen laptop, an iPad with a trackpad). On a phone it would re-render a card for nothing under the tap.
      onPointerEnter={(e) => {
        if (e.pointerType !== 'touch') warmListing(router, listing.id)
        if (!quickBar && (e.pointerType !== 'touch' || window.matchMedia(PC_QUERY).matches)) setQuickBar(true)
      }}
      // Focus counts only when it is the keyboard's (`:focus-visible`): Chromium focuses what a finger taps, so on Android every tap on a card warmed it and mounted the bar.
      onFocusCapture={(e) => { if (!isFocusVisible(e.target)) return; warmListing(router, listing.id); if (!quickBar) setQuickBar(true) }}
      // `data-sid` — the shop, for src/lib/hidden-sellers.ts: a shop the viewer blocked is hidden by one stylesheet
      // (App Store 1.2), so every card of it disappears wherever it is drawn. The cells that hold a card carry it too.
      data-sid={listing.sellerId}
      // A PAID AD's card (src/lib/ads/serve.ts): <AdBeacons> counts it seen and tapped by this attribute. Absent on organic cards.
      data-ad-id={listing.adId || undefined}
      // The goods phone card (`look`): globals.css takes the scroll reveal off it below 40rem (no fade-in on scroll).
      data-look={goods ? 'goods' : undefined}
      data-pending={pending || undefined}
      // ⚠️ PRESS IS 0.97, NOT 0.985 — the old value was below the perceptual threshold on the
      // app's most-tapped surface. Scale is RELATIVE, so the same number is a different amount
      // of travel at different sizes: 0.985 on a 179px card moves the edge 2.7px, which reads
      // as nothing. 0.97 moves it 5.4px. Large surfaces do need LESS scale than small ones —
      // that part of the original reasoning was right — but 0.985 overshot the correction.
      // 0.97 is not a new number either: it is `ui/button`'s value, 26 live uses. Live census
      // when this changed: 0.96 ×114, 0.97 ×26, 0.985 ×25 — three depths across the rendered
      // page, and the 25 were all instances of THIS component (one per card), i.e. the card
      // was the only component wearing the third depth.
      // ⚠️ `has-[button:active]:scale-100` STOPS THE PRESS FROM COMPOUNDING. `:active` matches
      // ANCESTORS, so pressing an in-card control (favourite, share, the quick-action row —
      // all `<button>`) fired this scale as well as the button's own: 0.97 × 0.96 = 0.931, a
      // 6.9% shrink of the whole card because you tapped a 32px heart, resolving in two steps
      // on two clocks (200ms here, 160ms there). The defect predates this line (0.985 × 0.96
      // = 0.946) and raising the card to 0.97 made it louder, which is how a reviewer found
      // it. Only `button` is exempted, NOT `a`: the card's stretched link IS the card's own
      // press, so exempting anchors would delete the feedback this line exists to provide.
      // ⛔ card-root / card-link / card-media / card-img / card-pips (globals.css, @layer components, 2026-11-22): the same
      // utilities as before, @applied, so each of the ~32 cards a page draws carries ~0.75 KB less HTML (owner: the content-no-js
      // ratio). The plain classes stay here because other rules key on their text: group, rounded-media
      // (the squircle rule matches [class*="rounded-media"]), corner-round, plate-lg, media-hairline, aspect-square, object-cover.
      // ⛔ No `reveal-on-scroll` since 2026-11-29 (globals.css: a page captured without scrolling showed these cards blank).
      className="group rounded-media corner-round card-root"
    >
      {/* Card = link, actions = siblings. The whole card navigates via this ONE real,
          keyboard-focusable stretched <a> (the card link). Every IconButton below is a
          SIBLING that paints ABOVE it (z-10 vs this z-0), so NO interactive control is
          nested inside another — a role=button/anchor may not contain buttons (the AX tree
          collapses them and click/keydown collide; that was the P1 this fixes). The link
          sits UNDER the image (the image container is an `isolate` stacking context, painted
          above this by tree order → its action buttons stay clickable) and OVER the in-flow
          body (so title/price/location clicks land on it). Image-area clicks are handled by
          the image container's own onClick, below (a plain div, NOT an interactive ancestor),
          which also lets a swipe suppress the release tap. The whole-card focus ring lives
          here now (it was on the old wrapper). Enter navigates; a modifier/middle click falls
          through to the real href → open-in-new-tab, which a div role=button never allowed.
          `rounded-media`, the photo's own corner (and the root's above), so the focus ring and the press
          shape follow the photo instead of pinching against it at the corners. */}
      <a
        href={siteHref(`/listings/${listing.id}`)}
        aria-label={lineTitle}
        aria-describedby={[titleShortened ? fullTitleId : null, identityMarked ? identityMarkId : null].filter(Boolean).join(' ') || undefined}
        data-card-link
        draggable={false}
        onClick={(e) => {
          if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return
          e.preventDefault()
          open()
        }}
        className="rounded-media corner-round card-link"
      >
        {/* The link's words in its text, not only in aria-label (Seobility, 2026-11-23, counted these as empty links on 24 pages).
            The aria-label still names it for assistive tech; sr-only paints nothing.
            ⛔ THE PRICE FOLLOWS THE TITLE HERE (Seobility crawl 7, 2026-11-25: "identical anchor text for different pages" — 82
            titles a seller gave to several listings, the check that weighs most in Structure). Text only: the aria-label above
            still names the link by its title alone, so a screen reader hears nothing new. */}
        <span className="sr-only">{lineTitle}{linkPrice ? <> — {linkPrice}</> : null}</span>
      </a>
      {/* Image carousel / placeholder.
          transform-gpu/isolate force a compositing layer so the rounded
          overflow-hidden actually clips the translateX-transformed carousel row
          — otherwise the adjacent (next) image leaks through at the edge on hover. */}
      <div
        data-protected
        data-rail-media
        // ⛔ `rounded-media`, NOT `rounded-2xl` — canon §2's one role-based row: every listing/product photo tile wears
        // it (the skeleton, the SEO tile, the wizard Preview, the map list), so a tile's corner never jumps between its
        // loading and loaded states. ⛔ 16px ROUND / 20px SQUIRCLE SINCE 2026-11-14 (owner-approved 2026-11-14, cook r05:
        // "after this cook round build all best options and deploy"; it reverses the 2026-10-18 "minimal squircle
        // corners", 8px round / 14px squircle, which had itself reversed the 2026-08-09 2xl rule). The value lives in
        // globals.css `--radius-media`; change it there, never here.
        // ⛔ `plate-lg` (2026-11-14, owner-approved: "18 on plates"): every plate on this photo — the heart and the pc hover
        // row — pads its glyph 6px a side, an 18px glyph (ICON_SIZE.plate) on a 30px plate in the 32px `sm` button.
        // `media-hairline` (owner, same day): the 1px inner edge that keeps white packshots from merging at a 4px
        // gap — a ::before ABOVE the photo, under the overlays; see globals.css for why it is not an inset ring.
        // ⛔ Off on the goods phone card (owner-approved 2026-11-14, cook r06 goods — `look`): its grey tile is the edge.
        // ⚠️ `partner-ring-media` is NOT on this box any more (the gold ring left the card 2026-08-13; the
        // partner's accessible name is the meta row's sr-only); its `::after` overlay is still defined in
        // globals.css, which is why the hairline took `::before`.
        // ⛔ THE EARLIER COMMENT HERE SAID THE RING WAS "an outline with a negative offset [that] paints
        // OVER the photo". THAT WAS FALSE and it is why the ring shipped invisible three times: an
        // inset outline is painted UNDER an absolutely-positioned child, and next/image `fill`
        // makes the photo exactly that. An inset box-shadow fails the same way. Proven with a 6px
        // red probe on the live page — see `.partner-ring-media` in globals.css for the full
        // measurement before reaching for either again.
        className={cn(
          'plate-lg media-hairline aspect-square rounded-media corner-round card-media',
          // The collage sets its own height (its aspect-ratio) below `sm`.
          collage && 'max-sm:aspect-auto',
          // ⛔ The goods phone card has no ring (owner-approved 2026-11-14, cook r06 goods — `look`): the grey tile is the edge.
          // …nor a listing page shelf's card (`look="tile"`, owner-approved 2026-11-15 (build 7), cook r07 "item").
          tile && 'max-sm:before:hidden',
        )}
        onClick={(e) => {
          // Image-area click → open the listing. It bubbles up from the photo,
          // badges and dots (none of which stopPropagation); the action buttons DO
          // stopPropagation, so they never reach here. A swipe sets suppressClick so the
          // release tap doesn't also open it. This div carries no role/tabindex → it is NOT
          // an interactive ancestor, so the buttons inside it are NOT nested-in-interactive
          // (which is exactly why it can't be an <a> — that would re-nest them). The card-link
          // <a> below sits UNDER the image, so it only catches clicks over the body/title.
          // Over bare photo the pointer meets the PHOTO LINK (data-photo-link, below): a modifier
          // or middle click there is the browser's own new tab, so it is left alone here (opening
          // one more would be a second tab); a plain click reaches this handler as before. The
          // window.open branch is the fallback for whatever over the photo is not a link.
          if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) {
            if (!(e.target instanceof Element && e.target.closest('a[href]'))) window.open(`/listings/${listing.id}`, '_blank', 'noopener')
            return
          }
          if (Date.now() - suppressClickAt.current < SWIPE_CLICK_WINDOW_MS) { suppressClickAt.current = 0; return }
          open()
        }}
        onAuxClick={(e) => {
          // Middle-click (button 1) → open the listing in a new tab, matching the anchor and what
          // a middle-click on any real link does. onClick never fires for the middle button.
          // Through the photo link, the browser's own middle click already opens it (see onClick above).
          if (e.button === 1 && !(e.target instanceof Element && e.target.closest('a[href]'))) { e.preventDefault(); window.open(`/listings/${listing.id}`, '_blank', 'noopener') }
        }}
        onMouseEnter={() => {
          // A re-entry inside the grace period cancels the pending release, so the slides the
          // card already has are kept rather than remounted.
          if (collapseTimer.current) { clearTimeout(collapseTimer.current); collapseTimer.current = null }
          if (segments > 1) setExpanded(true)
          if (listing.video) setHoverVideo(true)
        }}
        onMouseLeave={() => {
          setQuickOffer(null)
          setHoverVideo(false)
          // ⚠️ TWO SEPARATE DECISIONS, AND THEY MUST NOT SHARE A GUARD.
          // (a) Rewind the slide — only if HOVER put us here. Hover is transient, so the grid
          //     never ends up a mosaic of cards frozen on somebody's third photo; but a slide the
          //     FINGER chose is a deliberate choice and is left alone.
          // (b) Release the mounted slides — ALWAYS, because onMouseEnter always mounts them.
          // Guarding (b) behind hoverNav leaked: entering the card over a z-10 control (the save
          // heart, whose 44px tap area reaches within ~2px of the corner) fires the media box's
          // own onMouseEnter — so `expanded` latches true — while no zone is ever entered, so
          // hoverNav stays false and the timer was never armed. `setExpanded(false)` exists
          // nowhere else, so those slides stayed mounted and fetched for the life of the page,
          // with no visual symptom. "Hover the heart, click it, move on" is the single most
          // common non-navigating gesture on a feed. Found by codex + the pointer-lens reviewer,
          // independently, at diff review; the earlier browser measurements could not see it
          // because they always entered over bare photo.
          const rewinding = hoverNav.current
          if (rewinding) { hoverNav.current = false; setIdx(0) }
          // ⚠️ Release ONLY when the card is (or is about to be) back on its cover. Unmounting
          // slides 2..n while slide 3 is the one on screen would leave the strip translated to
          // -200% over nothing — a blank card. That is the real reason the two were coupled, and
          // it is preserved here as an `idx === 0` test rather than as a hover test: the case
          // that must be protected is "a finger chose a slide", which is exactly idx > 0 without
          // a rewind, not "hover never happened".
          if (!rewinding && idx !== 0) return
          if (collapseTimer.current) clearTimeout(collapseTimer.current)
          collapseTimer.current = setTimeout(() => {
            collapseTimer.current = null
            // Re-checked at FIRE time against the live index, not the one this handler closed
            // over — see idxRef. Unmounting the slides while a non-cover slide is showing is the
            // one outcome that must be impossible, so it is tested where the damage would happen.
            if (idxRef.current === 0) setExpanded(false)
          }, COLLAPSE_MS)
        }}
        onTouchStart={(e) => {
          // ⚠️ DOES NOT CLEAR hoverNav — ownership transfers on the SWIPE, in onTouchEnd, not on
          // first contact. Clearing it here latched a card open on a touchscreen laptop: hover to
          // photo 3, then touch WITHOUT swiping (tap the heart, start a vertical scroll, or get a
          // touchcancel) and the hover-chosen slide was suddenly owned by nobody — mouse-out then
          // saw `!rewinding && idx !== 0` and bailed, so the card stayed on photo 3 with every
          // slide mounted, forever. A touch that does not move the strip has not chosen anything.
          if (collapseTimer.current) { clearTimeout(collapseTimer.current); collapseTimer.current = null }
          // ⛔ NO TOUCH PHOTO SWIPE ON A `lane` CARD (owner, 2026-11-23: "on android product image swipe is very bad"). A lane is a
          // row that scrolls SIDEWAYS, so one leftward drag on a photo both advanced the photo and scrolled the row — measured in
          // the Play app (adb swipe on a home lane card): strip translateX(-100%) AND the row's scrollLeft 0 → 123. One gesture,
          // one motion: the row owns the drag there, natively; the photos are a tap away on the listing (the phone hides a
          // lane card's pips anyway, so nothing promises a swipe). Mouse hover-scan is untouched.
          if (segments > 1 && !lane) setExpanded(true)
          /**
           * ⚠️ THERE IS DELIBERATELY NO PINCH BRANCH HERE, and that is a decision, not an omission.
           * Four reviewer rounds went into detecting a second finger — `targetTouches`, a tracked
           * id, a live-contact test — and EVERY version swallowed an ordinary tap in some real
           * posture, most damningly the one-handed grip with a thumb resting on the glass, where a
           * buyer could not open a listing at all. What it prevents is that a pinch-zoom might page
           * the photo strip: the behaviour this card shipped with for months, on a control whose
           * worst outcome is showing a different photo of the same listing. Trading a working tap
           * for that is the wrong side of the trade, so there is no branch.
           * What DOES protect the measurement is the identifier match in onTouchEnd — the gesture
           * is measured from the finger that started it, never across two — and that can only ever
           * decline to page, never swallow anything.
           *
           * ⚠️ A FRESH GESTURE CLEARS THE SUPPRESSION WINDOW, the other half of the click
           * arbitration below. The 400ms window alone would eat a buyer who swipes a photo and then
           * deliberately taps to open the listing inside it; a touch-derived synthetic click always
           * arrives BEFORE any new touchstart, so clearing here can only release a real tap.
           */
          suppressClickAt.current = 0
          // A drag whose end never arrived must not leave the strip displaced under the new gesture.
          if (dragAxis.current === 'x') releaseStrip(idx)
          dragAxis.current = null
          dragReach.current = 0
          const t = e.changedTouches[0]
          touchId.current = t.identifier
          touchStartX.current = t.clientX
          touchStartY.current = t.clientY
          touchStartT.current = Date.now()
        }}
        onTouchMove={(e) => {
          const sx = touchStartX.current
          const sy = touchStartY.current
          if (segments < 2 || lane || collageShown() || sx == null || sy == null) return
          const t = Array.from(e.changedTouches).find((c) => c.identifier === touchId.current)
          if (!t) return
          const dx = t.clientX - sx
          const dy = t.clientY - sy
          if (dragAxis.current === null) {
            if (Math.max(Math.abs(dx), Math.abs(dy)) < CARD_DRAG_LOCK_PX) return
            // Sideways only when CLEARLY sideways (twice the vertical travel): a thumb scroll that starts in an arc must not
            // slide the photo while the feed scrolls under it (review). Vertical once vertical dominates. In between,
            // undecided — wait for the next move; a gesture that never decides is judged at touchend by `isSwipe`, as
            // before. No card sits in a horizontally scrolling rail today (they are laid out in LISTING_GRID), so no
            // rail owns the drag; a computed-overflow test could not tell one anyway — overflow-y:auto makes
            // overflow-x compute to auto too.
            const ax = Math.abs(dx)
            const ay = Math.abs(dy)
            // …and a diagonal that still leads horizontally once it has gone CARD_DRAG_DIAGONAL_PX sideways is a photo
            // swipe: by then a scroll's arc has turned vertical (review — undecided to the end, it jumped at release).
            if (ax > 2 * ay || (ax > ay && ax >= CARD_DRAG_DIAGONAL_PX)) dragAxis.current = 'x'
            else if (ay > ax) dragAxis.current = 'y'
            else return
          }
          const strip = stripRef.current
          if (dragAxis.current !== 'x' || !strip) return
          // The card's press scale (`.card-root` active:scale-[0.97]) holds for the whole touch once nothing scrolls, so a
          // photo swipe shrank the card under the finger; `data-swiping` lifts it (globals.css) until releaseStrip.
          if (dragReach.current === 0) strip.closest('[data-card-root]')?.setAttribute('data-swiping', '')
          dragReach.current = Math.max(dragReach.current, Math.abs(dx))
          strip.style.transition = 'none'
          strip.style.transform = `translateX(calc(${-idx * 100}% + ${rubberBand(dx, idx === last ? 0 : -Infinity, idx === 0 ? 0 : Infinity)}px))`
        }}
        // ⚠️ THE SWIPE IS CAPPED AT THE SAME FOUR SLOTS, AND THAT IS A DELIBERATE NARROWING.
        // This used to swipe through ALL of a listing's photos on a phone (`last` was
        // images.length - 1); now it stops at the doorway. The owner's spec describes the card as
        // having four sections, and a card that behaves one way under a mouse and another way
        // under a thumb is two components. Touch also GAINS the doorway, which is the thing the
        // old unbounded swipe never had: a phone buyer who wants photo 7 now has an obvious way
        // to ask for it instead of discovering by swiping that there were more. The full set
        // lives one tap away on the PDP either way.
        onTouchEnd={(e) => {
          /**
           * ⚠️ THE SAME FINGER THAT STARTED, MATCHED BY IDENTIFIER. `changedTouches[0]` is whichever
           * contact happened to lift; with two fingers down that can be the other one, and a
           * distance measured between two different fingers is not a gesture at all.
           */
          const end = Array.from(e.changedTouches).find((t) => t.identifier === touchId.current)
          const sx = touchStartX.current
          const sy = touchStartY.current
          // ⚠️ CLEARED FIRST, BEFORE ANY EARLY RETURN. A single-photo card (`segments < 2`) used to
          // return with the start point still set, so the refs held a dead coordinate until the
          // next touch. Read into locals, clear, then decide.
          touchStartX.current = null
          touchStartY.current = null
          touchId.current = null
          const locked = dragAxis.current
          const dragged = locked === 'x'
          dragAxis.current = null
          if (!end || sx == null || segments < 2 || lane || collageShown()) { if (dragged) releaseStrip(idx); return }
          const dx = end.clientX - sx
          const dy = sy == null ? 0 : end.clientY - sy
          // The decision itself is `isSwipe` in card-slots.ts — pure, so it can be unit-tested.
          // It cannot be exercised from here: the live catalogue is single-image, `segments < 2`
          // short-circuits above, and a browser probe can only ever report "nothing happened".
          // ⛔ THE RELEASE OBEYS THE LOCK THE DRAG DID (review): a gesture judged vertical — the feed scrolling — never
          // pages the photo at the end, however far it drifted sideways after. `null` still pages: a fast flick can end
          // before any move crossed the lock (the lightbox's rule, listing-gallery.tsx).
          const swipe = locked !== 'y' && isSwipe(dx, dy, Date.now() - touchStartT.current)
          if (dragged) {
            // Back to this slot's transform with the transition on. A swipe then changes the index in the same commit,
            // and React writes the next slot's transform before paint: the strip eases there from the finger.
            releaseStrip(idx)
            // A sideways drag past the tap slop is not a tap, even when it came back to where it started. A sloppy tap
            // that slid less still opens the listing, as it always did (review).
            if (dragReach.current > CARD_TAP_SLOP_PX) suppressClickAt.current = Date.now()
          }
          if (swipe) {
            suppressClickAt.current = Date.now()
            // THIS is where touch takes ownership of the slide — a swipe that actually moved it.
            // From here a stray mouse-out (hybrid devices emit one) must not rewind the choice.
            hoverNav.current = false
            goTo(idx + (dx < 0 ? 1 : -1))
          }
        }}
        // The OS cancels the gesture when it claims the touch for a scroll; without this the start
        // point survives and the FOLLOWING touchend measures a swipe that never happened.
        onTouchCancel={() => {
          touchStartX.current = null
          touchStartY.current = null
          touchId.current = null
          if (dragAxis.current === 'x') releaseStrip(idx) // the OS took the touch: the strip goes back to its slot
          dragAxis.current = null
        }}
      >
        {collage && <CardCollage images={images} title={displayTitle} sizes={sizes} firstEager={lcp !== false || priority} />}
        {images.length > 0 ? (
          <div
            // ⛔ `ease-out` IS DELIBERATE HERE — DO NOT "UPGRADE" THIS TO A SPRING.
            // It was changed to `--ease-spring` on the argument that a swipe should settle
            // rather than decelerate, and that an overshoot inside `overflow-hidden` is
            // harmless because it gets clipped. The second half is wrong, and two review
            // families caught it independently. Clipping bounds an overrun; it cannot
            // MANUFACTURE a slide. The track translates by -100%·index, so overshooting past
            // the LAST index pulls the strip further left than its content extends and opens
            // a blank sliver at the right edge — ~2px on a 179px card, ~4px in a full-width
            // gallery, 8–13 device px at dpr 2–3, against a photo boundary. Index 0 does the
            // same on the left. That is exactly the "resting position IS the boundary" case
            // the motion contract in globals.css forbids; a track END is a boundary just as
            // much as a viewport edge. A spring is only safe where the overrun has somewhere
            // to go.
            //
            // The DURATION is 200, not the 300 it carried before the hover-scan landed, and that
            // is a separate decision from the easing above — the no-spring rule is about the
            // curve and survives untouched. At 300 a left→right sweep across four slots lags
            // visibly behind the pointer, and hover-scan only works if the photos keep up with
            // the hand. Still a slide rather than a crossfade, because this same transform
            // carries the touch swipe and a swipe has to track the finger's direction.
            ref={stripRef}
            data-card-strip
            className={cn('flex h-full w-full transition-transform duration-200 ease-out', collage && 'max-sm:hidden')}
            style={{ transform: `translateX(-${idx * 100}%)` }}
          >
            {images.slice(0, expanded ? photoCount : 1).map((src, i) => (
              // The goods phone card's tile (`look`): the photo multiplies onto THIS grey, inside the strip — the strip is
              // transformed, so it is the photo's isolated group and the media box's own grey never reaches the blend.
              <div key={i} className={cn('relative h-full w-full shrink-0 overflow-hidden', tile && 'max-sm:bg-tint')}>
                {slideDown[i] ? (
                  <div className="flex h-full w-full items-center justify-center bg-tint">
                    <CategoryIcon name={listing.category.icon} className="h-11 w-11 text-muted-foreground" />
                  </div>
                ) : (
                  <Image
                    key={`${i}:${slideTry[i] ?? 0}`}
                    src={src}
                    // ⚠️ The denominator is the LISTING's photo count, not the strip's. I briefly
                    // changed it to photoCount on the theory that "1/6" promises slides the card
                    // does not have; two reviewers pushed back and they were right. Alt text
                    // describes the photo set, and a screen-reader user realistically only ever
                    // reaches slide 0 (the rest mount on hover), so "1/3" on a six-photo listing
                    // is simply a false statement about the listing — while "1/6" is true, and
                    // no more misleading about what is reachable from the card than "1/3" was.
                    alt={images.length > 1 ? `${displayTitle} — ${i + 1}/${images.length}` : displayTitle}
                    fill
                    sizes={sizes}
                    // ⚠️ THE PHOTO DOES NOT MOVE ON HOVER, DELIBERATELY (owner decision, 2026-08-05).
                    // This was `group-hover:scale-[1.03]`. Scaling the product photo on hover is one of
                    // the most recognisable generated-UI signatures, and on a feed it also fights the
                    // thing the card exists to do: show the item honestly. The hover affordance is kept
                    // — the MEDIA brightens instead — so the card still answers the pointer without the
                    // imagery drifting under it. Brightness is a compositor-only filter, so this stays
                    // as cheap as the transform it replaced and never triggers layout.
                    // ⚠️ DIMMED 8% IN DARK MODE, category-art.tsx's precedent: a white packshot lit for
                    // a white ground is the brightest surface on the dark canvas and glares. The dark
                    // HOVER is spelled out (0.97) because it ties `group-hover:brightness-105` on
                    // specificity and must win it — hover still brightens, and still never scales.
                    // ⚠️ A TEACHER'S PHOTO IS A FACE (2026-11-08, codex all17 on /c/teachers: "the square crop cuts off most of the
                    // teacher's face"): a portrait centred in the square lost the forehead and eyes. Anchored near the top, where a
                    // portrait keeps its face; a landscape photo crops sideways and is unchanged. Every other card stays centred.
                    // ⛔ THE PHOTO FILLS ITS SQUARE — `object-cover`, no blurred fill (owner-approved 2026-11-14, cook r05: "photo
                    // fills its square (cover), --radius-media, 5% inner ring"; it reverses the 2026-11-12 "do not crop but fit in
                    // so nothing from original image misses" — the whole photo over its own blurred copy, photo-fill.tsx). The
                    // listing page still shows every photo whole. The ratio and the size of the box are untouched (owner, 11-14).
                    // One <img> per slide again, so the photo itself is the LCP element and the only thing `slideLoad` holds.
                    // The goods phone card (`look`): multiplied onto its slide's grey tile in light mode only.
                    className={cn('object-cover card-img', isTeacher && 'object-[50%_18%]', tile && 'max-sm:mix-blend-multiply max-sm:dark:mix-blend-normal')}
                    // Where THIS photo's face is, when the photo check found it (hub question 79, teachers/photo-focus.ts).
                    style={isTeacher && i === 0 && listing.photoFocusY != null ? { objectPosition: `50% ${listing.photoFocusY}%` } : undefined}
                    quality={60}
                    // Mock/seed images (picsum) are already CDN-sized — bypass the Vercel
                    // optimizer (saves transformations AND removes a failure hop). No-op
                    // for real Supabase images; goes away with the mock data at launch.
                    unoptimized={isMockImageUrl(src)}
                    onError={() => onImgError(i)}
                    // The true LCP image (first card of the first row, first photo) uses
                    // next/image `priority` so Next emits a <link rel=preload> — the preload
                    // scanner fetches it before render. Other above-the-fold images just load
                    // eagerly (no preload flood across every row).
                    //
                    // ⚠️ SLIDES 2..n ARE EAGER, AND THAT IS NOT A CONTRADICTION OF THE LAZY FEED.
                    // They are only in the DOM at all because the pointer is on this card
                    // (`expanded`), so deferring them a second time buys nothing and costs the
                    // whole feature: `lazy` waits for an intersection that only happens once the
                    // slot is already under the pointer, so a sweep outran the fetch and slots 2
                    // and 3 rendered as the blur placeholder. Caught in the preview screenshots —
                    // the dev-mode runs had the images warm in cache and looked perfect.
                    //
                    // The objection to this is that a pointer merely crossing the grid now pays
                    // for images nobody looks at (agy, at the commit gate: "network flood",
                    // "massive spike in wasted bandwidth"). Right in direction, wrong in size —
                    // MEASURED, because the whole argument turns on a number: a fast pass across
                    // a full row of cards fired 6 requests for 19 KB, about 5 KB per card
                    // crossed. These are 360px webp thumbnails, not hero images. Weigh a real
                    // 5 KB against a blank slot under the pointer before changing this back, and
                    // re-measure rather than re-reasoning: `scripts` aside, the probe is a mouse
                    // sweep plus a content-length tally.
                    //
                    // ⚠️ `priority` ALONE NO LONGER MAKES THE LCP FETCH HIGH PRIORITY. In Next 16 it maps
                    // to the preload only (get-img-props.js): the <link rel=preload> and the <img> both
                    // went out at the browser's default image priority, which is what Lighthouse's
                    // lcp-discovery check fails. `fetchPriority: 'high'` is what marks BOTH of them High.
                    // Still exactly ONE image — this card's first photo, and the explorer passes `lcp` to
                    // index 0 only. ⛔ Not the `preload` prop instead: Next throws when it meets both.
                    // ⛔ `holdPhoto`: this photo also waits for the page's scripts on a phone (src/lib/image-hold.ts). The browser's lazy range
                    // reaches 21 off-screen photos, which cost over a second of tap-ready on a mid phone.
                    // A media-scoped `lcp` (a string) is preloaded above instead, and its img is only eager (slideLoad).
                    {...(lcp === true && i === 0
                      ? { priority: true, fetchPriority: 'high' as const }
                      : slideLoad(i))}
                  />
                )}
                {/* The app-drawn eno.vn mark, per SLIDE so each photo gets the ink measured for it. Renders
                    nothing for a photo that still carries a burned mark — see image-mark.tsx. */}
                {!slideDown[i] && <ImageMark src={src} />}
              </div>
            ))}

            {/* THE DOORWAY — the fourth slot when there are more photos than slots. It is not a
                control: the whole media box already opens the listing on click, so this reads as a
                destination and inherits the behaviour for free (plain click, modifier-click and
                middle-click all bubble to the box's handlers, so "+6" opens in a new tab exactly
                like the rest of the card does).
                Backdrop = the FIRST unshown photo under a scrim, not a flat panel. A dead grey
                tile at the end of a sweep reads as "the photos ran out"; a real photo you can
                half-see reads as "there is more in here", which is the only reason the slot exists.
                aria-hidden: this is a hover affordance that duplicates the card link an AT user is
                already on, and the photos themselves live on the PDP. */}
            {overflow && expanded && (
              // bg-tint on the tile itself, not just on the media box behind it: if the backdrop
              // photo fails to load the <Image> is omitted entirely, and without a fill the scrim
              // would sit over nothing — a translucent grey rectangle with floating text. The
              // doorway has to keep working when its decoration does not. (Reviewer catch at the
              // commit gate; the other slides already do this via their own placeholder branch.)
              <div className="relative h-full w-full shrink-0 overflow-hidden bg-tint">
                {!slideDown[photoCount] && (
                  <Image
                    key={`${photoCount}:${slideTry[photoCount] ?? 0}`}
                    src={images[photoCount]}
                    alt=""
                    aria-hidden
                    fill
                    sizes={sizes}
                    // The same dark-mode dim as the slides it follows (see the photo above).
                    className={cn('object-cover dark:brightness-[0.92]', isTeacher && 'object-[50%_18%]')}
                    // ⚠️ 60, NOT a cheaper number, even though this image is never seen
                    // unscrimmed. `qualities` in next.config.ts is an ALLOWLIST — [60, 70] — and
                    // Next's optimizer answers 400 to any `q` outside it (the same invariant
                    // src/lib/listing-image.ts:32 records for `w`). An off-list value fails
                    // ONLY for real Supabase photos: seeded mock images are `unoptimized`, so
                    // they bypass the optimizer entirely and a local grid of mock data renders a
                    // perfect doorway while production shows an empty one.
                    quality={60}
                    unoptimized={isMockImageUrl(images[photoCount])}
                    onError={() => onImgError(photoCount)}
                    // eager for the same reason as the slides above — it only mounts on hover.
                    loading="eager"
                  />
                )}
                <span aria-hidden className="absolute inset-0 flex flex-col items-center justify-center gap-0.5 bg-black/55 text-white">
                  {/* Black + white, not tokens: this sits ON a photo, so it must not follow the
                      theme — the rule every over-photo plate follows. */}
                  <span className="text-lg font-bold leading-none tabular-nums">+{moreCount}</span>
                  <span className="text-2xs font-medium">{tr('photos', 'ảnh')}</span>
                </span>
              </div>
            )}
          </div>
        ) : (
          // UI climb 2026-11-05: a listing with no photo wears its category's 3D art, not a small grey outline glyph.
          <div className="flex h-full w-full items-center justify-center bg-tint">
            <CategoryTileGlyph slug={listing.category.slug} icon={listing.category.icon} className="size-1/2" />
          </div>
        )}

        {/* ⛔ THE PHOTO LINK — the photo IS a link to the browser, so a right-click on it offers "Open link in new tab" and
            "Copy link address", the status bar shows where it goes, and Cmd/Ctrl, Shift and middle click do what they do
            on any link (owner, 2026-11-07: "on desktop clicking right and opening in
            new tab doesnt work"). The photo is a plain div because a link may not hold the heart and the quick actions, and
            the card link sits under it, so before this the photo had no href at all: right-click gave the photo's own menu,
            which ImageShield then blocked outright. This <a> is laid over the photo and under every control (z-[1]; they
            are z-10+), so the pointer meets it instead of the <img>: the menu is the link's, with no "Save image"
            (image-shield.tsx lets exactly this through and still blocks the photo's own menu).
            · A plain click is the media box's, as before: preventDefault here, and the click bubbles on to its onClick,
              which opens the listing in the app or swallows a swipe's release. A modifier or middle click is the
              browser's own new tab or window, untouched; the box's fallback sees it came through a link and stays out.
            · tabIndex -1 and aria-hidden: the card link is the card's one stop for the keyboard and assistive tech.
            · aria-label: assistive tech never reads it (aria-hidden), but crawlers and agents that read the markup would
              otherwise meet an empty link (an SEO audit counted 34 on the home page, 2026-11-22).
            · draggable={false}, as the card link and the category tiles: a sloppy click that slides a few px must still
              open the listing, not start dragging a URL.
            · `data-photo-link`: native-bootstrap.tsx counts it as card surface, so a long-press here still opens the
              native sheet instead of being taken for another control's link.
            · The hover zones live inside it (`segments` invisible columns: entering one selects its slide, Avito's card
              gallery, the owner's reference), so sweeping across the photo still walks the strip, and a right-click on a
              zone is still the link's. hover-pointer, not `pc`: the precondition is a real hovering pointer; touch devices
              emit a synthetic mouseenter on tap, which would jump the photo out from under the thumb. */}
        <a
          href={siteHref(`/listings/${listing.id}`)}
          tabIndex={-1}
          aria-hidden
          aria-label={displayTitle}
          data-photo-link=""
          draggable={false}
          onClick={(e) => { if (!isModifiedClick(e)) e.preventDefault() }}
          className="absolute inset-0 z-[1]"
        >
          {/* Text for crawlers that do not read aria-label (Seobility, 2026-11-23); inside aria-hidden, so nobody hears it twice.
              With the price after the title, as the card link's (Seobility crawl 9: this link was the bare title — the same anchor
              for every listing a seller titled alike). */}
          <span className="sr-only">{displayTitle}{linkPrice ? <> — {linkPrice}</> : null}</span>
          {segments > 1 && (
            <span className="pointer-events-none absolute inset-0 hidden hover-pointer:flex">
              {Array.from({ length: segments }, (_, i) => (
                <span
                  key={i}
                  className="pointer-events-auto h-full flex-1"
                  onMouseEnter={() => { setExpanded(true); hoverNav.current = true; setIdx(i) }}
                />
              ))}
            </span>
          )}
        </a>

        {/* Video: autoplays over the cover once the card settles in view (see CardVideo —
            IO-gated, cover-beat fade-in, page-wide concurrency cap, Save-Data respected).
            pointer-events-none inside, so the card still handles hover + click. Swiping the
            photo carousel suspends it — the clip belongs to the cover slide. IslandGuard: a clip that cannot load
            leaves the photo, not an error page (see the CardVideo definition). */}
        {listing.video && (
          <IslandGuard>
            <CardVideo src={listing.video} hover={hoverVideo} suspend={idx !== 0} />
          </IslandGuard>
        )}

        {/* ⛔ NO LEGIBILITY SCRIMS (owner, 2026-10-18: "look super professional … like top marketplace").
            Two 48px black/10 gradients darkened the top and bottom of EVERY photo, and on a white packshot
            they read as dirt; Facebook and Chợ Tốt draw nothing over a grid photo. They never carried the
            glyphs either — worst-case glyph contrast with them in place measured 1.23:1 (2026-08-26). Every
            overlay brings its own plate instead — since 2026-11-14 ONE white plate (owner-approved, cook r05: "over a
            photo: only white plates"): the heart and the hover actions the `plate-host` disc (globals.css), the one
            top-left badge and the video / saved chips the `.photo-badge` pill (card-badges.tsx, CardStatusChips), the
            eno.vn mark ink measured per photo (image-mark.tsx), and the slot dots `pip-edge` (they are
            `sm`-and-up only now, below — and on the wide phone card). Do not bring a full-width band back for one corner glyph. */}

        {/* eno.vn watermark — hidden until a save/copy/drag attempt (ImageShield) */}
        {images.length > 0 && <span className="img-watermark" aria-hidden />}

        {/* Top-left signal: ONE badge — the first of Urgent → price-drop % that applies ("Just in" is gone, 2026-11-14)
            (the shared, app-wide badge system — see card-badges.tsx, which carries the reasoning
            for why a suppressed drop loses nothing: the struck-through "was" price in the price
            row below states it a second time, independently of this chip). */}
        {/* ⚠️ THE BADGES DO NOT FADE ON HOVER ANY MORE. This carried `pc:group-hover:opacity-0`,
            which used motion to DELETE information — the price-drop %, "Bán gấp" and New — at the
            exact moment the buyer commits attention to the card. Those are the highest-value
            conversion signals on it. The stated reason was crowding, but the badges sit at
            `left-2 top-2` and the hover icon row is at `right-11 top-2`: they cannot collide at any
            width where that row renders. */}
        {/* `max-w`: the 13px white pill never runs under the 32px heart at 320px ("Urgent hiring" measured ~18px of overlap
            in commit review); its label ellipsizes instead (card-badges.tsx). The wide phone card insets it to its big
            photo's 12px edge (owner-approved 2026-11-14, cook r06 rentals-a). */}
        {/* ⛔ THE PARTNER PLATE ON THE WIDE CARD'S PHOTO (`photoPartner`, owner-approved 2026-11-15 (build 7), cook r07 rentals —
            the `wide` prop's note): below `sm` "Official partner" is the white plate at the photo's top-left, like a host badge.
            It reverses, on this card, "THE GLYPH IS GONE, THE NAME MUST NOT BE … the seal was removed in favour of the gold
            ring on the image" (owner, 2026-08-11 — the info line below): the mark is back ON the photo, as words, so it is seen
            AND announced (role=img, "Official partner"); the info line's copy steps down there. Display only
            (`pointer-events-none`): a tap on it opens the listing.
            ⛔ THE PHOTO'S TOP IS ONE BAND (`photoTop`, owner-approved 2026-11-15 (build 8), cook r08 rentals — the `wide` prop's
            note): status top-left, actions top-right, laid out by one grid so nothing is a guessed offset and nothing can meet.
              row 1  the top-left badge (col 1, `minmax(0,1fr)`), its right edge 12px left of the heart's 36px plate below `sm`
                     (`max-sm:right-15`: the heart's plate ends 48px in);
              row 2  the partner plate, the band's whole width, 10px under row 1 — so 10px under a badge (48px down, as build 7).
                     Alone, it takes row 1 at the 12px inset.
            (Col 2 held the renters' availability-check chip until the feature was removed, owner 2026-11-25; it is empty now.)
            `items-start`: the badge keeps its 12px top on every card. From `sm` the plate is `sm:hidden`
            (display:none — not a grid item), the column gap is phone-only, and the band is the badge's old box: `left-2 top-2`
            and 44px off the right edge, i.e. the `max-w-[calc(100%-3.25rem)]` it had. */}
        {photoTop ? (
          <span data-photo-top="" className="pointer-events-none absolute left-2 right-11 top-2 z-10 grid grid-cols-[minmax(0,1fr)_auto] items-start justify-items-start gap-y-2.5 max-sm:left-3 max-sm:right-15 max-sm:top-3 max-sm:gap-x-2">
            <CardBadges listing={listing} className="max-w-full" />
            {photoPartner && <PartnerBadge asLink={false} onPhoto className="col-span-2 sm:hidden" />}
          </span>
        ) : (
          <CardBadges listing={listing} className={cn('pointer-events-none absolute left-2 top-2 z-10 max-w-[calc(100%-3.25rem)]', wide && 'max-sm:left-3 max-sm:top-3')} />
        )}

        {/* Bottom-left status chips — a video indicator (so mobile, which has no hover,
            still knows there's a clip) + social proof "N saved" (≥3). One row so they never
            overlap; clear of the dots (center) and the action column (right).
            ⛔ NOT ON A HOME LANE'S PHONE CARD (owner-approved 2026-11-15 (build 7), cook r07 home: "one overlay at most on a lane
            photo"): the badge and the heart stay; the clip still plays on the listing page and the count stays on the PDP. */}
        {/* ⛔ …AND ON THE GOODS PHONE CARD THE "Ad" DISCLOSURE LEADS THAT ROW (`ad`, owner-approved 2026-11-15 (build 8), cook r08
            goods — the `look` prop's note): one row, so the plates never meet. */}
        <CardStatusChips listing={listing} wide={wide} lane={lane} ad={goods && listing.isSponsored === true} />


        {/* Quick actions (5a #6) — desktop ONLY: Chat · Offer · Locate unfurl
            horizontally OUT of the save heart (top-right), sliding LEFT into place
            with a slight stagger — chat (nearest the heart) first, then offer, then
            locate — so the row reads as fanning out of the save icon. flex-row-reverse
            lays them out [locate · offer · chat] left→right with chat against the heart.
            Mobile/tablet keep the always-on right-edge column below. Pressing Offer
            opens the centered discount bar (shared with mobile). */}
        {/* ⛔ NOT IN THE HTML, MOUNTED ON THE FIRST HOVER OR FOCUS (speed audit, 2026-11-03). Three tooltips, buttons and glyphs per card, on every card of a page, hidden on every
            phone (`hidden pc:flex`) and invisible on a desktop until hover: a quarter of the components hydrated on a page. `starting:` is what keeps the unfurl, because the
            controls are born already hovered: with no earlier style there would be nothing to transition from. */}
        {quickBar && <AuthAtClick into={authNow} />}
        {quickBar && <span className="pointer-events-none absolute right-11 top-2 z-10 hidden flex-row-reverse items-center gap-1 pc:flex">
          {/* No Chat on a reference listing — nobody owns it (see /api/conversations). */}
          {quickOffer === null && !listing.isPartnerBooking && (
            // ⛔ ALL FOUR CONTROLS SHARE `variant="overlay"`, WHICH IS A PLATE rather than the 2px
            // black stroke that variant used to paint (owner, 2026-08-29, after the stroke came off and
            // the glyphs proved invisible on white photos). Since 2026-11-14 (owner-approved, cook r05)
            // the plate is WHITE with an INK glyph in both themes, 18px glyphs (ICON_SIZE.plate) on the
            // media box's `plate-lg` 30px plates.
            // ⚠️ THE GLYPHS CARRY NO COLOUR OF THEIR OWN — the variant supplies `text-on-plate`, so a
            // `text-white` here would paint white on the white plate. Only the SAVED heart sets its own ink.
            // ⚠️ THE KEYBOARD RING IS THE ACCENT (`ring-ring`), NOT WHITE, SINCE 2026-11-14: a white ring round a white plate
            // on a white packshot was no focus indicator at all (WCAG 2.4.7).
            // tapTarget={false} is REQUIRED here: this is a gap-1 row of h-8 glyphs at ~36px pitch, so a
            // 44px ::before would overlap its neighbour and a boundary tap would fire OFFER, not CHAT.
            //
            // ⛔ THE TWO STAGGERED BUTTONS NO LONGER RIDE `transition-all`, AND THE COMMENT BELOW
            // DOES NOT COVER WHY. It answers a question about OVERSHOOT, which is still correct and
            // still applies to the two undelayed buttons. The staggered ones carried `delay-150` /
            // `delay-200`, and a delay on `all` is a delay on EVERY property — including `scale`,
            // which is the press feedback. So pressing Offer or Locate the instant they appeared
            // acknowledged a fifth of a second late, which is the one thing Emil's framework says a
            // press must never do. The delay now rides `translate` and `opacity` only; `scale`
            // starts immediately.
            //
            // ⚠️ THE SPRING RIDES `transition-all`, AND THAT IS FINE HERE — all three reviewers
            // read it as an overshoot landing on opacity and colour, so the arithmetic is written
            // down once. --ease-spring-snappy peaks at 1.030, i.e. 3%. The travel is translate-x-3
            // = 12px, so the overrun is 0.36px (~1 device px at dpr 3) on a button that floats over
            // a photo — not docked to an edge, which is the case globals.css actually bans. Opacity
            // clamps at 1, so its overshoot is unobservable by definition. The scale is what the
            // spring is FOR. Narrowing the property list would be a separate, visually-tested change.
            <Tooltip content={listing.listingType === TEACHER_LISTING_TYPE ? tr('Message teacher', 'Nhắn tin cho giáo viên') : tr('Chat with seller', 'Nhắn tin với người bán')} side="top">
              <IconButton
                size="sm"
                variant="overlay"
                tapTarget={false}
                aria-label={listing.listingType === TEACHER_LISTING_TYPE ? tr('Message teacher', 'Nhắn tin cho giáo viên') : tr('Chat with seller', 'Nhắn tin với người bán')}
                // A teacher is hired, never asked whether "this" is still available (src/lib/teachers/first-message.ts).
                onClick={(e) => { e.stopPropagation(); quickGo({ body: quickChatOpener(listing.listingType, tr, openerVoice(authNow.current?.accountType)) }) }}
                /**
                 * ⛔ `[overflow:visible]` IS THE WHOLE FIX, AND TWO WRONG ONES CAME FIRST. Owner,
                 * 2026-08-29: *"message icon is clipping over backplate"*, then 2026-08-30 with a
                 * screenshot: *"message icon corner clipped"*. Solar's `MessageCircle` is the one
                 * plated mark whose ink leaves its OWN viewBox — measured by rendering each sprite
                 * symbol alone on black and taking the furthest lit pixel, as a fraction of the box
                 * radius: MessageCircle 1.132 · Tag 0.997 · Heart 0.979 · MapPin 0.898 · chevrons
                 * ~0.70. An `<svg>` with a viewBox clips to its viewport by UA default, so the
                 * speech tail was being cut off flat before it went anywhere near the plate.
                 * ⛔ THE FIRST TWO ATTEMPTS TREATED IT AS A SIZE PROBLEM AND BOTH MADE IT WORSE.
                 * `h-[18px]` + `[&_svg]:p-[4px]` kept the disc at 26px and moved the mark inward —
                 * which does nothing about a clip, and a reviewer's measurement showed what it did
                 * do instead: an 18px box renders this glyph's stroke at 1.50px beside its
                 * siblings' 1.67px, so the chat mark went visibly lighter and smaller than the
                 * three controls next to it. Turning the clip off makes the padding unnecessary:
                 * at `h-5` the ink reaches 11.32px from centre inside a 13px disc, 1.68px of
                 * clearance, at exactly the weight of every other control in the column.
                 * ⚠️ MEASURED AS AN A/B ON THE RENDERED PAGE, because a reviewer raised the one
                 * theory that would make this a no-op: a `<symbol>` referenced through `<use>`
                 * establishes its own viewport, and if IT clipped first, `overflow` on the host
                 * `<svg>` would change nothing. Toggling the property on the live card and counting
                 * lit pixels inside the disc settles it — hidden: ink reaches 9.80px from centre,
                 * 9 067 px of ink; visible: 11.08px and 9 588. So 521 pixels of tail were being
                 * cut, the symbol does not clip first, and the mark lands 1.92px inside the 13px
                 * disc.
                 * ⚠️ IT DOES NOT GENERALISE. Every other plated glyph is under 1.0 and would gain
                 * nothing from `overflow:visible`; this is a property of one mark, not of the plate.
                 */
                className="pointer-events-auto translate-x-3 opacity-0 starting:translate-x-3 starting:opacity-0 transition-all duration-200 ease-[var(--ease-spring-snappy)] hover:scale-110 active:scale-[0.96] group-hover:translate-x-0 group-hover:opacity-100 focus-visible:translate-x-0 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                {/* ICON_SIZE.plate (18px) since 2026-11-14: the tail ratio (1.132) is the glyph's own, so at 18px its ink reaches
                    ~10.2px from centre inside the 15px radius of the 30px `plate-lg` disc — the overflow fix below still holds. */}
                <MessageCircle className={cn(ICON_SIZE.plate, 'fill-none [overflow:visible]')} />
              </IconButton>
            </Tooltip>
          )}
          {listing.price > 0 && listing.negotiable !== false && (
            <Tooltip content={tr('Make an offer', 'Trả giá')} side="top">
              <IconButton
                size="sm"
                variant="overlay"
                tapTarget={false}
                aria-label={tr('Make an offer', 'Trả giá')}
                aria-pressed={quickOffer !== null}
                onClick={(e) => { e.stopPropagation(); setQuickOffer(quickOffer === null ? 10 : null) }}
                // ⛔ OFFER STAGGERS TOO, SO IT GETS THE LOCATE/EDIT TREATMENT BELOW: the 75ms delay rides
                // `translate` and `opacity` only and the press (`scale`) starts at once — it was
                // `transition-all` + `delay-75`, i.e. every click acknowledged 75ms late. Its colour,
                // plate and ring (the pressed brand state) still fade, undelayed. Under keyboard focus
                // there is NO transition: Tab must not land on a control that is still fading in from
                // opacity 0, and a keyboard-driven change never animates (the same for Locate and Edit).
                className={cn(
                  'pointer-events-auto translate-x-3 opacity-0 starting:translate-x-3 starting:opacity-0 hover:scale-110 active:scale-[0.96] group-hover:translate-x-0 group-hover:opacity-100 focus-visible:translate-x-0 focus-visible:opacity-100 focus-visible:[transition:none] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                  quickOffer === null
                    ? '[transition:translate_200ms_var(--ease-spring-snappy)_75ms,opacity_200ms_var(--ease-spring-snappy)_75ms,scale_160ms_var(--ease-spring-snappy),background-color_150ms_ease,color_150ms_ease,box-shadow_150ms_ease]'
                    : '[transition:translate_200ms_var(--ease-spring-snappy),opacity_200ms_var(--ease-spring-snappy),scale_160ms_var(--ease-spring-snappy),background-color_150ms_ease,color_150ms_ease,box-shadow_150ms_ease]',
                )}
              >
                {/* Pressed = brand fill, mirroring the heart's saved state (icon-language
                    §5: an active offer is user-state, the one solid-fill moment). The offer
                    controls open as ONE wide edge-to-edge bar (shared with mobile,
                    below) so the amount never gets cramped on a narrow card. */}
                {/* ⚠️ The active state still fills brand — only the black stroke goes. */}
                <Tag className={cn(ICON_SIZE.plate, quickOffer !== null ? 'fill-brand' : 'fill-none')} />
              </IconButton>
            </Tooltip>
          )}
          {quickOffer === null && canLocate && (
            <Tooltip content={tr('Show on map', 'Xem trên bản đồ')} side="top">
              <IconButton
                size="sm"
                variant="overlay"
                tapTarget={false}
                aria-label={tr('Show on map', 'Xem trên bản đồ')}
                onClick={(e) => { e.stopPropagation(); locate(listing) }}
                className="pointer-events-auto translate-x-3 opacity-0 starting:translate-x-3 starting:opacity-0 [transition:translate_200ms_var(--ease-spring-snappy)_150ms,opacity_200ms_var(--ease-spring-snappy)_150ms,scale_160ms_var(--ease-spring-snappy)] hover:scale-110 active:scale-[0.96] group-hover:translate-x-0 group-hover:opacity-100 focus-visible:translate-x-0 focus-visible:opacity-100 focus-visible:[transition:none] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                <MapPin className={cn(ICON_SIZE.plate, 'fill-none')} />
              </IconButton>
            </Tooltip>
          )}
          {/* ⚠️ FOURTH AND OUTERMOST, AND IT RENDERS FOR NOBODY BUT THE SELLER WHO OWNS THIS LISTING.
              The row is `flex-row-reverse`, so the LAST child lays out furthest from the heart —
              which is where an owner-only action belongs: it never displaces chat, offer or locate,
              and for the ~everyone who does not own the listing the row is unchanged, same three
              glyphs at the same three positions.
              `delay-200` continues the existing stagger (chat 0, offer 0, locate 150) so it fans out
              last rather than arriving with the group.
              Owner, 2026-08-14: "when they see their own products ... add there as 4th one to edit". */}
          <OwnerEditButton
            listingId={listing.id}
            sellerId={listing.sellerId}
            compact
            dense
            className="pointer-events-auto translate-x-3 opacity-0 starting:translate-x-3 starting:opacity-0 [transition:translate_200ms_var(--ease-spring-snappy)_200ms,opacity_200ms_var(--ease-spring-snappy)_200ms,scale_160ms_var(--ease-spring-snappy)] hover:scale-110 active:scale-[0.96] group-hover:translate-x-0 group-hover:opacity-100 focus-visible:translate-x-0 focus-visible:opacity-100 focus-visible:[transition:none] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          />
        </span>}

        {/* Save (Heart) — pinned top-right on EVERY platform (the only control left on the
            photo). GHOST, not overlay: the heart's shadow lives on the icon itself at 0.5
            alpha (softer than overlay's 0.55 on the box), and its saved/unsaved fill is on
            the <Heart> child — so the primitive contributes only the shell. The mobile
            Chat/Offer/Map glyphs that used to stack down this edge now live in the card body
            (a quiet native action row); desktop keeps its on-hover unfurl above. */}
        <CardSaveButton listingId={listing.id} wide={wide} />

        {/* Offer slide — ONE edge-to-edge bar for BOTH mobile + desktop (was a
            cramped inline panel on desktop that squeezed the amount on narrow cards).
            Tapping/clicking anywhere outside it closes the slider. */}
        {quickOffer !== null && (
          <span
            aria-hidden
            onClick={(e) => { e.stopPropagation(); setQuickOffer(null) }}
            className="absolute inset-0 z-10"
          />
        )}
        {quickOffer !== null && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="absolute inset-x-1 top-1/2 z-20 flex -translate-y-1/2 flex-col gap-1.5 rounded-xl bg-popover/95 p-2 shadow-pop material backdrop-blur-[2px] animate-in slide-in-from-right-2 fade-in duration-150 ease-out"
          >
            <div className="flex items-center gap-2">
              <span className="shrink-0 text-2xs font-bold tabular-nums text-foreground">−{quickOffer}%</span>
              <Slider
                min={5} max={50} step={1}
                value={quickOffer}
                onChange={setQuickOffer}
                aria-label={tr('Discount', 'Mức giảm')}
                className="min-w-0 flex-1 cursor-pointer"
              />
            </div>
            <Button
              variant="cta"
              size="none"
              type="button"
              onClick={() => quickGo({ offerAmount: Math.round(listing.price * (1 - quickOffer / 100)) })}
              className="w-full gap-1 whitespace-nowrap rounded-lg px-2 py-1.5 text-2xs tabular-nums cursor-pointer"
            >
              {/* Real ArrowRight, not the old '→' text glyph — a literal arrow renders in
                  the font's weight, not the icon system's (same decision in the compact
                  row's CTA — keep the two in lockstep). h-3 beats the :where size-4 rule. */}
              {formatMoneyFull(Math.round(listing.price * (1 - quickOffer / 100)), listing.currency, moneyLocale(lang))}
              <ArrowRight className="h-3 w-3" />
            </Button>
          </div>
        )}

        {/* ⚠️ THE HOVER ARROWS ARE GONE (2026-08-09), replaced by the zones above.
            They were `hidden … group-hover:flex` — `display:none` until the card was hovered, with
            no `focus-visible:` escape hatch. A KEYBOARD-ONLY user could therefore never reach them
            and loses nothing here. Stating it precisely, because I first put it too strongly and
            codex was right to push back: they WERE focusable while a pointer rested on the card,
            so a mouse-plus-keyboard user could tab to them, and that path does disappear. It is an
            acceptable trade — the same pointer that un-hid the arrows now scans the photos by
            itself, with no clicking or tabbing at all — and the two could not have coexisted
            anyway: the left arrow sat on top of slot 1's zone, so "previous" was unreachable by
            hover while the pointer was over it.
            Everyone still reaches every photo the way they always did: open the card. */}
        {segments > 1 && (
          <>
            {/* Slot indicator. Counts SLOTS, not photos: with nine photos this is four pips, not
                nine. Nine pips would promise a strip that does not exist and shrink each one below
                the point of being countable.
                `max-sm:hidden` (owner, 2026-10-18 — a calmer photo, as on Facebook's grid): a phone card
                is heart + one badge. The swipe still pages the strip, and the fourth slot's "+N photos"
                doorway still says there is more; from sm, where hover-scan lives, the pips stay.
                ⛔ EXCEPT THE WIDE PHONE CARD (owner-approved 2026-11-14, cook r06 rentals-a — it reverses the line above there): a
                366px photo is a gallery on its own, and its pips say so, 12px off its bottom edge, as on Airbnb's results. */}
            <div className={cn('card-pips', wide && !collage ? 'max-sm:bottom-3' : 'max-sm:hidden')}>
              {Array.from({ length: segments }, (_, i) => (
                <span
                  key={i}
                  className={cn(
                    // `pip-edge` (2026-11-19, owner: lighter shadows on cards) replaces `shadow-onmedia`, which had replaced an
                    // inline `0 0 2px rgba(0,0,0,0.4)` halo (2026-08-09): the same edge as a sharp ring, ~91 blurs fewer per home page.
                    // Same legibility job on pale photos — and since the scrims went (2026-10-18) it is the
                    // whole job, see the token — but lit from above like every other shadow in the app, and no raw
                    // colour literal in a `style` prop (design-lint bans those in className; an
                    // rgba() in `style` slipped the rule).
                    // ⚠️ `transition-[width,opacity]`, NOT `transition-all` — name what moves.
                    // The DURATION is deliberately left off: the theme default is what every other
                    // pip-sized tween in the app uses, and a bare perf edit is the wrong place to
                    // change how fast a control feels.
                    // The width tween DOES cost layout (measured: 158 layouts across 8 pip changes
                    // vs 0 for a transform), and it was deliberately kept: every zero-layout
                    // alternative changes the design. `scaleX` squares off the round ends visibly,
                    // and any fixed-width-slot version (cross-fade, clip-path) widens the rail from
                    // 42px to 60px. There is also no jitter to buy back — exactly one pip is ever
                    // 12px, so the rail's total width is already constant. Twenty scoped layouts on
                    // a three-element flex row, during an interaction the user just initiated, is
                    // the cheaper side of that trade.
                    'h-1.5 rounded-full bg-white transition-[width,opacity] pip-edge',
                    i === idx ? 'w-3 opacity-100' : 'w-1.5 opacity-60',
                  )}
                />
              ))}
            </div>
          </>
        )}
      </div>

      {/* Body — the Facebook Marketplace shape (owner, 2026-09-13, with a Marketplace grid as the
          reference: "image price 1 line description … similar format for cleaner view all cards
          across the app including on map view"): PRICE → ONE-LINE TITLE → the info line.
          ⛔ EXCEPT A TEACHER CARD, WHICH LEADS WITH THE NAME (owner, 2026-11-12: "go all" — after a blind A/B, +0.15 GPT /
          +0.39 Opus): NAME (bold, TEACHER_TITLE_LINE) → rate (a step smaller) → PROOF (since 2026-11-12 "build 2": one
          line of self-stated facts, `proofLine`; since 2026-11-15, build 7, one fixed slot — the proof or its empty reserve
          in the same place) → the info line, still untouched. That
          supersedes the 09-13 order FOR TEACHERS ONLY; every other card keeps PRICE → title → info line byte-for-byte. It
          is REAL DOM order, not CSS `order`: a screen reader hears the name first, as the eye sees it. `titleBlock` (built
          above the return) renders in one of the two slots below, never both.
          ⛔ …AND EXCEPT THE GOODS PHONE CARD, WHICH ENDS ON ITS PRICE (owner-approved 2026-11-15 (build 8), cook r08 goods —
          it reverses the 09-13 order there, below sm only): title → info line → PRICE, large and bold at the card's foot.
          Real DOM order too: the price row (`priceRow`, above the return) renders in the shell's place `max-sm:hidden` and
          again after the info line `sm:hidden` — one per width in the box tree and the accessibility tree.
          ⛔ THE INFO LINE IS UNCHANGED, ON PURPOSE (…but on the goods phone card its "Ad" chip moved to the photo, build 8 —
          the chip's note below). A first cut reduced it to the location alone and
          the owner rejected that the same day: "dont alter this info line it should function as
          before not only location" — condition · area · posted-ago · brand·model, the Business glyph
          and the trust/partner chip all stay exactly as documented at the TERTIARY block below.
          What the rework DID remove: the second title line and the "Good price" chip (the market band
          still renders on the PDP). The "≈ $x" approximation stays after the đồng price — owner, same
          day: "approximate price in usd disappeared add it back after d price".
          ⚠️ `px-2 sm:px-0.5` — INSET TEXT ON A PHONE (owner, 2026-10-18, Facebook-spaced grid): the photo now
          sits 4px from the screen edge (LISTING_GRID bleeds out of the 12px page gutter), so text flush
          with it would start 6px in; 8px puts the left column's price, title and info line back on the
          12px gutter the header and section titles use — FB's own inset text. Text width barely moves
          (173px at 390 against 175 before), so the width budgets measured below still hold. From sm the
          grid keeps the gutter and the text stays flush. The skeleton mirrors it.
          ⛔ THE TYPE IS THE REDESIGN'S CARD TEXT BLOCK SINCE 2026-11-14 (owner-approved, cook r05: price 17/22 ink, ≈$ 13
          muted, title 15/20 ink-3 one line, meta 13/18 muted, 10px under the photo, 2px between lines) — the strings live in
          src/lib/card-text.ts, shared with the SEO tile and the skeleton (phone body 76px: 10 + 22 + 2 + 20 + 2 + 2 + 18). */}
      {/* The wide phone card (`wide`, owner-approved 2026-11-14): below `sm` the body is flush with the photo, 12px under it — since
          build 8 (owner-approved 2026-11-15, cook r08 rentals) one column of three lines on every card, price · title · place and
          age, the price row 28px (card-text.ts WIDE_*); it was a two-column grid with the trust slot at the price's end. */}
      {/* The goods phone card (`look`, owner-approved 2026-11-14, cook r06 goods; its order since build 8, owner-approved 2026-11-15,
          cook r08 goods): 10px under the photo, no gap between lines, the title in ink, the info line right under it, the price
          row last at the foot, 6px under the info line in a 28px box (card-text.ts GOODS_*) — 104px (84 with a one-line title). */}
      {/* A teacher card's text keeps the 8px left inset and runs to its photo's right edge on a phone (TEACHER_BODY, owner-approved
          2026-11-15, build 7): 181px for the name. */}
      {/* A home lane's card (`lane`, build 7): flush, 8px under the photo, 4px between lines (card-text.ts LANE_BODY) — a
          teacher card in a lane stays flush with its own rhythm. */}
      <div className={lane ? cn(CARD_BODY, isTeacher ? 'max-sm:px-0' : LANE_BODY) : isTeacher ? cn(CARD_BODY, TEACHER_BODY) : wide ? cn(CARD_BODY, WIDE_BODY) : goods ? cn(CARD_BODY, GOODS_BODY) : look === 'goods' ? cn(CARD_BODY, GOODS_CELL_FLOOR) : CARD_BODY}>
        {/* A teacher card's name comes FIRST (owner, 2026-11-12 — the Body note above). */}
        {isTeacher && titleBlock}
        {/* PRIMARY — price (on a teacher card, the rate under the name). `flex-wrap` so a struck
            "was" price takes its own line, complete, instead of being clipped mid-number beside a
            price that already fills the row.
            ⛔ THE "≈ $" ESTIMATE STAYS ON EVERY WIDTH — owner, 2026-09-13 ("approximate price in usd
            disappeared add it back"). UX program 2 tried hiding it on narrow per-unit rows to keep rents on
            one line (quality-08); that reversed this instruction and was withdrawn at the commit gate
            (2026-10-04). A rent may wrap at its unit; two truthful lines beat a hidden estimate.
            ⛔ NO `data-fab-avoid` ON THIS ROW: it is full width, and fab-clearance.ts reads an obstacle
            ≥ min(60% of the viewport, 240px) as a BAR — on a tablet or desktop row the support cluster
            would RISE instead of fading, the hop the 09-25 yield model removed. The figures carry it
            instead (`fabAvoid` on each <Price>; see price.tsx). */}
        {goods ? priceRow(cn(PRICE_ROW, 'max-sm:hidden')) : priceRow(cn(PRICE_ROW, wide && WIDE_PRICE_ROW))}

        {/* ⛔ NO SLOT AFTER THE WIDE CARD'S PRICE ANY MORE (owner-approved 2026-11-15 (build 8), cook r08 rentals — it reverses the
            r06/r07 `data-trust-slot`, "empty, it still holds the 36px row"): the text block is price · title · place and age on
            every card, the price row 28px (WIDE_PRICE_ROW).
            ⛔ No trust number comes back here (2026-11-10). */}

        {/* THE PROOF LINE — teacher cards only (owner, 2026-11-12 "build 2"; round-8 A/B test 4). NAME → rate → THIS → the info
            line, which it never touches (09-13). ⛔ Self-stated (no documents are uploaded): no tick, never "verified". 14px in
            ink-2 (owner-approved 2026-11-14, cook r04 teachers).
            ⛔ ONE FIXED SLOT (owner-approved 2026-11-15, build 7 — cook r07 teachers; it reverses cook r04's "THE PROOF LINE'S
            RESERVE AT THE END … a card with nothing to say puts its place right under the rate"): a card with no proof holds the
            same 14/20 line HERE, empty, so the place line sits at the same height on every card of a row — and every teacher card
            is still one height, which the skeleton reserves. In the DOM where it shows (no CSS `order`). aria-hidden; nothing to
            read. ⚠️ THE ESCAPE '\u00a0', NEVER A TYPED CHARACTER: an editor that turns it into a plain space leaves the <p>
            holding collapsible whitespace — 0px tall, and the slot is gone (the teacher-order test pins the code point).
            Not inside `titleBlock`: on a teacher card that is the name slot, BEFORE the rate. */}
        {isTeacher && (teacherLine.length
          ? <p data-teacher-proof="" className={TEACHER_PROOF}>{teacherLine.map((t) => <span key={t} className="max-w-full truncate whitespace-pre">{t}</span>)}</p>
          : <p data-teacher-proof-reserve="" aria-hidden className="text-sm">{'\u00a0'}</p>)}

        {/* SECONDARY on every card but a teacher's — the one-line title and its hidden full title (`titleBlock`, above
            the return, where its notes live). */}
        {!isTeacher && titleBlock}

        {/* TERTIARY — one subdued metadata line: condition · area · posted-ago · brand/model
            truncate on the left; business + trust cluster (shrink-0) on the right. Everything on
            the left shares ONE truncating span so the row can never wrap, and the last two facts
            are `sm:`-only (see the measurement below). Business is an icon-only store glyph
            (role=img so AT still announces it) to keep the row from wrapping on a narrow card. The
            "N contacted" demand count moved to the PDP — one fewer shrink-0 item keeps this line
            from overflowing on a 2-col mobile card, and reads cleaner. */}
        {/* 2026-11-07 audit: body ink from lg — at desk distance the 14px grey line (place, freshness, brand) read as fine
            print. A phone keeps the tertiary grey its measured two-fact budget was set in; no fact moves.
            ⛔ The meta role below lg since 2026-11-14 (owner-approved, cook r05: "meta --t-meta muted"): 13/18 muted, 2px
            above (CARD_META; it was 12px ink-4 under 4px). The facts and their order are untouched; at 13px the truncating
            span ellipsises a little sooner — the city tail, as before (D-TYPE below). */}
        {/* A teacher's info line is TOP-ALIGNED, under the rate or the proof with the body's 2px (owner-approved 2026-11-14, cook
            r04 teachers): one line per fact, so a row's names, rates and places line up and none floats to the foot.
            A home lane's info line drops its own 2px on a phone: the lane body's 4px is the space above it (LANE_META, build 7). */}
        {/* The goods phone card's info line sits right under its title (GOODS_CARD_META, build 8): its price row takes the foot. */}
        <div className={isTeacher ? cn('flex items-center gap-1.5', CARD_META, 'pt-0') : wide ? cn('mt-auto flex items-center gap-1.5', CARD_META, WIDE_META) : lane ? cn('mt-auto flex items-center gap-1.5', CARD_META, LANE_META) : goods ? cn('mt-auto flex items-center gap-1.5', CARD_META, GOODS_CARD_META) : `mt-auto flex items-center gap-1.5 ${CARD_META}`}>
          <span className={cn('min-w-0 flex-1 truncate', lane && 'max-sm:flex-initial', goods ? 'flex h-4.5 flex-wrap lg:h-5' : !lane && !isTeacher && !wide && 'sm:flex sm:h-4.5 sm:flex-wrap lg:h-5', wide && 'flex h-5 flex-wrap sm:h-4.5 lg:h-5')}>
            {/* condition leads the line (owner, 2026-07-23) — the fastest signal a buyer scans
                for. Stored values are the two facet buckets 'new'/'used'; anything else shows
                as-is, and null (services/jobs, where condition is meaningless) drops out. */}
            {/* ⚠️ THE RELATIVE TIME AND THE BRAND/MODEL TERM SHARE ONE `sm:`-ONLY SPAN, BECAUSE A
                PHONE CARD HAS ROOM FOR EXACTLY TWO FACTS. The brand was dropped below `sm` first,
                for this reason: at the feed's two-column phone width the card is ~179px and this
                line is 11px, so condition + ward + brand·model truncated on essentially EVERY
                card ("Used · Ấp 43 · Samso…", "New · Tân Nhựt · Paris…"). A line that always ends
                in an ellipsis is not three facts, it is two facts and a smudge — and the smudge
                lands on the term the buyer can least act on, because brand is already visible in
                the title and available as a filter.
                MEASURED on the real feed before adding the time, at 390px: card 179px, this row
                175px, and after the trust chip (45px) + gap the truncating span gets 124px — 104px
                when the Business glyph renders. At 11px the Vietnamese lead "Đã dùng · Bình Thạnh"
                is ALREADY 108.4px, and the shortest possible VI relative time adds 55.1px
                (" · vừa xong"); the common " · 3 ngày trước" adds 71.1px. So a third fact does not
                fit at ANY phone width — it renders as the ward plus a fragment of the time
                ("… · 3 ngà"), i.e. the same smudge, on the signal the spec actually asked for.
                ⚠️ THAT MEASUREMENT IS ALSO WHY THIS ROW STAYS AT `text-2xs` (11px) AND WAS NOT
                RAISED TO 12px: at 12px the same VI lead is 118.3px against a 124px budget, so a
                business seller's card (104px) would begin truncating with no new content at all.
                The width has to be bought first — one fewer fact, or shorter VI time strings in
                timeAgo() — not borrowed against.
                ⚠️ OVERRULED ON PHONES, KNOWINGLY (D-TYPE, owner 2026-09-30, "do what's recommended"):
                below `sm` this row is now `text-xs` (12px) for legibility; `sm:` and up stay 11px,
                where the row carries four facts. Measured on the dev feed (EN = VI counts): rows
                still never wrap (0 at 360/390), but truncation rises — home 390 from 4 to 21 of 28
                rows, /c/rentals 390 from 19 to 27 of 48, 360 unchanged ±1 (already 22/28). The
                clipped part is the city tail (", Hồ Chí Minh"), not the ward. Buying the width
                back (a shorter HCMC location string) is the follow-up, not a revert.
                ORDER: the time sits immediately after the area ("area · relative time") and BEFORE
                brand/model, so when the line does overflow at sm/md the ellipsis eats the brand
                first — it is repeated in the title above — rather than the freshness signal, which
                appears nowhere else on the card. That ordering is doing real work, because `sm:` is
                a VIEWPORT query and this card is also used in rails, which are narrower than the
                grid at the same width: measured at 768px, a rail card is 229px but leaves this span
                only 154px and 6 of 9 rows truncate — and they truncated BEFORE the time existed
                too (~187px needed without it). The overflow is pre-existing; what this ordering
                decides is which fact survives it.
                ⛔ TWO FACTS IS REVERSED ON TWO PHONE CARDS, each owner-approved: the wide rental card (2026-11-14, cook r06) and
                the goods card's TIME (owner-approved 2026-11-15 (build 7), cook r07 goods) — the notes at the span below. */}
            {/* ⚠️ EVERY SEPARATOR IS CONDITIONAL ON WHAT PRECEDES IT, NEVER A LITERAL. A first
                version emitted `{' · '}` inside the brand span, which strands a LEADING middot
                the moment the left side is empty — and the left side is empty exactly where the
                comment above says it can be: services and jobs, which have no condition, and rows
                with no ward. Those listings would have rendered "· Foo" at every width. A reviewer
                caught it. The rule survives the time being inserted: the sm-only span opens with a
                middot only when `lead` is non-empty, and the brand's own middot is safe
                unconditionally ONLY because the time is inside the same span and always renders.
                ⚠️ THAT LAST CLAIM IS LOAD-BEARING, SO HERE IS ITS PROOF rather than an assertion —
                two reviewers read `card-badges.tsx`'s defensive `!!listing.postedAt` as evidence
                the field is nullable, and it is not: `Listing.postedAt` is `DateTime
                @default(now())` (NOT NULL) in schema.prisma, and serialize.ts projects it as
                `l.postedAt.toISOString()`, which would throw long before a card rendered. Move the
                time out of this span, or make it conditional, and the brand's middot has to become
                conditional in the same edit. */}
            {(() => {
              // A job's type is the LAST fact each width shows (2026-11-07 audit; moved off the head the same day, review r31):
              // after the place on a phone, "HCM · Full-time", and after the time from sm, "HCM · 2d ago · Full-time". It is
              // the newest fact on this line, so it is the one the ellipsis takes. At the head it cut the facts this line was
              // measured for (Open Runde, 12px): "Toàn thời gian · " is ≈90px, all of an employer's own job's span at 320px
              // (its trust chip shows), so the place was gone; and "Toàn thời gian · TP.HCM · 14 ngày trước" is ≈220px against
              // a 3-column card's 188px at 640, so the freshness was cut. Every other card's line is exactly as before.
              // Goods: the ward alone, without the old name in brackets ("An Khanh (Thao Dien)"): the time then fits; the listing page keeps both.
              const lead = [conditionLabel, isGoodsCategory(listing.category?.slug) ? displayLocation?.replace(/\s*\([^)]*\)$/u, '') : displayLocation].filter(Boolean)
              // ⛔ No brand or model after the time (blind test of 25 Dec 2026): the title says it, and the ellipsis cut it on almost every card ("2d ago ·…").
              return (
                <>
                  {/* The goods phone card: a time that does not fit wraps out of the one-line box whole, never "An Khanh ·…" (25 Dec 2026). */}
                  {lane || isTeacher ? lead.join(' · ') : <span className="max-w-full truncate">{lead.join(' · ')}</span>}
                  {jobTypeText && <span className="sm:hidden">{lead.length > 0 ? ' · ' : ''}{jobTypeText}</span>}
                  {/* ⛔ …AND THE WIDE PHONE CARD SHOWS IT (owner-approved 2026-11-14, cook r06 rentals-a — it reverses "A PHONE CARD HAS
                      ROOM FOR EXACTLY TWO FACTS" there): at 366px the line has the room the 189px card did not, so it reads
                      "place · 1d ago", the freshness the desktop card already shows.
                      ⛔ …AND SO DOES THE GOODS PHONE CARD, ITS TIME ONLY (owner-approved 2026-11-15 (build 7), cook r07 goods — it reverses
                      "A PHONE CARD HAS ROOM FOR EXACTLY TWO FACTS" on the 189px goods card, `look`): "Used · HCM · 2h ago". The
                      measurement above was 11-12px type in a 124px span; at the meta role (13px) the English line is ~127px of the
                      span's 136 beside an Ad chip. The brand/model tail stays off the phone (`max-sm:hidden` — out of the box tree
                      and the accessibility tree there, not shrunk to nothing): it repeats the title. Where a Vietnamese line does
                      not fit ("Đã dùng · TP.HCM · 2 giờ trước", 190px), the span's ellipsis takes the end of the time, as it takes
                      the city tail today: never a wrap, the card keeps its one-line body. Since build 8 the "Ad" chip is on the
                      photo below sm, so the span has the line's whole 173px. */}
                  <span className={cn('hidden sm:inline', (wide || goods) && 'max-sm:inline', !lane && !isTeacher && 'whitespace-pre')}>
                    {/* The time is in the first paint: relative-time.tsx is what keeps a stale label on this cached page from a hydration error.
                        ⚠️ A separator belongs to the thing it separates: " · " before the time only if a lead precedes it, or a card without one
                        starts with a dangling middot, baked into the HTML for Googlebot and no-JS visitors. */}
                    {lead.length > 0 ? ' · ' : ''}
                    <PostedAgo iso={listing.postedAt} inHtml={clockInHtml} />
                    {jobTypeText ? ` · ${jobTypeText}` : ''}
                  </span>
                </>
              )
            })()}
          </span>
          {/* ⚠️ THE GLYPH IS GONE, THE NAME MUST NOT BE. The seal was removed in favour of the
              gold ring on the image above (owner, 2026-08-11). A ring cannot be announced and
              cannot be seen as gold by every reader, so the status stays here as text — and
              this row is the only place on a feed card where it can live. Partner still
              outranks and suppresses the plain Business glyph, exactly as before.
              ⛔ EXCEPT THE WIDE PHONE CARD (owner-approved 2026-11-15 (build 7), cook r07 rentals — it reverses this note there):
              below `sm` the mark is back on the photo, as the white "Official partner" plate (`photoPartner`, the photo above),
              seen and announced, so this name and the shield below step down there (display:none — one "Official partner" in
              the accessibility tree per width). From `sm`, and on every other card, this row carries it as before. */}
          {/* ⚠️ THE LEADING SPACE IS INSIDE THE sr-only SPAN (2026-11-17): the span is clipped, so it paints nothing, but a text
              extractor reads it — without it every partner card said "6h agoOfficial partner" to AI crawlers and the AEO checker
              (its top "keyword" was "agoofficial"). A space between the two spans instead could widen this measured line. */}
          {listing.seller.officialPartner ? (
            <span className={cn('sr-only', photoPartner && 'max-sm:hidden')}>{' '}{tr('Official partner', 'Đối tác chính thức')}</span>
          ) : listing.seller.isBusiness && (
            /* ⛔ SAID, NOT DRAWN, AT EVERY WIDTH (lap 3, 26 Dec 2026): five of six blind desktop judgements could not read the small grey
               building. The note below is why a phone never drew it.
               ⚠️ `hidden sm:inline-flex` — THE GLYPH YIELDS ITS WIDTH TO THE FACTS ON THE LEFT
               BELOW sm. Measured on the real feed at 320px and 360px, the truncating span was
               getting 67–87px and the city was being cut mid-word ("New · Hồ C…" — 10 of 52
               characters). This glyph plus its gap is ~20px of that row, and it is the most
               redundant thing in it: the seller's business status is on the PDP and the seller
               page, an official partner suppresses it entirely, and the trust chip beside it is
               the signal a buyer actually scans for.
               ⛔ THE TRUST CHIP IS DELIBERATELY NOT HIDDEN, though it is the bigger 45px. That
               would trade a trust signal away on the surface where most buyers see it, which is a
               product decision and not a typography one. ~20px does not fully fix the line; see
               the measurement in the commit.
               ⛔ `sr-only`, NOT `hidden` — `hidden` is `display:none` and would drop the seller's
               business status out of the ACCESSIBILITY TREE below sm, not just out of view. This
               element exists to be announced (role=img + aria-label); it is the visual 14px glyph
               that the row cannot afford, not the fact. A reviewer caught the first version. */
            <span role="img" title={tr('Business', 'Doanh nghiệp')} aria-label={tr('Business', 'Doanh nghiệp')} className="sr-only" />
          )}
          {/* ⚠️ PARTNER REPLACES TRUST HERE (owner, 2026-08-13). An official partner shows the gold
              partner badge INSTEAD of a trust score — the partner claim is the stronger of the two
              and showing both spends two chips on one point. Same swap in seller-card,
              pdp-shop-link and compact-listing-row, so a partner reads identically everywhere. */}
          {/* Mini chip (glyph + number) — display only; the card itself is the button. */}
          {/* ⛔ NO TRUST CHIP ON A REFERENCE LISTING — a portal import (Chợ Tốt, Batdongsan, Rever…)
              or a linked job. eno.vn never rated the source: its storefront's 100 is the ranking
              default every import seller starts at, not the /trust "Trusted" tier the chip reads as.
              This was the linked-jobs rule (same as pdp-shop-link's) and it now covers every id in
              src/lib/import-sellers.ts, jobs boards included — so the job clause folded into it. The
              number itself is untouched: rankScore still reads it (whole-app audit, 2026-09-23). */}
          {/* ⛔ …AND NONE FOR AN UNRATED STOREFRONT (no owner, not a partner — owner, 2026-10-01): one rule
              for every card surface, src/lib/linked-seller.ts cardHidesTrust, which keeps the two above. */}
          {/* "Quảng cáo / Ad" — a COMMISSION-BEARING outbound listing (owner, 2026-10-01: ad labelling).
              `isSponsored` is the AccessTrade-link subset of the partner rows (src/lib/affiliate-commission.ts),
              so a linked rental, a vehicle-hire reference or a linked job — which pay nothing — never carry
              it. It takes the trust chip's slot — every such row sits on an importer-created storefront with
              no owner, which shows no trust chip — so the row spends ~10-20px more than the 45px chip did
              (wider in Vietnamese), taken from the truncating span on the left, never a wrap. */}
          {/* ⛔ A listing page shelf's card (`look="tile"`, owner-approved 2026-11-15 (build 7), cook r07 "item"): below sm the
              same disclosure as a plain label, 700 13 muted — no chip — on every sponsored card still. */}
          {/* ⛔ THE GOODS PHONE CARD'S IS ON THE PHOTO (owner-approved 2026-11-15 (build 8), cook r08 goods — the `look` prop's note):
              below sm this chip steps down (`max-sm:hidden`, display:none — out of the accessibility tree there) and the photo's
              bottom-left plate says it (CardStatusChips `ad`), so the line keeps its width for the time; from sm it is this chip. */}
          {listing.isSponsored && <UiBadge variant="neutral" size="sm" data-ad-marker="" className={cn('shrink-0', tileLook && AD_LABEL_PLAIN, goods && 'max-sm:hidden')}>{tr('Ad', 'Quảng cáo')}</UiBadge>}
          {/* ⚠️ AD WINS THE SLOT OVER THE PARTNER PLATE (2026-10-01). A sponsored row on a partner storefront
              would put two chips in a meta row that already truncates at 320px; the ad label is the disclosure
              the law asks for, the plate is not. The badge stays on the PDP and storefront, the sr-only name
              above still announces it, and neither branch brings the trust chip back (partner replaces trust). */}
          {/* ⛔ NO TRUST NUMBER ON A BROWSE SURFACE (owner, 2026-11-10: "1-6 1 by one go", item 4 of the decision scorecard). The
              mini chip was a grey shield and "75" or "65" on almost every tile, list row and map card, with no word and no
              scale: both blind judges read it as one more thing to decode per listing and, beside a person's face, as a
              poor grade (A/B against today's tiles: codex 6.87 to 7.04, Fable 7.13 to 7.41). The worded marks stay where
              they were (Official partner, a teacher's Identity verified, the Ad label); the number stays on the listing
              page and the seller's page, which have room to say what it measures (pdp-shop-link, seller-card, /trust).
              src/lib/linked-seller.ts cardHidesTrust is no longer asked here.
              ⛔ …EXCEPT INSIDE THE PARTNER'S OWN SHOP (owner, 2026-11-16 — hub Q21b; it reverses item 4's "the worded marks stay"
              there only): no shield on a card in its own storefront's grid (`ownShop` → `partnerMark`); the header's says it once.
              The sr-only name above still announces it. */}
          {/* Below `sm` a wide card's partner mark is the plate on the photo (`photoPartner`). The badge applies `className` to
              its inner plate, not to its role="img" root, so a class there left a 0x0 "Official partner" in the accessibility tree
              beside the plate's (two announcements): the wrapper takes the whole badge out below `sm`, display:contents above. */}
          {partnerMark && (photoPartner
            ? <span className="contents max-sm:hidden"><PartnerBadge asLink={false} className="shrink-0" /></span>
            : <PartnerBadge asLink={false} className="shrink-0" />)}
        </div>
        {/* ⛔ THE GOODS PHONE CARD ENDS ON ITS PRICE (owner-approved 2026-11-15 (build 8), cook r08 goods — the Body note above): the
            phone's copy of the price row, at the card's foot (`mt-auto`), 6px under the info line, its own box 28px (card-text.ts
            GOODS_PRICE_ROW); the shell's copy above is `max-sm:hidden`. */}
        {goods && priceRow(cn(PRICE_ROW, GOODS_PRICE_ROW, 'sm:hidden'))}
      </div>
    </div>
  )
}

// Memoized: the homepage/explorer feed re-renders on every map hover/focus state
// change. With stable `onOpen`/`onLocate` callbacks from the parent (useCallback),
// memo lets unaffected cards skip re-render — kills the map-hover re-render storm
// across a long grid. Favorite/language changes still flow via context.
/**
 * ⛔ WHAT A PROVIDER CHANGES RE-RENDERS ONLY WHAT SHOWS IT (speed audit, 2026-11-03). The card body used to read auth and favourites itself, so each
 * of those settling after hydration re-rendered every card on the page, in full, inside the longest task of the load. Auth is read at the click
 * (nothing a card draws depends on it), and the heart and the saved count read favourites in these leaves.
 */
type AuthValue = ReturnType<typeof useAuth>
/** The `pc:` variant (globals.css). */
const PC_QUERY = '(min-width: 64rem) and (pointer: fine)'
function AuthAtClick({ into }: { into: RefObject<AuthValue | null> }) {
  const auth = useAuth()
  // Layout effect: written in the commit that mounts the bar, so no click on the bar can come before it. Never rendered on the server (`quickBar` starts false).
  useLayoutEffect(() => { into.current = auth }, [into, auth])
  return null
}

/** The bottom-left status chips: a video indicator (so mobile, which has no hover, still knows there's a clip) + social proof "N saved" (≥3).
 *  ⛔ White `.photo-badge` pills, ink, since 2026-11-14 (owner-approved, cook r05: "over a photo: only white plates … 26 tall
 *  badges 700 13"); they were `bg-foreground/70` chips. Their glyphs stay at the 12px micro step. */
function CardStatusChips({ listing, wide = false, lane = false, ad = false }: {
  listing: SerializedListingCard
  wide?: boolean
  /** A home lane's card: none on a phone (build 7). */
  lane?: boolean
  /** The goods phone card's "Ad" plate, first in the row below sm (build 8 — the card's `look` note); the info line's chip from sm. */
  ad?: boolean
}) {
  const { lang, tr } = useLanguage()
  const { savedDelta } = useFavoriteMarks()
  // Base savedCount (real, server-side) + this session's own toggle, floored at 0.
  const savedTotal = Math.max(0, listing.savedCount + savedDelta(listing.id))
  const chips = !!listing.video || savedTotal >= 3
  return (
    <>
        {(chips || ad) && (
          // With the Ad plate alone the row is a phone's only (`sm:hidden`): from sm the info line carries the disclosure.
          <span className={cn('pointer-events-none absolute left-2 bottom-2 z-10 flex items-center gap-1.5', wide && 'max-sm:bottom-3 max-sm:left-3', lane && 'max-sm:hidden', !chips && 'sm:hidden')}>
            {/* "Quảng cáo / Ad" (owner, 2026-10-01: ad labelling) as the photo's white plate below sm — the shell's 26px `.photo-badge`,
                700 13 ink. Its own words, no title: it is read in place, before the video and saved plates. */}
            {ad && <span data-ad-marker="" className="photo-badge sm:hidden">{tr('Ad', 'Quảng cáo')}</span>}
            {listing.video && (
              <span title={tr('Has a video', 'Có video')} className="photo-badge">
                {/* Filled micro-mark (icon-language §2 spirit: a 2-weight line vanishes at
                    this size inside a filled chip) at the ladder's 12px micro step. */}
                <Play className="h-3 w-3 fill-current" />
              </span>
            )}
            {/* base savedCount persists server-side (real saves); savedDelta adds this
                session's own toggle so it moves the moment the heart is tapped. */}
            {savedTotal >= 3 && (
              <span title={tr('people saved this', 'người đã lưu tin này')} className="photo-badge">
                <Heart className="h-3 w-3 fill-current" /> {new Intl.NumberFormat(moneyLocale(lang) === 'vi' ? 'vi-VN' : 'en-US').format(savedTotal)}
              </span>
            )}
          </span>
        )}
    </>
  )
}

function CardSaveButton({ listingId, wide = false }: { listingId: string; wide?: boolean }) {
  const { tr } = useLanguage()
  const { isFavorite, toggle } = useFavoriteMarks()
  const favorited = isFavorite(listingId)
  // One-shot heart-burst: set ONLY when the user saves (not on unsave, and not on hydrate). Cleared on animationend so it can fire again.
  const [burst, setBurst] = useState(false)
  return (
        <IconButton
          size="sm"
          variant="overlay"
          // ⚠️ THE NAME IS CONSTANT ON PURPOSE — `aria-pressed` is what reports the state, and a
          // toggle button whose NAME also flips says the same thing twice, in contradictory
          // words: "Remove favorite" + pressed announces as though REMOVAL were the active state,
          // when what is active is the save. (ARIA APG, Button-Toggle: the label does not change
          // when the state does.) The pair to read is "Save listing, pressed".
          aria-label={tr('Save listing', 'Lưu tin')}
          aria-pressed={favorited}
          onClick={(e) => { e.stopPropagation(); if (!favorited) setBurst(true); toggle(listingId) }}
          // The wide phone card (owner-approved 2026-11-14, cook r06 rentals-a): a 44px box, its plate 36px (a 24px glyph on the
          // media box's `plate-lg` 6px), 12px from the big photo's edge.
          className={cn('absolute right-2 top-2 z-10 transition-transform hover:scale-110 active:scale-[0.96]', wide && 'max-sm:size-11')}
        >
          {/* Icon-only on the white photo plate (overlay variant), ink outline; solid red when saved (icon-language §5
              user-state); heart-pop on save. ICON_SIZE.plate (18px, 2026-11-14), the same as the quick-action glyphs, so
              the whole photo-overlay cluster shares ONE optical size on the media box's `plate-lg` 30px plates. */}
          <span onAnimationEnd={(e) => { if (e.animationName === 'heart-pop') setBurst(false) }} className={cn('inline-flex', burst && 'animate-heart-pop')}>
            {/* ⚠️ SAVED = RED (owner, 2026-08-13: "clicking on heart on products make it red similar to notif message
                counter red"). It was --destructive, the counter badge's token; since 2026-11-14 it is `text-saved` #d92d4a
                (owner-approved, cook r05: "Red #d92d4a only for a saved heart"), 4.75:1 on the white plate in BOTH themes —
                the dark --destructive #f7737b would be ~2.5:1 there. It was `fill-brand text-white` before 08-13.
                ⚠️ THE COLOUR HAS TO RIDE ON `text-*`, NOT `fill-*`, AND THAT IS WHY THE OLD PAIR
                LOOKED IDENTICAL IN BOTH STATES. These glyphs are generated with `fill="currentColor"`
                on each <path>, and a presentation attribute on the path beats a `fill:` inherited
                from the <svg> — so `fill-brand` never reached the ink and both states painted
                `text-white`. Setting `color` is what the paths actually follow. `fill-current` is
                kept so the shape stays solid rather than falling back to the unset default. */}
            {/* ⛔ `fill-none`, NOT `fill-black/25`. The translucent black interior made the heart a
                grey blob beside the chat and pin glyphs, which are unfilled outlines — the owner
                spotted it as "the save icon is different than others". save-listing-button.tsx had
                already reached this conclusion and written it down: a filled interior fights the
                outline, and the outline is what carries legibility. All three now share
                icon-shadow-brand so the trio is one treatment. */}
            <Heart className={cn('icon-own-ink transition-colors', ICON_SIZE.plate, wide && 'max-sm:size-6', favorited
              ? 'fill-current text-saved'
              : 'fill-none')} />
          </span>
        </IconButton>
  )
}

export const ListingCard = memo(ListingCardImpl)

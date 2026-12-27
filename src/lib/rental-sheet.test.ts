import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  HOST_BAND, HOST_CARD_SLOT, PAGE_TITLE, SHEET_BAR_APPROX, SHEET_BAR_PRICE, SHEET_CONTACT, SHEET_FACT, SHEET_FACTS, SHEET_HEAD, SHEET_PHOTO,
  SHEET_PLACE, SHEET_PRICE, SHEET_PRICE_ROW, SHEET_ROWS, SHEET_STATS, SHEET_TIER_APPROX, SHEET_TITLE, isRentalSheet, pinsRentalAction, sheetStatCols,
} from './rental-sheet'

/**
 * ⛔ THE RENTAL SHEET (owner-approved 2026-11-14, cook r05 "rental-c": "after this cook round build all best options and deploy";
 * reworked owner-approved 2026-11-15 (build 7), cook r07 "rental": the price as the display, the head's facts split, the host
 * row, Costs then Location, the pinned tier).
 * The predicate, the "below md only" contract of its classes, and the DOM moves in page.tsx it needs (read as source, like the
 * other contracts in (pdp)/: the page is a server component with a database behind it). What the components render is pinned
 * in their own suites (pdp-shop-link, rental-facts, listing-gallery.sheet, listing-detail-map, pdp-action-bar, price, the
 * protections row).
 */
const PAGE = readFileSync(join(process.cwd(), 'src/app/[lang]/listings/[id]/(pdp)/page.tsx'), 'utf8')
const words = (c: string) => c.split(/\s+/).filter(Boolean)

describe('isRentalSheet — every rentals listing that is a place, with a photo', () => {
  const base = { noGallery: false, categorySlug: 'rentals', listingType: 'rent' }
  it.each(['apartment-rental', 'house-rental', 'room-rental', 'office-rental', 'homestay-serviced', 'hotel-short-stay', null])('%s → the sheet', (sub) => {
    expect(isRentalSheet({ ...base, subcategorySlug: sub })).toBe(true)
  })
  it.each(['motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'])('vehicle hire (%s) → not the sheet (the item page)', (sub) => {
    expect(isRentalSheet({ ...base, subcategorySlug: sub })).toBe(false)
  })
  it('not without a gallery, never a job, never another category', () => {
    expect(isRentalSheet({ ...base, subcategorySlug: 'apartment-rental', noGallery: true })).toBe(false)
    expect(isRentalSheet({ ...base, subcategorySlug: 'apartment-rental', listingType: 'job' })).toBe(false)
    for (const categorySlug of ['electronics', 'vehicles', 'jobs', 'services', 'home']) expect(isRentalSheet({ ...base, categorySlug, subcategorySlug: null })).toBe(false)
  })
  it('the page decides it once, on the server, from the listing alone', () => {
    expect(PAGE.match(/isRentalSheet\(/g)).toHaveLength(1)
    expect(PAGE).toContain('const rentalSheet = isRentalSheet({ noGallery, categorySlug: rawListing.category.slug, subcategorySlug: rawListing.subcategorySlug, listingType: listing.listingType })')
  })
})

describe('pinsRentalAction — the tier only where #contact is Chat now and its one line', () => {
  const chat = { rentalSheet: true, affiliate: false, price: 3_800_000, negotiable: false, visa: false, iosHide: false, tripDesk: false }
  // Since 2026-11-25 (the renters' availability check removed) a member's home pins like a partner's.
  it('a fixed-price room pins; so does an unpriced one', () => {
    expect(pinsRentalAction(chat)).toBe(true)
    expect(pinsRentalAction({ ...chat, price: 0, negotiable: true })).toBe(true)
  })
  it('never with a second control: the offer panel, a partner link and its source line', () => {
    expect(pinsRentalAction({ ...chat, negotiable: true })).toBe(false)
    expect(pinsRentalAction({ ...chat, affiliate: true })).toBe(false)
  })
  it('never off the sheet, on an e-visa page, iOS-hidden or on the trip desk', () => {
    expect(pinsRentalAction({ ...chat, rentalSheet: false })).toBe(false)
    expect(pinsRentalAction({ ...chat, visa: true })).toBe(false)
    expect(pinsRentalAction({ ...chat, iosHide: true })).toBe(false)
    expect(pinsRentalAction({ ...chat, tripDesk: true })).toBe(false)
  })
  it('the page ORs it with the goods sheet\'s pinsAction, from the same facts, once', () => {
    expect(PAGE.match(/pinsRentalAction\(/g)).toHaveLength(1)
    expect(PAGE).toMatch(/\}\) \|\| pinsRentalAction\(\{\n\s*rentalSheet,\n\s*affiliate: !!affiliateUrl,/)
  })
})

describe('below md only — from md the page paints as before', () => {
  // ⛔ The full column since 2026-12-20 (owner-approved, the 10/10 hub's question 44 — it reverses build 7's 312px measure).
  it('the H1: the section role below md on the column\'s FULL width (no measure, never clamped), and from md exactly what every other page paints there', () => {
    // PAGE_TITLE at md+: 24px (sm:text-2xl), leading-tight, bold, foreground, no tracking.
    expect(words(SHEET_TITLE)).toEqual(expect.arrayContaining(['text-t-h2', 'font-bold', 'text-foreground', '[overflow-wrap:anywhere]', 'max-md:text-pretty', 'md:text-2xl', 'md:leading-tight', 'md:tracking-normal']))
    expect(SHEET_TITLE).not.toMatch(/max-w-|line-clamp|truncate|nowrap/)
    expect(words(PAGE_TITLE)).toEqual(expect.arrayContaining(['sm:text-2xl', 'sm:leading-tight', 'font-bold', 'text-foreground']))
    expect(words(SHEET_TITLE).filter((c) => !c.startsWith('max-md:') && !c.startsWith('md:'))).toEqual(['text-t-h2', 'font-bold', 'text-foreground', '[overflow-wrap:anywhere]'])
  })
  it('the price: the display figure (owner-approved 2026-11-15 (build 7)), 32px at every width since 2026-12-19 (near-miss q41.5); first again from md', () => {
    expect(words(SHEET_PRICE)).toEqual(['text-t-figure'])
    expect(words(SHEET_PRICE_ROW)).toEqual(['max-md:mt-2', 'md:order-first'])
  })
  it('the head\'s phone facts, the place line and the map card: display:none from md, or max-md: only', () => {
    for (const c of [SHEET_FACTS, SHEET_STATS, SHEET_PLACE]) expect(words(c)).toContain('md:hidden')
    expect(words(SHEET_FACTS)).not.toEqual(expect.arrayContaining(['truncate']))
    expect(SHEET_FACTS).not.toMatch(/nowrap|truncate|line-clamp/)
    // ⛔ The ink facts line since 2026-12-20 (owner-approved, the 10/10 hub's question 44 — the grey 14/20 quiet line until then):
    // 15/20 regular in ink, 2px under the price's box; each fact and its dot one box, so it breaks between facts.
    expect(words(SHEET_FACTS)).toEqual(['md:hidden', '-mt-0.5', 'text-t-card', 'font-normal', 'text-foreground', '[overflow-wrap:anywhere]'])
    expect(SHEET_FACTS).not.toMatch(/muted|text-sm/)
    expect(SHEET_FACT).toBe('inline-block')
    expect(words(SHEET_STATS)).toEqual(expect.arrayContaining(['grid', 'border-y', 'border-border', 'py-4']))
    expect([sheetStatCols(2), sheetStatCols(3)]).toEqual(['grid-cols-2', 'grid-cols-3'])
    // The tier's ≈ under the figure: the meta role, its own line (the tier's price is md:hidden whole — ContactComposer).
    expect(words(SHEET_TIER_APPROX)).toEqual(expect.arrayContaining(['block', 'text-t-meta']))
  })
  it('the bar: the ≈ under the figure below md only; from md the same row as `dual="sm"`', () => {
    expect(words(SHEET_BAR_PRICE).filter((c) => !c.startsWith('max-md:'))).toEqual(['text-lg', 'leading-6'])
    for (const c of words(SHEET_BAR_APPROX)) expect(c).toMatch(/^max-md:/)
  })
  it('the rows and the host slot: every class max-md:, or the slot that is display:none from md', () => {
    for (const c of words(SHEET_ROWS)) expect(c).toMatch(/^max-md:/)
    expect(words(SHEET_ROWS)).toEqual(expect.arrayContaining(['max-md:[&>div]:min-h-11', 'max-md:[&>div]:items-center']))
    // ⛔ Before `#contact` since 2026-12-20 (owner-approved, the 10/10 hub's question 44): slot 5, 24px under the head.
    expect(words(HOST_CARD_SLOT)).toEqual(['order-5', 'md:hidden', 'max-md:-mt-2'])
    expect(words(HOST_BAND)).toContain('md:hidden')
    // The approved rhythm: photo 24 title (SHEET_HEAD), seller 16 Chat now (SHEET_CONTACT).
    expect(SHEET_HEAD).toBe('max-md:-mt-2')
    expect(SHEET_CONTACT).toBe('max-md:-mt-4')
  })
  it('the photo: the sheet starts under it on a STRAIGHT line — no rounded lip, no overlap (owner 2026-11-24, hub round 16 Q29)', () => {
    expect(SHEET_PHOTO).toBe('')
    // On the phone gallery's wrapper only, which is md:hidden.
    // (The goods sheet's edge since 2026-11-14, cook r06 "item": GOODS_PHOTO, src/lib/goods-sheet.ts — never both, the two sheets exclude each other.)
    expect(PAGE).toContain("<div data-photo-first=\"\" className={cn('relative order-2 -mx-3 -mt-4 sm:-mx-6 md:hidden', rentalSheet && SHEET_PHOTO, goodsSheet && GOODS_PHOTO)}>")
    const css = readFileSync(join(process.cwd(), 'src/app/globals.css'), 'utf8')
    expect(css).toContain('@utility shadow-sheet { box-shadow: var(--shadow-sheet); }')
    expect(css.match(/--shadow-sheet:/g)).toHaveLength(2) // light and dark
  })
})

describe('page.tsx: DOM order is the phone\'s paint order', () => {
  // A linked job (never the sheet: `isJob` means no gallery) leads with its own role line instead and is pinned in
  // (pdp)/job-phone-order.contract.test.ts (cook r06 jobs, 2026-11-14) — hence `!isJob` on the other pages' branch.
  it('the head: on the sheet the title and the facts line come BEFORE the price row; on every other page after it', () => {
    const block = PAGE.slice(PAGE.indexOf("<div className={cn('order-3 flex flex-col gap-2', goodsSheet && GOODS_HEAD, rentalSheet && SHEET_HEAD)}>"), PAGE.indexOf('{/* 4 — Enforcement caution'))
    const sheetHead = block.indexOf('{rentalSheet && headTitle}')
    const price = block.indexOf("{priceBlock && (\n                <div className={cn('flex flex-col gap-1.5', rentalSheet && SHEET_PRICE_ROW, goodsSheet && GOODS_PRICE_ROW, isJob && JOB_PRICE_ROW)}>")
    const pageHead = block.indexOf('{!rentalSheet && !isJob && headTitle}')
    const quiet = block.indexOf('<p data-sheet-facts="" data-fab-avoid className={SHEET_FACTS}>')
    expect(block).toContain('{sheetLine.length > 0 && (')
    const stats = block.indexOf('<ul data-sheet-stats="" className={cn(SHEET_STATS, sheetStatCols(sheetStats.length))}>')
    expect(sheetHead).toBeGreaterThan(-1)
    expect(price).toBeGreaterThan(sheetHead)
    // Build 7: the quiet line and the row of figures under the price, before every other page's head.
    expect(quiet).toBeGreaterThan(price)
    expect(stats).toBeGreaterThan(quiet)
    expect(pageHead).toBeGreaterThan(stats)
    // The facts line is not drawn below md on the sheet; its facts are each printed once on a phone.
    expect(PAGE).toContain("rentalSheet && 'max-md:hidden', goodsSheet && GOODS_FACTS)}>")
    expect(PAGE).toContain("const sheetQuiet = rentalSheet ? facts.filter((f) => !sheetStatKeys.has(f.key) && !(placeOnMap && f.key === 'place')) : []")
    expect(PAGE).toContain("const placeOnMap = rentalSheet && showMap && facts.some((f) => f.key === 'place')")
    expect(PAGE).toContain('if (sheetStats.length < 2) sheetStats.length = 0')
    expect(PAGE).toContain('{placeOnMap && <p data-sheet-place="" className={SHEET_PLACE}>{placeName}</p>}')
    // One H1 on the page, rendered once on either branch.
    expect(PAGE.match(/<LocalizedTitleHeading /g)).toHaveLength(1)
    expect(PAGE.match(/headTitle\}/g)).toHaveLength(2)
  })

  it('slot 8: on the sheet Details comes first, Description and Amenities go back before it from md (`md:-order-1`)', () => {
    // (The wrapper's linked-job arm, `isJob && …`, is pinned in (pdp)/job-phone-order.contract.test.ts.)
    const open = "<div className={cn('order-8 flex flex-col gap-8', goodsSheet && GOODS_SECTION, (order8PhoneEmpty || (detailsPhoneHidden && !showDescription && !tenantNote && amenities.length === 0 && !(repeatCta && affiliateUrl))) && 'max-md:hidden', isJob && (repeatCta ? 'max-md:order-10' : 'max-md:hidden'))}>"
    expect(PAGE).toContain(open)
    const wrap = PAGE.slice(PAGE.indexOf(open), PAGE.indexOf('{/* 8a — A GoPlus room'))
    const first = wrap.indexOf('{rentalSheet && detailsSection}')
    const desc = wrap.indexOf('<Tr text="Description" />')
    const amen = wrap.indexOf('<RentalAmenities ')
    const last = wrap.indexOf('{!rentalSheet && detailsSection}')
    const cta = wrap.indexOf('<AffiliateCtaRepeat ')
    expect(first).toBeGreaterThan(-1)
    expect(desc).toBeGreaterThan(first)
    expect(amen).toBeGreaterThan(desc)
    expect(last).toBeGreaterThan(amen)
    expect(cta).toBeGreaterThan(last)
    expect(wrap).toContain("rentalSheet && `${SHEET_HEAD_GAP} md:-order-1`")
    expect(wrap).toContain("rentalSheet && 'md:-order-1')}><RentalAmenities items={amenities} sheet={rentalSheet} />")
    expect(PAGE.match(/<h2 className=\{PDP_SECTION_TITLE\}><Tr text="Details" \/><\/h2>/g)).toHaveLength(1)
  })

  // ⛔ Owner-approved 2026-12-20 (the 10/10 hub's question 44): on the sheet the seller row comes BEFORE `#contact` IN THE DOM,
  // so the reading and keyboard order match the paint order; every other page keeps it after `#contact` and the market price.
  it('the phone host row: built once; on the sheet rendered BEFORE #contact in the DOM, elsewhere after #contact and the market price', () => {
    const built = PAGE.indexOf('const phoneHostRow = !isJob ? (')
    expect(built).toBeGreaterThan(0)
    expect(PAGE.slice(built, PAGE.indexOf(') : null', built))).toContain('<div className={rentalSheet ? HOST_CARD_SLOT : goodsSheet ? GOODS_BAND : HOST_BAND}>')
    expect(PAGE.slice(built, PAGE.indexOf(') : null', built))).toContain("variant={rentalSheet ? 'card' : goodsSheet ? 'band' : 'row'}")
    expect(PAGE.match(/<div className=\{rentalSheet \? HOST_CARD_SLOT : goodsSheet \? GOODS_BAND : HOST_BAND\}>/g)).toHaveLength(1)
    // Rendered in exactly one of two places (the JSX lines themselves).
    const sheet = PAGE.search(/^\s*\{rentalSheet && phoneHostRow\}$/m)
    const others = PAGE.search(/^\s*\{!rentalSheet && phoneHostRow\}$/m)
    expect(PAGE.match(/^\s*\{rentalSheet && phoneHostRow\}$/gm)).toHaveLength(1)
    expect(PAGE.match(/^\s*\{!rentalSheet && phoneHostRow\}$/gm)).toHaveLength(1)
    const contact = PAGE.indexOf('<ContactBlock id="contact"')
    // The sheet: after the head and the seller caution, before #contact — DOM order, not CSS order alone.
    expect(sheet).toBeGreaterThan(PAGE.indexOf('{/* 4 — Enforcement caution'))
    expect(sheet).toBeLessThan(contact)
    // Every other page: after #contact and the market price, before Costs.
    expect(others).toBeGreaterThan(contact)
    expect(others).toBeGreaterThan(PAGE.indexOf('data-market-price'))
    expect(others).toBeLessThan(PAGE.indexOf('<RentalCosts '))
    // The slot paints where it sits: before #contact's order-6.
    expect(words(HOST_CARD_SLOT)[0]).toBe('order-5')
    expect(PAGE).toContain("<ContactBlock id=\"contact\" data-pin-action={pinned ? '' : undefined}")
    expect(PAGE).toContain("className={cn('order-6 scroll-mt-24', rentalSheet && !pinned && SHEET_CONTACT, pinned && PIN_TIER)}>")
  })

  // ⛔ The ink facts line (owner-approved 2026-12-20, the 10/10 hub's question 44): bedrooms (where the quiet line held them), then
  // the stored bathrooms, area and furnishing, then the rest of the quiet line — never its "Posted … ago".
  it('the sheet\'s facts line: bedroom fact, stored bathrooms · area · furnishing, then the rest of the quiet line — no date', () => {
    expect(PAGE).toContain("const sheetLine = [\n    ...sheetQuiet.filter((f) => f.key === 'bedrooms'),\n    ...sheetHomeFacts,\n")
    // A free-text condition and the view count leave a line that already holds two of the home's facts (25 Dec 2026).
    expect(PAGE).toContain("...sheetQuiet.filter((f) => f.key !== 'bedrooms' && f.key !== 'posted' && !(sheetHomeFacts.length > 1 && (f.key === 'condition' || f.key === 'views'))),\n  ]")
    const home = PAGE.slice(PAGE.indexOf('const sheetHomeFacts'), PAGE.indexOf('const sheetLine = ['))
    expect(home).toContain('if (rentalSheet && factsLine && factsApply) {')
    const at = (k: string) => home.indexOf(`key: '${k}'`)
    expect(at('bathrooms')).toBeGreaterThan(-1)
    expect(at('area')).toBeGreaterThan(at('bathrooms'))
    expect(at('furnishing')).toBeGreaterThan(at('area'))
    // The stored fields, never the title: the attribute, the areaM2 column, the furnishing facet's own option pair.
    expect(home).toContain('bathroomsOf(listing.attributes)')
    expect(home).toContain('areaOf(rawListing.areaM2)')
    expect(home).toContain('<FacetValue facet={furnishingFacet} value={furnishing} pageLang={pageVariant} />')
    expect(home).not.toMatch(/listing\.title|h1Text/)
    // The md+ facts line still prints "Posted" (the same `facts`); only the phone's sheet line leaves it out.
    expect(PAGE).toContain("if (showPosted) facts.push({ key: 'posted', node: <><span className={goodsSheet ? 'max-md:sr-only' : undefined}><Tr text=\"Posted\" /> </span><PostedAgo iso={listing.postedAt} className=\"max-md:inline-block max-md:min-w-[6.75rem]\" /></> })")
    // One box per fact and its dot (the goods sheet's rule); the seller's free-text condition stays loose.
    expect(PAGE).toContain(": <Fragment key={f.key}><span className={SHEET_FACT}>{f.node}{dot}</span>{dot ? ' ' : null}</Fragment>")
  })

  it('Location is slot 8 below md on the sheet only, its DOM before the description wrapper there (build 7); one map mount; the safety well keeps its one block', () => {
    expect(PAGE).toContain("className={cn(rentalSheet ? 'order-8 md:order-11' : 'order-11', 'space-y-2 scroll-mt-20', goodsSheet ? GOODS_SECTION : sectionLine(rentalSheet), rentalSheet && SHEET_HEAD_GAP, goodsSheet && 'max-md:space-y-3')}")
    expect(PAGE.match(/<ListingDetailMap /g)).toHaveLength(1)
    // Rendered in one of two DOM places (the JSX lines themselves, not the notes that name them).
    expect(PAGE.match(/^\s*\{rentalSheet && locationSection\}$/gm)).toHaveLength(1)
    expect(PAGE.match(/^\s*\{!rentalSheet && locationSection\}$/gm)).toHaveLength(1)
    const sheetLoc = PAGE.search(/^\s*\{rentalSheet && locationSection\}$/m)
    expect(sheetLoc).toBeLessThan(PAGE.indexOf('{/* 8 — Description + Details'))
    expect(PAGE.search(/^\s*\{!rentalSheet && locationSection\}$/m)).toBeGreaterThan(PAGE.indexOf('{sellerInfo && <SellerInfo '))
    // Costs (in the buy box, before the left column in the DOM) comes before it; the host row before Costs.
    expect(PAGE.indexOf('<RentalCosts ')).toBeLessThan(sheetLoc)
    // Owner, 2026-11-24: one map look on every listing page — the rental sheet draws the app's map, not its own card.
    // `ward`: the listing's ward when no hand point places it, so the map draws the ward's area (2026-12-10).
    expect(PAGE).toContain("<ListingDetailMap listings={[listing]} activeDistrict={listing.district || 'all'} approximate={approxArea} ward={mapWard} />")
    expect(PAGE).not.toContain("look={rentalSheet ? 'sheet'")
    expect(PAGE.split('data-safety-block=""').length - 1).toBe(1)
    // (`accent` is the goods sheet's own, build 7 — goods-sheet.test.ts.)
    expect(PAGE).toContain('<ProtectionsRow inline shortLabel={rentalSheet || goodsSheet} accent={goodsSheet} />')
  })

  it('the mirror bar: one Price, compact on the per-unit threshold, the title caption from md on the sheet', () => {
    expect(PAGE).toContain("dual={rentalSheet ? true : 'sm'} className={rentalSheet ? SHEET_BAR_PRICE : 'text-lg leading-6'}")
    expect(PAGE).toContain("titleCaption={rentalSheet ? 'md' : 'always'}")
  })

  it('the pinned tier (build 7): the head\'s price beside Chat now, every digit; the in-flow step only when not pinned', () => {
    expect(PAGE).toContain('barPrice={pinned && rentalSheet ? <Price price={listing.price} currency={listing.currency} priceUnit={listing.priceUnit} listingType={listing.listingType} className={SHEET_TIER_PRICE} unitClassName={SHEET_TIER_UNIT} approxClassName={SHEET_TIER_APPROX} /> : undefined}')
    expect(PAGE).toContain("rentalSheet && !pinned && SHEET_CONTACT, pinned && PIN_TIER)}>")
  })
})

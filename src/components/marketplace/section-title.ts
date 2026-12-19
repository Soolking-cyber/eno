/**
 * THE SECTION HEADING — every home shelf, the home feed heading, category-rails, and since 2026-11-09 the listing page's own
 * sections (Description, Details, Location, a rental's Costs and Amenities, Buyer reviews).
 *
 * ⚠️ ALWAYS ONE STEP ABOVE THE CARD PRICE (D-TYPE, owner 2026-09-30): the card's <Price> is text-base → sm:text-lg, so a
 * text-lg title TIED it from sm up and the shelf read as a list of prices with a caption. text-xl → sm:text-2xl (2026-11-05)
 * keeps 20>16 and 24>18. No skeleton draws this heading (measured layout shift 0 on home and /c/*). Raise the price, raise this.
 * ⛔ EXCEPT A GOODS PHONE (owner-approved 2026-11-14, cook r06 goods — card-text.ts GOODS_SALE_PRICE): there a card's sale price
 * takes the section role itself (22/28, `t-h2`), equal to "More in …", Guides and Other categories — the goods grid's one
 * loud object per card (the card's last line since build 8, owner-approved 2026-11-15, cook r08 goods). Everywhere else the step holds.
 * ⚠️ ONE SIZE ON THE LISTING PAGE TOO (UI climb 2026-11-09, closing docs/design-language.md's open follow-up): its sections
 * hand-typed text-lg → sm:text-xl, so from sm up they sat a step below "More like this" / "More from this seller" on the same
 * page, and Amenities never took the sm step at all.
 *
 * ⛔ A PLAIN MODULE, NOT 'use client' (listing-grid.ts has the same note). The listing page and rental-facts.tsx are server
 * components; from shelf.tsx ('use client') they would receive a client REFERENCE in place of this string and render
 * `class="[object Object]"`. shelf.tsx re-exports it for its client consumers.
 */
/** The heading from `sm` up, with no phone step of its own: LEAD_TITLE (shelf.tsx) adds the display step to it. */
export const SECTION_TITLE_FROM_SM = 'text-xl font-semibold text-foreground sm:text-2xl'
/**
 * ⛔ ONE SECTION SIZE ON A PHONE (owner, 2026-12-19: "do all" — the near-miss audit, hub #r22 / q41.1). Below `sm` a shelf,
 * the home feed heading ("Recommended") and a category rail are the section role, `t-h2` 22/28, which the lanes already were.
 * The bare 20px heading sat two pixels under the lanes on the same home page, and two under a rental's 22px title.
 * From `sm` the 24px step above is unchanged.
 */
export const SECTION_TITLE = `${SECTION_TITLE_FROM_SM} max-sm:text-t-h2`
/**
 * A LISTING PAGE'S OWN SECTIONS (Description, Details, Location, a rental's Costs and Amenities, Buyer reviews, Seller
 * information): the sub-section role below `md` (`t-h3` 17/24, 700), the goods sheet's since 2026-11-14 (cook r06), now on
 * every listing type (owner, 2026-12-19, q41.1): at 20 they sat two pixels under a rental's 22px title. From `md` the shelves'
 * 24px semibold, so a computer is unchanged. The shelves under them ("More like this") keep SECTION_TITLE.
 */
export const PDP_SECTION_TITLE = 'text-t-h3 text-foreground md:text-2xl md:font-semibold'

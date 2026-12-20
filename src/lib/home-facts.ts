/**
 * ⛔ A HOME'S STORED FACTS ON ONE LINE — "2 bedrooms · 2 bathrooms · 70 m²" (owner-approved 2026-12-20, the 10/10 hub's questions 43
 * and 44, blind-judged against live eno.vn: the rentals card +0.51 to +0.66, the rental page +0.34 to +0.41; cook r14b
 * "rentals-c1" and "rental-c2"). Read from the listing's STORED fields only — `attributes.bedrooms` (0 = Studio, '6' the facet's
 * "6+"), `attributes.bathrooms` and the `areaM2` column — never from a title or a description, and never a rewrite of the
 * seller's words.
 *   · THE CARD (listing-card.tsx `wide`, below sm — /c/rentals and the rentals feed): where at least two of the three are stored,
 *     one ink line takes the visible title line's place, at the title line's height. The seller's title stays the card's heading
 *     for assistive tech, the link's name and the photo's alt. serialize.ts projects the facts (`homeFacts`) for a place rental
 *     priced in đồng only, and only for a WHOLE home — an apartment or a house, or a stored studio anywhere — since the hidden
 *     title may be what says "room" or "office" (rental-facts.ts cardHomeFacts), so no other card's payload grows.
 *   · THE RENTAL SHEET (the listing page below md, src/lib/rental-sheet.ts SHEET_FACTS): the ink line under the price — the
 *     bedroom fact, the bathrooms, the area and the furnishing, then what the quiet line held besides its date.
 * The words are the listing page's own: the bedroom pairs it printed already (rental-facts.ts RENTAL_FACT_LABELS takes them from
 * here, so the two can never part), and the bathroom count in the Details row's own word ("Bathrooms" / "Số toilet").
 * ⚠️ A PLAIN, CLIENT-SAFE MODULE WITH NO IMPORTS: <ListingCard> ships on every page, and rental-facts.ts pulls in the taxonomy.
 */

/** An authored label pair — `{ label, labelVi }`, which scripts/gen-ui-strings.mjs harvests for the machine-translated languages
 *  (scripts/glossary-data.json holds the reviewed translations of the bathroom pair). */
export type HomeFactLabel = { label: string; labelVi: string }

export const HOME_FACT_LABELS = {
  // The bedroom count (rental-facts.ts bedroomsOf; batch 89): the facet's own short options ("2 BR" / "2 PN") are filter-chip words.
  studio: { label: 'Studio', labelVi: 'Studio' },
  bedroomOne: { label: '1 bedroom', labelVi: '1 phòng ngủ' },
  bedroomsN: { label: '{n} bedrooms', labelVi: '{n} phòng ngủ' },
  // The bathroom count (bathroomsOf): the Details row's word — "Bathrooms" / "Số toilet" (taxonomy.ts, the rentals facet).
  bathroomOne: { label: '1 bathroom', labelVi: '1 toilet' },
  bathroomsN: { label: '{n} bathrooms', labelVi: '{n} toilet' },
} as const satisfies Record<string, HomeFactLabel>

/** The listing page's facts-line separator, exactly (page.tsx FACT_SEP): a no-break space ties the dot to the fact before it. */
export const HOME_FACT_SEP = ' · '

/**
 * The card's facts (SerializedListingCard.homeFacts): `beds` '0' is a studio, else the count as the listing page prints it ('6+'
 * for the facet's top bucket); `baths` the same for bathrooms; `area` the floor area in m². Only the facts that are stored, and
 * never fewer than two (a card with one keeps its title).
 */
export type HomeFacts = { beds?: string; baths?: string; area?: number }

/**
 * The bathroom count, from the `bathrooms` attribute — the facet's values ('1'…'5', '6' its "6+" option); a larger whole number an
 * importer wrote is printed as written, as bedroomsOf does. Zero, a range, a word or a fraction is null: it keeps its Details row
 * and nothing else says it.
 */
export function bathroomsOf(attributes: Record<string, unknown> | null | undefined): string | null {
  const v = attributes?.bathrooms
  const s = typeof v === 'number' ? String(v) : typeof v === 'string' ? v.trim() : ''
  if (!/^\d{1,2}$/.test(s)) return null
  const n = Number(s)
  return n === 0 ? null : n === 6 ? '6+' : String(n)
}

/** The floor area (the `areaM2` column) when it is a real one, else null — the listing page prints it in Details on the same rule. */
export function areaOf(areaM2: number | null | undefined): number | null {
  return typeof areaM2 === 'number' && Number.isFinite(areaM2) && areaM2 > 0 ? areaM2 : null
}

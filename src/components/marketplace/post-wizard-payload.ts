import type { FacetDef, RangeMeta } from '@/lib/taxonomy'
import { isMultiFacetKey, multiFacetPicks } from '@/lib/multi-facet'
import { APPLY_BY_KEY } from '@/lib/apply-by'
import { normUnitName } from '@/lib/vn-unit-match'

/**
 * The `attributes` a post-wizard submit sends. Pure, so the rule below is tested rather than re-derived.
 * Every answered single-select facet as it is (an empty answer is not sent — as before). ⛔ EACH MULTI-SELECT FACET THE
 * FORM ASKS ON THIS SHELF (apartment amenities, owner 2026-10-20) GOES AS THE LIST OF ITS PICKS, AND IT GOES EVEN WHEN
 * EMPTY: the server replaces a multi facet's stored picks only when the body NAMES it (multi-facet.ts sellerFacetTokens —
 * an API client that never mentions amenities must not wipe them), so a seller who un-picks the last chip has to say
 * "none" rather than say nothing. A multi value the shelf does not ask (left from another shelf) is not sent at all.
 * ⛔ A JOB'S "APPLY BY" DAY (apply-by.ts, owner 2026-12-09) GOES WITH A HIRING POST ONLY (`hiring`): flipped to "Looking for
 * work", or out of Jobs, the form stops asking for it, and a day the seller can no longer see must not travel with the post.
 */
export function attributesPayload(
  attrs: Record<string, string>,
  facets: readonly Pick<FacetDef, 'key' | 'multi' | 'options'>[],
  opts: { hiring?: boolean } = {},
): Record<string, string | string[]> {
  const out: Record<string, string | string[]> = Object.fromEntries(Object.entries(attrs).filter(([k, v]) => v && !isMultiFacetKey(k) && (k !== APPLY_BY_KEY || opts.hiring)))
  for (const f of facets) if (f.multi) out[f.key] = multiFacetPicks(f, attrs[f.key])
  return out
}

/**
 * The precise numeric specs (range facets → their dedicated columns: year, mileageKm, engineL, areaM2,
 * salaryM…) a post-wizard submit sends. Pure, so the rule below is tested rather than re-derived.
 *
 * ⚠️ ON AN EDIT, A SPEC THE SELLER CLEARED IS SENT AS null — the edit path is sparse (an omitted
 * column is left alone), so dropping it kept the old value: clearing a job's salary to "Negotiable"
 * left the stored 45 tr/tháng, and the price derived from it, in place. Only a column the listing HAD
 * at open is nulled, never one this form simply did not load.
 * ⛔ …EXCEPT A JOB'S SALARY (`alwaysOnEdit`), WHICH AN EDIT ALWAYS SENDS (null = "Negotiable"). The
 * salary IS the job's pay, and the server re-derives the price only from an edit that sends it: an
 * older job stored at a typed price with no salary (e.g. "20,000 đ / month") opened as "Negotiable",
 * was saved as "Negotiable", and kept printing its old price (review, 2026-10-01).
 * ⚠️ NEVER A null ON CREATE: the create path reads every declared range column (non-sparse), where a
 * null is Number(null) = 0 — a "Negotiable" job would be stored with a 0 salary instead of none.
 */
export function rangeColumnsPayload(
  facets: readonly { key: string; range: RangeMeta }[],
  ranges: Record<string, number | null | undefined>,
  edit: Record<string, unknown> | null | undefined,
  alwaysOnEdit?: RangeMeta['column'],
): Record<string, number | null> {
  return Object.fromEntries(
    facets
      .filter((f) => ranges[f.key] != null || (!!edit && (f.range.column === alwaysOnEdit || edit[f.range.column] != null)))
      .map((f) => [f.range.column, ranges[f.key] ?? null]),
  )
}

/**
 * Brand + model as a post-wizard submit sends them. Pure, so the edit rules below are tested.
 *
 * ⛔ A HIDDEN FIELD IS NOT SENT ON AN EDIT THAT KEPT ITS SUBCATEGORY. Rentals is a brand category on
 * the server (categoryHasBrand('rentals'), core/listings.ts updateListingCore), but the wizard shows
 * the Brand field only for a VEHICLE rental (A5, 2026-10-04) — so an edit of an apartment that sent
 * `brand: null` would CLEAR the brand it already had and move its brand count. The edit path is sparse
 * (an omitted key is left alone), so a field the seller cannot see is omitted, never nulled.
 * ⛔ …BUT AN EDIT THAT MOVED THE LISTING TO A SUBCATEGORY WITHOUT ONE CLEARS IT. A scooter rental
 * re-filed as an apartment: the form already dropped the brand (subcategoryChangeReset), and omitting
 * it would leave "Honda" on the apartment server-side. `subcategoryChanged` = the subcategory differs
 * from the one the listing was STORED with.
 * A NEW post sends null for a hidden field: nothing is stored to lose, and a brand typed under a
 * vehicle subcategory and then hidden by a switch to an apartment must not travel with the post.
 */
export function brandModelPayload(i: { showBrand: boolean; brand: string; model: string; edit: boolean; subcategoryChanged?: boolean }): { brand?: string | null; model?: string | null } {
  if (i.showBrand) return { brand: i.brand.trim() || null, model: i.model.trim() || null }
  return !i.edit || i.subcategoryChanged ? { brand: null, model: null } : {}
}

/**
 * Whether the form holds work worth keeping as a DRAFT (the autosave) — typed work only: a title, a
 * price, or a description the seller wrote. Clicking around the form is not a draft.
 * ⚠️ `carriedDescription` — the moving-sale context "List another item" carries into the next item
 * (pickup window, why everything goes) is NOT typed work on its own. Counted as content, it was saved
 * the instant the success screen closed, under a fresh draftId, so a seller who simply left came back
 * to "Draft restored" over an empty item. It counts again the moment the seller types anything.
 */
export function draftHasContent(f: { title: string; description: string; price: string }, carriedDescription = ''): boolean {
  return !!(f.title.trim() || f.price || (f.description.trim() && f.description !== carriedDescription))
}

/**
 * ⛔ A HAND-PICKED OTHER PLACE DROPS THE PIN (2026-12-10, the import picker's rule): the area panel hands its pin back on
 * Apply, so a new city or ward kept the old pin — published with a map pin in one ward and the text naming another. True when
 * the city or ward the seller applied differs from the one the pin was set with (by code, else by name).
 */
type Place = { code?: string; name?: string } | null | undefined
export function placeMoved(before: { province: Place; ward: Place }, after: { province: Place; ward: Place }): boolean {
  // By code when both have one; else by name, as the pickers match names (vn-unit-match.ts: no accents, case or "Phường"/"Xã"
  // prefix, nor an English "Ward"/"Commune") — a located ward the list did not match carries no code and the geocoder's
  // spelling, and the same ward picked from the list must not count as another (Opus gate).
  const key = (n: string | undefined) => normUnitName((n ?? '').replace(/\b(ward|commune|town|district|city|province)\b/gi, '')).replace(/ /g, '')
  const same = (a: Place, b: Place) => (!a && !b) || (!!a && !!b && (a.code && b.code ? a.code === b.code : key(a.name) === key(b.name)))
  // No place before is not a move: a pin the map could not name keeps its point while the seller names its place (Opus gate).
  if (!before.province && !before.ward) return false
  return !same(before.province, after.province) || !same(before.ward, after.ward)
}

/**
 * THE PLACE TO PUT BACK ON "REMOVE PIN" (the post form's exact-spot map, 2026-12-10). A pin dropped empties the city and ward
 * until the map names the spot; this is the place it emptied. Saved whenever a pin empties a place that HAS one — the first
 * pin, or a drag of a pin the listing already had (an edit, a located one) — and on a first pin with no place (after a Reset:
 * nothing to put back). A drag that empties an already-empty place keeps what was saved. undefined = keep what was saved.
 */
export function placeBeforePin<P>(i: { hadPin: boolean; next: { province: P | null; ward: P | null; lat: number | null }; place: { province: P | null; ward: P | null } }): { province: P | null; ward: P | null } | undefined {
  const empties = !i.next.province && !i.next.ward && i.next.lat != null
  const hasPlace = !!(i.place.province || i.place.ward)
  return empties && (hasPlace || !i.hadPin) ? i.place : undefined
}

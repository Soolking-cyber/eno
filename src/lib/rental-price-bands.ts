import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { compactVnd } from '@/lib/vnd'

/**
 * THE RENTALS LIST'S PRICE BUTTONS ON A PHONE (owner, 2026-12-23, hub question 57): four monthly rents beside Filters, one tap
 * each. Measured on 5,423 live rentals: median 5.5M, 76% under 10M, and 32 of the last 44 rentals people wrote about were
 * under 10M — while the price sat inside Filters.
 * ⛔ A PRICE PICKED HERE IS A HOME'S: a motorbike's rent is a day's, so over all rentals the pick narrows to homes too
 * (`?homes=1`, listings-explorer.tsx), and a list of vehicles or offices has no buttons.
 * Labels are millions of đồng, as the Price filter's own presets are (price-preset-chips.tsx).
 */
type Tr = (en: string, vi: string) => string
export type RentalPriceBand = { min: number | null; max: number | null; label: (tr: Tr) => string }

export const RENTAL_PRICE_BANDS: readonly RentalPriceBand[] = [
  { min: null, max: 5_000_000, label: (tr) => tr('Under 5M', 'Dưới 5 tr') },
  { min: 5_000_000, max: 10_000_000, label: (tr) => tr('5–10M', '5–10 tr') },
  { min: 10_000_000, max: 20_000_000, label: (tr) => tr('10–20M', '10–20 tr') },
  { min: 20_000_000, max: null, label: (tr) => tr('20M+', 'Trên 20 tr') },
]

/**
 * A band's words for a reader. ⛔ ONLY ENGLISH AND VIETNAMESE READ `label` (2026-12-25): "Under 5M" and "5–10M" say too little to
 * translate by machine — Korean and Japanese got "under 5 years old", Thai and Arabic metres, Polish months. Every other language
 * takes the cards' own figure (vnd.ts compactVnd): "≤ 5 млн đ", "500万–1000万 đ".
 */
export function bandLabel(b: RentalPriceBand, tr: Tr, lang: string): string {
  if (lang === 'en' || lang === 'vi') return b.label(tr)
  if (b.min === null) return `≤ ${compactVnd(b.max ?? 0, lang)}`
  if (b.max === null) return `≥ ${compactVnd(b.min, lang)}`
  return `${compactVnd(b.min, lang).replace(/\sđ$/, '')}–${compactVnd(b.max, lang)}`
}

/** The explorer's own "min-max" price string for a band; an open end is empty. */
export const bandRange = (b: Pick<RentalPriceBand, 'min' | 'max'>): string => `${b.min ?? ''}-${b.max ?? ''}`

/**
 * The buttons a DISTRICT or CITY page draws (owner, 2026-12-23, hub question 60): only the bands with a home in them there, read as
 * the feed reads the link (both ends inclusive, feed-query.ts). ⛔ A price that leads to an empty list gets no button (Hoc Mon has
 * nothing over 5M), and a single band left would narrow nothing, so then there are none.
 */
export function liveRentalBands(prices: readonly { price: number; count: number }[]): string[] {
  const live = RENTAL_PRICE_BANDS.filter((b) => prices.some((p) => p.count > 0 && p.price >= (b.min ?? 0) && p.price <= (b.max ?? Infinity)))
  return live.length > 1 ? live.map(bandRange) : []
}

/** The band as the explorer's address keys (explorer-url.ts). */
export const bandParams = (b: Pick<RentalPriceBand, 'min' | 'max'>): Record<string, string> => ({
  ...(b.min ? { priceMin: String(b.min) } : {}),
  ...(b.max ? { priceMax: String(b.max) } : {}),
})

/** Does this explorer view get the buttons: rentals, unless it is narrowed to a kind that is not a home. */
export const showsRentalBands = (category: string, subcategory: string): boolean =>
  category === 'rentals' && (subcategory === 'all' || (HOME_RENTAL_SUBCATS as readonly string[]).includes(subcategory))

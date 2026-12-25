'use client'

import Link from 'next/link'
import { Button } from '@/components/ui/button'
import { PILL_BOX, PILL_ON, PILL_REST } from '@/components/ui/chip-style'
import { useLanguage } from '@/context/language-context'
import { hapticSelection } from '@/lib/haptics'
import { localizedHref } from '@/lib/lang-pinned'
import { RENTAL_PRICE_BANDS, bandLabel, bandParams, bandRange } from '@/lib/rental-price-bands'
import { cn } from '@/lib/utils'

const CHIP = cn(PILL_BOX, 'inline-flex shrink-0 items-center whitespace-nowrap py-0 hover:no-underline')

/**
 * /c/rentals' price buttons (owner, 2026-12-23, hub question 57; src/lib/rental-price-bands.ts): links into the explorer with the
 * page's own scope (`query`: `homes=1`, and on a district or city page its place) and the price. `bands` keeps only those ranges
 * (rental-price-bands.ts liveRentalBands; hub question 60). rel="nofollow" and no prefetch for the reasons in category-filters-link.tsx.
 */
export function RentalPriceLinks({ query, bands }: { query?: Record<string, string>; bands?: readonly string[] }) {
  const { tr, lang } = useLanguage()
  return RENTAL_PRICE_BANDS.filter((b) => !bands || bands.includes(bandRange(b))).map((b) => (
    <Link
      key={bandRange(b)}
      href={localizedHref(`/?${new URLSearchParams({ category: 'rentals', ...query, ...bandParams(b) }).toString()}`, lang)}
      rel="nofollow"
      prefetch={false}
      className={cn(CHIP, PILL_REST)}
    >
      {bandLabel(b, tr, lang)}
    </Link>
  ))
}

/** The same buttons on the explorer's rentals list, where they land: pressed is the applied price, pressed again takes it off. */
export function RentalPriceToggles({ value, onChange, className }: { value: string; onChange: (range: string) => void; className?: string }) {
  const { tr, lang } = useLanguage()
  return RENTAL_PRICE_BANDS.map((b) => {
    const range = bandRange(b)
    const on = value === range
    return (
      <Button
        key={range}
        type="button"
        variant="bare"
        size="none"
        aria-pressed={on}
        onClick={() => { hapticSelection(); onChange(on ? 'all' : range) }}
        className={cn(CHIP, 'cursor-pointer', on ? PILL_ON : PILL_REST, className)}
      >
        {bandLabel(b, tr, lang)}
      </Button>
    )
  })
}

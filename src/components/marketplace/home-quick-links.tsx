'use client'

import type { MouseEvent } from 'react'
import Link from 'next/link'
import { PILL_BOX, PILL_REST } from '@/components/ui/chip-style'
import { useLanguage } from '@/context/language-context'
import { localizedHref } from '@/lib/lang-pinned'
import { RENTAL_CITIES } from '@/lib/rental-cities'
import { RENTAL_PRICE_BANDS, bandLabel, bandParams, bandRange } from '@/lib/rental-price-bands'
import { cn } from '@/lib/utils'

const LINK = cn(PILL_BOX, PILL_REST, 'inline-flex shrink-0 items-center whitespace-nowrap py-0 hover:no-underline')

/** The rows that have them: a category whose readers narrow the same few ways. ⛔ Not Home (two vague links read as filler). */
export const hasQuickLinks = (slug: string): boolean => slug === 'rentals' || slug === 'electronics'

/**
 * ⛔ THE HOME PAGE'S QUICK LINKS, ON A COMPUTER (owner-approved 2026-12-25, hub question 85): in the empty space between a row's
 * heading and its See all, so no row is added and nothing moves down (`-my-0.5`: a 36px pill in the heading's 32px line). Two
 * weeks of computer visitors: of 228 who browsed rentals 92 picked a place and 64 a price, so the places come first.
 *   · a place is its city page (rental-cities.ts), a real page and an ordinary link;
 *   · a price or a kind is a view of the explorer this page already is. A <Link> to `/?…` from `/` is a soft navigation the
 *     explorer cannot see, so a plain click applies the address in place (`eno:apply-url`, the notification bell's way) and any
 *     other click (a new tab) follows the link. nofollow and no prefetch, as rental-price-chips.tsx has it.
 */
export function HomeQuickLinks({ slug }: { slug: string }) {
  const { tr, lang } = useLanguage()
  const view = (key: string, label: string, query: Record<string, string>, className?: string) => {
    const url = `/?${new URLSearchParams({ category: slug, ...query }).toString()}`
    const apply = (e: MouseEvent) => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return
      e.preventDefault()
      window.dispatchEvent(new CustomEvent('eno:apply-url', { detail: { url } }))
    }
    return <Link key={key} href={localizedHref(url, lang)} rel="nofollow" prefetch={false} onClick={apply} className={cn(LINK, className)}>{label}</Link>
  }
  return (
    <div data-quick-links="" className="mr-auto ml-2 -my-0.5 hidden shrink-0 items-center gap-2 lg:flex">
      {slug === 'rentals' ? (
        <>
          {RENTAL_CITIES.map((c) => (
            <Link key={c.slug} href={localizedHref(`/c/rentals/${c.slug}`, lang)} prefetch={false} className={LINK}>{tr(c.label.en, c.label.vi)}</Link>
          ))}
          {/* The two ranges nearly every home is in. English adds the "đ" its short label leaves out. */}
          {RENTAL_PRICE_BANDS.slice(0, 2).map((b, i) => view(bandRange(b), lang === 'en' ? `${bandLabel(b, tr, lang)} đ` : bandLabel(b, tr, lang), { homes: '1', ...bandParams(b) }, i === 0 ? 'ml-3' : undefined))}
        </>
      ) : (
        <>
          {view('phones', tr('Phones', 'Điện thoại'), { subcategory: 'phones-tablets' })}
          {view('laptops', tr('Laptops', 'Laptop'), { subcategory: 'laptops-pcs' })}
          {view('audio', tr('Audio', 'Âm thanh'), { subcategory: 'audio' })}
          {view('tvs', tr('TVs', 'Tivi'), { subcategory: 'tv-monitors' })}
        </>
      )}
    </div>
  )
}

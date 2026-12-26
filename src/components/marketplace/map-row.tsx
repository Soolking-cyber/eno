'use client'

import Image from 'next/image'
import { useEffect, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Carousel, CarouselContent, CarouselItem } from '@/components/ui/carousel'
import { useLanguage } from '@/context/language-context'
import { jobPlaceEn } from '@/lib/city-short'
import { mayHaveSavedRow } from '@/lib/i18n/mt-saved'
import { isMockImageUrl } from '@/lib/listing-image'
import { jobPayText } from '@/lib/job-pay-label'
import { logoKey } from '@/lib/map-points'
import { isPlainClick } from '@/lib/plain-click'
import type { SerializedListingCard } from '@/lib/types'
import { cn } from '@/lib/utils'
import { cardCompactAbove } from '@/lib/vnd'
import { LocalizedText } from './listing-content'
import { PopupPlace } from './place-name'
import { Price } from './price'

/** The first of each list, then the second of each…, each listing once, `max` in all. */
export function inTurn<T extends { id: string }>(lists: readonly (readonly T[])[], max: number): T[] {
  const out = new Map<string, T>()
  for (let i = 0; i < max; i++) for (const l of lists) if (l[i] && out.size < max) out.set(l[i].id, l[i])
  return [...out.values()]
}

/**
 * The order of the row: the list's own, but the second of a kind (the same employer, or the same title) waits until every other has
 * had its turn, and among jobs an employer with a face goes before one without. Two cards show at a time: twins there say "one listing".
 */
export function varied<T extends { title: string; jobEmployer?: string | null; listingType?: string }>(rows: readonly T[], faced: (r: T) => boolean): T[] {
  const seen = new Map<string, number>(), jobs = rows.every((r) => r.listingType === 'job')
  return rows.map((r) => { const k = r.jobEmployer || r.title, nth = seen.get(k) ?? 0; seen.set(k, nth + 1); return { r, nth, f: Number(faced(r)) } })
    .sort((a, b) => a.nth - b.nth || (jobs ? b.f - a.f : 0)).map((x) => x.r)
}

/**
 * WHAT A TAPPED AREA HOLDS, WITHOUT LEAVING THE MAP (owner, 2026-12-26: "show a swipeable row as soon as you tap an area"): the
 * best twelve of that group, one card and the edge of the next. A phone's list is under the map, so a tap used to answer with
 * more numbers only. Beside a list (computers) the list is this answer, and the map does not draw the row.
 */
export function MapRow({ load, loadKey, logos, onOpenListing, onEmpty }: {
  /** Asked again only when `loadKey` changes. */
  load: () => Promise<SerializedListingCard[]>
  loadKey: string
  logos?: Readonly<Record<string, string>>
  onOpenListing: (l: SerializedListingCard) => void
  /** Nothing to show, or it could not be read: the map takes its buttons back. */
  onEmpty: () => void
}) {
  const { tr, lang } = useLanguage()
  const [rows, setRows] = useState<SerializedListingCard[] | null>(null)
  useEffect(() => {
    let on = true
    setRows(null)
    load().then((l) => { if (!on) return; if (!l.length) onEmpty(); else setRows(varied(l, (x) => !!x.jobEmployer && !!logos?.[logoKey(x.jobEmployer, x.city)])) }, () => { if (on) onEmpty() })
    return () => { on = false }
    // `load` and `onEmpty` are new on every render; the key says what it asks.
  }, [loadKey])
  return (
    <Carousel key={loadKey} opts={{ align: 'start', containScroll: 'trimSnaps' }} aria-label={tr('Listings in this area', 'Tin đăng trong khu vực này')} aria-busy={rows === null || undefined}>
      <CarouselContent className="-ml-2 px-2 py-1">
        {rows === null
          ? [0, 1].map((i) => <CarouselItem key={i} className="basis-[284px] pl-2"><div aria-hidden className="h-[92px] rounded-2xl bg-popover p-2 shadow-pop"><div className="shimmer size-[76px] rounded-xl bg-tint" /></div></CarouselItem>)
          : rows.map((l) => {
            const logo = l.jobEmployer ? logos?.[logoKey(l.jobEmployer, l.city)] : undefined
            return (
              <CarouselItem key={l.id} data-sid={l.sellerId} className="basis-[284px] pl-2">
                <Button asChild variant="bare" size="none" className="flex h-[92px] w-full cursor-pointer items-center justify-start gap-3 whitespace-normal rounded-2xl bg-popover p-2 text-left font-normal shadow-pop active:scale-100">
                  <a href={`/listings/${l.id}`} draggable={false} onClick={(e) => { if (!isPlainClick(e)) return; e.preventDefault(); onOpenListing(l) }}>
                    {/* A linked job's picture is a cover our importer draws from its text, a blue smudge at this size: its employer's
                        real logo, or the words alone. */}
                    {(logo || !l.jobEmployer) && <span className="relative block size-[76px] shrink-0 overflow-hidden rounded-xl bg-tint">
                      {logo
                        // The employer's name is in the title beside it, so the logo itself is decorative, as on /schools.
                        ? <img src={`/schools/logos/${logo}`} alt="" width={240} height={120} decoding="async" className="size-full bg-white object-contain p-1" />
                        : l.images[0] && <Image src={l.images[0]} alt="" fill sizes="76px" quality={60} unoptimized={isMockImageUrl(l.images[0]) || undefined} className="object-cover" />}
                    </span>}
                    <span className={cn('block min-w-0 flex-1', !logo && l.jobEmployer && 'pl-2')}>
                      {l.jobPay
                        ? <span className="block text-sm font-bold leading-tight text-foreground">{jobPayText(l.jobPay, lang, tr)}</span>
                        : <Price native compact compactAbove={cardCompactAbove(l)} shortUnit price={l.price} currency={l.currency} priceUnit={l.priceUnit} listingType={l.listingType} linked={l.isPartnerBooking} jobMeta={l.isPartnerBooking && l.listingType === 'job' && l.price === 0 ? l.jobEmployer || null : undefined} className="block text-sm leading-tight" />}
                      <span className="mt-0.5 line-clamp-1 text-t-meta text-foreground">
                        <LocalizedText text={l.title} vi={l.titleVi} i18n={l.titleI18n} fresh={mayHaveSavedRow(l.postedAt, l.sellerId)} />
                      </span>
                      <span className="mt-0.5 block truncate text-t-meta text-body">{l.jobEmployer && lang !== 'vi' ? jobPlaceEn(l.location) : <PopupPlace district={l.district} location={l.location} />}</span>
                    </span>
                  </a>
                </Button>
              </CarouselItem>
            )
          })}
      </CarouselContent>
    </Carousel>
  )
}

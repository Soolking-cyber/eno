'use client'

import Link from 'next/link'
import { Fragment, type ReactNode } from 'react'
import { IconButton } from '@/components/ui/icon-button'
import { ChevronLeft, ChevronRight } from '@/components/ui/icons'
import { PILL_BOX, PILL_REST } from '@/components/ui/chip-style'
import { useLanguage } from '@/context/language-context'
import { useScrollArrows } from '@/hooks/use-scroll-arrows'
import { localizedHref } from '@/lib/lang-pinned'
import { cn } from '@/lib/utils'

/** More to the right: the last chip fades out instead of being cut through its word (lap 3, 26 Dec 2026). */
const STRIP_FADE = '[mask-image:linear-gradient(to_right,#000_calc(100%-3rem),transparent)]'

/**
 * THE CHIPS THAT OPEN A CATEGORY'S ONE CONTROL ROW FROM sm (SellerListings `deskLead`) on /c/rentals and /c/teachers, as the cities do
 * on /c/jobs (job-city-chips.tsx `strip`, the same shape): one line that scrolls sideways when it outgrows its share, with a ‹ ›
 * beside it for a mouse, never over a chip. Blind test of 25 Dec 2026: three of three judges on both pages.
 */
export function StripLead({ of, children }: { of: 'rentals' | 'teachers'; children: ReactNode }) {
  const { tr } = useLanguage()
  const { scrollerRef, canLeft, canRight, page } = useScrollArrows<HTMLDivElement>()
  const arrow = 'hidden size-8 shrink-0 pointer-fine:inline-flex'
  return (
    <div className="flex min-w-0 items-center gap-1">
      {canLeft && <IconButton size="sm" className={arrow} onClick={() => page(-1)} aria-label={tr('Scroll left', 'Cuộn trái')}><ChevronLeft className="size-4" /></IconButton>}
      <div ref={scrollerRef} role="group" aria-label={of === 'rentals' ? tr('Area and price', 'Khu vực và giá') : tr('Place and subject', 'Nơi dạy và môn dạy')} className={cn('scrollbar-none flex min-w-0 flex-nowrap items-center gap-2 overflow-x-auto overflow-y-hidden overscroll-x-contain py-1', canRight && STRIP_FADE)}>
        {children}
      </div>
      {canRight && <IconButton size="sm" className={arrow} onClick={() => page(1)} aria-label={tr('Scroll right', 'Cuộn phải')}><ChevronRight className="size-4" /></IconButton>}
    </div>
  )
}

/** The hairline between two kinds of choice in one row (a place, then a price): lap 2, 25 Dec 2026. */
export function StripRule() {
  return <span aria-hidden data-strip-rule="" className="h-5 w-px shrink-0 bg-line-strong" />
}

/** The first choices of a school: where, then what. Values are the teachers filter's own (taxonomy.ts `workIn`, `subject`). */
const TEACHER_CHOICES = [
  { attr: 'workIn', value: 'ho-chi-minh-city', label: 'Ho Chi Minh City', labelVi: 'TP. Hồ Chí Minh' },
  { attr: 'workIn', value: 'ha-noi', label: 'Hanoi', labelVi: 'Hà Nội' },
  { attr: 'workIn', value: 'da-nang', label: 'Da Nang', labelVi: 'Đà Nẵng' },
  { attr: 'subject', value: 'ielts', label: 'IELTS', labelVi: 'IELTS' },
  { attr: 'subject', value: 'phonics', label: 'Phonics', labelVi: 'Ngữ âm' },
  { attr: 'subject', value: 'business-english', label: 'Business English', labelVi: 'Tiếng Anh thương mại' },
] as const

/** /c/teachers' quick choices: links into the explorer with that one filter on. nofollow and no prefetch, as category-filters-link.tsx. */
export function TeacherChoiceLinks() {
  const { tr, lang } = useLanguage()
  return TEACHER_CHOICES.map((c, i) => (
    <Fragment key={c.value}>
    {i > 0 && c.attr !== TEACHER_CHOICES[i - 1].attr && <StripRule />}
    <Link
      href={localizedHref(`/?${new URLSearchParams({ category: 'teachers', [`attr_${c.attr}`]: c.value }).toString()}`, lang)}
      rel="nofollow"
      prefetch={false}
      data-teacher-choice={c.value}
      className={cn(PILL_BOX, PILL_REST, 'inline-flex shrink-0 items-center whitespace-nowrap py-0 hover:no-underline')}
    >
      {tr(c.label, c.labelVi)}
    </Link>
    </Fragment>
  ))
}

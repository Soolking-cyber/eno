// @vitest-environment jsdom
/**
 * The card skeleton's body (listing-card-skeleton.tsx): price, title and META bars by default and, for a cell its caller
 * KNOWS is a teacher's (`teacher`), name + rate bars and the proof line's 20px bar before the META bar, so a teacher
 * grid's placeholders match the cards' one proof-or-reserve line (owner, 2026-11-12, "build 2"; re-derived 2026-11-14).
 * Since 2026-11-14 (owner-approved, cook r05) the bars are the redesign's line boxes: price 22, title 20, meta 18 (20 from
 * lg) under a pt-2.5 body — 76px on a phone; card-text.test.ts ties them to the type roles.
 */
import React from 'react'
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { ListingCardSkeleton, ListingCardSkeletons } from './listing-card-skeleton'
import { Skeleton } from '@/components/ui/skeleton'

afterEach(cleanup)

const bodyOf = (c: HTMLElement) => {
  const root = c.firstElementChild as HTMLElement
  // The photo, then the body.
  return root.children[1] as HTMLElement
}

describe('ListingCardSkeleton', () => {
  it('default: three bars (price, title, META) and no proof bar', () => {
    const c = render(<ListingCardSkeleton />).container
    const body = bodyOf(c)
    expect(body.children).toHaveLength(3)
    expect(c.querySelector('[data-skeleton-proof]')).toBeNull()
    expect(body.lastElementChild!.className.split(' ')).toEqual(expect.arrayContaining(['mt-0.5', 'h-[18px]', 'lg:h-5']))
    expect(body.className.split(' ')).toContain('pt-2.5')
    const [price, title] = [...body.children] as HTMLElement[]
    expect(price.className.split(' ')).toContain('h-[22px]')
    expect(title.className.split(' ')).toContain('h-5')
  })

  it('teacher={false} renders exactly the default', () => {
    const a = render(<ListingCardSkeleton className="x" />).container.innerHTML
    cleanup()
    const b = render(<ListingCardSkeleton className="x" teacher={false} />).container.innerHTML
    expect(b).toBe(a)
  })

  it('teacher: four bars — name, rate, the one 14/20 slot (the proof or its reserve), the META bar still last (build 7, 2026-11-15)', () => {
    const c = render(<ListingCardSkeleton teacher />).container
    const body = bodyOf(c)
    expect(body.children).toHaveLength(4)
    const [name, rate, third] = [...body.children] as HTMLElement[]
    // The name and rate line boxes (TEACHER_TITLE_LINE text-t-h3 24 / sm 18·1.375; TEACHER_RATE 22 on a phone, 20 from sm —
    // owner-approved 2026-11-15, build 7).
    expect(name.className.split(' ')).toEqual(expect.arrayContaining(['h-6', 'sm:h-[24.75px]']))
    expect(rate.className.split(' ')).toEqual(expect.arrayContaining(['h-[22px]', 'sm:h-5']))
    expect(third.hasAttribute('data-skeleton-proof')).toBe(true)
    expect(third.className.split(' ')).toContain('h-5')
    expect(third.className.split(' ')).not.toContain('mt-0.5')
    expect(c.querySelectorAll('[data-skeleton-proof]')).toHaveLength(1)
    // The teacher info line has no top padding (it is top-aligned), so neither has its bar: 10 + 24 + 2 + 22 + 2 + 20 + 2 + 18 = 100.
    const meta = body.lastElementChild!.className.split(' ')
    expect(meta).toEqual(expect.arrayContaining(['h-[18px]', 'lg:h-5']))
    expect(meta).not.toContain('mt-0.5')
  })
})

/**
 * ⚡ ROUND 3 (2026-11-30, phone speed): the bars are plain markup (no component per bar) and a run of placeholders is one
 * component. The DOM must not change: every bar is still exactly what <Skeleton> draws, and a run is the same markup as that
 * many single placeholders.
 */
describe('ListingCardSkeleton markup (round 3)', () => {
  it('each bar is the <Skeleton> markup, class for class', () => {
    const { container: one } = render(<ListingCardSkeleton />)
    const { container: ref } = render(<Skeleton className="h-5 w-4/5" />)
    const refBar = ref.firstElementChild!
    const bars = [...one.querySelectorAll('[data-slot="skeleton"]')]
    expect(bars.length).toBe(3)
    for (const b of bars) expect(b.className.startsWith('shimmer rounded-lg ')).toBe(true)
    expect(bars[1].outerHTML).toBe(refBar.outerHTML)
  })
  it('a run of N is the markup of N single placeholders', () => {
    const { container: run } = render(<ListingCardSkeletons count={3} className="w-55 skeleton-still" teacher />)
    const { container: singles } = render(<>{[0, 1, 2].map((i) => <ListingCardSkeleton key={i} className="w-55 skeleton-still" teacher />)}</>)
    expect(run.innerHTML).toBe(singles.innerHTML)
    expect(run.children.length).toBe(3)
  })
})

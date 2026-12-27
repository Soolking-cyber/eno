import { Skeleton } from '@/components/ui/skeleton'

/**
 * THE JOB CARD'S PLACEHOLDER AND ITS LIST (owner-approved 2026-11-14, cook r06 jobs — job-card-row.tsx has the card). A PLAIN
 * MODULE, like compact-listing-row-skeleton.tsx and for the same reason: it is next/dynamic's `loading:` for the card's split
 * chunk on a job page's rails (job-rail-rows.tsx), and importing it from the card's own file would pull that chunk in eagerly.
 *
 * Geometry, from the card's classes (change both or neither): a 1px line-strong border, 16px corners, py-4 (16 + 16) around
 *   · the role, text-t-h3 on a 24px line: TWO lines reserved (48px) — at 17px in a ~290px column most roles wrap once
 *     ("Associate Lecturer/Lecturer, Computing Technologies (hourly)"); the common card is the one a CLS budget sees;
 *   · the employer and place, mt-1: text-t-card on a 20px line;
 *   · the pay and the age, mt-2: text-t-card on a 20px line.
 *   · the employer's tile stands left of them: 56 × 44px in 76px of left padding on a phone, from md 64 × 48px in 96px of left padding (it sets no height).
 * → 16 + 48 + 4 + 20 + 8 + 20 + 16 + 2 (border) = 134px. The heart (a 44px box pulled into the role's line) sets nothing.
 * From lg the same bones are a row of the list (hub question 81): the 76px floor most rows stand at, the pay in the second column, the
 * place in the third.
 */
export function JobCardRowSkeleton() {
  return (
    <div className="relative rounded-2xl border border-line-strong py-4 pl-19 pr-1 md:pl-24 lg:grid lg:min-h-19 lg:grid-cols-[minmax(0,1fr)_13.5rem_13.5rem_2.75rem] xl:grid-cols-[minmax(0,1fr)_17rem_13rem_2.75rem] lg:items-center lg:gap-x-4 lg:rounded-none lg:border-0 lg:py-3.5 lg:pr-3">
      {/* the employer's tile (job-card-row.tsx EmployerTile) */}
      <Skeleton className="absolute left-4 top-4 h-12 w-16 rounded-xl max-md:left-3 max-md:h-11 max-md:w-14 lg:top-1/2 lg:-translate-y-1/2" />
      <div className="pr-12">
        {/* the role — two 24px lines */}
        <div className="flex h-6 items-center"><Skeleton className="h-4 w-11/12" /></div>
        <div className="flex h-6 items-center"><Skeleton className="h-4 w-3/5" /></div>
      </div>
      {/* the employer and place — 20px */}
      <div className="mt-1 flex h-5 items-center lg:mt-0"><Skeleton className="h-3.5 w-3/5 lg:w-3/4" /></div>
      {/* the pay — 20px */}
      <div className="mt-2 flex h-5 items-center lg:mt-0"><Skeleton className="h-3.5 w-1/2" /></div>
    </div>
  )
}

/** The cards' list: one column, 8px between cards (no hairlines — the card is the boundary). */
export const JOB_CARD_LIST = 'grid grid-cols-1 gap-y-2'
/** /c/jobs' own list: the same column on a phone, two abreast from md (owner-approved 2026-12-23, hub question 62), and from lg ONE
 *  bordered list with a line between its rows (owner-approved 2026-12-25, hub question 81); its full-width rows (the ads, the sign-up row) keep the
 *  rows' side padding. */
export const JOB_CARD_GRID = `${JOB_CARD_LIST} md:grid-cols-2 md:gap-3 lg:grid-cols-1 lg:gap-0 lg:overflow-clip lg:rounded-2xl lg:border lg:border-line-strong lg:[&>*+*]:border-t lg:[&>*+*]:border-line-strong lg:[&>.col-span-full]:px-4 lg:[&>.col-span-full]:border-b-0`
/** An ad row inside that framed list, and the space held for one: 12px of air above and below the ad's own 136px (NATIVE_ROW_SLOT), and the row's 1px line. */
export const JOB_AD_ROW = 'lg:h-[161px] lg:py-3'

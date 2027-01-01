import { cn } from '@/lib/utils'
import { ArtImage } from './art-image'

export const MASCOT_NAMES = [
  'wave',
  'saved',
  'help',
  'key',
  'search',
  'profile',
  'chat',
  'success',
  'cookie',
] as const

export type MascotName = (typeof MASCOT_NAMES)[number]

/**
 * Static illustrations of the concierge bird. Rebuild all nine and their
 * content stamp with `bun packages/eno-mascot/illustrations.mjs`. Published
 * HTML keeps working across releases because the paths stay stable. A new
 * query bypasses the year-long browser cache for either image format.
 */
const MASCOTS_V = 'e21c75fe'

/** Keep each caller's box, including responsive sizes and negative margins.
 *  The surrounding heading conveys the meaning. Only the live helper is a button. */
export function Mascot({ name, className }: { name: MascotName; className?: string }) {
  return (
    // One flex item even when ArtImage uses display:contents. Otherwise
    // its empty <source> consumes another gap and moves the caption.
    <span aria-hidden className={cn('inline-block', className)}>
      <ArtImage
        src={`/mascots/${name}.webp?v=${MASCOTS_V}`}
        alt=""
        width={512}
        height={512}
        loading="lazy"
        decoding="async"
        className="block size-full object-contain"
      />
    </span>
  )
}

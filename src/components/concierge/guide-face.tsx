import type { RefObject } from 'react'
import { cn } from '@/lib/utils'
import { GuideMascot } from './mascot'
import type { Mood } from './mascot-motion'

export type Phase = 'intro' | 'connecting' | 'listening' | 'hearing' | 'thinking' | 'speaking' | 'mic_denied' | 'refused'

function expression(phase: Phase, canHear: boolean): Mood {
  switch (phase) {
    case 'intro': return 'hello'
    case 'connecting':
    case 'thinking': return 'think'
    case 'speaking': return 'talk'
    case 'hearing':
    case 'listening': return canHear ? 'listen' : 'rest'
    default: return 'rest'
  }
}

/** The panel below changes height as captions and actions come and go.
 * Fit the whole figure in the space left between that panel and the controls. */
export function GuideFace({ phase, canHear, meter }: {
  phase: Phase
  canHear: boolean
  meter: RefObject<AnalyserNode | null>
}) {
  return (
    <div className="grid min-h-0 flex-1 place-items-center [container-type:size]">
      <GuideMascot
        mood={expression(phase, canHear)} meter={meter}
        className={cn('size-[min(100cqh,100cqw)]', phase === 'intro' && 'max-h-32 max-w-32')}
      />
    </div>
  )
}

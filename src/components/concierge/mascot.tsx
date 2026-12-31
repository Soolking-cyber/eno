'use client'

import { useEffect, useRef, type RefObject } from 'react'
import { cn } from '@/lib/utils'
import { GUIDE_STILL } from '@/lib/concierge/mascot-assets'
import { animateGuide, loadMotion, type Mood } from './mascot-motion'

/** Static by default, including chat portraits, reduced motion, data saver
 * and any failure loading the optional animation. The parent owns the name. */
export function GuideMascot({
  mood, room = 0, meter, className,
}: {
  mood?: Mood
  room?: number
  meter?: RefObject<AnalyserNode | null>
  className?: string
}) {
  const ref = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    const node = ref.current
    if (!node || !mood || !window.matchMedia || typeof WebAssembly === 'undefined') return
    if ((navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData) return
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)')
    let stop: (() => void) | undefined
    let generation = 0
    const reset = () => {
      if (!stop) return
      stop()
      stop = undefined
    }
    const sync = () => {
      const turn = ++generation
      reset()
      if (reduced.matches || document.hidden) return
      // Start the image decode and the tiny controller together. No lazy
      // script has to arrive first, and tapping never waits for either one.
      void loadMotion(mood === 'roam').then((assets) => {
        if (turn === generation) stop = animateGuide(node, assets, mood, room, meter?.current ?? null)
      }).catch(() => { /* The still and the button work without animation. */ })
    }
    sync()
    reduced.addEventListener?.('change', sync)
    document.addEventListener('visibilitychange', sync)
    return () => {
      ++generation
      reset()
      reduced.removeEventListener?.('change', sync)
      document.removeEventListener('visibilitychange', sync)
    }
  }, [mood, room, meter])

  return (
    <span
      ref={ref} aria-hidden="true" data-eno-mascot={mood ?? 'still'}
      className={cn('relative block aspect-square shrink-0 overflow-hidden bg-contain bg-center bg-no-repeat', className)}
      style={{ backgroundImage: `url("${GUIDE_STILL}")` }}
    />
  )
}

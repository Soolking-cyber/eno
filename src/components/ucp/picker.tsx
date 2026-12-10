'use client'

import { useEffect, useState, type CSSProperties } from 'react'
import { useOnScreen, useStillMotion } from './motion'

/**
 * The filling line is the clock. Holding its CSS animation holds the selection at exactly the same instant.
 * On a touch screen there is no hover to hold it (gate review, 12-10: captions changed under an older owner reading on a phone),
 * so there the clock runs at half speed. A press or focus inside the picker stops it until the picker leaves the screen.
 * ⛔ It must keep moving on its own while merely on screen (owner, round 2: "advance on their own like siml"). A hold while the
 *   caption sits in the reading area (round 3) stopped every picker for good, since a centred picker's caption always does.
 */
export function usePicker(duration: number, advance: () => void) {
  const [ref, visible] = useOnScreen<HTMLDivElement>(0.18)
  const still = useStillMotion()
  const [settled, setSettled] = useState(false)
  const [touch, setTouch] = useState(false)
  const [held, setHeld] = useState(false)
  useEffect(() => { setTouch(window.matchMedia('(hover: none)').matches) }, [])
  useEffect(() => {
    if (!visible) setHeld(false)
    if (!visible || still) { setSettled(false); return }
    const timeout = setTimeout(() => setSettled(true), 550)
    return () => clearTimeout(timeout)
  }, [visible, still])
  const running = settled && visible && !still && !held
  const props = {
    ref, className: 'ucp-picker', 'data-running': running || undefined,
    style: { '--period': `${touch ? duration * 2 : duration}ms` } as CSSProperties,
    onPointerDownCapture: () => setHeld(true),
    onFocusCapture: () => setHeld(true),
  }
  const progress = (active: boolean) => active && running
    ? <span className="ucp-progress ucp-loop" aria-hidden onAnimationEnd={advance} />
    : null
  return { props, progress, still }
}

/** Overlaid translations size the box to its tallest variant at the actual container width. */
export function StableText({ values, active, itemClassName }: { values: string[]; active: number; itemClassName?: string }) {
  return <span className="ucp-stack">{values.map((text, i) =>
    <span key={i} aria-hidden={i !== active} className={itemClassName}>{text}</span>
  )}</span>
}

'use client'

import { useEffect, useState, type CSSProperties, type PointerEvent } from 'react'
import { useOnScreen, useStillMotion } from './motion'

/**
 * The filling line is the clock. Holding its CSS animation holds the selection at exactly the same instant.
 * On a touch screen there is no hover to hold it (gate review, 12-10: captions changed under an older owner reading on a phone),
 * so there the clock runs at half speed, and the first touch inside the picker stops it until the picker leaves the screen.
 */
export function usePicker(duration: number, advance: () => void) {
  const [ref, visible] = useOnScreen<HTMLDivElement>(0.18)
  const still = useStillMotion()
  const [settled, setSettled] = useState(false)
  const [revision, setRevision] = useState(0)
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
    onClickCapture: () => setRevision(n => n + 1),
    onPointerDownCapture: (e: PointerEvent) => { if (e.pointerType === 'touch') setHeld(true) },
  }
  const progress = (active: boolean) => active && running
    ? <span key={revision} className="ucp-progress ucp-loop" aria-hidden onAnimationEnd={advance} />
    : null
  return { props, progress, still }
}

/** Overlaid translations size the box to its tallest variant at the actual container width. */
export function StableText({ values, active }: { values: string[]; active: number }) {
  return <span className="ucp-stack">{values.map((text, i) =>
    <span key={i} aria-hidden={i !== active}>{text}</span>
  )}</span>
}

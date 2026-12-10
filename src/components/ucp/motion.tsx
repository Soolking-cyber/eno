'use client'

import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Pause, Play } from '@/components/ui/icons'
import { formatInteger, type MoneyLocale } from '@/lib/vnd'

/**
 * The page's motion, siml's way (owner 12-09: "subtle animations where needed to make whole page pop … look at siml"):
 *  · ONE-SHOT sequences start when their card scrolls into view (InView sets data-in) and settle within 5 s: a query types
 *    itself, results slide in, a chart draws, a route draws.
 *  · AMBIENT loops (class `ucp-loop`: a blinking caret, flowing dashes, a courier riding its route, floating objects) run longer,
 *    so WCAG 2.2.2 asks for a way to stop them: MotionToggle pauses every one of them, page-wide, and remembers the choice; the
 *    logo row's own button is the same switch. Under prefers-reduced-motion none of it runs (ucp.css).
 * Before hydration nothing is hidden: InView arms a block (data-arm) only once JavaScript runs, so a page without it shows every
 * card in its finished state.
 */

const KEY = 'ucp-motion'
const ATTR = 'data-ucp-motion'
const EVT = 'ucp-motion'

function read(): boolean {
  return typeof document !== 'undefined' && document.documentElement.getAttribute(ATTR) === 'paused'
}
function subscribe(cb: () => void) {
  window.addEventListener(EVT, cb)
  return () => window.removeEventListener(EVT, cb)
}
/** Browsers round the ratio they report at a threshold crossing (0.1999 for 0.2), and the observer does not fire again until the
 *  next crossing, so an exact comparison could leave a card armed and blank (gate, 12-10). */
function reached(entry: IntersectionObserverEntry, threshold: number) {
  return entry.isIntersecting && entry.intersectionRatio >= threshold - 0.01
}

export function setMotionPaused(paused: boolean) {
  if (paused) document.documentElement.setAttribute(ATTR, 'paused')
  else document.documentElement.removeAttribute(ATTR)
  try { localStorage.setItem(KEY, paused ? 'paused' : 'on') } catch { /* private mode: the choice lasts this visit */ }
  window.dispatchEvent(new Event(EVT))
}
export function useMotionPaused() {
  return useSyncExternalStore(subscribe, read, () => false)
}

/** Restores a saved "paused" choice on the first client render of the page. */
function useRestoreChoice() {
  useEffect(() => {
    let saved: string | null = null
    try { saved = localStorage.getItem(KEY) } catch { /* unavailable */ }
    if (saved === 'paused' && !read()) setMotionPaused(true)
  }, [])
}

/** The page-wide stop for every looping animation (WCAG 2.2.2). */
export function MotionToggle({ className }: { className?: string }) {
  const { tr } = useLanguage()
  const paused = useMotionPaused()
  useRestoreChoice()
  const label = paused ? tr('Play the animations', 'Chạy hiệu ứng động') : tr('Pause the animations', 'Dừng hiệu ứng động')
  return (
    <Button type="button" variant="ghost" size="icon" onClick={() => setMotionPaused(!paused)} aria-pressed={paused} aria-label={label} title={label} className={`size-11 rounded-full motion-reduce:hidden ${className ?? ''}`}>
      {paused ? <Play aria-hidden /> : <Pause aria-hidden />}
    </Button>
  )
}

const REDUCE = '(prefers-reduced-motion: reduce)'
const STATIC_SEQUENCES = '(prefers-reduced-motion: reduce), (max-width: 767px)'
const serverStill = () => true

function subscribeMedia(query: string, callback: () => void) {
  const media = window.matchMedia(query)
  media.addEventListener('change', callback)
  return () => media.removeEventListener('change', callback)
}
const subscribeReduced = (callback: () => void) => subscribeMedia(REDUCE, callback)
const readReduced = () => window.matchMedia(REDUCE).matches
const subscribeStatic = (callback: () => void) => subscribeMedia(STATIC_SEQUENCES, callback)
const readStatic = () => window.matchMedia(STATIC_SEQUENCES).matches

/** Run the sequence once. On phones and under either motion preference, render the finished illustration. */
export function useInView<T extends Element>(threshold = 0.2) {
  const ref = useRef<T | null>(null)
  const entered = useRef(false)
  const [state, setState] = useState<'idle' | 'armed' | 'in'>('idle')
  const staticMedia = useSyncExternalStore(subscribeStatic, readStatic, serverStill)
  const paused = useMotionPaused()
  const still = staticMedia || paused
  useEffect(() => {
    const el = ref.current
    if (still) {
      setState('idle')
      return
    }
    if (!el || entered.current || typeof IntersectionObserver === 'undefined') return
    setState('armed')
    const io = new IntersectionObserver(([entry]) => {
      if (reached(entry, threshold)) {
        entered.current = true
        setState('in')
        io.disconnect()
      }
    }, { threshold })
    io.observe(el)
    return () => io.disconnect()
  }, [threshold, still])
  return [ref, still ? 'idle' : state] as const
}

/** A block whose one-shot sequence (ucp.css `[data-in] …`) starts when it scrolls into view. */
export function InView({ children, className }: { children: ReactNode; className?: string }) {
  const [ref, state] = useInView<HTMLDivElement>()
  return <div ref={ref} className={className} data-arm={state === 'armed' ? '' : undefined} data-in={state === 'in' ? '' : undefined}>{children}</div>
}

/** The invisible full line reserves its final wrapping from the server render onwards. */
export function Typed({ text, caret = true, className }: { text: string; caret?: boolean; className?: string }) {
  const [ref, state] = useInView<HTMLSpanElement>(0.6)
  const [n, setN] = useState(0) // 0, not the full text: at "in" the first painted frame must be empty, not the whole line (gate 12-09)
  useEffect(() => {
    if (state !== 'in') return
    const start = performance.now()
    let frame = 0
    const step = (now: number) => {
      const progress = Math.min(1, (now - start) / 1250)
      setN(Math.round(progress * text.length))
      if (progress < 1) frame = requestAnimationFrame(step)
    }
    frame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(frame)
  }, [state, text])
  const visible = state === 'idle' ? text : state === 'armed' ? '' : text.slice(0, n)
  return (
    <span ref={ref} className={`ucp-typed ${className ?? ''}`}>
      <span aria-hidden className="invisible">{text}{caret && <span className="ucp-caret-space" />}</span>
      <span>{visible}{caret && <span className="ucp-caret ucp-loop" aria-hidden />}</span>
    </span>
  )
}

/** A whole number that counts up from zero when it scrolls into view (≈1.2 s, eased). */
export function CountUp({ value, locale }: { value: number; locale: MoneyLocale }) {
  const [ref, state] = useInView<HTMLSpanElement>(0.6)
  const [v, setV] = useState(value)
  useEffect(() => {
    if (state === 'armed') setV(0)
    if (state !== 'in') return
    const t0 = performance.now()
    let raf = 0
    const step = (t: number) => {
      const k = Math.min(1, (t - t0) / 1200)
      setV(Math.round(value * (1 - Math.pow(1 - k, 3))))
      if (k < 1) raf = requestAnimationFrame(step)
    }
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
  }, [state, value])
  return (
    <span ref={ref} className="inline-grid tabular-nums">
      <span aria-hidden className="invisible col-start-1 row-start-1">{formatInteger(value, locale)}</span>
      <span className="col-start-1 row-start-1">{formatInteger(state === 'idle' ? value : v, locale)}</span>
    </span>
  )
}

export function useStillMotion() {
  const paused = useMotionPaused()
  const reduced = useSyncExternalStore(subscribeReduced, readReduced, serverStill)
  return paused || reduced
}

/** A reversible visibility gate for ongoing motion, including a backgrounded tab. */
export function useOnScreen<T extends Element>(threshold = 0) {
  const ref = useRef<T>(null)
  const [visible, setVisible] = useState(false)
  useEffect(() => {
    const el = ref.current
    if (!el || typeof IntersectionObserver === 'undefined') return
    let intersecting = false
    const sync = () => setVisible(intersecting && !document.hidden)
    const observer = new IntersectionObserver(([entry]) => {
      intersecting = reached(entry, threshold)
      sync()
    }, { threshold })
    observer.observe(el)
    document.addEventListener('visibilitychange', sync)
    return () => { observer.disconnect(); document.removeEventListener('visibilitychange', sync) }
  }, [threshold])
  return [ref, visible] as const
}

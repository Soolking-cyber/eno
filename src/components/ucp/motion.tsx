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
    <Button type="button" variant="ghost" size="icon-xs" onClick={() => setMotionPaused(!paused)} aria-pressed={paused} aria-label={label} title={label} className={`rounded-full motion-reduce:hidden ${className ?? ''}`}>
      {paused ? <Play aria-hidden /> : <Pause aria-hidden />}
    </Button>
  )
}

/** True once the element has been on screen (a fifth of it), then stays true. */
export function useInView<T extends Element>(threshold = 0.2) {
  const ref = useRef<T | null>(null)
  const [state, setState] = useState<'idle' | 'armed' | 'in'>('idle')
  useEffect(() => {
    const el = ref.current
    if (!el) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches || typeof IntersectionObserver === 'undefined') { setState('in'); return }
    setState('armed')
    const io = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) { setState('in'); io.disconnect() } }, { threshold })
    io.observe(el)
    return () => io.disconnect()
  }, [threshold])
  return [ref, state] as const
}

/** A block whose one-shot sequence (ucp.css `[data-in] …`) starts when it scrolls into view. */
export function InView({ children, className }: { children: ReactNode; className?: string }) {
  const [ref, state] = useInView<HTMLDivElement>()
  return <div ref={ref} className={className} data-arm={state === 'armed' ? '' : undefined} data-in={state === 'in' ? '' : undefined}>{children}</div>
}

const REDUCE = '(prefers-reduced-motion: reduce)'
function subscribeReduced(callback: () => void) {
  const query = window.matchMedia(REDUCE)
  query.addEventListener('change', callback)
  return () => query.removeEventListener('change', callback)
}
const readReduced = () => window.matchMedia(REDUCE).matches
const serverReduced = () => true

/** The invisible full line reserves its final wrapping from the server render onwards. */
export function Typed({ text, caret = true, className }: { text: string; caret?: boolean; className?: string }) {
  const [ref, state] = useInView<HTMLSpanElement>(0.6)
  const reduced = useSyncExternalStore(subscribeReduced, readReduced, serverReduced)
  const [n, setN] = useState(0) // 0, not the full text: at "in" the first painted frame must be empty, not the whole line (gate 12-09)
  useEffect(() => {
    if (state !== 'in' || reduced) return
    const start = performance.now()
    let frame = 0
    const step = (now: number) => {
      const progress = Math.min(1, (now - start) / 1250)
      setN(Math.round(progress * text.length))
      if (progress < 1) frame = requestAnimationFrame(step)
    }
    frame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(frame)
  }, [state, text, reduced])
  const visible = reduced || state === 'idle' ? text : state === 'armed' ? '' : text.slice(0, n)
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
  const reduced = useSyncExternalStore(subscribeReduced, readReduced, serverReduced)
  useEffect(() => {
    if (state === 'armed') setV(0)
    if (state !== 'in') return
    if (reduced) return
    const t0 = performance.now()
    let raf = 0
    const step = (t: number) => {
      const k = Math.min(1, (t - t0) / 1200)
      setV(Math.round(value * (1 - Math.pow(1 - k, 3))))
      if (k < 1) raf = requestAnimationFrame(step)
    }
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
  }, [state, value, reduced])
  return <span ref={ref} className="tabular-nums">{formatInteger(reduced ? value : v, locale)}</span>
}

export function useStillMotion() {
  const paused = useMotionPaused()
  const reduced = useSyncExternalStore(subscribeReduced, readReduced, serverReduced)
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
      intersecting = entry.isIntersecting && entry.intersectionRatio >= threshold
      sync()
    }, { threshold })
    observer.observe(el)
    document.addEventListener('visibilitychange', sync)
    return () => { observer.disconnect(); document.removeEventListener('visibilitychange', sync) }
  }, [threshold])
  return [ref, visible] as const
}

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

/** Text that types itself when it scrolls into view (the whole text is there before hydration and under reduced motion). */
export function Typed({ text, caret = true, className }: { text: string; caret?: boolean; className?: string }) {
  const [ref, state] = useInView<HTMLSpanElement>(0.6)
  const [n, setN] = useState(text.length)
  useEffect(() => {
    if (state === 'armed') setN(0)
    if (state !== 'in' || window.matchMedia('(prefers-reduced-motion: reduce)').matches) { if (state === 'in') setN(text.length); return }
    let i = 0
    setN(0)
    const t = setInterval(() => { i += 1; setN(i); if (i >= text.length) clearInterval(t) }, Math.max(18, Math.min(42, 1300 / text.length)))
    return () => clearInterval(t)
  }, [state, text])
  return (
    <span ref={ref} className={className}>
      {text.slice(0, n)}
      {caret ? <span className="ucp-caret ucp-loop" aria-hidden /> : null}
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
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) { setV(value); return }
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
  return <span ref={ref} className="tabular-nums">{formatInteger(v, locale)}</span>
}

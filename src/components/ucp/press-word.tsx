'use client'

import { useEffect, useRef } from 'react'
import { useStillMotion } from './motion'

/**
 * The hero's highlighted word, drawn as a key (siml.sh's hero, owner 2026-12-09: "copy 1v1 the feature with button click").
 * A pointer comes in and presses it ONCE, about a second after load, and leaves: the whole visit to the hero is the only time it
 * moves by itself, and it is over in 2.2 s (WCAG 2.2.2). After that it presses only when someone presses it. Nothing under
 * reduced motion. Decorative (the word is read as plain text; the key and the pointer are aria-hidden).
 */
export function PressWord({ children }: { children: string }) {
  const ref = useRef<HTMLSpanElement>(null)
  const still = useStillMotion()
  const played = useRef(false)
  useEffect(() => {
    const el = ref.current
    if (!el || still) return
    const timers: ReturnType<typeof setTimeout>[] = []
    const push = () => {
      el.classList.add('down')
      el.classList.remove('pop')
      void el.offsetWidth
      el.classList.add('pop')
      timers.push(setTimeout(() => el.classList.remove('down'), 150))
    }
    el.addEventListener('pointerdown', push)
    if (!played.current && window.matchMedia('(min-width: 768px)').matches) {
      timers.push(setTimeout(() => {
        if (document.hidden) return
        played.current = true
        el.classList.add('go')
        timers.push(setTimeout(push, 1050))
      }, 1100))
    }
    return () => {
      el.removeEventListener('pointerdown', push)
      timers.forEach(clearTimeout)
      el.classList.remove('go', 'down', 'pop')
    }
  }, [still])
  return (
    <span ref={ref} className="ucp-press">
      <span className="relative z-10">{children}</span>
      <span className="ucp-press-ring" aria-hidden />
      <svg className="ucp-press-hand" viewBox="0 0 24 24" aria-hidden focusable="false">
        <path d="M5 3l14 8.2-6.1 1.7L10.2 19z" strokeWidth="1.6" strokeLinejoin="round" />
      </svg>
    </span>
  )
}

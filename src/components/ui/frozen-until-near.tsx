'use client'

import { createElement, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { HTMLAttributes, ReactNode } from 'react'
import { flushSync } from 'react-dom'

/**
 * ⚡ A REGION THE PAGE'S HYDRATION LEAVES ALONE UNTIL THE READER COMES NEAR IT (phone speed round 3, 2026-11-30; owner "rebuild now").
 *
 * The server renders the region whole (crawlers, no-JS, the first paint: unchanged). On the client's FIRST hydration the region is
 * rendered as its own element with `dangerouslySetInnerHTML={{ __html: '' }}` + `suppressHydrationWarning`: React keeps the server's
 * children as they are and owns nothing inside — no component code runs there, no effects, no listeners, and no context change
 * above can reach it (a context or prop update cannot force a client render of a region React does not own). Links inside are
 * plain <a href>s and work.
 * When the region nears the screen (IntersectionObserver, a viewport ahead) or the reader touches, clicks, types or focuses
 * inside it, the children render on the client for the first time, INSIDE THE SAME ELEMENT (anything observing it keeps it),
 * and the server's nodes are removed in the same commit (no frame without content). The element's focused descendant, if any,
 * is focused again at the same place in the new tree.
 *
 * ⛔ WHY NOT Suspense + use() (plan review, 2026-11-30, react-dom 19.3 canary as Next runs it): a dehydrated boundary is client-
 * rendered — or holds every transition — as soon as ANY context above it changes after mount (auth `loading`, favourites,
 * currency, theme, MT dictionaries, Next's router on the explorer's replaceState), and React stops a pointerdown / click on it
 * without replaying it. This keeps React out of the region instead.
 *
 * ⚠️ Only where nothing needs to run before the reader is near: no effect that must run at load (analytics, a restore anchor, a
 * pagination sentinel), no element another component looks up by id while frozen.
 * After the page's first hydration a newly mounted region renders normally (a client navigation never sees a frozen region).
 */
let firstHydration = true

type Props = HTMLAttributes<HTMLElement> & {
  as?: 'div' | 'footer' | 'section'
  children: ReactNode
  rootMargin?: string
  /**
   * Freeze only where this media query matches at hydration — a copy the page hides at that width (the home draws its phone lanes
   * and its desktop shelves, one hidden per width). A hidden element never intersects, so there it is never hydrated at all; a
   * rotate or resize that shows it wakes it like any other. Elsewhere the region hydrates normally.
   */
  frozenWhen?: string
}

export function FrozenUntilNear({ as = 'div', children, rootMargin = '100% 0px', frozenWhen, ...rest }: Props) {
  // The server renders the children; the client's hydration render freezes the region; a later mount renders it at once.
  const [live, setLive] = useState(() => typeof window === 'undefined' || !firstHydration
    || (frozenWhen !== undefined && !(typeof window.matchMedia === 'function' && window.matchMedia(frozenWhen).matches)))
  const ref = useRef<HTMLElement | null>(null)
  const stale = useRef<{ nodes: ChildNode[]; focusPath: number[] | null } | null>(null)

  useEffect(() => { firstHydration = false }, [])

  useEffect(() => {
    const el = ref.current
    if (live || !el) return
    let done = false
    // The marker is set here, not as a prop: React does not patch attributes onto server HTML while hydrating.
    el.setAttribute('data-frozen', '')
    const wake = () => {
      if (done) return
      done = true
      el.removeAttribute('data-frozen')
      io?.disconnect()
      for (const t of WAKE_EVENTS) el.removeEventListener(t, wake, true)
      const active = document.activeElement
      stale.current = { nodes: [...el.childNodes], focusPath: active && el.contains(active) ? pathOf(el, active) : null }
      // Synchronously, so the server's nodes and the client's never both paint (the layout effect below swaps them).
      flushSync(() => setLive(true))
    }
    const io = typeof IntersectionObserver === 'undefined' ? null : new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) wake() }, { rootMargin })
    io?.observe(el)
    if (!io) wake()
    for (const t of WAKE_EVENTS) el.addEventListener(t, wake, { capture: true, passive: true })
    return () => { done = true; io?.disconnect(); for (const t of WAKE_EVENTS) el.removeEventListener(t, wake, true) }
  }, [live, rootMargin])

  // The client's children are in; the server's go in the same commit, and focus returns to the same place.
  useLayoutEffect(() => {
    const s = stale.current
    const el = ref.current
    if (!live || !s || !el) return
    stale.current = null
    for (const n of s.nodes) n.remove()
    if (s.focusPath) (nodeAt(el, s.focusPath) as HTMLElement | null)?.focus?.({ preventScroll: true })
  }, [live])

  return live
    ? createElement(as, { ...rest, ref }, children)
    : createElement(as, { ...rest, ref, suppressHydrationWarning: true, dangerouslySetInnerHTML: EMPTY })
}

// ⛔ ONE OBJECT, NEVER A NEW ONE PER RENDER: React 19 compares the prop by identity on an update, and a fresh `{ __html: '' }`
// makes it write innerHTML = '' — the server's children wiped by the first re-render above (caught by the test).
const EMPTY = { __html: '' }

const WAKE_EVENTS = ['pointerdown', 'touchstart', 'focusin', 'keydown'] as const

function pathOf(root: Element, node: Element): number[] {
  const path: number[] = []
  let n: Element | null = node
  while (n && n !== root) {
    const parent: Element | null = n.parentElement
    if (!parent) return []
    path.unshift([...parent.children].indexOf(n))
    n = parent
  }
  return path
}

function nodeAt(root: Element, path: number[]): Element | null {
  let n: Element | null = root
  for (const i of path) n = n?.children[i] ?? null
  return n
}

/** Tests only: a fresh page (the next mount is the page's first hydration again). */
export function __resetFrozenForTests() { firstHydration = true }

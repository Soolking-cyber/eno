'use client'

import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ReactNode, type RefObject } from 'react'
import { Dialog } from '@base-ui/react/dialog'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { XBare } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { useVirtualKeyboard } from '@/hooks/use-virtual-keyboard'
import { isComposingEnter } from '@/lib/ime-enter'
import { cn } from '@/lib/utils'
import { GuideMascot } from './mascot'

/** Less than this to stand in, and it lies flat: one row fewer, and beside each other what was above each other. */
const COMPACT_PX = 300
const NAME = 'eno AI'

type Seen = { height: number; below: number; keyboard: boolean }
/**
 * The part of the page that can be seen. ⛔ THE KEYBOARD IS use-virtual-keyboard.ts's TO KNOW (`kb-open`, `--vvh`, `--kb-h` on <html>):
 * in the apps' shell the visual viewport does not say, and a browser's own toolbars look like one.
 */
function seen(): Seen {
  const html = document.documentElement
  const v = window.visualViewport
  const px = (name: string) => Number.parseFloat(html.style.getPropertyValue(name))
  const whole = !v || v.scale > 1.01 ? window.innerHeight : Math.round(v.height)
  if (!html.classList.contains('kb-open')) return { height: whole, below: 0, keyboard: false }
  return { height: Math.round(px('--vvh') || whole), below: Math.round(px('--kb-h') || 0), keyboard: true }
}
let last: Seen = { height: 0, below: 0, keyboard: false }
const now = (): Seen => { const s = seen(); if (s.height !== last.height || s.below !== last.below || s.keyboard !== last.keyboard) last = s; return last }
const watch = (f: () => void) => {
  const v = window.visualViewport
  const html = new MutationObserver(f)
  html.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style'] })
  window.addEventListener('resize', f)
  v?.addEventListener('resize', f)
  return () => { html.disconnect(); window.removeEventListener('resize', f); v?.removeEventListener('resize', f) }
}

/** Escape inside `el`. ⛔ A listener of its own, stopped there: Base UI hears the key at the document, and would close the cookie card under it too. */
export function useEscape(el: HTMLElement | null, close: () => void): void {
  const act = useRef(close)
  useEffect(() => { act.current = close })
  useEffect(() => {
    if (!el) return
    // A half-composed Vietnamese word takes its own Escape: nothing closes, here or under it.
    const key = (e: KeyboardEvent) => { if (e.key !== 'Escape') return; e.stopPropagation(); if (!isComposingEnter(e)) act.current() }
    el.addEventListener('keydown', key)
    return () => el.removeEventListener('keydown', key)
  }, [el])
}

/**
 * THE MASCOT'S PANEL (owner, 2027-01-01: one tap to type). Outside the bird's own box, which slides by a transform. Not modal and
 * without a scrim: the results are behind it, and change with every answer. ⛔ It stands on whatever is lowest and in the way: the
 * keyboard, else the tab bar, a pinned bar or the cookie card (which it never covers); and it is never taller than what is left, so
 * ✕ and the field stay on screen while the middle scrolls (measured 2027-01-01: 73 and 90 px of it were off the top).
 */
export function MascotPanel({ popup, hidden, pc, barGone, bar, card, talking, onClose, onHide, body, composer, actions }: {
  popup: RefObject<HTMLDivElement | null>
  /** Something owns the screen: it waits, with what was typed. */
  hidden: boolean
  pc: boolean
  barGone: boolean
  /** How high a pinned bar reaches, and the cookie card, counted from the floor (0: none). */
  bar: number
  card: number
  talking: boolean
  onClose: () => void
  onHide: () => void
  body: (compact: boolean) => ReactNode
  composer: ReactNode
  actions: ReactNode
}) {
  const { tr } = useLanguage()
  useVirtualKeyboard() // it writes what `seen` reads, also on a page without the tab bar
  const { height, below, keyboard } = useSyncExternalStore(watch, now, now)
  const floor = pc ? '1rem' : barGone ? 'max(env(safe-area-inset-bottom),var(--safe-area-inset-bottom,0px))' : '(3.5rem + var(--tabbar-inset,0px))'
  const bottom = keyboard ? `${below}px` : `max(${floor}, ${bar}px, ${card ? `${floor} + ${card}px` : '0px'})`
  const compact = height - (keyboard ? 0 : Math.max((pc || barGone ? 16 : 56) + card, bar)) < COMPACT_PX
  // The portal brings the popup a render later than this component.
  const [box, setBox] = useState<HTMLElement | null>(null)
  const place = useCallback((el: HTMLDivElement | null) => { popup.current = el; setBox(el) }, [popup])
  useEscape(box, onClose)
  return (
    // `modal={false}` and no outside press: the page under it stays in use. Its focus is ours to place (the tap's own, for the keyboard).
    <Dialog.Root open modal={false} disablePointerDismissal>
      <Dialog.Portal>
        <Dialog.Popup
          ref={place} data-mascot-panel="" data-compact={compact ? '' : undefined} initialFocus={false} finalFocus={false}
          className={cn(
            'fixed right-[max(0.5rem,env(safe-area-inset-right))] left-[max(0.5rem,env(safe-area-inset-left))] z-fab rounded-2xl border border-border bg-popover text-foreground shadow-overlay outline-none sm:left-auto sm:right-[max(1rem,env(safe-area-inset-right))] sm:w-100 pc:right-6',
            'animate-in fade-in duration-150 motion-reduce:animate-none',
            compact
              // ⚠️ px, not rem: at twice the text size these rows would leave the question no room at all.
              ? 'grid grid-cols-[minmax(0,1fr)_44px] grid-rows-[minmax(0,1fr)_auto_auto] sm:left-[max(1rem,env(safe-area-inset-left))] sm:w-auto sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_44px] sm:grid-rows-[auto_auto]'
              : 'flex flex-col',
            hidden && 'hidden',
          )}
          style={{ bottom: `calc(${bottom} + ${compact ? 4 : 8}px)`, maxHeight: `calc(${height}px - ${keyboard ? '0px' : bottom} - ${compact ? 8 : 16}px)` }}
        >
          <div className={cn('flex shrink-0 items-center gap-2', compact ? 'col-start-2 row-start-1 self-start sm:col-start-3' : 'pt-1.5 pr-1.5 pl-3')}>
            {!compact && <GuideMascot mood={talking ? 'talk' : undefined} className="size-9" />}
            <Dialog.Title className={compact ? 'sr-only' : 'grow text-sm font-semibold'}>{NAME}</Dialog.Title>
            <IconButton size="lg" aria-label={tr('Close', 'Đóng')} className="text-ink-3 hover:text-foreground" onClick={onClose}>
              <XBare aria-hidden className="size-5" />
            </IconButton>
          </div>
          <div className={cn('min-h-0 overflow-y-auto overscroll-contain', compact ? 'col-start-1 row-start-1 py-2 pl-3 sm:row-span-2' : 'px-4 pt-1 pb-3')}>{body(compact)}</div>
          <div className={cn('shrink-0 px-3', compact && 'col-span-2 row-start-2 sm:col-span-1 sm:col-start-2 sm:row-start-1 sm:pt-1.5')}>{composer}</div>
          <div className={cn('flex shrink-0 items-center gap-1 px-1.5', compact ? 'col-span-2 row-start-3 sm:col-start-2 sm:row-start-2' : 'py-1')}>
            <Button size="none" variant="bare" className="mr-auto min-h-[44px] px-2.5 text-sm text-ink-3 hover:text-foreground" onClick={onHide}>{tr('Hide helper', 'Ẩn trợ lý')}</Button>
            {actions}
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

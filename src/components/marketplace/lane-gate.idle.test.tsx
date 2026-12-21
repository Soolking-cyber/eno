// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react'
import { useRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useLaneGate } from './shelf'

/**
 * ⛔ THE LANES BELOW THE SCREEN OPEN BY THEMSELVES AFTER `load`, ONE PER IDLE MOMENT (owner, 2026-11-29 — the Visual SEO
 * report: a page captured without scrolling showed Find a teacher and every category lane as placeholders). shelf.tsx
 * useLaneGate: the highest waiting lane first, one per idle callback (no single task mounts them all), and a lane not
 * rendered at this width (the home page's hidden copy) is never opened by the idle path.
 */
let idle: Array<() => void> = []
beforeEach(() => {
  idle = []
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} unobserve() {} })
  vi.stubGlobal('requestIdleCallback', (cb: () => void) => { idle.push(cb); return idle.length })
  vi.stubGlobal('cancelIdleCallback', () => {})
  // The idle opening waits for the page's load (readyState 'complete'). Pinned, not left to the test DOM: under a loaded
  // parallel run (bun test --parallel) it was still 'interactive' when the test began, and nothing was queued.
  Object.defineProperty(document, 'readyState', { configurable: true, get: () => 'complete' })
  // jsdom lays nothing out: a lane counts as rendered unless it is marked hidden.
  vi.spyOn(Element.prototype, 'getClientRects').mockImplementation(function (this: Element) {
    return (this.hasAttribute('data-hidden') ? [] : [{}]) as unknown as DOMRectList
  })
})
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks(); Reflect.deleteProperty(document, 'readyState') })

function Lane({ id, hidden }: { id: string; hidden?: boolean }) {
  const ref = useRef<HTMLDivElement>(null)
  const show = useLaneGate(ref)
  return <div ref={ref} data-lane={id} data-hidden={hidden ? '' : undefined}>{show ? 'cards' : 'placeholders'}</div>
}
const state = (c: HTMLElement) => [...c.querySelectorAll('[data-lane]')].map((el) => `${el.getAttribute('data-lane')}:${el.textContent}`)
const runIdle = () => act(() => { const cb = idle.shift(); cb?.() })

describe('useLaneGate — the idle fill', () => {
  it('opens one lane per idle moment, top to bottom, and never a lane hidden at this width', () => {
    const { container } = render(<><Lane id="a" /><Lane id="hidden" hidden /><Lane id="b" /></>)
    expect(state(container)).toEqual(['a:placeholders', 'hidden:placeholders', 'b:placeholders'])
    runIdle()
    expect(state(container)).toEqual(['a:cards', 'hidden:placeholders', 'b:placeholders'])
    runIdle()
    expect(state(container)).toEqual(['a:cards', 'hidden:placeholders', 'b:cards'])
    runIdle()
    expect(state(container)).toEqual(['a:cards', 'hidden:placeholders', 'b:cards'])
    expect(idle).toHaveLength(0) // nothing rendered is left waiting, so no further idle callback is asked for
  })

  it('a lane drawn from the start (initialShow) never waits', () => {
    function Shown() { const ref = useRef<HTMLDivElement>(null); return <div ref={ref}>{useLaneGate(ref, true) ? 'cards' : 'placeholders'}</div> }
    const { container } = render(<Shown />)
    expect(container.textContent).toBe('cards')
    expect(idle).toHaveLength(0)
  })
})

describe('useLaneGate — never on a phone', () => {
  it('on a phone or any touch screen nothing is queued: its lanes wait for the reader, as before (measured: ~200ms of blocking after load)', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q === '(max-width: 39.99rem), (pointer: coarse)', media: q, addEventListener() {}, removeEventListener() {} }))
    const { container } = render(<><Lane id="a" /><Lane id="b" /></>)
    expect(idle).toHaveLength(0)
    expect(state(container)).toEqual(['a:placeholders', 'b:placeholders'])
  })
})

/**
 * ⚡ ROUND 3 (2026-11-30, phone speed): on a phone, a lane only a screen AHEAD at load waits for the reader's first scroll or
 * touch (lanes 3 and 4 of the home opened inside the load: +16 cards, ~680 elements, measured live). A lane ON the screen
 * opens at once, and a desktop opens as before.
 */
describe('useLaneGate — a screen ahead waits for the reader on a phone', () => {
  let fire: Array<(e: Array<Partial<IntersectionObserverEntry>>) => void> = []
  beforeEach(async () => {
    fire = []
    vi.stubGlobal('IntersectionObserver', class {
      constructor(cb: (e: Array<Partial<IntersectionObserverEntry>>) => void) { fire.push(cb) }
      observe() {} disconnect() {} unobserve() {}
    })
    ;(await import('@/lib/after-load-idle')).__resetReaderMovedForTests()
  })
  const phone = () => vi.stubGlobal('matchMedia', (q: string) => ({ matches: q === '(max-width: 39.99rem), (pointer: coarse)', media: q, addEventListener() {}, removeEventListener() {} }))
  const near = (top: number) => ({ isIntersecting: true, boundingClientRect: { top, bottom: top + 300 } as DOMRectReadOnly })

  it('phone: ahead → waits; on screen → opens; the first scroll opens the waiting one', () => {
    phone()
    const { container } = render(<><Lane id="on" /><Lane id="ahead" /></>)
    act(() => { fire[0]([near(500)]); fire[1]([near(window.innerHeight + 200)]) })
    expect(state(container)).toEqual(['on:cards', 'ahead:placeholders'])
    act(() => { window.dispatchEvent(new Event('scroll')) })
    expect(state(container)).toEqual(['on:cards', 'ahead:cards'])
  })

  it('phone: once the reader has moved, a lane a screen ahead opens at once', () => {
    phone()
    act(() => { window.dispatchEvent(new Event('touchstart')) })
    const { container } = render(<Lane id="ahead" />)
    act(() => { fire[0]([near(window.innerHeight + 200)]) })
    expect(state(container)).toEqual(['ahead:cards'])
  })

  it('desktop: a lane a screen ahead opens at once, as before', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} }))
    const { container } = render(<Lane id="ahead" />)
    act(() => { fire[0]([near(window.innerHeight + 200)]) })
    expect(state(container)).toEqual(['ahead:cards'])
  })
})

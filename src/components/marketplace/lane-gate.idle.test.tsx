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
  // jsdom lays nothing out: a lane counts as rendered unless it is marked hidden.
  vi.spyOn(Element.prototype, 'getClientRects').mockImplementation(function (this: Element) {
    return (this.hasAttribute('data-hidden') ? [] : [{}]) as unknown as DOMRectList
  })
})
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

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

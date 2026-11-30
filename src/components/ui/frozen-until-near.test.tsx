// @vitest-environment jsdom
/**
 * FrozenUntilNear (phone speed round 3, 2026-11-30): the server's HTML stays as it is through the page's hydration and React owns
 * nothing inside until the reader comes near or touches it; then the children render once, in the same element, and the
 * server's nodes go in the same commit. A context change above while frozen reaches nothing inside.
 */
import { act, createContext, useContext, useEffect, useState } from 'react'
import type { ReactNode } from 'react'
import { renderToString } from 'react-dom/server'
import { hydrateRoot } from 'react-dom/client'
import type { Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FrozenUntilNear } from './frozen-until-near'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const Ctx = createContext('server')
const VALUE = 'value '
const TAP = 'tap'
let renders = 0
function Inside() {
  renders++
  const v = useContext(Ctx)
  return <><p data-x="">{VALUE + v}</p><button type="button">{TAP}</button></>
}
let setOuter: (v: string) => void = () => {}
function Page({ children }: { children?: ReactNode }) {
  const [v, set] = useState('server')
  useEffect(() => { setOuter = set }, [])
  return <Ctx.Provider value={v}><main><FrozenUntilNear as="footer" id="app-footer" className="f"><Inside /></FrozenUntilNear>{children}</main></Ctx.Provider>
}

let intersect: Array<(e: Array<{ isIntersecting: boolean }>) => void> = []
let container: HTMLDivElement
let root: Root | null = null
beforeEach(() => {
  intersect = []
  vi.stubGlobal('IntersectionObserver', class {
    constructor(cb: (e: Array<{ isIntersecting: boolean }>) => void) { intersect.push(cb) }
    observe() {} disconnect() {} unobserve() {}
  })
  renders = 0
  container = document.createElement('div')
  document.body.appendChild(container)
})
afterEach(() => { act(() => root?.unmount()); root = null; container.remove(); vi.unstubAllGlobals() })

async function hydratePage() {
  // The server render runs where `window` exists (jsdom); hide it so the component takes the server's path.
  const w = globalThis.window
  vi.stubGlobal('window', undefined)
  const html = renderToString(<Page />)
  vi.stubGlobal('window', w)
  container.innerHTML = html
  renders = 0
  const recoverable: unknown[] = []
  await act(async () => { root = hydrateRoot(container, <Page />, { onRecoverableError: (e) => recoverable.push(e) }) })
  return { html, recoverable }
}

describe('FrozenUntilNear', () => {
  // ⛔ FIRST in the file on purpose: no region has hydrated in this module yet — the state round 3's first cut (a module flag
  // cleared by the first region's effect) got wrong.
  it('a client mount with NO hydration before it renders at once (landed on a page without a region, then went home in the app)', async () => {
    const { createRoot } = await import('react-dom/client')
    root = createRoot(container)
    await act(async () => { root!.render(<Page />) })
    expect(container.querySelector('#app-footer')!.textContent).toBe('value servertap')
    expect(container.querySelector('#app-footer')!.hasAttribute('data-frozen')).toBe(false)
  })

  it('the server renders the region whole', async () => {
    const { html } = await hydratePage()
    expect(html).toContain('<footer id="app-footer" class="f"><p data-x="">value server</p><button type="button">tap</button></footer>')
  })

  it('hydration keeps the server HTML and runs nothing inside; a context change above reaches nothing', async () => {
    const { recoverable } = await hydratePage()
    const footer = container.querySelector('#app-footer')!
    expect(renders).toBe(0)
    expect(footer.innerHTML).toBe('<p data-x="">value server</p><button type="button">tap</button>')
    expect(footer.hasAttribute('data-frozen')).toBe(true)
    expect(recoverable).toEqual([])
    await act(async () => { setOuter('client') })
    expect(renders).toBe(0)
    expect(footer.textContent).toBe('value servertap')
    expect(container.querySelector('#app-footer')).toBe(footer)
  })

  it('near the screen: the children render once, in the SAME element, with no second copy', async () => {
    await hydratePage()
    const footer = container.querySelector('#app-footer')!
    await act(async () => { setOuter('client') })
    await act(async () => { for (const cb of intersect) cb([{ isIntersecting: true }]) })
    expect(renders).toBeGreaterThan(0)
    expect(container.querySelector('#app-footer')).toBe(footer)
    expect(footer.querySelectorAll('p').length).toBe(1)
    expect(footer.textContent).toBe('value clienttap')
    expect(footer.hasAttribute('data-frozen')).toBe(false)
  })

  it('a touch inside wakes it; focus inside comes back to the same place', async () => {
    await hydratePage()
    const footer = container.querySelector('#app-footer')!
    ;(footer.querySelector('button') as HTMLButtonElement).focus()
    await act(async () => { footer.querySelector('button')!.dispatchEvent(new Event('pointerdown', { bubbles: true })) })
    expect(renders).toBeGreaterThan(0)
    expect(footer.querySelectorAll('button').length).toBe(1)
    expect(document.activeElement).toBe(footer.querySelector('button'))
  })

  it('not intersecting yet: still frozen', async () => {
    await hydratePage()
    await act(async () => { for (const cb of intersect) cb([{ isIntersecting: false }]) })
    expect(renders).toBe(0)
  })

  it('after the page has hydrated, a newly mounted region renders at once (a client navigation never sees it frozen)', async () => {
    await hydratePage()
    const extra = document.createElement('div')
    document.body.appendChild(extra)
    const { createRoot } = await import('react-dom/client')
    const r2 = createRoot(extra)
    await act(async () => { r2.render(<FrozenUntilNear><Inside /></FrozenUntilNear>) })
    expect(extra.textContent).toBe('value servertap')
    act(() => r2.unmount())
    extra.remove()
  })

  it('a frozenWhen that stops matching on a re-render hands the region over in that commit (a search on the phone home)', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q === '(max-width: 39.99rem)', media: q, addEventListener() {}, removeEventListener() {} }))
    let setWhen: (q: string) => void = () => {}
    function Grid() {
      const [when, set] = useState('(max-width: 39.99rem)')
      useEffect(() => { setWhen = set }, [])
      return <FrozenUntilNear frozenWhen={when} id="g"><Inside /></FrozenUntilNear>
    }
    const w = globalThis.window
    vi.stubGlobal('window', undefined)
    const html = renderToString(<Grid />)
    vi.stubGlobal('window', w)
    container.innerHTML = html
    renders = 0
    await act(async () => { root = hydrateRoot(container, <Grid />) })
    const g = container.querySelector('#g')!
    expect(renders).toBe(0)
    expect(g.hasAttribute('data-frozen')).toBe(true)
    await act(async () => { setWhen('not all') })
    expect(renders).toBeGreaterThan(0)
    expect(container.querySelector('#g')).toBe(g)
    expect(g.querySelectorAll('p').length).toBe(1)
    expect(g.hasAttribute('data-frozen')).toBe(false)
  })

  it('frozenWhen: frozen only where the media query matches at hydration', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q === '(min-width: 40rem)', media: q, addEventListener() {}, removeEventListener() {} }))
    function Two() {
      return <><FrozenUntilNear frozenWhen="(min-width: 40rem)" id="a"><Inside /></FrozenUntilNear><FrozenUntilNear frozenWhen="(max-width: 39.99rem)" id="b"><Inside /></FrozenUntilNear></>
    }
    const w = globalThis.window
    vi.stubGlobal('window', undefined)
    const html = renderToString(<Two />)
    vi.stubGlobal('window', w)
    container.innerHTML = html
    renders = 0
    await act(async () => { root = hydrateRoot(container, <Two />) })
    expect(renders).toBe(1) // only #b (its query does not match) hydrated; #a stays the server's
    expect(container.querySelector('#a')!.hasAttribute('data-frozen')).toBe(true)
    expect(container.querySelector('#b')!.hasAttribute('data-frozen')).toBe(false)
  })
})

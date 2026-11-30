// @vitest-environment jsdom
/** When the phone home's grid may stay frozen through the load (round 3, 2026-11-30): a fresh visit with nothing to restore. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { freezeHomeGridOnLoad } from './home-grid-freeze'

let navType: string | null = 'navigate'
beforeEach(() => {
  navType = 'navigate'
  sessionStorage.clear()
  vi.spyOn(performance, 'getEntriesByType').mockImplementation((t: string) => (t === 'navigation' && navType ? [{ type: navType }] : []) as unknown as PerformanceEntryList)
})
afterEach(() => { vi.restoreAllMocks(); sessionStorage.clear() })

describe('freezeHomeGridOnLoad', () => {
  it('a fresh visit to the undirected home with nothing waiting: frozen', () => {
    expect(freezeHomeGridOnLoad(true)).toBe(true)
  })
  it('never off the undirected home (a search, a category, a storefront: the grid is the first screen)', () => {
    expect(freezeHomeGridOnLoad(false)).toBe(false)
  })
  it('a Back/Forward or a reload may restore the feed to a card: not frozen', () => {
    navType = 'back_forward'
    expect(freezeHomeGridOnLoad(true)).toBe(false)
    navType = 'reload'
    expect(freezeHomeGridOnLoad(true)).toBe(false)
  })
  it('a card-tap snapshot waiting (a fresh visit restores it too): not frozen', () => {
    sessionStorage.setItem('eno:feed-snap', '{}')
    expect(freezeHomeGridOnLoad(true)).toBe(false)
  })
  it('no navigation entry: not frozen', () => {
    navType = null
    expect(freezeHomeGridOnLoad(true)).toBe(false)
  })
})

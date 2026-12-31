// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HEADER_SEARCH_INPUT_ID, openHeaderSearch } from './header-search'

const field = (shown = true) => {
  const el = document.createElement('input')
  el.id = HEADER_SEARCH_INPUT_ID
  el.getClientRects = () => (shown ? [new DOMRect(0, 0, 10, 10)] : []) as unknown as DOMRectList
  document.body.append(el)
  return el
}
const arrives = (path = '/') => window.history.pushState({}, '', path)

describe('openHeaderSearch', () => {
  beforeEach(() => { vi.useFakeTimers(); arrives('/messages') })
  afterEach(() => { vi.runAllTimers(); vi.useRealTimers(); document.body.replaceChildren(); arrives() })

  it('a page that shows the field: focused in place', () => {
    const el = field()
    const push = vi.fn()
    let opened = 0
    el.addEventListener('focus', () => { opened += 1 })
    openHeaderSearch({ push }, 'en', 'Search')
    expect(document.activeElement).toBe(el)
    expect(openHeaderSearch({ push }, 'en', 'Search')).toBe(true) // focused already (Safari): opened again all the same
    expect(opened).toBe(2)
    expect(push).not.toHaveBeenCalled()
  })
  it('a page without it: the explorer, a field holding the keyboard on the way, then the real one — also when the header is swapped', () => {
    field(false)
    const push = vi.fn()
    openHeaderSearch({ push }, 'en', 'Search')
    expect(push).toHaveBeenCalledWith('/')
    const hold = document.activeElement!
    expect(hold.getAttribute('aria-label')).toBe('Search')
    vi.advanceTimersByTime(500)
    expect(document.activeElement).toBe(hold)
    ;(hold as HTMLInputElement).value = 'sof' // typed while the explorer loads
    hold.dispatchEvent(new Event('input', { bubbles: true }))
    document.getElementById(HEADER_SEARCH_INPUT_ID)!.remove()
    arrives()
    const loading = field()
    vi.advanceTimersByTime(60)
    expect(document.activeElement).toBe(loading)
    expect(loading.value).toBe('sof')
    loading.remove()
    const page = field()
    vi.advanceTimersByTime(60)
    expect(document.activeElement).toBe(page)
    expect(page.value).toBe('sof')
    page.blur() // the person leaves it: it is not taken back
    vi.advanceTimersByTime(200)
    expect(document.activeElement).toBe(document.body)
    vi.advanceTimersByTime(2_000)
    expect(document.querySelectorAll('input')).toHaveLength(1)
  })
  it('the person went elsewhere, or chose another field: nothing is taken from them', () => {
    const lost = vi.fn()
    openHeaderSearch({ push: vi.fn() }, 'en', 'Search', undefined, lost)
    arrives('/help')
    field()
    const other = document.createElement('textarea')
    document.body.append(other)
    other.focus()
    vi.advanceTimersByTime(3_000)
    expect(document.activeElement).toBe(other)
    expect(lost).toHaveBeenCalledTimes(1)
    expect(document.querySelectorAll('input')).toHaveLength(1)
  })
  it('refused by the caller (typed text): the page stays', () => {
    const push = vi.fn()
    expect(openHeaderSearch({ push }, 'en', 'Search', () => false)).toBe(false)
    expect(push).not.toHaveBeenCalled()
    expect(document.querySelector('input')).toBeNull()
  })
})

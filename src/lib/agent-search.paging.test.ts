import { describe, expect, it, vi } from 'vitest'
import { AGENT_LIMIT_DEFAULT, agentSearchUrl, readPaging, relaxedQueries, renderAnswer, searchWithFallback, type AgentListing, type AgentPage } from './agent-search'

/**
 * Netlify AXIS, 2026-12-10, against live eno.vn: the agent search stopped at the first 8 of 62 with no way on, and an
 * over-specific query ("iPhone 15 Pro 256GB Used natural titanium") found only Pro Max listings, or ("… -Max") only guides.
 */
const O = 'https://eno.vn'
const sp = (qs: string) => new URLSearchParams(qs)

describe('paging', () => {
  it('reads page (from 1) or offset, and a limit capped at 20', () => {
    expect(readPaging(sp(''))).toEqual({ offset: 0, limit: AGENT_LIMIT_DEFAULT, byPage: true })
    expect(readPaging(sp('page=3'))).toEqual({ offset: 20, limit: 10, byPage: true })
    expect(readPaging(sp('page=2&limit=5'))).toEqual({ offset: 5, limit: 5, byPage: true })
    expect(readPaging(sp('offset=30&limit=500'))).toEqual({ offset: 30, limit: 20, byPage: false })
    expect(readPaging(sp('page=-4&limit=0'))).toEqual({ offset: 0, limit: 1, byPage: true })
    expect(readPaging(sp('page=abc&offset=-9'))).toEqual({ offset: 0, limit: 10, byPage: false })
  })

  it('the More link is absolute, ready to fetch, in the caller\'s form, spaces as %20', () => {
    expect(agentSearchUrl(O, 'iPhone 15 Pro', 10, readPaging(sp('')))).toBe('https://eno.vn/api/agent-search?q=iPhone%2015%20Pro&page=2')
    expect(agentSearchUrl(O, 'a+b', 40, readPaging(sp('page=4&limit=20')))).toBe('https://eno.vn/api/agent-search?q=a%2Bb&page=3&limit=20')
    expect(agentSearchUrl(O, 'sofa', 25, readPaging(sp('offset=15')))).toBe('https://eno.vn/api/agent-search?q=sofa&offset=25')
  })

  it('renders the page\'s range and a More line; the last page has none', () => {
    const rows: AgentListing[] = [{ title: 'iPhone 15 Pro 128GB', url: `${O}/listings/a`, price: 17000000 }]
    const first = renderAnswer('iPhone 15 Pro', rows, 62, [], { offset: 0, more: `${O}/api/agent-search?q=iPhone%2015%20Pro&page=2` })
    expect(first).toContain('62 live listings match; the first 1:')
    expect(first).toContain('More: https://eno.vn/api/agent-search?q=iPhone%2015%20Pro&page=2')
    const later = renderAnswer('iPhone 15 Pro', rows, 62, [], { offset: 60, more: null })
    expect(later).toContain('62 live listings match; 61–61:')
    expect(later).not.toContain('More:')
    expect(renderAnswer('x', [], 62, [], { offset: 80 })).toContain('No more listings: all 62 matching listings are on the earlier pages.')
    expect(renderAnswer('x', rows, 900, [], { capped: true })).toContain('More listings match than this search pages through')
    // The search's own refusal (an offset past its pages) is the answer, not "no match".
    const refused = renderAnswer('x', [], 0, [], { offset: 400, notice: 'This search pages through the first 220 results only.' })
    expect(refused).toContain('This search pages through the first 220 results only.')
    expect(refused).not.toContain('No live listings')
  })
})

describe('relaxedQueries — the same query with words left out, never the model', () => {
  it('drops the extras from the end, then the size; keeps "iPhone 15 Pro"; condition words go', () => {
    expect(relaxedQueries('iPhone 15 Pro 256GB Used natural titanium')).toEqual([
      'iPhone 15 Pro 256GB natural',
      'iPhone 15 Pro 256GB',
      'iPhone 15 Pro',
    ])
  })

  it('keeps the exclusions and the district on every step', () => {
    expect(relaxedQueries('iphone 15 pro 128gb blue titanium -Max')).toEqual(['iphone 15 pro 128gb blue -max', 'iphone 15 pro 128gb -max', 'iphone 15 pro -max'])
    expect(relaxedQueries('studio balcony gym district 2')).toEqual(['studio balcony district 2', 'studio district 2'])
  })

  it('a query that is all model, or one word, has nothing to relax', () => {
    expect(relaxedQueries('iPhone 15 Pro')).toEqual([])
    expect(relaxedQueries('Galaxy S24 Ultra')).toEqual([])
    expect(relaxedQueries('sofa')).toEqual([])
  })
})

describe('searchWithFallback — the best partial matches for a thin first page', () => {
  const row = (id: string, title: string): AgentListing => ({ title, url: `${O}/listings/${id}`, price: 1 })
  const page = (listings: AgentListing[], total = listings.length, next: number | null = null): AgentPage => ({ total, listings, next_offset: next, capped: false })
  const more = (q: string, off: number) => `${O}/api/agent-search?q=${encodeURIComponent(q)}&offset=${off}`
  const paging = readPaging(sp(''))
  const maxes = [row('m1', 'iPhone 15 Pro Max 256GB Natural Titanium'), row('m2', 'Apple iPhone 15 Pro Max 256GB Natural Titanium')]

  it('only Pro Max for "iPhone 15 Pro …": goes on to the first relaxed query that finds a 15 Pro', async () => {
    const answers: Record<string, AgentPage> = {
      'iPhone 15 Pro 256GB Used natural titanium': page(maxes),
      'iPhone 15 Pro 256GB natural': page([...maxes, row('m3', 'iPhone 15 Pro Max 256GB Natural')]),
      'iPhone 15 Pro 256GB': page([row('p1', 'iPhone 15 Pro 256GB - Used'), ...maxes], 30, 10),
    }
    const search = vi.fn(async (q: string) => answers[q] ?? page([]))
    const { page: p, close } = await searchWithFallback('iPhone 15 Pro 256GB Used natural titanium', paging, search, more)
    expect(p.listings).toEqual(maxes)
    expect(close?.q).toBe('iPhone 15 Pro 256GB')
    expect(close?.listings.map((l) => l.url)).toEqual([`${O}/listings/p1`]) // nothing the first page already showed
    expect(close?.more).toBe(more('iPhone 15 Pro 256GB', 10))
    expect(search).toHaveBeenCalledTimes(3)
    const md = renderAnswer('iPhone 15 Pro 256GB Used natural titanium', p.listings, p.total, [], { close })
    expect(md).toContain('# Close matches')
    expect(md).toContain('these match "iPhone 15 Pro 256GB", with some words left out:')
    expect(md).toContain('## iPhone 15 Pro 256GB - Used')
    expect(md).toContain(`More close matches: ${more('iPhone 15 Pro 256GB', 10)}`)
  })

  it('nothing at all for the strict query: the first relaxed query that finds anything (no model named)', async () => {
    const search = vi.fn(async (q: string) => (q === 'leather sofa' ? page([row('s1', 'Leather sofa, 3 seats')]) : page([])))
    const { page: p, close } = await searchWithFallback('leather sofa green', paging, search, more)
    expect(p.listings).toEqual([])
    expect(close?.q).toBe('leather sofa')
    expect(renderAnswer('leather sofa green', [], 0, [], { close })).toContain('No live listing matches every word')
  })

  it('a full first page with the model on it, and every later page, ask nothing more', async () => {
    const full = page([row('p1', 'iPhone 15 Pro 128GB'), ...maxes], 62, 10)
    const search = vi.fn(async () => full)
    expect((await searchWithFallback('iPhone 15 Pro 128GB natural', paging, search, more)).close).toBeNull()
    expect(search).toHaveBeenCalledTimes(1)
    search.mockClear()
    expect((await searchWithFallback('iPhone 15 Pro 256GB Used natural titanium', readPaging(sp('page=2')), search, more)).close).toBeNull()
    expect(search).toHaveBeenCalledTimes(1)
  })

  it('a close-match search that fails leaves the asked-for page standing (fail-soft)', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const search = vi.fn(async (q: string) => {
      if (q === 'leather sofa green') return page([row('s0', 'Leather sofa green')])
      throw new Error('db down')
    })
    const { page: p, close } = await searchWithFallback('leather sofa green', paging, search, more)
    expect(p.listings).toHaveLength(1)
    expect(close).toBeNull()
    expect(search).toHaveBeenCalledTimes(2)
  })

  it('when no step finds the model, the first step with anything new is shown; at most three more searches', async () => {
    const search = vi.fn(async (q: string) => (q === 'iPhone 15 Pro 256GB Used natural titanium' ? page(maxes) : page([row(q, `iPhone 15 Pro Max ${q}`)])))
    const { close } = await searchWithFallback('iPhone 15 Pro 256GB Used natural titanium', paging, search, more)
    expect(close?.q).toBe('iPhone 15 Pro 256GB natural')
    expect(search).toHaveBeenCalledTimes(4)
  })
})

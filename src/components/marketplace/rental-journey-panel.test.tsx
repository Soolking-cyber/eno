// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderToString } from 'react-dom/server'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { LanguageProvider } from '@/context/language-context'
import { decideJourney, journeySearch, type JourneyState, type StockProbe } from '@/lib/rental-journey'
import type { RentCheckData } from '@/lib/rent-check'
import { RentalJourneyPanel } from './rental-journey-panel'
import { JourneyPendingProvider, useJourneyPending } from '@/components/marketplace/rental-journey-pending'

afterEach(() => { cleanup(); vi.unstubAllGlobals(); window.history.replaceState(null, '', '/') })

vi.mock('@/lib/rental-journey-beacon', () => ({ beaconJourney: () => {} }))

const data: RentCheckData = { asOf: '2026-12-10T00:00:00Z', districts: [{ slug: 'd1', en: 'District 1', vi: 'Quận 1', cells: { br1: { low: 9_000_000, median: 12_000_000, high: 15_000_000, n: 12 } } }, { slug: 'd3', en: 'District 3', vi: 'Quận 3', cells: {} }] }
const names = { d1: { en: 'District 1', vi: 'Quận 1' }, d3: { en: 'District 3', vi: 'Quận 3' } }
const namesAll = { ...names, 'phu-nhuan': { en: 'Phu Nhuan', vi: 'Phú Nhuận' } }
const probe = (o: Partial<StockProbe>): StockProbe => ({ exact: 0, cheapest: null, unknownBedrooms: 0, nearby: [], adjacent: [], ...o })
const html = (lang: 'en' | 'vi', s: JourneyState, p: StockProbe | null) =>
  renderToString(
    <LanguageProvider initialLang={lang} initialViDict={{}}>
      <RentalJourneyPanel state={s} verdict={decideJourney(data, s, p)} asOf="10 December 2026" names={namesAll} pageSlugs={['d1', 'd3']} savedSearch={journeySearch(s) as Record<string, unknown>} />
    </LanguageProvider>,
  )
const links = (h: string) => [...h.matchAll(/<a [^>]*>/g)].map((m) => m[0])

describe('the rental journey panel', () => {
  const s: JourneyState = { district: 'd1', kind: 'br1', budget: 12_000_000 }
  it('a match: says so, links the filtered homes (nofollow) and explains the data', () => {
    const h = html('en', s, probe({ exact: 3 }))
    expect(h).toContain('data-journey-stock="match"')
    expect(h).toContain('asking rents')
    expect(h).toContain('10 December 2026')
    expect(h).toContain('12') // the eligible sample
    expect(h).toContain('can differ')
    // the followed district page link lives on the result card (calculator), not here: this panel adds only the nofollow filtered link
    const l = links(h)
    expect(l).toHaveLength(1)
    expect(l[0]).not.toContain('href="/c/rentals/d1"')
    expect(l[0]).toContain('rel="nofollow"')
    expect(l[0]).toContain('district=d1')
    expect(l[0]).toContain('priceMax=12000000')
  })
  it('no match: first says nothing matches, then alternatives as separate links, then a consent-gated save (unticked, disabled)', () => {
    const h = html('en', s, probe({ nearby: [{ slug: 'phu-nhuan', n: 4 }], adjacent: [{ kind: 'studio', n: 2 }], cheapest: 13_500_000 }))
    expect(h).toContain('No active home matches exactly')
    expect(h.indexOf('No active home matches')).toBeLessThan(h.indexOf('Phu Nhuan'))
    expect(h).toContain('Nothing below has been added to your search')
    expect(h).toContain('13,500,000')
    expect(h).toMatch(/Save this search to my account and alert me[^<]*not shared with sellers/)
    expect(h).toContain('aria-checked="false"')
    expect(h).not.toContain('aria-checked="true"')
    expect(h).toMatch(/<button[^>]*disabled[^>]*>[^<]*Save and alert me/)
    // Phu Nhuan has no printed cell here (below the floor): only the filtered, nofollow link. District 1/3 pages are at the floor: followed.
    const l = links(h)
    expect(l.filter((a) => a.includes('/c/rentals/')).every((a) => !a.includes('nofollow'))).toBe(true)
    expect(l.filter((a) => !a.includes('/c/rentals/')).every((a) => a.includes('rel="nofollow"'))).toBe(true)
    expect(l.some((a) => a.includes('phu-nhuan') && a.includes('/c/rentals/'))).toBe(false)
  })
  it('an unreadable stock check is "cannot check", not "no homes"', () => {
    const h = html('en', s, null)
    expect(h).toContain('data-journey-stock="unknown"')
    expect(h).toContain('We cannot check what is listed right now')
    expect(h).not.toContain('No active home matches')
  })
  it('too few listings: says uncertain and prints no range', () => {
    const h = html('en', { district: 'd3', kind: 'br2', budget: null }, probe({ exact: 2 }))
    expect(h).toContain('Fewer than 10 eligible listings')
    expect(h).toContain('uncertain')
  })
  it('Vietnamese renders Vietnamese with the place name as written', () => {
    const h = html('vi', s, probe({ nearby: [{ slug: 'phu-nhuan', n: 4 }] }))
    expect(h).toContain('Hiện không có căn đang đăng nào khớp')
    expect(h).toContain('Phú Nhuận')
    expect(h).not.toContain('No active home')
  })
})

describe('the saved requirement belongs to one pick', () => {
  const view = (st: JourneyState) => (
    <LanguageProvider initialLang="en" initialViDict={{}}>
      <RentalJourneyPanel state={st} verdict={decideJourney(data, st, probe({}))} asOf="10 December 2026" names={namesAll} pageSlugs={['d1', 'd3']} savedSearch={journeySearch(st) as Record<string, unknown>} />
    </LanguageProvider>
  )
  it('after saving for one district, switching to another shows an unticked, unsaved box again', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200 })))
    const { rerender } = render(view({ district: 'd1', kind: 'br1', budget: 12_000_000 }))
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(screen.getByRole('button', { name: /Save and alert me/ }))
    await waitFor(() => expect(screen.getByRole('status').textContent).toMatch(/Saved\./))
    rerender(view({ district: 'd3', kind: 'br1', budget: 12_000_000 }))
    expect(screen.getByRole('status').textContent).not.toMatch(/Saved\./)
    expect(screen.getByRole('checkbox').getAttribute('aria-checked')).toBe('false')
    expect((screen.getByRole('button', { name: /Save and alert me/ }) as HTMLButtonElement).disabled).toBe(true)
    cleanup()
    vi.unstubAllGlobals()
  })
})

const GO = 'go'
describe('a new pick that has not landed yet (a transition is in flight, the props are still the old pick)', () => {
  const old: JourneyState = { district: 'd1', kind: 'br1', budget: 12_000_000 }
  const next: JourneyState = { district: 'd3', kind: 'br1', budget: 12_000_000 }
  let land: () => void = () => {}
  /** Stands in for the checker: starts a navigation that resolves only when the test says the new props rendered. */
  function Go() {
    const { start } = useJourneyPending()
    return <button type="button" onClick={() => start(() => new Promise<void>((r) => { land = r }))}>{GO}</button>
  }
  const view = (st: JourneyState, p: StockProbe, provider = true) => {
    const inner = (
      <>
        <Go />
        <RentalJourneyPanel state={st} verdict={decideJourney(data, st, p)} asOf="10 December 2026" names={namesAll} pageSlugs={['d1', 'd3']} savedSearch={journeySearch(st) as Record<string, unknown>} />
      </>
    )
    return <LanguageProvider initialLang="en" initialViDict={{}}>{provider ? <JourneyPendingProvider>{inner}</JourneyPendingProvider> : inner}</LanguageProvider>
  }
  const save = () => screen.getByRole('button', { name: /Save and alert me/ }) as HTMLButtonElement
  const pendingSection = () => document.querySelector('section[data-journey-pending="1"]')
  it('while in flight: Save is disabled and posts nothing, the filtered links are plain text, a status says why; after it lands, Save posts the NEW district', async () => {
    const f = vi.fn(async () => new Response('{}', { status: 200 })); vi.stubGlobal('fetch', f)
    const { rerender } = render(view(old, probe({ nearby: [{ slug: 'phu-nhuan', n: 4 }], adjacent: [{ kind: 'studio', n: 2 }] })))
    fireEvent.click(screen.getByRole('checkbox'))
    expect(save().disabled).toBe(false)
    fireEvent.click(screen.getByText('go'))
    await waitFor(() => expect(pendingSection()).not.toBeNull())
    expect(save().disabled).toBe(true)
    fireEvent.click(save())
    expect(f).not.toHaveBeenCalled()
    expect(screen.getAllByRole('status').some((e) => e.textContent === 'Updating for your new pick…')).toBe(true)
    expect(document.querySelector('section')?.getAttribute('aria-busy')).toBe('true')
    expect(document.querySelectorAll('a[href*="district=d1"], a[href*="district=phu-nhuan"], a[href*="attr_bedrooms"]').length).toBe(0)
    // the new pick lands: the URL and the props are the new pick
    window.history.replaceState(null, '', '/?district=d3&subcategory=apartment-rental&attr_bedrooms=1&priceMax=12000000')
    await act(async () => { land() })
    rerender(view(next, probe({})))
    await waitFor(() => expect(pendingSection()).toBeNull())
    expect(document.querySelector('section')?.getAttribute('aria-busy')).toBe('false')
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(save())
    await waitFor(() => expect(f).toHaveBeenCalledTimes(1))
    expect(JSON.parse((f.mock.calls[0] as unknown as [string, { body: string }])[1].body).params).toMatchObject({ district: 'd3' })
  })
  it('Save stores what the panel shows, and nothing when the address bar names another pick', async () => {
    const f = vi.fn(async () => new Response('{}', { status: 200 })); vi.stubGlobal('fetch', f)
    // the address bar says District 3, the panel still shows District 1: neither is saved, the reader is told to try again
    window.history.replaceState(null, '', '/?district=d3&subcategory=apartment-rental&attr_bedrooms=1')
    const first = render(view(old, probe({})))
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(save())
    await waitFor(() => expect(screen.getByText('We could not save it. Try again in a moment.')).toBeTruthy())
    expect(f).not.toHaveBeenCalled()
    first.unmount()
    // they agree (the budget and the bedroom class too): the panel's own search is posted
    window.history.replaceState(null, '', '/?district=d1&subcategory=apartment-rental&attr_bedrooms=1&priceMax=12000000')
    render(view(old, probe({})))
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(save())
    await waitFor(() => expect(f).toHaveBeenCalledTimes(1))
    expect(JSON.parse((f.mock.calls[0] as unknown as [string, { body: string }])[1].body).params).toEqual(journeySearch(old))
    // no journey key in the address bar (nothing disagrees): the panel's search again
    window.history.replaceState(null, '', '/')
    cleanup()
    render(view(old, probe({})))
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(save())
    await waitFor(() => expect(f).toHaveBeenCalledTimes(2))
    expect(JSON.parse((f.mock.calls[1] as unknown as [string, { body: string }])[1].body).params).toEqual(journeySearch(old))
  })
  it('unmounted mid-transition, then mounted again with another state: not pending', async () => {
    const first = render(view(old, probe({ exact: 2 })))
    fireEvent.click(screen.getByText('go'))
    await waitFor(() => expect(pendingSection()).not.toBeNull())
    first.unmount()
    render(view(next, probe({ exact: 1 })))
    expect(pendingSection()).toBeNull()
    expect(screen.queryByText('Updating for your new pick…')).toBeNull()
  })
  it('without a provider (flag off): never pending, start just runs the navigation', () => {
    render(view(old, probe({ exact: 2 }), false))
    fireEvent.click(screen.getByText('go'))
    expect(pendingSection()).toBeNull()
    expect(document.querySelector('section')?.getAttribute('aria-busy')).toBe('false')
    expect(screen.getAllByRole('link').some((a) => a.getAttribute('href')?.includes('district=d1'))).toBe(true)
  })
})

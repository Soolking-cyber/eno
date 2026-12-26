// @vitest-environment jsdom
import { cleanup, render, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CurrencyProvider } from '@/context/currency-context'
import { LanguageProvider } from '@/context/language-context'
import { installFakeIntersectionObserver } from '@/test/fake-intersection-observer'
import { inTurn, MapRow, varied } from './map-row'

beforeEach(() => { installFakeIntersectionObserver(); vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} }); vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} })) })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('the row of a tapped area', () => {
  it('takes the places and the buildings in turn, nobody twice', () => {
    const l = (...ids: string[]) => ids.map((id) => ({ id }))
    expect(inTurn([l('a', 'b', 'c'), l('x', 'a')], 4).map((r) => r.id)).toEqual(['a', 'x', 'b', 'c'])
    expect(inTurn([l('a', 'b', 'c'), l('x', 'y')], 3).map((r) => r.id)).toEqual(['a', 'x', 'b'])
  })
  it('shows each employer once before anyone twice, those with a logo first, and loses nobody', () => {
    const j = (id: string, jobEmployer: string) => ({ id, title: id, jobEmployer, listingType: 'job' })
    const rows = [j('a', 'ASQ'), j('s1', 'Sedbergh'), j('s2', 'Sedbergh'), j('i', 'ILA')]
    expect(varied(rows, (r) => r.jobEmployer !== 'ASQ').map((r) => r.id)).toEqual(['s1', 'i', 'a', 's2'])
  })
  it('never puts a job with a logo before the homes it stands among', () => {
    const rows = [{ title: 'home' }, { title: 'job', jobEmployer: 'ILA', listingType: 'job' }]
    expect(varied(rows, (r) => !!r.jobEmployer).map((r) => r.title)).toEqual(['home', 'job'])
  })
  it('keeps the list\'s order where nothing repeats', () => {
    const rows = [{ title: 'x' }, { title: 'y' }, { title: 'x' }]
    expect(varied(rows, () => false).map((r) => r.title)).toEqual(['x', 'y', 'x'])
    expect(varied([rows[0], rows[2], rows[1]], () => false).map((r) => r.title)).toEqual(['x', 'y', 'x'])
  })
  it('gives the map its buttons back when there is nothing to show, or it cannot be read', async () => {
    for (const load of [async () => [], async () => { throw new Error('offline') }]) {
      const onEmpty = vi.fn()
      render(<LanguageProvider><CurrencyProvider><MapRow load={load} loadKey="k" onOpenListing={() => {}} onEmpty={onEmpty} /></CurrencyProvider></LanguageProvider>)
      await waitFor(() => expect(onEmpty).toHaveBeenCalledTimes(1)); cleanup()
    }
  })
})

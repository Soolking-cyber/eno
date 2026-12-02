// @vitest-environment jsdom
/** A SERVER RATE MEANS A DEFAULT VIEWER'S PRICES ARE IN THE FIRST PAINT AND NEVER RE-RENDER (speed audit, 2026-11-03). */
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { CurrencyProvider, useCurrency } from './currency-context'

const SEED = 1 / 26_000
const SEEDS = { USD: SEED }
const reader = vi.hoisted(() => ({ lang: 'en' }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: reader.lang }) }))
let renders = 0
const Probe = () => {
  const { rates, ratesPending, currency, setCurrency } = useCurrency()
  renders++
  return <button onClick={() => setCurrency('EUR')} data-testid="p" data-usd={rates.USD ?? ''} data-eur={rates.EUR ?? ''} data-pending={String(ratesPending)} data-cur={currency} />
}
const p = () => screen.getByTestId('p').dataset
const fxAnswers = (rates: Record<string, number>) => vi.fn(async () => ({ json: async () => ({ rates }) }))
const settle = async () => { await act(async () => { await vi.advanceTimersByTimeAsync(5000) }) }

beforeEach(() => { vi.useFakeTimers(); localStorage.clear(); renders = 0; reader.lang = 'en'; vi.stubGlobal('requestIdleCallback', undefined) })
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals() })

describe('CurrencyProvider with a server rate', () => {
  it('starts with the rate and nothing pending, the same on the server and the first client render', () => {
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED }))
    render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    expect(p().usd).toBe(String(SEED))
    expect(p().pending).toBe('false')
  })

  it('a fresh rate within 1% re-renders nothing, and the table is still there for a switch', async () => {
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED * 1.005, EUR: 0.00003 }))
    render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    const afterMount = renders
    await settle()
    expect(renders).toBe(afterMount)
    expect(p().usd).toBe(String(SEED))
    fireEvent.click(screen.getByTestId('p'))
    expect(p().cur).toBe('EUR')
    expect(p().eur).toBe('0.00003')
  })

  it('past 1% the real rate wins: the seed is an approximation, not a price', async () => {
    const fresh = SEED * 1.05
    vi.stubGlobal('fetch', fxAnswers({ USD: fresh, EUR: 0.00003 }))
    render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    await settle()
    expect(p().usd).toBe(String(fresh))
  })

  it('picking a currency before the table arrived fetches it now', async () => {
    const f = fxAnswers({ USD: SEED, EUR: 0.00003 })
    vi.stubGlobal('fetch', f)
    render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    expect(f).not.toHaveBeenCalled()
    fireEvent.click(screen.getByTestId('p'))
    expect(f).toHaveBeenCalledOnce()
    await act(async () => { await vi.advanceTimersByTimeAsync(0) })
    expect(p().eur).toBe('0.00003')
  })

  it('a viewer who stored another currency gets the full table as before', async () => {
    localStorage.setItem('eno-currency', 'EUR')
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED, EUR: 0.00003 }))
    render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    await settle()
    expect(p().cur).toBe('EUR')
    expect(p().eur).toBe('0.00003')
    expect(fetch).toHaveBeenCalledOnce()
  })
})

describe('CurrencyProvider with no server rate', () => {
  it('behaves as it always did: pending, then the table', async () => {
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED, EUR: 0.00003 }))
    render(<CurrencyProvider><Probe /></CurrencyProvider>)
    expect(p().pending).toBe('true')
    expect(p().usd).toBe('')
    await settle()
    expect(p().pending).toBe('false')
    expect(p().usd).toBe(String(SEED))
  })

  it("a language brings its currency, with no pick stored", async () => {
    reader.lang = 'ru'
    const f = fxAnswers({ USD: SEED, RUB: 0.0031, EUR: 0.00003 })
    vi.stubGlobal('fetch', f)
    const view = render(<CurrencyProvider seed={{ USD: SEED, RUB: 0.0031 }}><Probe /></CurrencyProvider>)
    expect(p().cur).toBe('RUB') // the first render, so a /ru/ page is drawn with it
    await settle()
    expect(localStorage.getItem('eno-currency')).toBeNull()
    // Another language in place: its currency, and the table it needs.
    reader.lang = 'fr'
    view.rerender(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    await settle()
    expect(p().cur).toBe('EUR')
    expect(p().eur).toBe('0.00003')
  })

  it("the reader's own pick wins over the language's, until it is forgotten", async () => {
    reader.lang = 'ru'
    localStorage.setItem('eno-currency', 'EUR')
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED, RUB: 0.0031, EUR: 0.00003, KRW: 0.05 }))
    const view = render(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    await settle()
    expect(p().cur).toBe('EUR')
    localStorage.removeItem('eno-currency') // what setLang does when another language is chosen
    reader.lang = 'ko'
    view.rerender(<CurrencyProvider seed={SEEDS}><Probe /></CurrencyProvider>)
    await settle()
    expect(p().cur).toBe('KRW')
  })

  it('a refresh that sends equal rates as a new object changes nothing and asks for nothing', async () => {
    const f = fxAnswers({ USD: SEED, EUR: 0.00003 })
    vi.stubGlobal('fetch', f)
    const view = render(<CurrencyProvider seed={{ USD: SEED }}><Probe /></CurrencyProvider>)
    await settle()
    const asked = f.mock.calls.length
    view.rerender(<CurrencyProvider seed={{ USD: SEED }}><Probe /></CurrencyProvider>)
    await settle()
    expect(f.mock.calls.length).toBe(asked)
    fireEvent.click(screen.getByTestId('p'))
    expect(p().eur).toBe('0.00003')
  })

  it("coming back to the language's currency takes the fresh rate, not the old seeded one", async () => {
    reader.lang = 'ru'
    localStorage.setItem('eno-currency', 'VND')
    vi.stubGlobal('fetch', fxAnswers({ USD: SEED, RUB: 0.0031 * 1.05, EUR: 0.00003 }))
    const Rub = () => { const { rates, setCurrency } = useCurrency(); return <button data-testid="rub" data-rub={rates.RUB ?? ''} onClick={() => setCurrency('RUB')} /> }
    render(<CurrencyProvider seed={{ USD: SEED, RUB: 0.0031 }}><Rub /></CurrencyProvider>)
    await settle()
    expect(screen.getByTestId('rub').dataset.rub).toBe('0.0031')
    fireEvent.click(screen.getByTestId('rub'))
    expect(screen.getByTestId('rub').dataset.rub).toBe(String(0.0031 * 1.05))
  })
})

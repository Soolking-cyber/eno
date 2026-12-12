// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { LanguageProvider } from '@/context/language-context'
import type { RentCheckData } from '@/lib/rent-check'

/** The budget field and the confirmed budget never disagree (commit gate round 1, finding 4). */
const replace = vi.hoisted(() => vi.fn())
vi.mock('next/navigation', () => ({ useRouter: () => ({ replace, push: () => {}, refresh: () => {} }) }))
const { RentChecker } = await import('./calculator')

const data: RentCheckData = { asOf: '2026-12-10T00:00:00Z', districts: [{ slug: 'd1', en: 'District 1', vi: 'Quận 1', cells: { br1: { low: 9_000_000, median: 12_000_000, high: 15_000_000, n: 12 } } }] }
const view = () => render(
  <LanguageProvider initialLang="en" initialViDict={{}}>
    <RentChecker data={data} start={null} initial={{ district: 'd1', kind: 'br1', budget: 15_000_000 }} />
  </LanguageProvider>,
)
const last = () => String(replace.mock.calls.at(-1)?.[0] ?? '')

beforeEach(() => { replace.mockClear(); vi.stubGlobal('sessionStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} }) })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('the rent check budget field', () => {
  it.each(['900,000', '0', '900000000'])('%s is flagged in the field and clears the confirmed budget (field and URL agree)', (typed) => {
    view()
    const f = screen.getByLabelText(/Your monthly budget/)
    fireEvent.focus(f)
    fireEvent.change(f, { target: { value: typed } })
    fireEvent.blur(f)
    expect(screen.getByRole('alert').textContent).toMatch(/budget|too|large|amount/i)
    expect(last()).not.toContain('priceMax')
  })
  it('an in-range figure is confirmed and shows no error', () => {
    view()
    const f = screen.getByLabelText(/Your monthly budget/)
    fireEvent.focus(f)
    fireEvent.change(f, { target: { value: '12tr' } })
    fireEvent.blur(f)
    expect(screen.queryByRole('alert')).toBeNull()
    expect(last()).toContain('priceMax=12000000')
  })
})

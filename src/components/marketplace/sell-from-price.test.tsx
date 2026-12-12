// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import vectors from '@/lib/tools/test-vectors.json'
import used from '@/content/tools/used-item-asking-price-calculator.json'
import type { CalculatorSpec } from '@/lib/tools/spec'
import { HANDOFF_KEY } from '@/lib/price-handoff'

/** The "Ready to sell it?" panel beside the asking-price calculator (task 17): beside direct posting, never instead of it. */
const lang = vi.hoisted(() => ({ value: 'en' as 'en' | 'vi' }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: lang.value, tr: (en: string, viText?: string) => (lang.value === 'vi' && viText ? viText : en) }),
}))
// Base UI's select needs a real pointer; a native <select> stands in for it here (the panel's own logic is what is under test).
vi.mock('@/components/marketplace/rent-tool-fields', async (orig) => ({
  ...(await orig<typeof import('@/components/marketplace/rent-tool-fields')>()),
  SelectField: ({ id, label, value, onChange, choices }: { id: string; label: string; value: string; onChange: (v: string) => void; choices: { value: string; label: string }[] }) => (
    <label>{label}<select id={id} value={value} onChange={(e) => onChange(e.target.value)}><option value="" />{choices.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}</select></label>
  ),
}))
const memory = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k), clear: () => m.clear() } }
const assign = vi.hoisted(() => vi.fn())
vi.mock('next/navigation', () => ({ useRouter: () => ({ push: assign }) }))
const { GeneratedToolCalculator } = await import('@/app/[lang]/tools/[slug]/calculator')
const USED = used as unknown as CalculatorSpec

beforeEach(() => {
  lang.value = 'en'
  vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '1')
  vi.stubGlobal('localStorage', memory())
  assign.mockClear()
})
afterEach(() => { cleanup(); vi.unstubAllEnvs() })

describe('sell-it panel release control', () => {
  it('default OFF: the used-item tool shows no "price it and post" panel (the tool as before)', () => {
    vi.unstubAllEnvs()
    render(<GeneratedToolCalculator spec={USED} />)
    expect(screen.queryByText('Ready to sell it?')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Continue to post with this price' })).toBeNull()
  })
  it('NEXT_PUBLIC_SELLER_PRICE_HANDOFF=1: the panel is there', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    expect(screen.getByText('Ready to sell it?')).toBeTruthy()
  })
})

describe('sell-it panel', () => {
  it('carries ONLY the confirmed values: nothing before the tick, then one stored hand-off and a /post link with no personal data', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    const go = screen.getByRole('button', { name: 'Continue to post with this price' }) as HTMLButtonElement
    fireEvent.click(screen.getByRole('radio', { name: /Suggested asking price: / }))
    fireEvent.change(screen.getByLabelText(/What are you selling/), { target: { value: 'iPhone 13 128GB' } })
    fireEvent.change(screen.getByLabelText(/Kind of item/), { target: { value: 'electronics/phones-tablets' } })
    fireEvent.change(screen.getByLabelText('Condition', { selector: 'select' }), { target: { value: 'used' } })
    fireEvent.change(screen.getByLabelText(/Defects buyers should know/), { target: { value: 'Scratch on the back' } })
    expect(go.disabled).toBe(true) // everything but the confirmation
    fireEvent.click(go)
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    fireEvent.click(screen.getByRole('checkbox'))
    expect(go.disabled).toBe(false)
    fireEvent.click(go)
    const saved = JSON.parse(localStorage.getItem(HANDOFF_KEY)!)
    expect(saved).toMatchObject({ v: 1, currency: 'VND', condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back' })
    expect(Number.isInteger(saved.price) && saved.price > 0).toBe(true)
    expect(assign).toHaveBeenCalledWith('/post?from=price')
  })
  it('another amount the seller types is what is carried (not the suggestion)', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    fireEvent.click(screen.getByRole('radio', { name: 'Another amount' }))
    fireEvent.change(screen.getByLabelText('Your amount in đồng'), { target: { value: '7.5tr' } })
    fireEvent.change(screen.getByLabelText(/What are you selling/), { target: { value: 'Sofa, grey' } })
    fireEvent.change(screen.getByLabelText(/Kind of item/), { target: { value: 'furniture-appliances' } })
    fireEvent.change(screen.getByLabelText('Condition', { selector: 'select' }), { target: { value: 'like_new' } })
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(screen.getByRole('button', { name: 'Continue to post with this price' }))
    expect(JSON.parse(localStorage.getItem(HANDOFF_KEY)!)).toMatchObject({ price: 7_500_000, categorySlug: 'furniture-appliances', condition: 'like_new' })
    expect(JSON.parse(localStorage.getItem(HANDOFF_KEY)!).subcategorySlug).toBeUndefined()
  })
  it('a confirmation does not survive an edit: changing the price, name, kind, condition or defects un-ticks it', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    const go = screen.getByRole('button', { name: 'Continue to post with this price' }) as HTMLButtonElement
    fireEvent.click(screen.getByRole('radio', { name: /Suggested asking price: / }))
    fireEvent.change(screen.getByLabelText(/What are you selling/), { target: { value: 'Sofa, grey' } })
    fireEvent.change(screen.getByLabelText(/Kind of item/), { target: { value: 'furniture-appliances' } })
    fireEvent.change(screen.getByLabelText('Condition', { selector: 'select' }), { target: { value: 'used' } })
    const edits: (() => void)[] = [
      () => fireEvent.click(screen.getByRole('radio', { name: /Lowest acceptable price: / })),
      () => fireEvent.change(screen.getByLabelText(/What are you selling/), { target: { value: 'Sofa, grey, 3 seats' } }),
      () => fireEvent.change(screen.getByLabelText(/Kind of item/), { target: { value: 'sports' } }),
      () => fireEvent.change(screen.getByLabelText('Condition', { selector: 'select' }), { target: { value: 'like_new' } }),
      () => fireEvent.change(screen.getByLabelText(/Defects buyers should know/), { target: { value: 'A stain' } }),
    ]
    for (const edit of edits) {
      fireEvent.click(screen.getByRole('checkbox'))
      expect(go.disabled).toBe(false)
      edit()
      expect(go.disabled).toBe(true)
      expect(screen.getByRole('checkbox').getAttribute('aria-checked')).toBe('false')
    }
  })
  it('a browser that will not store the price says so and does not navigate', () => {
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => { throw new Error('blocked') }, removeItem: () => {}, clear: () => {} })
    render(<GeneratedToolCalculator spec={USED} />)
    fireEvent.click(screen.getByRole('radio', { name: /Suggested asking price: / }))
    fireEvent.change(screen.getByLabelText(/What are you selling/), { target: { value: 'Lamp' } })
    fireEvent.change(screen.getByLabelText(/Kind of item/), { target: { value: 'furniture-appliances' } })
    fireEvent.change(screen.getByLabelText('Condition', { selector: 'select' }), { target: { value: 'used' } })
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(screen.getByRole('button', { name: 'Continue to post with this price' }))
    expect(screen.getByRole('alert').textContent).toContain('will not keep the price')
    expect(assign).not.toHaveBeenCalled()
  })
  it('appears only on the used-item pricing tool; other tools are unchanged', () => {
    render(<GeneratedToolCalculator spec={vectors.spec as unknown as CalculatorSpec} />)
    expect(screen.queryByText('Ready to sell it?')).toBeNull()
    cleanup()
    render(<GeneratedToolCalculator spec={USED} />)
    expect(screen.getByText('Ready to sell it?')).toBeTruthy()
  })
  it('direct posting stays: a plain /post link, no parameters; the continue button waits for a confirmed price', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    const skip = screen.getByRole('link', { name: /Skip: post without the price helper/ })
    expect(skip.getAttribute('href')).toBe('/post')
    expect((screen.getByRole('button', { name: 'Continue to post with this price' }) as HTMLButtonElement).disabled).toBe(true)
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
  })
  it('offers the suggested and lowest amounts in đồng (VND), and another amount the seller types', () => {
    render(<GeneratedToolCalculator spec={USED} />)
    expect(screen.getByRole('radio', { name: /Suggested asking price: / })).toBeTruthy()
    expect(screen.getByText(/Asking price \(VND, ₫\)/)).toBeTruthy()
    fireEvent.click(screen.getByRole('radio', { name: 'Another amount' }))
    fireEvent.change(screen.getByLabelText('Your amount in đồng'), { target: { value: 'abc' } })
    expect(screen.getByRole('alert').textContent).toContain('Enter an amount in đồng')
  })
  it('the Vietnamese page has its own words and a Vietnamese-twin link', () => {
    lang.value = 'vi'
    render(<GeneratedToolCalculator spec={USED} />)
    expect(screen.getByText('Sẵn sàng bán món đồ này?')).toBeTruthy()
    expect(screen.getByRole('link', { name: /Bỏ qua: đăng không cần công cụ định giá/ }).getAttribute('href')).toMatch(/^\/(vi\/)?post$/)
    expect(screen.getByText(/Giá rao bán \(VND, ₫\)/)).toBeTruthy()
  })
})

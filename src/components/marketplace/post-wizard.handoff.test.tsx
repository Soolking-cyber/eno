// @vitest-environment jsdom
/**
 * THE PRICE HAND-OFF IN THE RUNNING POST WIZARD (task 17): a price confirmed on the asking-price calculator is applied to an EMPTY form,
 * ASKED about when the seller's own draft was restored (never overwritten unasked), ignored when absent, stale or embedded, and cleared
 * once used. The pure rules are price-handoff.test.ts.
 * ⚠️ No tr()/t() call with literal copy in here: the string harvester (scripts/gen-ui-strings.mjs) scans test files too.
 */
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedCategory } from '@/lib/types'
import { buildHandoff, HANDOFF_KEY, HANDOFF_TTL_MS } from '@/lib/price-handoff'

vi.setConfig({ testTimeout: 60_000 })

const h = vi.hoisted(() => ({
  router: { push: vi.fn(), prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: { id: 'u1' } as { id: string } | null, profile: null, loading: false, openSignIn: () => {} },
}))
vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign(() => {}, { success: () => {}, error: () => {}, loading: () => {}, dismiss: () => {} }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => h.language, useTr: (s: string) => s, Tr: ({ text }: { text?: string | null }) => <>{text}</> }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/context/currency-context', () => ({ vndPerUsd: () => null, useCurrency: () => ({ currency: 'VND', rates: null, ratesPending: false, format: (n: number) => String(n) }) }))
vi.mock('./square-crop-dialog', () => ({ SquareCropDialog: () => null }))
vi.mock('@/lib/analytics', () => ({ trackPostListing: () => {} }))
vi.mock('@/lib/normalize-image', () => ({ compressImageFile: async (f: File) => f }))
vi.mock('@/lib/upload-client', () => ({ uploadInBatches: async () => [] }))
vi.mock('@/lib/publish-guard', async (orig) => ({ ...(await orig<typeof import('@/lib/publish-guard')>()), minPhotosFor: () => 0 }))

const CATS = [
  { id: 'c-el', slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử', icon: 'Smartphone', color: 'indigo' },
  { id: 'c-fu', slug: 'furniture-appliances', name: 'Home', nameVi: 'Nhà', icon: 'Sofa', color: 'indigo' },
] as unknown as SerializedCategory[]

function memoryStorage(): Storage {
  const map = new Map<string, string>()
  return {
    get length() { return map.size }, key: (i: number) => [...map.keys()][i] ?? null,
    getItem: (k: string) => (map.has(k) ? map.get(k)! : null), setItem: (k: string, v: string) => { map.set(k, String(v)) },
    removeItem: (k: string) => { map.delete(k) }, clear: () => { map.clear() },
  } as Storage
}
const handoff = (over: Record<string, unknown> = {}, savedAt = Date.now()) => {
  const b = buildHandoff({ price: 7_500_000, condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back', lang: 'en', confirmed: true, ...over }, savedAt)
  if (!b.ok) throw new Error('handoff')
  localStorage.setItem(HANDOFF_KEY, JSON.stringify(b.handoff))
}
const draft = (over: Record<string, unknown> = {}) => localStorage.setItem('eno-listing-draft', JSON.stringify({
  v: 2, savedAt: Date.now(), draftId: 'd1', photoCount: 0, categorySlug: 'furniture-appliances', subcategorySlug: '', listingType: 'sell', attrs: {}, ranges: {},
  title: 'Grey sofa, three seats', description: 'Three-seat grey sofa, two years old, no stains, collection only.', price: '3000000', negotiable: true, urgent: false,
  condition: 'used', brand: '', model: '', province: null, ward: null, nearby: null, ...over,
}))

beforeEach(() => {
  vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '1')
  h.auth = { user: { id: 'u1' }, profile: null, loading: false, openSignIn: () => {} }
  Element.prototype.scrollIntoView = () => {}
  window.scrollTo = (() => {}) as typeof window.scrollTo
  URL.createObjectURL ??= () => 'blob:photo'
  URL.revokeObjectURL ??= () => {}
  vi.stubGlobal('localStorage', memoryStorage())
  vi.stubGlobal('fetch', vi.fn(async (url: string) => (String(url).startsWith('/api/me') ? { ok: true, json: async () => ({ user: { id: 'u1', displayName: 'Shop', phone: '0901234567' } }) } : { ok: true, json: async () => ({}) })))
})
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); window.history.replaceState(null, '', '/') })

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 20)) }) }
const click = async (el: Element) => { await act(async () => { fireEvent.click(el) }) }
const mount = async (props: Record<string, unknown> = {}) => {
  const { PostWizard } = await import('./post-wizard')
  render(<PostWizard categories={CATS} {...props} />)
  await settle()
}
const stored = () => JSON.parse(localStorage.getItem('eno-listing-draft') || 'null')

describe('price hand-off in the post wizard', () => {
  it('filled in by the AI assistant in the seller\'s browser: applied to an empty form, and the notice says who did it', async () => {
    handoff({ source: 'browser-assistant', defects: 'Scratch on the back. '.repeat(40) })
    await mount()
    expect(screen.getByText('Filled in by your AI assistant')).toBeTruthy()
    expect(screen.getByDisplayValue('iPhone 13 128GB')).toBeTruthy()
    expect(stored().description).toBe('Scratch on the back. '.repeat(40).trim())
    expect(screen.queryByText(/price helper/)).toBeNull()
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
  })

  it('direct posting: no hand-off, no notice, an empty form', async () => {
    await mount()
    expect(screen.queryByText('Filled in from the price helper')).toBeNull()
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
  })

  it('an empty form takes the confirmed values, says so, clears the hand-off, and the autosave keeps them for the sign-in redirect', async () => {
    handoff()
    await mount()
    expect(screen.getByText('Filled in from the price helper')).toBeTruthy()
    expect(screen.getByDisplayValue('iPhone 13 128GB')).toBeTruthy()
    expect(document.body.textContent).toContain('7,500,000')
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    const d = stored()
    expect(d).toMatchObject({ categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', price: '7500000', condition: 'used', listingType: 'sell' })
    expect(d.description).toBe('Scratch on the back')
  })

  it('a restored draft is NOT overwritten: the seller is asked, and "Keep my draft" leaves every field as it was', async () => {
    draft(); handoff()
    await mount()
    expect(screen.getByText('Use the price from the price helper?')).toBeTruthy()
    expect(screen.getByDisplayValue('Grey sofa, three seats')).toBeTruthy()
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
    expect(stored()).toMatchObject({ title: 'Grey sofa, three seats', price: '3000000', categorySlug: 'furniture-appliances' })
    expect(localStorage.getItem(HANDOFF_KEY)).not.toBeNull() // still pending while unanswered: survives Back and reload
    await click(screen.getByRole('button', { name: 'Keep my draft' }))
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    expect(screen.getByDisplayValue('Grey sofa, three seats')).toBeTruthy()
    expect(stored()).toMatchObject({ title: 'Grey sofa, three seats', price: '3000000' })
  })

  it('"Use this price" starts a NEW listing: the notice says the whole draft is replaced, and no field or photo of the old item survives', async () => {
    draft({ photoCount: 2 }); handoff({ condition: 'like_new' })
    await mount()
    expect(document.body.textContent).toContain('replaces the whole draft (description, photos, price, condition, category)')
    await click(screen.getByRole('button', { name: 'Use this price' }))
    await settle()
    expect(screen.getByDisplayValue('iPhone 13 128GB')).toBeTruthy()
    expect(screen.getByText('Filled in from the price helper')).toBeTruthy()
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    const d = stored()
    expect(d).toMatchObject({ title: 'iPhone 13 128GB', price: '7500000', condition: 'like_new', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', photoCount: 0 })
    // the sofa's description is gone; the confirmed defects are the (editable) description
    expect(d.description).toBe('Scratch on the back')
    expect(screen.queryByDisplayValue(/grey sofa/i)).toBeNull()
    expect(screen.getByDisplayValue('Scratch on the back')).toBeTruthy() // visible in the form, editable
  })

  it('a hand-off without defects on a replaced draft leaves an EMPTY description, never the old item’s', async () => {
    draft(); handoff({ defects: undefined })
    await mount()
    await click(screen.getByRole('button', { name: 'Use this price' }))
    await settle()
    expect(stored().description).toBe('')
    expect(screen.queryByText(/placed in the description/)).toBeNull() // no defects: the notice does not claim any were placed
    expect(screen.getByText(/add any defects to the description/)).toBeTruthy()
  })

  it('release control off (default): a pending hand-off is neither read, applied, asked about nor cleared', async () => {
    vi.unstubAllEnvs()
    handoff(); draft()
    await mount()
    expect(screen.queryByText('Use the price from the price helper?')).toBeNull()
    expect(screen.queryByText('Filled in from the price helper')).toBeNull()
    expect(screen.getByDisplayValue('Grey sofa, three seats')).toBeTruthy()
    cleanup(); localStorage.removeItem('eno-listing-draft')
    await mount()
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
    expect(localStorage.getItem(HANDOFF_KEY)).not.toBeNull()
  })

  it('a hand-off older than two hours, or for a category the form does not offer, is ignored and the form stays direct', async () => {
    handoff({}, Date.now() - HANDOFF_TTL_MS - 1000)
    await mount()
    expect(screen.queryByText('Filled in from the price helper')).toBeNull()
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull() // and gone from the device, as /privacy says
    cleanup(); localStorage.clear()
    handoff({ categorySlug: 'jobs', subcategorySlug: undefined })
    await mount()
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
    expect(screen.queryByText('Filled in from the price helper')).toBeNull()
  })

  it('an expired hand-off leaves the device when the form opens even with the control switched off; a fresh one is not read', async () => {
    vi.stubEnv('NEXT_PUBLIC_SELLER_PRICE_HANDOFF', '')
    handoff({}, Date.now() - HANDOFF_TTL_MS - 1000)
    await mount()
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    cleanup(); handoff()
    await mount()
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
    expect(localStorage.getItem(HANDOFF_KEY)).not.toBeNull()
  })

  it('discarding the draft also drops a hand-off the seller ignored, so it cannot fill their next post', async () => {
    draft(); handoff()
    await mount()
    expect(localStorage.getItem(HANDOFF_KEY)).not.toBeNull() // pending while unanswered
    await click(screen.getByRole('button', { name: 'Discard' }))
    const confirm = (await screen.findByRole('alertdialog')).querySelector<HTMLButtonElement>('[data-slot="alert-dialog-action"]')
    await act(async () => { confirm?.click() })
    await settle()
    expect(localStorage.getItem(HANDOFF_KEY)).toBeNull()
    expect(localStorage.getItem('eno-listing-draft')).toBeNull()
    expect(screen.queryByText('Use the price from the price helper?')).toBeNull() // the notice goes with the draft it asked about
  })

  it('publishing clears the hand-off next to the draft (source check: both removals are paired)', async () => {
    const { readFileSync } = await import('node:fs')
    const src = readFileSync(`${process.cwd()}/src/components/marketplace/post-wizard.tsx`, 'utf8')
    const pairs = src.match(/localStorage\.removeItem\('eno-listing-draft'\) \} catch \{\}\n\s*clearHandoff\(\)/g) ?? []
    expect(pairs.length).toBe(2) // discardDraft and the publish success path
  })

  it('an embedded wizard (the sign-in gate on another page) never reads it', async () => {
    handoff()
    await mount({ embedded: true })
    expect(screen.queryByDisplayValue('iPhone 13 128GB')).toBeNull()
    expect(localStorage.getItem(HANDOFF_KEY)).not.toBeNull()
  })
})

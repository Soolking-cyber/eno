// @vitest-environment jsdom
/**
 * THE POST FORM STARTS WITH A PHOTO, AND THE PHOTO FILLS IT (owner, 2026-12-22, hub questions 52–55). Mocks follow
 * post-wizard.undo.test.tsx.
 */
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { SerializedCategory } from '@/lib/types'
import { forgetPhotoFill, readPhotoFill, writePhotoFill } from '@/lib/photo-fill'

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: null as { id: string } | null, profile: null, loading: false, openSignIn: (() => {}) as (ctx?: unknown) => void },
  errors: [] as string[],
}))
vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign(() => {}, { success: () => {}, error: (m: string) => { h.errors.push(m) }, loading: () => {}, dismiss: () => {} }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => h.language, useTr: (s: string) => s, Tr: ({ text }: { text?: string | null }) => <>{text}</> }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/context/currency-context', () => ({ vndPerUsd: () => null, useCurrency: () => ({ currency: 'VND', rates: null, ratesPending: false, format: (n: number) => String(n) }) }))
vi.mock('./square-crop-dialog', () => ({ SquareCropDialog: () => null }))
vi.mock('@/lib/normalize-image', () => ({ compressImageFile: async (f: File) => f }))

const { PostWizard } = await import('./post-wizard')
const CATS = [
  ['rentals', 'Rentals'], ['jobs', 'Jobs'], ['services', 'Services'], ['furniture-appliances', 'Home'], ['electronics', 'Electronics'], ['vehicles', 'Vehicles'],
].map(([slug, name]) => ({ id: slug, slug, name, nameVi: name, icon: 'Package', color: 'blue' })) as unknown as SerializedCategory[]
const GRINDER = { categorySlug: 'furniture-appliances', subcategorySlug: 'household-supplies', listingType: 'sell', condition: 'used', title: 'Corded angle grinder', description: 'Red corded angle grinder with a side handle.', attributes: {}, brand: null }

let answer: { status: number; body: unknown }
let hold: Promise<void> | null
const classify = () => (fetch as unknown as { mock: { calls: unknown[][] } }).mock.calls.filter(([u]) => u === '/api/ai/classify').length
beforeEach(() => {
  answer = { status: 200, body: GRINDER }; hold = null; h.errors = []; h.auth.user = null; h.auth.openSignIn = () => {}
  const store = new Map<string, string>()
  vi.stubGlobal('localStorage', { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, String(v)) }, removeItem: (k: string) => { store.delete(k) }, clear: () => store.clear(), key: () => null, length: 0 })
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    if (String(url) !== '/api/ai/classify') return { ok: true, status: 200, json: async () => ({}) }
    if (hold) await hold
    return { ok: answer.status === 200, status: answer.status, json: async () => answer.body }
  }))
  Element.prototype.scrollIntoView = function () {}
  URL.createObjectURL ??= () => 'blob:photo'
  URL.revokeObjectURL ??= () => {}
  vi.stubEnv('NEXT_PUBLIC_AI_ASSIST', '1')
  vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', '')
  forgetPhotoFill()
})
afterEach(() => { cleanup(); vi.unstubAllEnvs(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

const addPhoto = async () => {
  const input = document.querySelector('input[type="file"][accept^="image/"]') as HTMLInputElement
  await act(async () => { fireEvent.change(input, { target: { files: [new File([new Uint8Array([1, 2, 3])], 'a.jpg', { type: 'image/jpeg' })] } }) })
}
const button = (name: RegExp) => screen.queryByRole('button', { name })
const titleValue = () => (document.getElementById('pw-title') as HTMLInputElement | null)?.value
/** The form's sections in the order they are read. */
const order = () => [...document.querySelectorAll('#pw-photo, #pw-price, #pw-location, #pw-category')].map((e) => e.id)

describe('the start (54)', () => {
  it('one photo button and three shelves; nothing else is asked yet', () => {
    render(<PostWizard categories={CATS} />)
    expect(document.querySelector('#pw-photo input[type=file]')).toBeTruthy()
    expect(document.getElementById('pw-photo')!.textContent).toContain('Add photos')
    // One blue button for it, and no empty preview or Publish beside it.
    expect(document.querySelector('aside')).toBeNull()
    expect([...document.querySelectorAll('[data-start-categories] button')].map((b) => b.textContent)).toEqual(['Rentals', 'Jobs', 'Services', 'More…'])
    expect(document.querySelector('[data-category-grid], #pw-title, #pw-price, #pw-location, #pw-contact')).toBeNull()
  })

  it('a shelf opens the whole form on it; "More…" opens the form as it was', () => {
    render(<PostWizard categories={CATS} />)
    fireEvent.click(screen.getByRole('button', { name: 'Rentals' }))
    expect(document.getElementById('pw-category-summary')?.textContent).toBe('Rentals')
    expect(document.getElementById('pw-title')).toBeTruthy()
    cleanup()
    render(<PostWizard categories={CATS} />)
    fireEvent.click(screen.getByRole('button', { name: 'More…' }))
    expect(document.querySelector('[data-category-grid]')).toBeTruthy()
    // Typed and cleared again: the field stays.
    const title = document.getElementById('pw-title')!
    fireEvent.change(title, { target: { value: 'Desk' } })
    fireEvent.change(title, { target: { value: '' } })
    expect(document.getElementById('pw-title')).toBeTruthy()
  })
})

describe('the first photo fills the form (52)', () => {
  it('⛔ asks once before the photo goes anywhere; "Fill it in" fills it, for a guest too, and is remembered', async () => {
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Fill it in/)).toBeTruthy())
    expect(classify()).toBe(0)
    await act(async () => { fireEvent.click(button(/Fill it in/)!) })
    await waitFor(() => expect(screen.getByText('Filled from your photo')).toBeTruthy())
    expect(titleValue()).toBe('Corded angle grinder')
    expect(screen.getByDisplayValue(GRINDER.description)).toBeTruthy()
    expect(readPhotoFill()).toBe('on')
    expect(order()).toEqual(['pw-photo', 'pw-price', 'pw-location', 'pw-category'])
    cleanup()
    localStorage.removeItem('eno-listing-draft')
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(screen.getByText('Filled from your photo')).toBeTruthy())
    expect(classify()).toBe(2)
  }, 30_000) // two whole forms and two photo picks: slow in jsdom on a loaded machine

  it('"No thanks" sends nothing, leaves the button, and is not asked again', async () => {
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/No thanks/)).toBeTruthy())
    await act(async () => { fireEvent.click(button(/No thanks/)!) })
    expect(button(/Autofill from photo/)).toBeTruthy()
    cleanup()
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Autofill from photo/)).toBeTruthy())
    expect(classify()).toBe(0)
  })

  it('Undo puts the empty form back; once the seller has edited the text there is no Undo to undo it with', async () => {
    writePhotoFill('on')
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/^Undo$/)).toBeTruthy())
    fireEvent.change(document.getElementById('pw-title')!, { target: { value: 'My grinder' } })
    expect(button(/^Undo$/)).toBeNull()
    expect(button(/Autofill from photo/)).toBeTruthy() // and the button is back, for another read
    fireEvent.change(document.getElementById('pw-title')!, { target: { value: GRINDER.title } })
    await act(async () => { fireEvent.click(button(/^Undo$/)!) })
    expect(titleValue()).toBe('')
    expect(readPhotoFill()).toBeNull() // the standing yes goes with it: the next post asks
    expect(document.querySelector('[data-category-grid]')).toBeTruthy()
    expect(classify()).toBe(1)
  })

  it('⛔ a price typed while the photo is read stays, and so does a category the seller chose', async () => {
    writePhotoFill('on')
    let go = () => {}
    hold = new Promise((r) => { go = r })
    render(<PostWizard categories={CATS} wholeForm />)
    fireEvent.click(screen.getByRole('button', { name: 'Electronics' }))
    await addPhoto()
    await waitFor(() => expect(screen.getByText('Filling in from your photo…')).toBeTruthy())
    fireEvent.change(document.getElementById('pw-price-input')!, { target: { value: '450000' } })
    await act(async () => { go(); await new Promise((r) => setTimeout(r, 0)) })
    await waitFor(() => expect(titleValue()).toBe('Corded angle grinder'))
    expect((document.getElementById('pw-price-input') as HTMLInputElement).value).toMatch(/^450.?000$/)
    expect(document.getElementById('pw-category-summary')?.textContent).toMatch(/^Electronics/)
  })

  it.each([[401, { error: 'auth_required' }], [502, { error: 'ai_failed' }], [200, { unclear: true, categorySlug: null }]])('a photo it cannot read by itself (%s) says nothing and leaves the whole form', async (status, body) => {
    writePhotoFill('on')
    answer = { status, body }
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Autofill from photo/)).toBeTruthy())
    expect(h.errors).toEqual([])
    expect(order()).toEqual(['pw-photo', 'pw-category', 'pw-price', 'pw-location'])
  })

  it('⛔ the seller’s Wanted / For rent choice survives a read of the same category', async () => {
    writePhotoFill('on')
    render(<PostWizard categories={CATS} wholeForm />)
    fireEvent.click(screen.getByRole('button', { name: 'Home' }))
    fireEvent.click(screen.getByRole('button', { name: /Wanted/ }))
    await addPhoto()
    await waitFor(() => expect(titleValue()).toBe('Corded angle grinder'))
    expect(screen.getByRole('button', { name: /Wanted/ }).getAttribute('aria-pressed')).toBe('true')
  })

  it('⛔ a form the seller has started on is never taken away while the photo is read', async () => {
    writePhotoFill('on')
    let go = () => {}
    hold = new Promise((r) => { go = r })
    render(<PostWizard categories={CATS} wholeForm />)
    fireEvent.change(document.getElementById('pw-title')!, { target: { value: 'My tool' } })
    await addPhoto()
    await waitFor(() => expect(screen.getByText('Filling in from your photo…')).toBeTruthy())
    expect(titleValue()).toBe('My tool')
    await act(async () => { go(); await new Promise((r) => setTimeout(r, 0)) })
    await waitFor(() => expect(screen.getByText('Filled from your photo')).toBeTruthy())
    expect(titleValue()).toBe('My tool')
  })

  it('⛔ tapping "Autofill from photo" after "No thanks" fills that photo and leaves the answer a no', async () => {
    writePhotoFill('off')
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Autofill from photo/)).toBeTruthy())
    await act(async () => { fireEvent.click(button(/Autofill from photo/)!) })
    await waitFor(() => expect(titleValue()).toBe('Corded angle grinder'))
    expect(readPhotoFill()).toBe('off')
  })

  it('⛔ a cover removed while it was read fills nothing', async () => {
    writePhotoFill('on')
    let go = () => {}
    hold = new Promise((r) => { go = r })
    render(<PostWizard categories={CATS} wholeForm />)
    await addPhoto()
    await waitFor(() => expect(screen.getByText('Filling in from your photo…')).toBeTruthy())
    fireEvent.click(screen.getAllByRole('button', { name: /Remove/ })[0])
    await act(async () => { go(); await new Promise((r) => setTimeout(r, 20)) })
    expect(titleValue()).toBe('')
  })

  it('⛔ a room photo is never filed as a flat for sale: the category question comes back', async () => {
    writePhotoFill('on')
    answer = { status: 200, body: { categorySlug: 'property', subcategorySlug: 'apartment', listingType: 'sell', title: 'Studio with balcony', attributes: {} } }
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Autofill from photo/)).toBeTruthy())
    expect(titleValue()).toBe('')
    expect(document.querySelector('[data-category-grid]')).toBeTruthy()
  })

  it('⛔ a vehicle: sale or rent is asked above the price', async () => {
    writePhotoFill('on')
    answer = { status: 200, body: { categorySlug: 'vehicles', subcategorySlug: 'motorbikes', listingType: 'sell', title: 'Honda Vision', attributes: {} } }
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(screen.getByText('Filled from your photo')).toBeTruthy())
    expect(order()).toEqual(['pw-photo', 'pw-category', 'pw-price', 'pw-location'])
  })

  it('⛔ a first tap on "Autofill from photo" asks who may see the photo before it goes', async () => {
    render(<PostWizard categories={CATS} />)
    fireEvent.click(screen.getByRole('button', { name: 'Services' }))
    await addPhoto()
    await waitFor(() => expect(button(/Autofill from photo/)).toBeTruthy())
    await act(async () => { fireEvent.click(button(/Autofill from photo/)!) })
    expect(classify()).toBe(0)
    await act(async () => { fireEvent.click(button(/Fill it in/)!) })
    await waitFor(() => expect(classify()).toBe(1))
  })

  it('⛔ the question goes away once the post turns out to be a job', async () => {
    render(<PostWizard categories={CATS} />)
    await addPhoto()
    await waitFor(() => expect(button(/Fill it in/)).toBeTruthy())
    fireEvent.click(screen.getByRole('button', { name: 'Jobs' }))
    expect(button(/Fill it in/)).toBeNull()
  })

  it('a job is never filled from its picture', async () => {
    writePhotoFill('on')
    render(<PostWizard categories={CATS} />)
    fireEvent.click(screen.getByRole('button', { name: 'Jobs' }))
    await addPhoto()
    await act(async () => { await new Promise((r) => setTimeout(r, 20)) })
    expect(classify()).toBe(0)
  })
})

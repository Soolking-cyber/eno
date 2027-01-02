// @vitest-environment jsdom
/**
 * "ADD PHOTOS" ADDS PHOTOS (2027-01-02). On a phone's first Post screen the blue button named the photo step and a tap only scrolled to a
 * box already in view: nothing opened, the box turned red, and the tap was counted as a failed Publish.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SerializedCategory } from '@/lib/types'

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: null, profile: null, loading: false, openSignIn: () => {} },
  native: false,
}))
vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign(() => {}, { success: () => {}, error: () => {} }) }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => h.language, useTr: (s: string) => s, Tr: ({ text }: { text?: string | null }) => <>{text}</> }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/context/currency-context', () => ({
  vndPerUsd: () => null,
  useCurrency: () => ({ currency: 'VND', rates: null, ratesPending: false, format: (n: number) => String(n) }),
}))
vi.mock('./square-crop-dialog', () => ({ SquareCropDialog: () => null }))
vi.mock('@/lib/native-photos', async (orig) => ({ ...(await orig<object>()), nativePhotoCaptureAvailable: () => h.native }))

const { PostWizard } = await import('./post-wizard')
const CATS = [{ id: 'c1', slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử', icon: 'Package', color: 'blue' }] as unknown as SerializedCategory[]

function open(wholeForm: boolean) {
  Element.prototype.scrollIntoView = () => {}
  const fetched = vi.fn(async () => new Response('{}'))
  vi.stubGlobal('fetch', fetched)
  const picked: HTMLInputElement[] = []
  vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(function (this: HTMLInputElement) { picked.push(this) })
  const { container } = render(<PostWizard categories={CATS} wholeForm={wholeForm} />)
  const counted = () => fetched.mock.calls.filter((c) => String((c as unknown[])[0]).includes('publish-attempt')).length
  return { container, picked, counted }
}
const button = () => screen.getAllByRole('button', { name: /^Add photos/ }).at(-1)!

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); h.native = false })

describe('the button that says "Add photos"', () => {
  it.each([['the first screen', false], ['the whole form', true]])('opens the picker for pictures, marks nothing red and counts one step tap: %s', (_, whole) => {
    const { container, picked, counted } = open(whole)
    fireEvent.click(button())
    expect(picked).toHaveLength(1)
    expect(picked[0].accept).toContain('image/')
    expect(container.querySelector('#pw-photo')!.contains(picked[0])).toBe(true)
    expect(screen.queryByText('Still needed')).toBeNull()
    expect(container.querySelector('#pw-photo-error')).toBeNull()
    expect(counted()).toBe(1)
  })

  it('in the store apps it goes to the photo tiles as before: the camera stands beside the library there', () => {
    h.native = true
    const { picked, counted } = open(true)
    fireEvent.click(button())
    expect(picked).toHaveLength(0)
    expect(counted()).toBe(1)
  })
})

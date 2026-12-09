// @vitest-environment jsdom
/**
 * ⛔ A HIRING POST'S "APPLY BY" DAY IN THE POST WIZARD (owner, 2026-12-09 — src/lib/apply-by.ts) — the wizard RUNNING. Google
 * Jobs needs a first-party job's closing date (Search Console: "Missing field validThrough"), so the form requires it on a
 * hiring post: a day from tomorrow to 180 days ahead in Vietnam, no prefill, and the same on an edit — an older job with
 * none cannot be saved until it has one. A save the form refuses sends nothing; the field says why and the jump goes to it.
 * The server's half (the same window, required on the wizard's routes): core/listings.apply-by.test.ts. The server render
 * (the field, its label, no field on "Looking for work"): post-wizard.job.test.tsx.
 * ⚠️ No tr()/t() call with literal copy in here: the string harvester (scripts/gen-ui-strings.mjs) scans test files too.
 */
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { ListingEditData } from './post-wizard'
import type { SerializedCategory } from '@/lib/types'
import { applyByWindow, vnDay } from '@/lib/apply-by'

// Each run cold-loads the whole post wizard: seconds under a loaded suite.
vi.setConfig({ testTimeout: 60_000 })

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: { id: 'u1' }, profile: null, loading: false, openSignIn: () => {} },
  /** What a save answers: null = success, else the refusal body (400). */
  refusal: null as Record<string, unknown> | null,
  saves: [] as string[],
  bodies: [] as Record<string, unknown>[],
}))

vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign(() => {}, { success: () => {}, error: () => {}, loading: () => {}, dismiss: () => {} }) }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => h.language,
  useTr: (s: string) => s,
  Tr: ({ text }: { text?: string | null }) => <>{text}</>,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/context/currency-context', () => ({
  vndPerUsd: () => null,
  useCurrency: () => ({ currency: 'VND', rates: null, ratesPending: false, format: (n: number) => String(n) }),
}))
vi.mock('./square-crop-dialog', () => ({ SquareCropDialog: () => null }))
vi.mock('@/lib/analytics', () => ({ trackPostListing: () => {} }))

const { PostWizard } = await import('./post-wizard')

const CATS = [{ id: 'c-jobs', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm', icon: 'Briefcase', color: 'violet' }] as unknown as SerializedCategory[]
/** The field's one error line (EN), as the seller reads it. */
const ERROR_LINE = 'Pick a date from tomorrow to 180 days ahead'
const DAY_MS = 86_400_000

/** An older Jobs › Teaching hiring post, complete but for its apply-by day, on the edit screen. */
const job: ListingEditData = {
  id: 'l1', title: 'English teacher, District 7', description: 'Teach adults in the evenings, 20 hours a week, at our centre.',
  price: 25_000_000, negotiable: false, urgent: false, categorySlug: 'jobs', subcategorySlug: 'teaching', listingType: 'job',
  condition: null, brand: null, model: null, attributes: { jobtype: 'fulltime', experience: '1-3-years', workMode: 'on-site' },
  year: null, mileageKm: null, engineL: null, engineCc: null, areaM2: null, salaryM: 25,
  district: 'Quận 7', city: 'Hồ Chí Minh', lat: null, lng: null, images: [], video: null,
}

function memoryStorage() {
  const m = new Map<string, string>()
  return {
    getItem: (k: string) => (m.has(k) ? m.get(k)! : null),
    setItem: (k: string, v: string) => { m.set(k, String(v)) },
    removeItem: (k: string) => { m.delete(k) },
    clear: () => m.clear(),
    key: (i: number) => [...m.keys()][i] ?? null,
    get length() { return m.size },
  }
}

let scrolledTo: string[] = []

beforeEach(() => {
  scrolledTo = []
  h.saves = []
  h.bodies = []
  h.refusal = null
  Element.prototype.scrollIntoView = function (this: Element) { scrolledTo.push(this.id) }
  vi.stubGlobal('localStorage', memoryStorage())
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    const path = String(url)
    if (path.startsWith('/api/me')) {
      return { ok: true, json: async () => ({ user: { id: 'u1', displayName: 'Saigon English Centre', phone: '0901234567', seller: { name: 'Saigon English Centre', phone: '0901234567' } } }) }
    }
    if ((init?.method ?? 'GET') !== 'GET') {
      h.saves.push(path)
      try { h.bodies.push(JSON.parse(String(init?.body ?? '{}')) as Record<string, unknown>) } catch { h.bodies.push({}) }
      return h.refusal ? { ok: false, status: 400, json: async () => h.refusal } : { ok: true, json: async () => ({ ok: true }) }
    }
    return { ok: true, json: async () => ({}) }
  }))
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)) }) }
const frame = async () => { await act(async () => { await new Promise((r) => requestAnimationFrame(() => r(null))) }) }
const save = async () => {
  await act(async () => { fireEvent.click(screen.getAllByRole('button').find((b) => /Save changes/.test(b.textContent ?? ''))!) })
  await settle()
  await frame()
}
const field = () => screen.getByLabelText('Apply by') as HTMLInputElement
const pick = async (day: string) => { await act(async () => { fireEvent.change(field(), { target: { value: day } }) }) }

describe('the post wizard — a hiring post’s apply-by day', () => {
  it('⛔ an older job with none cannot be saved: nothing is sent, the field says why and the jump goes there — a day in the window saves', async () => {
    render(<PostWizard categories={CATS} edit={job} />)
    await settle()
    // The label names the control (Base UI registers the id after mount), the control is the jump's target, and it is empty.
    expect(field().id).toBe('pw-applyBy')
    expect(field().type).toBe('date')
    expect(field().value).toBe('')
    await save()
    expect(h.saves).toEqual([])
    expect(document.body.textContent).toContain(ERROR_LINE)
    expect(field().getAttribute('aria-invalid')).toBe('true')
    expect(scrolledTo).toContain('pw-applyBy')

    const day = vnDay(Date.now() + 30 * DAY_MS)
    await pick(day)
    expect(document.body.textContent).not.toContain(ERROR_LINE)
    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(h.bodies[0].attributes).toEqual({ ...job.attributes, applyBy: day })
  })

  it('the window is tomorrow to 180 days ahead in Vietnam: on the control, and today, a past day or the 181st day is refused like none', async () => {
    render(<PostWizard categories={CATS} edit={job} />)
    await settle()
    const { min, max } = applyByWindow(Date.now())
    expect(field().min).toBe(min)
    expect(field().max).toBe(max)
    for (const day of [vnDay(Date.now()), vnDay(Date.now() - 3 * DAY_MS), vnDay(Date.now() + 181 * DAY_MS)]) {
      await pick(day)
      await save()
      expect(h.saves, day).toEqual([])
      expect(document.body.textContent, day).toContain(ERROR_LINE)
    }
    await pick(max)
    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(h.bodies[0].attributes).toMatchObject({ applyBy: max })
  })

  it('an edit opens on its stored day and saves it unchanged', async () => {
    const day = vnDay(Date.now() + 10 * DAY_MS)
    render(<PostWizard categories={CATS} edit={{ ...job, attributes: { ...job.attributes, applyBy: day } }} />)
    await settle()
    expect(field().value).toBe(day)
    await save()
    expect(h.bodies[0].attributes).toMatchObject({ applyBy: day })
  })

  it('the server’s refusal (a form left open past midnight) says the same line and jumps to the field', async () => {
    h.refusal = { error: 'apply_by_invalid', detail: '2026-12-10..2027-06-07' }
    render(<PostWizard categories={CATS} edit={{ ...job, attributes: { ...job.attributes, applyBy: vnDay(Date.now() + 10 * DAY_MS) } }} />)
    await settle()
    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(document.body.textContent).toContain(ERROR_LINE)
    expect(scrolledTo).toContain('pw-applyBy')
  })

  it('a LINKED job (the importer’s) keeps the board’s day as stored: never asked, never judged — as the server', async () => {
    const boardDay = vnDay(Date.now() + 400 * DAY_MS)
    render(<PostWizard categories={CATS} edit={{ ...job, linked: true, attributes: { ...job.attributes, applyBy: boardDay } }} />)
    await settle()
    expect(screen.queryByLabelText('Apply by')).toBeNull()
    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(h.bodies[0].attributes).toMatchObject({ applyBy: boardDay })
  })

  it('“Looking for work” is never asked, and a day left from a hiring post does not travel with it', async () => {
    render(<PostWizard categories={CATS} edit={{ ...job, listingType: 'wanted', subcategorySlug: 'hospitality', title: 'Barista looking for shifts', attributes: { ...job.attributes, applyBy: vnDay(Date.now() - DAY_MS) } }} />)
    await settle()
    expect(document.getElementById('pw-applyBy')).toBeNull()
    expect(screen.queryByLabelText('Apply by')).toBeNull()
    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(h.bodies[0].attributes).not.toHaveProperty('applyBy')
  })
})

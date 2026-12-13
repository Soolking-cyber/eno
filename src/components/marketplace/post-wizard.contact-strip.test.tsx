// @vitest-environment jsdom
/**
 * ⛔ CONTACT DETAILS IN THE TEXT, IN THE POST WIZARD RUNNING (2026-11-30, /admin/insights: 28 of 116 Publish taps in 30 days
 * were refused for contact details, and the field the form jumped to was never marked). The client screen refuses the tap,
 * the field holding the number turns invalid and names it, "Remove it for me" takes it out, and the next save goes through.
 * Harness copied from post-wizard.job-text.test.tsx (its header below).
 *
 * ⛔ THE JOB-TEXT REFUSALS IN THE POST WIZARD (teacher visibility plan §3a item 6; approved in the plan, 2026-10-18) — the
 * wizard RUNNING. When the server's job-text screen refuses a hiring post (job-listing.ts jobTextProblem: visa or
 * residence wording, a discriminatory requirement, a candidate fee or adult-venue work — both editions), the seller reads
 * that rule's sentence, the form jumps to the field the server names, and the WORDS that tripped it (`detail`
 * '<field>:<snippet>') show under that field until they are taken out. The server half: core/listings.job-text.test.ts;
 * the sentences are pinned equal to the routes' JOB_TEXT_REFUSAL in post-wizard.job-text-copy.test.ts.
 * ⚠️ No tr()/t() call with literal copy in here: the string harvester (scripts/gen-ui-strings.mjs) scans test files too.
 */
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { ListingEditData } from './post-wizard'
import type { SerializedCategory } from '@/lib/types'
import { vnDay } from '@/lib/apply-by'

// Each run cold-loads the whole post wizard: seconds under a loaded suite.
vi.setConfig({ testTimeout: 60_000 })

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: { id: 'u1' }, profile: null, loading: false, openSignIn: () => {} },
  /** What the save answers: the refusal body (400). */
  refusal: {} as Record<string, unknown>,
  saves: [] as string[],
  /** Each save's parsed body. */
  bodies: [] as Record<string, unknown>[],
  /** Each toast's options (the Undo's action). */
  toasts: [] as { id?: string; action?: { onClick: () => void } }[],
}))

vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign((_m: unknown, o?: { id?: string; action?: { onClick: () => void } }) => { h.toasts.push(o ?? {}) }, { success: () => {}, error: () => {}, loading: () => {}, dismiss: () => {} }) }))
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
// A hiring post's "Apply by" day is required by the form (src/lib/apply-by.ts, owner 2026-12-09): a day inside its window.
const APPLY_BY = vnDay(Date.now() + 30 * 86_400_000)

const CATS = [{ id: 'c-jobs', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm', icon: 'Briefcase', color: 'violet' }] as unknown as SerializedCategory[]

/** A complete Jobs › Teaching hiring post on the edit screen, so a Save reaches the server. */
const job: ListingEditData = {
  id: 'l1', title: 'English teacher, District 7', description: 'Teach adults in the evenings, 20 hours a week, at our centre.',
  price: 25_000_000, negotiable: false, urgent: false, categorySlug: 'jobs', subcategorySlug: 'teaching', listingType: 'job',
  condition: null, brand: null, model: null, attributes: { jobtype: 'fulltime', experience: '1-3-years', workMode: 'on-site', applyBy: APPLY_BY },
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
  h.toasts = []
  h.saves = []
  h.bodies = []
  // jsdom has no layout: scrollIntoView is recorded instead (the jump).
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
      return { ok: false, status: 400, json: async () => h.refusal }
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

const describedText = (el: Element) =>
  (el.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(Boolean).map((id) => document.getElementById(id)?.textContent ?? '').join(' ')
/** A tap elsewhere: the field blurs on the press, and the note waits for the release. */
const leave = async (el: Element) => {
  await act(async () => { fireEvent.blur(el) })
  expect(removeButton()).toBeUndefined()
  await act(async () => { fireEvent.mouseUp(document.body) })
  await settle()
}
const removeButton = () => screen.queryAllByRole('button').find((b) => b.textContent === 'Remove it for me')

describe('the post wizard — contact details in the text', () => {
  it('⛔ the refused tap marks the field, names the number, and "Remove it for me" clears it for a save that goes through', async () => {
    h.refusal = {}
    render(<PostWizard categories={CATS} edit={{ ...job, description: `${job.description}\nLiên hệ: 0901 234 567` }} />)
    await settle()
    await save()
    // Refused on the client: nothing reached the server, and the form jumped to the description.
    expect(h.saves).toEqual([])
    expect(scrolledTo).toContain('pw-description')
    const box = document.querySelector<HTMLTextAreaElement>('#pw-description textarea')!
    expect(box.getAttribute('aria-invalid')).toBe('true')
    expect(describedText(box)).toContain('“0901 234 567”')
    // The title holds nothing: no note there.
    expect(document.getElementById('pw-title')!.getAttribute('aria-invalid')).not.toBe('true')

    const remove = removeButton()
    expect(remove).toBeTruthy()
    await act(async () => { fireEvent.click(remove!) })
    expect(box.value).toBe(job.description)
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    expect(removeButton()).toBeUndefined()

    await save()
    expect(h.saves).toEqual(['/api/listings/l1'])
    expect(h.bodies.at(-1)?.description).toBe(job.description)
  })

  it('the removal comes with an Undo that brings the seller\'s words back — and leaves alone a field edited since', async () => {
    const original = `${job.description}\nLiên hệ: 0901 234 567`
    render(<PostWizard categories={CATS} edit={{ ...job, description: original }} />)
    await settle()
    await save()
    await act(async () => { fireEvent.click(removeButton()!) })
    const box = document.querySelector<HTMLTextAreaElement>('#pw-description textarea')!
    expect(box.value).toBe(job.description)
    const undo = h.toasts.find((o) => o.id === 'pw-contact-undo')
    expect(undo?.action).toBeTruthy()
    await act(async () => { undo!.action!.onClick() })
    expect(box.value).toBe(original)
    // Back to the refused text: the note is back too.
    expect(box.getAttribute('aria-invalid')).toBe('true')
    // Removed again, then edited: Undo leaves the newer words alone.
    await act(async () => { fireEvent.click(removeButton()!) })
    await act(async () => { fireEvent.change(box, { target: { value: 'Rewritten by the seller, long enough to pass.' } }) })
    await act(async () => { h.toasts.filter((o) => o.id === 'pw-contact-undo').at(-1)!.action!.onClick() })
    expect(box.value).toBe('Rewritten by the seller, long enough to pass.')
  })

  it('a number taken out by hand clears the note and the button by itself', async () => {
    render(<PostWizard categories={CATS} edit={{ ...job, title: 'English teacher 0912345678' }} />)
    await settle()
    await save()
    const title = document.getElementById('pw-title')!
    expect(describedText(title)).toContain('“0912345678”')
    await act(async () => { fireEvent.change(title, { target: { value: job.title } }) })
    expect(title.getAttribute('aria-invalid')).not.toBe('true')
    expect(removeButton()).toBeUndefined()
  })

  it('⛔ a number it cannot take out whole (spelled in words) gets the general sentence and NO button', async () => {
    render(<PostWizard categories={CATS} edit={{ ...job, description: `${job.description} Gọi không chín không một hai ba bốn năm sáu bảy.` }} />)
    await settle()
    await save()
    const box = document.querySelector('#pw-description textarea')!
    expect(box.getAttribute('aria-invalid')).toBe('true')
    expect(describedText(box)).toMatch(/phone number, email, link or street address/)
    expect(removeButton()).toBeUndefined()
  })

  it('⛔ leaving the field is enough (2026-12-14): the number is named and can be taken out before any Publish tap', async () => {
    render(<PostWizard categories={CATS} edit={job} />)
    await settle()
    const box = document.querySelector<HTMLTextAreaElement>('#pw-description textarea')!
    // Clean words say nothing, left or not.
    await leave(box)
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    await act(async () => { fireEvent.change(box, { target: { value: `${job.description} Zalo 0901 234 567` } }) })
    // Still writing: nothing.
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    await leave(box)
    expect(box.getAttribute('aria-invalid')).toBe('true')
    expect(describedText(box)).toContain('“0901 234 567”')
    const remove = removeButton()!
    await act(async () => { fireEvent.blur(box) })
    await act(async () => { fireEvent.mouseUp(remove); fireEvent.click(remove) })
    await settle()
    expect(box.value).not.toContain('0901')
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    // Taken out by the very tap that left the field: the next number waits for the next leaving, not flagged mid-typing.
    await act(async () => { fireEvent.change(box, { target: { value: `${job.description} 0912 345 678` } }) })
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    expect(h.saves).toEqual([])
  })

  it('nothing shows before the seller leaves the field: a number is not flagged while they are still writing', async () => {
    render(<PostWizard categories={CATS} edit={{ ...job, description: `${job.description} 0901 234 567` }} />)
    await settle()
    const box = document.querySelector('#pw-description textarea')!
    expect(box.getAttribute('aria-invalid')).not.toBe('true')
    expect(removeButton()).toBeUndefined()
  })
})

describe('⛔ "Problem posting? Tell us" under a refusal (owner 2026-11-30)', () => {
  const link = () => screen.queryAllByRole('button').find((b) => b.textContent === 'Problem posting? Tell us')

  it('is not there until a tap is refused; then it opens the form as a technical problem and sends the refusal with the words', async () => {
    render(<PostWizard categories={CATS} edit={{ ...job, description: `${job.description} LH 0901 234 567` }} />)
    await settle()
    expect(link()).toBeUndefined()
    await save()
    expect(link()).toBeTruthy()
    await act(async () => { fireEvent.click(link()!) })
    expect(link()).toBeUndefined()
    const technical = screen.getAllByRole('button').find((b) => b.textContent?.includes('Technical problem'))!
    expect(technical.getAttribute('aria-pressed')).toBe('true')
    const box = screen.getByRole('textbox', { name: 'Describe the problem' })
    // The link is gone with the tap: focus lands in the message box, not on <body>.
    await frame()
    expect(document.activeElement).toBe(box)
    await act(async () => { fireEvent.change(box, { target: { value: 'It keeps saying my number is there' } }) })
    await act(async () => { fireEvent.click(screen.getAllByRole('button').find((b) => b.textContent === 'Send')!) })
    await settle()
    const sent = h.bodies[h.saves.indexOf('/api/feedback')]
    expect(sent?.kind).toBe('technical')
    expect(String(sent?.message)).toMatch(/^It keeps saying my number is there\n\n— Publish refusal shown: .+/)
  })
})

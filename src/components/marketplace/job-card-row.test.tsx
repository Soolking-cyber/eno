// @vitest-environment jsdom
/**
 * ⛔ A JOB IS ONE CARD (owner-approved 2026-11-14, cook r06 jobs — job-card-row.tsx): /c/jobs below sm and a job page's rails.
 * Pinned here: the DOM order (link, role, heart, slot, meta, chat), the role whole (an h3, never clamped), the slot rules the
 * row has always had (employer / pay tag / "Negotiable" / nothing for a linked job with neither), "Urgent hiring" in words,
 * the per-card employer hiding of a job page's own rail, no chat on a linked card, the pending press, and a stale clock that
 * hydrates without a recoverable error.
 */
import React from 'react'
import { act, cleanup, fireEvent, render } from '@testing-library/react'
import { renderToString } from 'react-dom/server'
import { hydrateRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }) }))
vi.mock('@/components/ui/icons', () => {
  const Icon = (props: React.SVGProps<SVGSVGElement>) => <svg {...props} />
  return { Briefcase: Icon, MessageCircle: Icon, Zap: Icon, Heart: Icon, BadgeCheck: Icon, ShieldCheck: Icon }
})
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', t: (k: string) => k, tr: (en: string) => en }),
  Tr: ({ text }: { text: string }) => text,
}))
vi.mock('./listing-content', async () => {
  const { RelativeTime } = await import('./relative-time')
  return {
    useLocalized: (t: string) => t,
    PostedAgo: (p: { iso: string; inHtml?: boolean; markFresh?: boolean; className?: string }) => <RelativeTime {...p} />,
  }
})
vi.mock('@/context/auth-context', () => ({ useAuth: () => ({ user: null, loading: false, openSignIn: vi.fn() }) }))
vi.mock('./partner-badge', () => ({ PartnerBadge: () => <span data-partner-chip="" /> }))
vi.mock('./favorite-heart', () => ({ FavoriteHeart: ({ className }: { className?: string }) => <button type="button" aria-pressed="false" aria-label="Save listing" data-heart="" className={className} /> }))
vi.mock('./price', () => ({
  ApproxPay: ({ lo, hi }: { lo: number; hi?: number }) => <span aria-hidden data-approx-pay={`${lo}-${hi ?? ''}`} />,
  Price: ({ price, linked, className }: { price: number; linked?: boolean; className?: string }) => (
    <span data-price="" data-linked={String(linked)} className={className}>{price > 0 ? `${price} đ / month` : linked === false ? 'Negotiable' : 'Salary: see details'}</span>
  ),
}))
vi.mock('@/lib/quick-contact', () => ({ stashQuickCompose: () => false, quickActionSignIn: () => ({}) }))

import { employerLetter, JobCardRow } from './job-card-row'

const JOB = {
  id: 'j1',
  title: 'Primary PE Teacher — Nord Anglia Education',
  titleVi: null,
  titleI18n: null,
  images: [],
  video: null,
  price: 0,
  currency: '₫',
  priceUnit: 'VND/month',
  listingType: 'job',
  jobType: 'parttime',
  jobEmployer: 'Nord Anglia Education',
  location: 'Hà Nội',
  city: 'Hanoi',
  district: null,
  condition: null,
  savedCount: 0,
  contactCount: 0,
  negotiable: false,
  isPartnerBooking: true,
  isSponsored: false,
  urgent: false,
  prevPrice: null,
  sellerId: 'linked-jobs',
  seller: { trustScore: 100, isBusiness: true, officialPartner: false },
  category: { icon: 'Briefcase', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' },
  postedAt: '2026-11-05T00:00:00.000Z',
} as unknown as SerializedListingCard

const card = (patch: Record<string, unknown> = {}, props: Record<string, unknown> = {}) =>
  render(<JobCardRow listing={{ ...JOB, ...patch } as SerializedListingCard} index={0} onOpen={vi.fn()} onPrefetch={vi.fn()} onLocate={vi.fn()} {...props} />).container
const root = (c: HTMLElement) => c.firstElementChild as HTMLElement
const slot = (c: HTMLElement) => root(c).querySelector(':scope > div.row-start-2') as HTMLElement | null

afterEach(() => { cleanup(); vi.useRealTimers() })

describe('the card', () => {
  it('is one bordered white card under its seller id, with no picture', () => {
    const c = card()
    const cls = root(c).className.split(' ')
    expect(cls).toEqual(expect.arrayContaining(['rounded-2xl', 'border', 'border-line-strong', 'bg-background', 'py-4', 'pl-4', 'pr-1']))
    expect(root(c).getAttribute('data-sid')).toBe('linked-jobs')
    expect(c.querySelector('img')).toBeNull()
  })

  it('DOM order = reading and Tab order: link, role, heart, slot, meta (and the chat last)', () => {
    const own = card({ isPartnerBooking: false, price: 0 })
    const kids = Array.from(root(own).children).map((e) => e.getAttribute('data-row-link') !== null ? 'link' : e.hasAttribute('data-employer-tile') ? 'tile' : e.getAttribute('role') === 'heading' ? 'role' : e.hasAttribute('data-heart') ? 'heart' : e.classList.contains('row-start-2') ? 'slot' : e.tagName === 'P' ? 'meta' : e.getAttribute('aria-label') === 'Chat with seller' ? 'chat' : '?')
    expect(kids).toEqual(['link', 'tile', 'role', 'heart', 'slot', 'meta', 'chat'])
  })

  it('the role is a level-3 heading (role=heading since 2026-11-26), whole: never clamped or truncated, and the link keeps the full title as its name', () => {
    const c = card()
    const h3 = c.querySelector('[role="heading"][aria-level="3"]')!
    expect(h3.textContent).toBe('Primary PE Teacher')
    expect(h3.className).not.toMatch(/line-clamp|truncate/)
    expect(h3.className.split(' ')).toContain('text-t-h3')
    expect(c.querySelector('a[data-row-link]')!.getAttribute('aria-label')).toBe('Primary PE Teacher — Nord Anglia Education')
    // …and its text says the same, so a crawler does not read an empty link (Seobility crawl 7).
    expect(c.querySelector('a[data-row-link]')!.textContent).toBe('Primary PE Teacher — Nord Anglia Education')
  })

  it('the meta line: place · posted · type, wrapping, never truncated', () => {
    const p = card().querySelector('p')!
    expect(p.textContent).toMatch(/^Hanoi · .+ · Part-time$/)
    expect(p.className).not.toMatch(/truncate|line-clamp/)
  })
})

// ⛔ owner-approved 2026-12-24, hub question 71: the employer's initial, on a computer only; one letter, never two.
describe('the employer tile', () => {
  const tile = (c: HTMLElement) => c.querySelector('[data-employer-tile]') as HTMLElement
  it('one decorative letter in a 48px tile, from md, the card padded for it there only', () => {
    const c = card()
    expect(tile(c).textContent).toBe('N')
    expect(tile(c).getAttribute('aria-hidden')).toBe('true')
    expect(tile(c).className.split(' ')).toEqual(expect.arrayContaining(['absolute', 'size-12', 'max-md:hidden', 'employer-tile']))
    expect(root(c).className.split(' ')).toEqual(expect.arrayContaining(['pl-4', 'md:pl-20']))
  })
  it('one name, one hue, whatever its spacing or case', () => {
    const hue = (n: string) => tile(card({ jobEmployer: n })).style.getPropertyValue('--tile-hue')
    expect(hue('Nord Anglia Education')).toMatch(/^\d+$/)
    expect(hue(' nord  ANGLIA education')).toBe(hue('Nord Anglia Education'))
  })
  it('a job with no known employer: the grey briefcase, no hue', () => {
    const t = tile(card({ jobEmployer: null }))
    expect(t.querySelector('svg')).not.toBeNull()
    expect(t.className).toContain('bg-muted')
    expect(t.style.getPropertyValue('--tile-hue')).toBe('')
  })
  it('the letter a reader would look the employer up by', () => {
    expect(['The British School', 'công ty Đại Việt', 'Công ty TNHH ABC', 'CÔNG TY CỔ PHẦN XYZ', 'Công ty TNHH Một Thành Viên Quốc Tế', 'Công ty CP Giáo dục', 'Công ty TNHH', '“ILA” Vietnam', '4Life', 'The', '…', null].map(employerLetter)).toEqual(['B', 'Đ', 'A', 'X', 'Q', 'G', 'T', 'I', '4', 'T', null, null])
  })
})

describe('the slot', () => {
  it('a linked job with no figure: the employer, plain body ink', () => {
    const s = slot(card())!
    expect(s.textContent).toBe('Nord Anglia Education')
    expect(s.querySelector('[data-price]')).toBeNull()
    expect(s.firstElementChild!.className.split(' ')).toEqual(expect.arrayContaining(['text-t-card', 'text-body']))
  })

  it('a stated pay: a filled tag, bold, after the employer — which then leaves the title', () => {
    const c = card({ price: 80_000_000 })
    const tag = slot(c)!.querySelector('[data-price]')!.parentElement!
    expect(tag.className.split(' ')).toEqual(expect.arrayContaining(['rounded-lg', 'bg-muted', 'px-2.5', 'py-1']))
    expect(tag.firstElementChild!.className).toContain('font-bold')
    expect(slot(c)!.textContent!.startsWith('Nord Anglia Education')).toBe(true)
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Primary PE Teacher')
  })

  // ⛔ owner-approved 2026-12-24, hub question 72: every pay the ad states, in its own terms; the title does not say it twice.
  it('a pay `price` cannot hold: employer, then the tag; the title loses the parts that repeat it', () => {
    const c = card({ title: 'Secondary Math teacher – Up to VND 650K/hour – Up to VND 650K/hour — Nord Anglia Education', jobPay: { lo: 650_000, per: 'hour', bound: 'max' } })
    expect(slot(c)!.textContent).toBe('Nord Anglia EducationUp to 650,000 đ / hour')
    expect(slot(c)!.querySelector('[data-job-pay]')!.parentElement!.className).toContain('bg-muted')
    expect(c.querySelector('[data-price]')).toBeNull()
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Secondary Math teacher')
    expect(c.querySelector('a[data-row-link]')!.getAttribute('aria-label')).toContain('650K/hour – Up to')
  })
  it('an employer\'s own job shows its range too, with no employer line', () => {
    const c = card({ title: 'Preschool English Teacher – 25-28 million VND/month', isPartnerBooking: false, price: 25_000_000, jobPay: { lo: 25e6, hi: 28e6, per: 'month' } })
    expect(slot(c)!.textContent).toBe('25–28M đ / month')
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Preschool English Teacher')
  })
  // Hub question 73: the "By city" buttons' spelling.
  it('names the place in English', () => {
    expect(card({ city: 'Hồ Chí Minh' }).querySelector('p')!.textContent).toMatch(/^Ho Chi Minh City · /)
    cleanup()
    expect(card({ district: 'Bình Thạnh', city: 'Hồ Chí Minh' }).querySelector('p')!.textContent).toMatch(/^Binh Thanh · /)
  })

  it('an employer\'s own job with no figure: <Price>\'s "Negotiable" in the same tag, regular body ink', () => {
    const s = slot(card({ isPartnerBooking: false }))!
    const price = s.querySelector('[data-price]')!
    expect(price.textContent).toBe('Negotiable')
    expect(price.className.split(' ')).toEqual(expect.arrayContaining(['font-normal', 'text-body']))
    expect(price.parentElement!.className).toContain('bg-muted')
  })

  it('⛔ a linked job with neither pay nor employer prints no slot at all', () => {
    expect(slot(card({ jobEmployer: null }))).toBeNull()
  })

  it('"Urgent hiring" in words beside its bolt, after the slot\'s first item', () => {
    const s = slot(card({ urgent: true }))!
    expect(s.textContent).toBe('Nord Anglia EducationUrgent hiring')
    expect(s.querySelector('svg')!.getAttribute('aria-hidden')).toBe('true')
    // …and with no employer either, the flag alone still draws the line.
    expect(slot(card({ urgent: true, jobEmployer: null }))!.textContent).toBe('Urgent hiring')
  })
})

// ⛔ owner-approved 2026-12-25, hub question 81: from lg a job is a row of fixed columns; the title says nothing twice.
describe('the row, from lg', () => {
  it('the pay, the place and the heart each keep their column; the chips stay under the employer; the chat is the job page\'s', () => {
    const c = card({ price: 80_000_000, urgent: true, isPartnerBooking: false })
    const has = (el: Element, ...cls: string[]) => expect(el.className.split(' ')).toEqual(expect.arrayContaining(cls))
    has(root(c), 'lg:grid-cols-[minmax(0,1fr)_13.5rem_13.5rem_2.75rem]', 'lg:border-0')
    has(slot(c)!, 'lg:contents')
    has(slot(c)!.querySelector('[data-price]')!.parentElement!, 'lg:col-start-2', 'lg:row-span-3')
    has(c.querySelector('p')!, 'lg:col-start-3', 'lg:row-span-3')
    has(c.querySelector('[data-heart]')!, 'lg:col-start-4', 'lg:row-span-3')
    has(c.querySelector('[aria-label="Chat with seller"]')!, 'lg:hidden')
    expect(slot(c)!.lastElementChild!.textContent).toBe('Urgent hiring')
    has(slot(c)!.lastElementChild!, 'contents', 'lg:col-start-1', 'lg:row-start-3')
  })
  it('no chips, no empty box for them', () => {
    expect(slot(card())!.children).toHaveLength(1)
  })
})

describe('hideEmployerNamed — a job page\'s own rail', () => {
  it('hides only a card whose employer is the page\'s (case, spacing and Unicode form aside)', () => {
    expect(slot(card({}, { hideEmployerNamed: '  nord   ANGLIA education ' }))).toBeNull()
    expect(slot(card({}, { hideEmployerNamed: 'CareerLink.vn' }))!.textContent).toBe('Nord Anglia Education')
  })
  it('keeps the pay and the urgent flag', () => {
    expect(slot(card({ urgent: true }, { hideEmployerNamed: 'Nord Anglia Education' }))!.textContent).toBe('Urgent hiring')
    expect(slot(card({ price: 600_000 }, { hideEmployerNamed: 'Nord Anglia Education' }))!.querySelector('[data-price]')).not.toBeNull()
  })
})

describe('the actions', () => {
  it('no chat on a linked job: there is nobody to message', () => {
    expect(card().querySelector('[aria-label="Chat with seller"]')).toBeNull()
    expect(card({ isPartnerBooking: false }).querySelector('[aria-label="Chat with seller"]')).not.toBeNull()
  })
  it('the heart and the chat are 44px boxes above the card\'s link', () => {
    const c = card({ isPartnerBooking: false })
    for (const el of [c.querySelector('[data-heart]')!, c.querySelector('[aria-label="Chat with seller"]')!]) {
      expect(el.className.split(' ')).toEqual(expect.arrayContaining(['relative', 'z-[2]', 'size-11']))
    }
  })
  it('a tap opens the listing once and holds the press until the next screen (useRowPress)', () => {
    const onOpen = vi.fn()
    const c = render(<JobCardRow listing={JOB} index={0} onOpen={onOpen} onPrefetch={vi.fn()} onLocate={vi.fn()} />).container
    fireEvent.click(root(c))
    fireEvent.click(root(c))
    expect(onOpen).toHaveBeenCalledTimes(1)
    expect(root(c).hasAttribute('data-pending')).toBe(true)
  })
})

describe('the server HTML and a stale clock', () => {
  it('hydrates without a recoverable error, and marks a posting under a day old after mount', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-11-05T06:00:00.000Z')) // 6h old when the page was cached: fresh
    const node = <JobCardRow listing={JOB} index={0} onOpen={vi.fn()} onPrefetch={vi.fn()} onLocate={vi.fn()} clockInHtml />
    const html = renderToString(node)
    expect(html).toContain('data-fresh=""')
    vi.setSystemTime(new Date('2026-11-07T06:00:00.000Z')) // two days later the reader hydrates it: stale
    const host = document.createElement('div')
    host.innerHTML = html
    document.body.appendChild(host)
    const errors: unknown[] = []
    await act(async () => { hydrateRoot(host, node, { onRecoverableError: (e) => errors.push(e) }) })
    expect(errors).toEqual([])
    const time = host.querySelector('time')!
    expect(time.hasAttribute('data-fresh')).toBe(false)
    expect(time.className).toContain('data-fresh:font-bold')
    host.remove()
  })
})

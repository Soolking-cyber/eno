// @vitest-environment jsdom
/**
 * ⛔ A JOB IS ONE CARD (owner-approved 2026-11-14, cook r06 jobs — job-card-row.tsx): /c/jobs below sm and a job page's rails.
 * Pinned here (lap 2, 25 Dec 2026): the DOM order, the role whole (an h3, never clamped), who and where on one line below lg, the pay at
 * the card's foot with the age ("Negotiable" / nothing for a linked job that states none), "Urgent hiring" in words,
 * the per-card employer hiding of a job page's own rail, no chat on any card, the pending press, and a stale clock that
 * hydrates without a recoverable error.
 */
import React from 'react'
import { act, cleanup, fireEvent, render } from '@testing-library/react'
import { renderToString } from 'react-dom/server'
import { hydrateRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'

vi.mock('@/components/ui/icons', () => {
  const Icon = (props: React.SVGProps<SVGSVGElement>) => <svg {...props} />
  return { Briefcase: Icon, Zap: Icon, Heart: Icon, BadgeCheck: Icon, ShieldCheck: Icon }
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
vi.mock('./partner-badge', () => ({ PartnerBadge: () => <span data-partner-chip="" /> }))
vi.mock('./favorite-heart', () => ({ FavoriteHeart: ({ className }: { className?: string }) => <button type="button" aria-pressed="false" aria-label="Save listing" data-heart="" className={className} /> }))
vi.mock('./price', () => ({
  ApproxPay: ({ lo, hi }: { lo: number; hi?: number }) => <span aria-hidden data-approx-pay={`${lo}-${hi ?? ''}`} />,
  Price: ({ price, linked, className }: { price: number; linked?: boolean; className?: string }) => (
    <span data-price="" data-linked={String(linked)} className={className}>{price > 0 ? `${price} đ / month` : linked === false ? 'Negotiable' : 'Salary: see details'}</span>
  ),
}))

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
const part = (c: HTMLElement, name: string) => root(c).querySelector(`:scope > [data-job-${name}]`) as HTMLElement | null
const who = (c: HTMLElement) => part(c, 'who')!
const foot = (c: HTMLElement) => part(c, 'foot')
const cls = (el: Element) => el.className.split(' ')

afterEach(() => { cleanup(); vi.useRealTimers() })

describe('the card', () => {
  it('is one bordered white card under its seller id, with no picture', () => {
    const c = card()
    const cls = root(c).className.split(' ')
    expect(cls).toEqual(expect.arrayContaining(['rounded-2xl', 'border', 'border-line-strong', 'bg-background', 'py-4', 'pl-19', 'pr-1']))
    expect(root(c).getAttribute('data-sid')).toBe('linked-jobs')
    expect(c.querySelector('img')).toBeNull()
  })

  it('DOM order = reading and Tab order: link, role, heart, who and where, chips, pay and age', () => {
    const own = card({ isPartnerBooking: false, price: 80_000_000, urgent: true })
    const kids = Array.from(root(own).children).map((e) => e.hasAttribute('data-row-link') ? 'link' : e.hasAttribute('data-employer-tile') ? 'tile' : e.getAttribute('role') === 'heading' ? 'role' : e.hasAttribute('data-heart') ? 'heart' : Object.keys((e as HTMLElement).dataset)[0])
    expect(kids).toEqual(['link', 'tile', 'role', 'heart', 'jobWho', 'jobChips', 'jobFoot', 'jobWhere'])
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

  it('who and where: employer · place · type, wrapping, never truncated; with no pay stated the place and type stand at the foot, before the age', () => {
    const bare = card()
    expect(who(bare).textContent).toBe('Nord Anglia Education')
    expect(foot(bare)!.firstElementChild!.textContent).toBe('Hanoi · Part-time')
    expect(cls(foot(bare)!.firstElementChild!)).toContain('lg:hidden')
    expect(cls(foot(bare)!.querySelector('time')!)).toContain('ml-auto')
    cleanup()
    const c = card({ price: 80_000_000 })
    expect(who(c).textContent).toBe('Nord Anglia Education · Hanoi · Part-time')
    expect(foot(c)!.querySelector('time')).not.toBeNull()
    expect(who(c).className).not.toMatch(/truncate|line-clamp/)
    expect(cls(who(c))).toContain('lg:hidden')
  })
})

// ⛔ owner-approved 2026-12-24, hub question 71: the employer's initial; one letter, never two.
// On a phone too since 2026-12-27 (owner, hub question 93).
describe('the employer tile', () => {
  const tile = (c: HTMLElement) => c.querySelector('[data-employer-tile]') as HTMLElement
  it('one decorative letter in a tile at every width, smaller on a phone, the card padded for it', () => {
    const c = card()
    expect(tile(c).textContent).toBe('N')
    expect(tile(c).getAttribute('aria-hidden')).toBe('true')
    expect(tile(c).className.split(' ')).toEqual(expect.arrayContaining(['absolute', 'h-12', 'w-16', 'max-md:h-11', 'max-md:w-14', 'employer-tile']))
    expect(root(c).className.split(' ')).toEqual(expect.arrayContaining(['pl-19', 'md:pl-24']))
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

describe('the pay', () => {
  // Lap 2 (25 Dec 2026): it stood beside a short employer and under a long one, so no eye could run down it.
  it('a stated pay opens the foot in bold ink, no tag; the employer leaves the title', () => {
    const c = card({ price: 80_000_000 })
    const pay = foot(c)!.firstElementChild!
    expect(pay.querySelector('[data-price]')!.className).toContain('font-bold')
    expect(pay.className).not.toMatch(/bg-muted|rounded/)
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Primary PE Teacher')
  })

  // ⛔ owner-approved 2026-12-24, hub question 72: every pay the ad states, in its own terms; the title does not say it twice.
  it('a pay `price` cannot hold; the title loses the parts that repeat it', () => {
    const c = card({ title: 'Secondary Math teacher – Up to VND 650K/hour – Up to VND 650K/hour — Nord Anglia Education', jobPay: { lo: 650_000, per: 'hour', bound: 'max' } })
    expect(foot(c)!.firstElementChild!.textContent).toBe('Up to 650,000 đ / hour')
    expect(foot(c)!.querySelector('[data-approx-pay="650000-"]')).not.toBeNull()
    expect(c.querySelector('[data-price]')).toBeNull()
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Secondary Math teacher')
    expect(c.querySelector('a[data-row-link]')!.getAttribute('aria-label')).toContain('650K/hour – Up to')
  })
  it('an employer\'s own job shows its range too, with no employer', () => {
    const c = card({ title: 'Preschool English Teacher – 25-28 million VND/month', isPartnerBooking: false, price: 25_000_000, jobPay: { lo: 25e6, hi: 28e6, per: 'month' } })
    expect(foot(c)!.firstElementChild!.textContent).toBe('25–28M đ / month')
    expect(who(c).textContent).toBe('Hanoi · Part-time')
    expect(c.querySelector('[role="heading"]')!.textContent).toBe('Preschool English Teacher')
  })
  // Hub question 73: the "By city" buttons' spelling.
  it('names the place in English', () => {
    expect(foot(card({ city: 'Hồ Chí Minh', jobEmployer: null }))!.textContent).toMatch(/^Ho Chi Minh City · /)
    cleanup()
    expect(foot(card({ district: 'Bình Thạnh', city: 'Hồ Chí Minh', jobEmployer: null }))!.textContent).toMatch(/^Binh Thanh · /)
  })
  it('an employer\'s own job with no figure: <Price>\'s "Negotiable" there, regular body ink', () => {
    const price = foot(card({ isPartnerBooking: false }))!.querySelector('[data-price]')!
    expect(price.textContent).toBe('Negotiable')
    expect(cls(price)).toEqual(expect.arrayContaining(['font-normal', 'text-body']))
  })
  it('⛔ a linked job that states no pay prints none, and no words about it', () => {
    const c = card({ jobEmployer: null })
    expect(c.querySelector('[data-price], [data-job-pay]')).toBeNull()
    // No employer either: no empty line over the foot.
    expect(c.querySelector('[data-job-who]')).toBeNull()
  })
  it('"Urgent hiring" in words beside its bolt', () => {
    const s = part(card({ urgent: true }), 'chips')!
    expect(s.textContent).toBe('Urgent hiring')
    expect(s.querySelector('svg')!.getAttribute('aria-hidden')).toBe('true')
  })
})

// ⛔ owner-approved 2026-12-25, hub question 81: from lg a job is a row of fixed columns; the title says nothing twice.
describe('the row, from lg', () => {
  it('the pay, the place and the heart each keep their column; the chips stay under the employer', () => {
    const c = card({ price: 80_000_000, urgent: true })
    const has = (el: Element, ...want: string[]) => expect(cls(el)).toEqual(expect.arrayContaining(want))
    has(root(c), 'lg:grid-cols-[minmax(0,1fr)_13.5rem_13.5rem_2.75rem]', 'lg:border-0')
    has(foot(c)!, 'lg:contents')
    has(foot(c)!.firstElementChild!, 'lg:col-start-2', 'lg:row-span-3')
    has(foot(c)!.querySelector('time')!, 'lg:hidden')
    has(part(c, 'where')!, 'hidden', 'lg:block', 'lg:col-start-3', 'lg:row-span-3', 'lg:-my-2')
    has(part(c, 'employer')!, 'hidden', 'lg:block', 'lg:col-start-1', 'lg:row-start-2')
    has(c.querySelector('[data-heart]')!, 'lg:col-start-4', 'lg:row-span-3')
    has(part(c, 'chips')!, 'row-start-3', 'lg:col-start-1')
  })
  it('the place leads its column, its age and type under it, "Part-time" never broken', () => {
    const [place, rest] = part(card(), 'where')!.children
    expect(place.textContent).toBe('Hanoi')
    expect(cls(place)).toEqual(expect.arrayContaining(['block', 'text-body']))
    expect(rest.textContent).toMatch(/^.+ · Part-time$/)
    expect(cls(rest.lastElementChild!)).toContain('whitespace-nowrap')
  })
  it('no chips, no empty box for them', () => {
    expect(part(card(), 'chips')).toBeNull()
  })
})

describe('hideEmployerNamed — a job page\'s own rail', () => {
  it('hides only a card whose employer is the page\'s (case, spacing and Unicode form aside)', () => {
    const own = card({}, { hideEmployerNamed: '  nord   ANGLIA education ' })
    expect(own.querySelector('[data-job-who]')).toBeNull()
    expect(foot(own)!.textContent).toMatch(/^Hanoi · /)
    expect(part(own, 'employer')).toBeNull()
    cleanup()
    expect(who(card({}, { hideEmployerNamed: 'CareerLink.vn' })).textContent).toBe('Nord Anglia Education')
  })
  it('keeps the pay and the urgent flag', () => {
    expect(part(card({ urgent: true }, { hideEmployerNamed: 'Nord Anglia Education' }), 'chips')!.textContent).toBe('Urgent hiring')
    expect(foot(card({ price: 600_000 }, { hideEmployerNamed: 'Nord Anglia Education' }))!.querySelector('[data-price]')).not.toBeNull()
  })
})

describe('the actions', () => {
  it('no chat on any card: messaging an employer starts on the job\'s own page', () => {
    expect(card().querySelectorAll('button')).toHaveLength(1)
    expect(card({ isPartnerBooking: false }).querySelectorAll('button')).toHaveLength(1)
  })
  it('the heart is a 44px box above the card\'s link', () => {
    expect(cls(card().querySelector('[data-heart]')!)).toEqual(expect.arrayContaining(['relative', 'z-[2]', 'size-11']))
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

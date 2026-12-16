// @vitest-environment jsdom
/**
 * The teach-guide renderer on real markup: what a reader (and a crawler) gets for each inline construct.
 * The release gate is a FUNCTION the page passes in (registry.ts `isLiveTeachHref` at one request clock),
 * so here it is a stub that calls one guide live and one not.
 */
import React from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { LanguageProvider } from '@/context/language-context'
import { teachGuideSchema } from '@/lib/teach-guides/schema'
import { TeachKeyPoints, TeachNextStep, teachGuideSections } from './teach-guide-body'

const guide = teachGuideSchema.parse({
  slug: 'a-guide',
  title: 'A title that is long enough',
  description: 'd'.repeat(120),
  h1: 'A heading here',
  eyebrow: 'Topic',
  intro: 'i'.repeat(90),
  keyPoints: [
    'See [the live guide](/teach-in-vietnam/live-guide) and [the next one](/teach-in-vietnam/later-guide).',
    'Pay is **{{vnd:430000-560000}} an hour** at [centres](/schools).',
    'Make [a profile](https://teacher.eno.vn) and read [the decree](https://vanban.chinhphu.vn/x).',
  ],
  sections: [
    { id: 'one', title: 'One', blocks: [{ type: 'callout', tone: 'warning', title: 'Six months', text: 'File in time.' }] },
    { id: 'two', title: 'Two', blocks: [{ type: 'p', text: 'A **short phrase** and a **bachelor\'s degree or higher plus at least 2 years of relevant work experience** here.' }] },
    { id: 'three', title: 'Three', blocks: [{ type: 'p', text: 'Text.' }] },
  ],
  faqs: [],
  sources: [{ title: 'Decree 219', publisher: 'Government of Vietnam', url: 'https://vanban.chinhphu.vn/x' }],
  related: [],
  lastChecked: '2026-10-11',
})
const isLiveHref = (href: string) => href !== '/teach-in-vietnam/later-guide'
// HereLink localises its href through the language context, as on a real page.
const html = (node: React.ReactNode) => renderToStaticMarkup(<LanguageProvider>{node}</LanguageProvider>)
const points = html(<TeachKeyPoints g={guide} isLiveHref={isLiveHref} />)
const body = html(<>{teachGuideSections(guide, isLiveHref).map((s) => <section key={s.id}>{s.body}</section>)}</>)
const nextStep = html(<TeachNextStep />)

describe('teach guide body', () => {
  it('a short bold phrase is <strong>; a whole clause past BOLD_MAX is drawn the same as a span (Seobility "bold text too long")', () => {
    expect(body).toMatch(/<strong[^>]*>short phrase<\/strong>/)
    expect(body).toMatch(/<span class="font-semibold text-foreground">bachelor&#x27;s degree or higher plus at least 2 years of relevant work experience<\/span>/)
    expect(body).not.toMatch(/<strong[^>]*>bachelor/)
  })
  it('a phrase is <strong> once per page: again, in the key points or the body, it is drawn the same as a span (Seobility "duplicate bold")', () => {
    const twice = teachGuideSchema.parse({
      ...guide,
      keyPoints: ['Ask for it **in writing**.', guide.keyPoints[1], guide.keyPoints[2]],
      sections: [{ ...guide.sections[0], blocks: [{ type: 'p', text: 'Get the deposit terms **In Writing** and **Tay Ho Ward** first, then **Tay Ho Ward** again.' }] }, guide.sections[1], guide.sections[2]],
    })
    const live = (href: string) => isLiveHref(href) // this render's own clock, as on a page
    const out = html(<><TeachKeyPoints g={twice} isLiveHref={live} />{teachGuideSections(twice, live).map((s) => <section key={s.id}>{s.body}</section>)}</>)
    expect(out.match(/<strong[^>]*>in writing<\/strong>/gi)).toHaveLength(1)
    expect(out).toMatch(/<span class="font-semibold text-foreground">In Writing<\/span>/)
    expect(out.match(/<strong[^>]*>Tay Ho Ward<\/strong>/g)).toHaveLength(1)
    expect(out.match(/<span class="font-semibold text-foreground">Tay Ho Ward<\/span>/g)).toHaveLength(1)
    // Another render (another clock) starts afresh.
    const again = html(<TeachKeyPoints g={twice} isLiveHref={(href) => isLiveHref(href)} />)
    expect(again).toMatch(/<strong[^>]*>in writing<\/strong>/)
  })
  it('links a live guide and prints an unreleased one as its text', () => {
    expect(points).toContain('href="/teach-in-vietnam/live-guide"')
    expect(points).not.toContain('later-guide')
    expect(points).toContain('the next one')
  })
  it('links a guide merged into an older page at that page, not as plain text (src/lib/guides/merged.ts)', () => {
    const g = teachGuideSchema.parse({ ...guide, keyPoints: ['Read [where to buy](/guides/buy-iphone-in-vietnam) first.', ...guide.keyPoints.slice(1)] })
    // The library's live check: a slug with no registry line is not live; the target is a page of its own, which the check passes.
    const live = (href: string) => !href.startsWith('/guides/')
    const out = html(<TeachKeyPoints g={g} isLiveHref={live} />)
    expect(out).toContain('href="/best-place-to-buy-iphone-vietnam"')
    expect(out).not.toContain('buy-iphone-in-vietnam"')
  })

  it('keeps money on one line and formats it in English', () => {
    expect(points).toContain('430,000–560,000 đ')
    expect(points).toMatch(/whitespace-nowrap[^>]*>430,000–560,000 đ</)
  })
  it('follows our own app (teacher.eno.vn) and marks an outside link nofollow', () => {
    expect(points).toMatch(/<a href="https:\/\/teacher\.eno\.vn" rel="noopener"/)
    expect(points).toMatch(/href="https:\/\/vanban\.chinhphu\.vn\/x"[^>]*rel="[^"]*nofollow/)
  })
  it('tells a screen reader what kind of callout it is', () => {
    expect(body).toContain('<span class="sr-only">Warning: </span>')
  })
  it('closes with the sources and the date they were checked', () => {
    expect(body).toContain('11 Oct 2026')
    expect(body).toContain('Government of Vietnam')
  })
  it('the next step says linked postings open the original advert — never that each one does (a school can post directly)', () => {
    expect(nextStep).toContain('Current postings; linked ones open the original advert, where you apply. Never pay to get a job.')
    expect(nextStep.replace(/<[^>]+>/g, ' ')).not.toMatch(/\beach\b/i)
  })
})

describe('a Vietnamese guide\'s links to English pages that have a Vietnamese pair (vi-pair-links.ts)', () => {
  const g = teachGuideSchema.parse({
    ...guide,
    sections: [
      { id: 'one', title: 'One', blocks: [{ type: 'p', text: 'Xem [thuê xe máy ở TP.HCM](/motorbike-rental-ho-chi-minh-city#gia) và [SIM và eSIM](/esim-vietnam-guide) (tiếng Anh).' }] },
      { id: 'two', title: 'Two', blocks: [{ type: 'ul', items: ['[hướng dẫn thuê ô tô bằng tiếng Anh](/car-rental-ho-chi-minh-city)', '[thuê ô tô](/car-rental-ho-chi-minh-city), giá theo ngày', '[đồ nội thất cũ](/secondhand-furniture-ho-chi-minh-city) **(tiếng Anh)**'] }] },
      guide.sections[2],
    ],
  })
  const render = (lang: 'en' | 'vi') => html(<>{teachGuideSections(g, isLiveHref, lang).map((s) => <section key={s.id}>{s.body}</section>)}</>)

  it('in Vietnamese the pair is linked, unless the text says the link is English', () => {
    const vi = render('vi')
    expect(vi).toContain('href="/thue-xe-may-tphcm"')
    expect(vi).not.toContain('href="/motorbike-rental-ho-chi-minh-city')
    expect(vi).toContain('href="/esim-vietnam-guide"') // "(tiếng Anh)" after it
    expect(vi).toContain('href="/car-rental-ho-chi-minh-city"') // "bằng tiếng Anh" in its words
    expect(vi).toContain('href="/thue-xe-tu-lai-tphcm"')
    expect(vi).toContain('href="/secondhand-furniture-ho-chi-minh-city"') // "(tiếng Anh)" in bold right after it
  })

  it('an English guide is unchanged', () => {
    const en = render('en')
    expect(en).toContain('href="/motorbike-rental-ho-chi-minh-city#gia"')
    expect(en).not.toContain('tphcm"')
  })
})

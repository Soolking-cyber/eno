import { describe, expect, it } from 'vitest'
import data from '@/generated/topic-hubs.json'
import { keepReading, KEEP_READING_MAX } from '@/components/marketplace/seo-article-related'
import { UNLISTED_GUIDES } from '@/lib/guides/registry'
import { KEEP_READING_SLOTS, topicLinks, withTopicCards, type TopicHubs } from './topic-hubs'

const HUBS: TopicHubs = {
  en: {
    cars: {
      label: 'Cars and drivers', subject: 'cars and drivers', money: '/car-rental-ho-chi-minh-city',
      pillar: { path: '/guides/start', title: 'Car rental with a driver' },
      pages: [{ path: '/guides/start', title: 'Car rental with a driver' }, { path: '/guides/a', title: 'Guide A' }, { path: '/guides/b', title: 'Guide B' }],
    },
    schools: {
      label: 'Schools', subject: 'schools', money: '/schools', pillar: null,
      pages: [{ path: '/guides/school', title: 'A school' }],
    },
  },
  vi: {
    teachers: {
      label: 'Giáo viên tiếng Anh', subject: 'giáo viên tiếng Anh', money: null,
      pillar: { path: '/huong-dan/luong', title: 'Lương giáo viên' },
      pages: [{ path: '/huong-dan/luong', title: 'Lương giáo viên' }, { path: '/huong-dan/x', title: 'X' }],
    },
  },
}

describe('topicLinks', () => {
  it('a guide of a subject opens Keep reading with its "Start here" guide and the listings page', () => {
    expect(topicLinks('/guides/a', 'en', HUBS)).toEqual({
      pinned: [
        { href: '/guides/start', label: 'Car rental with a driver', blurb: 'Start here: the guide to read first on cars and drivers.', topic: true },
        { href: '/car-rental-ho-chi-minh-city', label: 'Cars and drivers on eno.vn', blurb: 'Browse the listings on eno.vn.', topic: true },
      ],
      list: null,
    })
  })

  it('the "Start here" guide gets the listings card and every other guide of its subject, never itself', () => {
    const t = topicLinks('/guides/start', 'en', HUBS)!
    expect(t.pinned.map((c) => c.href)).toEqual(['/car-rental-ho-chi-minh-city'])
    expect(t.list).toEqual({ label: 'All guides on cars and drivers', links: [{ href: '/guides/a', label: 'Guide A' }, { href: '/guides/b', label: 'Guide B' }] })
  })

  it('Vietnamese words on a Vietnamese guide, and no listings card where the subject has no Vietnamese listings page', () => {
    expect(topicLinks('/huong-dan/x', 'vi', HUBS)).toEqual({
      pinned: [{ href: '/huong-dan/luong', label: 'Lương giáo viên', blurb: 'Bắt đầu từ đây: bài nên đọc trước về giáo viên tiếng Anh.', topic: true }],
      list: null,
    })
  })

  it('a subject with no "Start here" guide (schools, phones): the listings card alone, and no list', () => {
    expect(topicLinks('/guides/school', 'en', HUBS)).toEqual({
      pinned: [{ href: '/schools', label: 'Schools on eno.vn', blurb: 'Browse the listings on eno.vn.', topic: true }],
      list: null,
    })
  })

  it('nothing for a page in no subject, another language, or the other language\'s subjects', () => {
    expect(topicLinks('/guides/other', 'en', HUBS)).toBeNull()
    expect(topicLinks('/guides/a', 'fr', HUBS)).toBeNull()
    expect(topicLinks('/guides/a', 'vi', HUBS)).toBeNull()
  })
})

describe('withTopicCards', () => {
  it('has Keep reading\'s six slots', () => expect(KEEP_READING_SLOTS).toBe(KEEP_READING_MAX))

  const rel = (n: number) => Array.from({ length: n }, (_, i) => ({ href: `/guides/r${String(i).padStart(2, '0')}`, label: `Related ${i}`, blurb: 'b' }))
  const pick = (self: string) => (rest: ReturnType<typeof rel>, max: number) => keepReading(rest, { canonical: self }, max)

  it('the cards take two of the six slots, the picker the other four, and a card is never shown twice', () => {
    const t = topicLinks('/guides/a', 'en', HUBS)!
    const related = [...rel(10), { href: '/guides/start', label: 'Car rental with a driver', blurb: 'dup' }]
    const out = withTopicCards(t.pinned, related, pick('/guides/a'), KEEP_READING_MAX)
    expect(out).toHaveLength(KEEP_READING_MAX)
    expect(out.slice(0, 2).map((r) => r.href)).toEqual(['/guides/start', '/car-rental-ho-chi-minh-city'])
    expect(out.filter((r) => r.href === '/guides/start')).toHaveLength(1)
  })

  it('without cards, Keep reading is exactly what it was', () => {
    const related = rel(10)
    expect(withTopicCards([], related, pick('/guides/r03'), KEEP_READING_MAX)).toEqual(keepReading(related, { canonical: '/guides/r03' }))
  })
})

describe('the generated subjects (scripts/carry-topic-hubs.mjs)', () => {
  const hubs = data as TopicHubs
  it('every subject\'s "Start here" guide is one of its pages, and every path is a plain eno.vn path', () => {
    for (const set of [hubs.en ?? {}, hubs.vi ?? {}]) {
      for (const h of Object.values(set)) {
        if (h.pillar) expect(h.pages.some((p) => p.path === h.pillar!.path)).toBe(true)
        for (const p of [...h.pages, ...(h.pillar ? [h.pillar] : [])]) expect(p.path).toMatch(/^\/[a-z0-9/-]*$/)
        if (h.money) expect(h.money).toMatch(/^\/[a-z0-9/-]*$/)
      }
    }
  })

  // ⛔ A hidden guide is "not an in-text link from another guide" (registry.ts UNLISTED_GUIDES, owner 2026-12-16). Fails when one is hidden after the
  // last carry: rerun node scripts/carry-topic-hubs.mjs (it drops every noindex page).
  it('names no guide the owner hid', () => {
    for (const set of [hubs.en ?? {}, hubs.vi ?? {}]) {
      for (const h of Object.values(set)) for (const p of h.pages) expect(UNLISTED_GUIDES.has(p.path.split('/').pop()!), p.path).toBe(false)
    }
  })

  it('the rental subjects hold no guide about buying a car or motorbike: their "Start here" guide and listings are about renting', () => {
    for (const set of [hubs.en ?? {}, hubs.vi ?? {}]) {
      for (const k of ['cars', 'motorbikes']) for (const p of set[k]?.pages ?? []) expect(p.path).not.toMatch(/(?:-for-sale$|\/buy-used-|used-cars|^\/huong-dan\/mua-)/)
    }
  })

  it('no card where it would not fit: phones have no "Start here" card (theirs is about iPhones), travel none at all, teachers no listings card', () => {
    for (const set of [hubs.en ?? {}, hubs.vi ?? {}]) {
      expect(set.electronics?.pillar ?? null).toBeNull()
      expect(set.travel).toBeUndefined()
      expect(set.teachers?.money ?? null).toBeNull()
    }
  })

  // ⛔ eno.vn offers no itinerary services: a tour guide is never listed under another subject (2026-12-18: Reach had filed the Ha Giang loop tour
  // under motorbikes; re-filed under travel, which shows nothing).
  it('lists no tour guide', () => {
    for (const set of [hubs.en ?? {}, hubs.vi ?? {}]) for (const h of Object.values(set)) for (const p of h.pages) expect(p.path).not.toMatch(/(?:^|[/-])tours?(?:-|$)/)
  })

  it('a Vietnamese listings card points at a Vietnamese page (A1-LANG): a /vi/ twin or a Vietnamese landing page', () => {
    for (const h of Object.values(hubs.vi ?? {})) if (h.money) expect(h.money).toMatch(/^\/(?:vi\/|thue-xe-)/)
  })
})

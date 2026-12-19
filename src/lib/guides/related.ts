/**
 * WHAT "KEEP READING" OFFERS UNDER A LIBRARY GUIDE: the live guides of its own subject, in its own language.
 *
 * ⚠️ IT USED TO BE THE GUIDE'S OWN `related` LIST, AND EVERY ONE OF THOSE WAS A TEACHING GUIDE (measured 2026-12-20: 794 cards on the 304
 * library guides, 794 of them /teach-in-vietnam, 75 guides with none). A reader of the rent prices guide or the Temple of Literature guide was sent to
 * "IELTS teaching jobs", and a Vietnamese guide's cards opened English pages. The list is inside the approved text (its digest), so the fix is
 * here, not in the content: the subject comes from Reach's own filing (src/generated/topic-hubs.json), and a guide Reach filed under nothing
 * goes by what it sells (promo.ts). `related` stays the answer for a teaching guide, where it is right, and where a subject has nobody else.
 *
 * The order is only a list: seo-article-related.ts `keepReading` picks the cards (most shared words first, then alphabetical neighbours).
 * ⛔ ONE LANGUAGE (A1-LANG): an English guide links English pages, a Vietnamese one Vietnamese pages.
 * ⛔ NO TOUR GUIDE IS EVER OFFERED (topic-hubs.test.ts: eno.vn offers no itinerary services), AND NO GUIDE WITH AN EDITION EXCEPTION (edition.ts
 * GUIDE_EXCEPTIONS): its title may name what no other guide's page may say. Refused in `relatedCard`, which makes every card there is. A guide to one
 * place, its tickets and opening hours (the Temple of Literature, Mỹ Sơn) is not a tour guide; the sights offer each other.
 */
import { KEEP_READING_MAX, type RelatedLink } from '@/components/marketplace/seo-article-related'
import { MARKETPLACE_GUIDES } from '@/lib/expat-guides'
import { PHONE_GUIDES } from '@/lib/phone-guides'
import { subjectOf, subjectPaths } from '@/lib/topic-hubs'
import { guideEntry as teachEntry, isLive as teachLive, teachPath } from '@/lib/teach-guides/registry'
import { GUIDE_EXCEPTIONS } from './edition'
import { guidePromo, type PromoTopic } from './promo'
import { GUIDE_BASE, guideBlurb, guideEntry, guideLabel, guidePath, isGuideListed, isGuideLive, liveGuides } from './registry'

type Lang = 'en' | 'vi'

/** The subject of a guide Reach filed under none, by what it sells. Cars and motorbikes FOR SALE are not here: those subjects are about renting. */
const SUBJECT_FOR: Partial<Record<PromoTopic, string>> = {
  homes: 'rentals', 'homes-hanoi': 'rentals', 'homes-danang': 'rentals',
  'motorbike-rental': 'motorbikes', 'car-rental': 'cars',
  phones: 'electronics', laptops: 'electronics', tvs: 'electronics', monitors: 'electronics', esim: 'electronics',
  furniture: 'furniture', kitchen: 'furniture', cleaning: 'services', goods: 'secondhand',
  'teaching-jobs': 'teachers', teachers: 'teachers',
}
/** The shops whose guide is filed nowhere: a work permit is a teacher's question. */
const SUBJECT_FOR_SHOP: Record<string, string> = { evisasaigon: 'teachers' }

/** What is left without a subject, in three groups that do belong together. */
type Group = 'vehicles-for-sale' | 'sights' | 'other'
/** Days off and where to go on them. */
const DAYS_OUT = /(?:^|-)(?:holidays|ngay-nghi|events|su-kien)(?:-|$)/
function groupOf(slug: string): Group {
  if (DAYS_OUT.test(slug)) return 'sights'
  const p = guidePromo(slug)
  if (p?.topic === 'cars' || p?.topic === 'motorbikes' || p?.shop === 'otoluotsaigon') return 'vehicles-for-sale'
  if (p?.topic === 'tours' || p?.shop === 'vinwonders') return 'sights'
  return 'other'
}

/** A tour or an itinerary, by its address (the words topic-hubs.test.ts refuses, and what an itinerary is called). */
const TOUR = /(?:^|[/-])(?:tours?|itinerary|itineraries|lich-trinh)(?:-|$)/
const offered = (slug: string) => !TOUR.test(slug) && !GUIDE_EXCEPTIONS.has(slug)

function subjectFor(slug: string, lang: Lang): string | null {
  const filed = subjectOf(guidePath({ slug, lang }), lang)
  if (filed) return filed
  const p = guidePromo(slug)
  return (p?.topic && SUBJECT_FOR[p.topic]) || (p?.shop && SUBJECT_FOR_SHOP[p.shop]) || null
}

/** The card of a page by its path: a library guide, a teaching guide, or one of the hand-written ones. Null when it is not live, is hidden, or may not be offered. */
export function relatedCard(path: string, now: Date): RelatedLink | null {
  if (!offered(path.split('/').pop()!)) return null
  for (const lang of ['en', 'vi'] as const) {
    if (!path.startsWith(`${GUIDE_BASE[lang]}/`)) continue
    const e = guideEntry(path.slice(GUIDE_BASE[lang].length + 1))
    return e && e.lang === lang && isGuideLive(e, now) && isGuideListed(e) ? { href: path, label: guideLabel(e), blurb: guideBlurb(e) } : null
  }
  const slug = path.split('/').pop()!
  if (path === teachPath(slug)) {
    const t = teachEntry(slug)
    return t && teachLive(t, now) ? { href: path, label: t.label, blurb: t.blurb } : null
  }
  const own = path === `/${slug}` ? PHONE_GUIDES.find((g) => g.slug === slug) ?? MARKETPLACE_GUIDES.find((g) => g.slug === slug) : undefined
  return own ? { href: path, label: own.label, blurb: own.blurb } : null
}

/** The guide's own `related` list, as it was: the library's guide first, then the teaching one. One language: only its own. */
function authoredCards(authored: readonly string[], lang: Lang, now: Date): RelatedLink[] {
  return authored.flatMap((s) => {
    const own = guideEntry(s)
    if (own) return own.lang === lang ? relatedCard(guidePath(own), now) ?? [] : []
    return lang === 'en' ? relatedCard(teachPath(s), now) ?? [] : []
  })
}

/** Fewer than this in a guide's own subject or group, and its authored list tops it up. */
const ENOUGH = 3

export function guideRelated(slug: string, lang: Lang, authored: readonly string[], now: Date = new Date()): RelatedLink[] {
  const self = guidePath({ slug, lang })
  const subject = subjectFor(slug, lang)
  const own = authoredCards(authored, lang, now).filter((r) => r.href !== self)
  // A teaching guide's list was picked for it, and fits it.
  if (subject === 'teachers' && own.length > 0) return own
  const group = groupOf(slug)
  const paths = subject
    ? subjectPaths(subject, lang)
    : liveGuides(now).filter((e) => e.lang === lang && !subjectFor(e.slug, lang) && groupOf(e.slug) === group).map(guidePath)
  let cards = paths.flatMap((p) => (p !== self ? relatedCard(p, now) ?? [] : []))
  // "Electronics" holds phones, laptops and TVs: a phone's reader gets phones, while that leaves enough to fill the cards.
  // And a tenant's guide leaves out the ones for landlords (promo.ts `post-home`: "list your home").
  const mine = guidePromo(slug)
  const landlord = mine?.action === 'post-home'
  const closer = mine?.topic ? cards.filter((c) => {
    const p = guidePromo(c.href.split('/').pop()!)
    return p?.topic === mine.topic && (landlord || p?.action !== 'post-home')
  }) : []
  if (closer.length >= KEEP_READING_MAX) cards = closer
  if (cards.length >= ENOUGH) return cards
  const out = new Map(cards.map((c) => [c.href, c]))
  for (const r of own) if (!out.has(r.href)) out.set(r.href, r)
  // Nothing else fits (two guides on selling through AI assistants): the guides about selling.
  if (out.size < ENOUGH) for (const p of subjectPaths('secondhand', lang)) {
    const r = p !== self && !out.has(p) ? relatedCard(p, now) : null
    if (r) out.set(p, r)
  }
  return [...out.values()]
}

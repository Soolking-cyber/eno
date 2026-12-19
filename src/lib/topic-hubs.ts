/**
 * "START HERE" LINKS (owner, 2026-12-18: "yes" to one "Start here" links block on every guide page). Reach sorts every English and Vietnamese guide into a
 * subject and a person marks one guide of each "Start here"; scripts/carry-topic-hubs.mjs writes both into src/generated/topic-hubs.json. SeoArticle's
 * "Keep reading" then opens with:
 *   - on a guide of a subject: the subject's "Start here" guide, and the subject's listings page;
 *   - on the "Start here" guide itself: the listings page, and below the cards every guide of its subject, as plain links.
 *
 * ⛔ An extension of the existing "Keep reading" block, not a row of its own (eno-no-unasked-ui-rows): the two cards take two of its six slots, and the
 * picker keeps its two alphabetical slots (seo-article-related.ts), so every guide still has an inbound card.
 * ⛔ English and Vietnamese originals only: a folder copy (`translationOf`) never gets it, its words are the article's language and only these two exist
 * here (seo-article.tsx: every word the shell adds is in the article's language). A Vietnamese guide links Vietnamese pages only (A1-LANG): a subject with no
 * Vietnamese listings page has no listings card in Vietnamese (the carry leaves `money` null).
 * The cards carry data-topic-link and the list data-topic-list, so Reach can tell them from the guide's own text: its topic map counts only the "Start
 * here" guide's list (that guide's links out), never the cards every guide repeats.
 */
import data from '@/generated/topic-hubs.json'
import type { RelatedLink } from '@/components/marketplace/seo-article-related'
import { RENT_TOOLS, rentToolPath } from '@/lib/rent-tools/registry'

// pillar null: a subject whose "Start here" guide does not fit its guides (travel, schools: scripts/carry-topic-hubs.mjs) shows its listings card alone.
type Hub = { label: string; subject: string; pillar: { path: string; title: string } | null; money: string | null; pages: { path: string; title: string }[] }
export type TopicHubs = Partial<Record<'en' | 'vi', Record<string, Hub>>>
export type TopicCard = RelatedLink & { topic: true }
export type TopicLinks = { pinned: TopicCard[]; list: { label: string; links: { href: string; label: string }[] } | null }

const HUBS = data as TopicHubs

/** The subject Reach filed the page at `path` under, or null (travel, and anything new since the last carry). */
export function subjectOf(path: string, lang: 'en' | 'vi', hubs: TopicHubs = HUBS): string | null {
  return Object.entries(hubs[lang] ?? {}).find(([, h]) => h.pages.some((p) => p.path === path))?.[0] ?? null
}
/** Every page of a subject in one language, its "Start here" guide included. */
export function subjectPaths(subject: string, lang: 'en' | 'vi', hubs: TopicHubs = HUBS): string[] {
  return (hubs[lang]?.[subject]?.pages ?? []).map((p) => p.path)
}

/**
 * The rent check, on the guides about what a home in Ho Chi Minh City rents for (2026-12-20): the reader came for a price, and the tool answers it for
 * their own flat. One of Keep reading's six slots, like the other two cards. The tool covers Ho Chi Minh City only, so a Hanoi or Da Nang guide never gets it.
 */
const RENTS_IN_HCMC = /^(?=.*(?:rent|district|thue|gia-))(?=.*(?:ho-chi-minh|rent-prices$|district-\d|tphcm|tp-ho-chi-minh|quan-\d))/
function rentCheckCard(subject: string, path: string, lang: 'en' | 'vi'): TopicCard[] {
  if (subject !== 'rentals' || !RENTS_IN_HCMC.test(path)) return []
  const t = RENT_TOOLS['hcmc-rent-check']
  return [{ href: rentToolPath('hcmc-rent-check', lang), label: t.label[lang], blurb: t.blurb[lang], topic: true }]
}

/** The "Start here" links of the page at `path` (its plain path, as Reach's Library has it), or null when it is in no subject or not English/Vietnamese. */
export function topicLinks(path: string, lang: string, hubs: TopicHubs = HUBS): TopicLinks | null {
  if (lang !== 'en' && lang !== 'vi') return null
  const vi = lang === 'vi'
  for (const [subject, hub] of Object.entries(hubs[lang] ?? {})) {
    const isPillar = hub.pillar?.path === path
    if (!isPillar && !hub.pages.some((p) => p.path === path)) continue
    const money: TopicCard[] = hub.money
      ? [{ href: hub.money, label: vi ? `${hub.label} trên eno.vn` : `${hub.label} on eno.vn`, blurb: vi ? 'Xem các tin đăng trên eno.vn.' : 'Browse the listings on eno.vn.', topic: true }]
      : []
    money.push(...rentCheckCard(subject, path, lang))
    if (!hub.pillar) return money.length ? { pinned: money, list: null } : null
    if (!isPillar) {
      const start: TopicCard = { href: hub.pillar.path, label: hub.pillar.title, blurb: vi ? `Bắt đầu từ đây: bài nên đọc trước về ${hub.subject}.` : `Start here: the guide to read first on ${hub.subject}.`, topic: true }
      return { pinned: [start, ...money], list: null }
    }
    const links = hub.pages.filter((p) => p.path !== path).map((p) => ({ href: p.path, label: p.title }))
    return { pinned: money, list: links.length ? { label: vi ? `Tất cả hướng dẫn về ${hub.subject}` : `All guides on ${hub.subject}`, links } : null }
  }
  return null
}

/**
 * Keep reading's six slots (seo-article-related.ts KEEP_READING_MAX; topic-hubs.test.ts keeps the two equal). Here and not imported: the shell's tests
 * mock that module with keepReading alone.
 */
export const KEEP_READING_SLOTS = 6
/** "Keep reading": the "Start here" cards first, then the page's own related guides without them, picked by `pick` into the slots left. */
export function withTopicCards<T extends { href: string }>(pinned: readonly TopicCard[], related: readonly T[] | undefined, pick: (rest: T[], max: number) => T[], max = KEEP_READING_SLOTS): (T | TopicCard)[] {
  const taken = new Set(pinned.map((c) => c.href))
  return [...pinned, ...pick((related ?? []).filter((r) => !taken.has(r.href)), Math.max(0, max - pinned.length))]
}

import type { Metadata } from 'next'
import { markdownCopy } from '@/lib/markdown-copy'
import { sharesTitleHead } from '@/lib/shared-title-heads'
import { notFound } from 'next/navigation'
import { SITE_NAME } from '@/lib/edition'
import { SEARCH_TITLE } from '@/lib/teach-guides/search-titles'
import { pageShare, withinResult } from '@/lib/site-identity'
import { SeoArticle, type ArticleContent } from '@/components/marketplace/seo-article'
import { HOW_WE_MAKE_GUIDES } from '@/lib/article-authors'
import { GuideFigure, TEACH_PROFILE_CTA, TeachDataLink, TeachKeyPoints, TeachNextStep, teachGuideSections } from '@/components/marketplace/teach-guide-body'
import { TEACHER_COST_INDEX_GUIDES, TEACHER_COST_INDEX_NAME, TEACHER_COST_INDEX_PATH } from '@/lib/teacher-cost-index'
import { guideEntry, isLive, isLiveTeachHref, releasedGuides, TEACH_BASE, teachGuideDates, teachPath } from '@/lib/teach-guides/registry'
import { teachGuideContent } from '@/lib/teach-guides/content'
import { districtLinksAsText } from '@/lib/teach-guides/district-links'
import { requestNow } from '@/lib/teach-guides/request-clock'
import { TEACH_ROBOTS } from '@/lib/teach-guides/robots'
import { teachCardImage, teachCardPaths } from '@/lib/teach-guides/share-cards'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { GuideMoreShelf, GuidePromoShelf } from '@/components/marketplace/guide-promo'
import { articleStrings, swapStrings, type ArticleStrings } from '@/lib/i18n/article-text'
import { folderPath, hasFolderTwin, hreflangOf, indexedFolderTwins, liveFolderOf, type FolderLang } from '@/lib/lang-pinned'
import { folderIndexing } from '@/lib/lang-alternates'

/**
 * ONE ROUTE FOR THE WHOLE TEACH-IN-VIETNAM LIBRARY — the guides are data (src/content/teach-in-vietnam,
 * schema.ts), rendered through the house article (SeoArticle) so they share its date line, contents
 * list, Keep reading, FAQ block and Article/FAQPage JSON-LD with every other guide on the site.
 *
 * ⚠️ RELEASED IN WAVES (registry.ts `published`): a guide before its date is a 404, exactly like a slug
 * that does not exist — no "coming soon" page, which would be a thin URL. `generateStaticParams`
 * prerenders the guides live at build time; later waves render on demand the first time they are asked
 * for after their date and are then cached like the rest (dynamicParams stays true for that).
 * ⚠️ No loading.tsx in this segment, so notFound() is a real 404 (see c/[category]/(index)/page.tsx).
 */
export const revalidate = 3600

export function generateStaticParams() {
  return releasedGuides().map((e) => ({ slug: e.slug }))
}

type Props = { params: Promise<{ lang: string; slug: string }> }

function load(slug: string, now: Date) {
  const entry = guideEntry(slug)
  const guide = teachGuideContent(slug)
  return entry && guide && isLive(entry, now) ? { entry, guide } : null
}

/** The folder this page renders in (its `[lang]` segment), where the guide's translation is complete. */
function folderFor(seg: string, path: string): FolderLang | null {
  const folder = liveFolderOf(seg)
  return folder && hasFolderTwin(path, folder) ? folder : null
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { slug, lang: seg } = await params
  const hit = load(slug, requestNow())
  if (!hit) return { title: `Not found | ${SITE_NAME}`, robots: { index: false } }
  // The site's name only where it fits (Seobility crawl 4, 2026-11-25: 26 guides at 581–633 px of 580 with it).
  const plain = teachPath(slug)
  const folder = folderFor(seg, plain)
  const guide = folder ? swapStrings(hit.guide, await articleStrings(folder, 'teach-in-vietnam', slug)) : hit.guide
  const fullTitle = `${(!folder && SEARCH_TITLE[slug]?.text) || guide.title} | ${SITE_NAME}`
  const fullDescription = (!folder && SEARCH_TITLE[slug]?.description) || guide.description
  const { title, description } = withinResult(fullTitle, fullDescription, { keepTail: !!folder && sharesTitleHead(folder, plain) })
  const path = folder ? folderPath(folder, plain) : plain
  // Only the folders Google may index (lang-pinned.ts INDEXED_FOLDERS): a copy in any other folder is `noindex` and named by no page.
  const folders = indexedFolderTwins(plain)
  const languages = folders.length ? { en: plain, ...Object.fromEntries(folders.map((f) => [hreflangOf(f), folderPath(f, plain)])), 'x-default': plain } : null
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(seg, {
    title,
    description,
    alternates: { canonical: path, ...(languages ? { languages } : {}), ...(folder ? {} : markdownCopy(plain)) },
    // Discover's large image preview and nothing else: index and follow stay the default (robots.ts).
    robots: TEACH_ROBOTS,
    // The guide's own share card (share-cards.ts), not the marketplace's — og:image and, through pageShare, twitter:image.
    // A card is not a search result: it keeps the full title and description.
    ...pageShare({ title: fullTitle, description: fullDescription, url: path, type: 'article', images: [teachCardImage(slug)] }),
  })
}

export default async function TeachGuidePage({ params }: Props) {
  const { slug, lang: seg } = await params
  // ONE clock for the whole render: release gate, in-text links and Keep reading agree on what is live.
  const now = requestNow()
  const hit = load(slug, now)
  if (!hit) notFound()
  const { entry } = hit
  const folder = folderFor(seg, teachPath(slug))
  const guide = folder ? swapStrings(hit.guide, await articleStrings(folder, 'teach-in-vietnam', slug)) : hit.guide
  const words: ArticleStrings | undefined = folder ? await articleStrings(folder, 'article-chrome', 'chrome') : undefined
  const w = (en: string) => words?.[en] ?? en
  const at = (path: string) => (folder && hasFolderTwin(path, folder) ? folderPath(folder, path) : path)
  // A district rentals page under the indexing floor now (a 404 when empty), whatever it was on the approval day: its
  // link renders as plain text, like a guide not yet released (district-links.ts).
  const districtText = await districtLinksAsText(guide)
  const isLiveHref = (href: string) => isLiveTeachHref(href, now) && !districtText.has(href.split('#')[0])

  const related = guide.related
    .map((s) => guideEntry(s))
    .filter((e): e is NonNullable<typeof e> => !!e && isLive(e, now))
    .map((e) => ({ slug: e.slug, href: teachPath(e.slug), label: e.label, blurb: e.blurb }))
  // On a folder page: the guides with a copy there, under their translated titles.
  const shownRelated = folder
    ? await Promise.all(related.filter((r) => hasFolderTwin(r.href, folder)).map(async (r) => {
        const doc = teachGuideContent(r.slug)
        const own = await articleStrings(folder, 'teach-in-vietnam', r.slug)
        return { href: folderPath(folder, r.href), label: (doc && own[doc.h1]) ?? r.label, blurb: (doc && own[doc.description]) ?? r.blurb }
      }))
    : related.map(({ href, label, blurb }) => ({ href, label, blurb }))

  // What this guide's reader can do on eno.vn (owner 2026-12-09): a guide about living here, the homes to rent; every other teach guide
  // is for a teacher, so the teaching jobs and a free teacher profile.
  const promo = entry.rail === 'homes' ? { topic: 'homes' as const } : { topic: 'teaching-jobs' as const, action: 'join' as const }
  const content: ArticleContent = {
    eyebrow: guide.eyebrow,
    h1: guide.h1,
    intro: guide.intro,
    promo: <GuidePromoShelf promo={promo} />,
    midRow: <GuideMoreShelf promo={promo} slug="" />,
    canonical: at(teachPath(slug)),
    // The Article JSON-LD `image`: the guide's card in Google's three shapes, 16x9, 4x3 and 1x1.
    image: teachCardPaths(slug),
    lang: folder ?? 'en',
    ...(folder ? { words, translationOf: teachPath(slug) } : {}),
    ...teachGuideDates(slug),
    // ⛔ The person's approval on record (registry `reviewed`, digest-checked in src/lib/teach-guides/content.ts), and current — not
    // older than the page's "Updated" date, the library's rule: the name and date after the AI line, and the byline. ⛔ A folder copy
    // names no one (gate 2026-12-21): the person approved the English, not this machine translation.
    ...(entry.reviewed && !folder && entry.reviewed >= (teachGuideDates(slug).updated ?? '') ? { approved: { on: entry.reviewed, how: HOW_WE_MAKE_GUIDES.en } } : {}),
    breadcrumb: [
      // The site's name, not "Home" (Seobility, 2026-11-23: "Home" also names the furniture category's tile, two targets for one anchor).
      { label: SITE_NAME, href: at('/') },
      { label: w('Teach in Vietnam'), href: at(TEACH_BASE) },
      { label: folder ? guide.h1 : entry.label, href: at(teachPath(slug)) },
    ],
    ledeRow: (
      <>
        <TeachKeyPoints g={guide} isLiveHref={isLiveHref} lang={folder ?? 'en'} words={words} />
        {/* Its pictures (owner, 2026-12-09: "add them into queue so they will look nicer and easier to read"), drawn and approved in Reach
            (app/api/_page-pictures.ts) and carried by scripts/carry-page-pictures.mjs: the hero here, as a library guide places it, the
            figures after their sections. ⚠️ Not the share card or the JSON-LD image: those stay the guide's card (page.test.ts). */}
        {guide.images?.hero ? <GuideFigure pic={guide.images.hero} lang={folder ?? 'en'} priority words={words} /> : null}
        {/* The data page built on this guide's figures, for the two guides it restates (teacher-cost-index.ts). */}
        {!folder && (TEACHER_COST_INDEX_GUIDES as readonly string[]).includes(slug) && (
          <TeachDataLink
            href={TEACHER_COST_INDEX_PATH}
            label={TEACHER_COST_INDEX_NAME}
            text="what Ho Chi Minh City apartment rents take from a full-time teacher's modelled take-home pay, by district, every month."
          />
        )}
      </>
    ),
    /**
     * THE GUIDE'S WAY IN, NOT ONLY AT THE END (UI climb 2026-11-09, phone UX hunt): two phone screens of intro and Key Points
     * held nothing to act on; the profile was offered only in TeachNextStep after every section. The one brand CTA, as the
     * hub carries it (teach-in-vietnam/page.tsx), under the Key Points (SeoArticle draws `ledeRow` first). Not repeated at the
     * end: TeachNextStep already leads with the same profile. Not on the leaving checklist: a teacher on the way out of Vietnam
     * has no use for a new profile at the top of it.
     */
    ...(slug === 'leaving-vietnam-checklist-for-teachers' ? {} : { cta: { ...TEACH_PROFILE_CTA, label: w(TEACH_PROFILE_CTA.label) } }),
    sections: teachGuideSections(guide, isLiveHref, folder ?? 'en', { figures: true, words }),
    afterSections: <TeachNextStep words={words} />,
    // The inventory the guide has just explained how to use (SeoArticle `rail`): it renders only with at
    // least four live listings, so a thin shelf leaves the guide ending as it would anyway.
    ...(entry.rail === 'jobs'
      ? { rail: { target: { categorySlug: 'jobs', subcategoryIn: ['teaching'], order: 'recent' as const }, title: w('Teaching jobs now'), cta: w('Browse jobs') } }
      : entry.rail === 'homes'
        ? { rail: { target: { categorySlug: 'rentals', subcategoryIn: HOME_RENTAL_SUBCATS }, title: w('Homes for rent now'), cta: w('Browse rentals') } }
        : {}),
    related: shownRelated,
    faqs: guide.faqs,
  }
  return <SeoArticle content={content} />
}

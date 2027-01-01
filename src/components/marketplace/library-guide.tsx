import type { Metadata } from 'next'
import { Fragment } from 'react'
import { markdownCopy } from '@/lib/markdown-copy'
import { HOW_WE_MAKE_GUIDES } from '@/lib/article-authors'
import { sharesTitleHead } from '@/lib/shared-title-heads'
import { notFound } from 'next/navigation'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { guideContent } from '@/lib/guides/content'
import { GUIDE_BASE, guideBlurb, guideDates, guideEntry, guideLabel, guidePath, isGuideListed, isGuideLive, liveGuides } from '@/lib/guides/registry'
import { pageShare, withinResult } from '@/lib/site-identity'
import { isLiveTeachHref } from '@/lib/teach-guides/registry'
import { requestNow } from '@/lib/teach-guides/request-clock'
import { TEACH_ROBOTS } from '@/lib/teach-guides/robots'
import Link from 'next/link'
import { ChevronRight } from '@/components/ui/icons'
import { Rows, Row } from '@/components/ui/rows'
import { AdSenseSlot } from './adsense-slot'
import { GuideMoreShelf, GuidePromoShelf, guideLiveLine } from './guide-promo'
import { RENTAL_JOURNEY_GUIDES, RentalJourneyLinks } from './rental-journey-links'
import { SELLER_JOURNEY_GUIDES, SellerJourneyLinks } from './seller-journey-links'
import { guidePromo } from '@/lib/guides/promo'
import { guideTicket } from '@/lib/guide-tickets'
import { GuideTicket } from './guide-ticket'
import { guideRelated } from '@/lib/guides/related'
import { GUIDE_SEARCH, withoutPastYear } from '@/lib/guides/search-titles'
import { openWithLine } from '@/lib/guides/live-line'
import { keepReading, type RelatedLink } from './seo-article-related'
import { HereLink, P, SeoArticle, type ArticleContent, type ArticleSection } from './seo-article'
import { GuideFigure, TeachKeyPoints, teachGuideSections } from './teach-guide-body'
import { guideImageSrc, readingMinutes, storedSize } from '@/lib/guides/guide-images'
import { titleWithSite } from '@/lib/meta-description'
import { RENT_TOOLS, RENT_TOOL_SLUGS, rentToolPath } from '@/lib/rent-tools/registry'
import { MARKETPLACE_GUIDES, expatGuidePath } from '@/lib/expat-guides'
import { PHONE_GUIDES_SECTION, phoneGuidesIn } from '@/lib/phone-guides'
import { folderPath, hasFolderTwin, hreflangOf, indexedFolderTwins, liveFolderOf, localizedHref, type FolderLang } from '@/lib/lang-pinned'
import { folderIndexing } from '@/lib/lang-alternates'
import { articleStrings, swapStrings, type ArticleStrings } from '@/lib/i18n/article-text'
import { folderText } from '@/lib/i18n/folder-copy'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'

/**
 * One page for a guide in the general library (src/lib/guides), at /guides/<slug> in English and /huong-dan/<slug> in Vietnamese. A slug asked for at the other language's address is a 404, so
 * each article has one URL. An unreleased guide is a 404 too, exactly like a slug that does not exist.
 */
type Lang = 'en' | 'vi'

/** A link to a library guide is live when that guide is, at its own language's address. Anything else is the Teach in Vietnam library's call. */
function isLiveHref(href: string, now: Date): boolean {
  const path = href.split(/[?#]/)[0]
  for (const lang of ['en', 'vi'] as const) {
    if (path === GUIDE_BASE[lang]) return liveGuides(now).some((e) => e.lang === lang)
    if (!path.startsWith(`${GUIDE_BASE[lang]}/`)) continue
    const e = guideEntry(path.slice(GUIDE_BASE[lang].length + 1))
    return !!e && e.lang === lang && isGuideLive(e, now) && isGuideListed(e)
  }
  return isLiveTeachHref(href, now)
}

/**
 * ⛔ THE LANGUAGES ONE GUIDE IS DECLARED IN — the same set on its English page, its Vietnamese pair and every indexed folder copy, so
 * no page names one that does not name it back. Only folders Google may index (lang-pinned.ts INDEXED_FOLDERS — indexedFolderTwins):
 * a copy in any other folder is `noindex` and declares nothing (folderIndexing). Without one it is what it always was: the pair, or nothing.
 */
function guideAlternates(entry: { slug: string; lang: Lang; pair?: string }, now: Date): Record<string, string> | null {
  const pair = entry.pair ? guideEntry(entry.pair) : null
  const livePair = pair && isGuideLive(pair, now) ? pair : null
  const en = entry.lang === 'en' ? entry : livePair?.lang === 'en' ? livePair : null
  const folders = en ? indexedFolderTwins(guidePath(en)) : []
  if (!livePair && !folders.length) return null
  const out: Record<string, string> = { ...(livePair ? { [livePair.lang]: guidePath(livePair) } : {}), [entry.lang]: guidePath(entry) }
  if (en && folders.length) {
    for (const f of folders) out[hreflangOf(f)] = folderPath(f, guidePath(en))
    out['x-default'] = guidePath(en)
  }
  return out
}

/** The folder a page renders in: only an English guide has folder copies, and only where its translation is complete. */
const folderFor = (seg: string | undefined, lang: Lang, path: string): FolderLang | null => {
  const folder = seg && lang === 'en' ? liveFolderOf(seg) : null
  return folder && hasFolderTwin(path, folder) ? folder : null
}

/**
 * A related guide on a folder page: its own title and blurb in the language, at its folder address; one without a copy is left out. Picked BEFORE its words
 * are read (each card reads one file), from the library's and the teaching guides only: the hand-written pages keep their copy elsewhere.
 */
async function folderRelated(cards: readonly RelatedLink[], self: { canonical: string; h1: string }, folder: FolderLang) {
  // A card's own name is in the folder's copy (article-chrome/cards.json) where the guide's title differs from it.
  await primeFolderCopy(folder)
  const copied = cards.filter((r) => r.href.split('/').length === 3 && hasFolderTwin(r.href, folder))
  const rows = await Promise.all(keepReading(copied, self).map(async (r) => {
    const slug = r.href.split('/').pop()!
    const words = await articleStrings(folder, r.href.startsWith(`${GUIDE_BASE.en}/`) ? 'guides' : 'teach-in-vietnam', slug)
    return [{ href: folderPath(folder, r.href), label: words[r.label] ?? folderText(r.label, folder), blurb: words[r.blurb] ?? folderText(r.blurb, folder) }]
  }))
  return rows.flat()
}

/**
 * Whether a page's description may open with the guide's live sentence (libraryGuideMetadata): the guide's own-language page, under no
 * hand-set description. Its shelves count the lane's pick only then, so the page and its metadata share one read and a folder copy reads none.
 */
const takesLiveLine = (slug: string, folder: FolderLang | null) => !folder && !GUIDE_SEARCH[slug]?.description

function load(slug: string, lang: Lang, now: Date) {
  if (IS_SERVICES) return null
  const entry = guideEntry(slug)
  if (!entry || entry.lang !== lang || !isGuideLive(entry, now)) return null
  const guide = guideContent(slug)
  return guide ? { entry, guide } : null
}

/** Each language's list of its guides, in its own words, so no guide is reachable from the sitemap alone. A 404 until that language has one: an empty hub is a thin URL. */
/** The guides list draws a Google ad after each this many… */
const HUB_AD_AFTER = 10
/** …and this many at most: with the article's own (articleAdSections) the page stays within four, which Article 14 states. */
const HUB_ADS = 2
/** The list cut where its ads go: blocks of ten, then the rest. */
export function hubBlocks<T>(guides: readonly T[]): T[][] {
  const cuts = Math.min(HUB_ADS, Math.max(0, Math.ceil(guides.length / HUB_AD_AFTER) - 1))
  return Array.from({ length: cuts + 1 }, (_, i) => guides.slice(i * HUB_AD_AFTER, i < cuts ? (i + 1) * HUB_AD_AFTER : undefined))
}

const HUB = {
  en: {
    path: GUIDE_BASE.en, crumb: 'Guides', listTitle: 'All guides', phonesTitle: 'Phones and tablets', marketTitle: 'Buying, selling and renting', toolsTitle: 'Tools', allTools: 'All tools', howTitle: 'How these are made', other: 'Hướng dẫn bằng tiếng Việt',
    title: 'Guides to living and doing business in Vietnam',
    // The H1's "doing business" in the text (Seobility crawl 9); within 155 characters.
    description: 'Practical guides from eno.vn on renting, hiring, selling and doing business in Vietnam, checked against their sources and approved by the eno.vn team.',
    how: 'Each guide is drafted with AI from pages it cites, its key facts are checked against those pages, and a person on the eno.vn team reads and approves it before it goes live. Every guide lists its sources, the day they were last checked and the day it was approved; a guide changed after that is approved again.',
  },
  vi: {
    path: GUIDE_BASE.vi, crumb: 'Hướng dẫn', listTitle: 'Tất cả bài hướng dẫn', phonesTitle: 'Điện thoại và máy tính bảng', marketTitle: 'Mua, bán và thuê', toolsTitle: 'Công cụ', allTools: 'Tất cả công cụ', howTitle: 'Cách các bài này được viết', other: 'Guides in English',
    title: 'Hướng dẫn về cuộc sống và kinh doanh ở Việt Nam',
    description: 'Hướng dẫn thực tế từ eno.vn về thuê nhà, đi lại, tuyển dụng và bán hàng ở Việt Nam, được kiểm tra với nguồn và do đội ngũ eno.vn duyệt trước khi đăng.',
    how: 'Mỗi bài được AI soạn từ các trang mà bài trích dẫn, các thông tin chính được đối chiếu với chính các trang đó, rồi một người trong đội ngũ eno.vn đọc và duyệt trước khi đăng. Mỗi bài đều ghi nguồn, ngày kiểm tra nguồn gần nhất và ngày được duyệt; bài sửa sau đó phải được duyệt lại.',
  },
} as const

const hubGuides = (lang: Lang, now: Date) => (IS_SERVICES ? [] : liveGuides(now).filter((e) => e.lang === lang))

/** The English hub's words in a folder language: no claim about a person's approval, which is of the English text. */
const HUB_FOLDER = {
  description: 'Practical guides from eno.vn on renting, hiring, selling and doing business in Vietnam, checked against their sources.',
  how: 'Each guide is written in English from pages it cites and checked against those pages; this page is a machine translation of it. Every guide lists its sources and the day they were last checked.',
} as const

function hubAlternates(): Record<string, string> | null {
  const folders = indexedFolderTwins(GUIDE_BASE.en)
  if (!folders.length) return null
  return { en: GUIDE_BASE.en, ...Object.fromEntries(folders.map((f) => [hreflangOf(f), folderPath(f, GUIDE_BASE.en)])), 'x-default': GUIDE_BASE.en }
}

export async function libraryHubMetadata(lang: Lang, seg?: string): Promise<Metadata> {
  if (!hubGuides(lang, requestNow()).length) return { title: `Not found | ${SITE_NAME}`, robots: { index: false } }
  const hub = HUB[lang]
  const folder = folderFor(seg, lang, hub.path)
  const words = folder ? await articleStrings(folder, 'article-chrome', 'chrome') : {}
  const title = titleWithSite(words[hub.title] ?? hub.title, SITE_NAME)
  const description = folder ? (words[HUB_FOLDER.description] ?? HUB_FOLDER.description) : hub.description
  const path = folder ? folderPath(folder, hub.path) : hub.path
  const languages = lang === 'en' ? hubAlternates() : null
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(seg ?? lang, { title, description, alternates: { canonical: path, ...(languages ? { languages } : {}) }, robots: TEACH_ROBOTS, ...pageShare({ title, description, url: path, type: 'website' }) })
}

/**
 * The hub's Tools section: the rent tools (src/lib/rent-tools/registry.ts), in the hub's language and at its address, in
 * the same row shape as the guides. MARKETPLACE ONLY, like the tool pages themselves (they 404 on the services build), so
 * eno.forum gets no section and no link to a 404 — an empty list, spread into the sections.
 */
export function rentToolsHubSection(lang: Lang): ArticleSection[] {
  if (IS_SERVICES) return []
  return [
    {
      id: 'tools',
      title: HUB[lang].toolsTitle,
      body: (
        <Rows bordered className="max-w-[60ch]">
          {RENT_TOOL_SLUGS.map((s) => (
            <TitleRow key={s} href={rentToolPath(s, lang)} label={RENT_TOOLS[s].label[lang]} blurb={RENT_TOOLS[s].blurb[lang]} />
          ))}
          {/* Then the hub of every tool, the ones eno Reach writes included (/tools). */}
          <Row className="py-0">
            <Link href={localizedHref('/tools', lang)} className="group grid grid-cols-[minmax(0,1fr)_1rem] items-center gap-x-3 py-4">
              <span className="block min-w-0 text-lg font-bold leading-snug text-foreground group-hover:text-accent-foreground">{HUB[lang].allTools}</span>
              <ChevronRight className="size-4 text-ink-4 group-hover:text-accent-foreground" aria-hidden />
            </Link>
          </Row>
        </Rows>
      ),
    },
  ]
}

/**
 * The guides that live at the site root, outside this library: the phone guides (src/lib/phone-guides.ts) and the marketplace
 * guides (src/lib/expat-guides.ts MARKETPLACE_GUIDES), each hub listing its own language's, at their own addresses, in the
 * library's row shape. OpenSEO audit 2026-12-07: only their siblings and the four a category page shows linked them, so the
 * crawl reached most at four or five clicks from the home page; the hub is one click from every page (the footer).
 * MARKETPLACE ONLY, like the Tools section. A folder hub gets neither: these guides have no folder copies.
 */
export function rootGuidesHubSections(lang: Lang): ArticleSection[] {
  if (IS_SERVICES) return []
  const groups = [
    { id: PHONE_GUIDES_SECTION, title: HUB[lang].phonesTitle, guides: phoneGuidesIn(lang) },
    { id: 'buying-selling-renting', title: HUB[lang].marketTitle, guides: MARKETPLACE_GUIDES.filter((g) => (g.lang ?? 'en') === lang) },
  ]
  return groups
    .filter((g) => g.guides.length > 0)
    .map((g) => ({
      id: g.id,
      title: g.title,
      body: (
        <Rows bordered className="max-w-[60ch]">
          {g.guides.map((e) => (
            <TitleRow key={e.slug} href={expatGuidePath(e.slug)} label={e.label} blurb={e.blurb} />
          ))}
        </Rows>
      ),
    }))
}

/**
 * A hub row: the title on a line, what it answers under it, a hairline between, the whole row the click.
 * ⛔ THE LINK IS THE TITLE, STRETCHED OVER THE ROW by its ::after (seo-article.tsx's "Keep reading", the same reason): the
 * whole row as one <a> made its anchor text the title AND the blurb, 200–240 characters (Seobility crawl 5, "anchor text
 * too long", every guide /guides and /huong-dan list). The row still takes the click, the hover and the focus ring.
 */
function TitleRow({ href, label, blurb }: { href: string; label: string; blurb: string }) {
  return (
    <Row className="py-0">
      <div className="group relative grid grid-cols-[minmax(0,1fr)_1rem] items-center gap-x-3 py-4">
        <span className="min-w-0">
          <span className="block text-lg font-bold leading-snug text-foreground group-hover:text-accent-foreground">
            <Link href={href} className="outline-none after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-ring">{label}</Link>
          </span>
          <span className="mt-1 block text-base leading-relaxed text-body">{blurb}</span>
        </span>
        <ChevronRight className="size-4 text-ink-4 group-hover:text-accent-foreground" aria-hidden />
      </div>
    </Row>
  )
}

export async function LibraryHub({ lang, seg }: { lang: Lang; seg?: string }) {
  const now = requestNow()
  const hub = HUB[lang]
  const folder = folderFor(seg, lang, hub.path)
  // On a folder hub: the guides with a folder copy only, so no row leads out of the language.
  const guides = hubGuides(lang, now).filter((e) => !folder || hasFolderTwin(guidePath(e), folder))
  if (!guides.length) notFound()
  const words: ArticleStrings = folder ? await articleStrings(folder, 'article-chrome', 'chrome') : {}
  const w = (t: string) => words[t] ?? t
  const at = (p: string) => (folder ? folderPath(folder, p) : p)
  const heads = new Map(folder ? await Promise.all(guides.map(async (e) => [e.slug, await articleStrings(folder, 'guides', e.slug)] as const)) : [])
  const own = (e: { slug: string }, t: string) => heads.get(e.slug)?.[t] ?? t
  const otherLang: Lang = lang === 'en' ? 'vi' : 'en'
  // 2026-11-06 audit: each guide is a row of its own, the shape of SeoArticle's "Keep reading" rows: its title on a line,
  // what it answers under it, a hairline between, the whole row the link. It was a bullet that ran title and blurb into
  // one sentence. The other language's guides close the list they extend, so "How these are made" is only that.
  const sections: ArticleSection[] = [
    {
      id: 'all',
      title: w(hub.listTitle),
      body: (
        <>
          {/* An inline Google ad after each ten guides, two at most (owner, 2026-12-03, 2027-01-01; src/lib/adsense.ts). */}
          {hubBlocks(guides).map((block, i, all) => (
            <Fragment key={block[0].slug}>
              <Rows bordered className="max-w-[60ch]">
                {block.map((e) => (
                  <TitleRow key={e.slug} href={at(guidePath(e))} label={own(e, guideLabel(e))} blurb={own(e, guideBlurb(e))} />
                ))}
              </Rows>
              {i < all.length - 1 && <AdSenseSlot kind="inline" className="my-8" />}
            </Fragment>
          ))}
          {hubGuides(otherLang, now).length > 0 && <P><HereLink href={HUB[otherLang].path}>{hub.other}</HereLink></P>}
        </>
      ),
    },
    // The phone and marketplace guides at the site root, then the tools. Neither on a folder hub: their pages have no folder
    // copies, and the tools' own names are not in the article text.
    ...(folder ? [] : rootGuidesHubSections(lang)),
    ...(folder ? [] : rentToolsHubSection(lang)),
    { id: 'how', title: w(hub.howTitle), body: <P>{folder ? w(HUB_FOLDER.how) : hub.how}</P> },
  ]
  const dates = guides.map((e) => guideDates(e).published).sort()
  const content: ArticleContent = {
    eyebrow: w(hub.crumb), h1: w(hub.title), intro: folder ? w(HUB_FOLDER.description) : hub.description, canonical: at(hub.path), lang: folder ?? lang, ...(folder ? { words, translationOf: hub.path } : {}), published: dates[0], updated: dates[dates.length - 1],
    // A list of guides, not a guide: no byline (each guide carries its own).
    byline: false,
    listing: true,
    adsMax: 4 - HUB_ADS,
    // The site's name, not "Home" (NAV-10; Seobility crawl 5: "Home" also names the furniture category's tile).
    breadcrumb: [{ label: SITE_NAME, href: at('/') }, { label: w(hub.crumb), href: at(hub.path) }],
    sections, faqs: [],
  }
  return <SeoArticle content={content} />
}

export async function libraryGuideMetadata(slug: string, lang: Lang, seg?: string): Promise<Metadata> {
  const now = requestNow()
  const hit = load(slug, lang, now)
  if (!hit) return { title: `Not found | ${SITE_NAME}`, robots: { index: false } }
  // Within a result, the site named once (site-identity.ts withinResult; Seobility crawl 3: 24 guide titles over 580 px,
  // 12 descriptions over 1,000 px).
  const folder = folderFor(seg, lang, guidePath(hit.entry))
  const guide = folder ? swapStrings(hit.guide, await articleStrings(folder, 'guides', slug)) : hit.guide
  // The words people search for, where the guide's own title does not say them (guides/search-titles.ts); a folder copy keeps its translation.
  const search = folder ? undefined : GUIDE_SEARCH[slug]
  const { title, description: fitted } = withinResult(`${search?.title ?? withoutPastYear(guide.title, now)} | ${SITE_NAME}`, search?.description ?? guide.description, { keepTail: !!folder && sharesTitleHead(folder, guidePath(hit.entry)) })
  // ⛔ THE LIVE SENTENCE (src/lib/guides/live-line.ts, owner 2026-12-20): what eno.vn lists of the guide's product, ahead of the guide's own
  // description, in the description and the share text only — never the <title>, which keeps withinResult's fit. Only the page in the
  // guide's own language (a folder copy keeps its translated words), never under a hand-set description (search-titles.ts), and only in the
  // test arm. ⛔ THEN THE GUIDE'S OWN DESCRIPTION WHOLE, WITHOUT withinResult's 155-CHARACTER CUT: Google's snippet documentation says
  // "There's no limit on how long a meta description can be"; the snippet "is truncated in Google Search results as needed, typically to fit
  // the device width". Every other page's description is withinResult's, exactly as before.
  const line = takesLiveLine(slug, folder) ? await guideLiveLine(slug, lang) : null
  const description = line ? openWithLine(line, guide.description) : fitted
  const path = folder ? folderPath(folder, guidePath(hit.entry)) : guidePath(hit.entry)
  const languages = guideAlternates(hit.entry, now)
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(seg ?? lang, {
    title,
    description,
    alternates: { canonical: path, ...(languages ? { languages } : {}), ...(folder || !isGuideListed(hit.entry) ? {} : markdownCopy(path)) },
    robots: isGuideListed(hit.entry) ? TEACH_ROBOTS : { index: false, follow: false },
    ...pageShare({ title, description, url: path, type: 'article', ...heroShare(guide) }),
    // Which approved text this page is showing: eno Reach reads it to say "On eno.vn", because a rewritten guide's address answers with the old words until the deploy.
    // Never on a folder copy: the digest is of the approved English.
    ...(hit.entry.reviewedDigest && !folder ? { other: { 'eno-guide-digest': hit.entry.reviewedDigest } } : {}),
  })
}

/** The hero's public address — the share card and the Article JSON-LD image when a guide has one. */
function heroSrc(g: { images?: { hero?: { id: string } } }): string | null {
  return g.images?.hero ? guideImageSrc(g.images.hero.id) : null
}
function heroShare(g: { images?: { hero?: { id: string; w: number; h: number; alt: string } } }) {
  const src = heroSrc(g)
  const hero = g.images?.hero
  // The size of the file at that address (the carry stores at most 1600 px wide), not the size Codex drew.
  return src && hero ? { images: [{ url: src, width: storedSize(hero).w, height: storedSize(hero).h, alt: hero.alt }] } : {}
}

export async function LibraryGuide({ slug, lang, seg }: { slug: string; lang: Lang; seg?: string }) {
  const now = requestNow()
  const hit = load(slug, lang, now)
  if (!hit) notFound()
  const { entry } = hit
  const folder = folderFor(seg, lang, guidePath(entry))
  const guide = folder ? swapStrings(hit.guide, await articleStrings(folder, 'guides', slug)) : hit.guide
  const words: ArticleStrings | undefined = folder ? await articleStrings(folder, 'article-chrome', 'chrome') : undefined
  const at = (p: string) => (folder ? folderPath(folder, p) : p)
  const shown = folder ?? lang
  const liveHref = (href: string) => isLiveHref(href, now)
  const pair = entry.pair ? guideEntry(entry.pair) : null
  // What the guide sells, under its intro (src/lib/guides/promo.ts): read from the slug, the same on every language's page.
  const promo = guidePromo(slug)
  const related = guideRelated(slug, lang, hit.guide.related, now)
  const content: ArticleContent = {
    eyebrow: guide.eyebrow,
    h1: guide.h1,
    intro: guide.intro,
    // The two HCMC rental guides also open the rental journey (rent check + what is listed now): marketplace only, English and Vietnamese pages.
    // The two "where to sell used items" guides open the seller journey (price it, or post directly): the same rule, task 17.
    ...(promo || (!IS_SERVICES && guideTicket(slug) && (shown === 'en' || shown === 'vi')) || (!IS_SERVICES && (RENTAL_JOURNEY_GUIDES.includes(slug) || SELLER_JOURNEY_GUIDES.includes(slug)) && (shown === 'en' || shown === 'vi'))
      ? { promo: <>{promo ? <GuidePromoShelf promo={promo} slug={slug} liveLine={takesLiveLine(slug, folder)} /> : null}{!IS_SERVICES && RENTAL_JOURNEY_GUIDES.includes(slug) && (shown === 'en' || shown === 'vi') ? <RentalJourneyLinks lang={shown} /> : null}{!IS_SERVICES && SELLER_JOURNEY_GUIDES.includes(slug) && (shown === 'en' || shown === 'vi') ? <SellerJourneyLinks lang={shown} /> : null}{!IS_SERVICES && guideTicket(slug) && (shown === 'en' || shown === 'vi') ? <GuideTicket slug={slug} lang={shown} /> : null}</> }
      : {}),
    canonical: at(guidePath(entry)),
    lang: shown,
    ...(folder ? { words, translationOf: guidePath(entry) } : {}),
    ...guideDates(entry),
    ...(pair && isGuideLive(pair, now) ? { alternate: { lang: pair.lang, href: guidePath(pair), name: guideLabel(pair) } } : {}),
    breadcrumb: [
      { label: SITE_NAME, href: at('/') },
      { label: words?.[HUB[lang].crumb] ?? HUB[lang].crumb, href: at(HUB[lang].path) },
      { label: guide.h1, href: at(guidePath(entry)) },
    ],
    ledeRow: (
      <>
        <TeachKeyPoints g={guide} isLiveHref={liveHref} lang={shown} words={words} />
        {guide.images?.hero ? <GuideFigure pic={guide.images.hero} lang={shown} priority words={words} /> : null}
      </>
    ),
    sections: teachGuideSections(guide, liveHref, shown, { outline: true, figures: true, words }),
    // `liveLine`: as the metadata asks (takesLiveLine), so the page and its description share one read.
    ...(promo?.topic ? { afterSections: <GuideMoreShelf promo={promo} slug={slug} className="mt-14" liveLine={takesLiveLine(slug, folder)} /> } : {}),
    readingMinutes: readingMinutes(guide, lang),
    // The approval on record (registry `reviewed`, digest-checked in src/lib/guides/content.ts), linked to "How we make guides".
    // Never older than the page's own "Updated" date: an approval from before the last change would not be an approval of this text.
    // ⛔ A folder copy never carries it and names no one (gate 2026-12-21): the person approved the English, not this machine translation.
    ...(!folder && entry.reviewed && entry.reviewed >= (guideDates(entry).updated ?? '') ? { approved: { on: entry.reviewed, how: HOW_WE_MAKE_GUIDES[lang], inReach: true } } : {}),
    citations: guide.sources.map((src) => ({ name: src.title, url: src.url })),
    ...(heroSrc(guide) ? { image: [heroSrc(guide)!] } : {}),
    faqs: guide.faqs,
    // Its own subject's guides, in its own language (src/lib/guides/related.ts): the shell picks the cards from them.
    related: folder ? await folderRelated(related, { canonical: guidePath(entry), h1: hit.guide.h1 }, folder) : related,
  }
  return <SeoArticle content={content} />
}

import type { Metadata } from 'next'
import { ListChecks } from '@/components/ui/icons'
import { HereLink, OfficialLink, P, SeoArticle, Ul, type ArticleContent, type ArticleLang, type ArticleSection } from './seo-article'
import { BOLD_MAX, GuideFigure } from './teach-guide-body'
import { GuidePromoShelf } from './guide-promo'
import { SITE_NAME } from '@/lib/edition'
import { guideDates } from '@/lib/expat-guides'
import { guideCardPaths } from '@/lib/guide-cards'
import { guidePromo } from '@/lib/guides/promo'
import { articleStrings, swapStrings, type ArticleStrings } from '@/lib/i18n/article-text'
import { VI_PILOT, folderPath, hasFolderTwin, liveFolderOf, type FolderLang, type ViPilot } from '@/lib/lang-pinned'
import { titleWithSite } from '@/lib/meta-description'
import { PHONE_GUIDES, phoneGuidesIn } from '@/lib/phone-guides'
import { markdownCopy } from '@/lib/markdown-copy'
import { folderIndexing } from '@/lib/lang-alternates'
import { phoneGuideAlternates } from '@/lib/phone-guide-alternates'
import { phoneGuideContent } from '@/lib/phone-guides/content'
import { parsePhoneInline } from '@/lib/phone-guides/inline'
import type { PhoneBlock, PhoneGuideDoc } from '@/lib/phone-guides/schema'
import { sharesTitleHead } from '@/lib/shared-title-heads'
import { withShare } from '@/lib/site-identity'
import type { InlineToken } from '@/lib/teach-guides/inline'

/**
 * A PHONE BUYING GUIDE FROM ITS WORDS (src/content/phone-guides/<slug>.json, src/lib/phone-guides/) — through the house article,
 * SeoArticle, exactly as the page's hand-written JSX rendered before (2026-12-15, step 1 of the phone-guides plan; the move was
 * checked by rendering all sixteen pages before and after). What is not words stays in each page's code and comes in as props:
 * where the listing rail goes, the price list and new-iPhone block (`ledeRow`), the cite box (`afterSections`), the Dataset
 * JSON-LD (`jsonLd`), and whether the Sources list is shown.
 *
 * Server-only, no state. The registry (src/lib/phone-guides.ts) gives the language, the pair, the dates and Keep reading.
 *
 * ⚠️ NOT teach-guide-body.tsx's `Block`/`Inline`, ON PURPOSE: those draw bold as `<strong class="font-semibold text-foreground">`
 * and gate links on the library's release dates; these pages drew a bare `<strong>` and link every page directly. Reusing them
 * would have changed every page's HTML.
 *
 * ⛔ LANGUAGE-FOLDER COPIES (2026-12-15, step 2 of the phone-guides plan): an ENGLISH guide also renders at `/<folder>/<slug>` in a
 * live language folder whose translation of it is complete (src/content/i18n/<lang>/phone-guides/<slug>.json; lang-pinned.ts
 * FOLDER_FAMILIES and FOLDER_MISSING decide, as for every folder article) — PhoneGuideFolderPage and phoneGuideFolderMetadata: the
 * English JSON with its strings swapped (swapStrings), the folder's own chrome words, `translationOf` the English page, and nothing
 * the page's code adds (the price list, the new-iPhone block, the cite box, the Dataset JSON-LD, the listing rail: the owner's
 * default for a machine translation). An incomplete translation is no page: the proxy answers 307 to English. Never a Vietnamese pair.
 *
 * PICTURES (2026-12-15, step 3 of the phone-guides plan): a guide's JSON may carry `images`, drawn and approved by a person in Reach
 * and added by scripts/carry-page-pictures.mjs, as the teach and library guides' are — the hero in the lede row (after the Key points,
 * before the page's own blocks), each figure after the section it names, through the same GuideFigure (its "AI illustration" label,
 * the alt text and caption). A folder copy shows the same pictures, their alt texts and captions swapped like every other string.
 * ⚠️ Never the share card or the JSON-LD image: those stay the guide's card (guideCardPaths, withShare). A guide with no `images`
 * renders exactly what it did before.
 */

/** The page code's part: everything about a guide that is not its words. */
export type PhoneGuideOptions = {
  /** The listing rail right after this section (SeoArticle `railAfter`). */
  railAfter?: string
  /** `false`: the JSON's `sources` are the Article's `citation` in JSON-LD only, with no "Sources" list on the page. Default: shown. */
  listSources?: boolean
  ledeRow?: React.ReactNode
  afterSections?: React.ReactNode
  jsonLd?: Record<string, unknown>[]
}

/** The guide's words, or a loud failure: a page asks for its own slug, so a missing file is a broken build, never a blank page. */
function doc(slug: string): PhoneGuideDoc {
  const g = phoneGuideContent(slug)
  if (!g) throw new Error(`phone-guide: no src/content/phone-guides/${slug}.json`)
  return g
}

function entry(slug: string) {
  const e = PHONE_GUIDES.find((g) => g.slug === slug)
  if (!e) throw new Error(`phone-guide: "${slug}" is not in src/lib/phone-guides.ts`)
  return e
}

/**
 * ⛔ BOLD IS `<strong>` ONCE PER PHRASE AND ONLY FOR A PHRASE, as the hand-written pages had it (Seobility crawls 9 and 10: "bold text
 * too long" and "duplicate bold"; commits 8b0da1285, 7812b3d3b): a run past BOLD_MAX characters, or one already strong earlier on
 * the page (case and edge spaces ignored), is drawn the same as a `<span class="font-bold">`. One `seen` set per page render.
 */
type Seen = Set<string>

function text(tokens: InlineToken[]): string {
  return tokens.map((t) => (t.t === 'text' ? t.v : t.t === 'link' ? t.label : t.t === 'bold' ? text(t.children) : t.text)).join('')
}

function renderInline(src: string, seen: Seen): React.ReactNode[] {
  return parsePhoneInline(src).map((t, i) => {
    if (t.t === 'text') return t.v
    if (t.t === 'bold') {
      const words = text(t.children)
      const key = words.trim().toLowerCase()
      const strong = words.length <= BOLD_MAX && !seen.has(key)
      if (strong) seen.add(key)
      return strong ? <strong key={i}>{words}</strong> : <span key={i} className="font-bold">{words}</span>
    }
    if (t.t === 'link') return t.external ? <OfficialLink key={i} href={t.href}>{t.label}</OfficialLink> : <HereLink key={i} href={t.href}>{t.label}</HereLink>
    // parsePhoneInline never yields money; a token here would be a grammar change made without this renderer.
    throw new Error(`phone-guide: unexpected inline token ${t.t}`)
  })
}

function Block({ b, seen }: { b: PhoneBlock; seen: Seen }) {
  switch (b.type) {
    case 'p':
      return <P>{renderInline(b.text, seen)}</P>
    case 'h3':
      // The teach guides' sub-heading (teach-guide-body.tsx Block): 20px from lg, between the 18px body and the 24px h2.
      return <h3 className="mt-7 max-w-[60ch] text-base font-bold text-foreground lg:text-xl">{b.text}</h3>
    case 'ul':
      return (
        <Ul>
          {b.items.map((it, i) => <li key={i}>{renderInline(it, seen)}</li>)}
        </Ul>
      )
  }
}

/** The optional "Key points" box under the lede — the teach guides' (teach-guide-body.tsx TeachKeyPoints) look, this grammar. */
function KeyPoints({ points, title, seen }: { points: string[]; title: string; seen: Seen }) {
  return (
    <section aria-labelledby="key-points" className="mt-6 max-w-3xl border-b border-border pb-6">
      <h2 id="key-points" className="flex items-center gap-2 text-sm font-bold text-accent-foreground">
        <ListChecks className="h-4 w-4" aria-hidden /> {title}
      </h2>
      <ul className="mt-3 max-w-[60ch] list-disc space-y-2 pl-5 text-base leading-relaxed text-body marker:text-ink-4 lg:text-lg">
        {points.map((k, i) => <li key={i}>{renderInline(k, seen)}</li>)}
      </ul>
    </section>
  )
}

/**
 * The two headings this file adds — the Key points box and the Sources list — in the article's language, as the pages wrote them;
 * on a folder copy, the folder's chrome words (src/content/i18n/<lang>/article-chrome/chrome.json), English where it has no row.
 * Plain ternaries, not an `{ en, vi }` table: the article's chrome follows the article, never the visitor (seo-article.tsx), and
 * gen-ui-strings.mjs harvests such a table into the interface dictionary.
 */
function headings(lang: 'en' | 'vi', words?: ArticleStrings): { keyPoints: string; sources: string } {
  if (words) return { keyPoints: words['Key points'] ?? 'Key points', sources: words['Sources'] ?? 'Sources' }
  return { keyPoints: lang === 'vi' ? 'Điểm chính' : 'Key points', sources: lang === 'vi' ? 'Nguồn tham khảo' : 'Sources' }
}

/** The article's language and, on a folder copy, its chrome words: what a picture's "AI illustration" label is written in. */
type PictureWords = { lang: ArticleLang; words?: ArticleStrings }

/**
 * A guide's lede row — its Key points box, then its hero picture — or null when it has neither, and its sections, each followed by
 * its figure if it has one, the Sources list last unless `listSources` is false.
 */
function body(g: PhoneGuideDoc, titles: { keyPoints: string; sources: string }, listSources: boolean, pic: PictureWords): { lede: React.ReactNode; sections: ArticleSection[] } {
  // In reading order — the key points, then the sections — so "already strong" means earlier on the page.
  const seen: Seen = new Set()
  const keyPoints = g.keyPoints?.length ? <KeyPoints points={g.keyPoints} title={titles.keyPoints} seen={seen} /> : null
  const hero = g.images?.hero ? <GuideFigure pic={g.images.hero} lang={pic.lang} priority words={pic.words} /> : null
  const sections: ArticleSection[] = g.sections.map((s) => {
    const figure = g.images?.figures?.find((f) => f.after === s.id)
    return {
      id: s.id,
      title: s.title,
      body: <>{s.blocks.map((b, i) => <Block key={i} b={b} seen={seen} />)}{figure ? <GuideFigure pic={figure} lang={pic.lang} words={pic.words} /> : null}</>,
    }
  })
  if (g.sources?.length && listSources)
    sections.push({
      id: 'sources',
      title: titles.sources,
      body: (
        <Ul>
          {g.sources.map((c) => <li key={c.url}><OfficialLink href={c.url}>{c.name}</OfficialLink></li>)}
        </Ul>
      ),
    })
  return { lede: keyPoints || hero ? <>{keyPoints}{hero}</> : null, sections }
}

/** The guides with no price list near their top: the VAT refund pair, whose first phone stood 11 screens down (2027-01-02). They open with the phones. */
const NO_PRICE_LIST = new Set(['vat-refund-phone-vietnam', 'hoan-thue-vat-mua-dien-thoai'])

/**
 * The partner whose service the guide is about, under the intro as on a library guide (owner 2026-12-18: "phone warranty repair should
 * mention haga repair services"): a repair guide shows HAGA Smartech's shop. A partner's shop only — a guide about buying a phone already
 * has its listing rail and price blocks, and a lane of the same phones above them would say it twice.
 */
function partnerShelf(slug: string): Pick<ArticleContent, 'promo'> {
  const promo = guidePromo(slug)
  return promo?.shop ? { promo: <GuidePromoShelf promo={promo} slug={slug} /> } : {}
}
/** The phones at the top of the English or Vietnamese page of the VAT pair; a language-folder copy takes no block of the page's own. */
function phonesShelf(slug: string): Pick<ArticleContent, 'promo'> {
  const promo = NO_PRICE_LIST.has(slug) ? guidePromo(slug) : null
  return promo?.topic ? { promo: <GuidePromoShelf promo={promo} slug={slug} /> } : {}
}

/** The SeoArticle content of one guide: its words from the JSON, the rest from the registry and the page's options. */
export function phoneGuideArticle(slug: string, opts: PhoneGuideOptions = {}): ArticleContent {
  const g = doc(slug)
  const e = entry(slug)
  const { lede, sections } = body(g, headings(e.lang), opts.listSources !== false, { lang: e.lang })
  // The guide's own row (Key points, hero) first, then the page's (the price list, the new-iPhone block); none at all with neither, since
  // an empty one would still move the phone's "On this page" row up under the lede (seo-article.tsx).
  const ledeRow = lede || opts.ledeRow ? <>{lede}{opts.ledeRow}</> : undefined
  return {
    eyebrow: g.eyebrow,
    h1: g.h1,
    intro: g.intro,
    canonical: `/${slug}`,
    ...(g.sources?.length ? { citations: g.sources } : {}),
    ...guideDates(slug),
    image: guideCardPaths(slug),
    lang: e.lang,
    alternate: { lang: e.lang === 'en' ? 'vi' : 'en', href: `/${e.pair}` },
    ...(opts.railAfter ? { railAfter: opts.railAfter } : {}),
    ...(ledeRow ? { ledeRow } : {}),
    ...(opts.afterSections ? { afterSections: opts.afterSections } : {}),
    ...(opts.jsonLd?.length ? { jsonLd: opts.jsonLd } : {}),
    ...partnerShelf(slug),
    ...phonesShelf(slug),
    sections,
    faqs: g.faqs,
    related: phoneGuidesIn(e.lang, slug).map((r) => ({ href: `/${r.slug}`, label: r.label, blurb: r.blurb })),
  }
}

export function PhoneGuidePage({ slug, ...opts }: { slug: string } & PhoneGuideOptions) {
  return <SeoArticle content={phoneGuideArticle(slug, opts)} />
}

/**
 * The page's metadata from the JSON's title and description: " | eno.vn" added while it fits (titleWithSite; `titleMax` for a
 * page with a tighter limit), the reciprocal hreflang set from the registry, and the share card (withShare).
 */
export function phoneGuideMetadata(slug: string, opts: { titleMax?: number; plainSuffix?: boolean; searchTitle?: string } = {}): Metadata {
  const g = doc(slug)
  // `searchTitle`: the English or Vietnamese page's own search title where the JSON's is cut in a result. Here and not in the JSON:
  // a changed string there is a new text, and every language folder would lose the page until it was translated again.
  const title = opts.searchTitle ?? g.title
  // `plainSuffix`: "<title> | <site>" as one string, left to withShare to fit, as a page that wrote its title as a template literal
  // (not titleWithSite) always sent; titleWithSite would instead cut a title too wide for a result at a word.
  return withShare({ title: opts.plainSuffix ? title + ' | ' + SITE_NAME : titleWithSite(title, SITE_NAME, opts.titleMax), description: g.description, alternates: { ...phoneGuideAlternates(slug), ...markdownCopy(`/${slug}`) } }, { type: 'article' })
}

/* ── language-folder copies of the English guides (step 2 of the phone-guides plan) ────────────────────────────────────── */

/** An English guide's page props: its `[lang]` segment is `en`, or a live folder (`ko`, `zh-hans`) at `/<folder>/<slug>`. */
export type PhoneGuideRouteProps = { params: Promise<{ lang: string }> }

/**
 * The folder a guide's page renders in — its `[lang]` segment's live folder, where the guide is ENGLISH and its translation there
 * is complete (hasFolderTwin) — or null: the page is the English one, exactly as before. The proxy sends an incomplete copy to
 * English (307) before a page is asked, so a null here for a folder segment is a request the proxy never makes; it renders English.
 */
export function phoneGuideFolder(seg: string, slug: string, lists: ViPilot = VI_PILOT): FolderLang | null {
  const folder = liveFolderOf(seg, lists)
  return folder && entry(slug).lang === 'en' && hasFolderTwin(`/${slug}`, folder, lists) ? folder : null
}

/** The guide's English words with this folder's translation swapped in; a string with no row stays English. */
async function folderDoc(slug: string, folder: FolderLang): Promise<PhoneGuideDoc> {
  return swapStrings(doc(slug), await articleStrings(folder, 'phone-guides', slug))
}

/**
 * Keep reading on a folder copy: only the English guides with a copy in this folder, at their folder addresses, under their names in
 * the language — the guide's own translation of its card, else the folder's card names (article-chrome/cards.json, which
 * scripts/gen-folder-content.mjs harvests from this registry), else English. None with no other copy: nothing leads out of the language.
 */
async function folderRelated(slug: string, folder: FolderLang): Promise<NonNullable<ArticleContent['related']>> {
  const cards = await articleStrings(folder, 'article-chrome', 'cards')
  return Promise.all(
    phoneGuidesIn('en', slug)
      .filter((r) => hasFolderTwin(`/${r.slug}`, folder))
      .map(async (r) => {
        const own = await articleStrings(folder, 'phone-guides', r.slug)
        return { href: folderPath(folder, `/${r.slug}`), label: own[r.label] ?? cards[r.label] ?? r.label, blurb: own[r.blurb] ?? cards[r.blurb] ?? r.blurb }
      }),
  )
}

/**
 * The SeoArticle content of an English guide's copy in a language folder. ⛔ Words only: no price list, no new-iPhone block, no cite
 * box, no Dataset JSON-LD, no listing rail (SeoArticle gives a translation no default rail) — the page's code passes none of them
 * here. `listSources` is the English page's own choice, kept. No `approved`: no approval is on record, and any would be of the English.
 */
export async function phoneGuideFolderArticle(slug: string, folder: FolderLang, opts: Pick<PhoneGuideOptions, 'listSources'> = {}): Promise<ArticleContent> {
  const e = entry(slug)
  if (e.lang !== 'en') throw new Error(`phone-guide: "${slug}" is not an English guide; only those have folder copies`)
  const plain = `/${slug}`
  const [g, words, related] = await Promise.all([folderDoc(slug, folder), articleStrings(folder, 'article-chrome', 'chrome'), folderRelated(slug, folder)])
  const { lede, sections } = body(g, headings('en', words), opts.listSources !== false, { lang: folder, words })
  return {
    eyebrow: g.eyebrow,
    h1: g.h1,
    intro: g.intro,
    canonical: folderPath(folder, plain),
    ...(g.sources?.length ? { citations: g.sources } : {}),
    ...guideDates(slug),
    image: guideCardPaths(slug),
    lang: folder,
    words,
    translationOf: plain,
    // The Vietnamese article on the same subject, as on the English page (the library guides' folder copies keep their pair too).
    alternate: { lang: 'vi', href: `/${e.pair}` },
    ...(lede ? { ledeRow: lede } : {}),
    ...partnerShelf(slug),
    sections,
    faqs: g.faqs,
    related,
  }
}

export async function PhoneGuideFolderPage({ slug, folder, ...opts }: { slug: string; folder: FolderLang } & Pick<PhoneGuideOptions, 'listSources'>) {
  return <SeoArticle content={await phoneGuideFolderArticle(slug, folder, opts)} />
}

/**
 * A folder copy's head: the translated title and description fitted to a result as the library guides' folder copies are (withinResult,
 * keeping the words after the colon where another article of the folder opens its title alike: shared-title-heads.ts), its own URL as
 * canonical, and the subject's one hreflang set (phoneGuideAlternates), which names this copy because it renders — in a folder Google
 * may index. In any other folder the copy is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing, the last step).
 */
export async function phoneGuideFolderMetadata(slug: string, folder: FolderLang, lists: ViPilot = VI_PILOT): Promise<Metadata> {
  const plain = `/${slug}`
  const g = await folderDoc(slug, folder)
  const { languages } = phoneGuideAlternates(slug, lists)
  return folderIndexing(folder, withShare(
    { title: `${g.title} | ${SITE_NAME}`, description: g.description, alternates: { canonical: folderPath(folder, plain), ...(languages ? { languages } : {}) } },
    { type: 'article' },
    { keepTail: sharesTitleHead(folder, plain) },
  ), lists)
}

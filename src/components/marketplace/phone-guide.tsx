import type { Metadata } from 'next'
import { ListChecks } from '@/components/ui/icons'
import { HereLink, OfficialLink, P, SeoArticle, Ul, type ArticleContent, type ArticleSection } from './seo-article'
import { BOLD_MAX } from './teach-guide-body'
import { SITE_NAME } from '@/lib/edition'
import { guideDates } from '@/lib/expat-guides'
import { guideCardPaths } from '@/lib/guide-cards'
import { titleWithSite } from '@/lib/meta-description'
import { PHONE_GUIDES, phoneGuideAlternates, phoneGuidesIn } from '@/lib/phone-guides'
import { phoneGuideContent } from '@/lib/phone-guides/content'
import { parsePhoneInline } from '@/lib/phone-guides/inline'
import type { PhoneBlock, PhoneGuideDoc } from '@/lib/phone-guides/schema'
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
function KeyPoints({ points, lang, seen }: { points: string[]; lang: 'en' | 'vi'; seen: Seen }) {
  return (
    <section aria-labelledby="key-points" className="mt-6 max-w-3xl border-b border-border pb-6">
      <h2 id="key-points" className="flex items-center gap-2 text-sm font-bold text-accent-foreground">
        <ListChecks className="h-4 w-4" aria-hidden /> {lang === 'vi' ? 'Điểm chính' : 'Key points'}
      </h2>
      <ul className="mt-3 max-w-[60ch] list-disc space-y-2 pl-5 text-base leading-relaxed text-body marker:text-ink-4 lg:text-lg">
        {points.map((k, i) => <li key={i}>{renderInline(k, seen)}</li>)}
      </ul>
    </section>
  )
}

/**
 * The Sources list's heading, in the article's language, as the pages wrote it. A plain ternary, not an `{ en, vi }` table: the
 * article's chrome follows the article, never the visitor (seo-article.tsx), and gen-ui-strings.mjs harvests such a table into
 * the interface dictionary.
 */
const sourcesTitle = (lang: 'en' | 'vi') => (lang === 'vi' ? 'Nguồn tham khảo' : 'Sources')

/** The SeoArticle content of one guide: its words from the JSON, the rest from the registry and the page's options. */
export function phoneGuideArticle(slug: string, opts: PhoneGuideOptions = {}): ArticleContent {
  const g = doc(slug)
  const e = entry(slug)
  // In reading order — the key points, then the sections — so "already strong" means earlier on the page.
  const seen: Seen = new Set()
  const keyPoints = g.keyPoints?.length ? <KeyPoints points={g.keyPoints} lang={e.lang} seen={seen} /> : null
  const sections: ArticleSection[] = g.sections.map((s) => ({
    id: s.id,
    title: s.title,
    body: <>{s.blocks.map((b, i) => <Block key={i} b={b} seen={seen} />)}</>,
  }))
  if (g.sources?.length && opts.listSources !== false)
    sections.push({
      id: 'sources',
      title: sourcesTitle(e.lang),
      body: (
        <Ul>
          {g.sources.map((c) => <li key={c.url}><OfficialLink href={c.url}>{c.name}</OfficialLink></li>)}
        </Ul>
      ),
    })
  const ledeRow = keyPoints || opts.ledeRow ? <>{keyPoints}{opts.ledeRow}</> : undefined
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
 * page with a tighter limit), the reciprocal hreflang pair from the registry, and the share card (withShare).
 */
export function phoneGuideMetadata(slug: string, opts: { titleMax?: number } = {}): Metadata {
  const g = doc(slug)
  return withShare({ title: titleWithSite(g.title, SITE_NAME, opts.titleMax), description: g.description, alternates: phoneGuideAlternates(slug) }, { type: 'article' })
}

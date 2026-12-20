import { SITE_NAME } from '@/lib/edition'
import { folderMetadata } from '@/lib/folder-metadata'
import type { Metadata } from 'next'
import { cookies, headers } from 'next/headers'
import { withShare } from '@/lib/site-identity'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { HelpCenter, type HelpI18n } from '@/components/marketplace/help-center'
import { loadHelpCenter } from '@/lib/help-center-data'
import { cachedTranslations } from '@/lib/translate'
import { LANG_COOKIE } from '@/lib/lang-variant'
import { liveFolderOf } from '@/lib/lang-pinned'
import { folderText } from '@/lib/i18n/folder-copy'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { embedLanguages, pickEmbedded, readerLanguage } from './[id]/embed-languages'
import { ViTwinLinkFromParams } from '@/components/marketplace/vi-twin-link'

// Both link-preview cards come from withShare() and stay ENGLISH on both variants: a share scraper
// sends no language, so the card must not depend on which variant it happened to hit.
const METADATA: Metadata = withShare({
  // Seobility crawl 3: "Help center | eno.vn" measured 180 px, under the ~200 px a title needs.
  title: `Help center: answers about buying and selling | ${SITE_NAME}`,
  description: 'Answers about buying, selling, trust, messaging, offers and safe trading on eno.vn — plus practical guides for travelling in Vietnam.',
  alternates: { canonical: '/help' },
})

// The <title> follows the `[lang]` variant the proxy served (B5-HELP-VI, as /safety and /help/[id] do).
// ⛔ So does the canonical (phase-1 /vi families, 2026-11-19 — src/lib/lang-alternates.ts): the Vietnamese variant says
// `/vi/help`, with reciprocal hreflang; eno.forum keeps the plain canonical alone. The share card (og:url included)
// stays the English one above on both variants.
/** In a live language folder (`/ko/…`) the head is in that language (src/lib/folder-metadata.ts); en|vi exactly as before. */
export async function generateMetadata(props: Parameters<typeof baseMetadata>[0]): Promise<Metadata> {
  const { lang } = await props.params
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, await folderMetadata(lang, await baseMetadata(props)))
}

async function baseMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  // The Vietnamese variant's description in Vietnamese too (OpenSEO audit 2026-11-26: it repeated the English one).
  const meta = lang === 'vi'
    ? { ...METADATA, title: `Trung tâm trợ giúp: giải đáp về mua bán | ${SITE_NAME}`, description: `Giải đáp về mua, bán, độ tin cậy, nhắn tin, trả giá và giao dịch an toàn trên ${SITE_NAME}, kèm hướng dẫn thực tế khi đi lại ở Việt Nam.` }
    : METADATA
  const twin = langAlternatesFor('/help', lang, meta.robots)
  return twin ? { ...meta, alternates: twin } : meta
}

// The payload carries the VIEWER's own votes and saved flags, read from the request
// cookie — so this page must never be served from a prerendered shell shared between
// accounts. (Same reason /dashboard/forum is force-dynamic.)
export const dynamic = 'force-dynamic'

export default async function HelpPage({ params }: { params: Promise<{ lang: string }> }) {
  const { lang } = await params
  const folder = liveFolderOf(lang)
  const [data, jar, head] = await Promise.all([loadHelpCenter(), cookies(), headers(), primeFolderCopy(lang)])
  /**
   * EVERY QUESTION AND ANSWER IN THE READER'S LANGUAGE IN THE SERVER HTML (B5-HELP-VI, auth-02) — the
   * same embed /help/[id] makes for its h1 and body (L-CONTENT-VI). The curated Vietnamese of each
   * seeded answer lives in the Translation cache; without this the index's titles and its answer bodies
   * (in the HTML, `hidden="until-found"`, so find-in-page and crawlers read them) were English until
   * `useTr` swapped them after hydration. One indexed read (cachedTranslations swallows its own errors,
   * and an empty map is the client path this replaced).
   * ⚠️ ONLY THE READER'S LANGUAGES (embed-languages.ts): the cache holds every language anyone has read
   * a help post in, and the rows read at most en, vi and the reader's own.
   */
  // A language folder's address decides its language; elsewhere it is the reader's.
  const keep = embedLanguages(folder ?? readerLanguage(jar.get(LANG_COOKIE)?.value, head.get('accept-language')))
  const raw = await cachedTranslations([
    ...data.answers.flatMap((p) => [p.title, p.body]),
    ...data.questions.map((p) => p.title),
  ])
  // A curated answer in a folder is the folder's own copy (src/content/i18n/<lang>/article-chrome/help.json), checked for meaning, or else the
  // English: never a cached machine row (the copy leaves out a text eno.vn may not publish in that language). A member's question keeps its row.
  if (folder) for (const p of data.answers) if (p.id.startsWith('help-')) for (const text of [p.title, p.body]) raw[text] = { ...raw[text], [folder]: folderText(text, folder) }
  const i18n: HelpI18n = Object.fromEntries(Object.entries(raw).map(([text, map]) => [text, pickEmbedded(map, keep)]))
  return (
    <div className="flex min-h-page flex-col blob-bg">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 sm:px-6 lg:px-8 pt-8 sm:pt-12 pb-16">
        <HelpCenter data={data} i18n={i18n} />
        <ViTwinLinkFromParams path="/help" params={params} name="Trung tâm trợ giúp" />
      </main>
      <Footer />
    </div>
  )
}

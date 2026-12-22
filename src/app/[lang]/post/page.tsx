import { SITE_NAME } from '@/lib/edition'
import { db } from '@/lib/db'
import { isPostableCategory } from '@/lib/taxonomy'
import type { Metadata } from 'next'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import type { SerializedCategory } from '@/lib/types'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { PostWizard } from '@/components/marketplace/post-wizard'
import { PostImportLink } from '@/components/marketplace/post-import-link'
import { serializeCategoryBasic } from '@/lib/serialize'

const METADATA: Metadata = { title: `Post a listing | ${SITE_NAME}`, robots: { index: false, follow: false } }
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, { title: `Đăng tin | ${SITE_NAME}` })
}

// Draft-first posting: ANYONE can fill the wizard (photos, AI-ready fields, price);
// sign-in is asked at Publish, after the sunk cost — the proven marketplace pattern.
// The server still owns safety: /api/listings, /api/upload and the AI routes are all
// rate-limited, and the one AI call a guest may make is the photo fill, a few a day (ai-guard.ts aiGuardOrGuest).
export default async function PostPage() {
  // Teachers are written by the teacher form, never the post wizard (NON_POSTING_CATEGORIES).
  // ⚠️ The name order is only a stable INPUT: the wizard shows them in the curated post order, unlinked
  // shelves behind "More…" (post-wizard-category.ts orderPostCategories, sell-06).
  const categories = (await db.category.findMany({ orderBy: { name: 'asc' } })).filter((c) => isPostableCategory(c.slug))
  const serialized: SerializedCategory[] = categories.map(serializeCategoryBasic)

  return (
    <div className="flex min-h-page flex-col blob-bg">
      {/* `postBar` + `post-bar:` (globals.css): on a phone in a browser the header stands down for the wizard's fixed 56px
          task bar (owner-approved 2026-11-16, hub Q22), so <main> clears the bar plus the 20px the header's gap gave, and
          the status-bar inset the header used to pad. Only this shell, the edit page and post/loading.tsx pass `postBar`. */}
      <Header postBar />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-6 pb-12 post-bar:pt-[calc(4.75rem+env(safe-area-inset-top))]">
        {/* The wizard is fully client-side — without JS the page is blank. noscript
            can't run the language hook, so static EN + VI. */}
        <noscript>
          {/* No JS ⇒ no client i18n — deliberately static bilingual copy. */}
          {/* eslint-disable react/jsx-no-literals */}
          <div className="mx-auto mb-6 max-w-xl rounded-xl bg-warning/10 px-4 py-3 text-center text-sm text-foreground">
            <p className="font-semibold">Posting a listing needs JavaScript enabled.</p>
            <p>Đăng tin cần bật JavaScript trong trình duyệt.</p>
          </div>
          {/* eslint-enable react/jsx-no-literals */}
        </noscript>
        <PostImportLink />
        <PostWizard categories={serialized} />
      </main>
      <Footer />
    </div>
  )
}

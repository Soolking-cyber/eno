import type { Metadata } from 'next'
import { LibraryGuide, libraryGuideMetadata } from '@/components/marketplace/library-guide'
import { liveGuides } from '@/lib/guides/registry'

/**
 * The general guide library's en pages (src/lib/guides). Later guides render on demand on the first request after their date, then are cached like the rest.
 * ⚠️ No loading.tsx in this segment, so notFound() is a real 404.
 */
export const revalidate = 3600

export function generateStaticParams() {
  return liveGuides().filter((e) => e.lang === 'en').map((e) => ({ slug: e.slug }))
}

type Props = { params: Promise<{ lang: string; slug: string }> }

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { slug, lang } = await params
  return libraryGuideMetadata(slug, 'en', lang)
}

export default async function Page({ params }: Props) {
  const { slug, lang } = await params
  // `lang`: the [lang] segment — `en` at /guides, a live folder at /<folder>/guides (lang-pinned.ts FOLDER_FAMILIES).
  return <LibraryGuide slug={slug} lang="en" seg={lang} />
}

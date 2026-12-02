import type { Metadata } from 'next'
import { LibraryHub, libraryHubMetadata } from '@/components/marketplace/library-guide'

/** The English guides (src/lib/guides). Pinned to its language by the proxy (src/lib/lang-pinned.ts). */
export const revalidate = 3600

type Props = { params: Promise<{ lang: string }> }

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  return libraryHubMetadata('en', (await params).lang)
}

export default async function Page({ params }: Props) {
  return <LibraryHub lang="en" seg={(await params).lang} />
}

import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { parseAllListingsPage } from '@/lib/all-listings'
import { AllListingsView, allListingsMetadata } from '../view'

/** /all-listings/<n>, n ≥ 2 (src/lib/all-listings.ts). Rendered on first request and regenerated hourly. */
export const revalidate = 3600

export function generateStaticParams() {
  return []
}

type Props = { params: Promise<{ lang: string; page: string }> }

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { lang, page } = await params
  const n = parseAllListingsPage(page)
  return n ? allListingsMetadata(n, lang) : {}
}

export default async function Page({ params }: Props) {
  const { lang, page } = await params
  const n = parseAllListingsPage(page)
  if (!n) notFound()
  return <AllListingsView page={n} lang={lang} />
}

import type { Metadata } from 'next'
import { AllListingsView, allListingsMetadata } from './view'

/** /all-listings — page 1 of the crawl directory (src/lib/all-listings.ts). Regenerated hourly, like /brands. */
export const revalidate = 3600

export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  return allListingsMetadata(1, (await params).lang)
}

export default async function Page({ params }: { params: Promise<{ lang: string }> }) {
  return <AllListingsView page={1} lang={(await params).lang} />
}

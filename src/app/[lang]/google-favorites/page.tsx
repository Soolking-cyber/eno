import type { Metadata } from 'next'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { GoogleFavorites } from '@/components/marketplace/google-favorites'
import { SITE_NAME } from '@/lib/edition'

/**
 * "Remove ads" where Google's popup cannot open from the ad itself: the apps (their web view is refused by Google's sign-in, so
 * this opens in the in-app browser) and a page whose copy of Google's library is not ready (src/lib/preferred-source.ts). ⛔ No
 * ads here, and nothing to index: robots must be able to read the noindex, so robots.txt does not disallow it.
 */
export const metadata: Metadata = { title: `Google favorites — ${SITE_NAME}`, robots: { index: false, follow: false } }

export default function Page() {
  return (
    <div className="flex min-h-page flex-col">
      <Header />
      <main id="main" tabIndex={-1} className="flex flex-1 flex-col items-center px-3 py-16 sm:px-6">
        <GoogleFavorites />
      </main>
      <Footer />
    </div>
  )
}

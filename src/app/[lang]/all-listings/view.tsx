import type { Metadata } from 'next'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Tr } from '@/context/language-context'
import { Breadcrumb, BreadcrumbItem, BreadcrumbLink, BreadcrumbList, BreadcrumbPage, BreadcrumbSeparator } from '@/components/ui/breadcrumb'
import { SITE_NAME } from '@/lib/edition'
import { ALL_LISTINGS_PER_PAGE, allListingsHref, allListingsPage } from '@/lib/all-listings'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { localizedHref } from '@/lib/lang-pinned'

/**
 * ONE PAGE OF /all-listings — plain links to every listing the sitemap submits (src/lib/all-listings.ts says why).
 *
 * ⛔ `noindex, follow`: crawlers walk it, search results never show it.
 * ⚠️ EVERY LINK `prefetch={false}`: 200 listing links in view would otherwise prefetch 200 routes on a reader's phone.
 * ⚠️ PAGE 1 LINKS EVERY PAGE, so any listing is two hops from the footer link, whatever page it sits on.
 */
export function allListingsMetadata(page: number, lang: string): Metadata {
  const vi = lang === 'vi'
  const n = page > 1 ? (vi ? ` — trang ${page}` : ` — page ${page}`) : ''
  return {
    title: vi ? `Tất cả tin đăng${n} | ${SITE_NAME}` : `All listings${n} | ${SITE_NAME}`,
    description: vi
      ? `Liên kết tới mọi tin đăng đang có trên ${SITE_NAME}, ${ALL_LISTINGS_PER_PAGE} tin mỗi trang.`
      : `Links to every live listing on ${SITE_NAME}, ${ALL_LISTINGS_PER_PAGE} to a page.`,
    robots: { index: false, follow: true },
    alternates: { canonical: allListingsHref(page) },
  }
}

export async function AllListingsView({ page, lang }: { page: number; lang: string }) {
  const { rows, total, pages } = await allListingsPage(page)
  // A page past the end is not a page (and page 1 always is, even empty).
  if (page > pages) notFound()
  const vi = lang === 'vi'
  const loc = moneyLocale(lang)
  const home = localizedHref('/', vi ? 'vi' : 'en')
  return (
    <div className="flex min-h-page flex-col">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 pt-6 pb-12 sm:px-6 lg:px-8">
        <Breadcrumb className="mb-4">
          <BreadcrumbList>
            <BreadcrumbItem>
              <BreadcrumbLink render={<Link href={home} />} className="hover:text-accent-foreground">{SITE_NAME}</BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
            <BreadcrumbItem>
              <BreadcrumbPage className="font-medium"><Tr text="All listings" /></BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>

        <h1 className="h-title text-foreground"><Tr text="All listings" /></h1>
        <p className="mt-2 text-t-meta text-muted-foreground">
          <Bilingual
            en="{count} live listings, page {page} of {pages}."
            vi="{count} tin đăng đang có, trang {page}/{pages}."
            values={{ count: formatInteger(total, loc), page: String(page), pages: String(pages) }}
          />
        </p>

        {pages > 1 && (
          // Named by a heading, not an aria-label: a server component has no tr(), and <Tr> reaches all eleven languages.
          <nav aria-labelledby="al-pages" className="mt-4 flex flex-wrap gap-x-3 gap-y-1 text-t-meta">
            <h2 id="al-pages" className="sr-only"><Tr text="Pages" /></h2>
            {Array.from({ length: pages }, (_, i) => i + 1).map((p) => (
              p === page
                ? <span key={p} aria-current="page" className="font-semibold text-foreground">{p}</span>
                : <Link key={p} href={allListingsHref(p)} prefetch={false} className="text-accent-foreground hover:underline">{p}</Link>
            ))}
          </nav>
        )}

        <ul className="mt-6 grid gap-x-8 gap-y-1.5 text-sm sm:grid-cols-2">
          {rows.map((l) => (
            <li key={l.id} className="min-w-0 truncate">
              <Link href={`/listings/${l.id}`} prefetch={false} className="text-foreground hover:underline">
                {vi ? l.titleVi || l.title : l.title}
              </Link>
              <span className="text-muted-foreground">
                {l.price > 0 ? ` · ${formatMoneyFull(l.price, l.currency, loc)}` : ''}{l.city ? ` · ${l.city}` : ''}
              </span>
            </li>
          ))}
        </ul>

        <nav aria-labelledby="al-prev-next" className="mt-8 flex justify-between text-sm">
          <h2 id="al-prev-next" className="sr-only"><Tr text="Previous and next page" /></h2>
          {page > 1 ? <Link href={allListingsHref(page - 1)} prefetch={false} rel="prev" className="text-accent-foreground hover:underline"><Tr text="Previous page" /></Link> : <span />}
          {page < pages ? <Link href={allListingsHref(page + 1)} prefetch={false} rel="next" className="text-accent-foreground hover:underline"><Tr text="Next page" /></Link> : <span />}
        </nav>
      </main>
      <Footer />
    </div>
  )
}

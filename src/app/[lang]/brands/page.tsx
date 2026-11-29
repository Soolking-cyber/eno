import { SITE_NAME } from '@/lib/edition'
import { brandHref, dominantCategories } from '@/lib/brand-category'
import { filterLinkRel } from '@/lib/filter-link-rel'
import type { Metadata } from 'next'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import Link from 'next/link'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { Mascot } from '@/components/marketplace/mascot'
import { Tr } from '@/context/language-context'
import { Bilingual } from '@/components/marketplace/bilingual'
import { BrandLogo } from '@/components/marketplace/brand-logo'
import { Button } from '@/components/ui/button'
import { Breadcrumb, BreadcrumbItem, BreadcrumbLink, BreadcrumbList, BreadcrumbPage, BreadcrumbSeparator } from '@/components/ui/breadcrumb'
import { EmptyState } from '@/components/ui/empty-state'
import { db } from '@/lib/db'
import { brandIconPath } from '@/lib/brand-icons'
import { brandLogoFit, brandLogoUrl } from '@/lib/brand-logo-url'
import { listedBrands, liveBrandCounts } from '@/lib/live-brands'
import { localizedHref } from '@/lib/lang-pinned'
import { linkedModelPages } from '@/lib/model-pages'
import { logError } from '@/lib/log'
import { ModelPriceLinks } from './model-price-links'

// The wall lists only brands with LIVE listings (live-brands.ts), so the description names no category it may not hold.
const METADATA: Metadata = {
  // Seobility crawl 3: "Brands | eno.vn" measured 140 px, under the ~200 px a title needs. No category named: the wall
  // holds only brands with live listings, so it may hold none of a given kind (gate review).
  // No word twice (Seobility crawl 7: "Shop by brand: every brand…" was a title word repeat).
  title: `Every brand with live listings, A to Z | ${SITE_NAME}`,
  description: `Every brand with live listings on ${SITE_NAME}, A to Z — straight to the listings from the brands buyers in Vietnam search for.`,
  alternates: { canonical: '/brands' },
}
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, {
    title: `Mọi thương hiệu đang có tin đăng | ${SITE_NAME}`,
    description: `Mọi thương hiệu đang có tin đăng trên ${SITE_NAME}, từ A đến Z — đến thẳng tin của những thương hiệu người mua tìm nhiều nhất.`,
  })
}

// Brand directory refreshes hourly — the catalogue grows slowly and rankings are
// listing-count based, so first-paint can be cached aggressively.
// 1h, down from 6h (2026-10-04): tiles now come from LIVE listings (src/lib/live-brands.ts), and a brand that
// sells out should leave /brands within the hour, not up to six — one cheap regeneration per hour per language.
export const revalidate = 3600

export default async function BrandsPage({ params }: { params: Promise<{ lang: string }> }) {
  // The page's language: a Vietnamese render links the `/vi` home twin, never the English-pinned `/` (A1-LANG).
  const { lang } = await params
  const home = (href: string) => localizedHref(href, lang === 'vi' ? 'vi' : 'en')
  // Brands with LIVE listings only, most-listed first, each with the count `/?brand=<slug>` returns
  // (src/lib/live-brands.ts). Resolve each brand's monotone logo server-side so simple-icons never
  // reaches the client.
  // ⛔ CURATION NO LONGER BUYS A TILE. This page used to add every curated brand (`curatedAt` set, the
  // seeded top-100) as a day-one brand wall, with an "Explore" label where a count would be. After the
  // new-goods catalogues were hidden that was 66 tiles — Casio, Adidas, Audi, BMW, Chanel… — each opening
  // an empty explorer (verify, 2026-10-04). Curation still supplies the logo and the aliases; a curated
  // brand reappears here by itself once one of its listings is live.
  // Defensive: only a genuinely missing table (pre-migration build, Prisma P2021) falls back to empty.
  // Transient DB errors RETHROW so ISR keeps serving the last good HTML instead of caching a false
  // "No brands" page for the revalidate window.
  const brands = await liveBrandCounts()
    .then(async (live) => listedBrands(
      await db.brand.findMany({
        where: { status: 'active', slug: { in: [...live.keys()] } },
        select: { slug: true, name: true, iconSlug: true, logoPath: true },
      }),
      live,
    ))
    .catch((error: unknown) => {
      if ((error as { code?: string })?.code === 'P2021') return []
      throw error
    })
  /* ⛔ `iconUrl` KEEPS 648 kB OF INLINE SVG OUT OF THIS PAGE. A curated logo is a full `<svg>` that
     BrandLogo would otherwise percent-encode into a `data:` URI per instance — measured 2026-09-20:
     176 of them, 28% of a 2.27 MB page. Served from /api/brand-logo instead, it is fetched once and
     cached for a year. Brands on simple-icons path data are unaffected and still inline (they are
     one short `d` attribute, not a document).
     ⚠️ `iconPath` IS WITHHELD WHENEVER `iconUrl` IS SET, and that is not tidiness. Props are
     serialised into the RSC flight payload whether the component reads them or not, so passing
     both would keep shipping the full ~241 kB of SVG source that this change exists to remove —
     it would just no longer be percent-encoded. A reviewer caught that. */
  // `fit`: the box each mark is drawn in, one optical size for a wordmark and a glyph alike (brand-logo-url.ts brandLogoFit).
  // Each brand's link carries its category, the URL the explorer would end on (brand-category.ts; Seobility, 2026-11-23: a bare
  // ?brand= is rewritten after load, a link to a redirect for a crawler that runs JavaScript). A failed read is the bare links.
  const categories = await dominantCategories(brands.map((b) => b.slug)).catch(() => new Map<string, string>())
  // The model price pages, linked under the wall (model-price-links.tsx). Logged and fail-soft: a failed read is the wall alone.
  const modelPages = await linkedModelPages().catch((e) => { logError(e, { op: 'brands.modelPages' }); return [] })
  const items = brands.map((b) => {
    const iconPath = brandIconPath(b)
    return { ...b, iconPath, iconUrl: brandLogoUrl(b), fit: brandLogoFit(iconPath), href: brandHref(b.slug, categories.get(b.slug)) }
  })

  return (
    <div className="flex min-h-page flex-col blob-bg">
      <Header />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-6 pb-12">
        {/* The family's statement header: breadcrumb → h-display → measured lede → hairline.
            Same pattern (and frame paddings) as /c/[category]. */}
        <Breadcrumb className="mb-4">
          <BreadcrumbList>
            <BreadcrumbItem>
              {/* Base UI render prop (never asChild) — keeps the Next.js client-side nav. */}
              <BreadcrumbLink render={<Link href={home('/')} />} className="hover:text-accent-foreground">{SITE_NAME}</BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
            <BreadcrumbItem>
              <BreadcrumbPage className="font-medium"><Tr text="Brands" /></BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>

        <h1 className="h-display text-foreground">
          {/* Past 20 characters (Seobility crawl 4, 2026-11-25: "Browse by brand" was an H1 too short). */}
          <Bilingual en="Browse listings by brand" vi="Duyệt tin đăng theo thương hiệu" />
        </h1>
        <p className="mt-3 max-w-prose text-base leading-relaxed text-body">
          {/* "live": the title's word (Seobility crawl 10, title words not in the page's text). The second sentence makes it a
              paragraph Seobility counts (crawl 14, 2026-11-27: "no text blocks", owner "yes") and says what the page holds. */}
          <Bilingual
            en="Jump straight to live listings from the brands people search for most. Each brand opens its live listings across all categories, and the models with their own price page are listed under the brands."
            vi="Đi thẳng tới tin đăng đang có của những thương hiệu được tìm kiếm nhiều nhất. Mỗi thương hiệu mở ra các tin đăng đang có của thương hiệu đó ở mọi danh mục, và các mẫu có trang giá riêng được liệt kê bên dưới."
          />
        </p>

        {/* Masthead boundary — on the content box, like the tiles under it (C1-HAIRLINE). */}
        <div aria-hidden className="mt-8 border-t border-border" />

        {items.length === 0 ? (
          <EmptyState
            tone="bare"
            size="lg"
            media={<Mascot name="search" className="h-40 w-40" />}
            title={<Tr text="No brands yet — they appear as sellers post." />}
            action={
              <Button asChild variant="cta" size="none">
                <Link
                  href={home('/')}
                  className="px-5 py-2.5"
                >
                  <Tr text="Browse all listings" />
                </Link>
              </Button>
            }
          />
        ) : (
          /* Hairline tiles, not tint fills — flat canon (lines separate, boxes don't). Every tile
             shares one structure (44px logo box → one-line name → one-line meta) so heights stay
             equal across the wall; logos never move on hover, only the surface responds.
             2026-11-06 audit: 16px above and below and 8px between (were 24 and 12). On a phone seven brands were four 152px
             rows, the last under the tab bar; now ~130px, far past the 44px tap floor. The grid gaps are unchanged. */
          <div className="mt-6 grid grid-cols-2 gap-2 sm:grid-cols-3 sm:gap-4 md:grid-cols-4 lg:grid-cols-5">
            {items.map((b) => (
              // nofollow + prefetch={false}: each tile opens the home filtered by brand (`/?category=…&brand=…`), canonical `/`;
              // followed, the wall seeded Seobility's walk through 1,228 copies of the home page (filter-link-rel.ts).
              <Link
                key={b.slug}
                href={home(b.href)}
                rel={filterLinkRel(b.href)}
                prefetch={false}
                className="flex flex-col items-center gap-2 rounded-2xl border border-border px-4 py-4 text-center transition-colors hover:border-line-strong hover:bg-muted active:bg-muted"
              >
                {/* One 44px slot for every mark, whatever its shape, so the names below stay on one line across the wall.
                    2026-11-06 audit: a brand with no mark on file shows its name as a wordmark, in the marks' ink and at about their
                    optical size, instead of BrandLogo's two-letter chip (NEKTAR read as an "NE" avatar among wordmarks). The name
                    under it is the tile's label, so the wordmark is hidden from assistive tech rather than read twice. BrandLogo itself
                    is unchanged: the chip stays on the PDP, the rails and admin. */}
                <span className="flex h-11 max-w-full items-center justify-center">
                  {b.iconUrl || b.iconPath ? (
                    <BrandLogo name={b.name} iconPath={b.iconUrl ? null : b.iconPath} iconUrl={b.iconUrl} size={44} fit={b.fit} />
                  ) : (
                    <span aria-hidden className="max-w-full truncate text-xl font-bold text-body">{b.name}</span>
                  )}
                </span>
                {/* 2026-11-06 audit: the name a step lighter, since most marks above already spell it, and the count at 14px with
                    its number in the heading ink. The name stays visible: it is the label of a glyph mark (Honda's H). */}
                <span className="line-clamp-1 text-sm font-medium text-foreground">{b.name}</span>
                <span className="text-sm text-body">
                  <span className="font-semibold text-foreground tabular-nums">{b.count}</span> {b.count === 1 ? <Tr text="listing" /> : <Tr text="listings" />}
                </span>
              </Link>
            ))}
          </div>
        )}

        <ModelPriceLinks pages={modelPages} lang={lang === 'vi' ? 'vi' : 'en'} />
      </main>
      <Footer />
    </div>
  )
}

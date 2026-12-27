import type { Metadata } from 'next'
import { folderHead, folderMetadata } from '@/lib/folder-metadata'
import { liveFolderOf } from '@/lib/lang-pinned'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { pageShare, withinResult } from '@/lib/site-identity'
import { folderIndexing, langAlternatesFor, ownPath } from '@/lib/lang-alternates'
import { SITE_NAME } from '@/lib/edition'
import { formatInteger, moneyLocale } from '@/lib/vnd'
import { BreadcrumbNav } from '@/components/schools/breadcrumb-nav'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Tr } from '@/context/language-context'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { ExternalLink, PencilLine } from '@/components/ui/icons'
import { SchoolLiveProvider } from '@/components/schools/school-live'
import { SchoolScore } from '@/components/schools/school-stats'
import { SchoolReviews } from '@/components/schools/school-reviews'
import { SchoolJobs } from '@/components/schools/school-jobs'
import { SchoolClaim } from '@/components/schools/school-claim'
import { KindLabel, PayRange, SchoolLogo } from '@/components/schools/school-bits'
import { AwardBadge } from '@/components/schools/award-badge'
import { getSchoolPage, type SchoolPage } from '@/lib/schools/queries'
import { KIND_LABEL, PAY_MAX_AGE_YEARS, PAY_MIN_REPORTS, TAG_LABEL, areaLabel } from '@/lib/schools/constants'
import { schoolOrgLd, schoolPageIndexable, schoolPageJobsOnly, schoolPageTitle, shownWebsite, type SchoolPageContent } from '@/lib/schools/page-seo'
import { ViTwinLink } from '@/components/marketplace/vi-twin-link'
import { AdSenseSlot } from '@/components/marketplace/adsense-slot'

/**
 * /schools/<slug> — one school: the teachers' score, pay ranges, what is good and bad, the reviews and
 * the school's open jobs. ISR like the list (moderation purges it); live counts come from the client.
 * ⚠️ NOINDEX UNTIL IT HAS SOMETHING OF ITS OWN (plan review 2026-10-04): a directory entry with no
 * review and no job is a thin page, hundreds of them would read as a doorway farm.
 * ⛔ THAT RULE IS page-seo.ts schoolPageIndexable, AND pages.xml SUBMITS BY THE SAME FUNCTION (queries.ts
 * schoolsForSitemap, 2026-10-20) — never restate it here: two rules is how job-only pages came to be indexable
 * and never submitted.
 * ⚠️ No loading.tsx in this segment, so notFound() is a real 404 (see c/[category]/(index)/page.tsx).
 */
export const revalidate = 300
export async function generateStaticParams() {
  return []
}

type Props = { params: Promise<{ lang: string; slug: string }> }
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'

async function load(slug: string) {
  return SLUG.test(slug) && slug.length <= 80 ? getSchoolPage(slug) : null
}

/** What the page has of its own — the one input to its index rule and its title (page-seo.ts). */
const contentOf = (page: SchoolPage): SchoolPageContent => ({ reviews: page.reviews.length, jobs: page.jobs.length })

/** In a live language folder (`/ko/…`) the head is in that language (src/lib/folder-metadata.ts); en|vi exactly as before. */
export async function generateMetadata(props: Parameters<typeof baseMetadata>[0]): Promise<Metadata> {
  const { lang, slug } = await props.params
  const md = await folderMetadata(lang, await baseMetadata(props))
  const page = liveFolderOf(lang) ? await load(slug) : null
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, page ? await folderHead(lang, md, schoolPageJobsOnly(contentOf(page)) ? 'schoolJobs' : 'school', { name: page.school.name }) : md)
}

async function baseMetadata({ params }: Props): Promise<Metadata> {
  const { lang, slug } = await params
  const page = await load(slug)
  if (!page) return { title: `Not found | ${SITE_NAME}`, robots: { index: false } }
  const { school } = page
  const content = contentOf(page)
  const kind = `${KIND_LABEL[school.kind].en.toLowerCase()}, Ho Chi Minh City`
  // The share cards stay English on both variants (a share scraper sends no language — /about says why); the <title>
  // follows the variant.
  const title = `${schoolPageTitle(school.name, content, 'en')} | ${SITE_NAME}`
  const description = schoolPageJobsOnly(content)
    ? `Open teaching jobs at ${school.name} (${kind}). No reviews or pay reports from teachers yet.`
    : `What teachers say about ${school.name} (${kind}): votes, what is good and bad, pay reported by teachers and open jobs.`
  // The Vietnamese variant's own description (OpenSEO audit 2026-12-07: it repeated the English one under a Vietnamese title,
  // as /vi/help did until 2026-11-26). Only the page's description follows the variant; the share card's stays English.
  const kindVi = `${KIND_LABEL[school.kind].vi.charAt(0).toLowerCase()}${KIND_LABEL[school.kind].vi.slice(1)}, TP.HCM`
  const descriptionVi = schoolPageJobsOnly(content)
    ? `Việc làm giáo viên đang tuyển tại ${school.name} (${kindVi}). Chưa có đánh giá hay báo cáo lương nào từ giáo viên.`
    : `Giáo viên nói gì về ${school.name} (${kindVi}): bình chọn, điểm tốt và chưa tốt, mức lương giáo viên báo cáo và việc làm đang tuyển.`
  const path = `/schools/${school.slug}`
  const meta: Metadata = {
    // Within a result (Seobility crawl 7: a Vietnamese school title past 580 px).
    title: withinResult(lang === 'vi' ? `${schoolPageTitle(school.name, content, 'vi')} | ${SITE_NAME}` : title, '').title,
    description: lang === 'vi' ? descriptionVi : description,
    ...(schoolPageIndexable(content) ? {} : { robots: { index: false, follow: true } }),
    ...pageShare({ title, description, url: path }),
  }
  // ⛔ The canonical follows the variant (phase-1 /vi families, 2026-11-19 — src/lib/lang-alternates.ts): the Vietnamese
  // one says `/vi/schools/<slug>`, with reciprocal hreflang. Null on a noindex school (nothing of its own yet —
  // `meta.robots`, the one this head emits): its own address alone. The English card keeps og:url.
  const twin = langAlternatesFor(path, lang, meta.robots)
  return { ...meta, alternates: twin ?? { canonical: ownPath(path, lang) } }
}

export default async function SchoolPageRoute({ params }: Props) {
  const { lang, slug } = await params
  const page = await load(slug)
  if (!page) notFound()
  const { school } = page
  const loc = moneyLocale(lang)
  const summary = lang === 'vi' && school.summaryVi ? school.summaryVi : school.summary
  const website = shownWebsite(school.website)
  const pageUrl = `${ORIGIN}/schools/${school.slug}`
  const jsonLd = [
    {
      '@context': 'https://schema.org',
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: 'Schools', item: `${ORIGIN}/schools` },
        { '@type': 'ListItem', position: 2, name: school.name, item: pageUrl },
      ],
    },
    // The school itself, from what this page shows and nothing else (page-seo.ts says what is left out, and why).
    schoolOrgLd({ pageUrl, name: school.name, kind: school.kind, website }),
  ]

  return (
    <div className="flex min-h-screen flex-col">
      {jsonLd.map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}
      <Header />
      {/* The header's own container, so the page spans from the logo to the last header button on desktop
          (owner, 2026-10-05). */}
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 pb-16 pt-6 sm:px-6 lg:px-8">
        <BreadcrumbNav className="text-sm text-muted-foreground">
          <Link href="/schools" className="hover:underline"><Bilingual en="Schools ranked by teachers" vi="Trường do giáo viên xếp hạng" /></Link>
          <span aria-hidden> / </span>
          <span className="text-foreground">{school.name}</span>
        </BreadcrumbNav>

        <SchoolLiveProvider schoolIds={[school.id]} reviewIds={page.reviews.map((r) => r.id)} initial={{ [school.id]: { up: page.up, down: page.down } }}>
          {/* The score sits beside the name from lg only: as one row of arrows and words it is ~330px wide, and between sm and lg
              it would squeeze the school's name beside a 160px logo (2026-11-06 audit). Right after the name and centred on the logo,
              not pushed to the far edge, where at 1440px it floated ~390px from the school it scores (2026-11-07 audit). */}
          <header className="mt-4 flex flex-col gap-4 lg:flex-row lg:items-center lg:gap-12">
            <div className="flex min-w-0 flex-col gap-4 sm:flex-row sm:items-center">
              <SchoolLogo slug={school.slug} logo={school.logo} name={school.name} kind={school.kind} size="lg" />
              <div className="min-w-0">
                {/* The name alone was an H1 too short (Seobility crawl 10: "YOLA", "Scotch AGS"): a crawler and a screen reader also
                    hear what the page is, in the reviews heading's own words. */}
                <h1 className="h-title text-foreground">{school.name}<span className="sr-only"> — <Bilingual en="reviews from teachers" vi="đánh giá từ giáo viên" /></span></h1>
                {page.awards.length > 0 && (
                  <p className="mt-2 flex flex-wrap gap-2">{page.awards.map((a) => <AwardBadge key={a.year} year={a.year} rank={a.rank} />)}</p>
                )}
                <p className="mt-1 text-sm text-body">
                  <KindLabel kind={school.kind} />
                  {school.districts.length > 0 && <> · {school.districts.slice(0, 3).map((d) => areaLabel(d, lang)).join(', ')}</>}
                  {school.districts.length > 3 && (
                    <> <Bilingual en="+{n} more areas" vi="+{n} khu vực khác" values={{ n: String(school.districts.length - 3) }} /></>
                  )}
                </p>
              </div>
            </div>
            <div className="shrink-0">
              <SchoolScore schoolId={school.id} schoolName={school.name} />
            </div>
          </header>

          {/* An authored Vietnamese summary when there is one; otherwise the English through the site's own
              translation layer (<Tr>), as listing text is, so a Vietnamese reader is not handed English. */}
          {summary && <p className="mt-5 max-w-prose text-base leading-relaxed text-body">{lang === 'vi' && school.summaryVi ? summary : <Tr text={summary} />}</p>}

          <div className="mt-5 flex flex-wrap gap-2">
            <Button variant="cta" asChild>
              <Link href={`/schools/${school.slug}/review`}><PencilLine aria-hidden /> <Bilingual en="Write a review" vi="Viết đánh giá" /></Link>
            </Button>
            {page.jobs.length > 0 && (
              <Button variant="outline" asChild>
                <a href="#jobs">
                  {page.jobs.length === 1
                    ? <Bilingual en="1 open job" vi="1 việc đang tuyển" />
                    : <Bilingual en="{n} open jobs" vi="{n} việc đang tuyển" values={{ n: formatInteger(page.jobs.length, loc) }} />}
                </a>
              </Button>
            )}
            <SchoolClaim schoolId={school.id} schoolName={school.name} />
          </div>

          {/* What teachers wrote first in the DOM, so on a phone the reviews and open jobs follow the actions, and the pay note and
              the directory facts come after them (2026-11-06 audit: four lines of "not enough pay reports yet" and a card that
              repeats the header stood between the actions and the reviews). On desktop the facts stay the right-hand column,
              beside the reviews: both blocks start on the grid's first row. The facts span the second row too, where the footnote
              sits straight under the jobs; `auto 1fr` hands their extra height to that flexible row, so the first is only as tall
              as the reviews and jobs (2026-11-06 audit: under both columns, the footnote sat ~200px below a short reviews section). */}
          <div className="mt-10 lg:grid lg:grid-cols-[minmax(0,1fr)_22rem] lg:grid-rows-[auto_1fr] lg:items-start lg:gap-10">
            <div className="flex min-w-0 flex-col gap-10 lg:col-start-1 lg:row-start-1">
              <TagSection good={page.goodTags} bad={page.badTags} reviews={page.reviews.length} />

              <section aria-labelledby="reviews-h">
                <h2 id="reviews-h" className="text-lg font-bold text-foreground sm:text-xl">
                  {/* No "(0)" in a heading: the line under it says there are none (2026-11-06 audit). */}
                  {page.reviews.length > 0
                    ? <Bilingual en="Reviews from teachers ({n})" vi="Đánh giá từ giáo viên ({n})" values={{ n: formatInteger(page.reviews.length, loc) }} />
                    : <Bilingual en="Reviews from teachers" vi="Đánh giá từ giáo viên" />}
                </h2>
                <div className={page.reviews.length > 0 ? 'mt-4' : 'mt-2'}>
                  <SchoolReviews reviews={page.reviews} slug={school.slug} schoolName={school.name} />
                </div>
              </section>

              <section id="jobs" aria-labelledby="jobs-h" className="scroll-mt-24">
                <h2 id="jobs-h" className="text-lg font-bold text-foreground sm:text-xl">
                  {page.jobs.length > 0
                    ? <Bilingual en="Open jobs ({n})" vi="Việc đang tuyển ({n})" values={{ n: formatInteger(page.jobs.length, loc) }} />
                    : <Bilingual en="Open jobs" vi="Việc đang tuyển" />}
                </h2>
                {page.jobs.length ? (
                  <div className="mt-4"><SchoolJobs jobs={page.jobs} /></div>
                ) : (
                  <p className="mt-2 text-sm text-body">
                    {/* Body ink, like the reviews' line above and the pay note beside it (2026-11-07 audit: status lines read pale). */}
                    <Bilingual en="No open jobs listed right now." vi="Hiện chưa có tin tuyển dụng." />{' '}
                    <Link href="/c/jobs" className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Browse all jobs" vi="Xem mọi việc làm" /></Link>
                  </p>
                )}
              </section>
              {/* ONE inline Google ad, after the school's own reviews and jobs (owner, 2026-11-29; src/lib/adsense.ts). */}
              <AdSenseSlot kind="inline" />
            </div>
            {/* The school's facts before a pay note that only says there is none yet; a published range keeps the top (2026-11-07
                audit: on a phone the empty note stood between the open jobs and the type, areas and website). */}
            <aside className="mt-10 flex flex-col gap-6 lg:col-start-2 lg:row-start-1 lg:row-end-3 lg:mt-0">
              {page.pay.length > 0 && <PaySection pay={page.pay} slug={school.slug} />}
              <AboutCard school={school} website={website} lang={lang} />
              {page.pay.length === 0 && <PaySection pay={page.pay} slug={school.slug} />}
            </aside>
            {/* The page's footnote: last on a phone, after the pay note and the facts (inside the left column it fell between the open
                jobs and the pay note); on desktop the grid's second row, straight under the jobs. */}
            <p className="mt-10 max-w-prose text-sm text-muted-foreground lg:col-start-1 lg:row-start-2 lg:mt-0">
              <Bilingual en="Reviews are the opinions of individual teachers, checked by a moderator before they appear." vi="Đánh giá là ý kiến của từng giáo viên, được kiểm duyệt trước khi hiển thị." />{' '}
              {school.logo && (
                <><Bilingual en="The logo belongs to the school and is shown only to identify it; {site} is not affiliated with it." vi="Logo thuộc về trường và chỉ dùng để nhận diện trường; {site} không liên kết với trường." values={{ site: SITE_NAME }} />{' '}</>
              )}
              <Link href="/schools#how-it-works" className="font-semibold text-accent-foreground hover:underline"><Bilingual en="How the ranking works" vi="Cách xếp hạng hoạt động" /></Link>
            </p>
          </div>
        </SchoolLiveProvider>
        <ViTwinLink path={`/schools/${slug}`} lang={lang} name={school.name} />
      </main>
      <Footer />
    </div>
  )
}

/**
 * The directory facts in full: every area (the header names three), the curricula and the school's own site — the
 * one page-seo.ts shownWebsite accepts, which is also the only one the structured data may name.
 */
function AboutCard({ school, website, lang }: { school: SchoolPage['school']; website: { href: string; host: string } | null; lang: string }) {
  return (
    <section aria-labelledby="about-h" className="rounded-2xl bg-card p-4 ring-1 ring-border">
      <h2 id="about-h" className="text-sm font-semibold text-muted-foreground"><Bilingual en="About" vi="Thông tin" /></h2>
      <dl className="mt-3 flex flex-col gap-3 text-sm">
        <div>
          <dt className="text-xs text-muted-foreground"><Bilingual en="Type" vi="Loại" /></dt>
          <dd className="mt-0.5 text-foreground"><KindLabel kind={school.kind} /></dd>
        </div>
        {school.districts.length > 0 && (
          <div>
            <dt className="text-xs text-muted-foreground"><Bilingual en="Areas" vi="Khu vực" /></dt>
            <dd className="mt-0.5 text-foreground">{school.districts.map((d) => areaLabel(d, lang)).join(', ')}</dd>
          </div>
        )}
        {school.curricula.length > 0 && (
          <div>
            <dt className="text-xs text-muted-foreground"><Bilingual en="Curricula" vi="Chương trình" /></dt>
            <dd className="mt-1 flex flex-wrap gap-1.5">{school.curricula.map((c) => <Badge key={c} variant="outline">{c}</Badge>)}</dd>
          </div>
        )}
        {website && (
          <div>
            <dt className="text-xs text-muted-foreground"><Bilingual en="Website" vi="Trang web" /></dt>
            <dd className="mt-0.5">
              <a href={website.href} target="_blank" rel="nofollow noopener noreferrer" className="inline-flex items-center gap-1 font-semibold text-accent-foreground hover:underline">
                {website.host} <ExternalLink aria-hidden className="size-3.5" />
              </a>
            </dd>
          </div>
        )}
      </dl>
    </section>
  )
}

function PaySection({ pay, slug }: { pay: SchoolPage['pay']; slug: string }) {
  // ⚠️ `pay` holds ONLY the periods that cleared the floor (queries.ts publicPay): below it the page says
  // nothing period-specific, so it never reveals that a lone reviewer reported pay, or which kind.
  return (
    <section aria-labelledby="pay-h">
      <h2 id="pay-h" className="text-lg font-bold text-foreground sm:text-xl"><Bilingual en="Pay reported by teachers" vi="Mức lương giáo viên báo cáo" /></h2>
      {pay.length === 0 ? (
        <p className="mt-2 max-w-prose text-sm leading-relaxed text-body">
          {/* The way to report pay is in the note that asks for it, as "Write the first review" is in the reviews' (2026-11-06 audit:
              the note said a review carries pay, and only the Reviews section linked the form). */}
          <Bilingual
            en="Not enough pay reports yet. A range appears here once {n} teachers have reported; pay is never shown with a review."
            vi="Chưa đủ báo cáo lương. Khoảng lương chỉ xuất hiện ở đây khi có {n} giáo viên báo cáo; mức lương không bao giờ hiển thị cùng đánh giá."
            values={{ n: String(PAY_MIN_REPORTS) }}
          />{' '}
          <Link href={`/schools/${slug}/review`} className="font-semibold text-accent-foreground hover:underline">
            <Bilingual en="Add your pay to a review" vi="Thêm mức lương của bạn vào đánh giá" />
          </Link>
        </p>
      ) : (
        <div className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-1">
          {pay.map((p) => (
            <div key={p.period} className="rounded-2xl bg-card p-4 ring-1 ring-border">
              <p className="text-sm font-semibold text-muted-foreground">
                {p.period === 'hour' ? <Bilingual en="Hourly" vi="Theo giờ" /> : <Bilingual en="Monthly" vi="Theo tháng" />}
              </p>
              <p className="mt-1 text-xl font-bold tabular-nums text-foreground"><PayRange s={p} /></p>
              <p className="mt-1 text-xs text-muted-foreground">
                <Bilingual en="Middle 60% of reports from {min} or more teachers in the last {years} years, widened to round figures" vi="60% ở giữa các báo cáo của từ {min} giáo viên trở lên trong {years} năm gần nhất, làm tròn ra ngoài" values={{ min: String(PAY_MIN_REPORTS), years: String(PAY_MAX_AGE_YEARS) }} />
              </p>
            </div>
          ))}
        </div>
      )}
    </section>
  )
}

/** One tag with how many published reviews picked it; the bar is that share of all reviews. */
function TagRow({ tag, n, of, tone }: { tag: keyof typeof TAG_LABEL; n: number; of: number; tone: 'good' | 'bad' }) {
  return (
    <li className="flex items-center gap-3">
      <span className="w-44 shrink-0 text-sm text-foreground sm:w-56"><Bilingual en={TAG_LABEL[tag].en} vi={TAG_LABEL[tag].vi} /></span>
      <span className="h-2 flex-1 overflow-hidden rounded-full bg-muted" aria-hidden>
        <span className={tone === 'good' ? 'block h-full rounded-full bg-success' : 'block h-full rounded-full bg-warning'} style={{ width: `${Math.max(6, Math.round((n / Math.max(1, of)) * 100))}%` }} />
      </span>
      <span className="w-10 shrink-0 text-right text-sm tabular-nums text-muted-foreground">{n}</span>
    </li>
  )
}

function TagSection({ good, bad, reviews }: { good: SchoolPage['goodTags']; bad: SchoolPage['badTags']; reviews: number }) {
  if (!good.length && !bad.length) return null
  return (
    <section aria-labelledby="tags-h">
      <h2 id="tags-h" className="text-lg font-bold text-foreground sm:text-xl"><Bilingual en="What teachers say" vi="Giáo viên nói gì" /></h2>
      <div className="mt-3 grid grid-cols-1 gap-6 sm:grid-cols-2">
        {good.length > 0 && (
          <div>
            <h3 className="text-sm font-semibold text-success"><Bilingual en="Good" vi="Điểm tốt" /></h3>
            <ul className="mt-2 flex flex-col gap-2">{good.map(([t, n]) => <TagRow key={t} tag={t} n={n} of={reviews} tone="good" />)}</ul>
          </div>
        )}
        {bad.length > 0 && (
          <div>
            <h3 className="text-sm font-semibold text-warning"><Bilingual en="Not so good" vi="Điểm chưa tốt" /></h3>
            <ul className="mt-2 flex flex-col gap-2">{bad.map(([t, n]) => <TagRow key={t} tag={t} n={n} of={reviews} tone="bad" />)}</ul>
          </div>
        )}
      </div>
    </section>
  )
}

import type { Metadata } from 'next'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { pageShare } from '@/lib/site-identity'
import { ARTICLE_REVIEWERS, HOW_WE_MAKE_GUIDES } from '@/lib/article-authors'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { Bilingual } from '@/components/marketplace/bilingual'
import { ViTwinLink } from '@/components/marketplace/vi-twin-link'

/**
 * HOW WE MAKE GUIDES (owner 2026-12-21, Google guidelines audit): the page every guide's "Drafted with AI" line links (seo-article.tsx)
 * and /about's "Guides" row. Google: "Is the use of automation, including AI-generation, self-evident to visitors through
 * disclosures", and "avoid using deceptive authorship information".
 *
 * ⛔ ONLY WHAT THE CODE ENFORCES (gate 2026-12-21): every guide says "Drafted with AI" (seo-article.tsx `aiLine`); a name appears only
 * with a current approval of that version on record, with its date (seo-article.tsx `approval`; library-guide.tsx and the teach page
 * pass `reviewed` only while it is not older than the page's "Updated" date); a folder copy is a machine translation that says so and
 * links its original (`translationOf`), and names no one. The reviewers are src/lib/article-authors.ts's, by name. No "before it went
 * live" (approval can come after publication). This page claims no fact check either: the guides' own "Facts in this guide were
 * last checked on …" line (article chrome, from each guide's recorded check date) speaks for itself. A Vietnamese guide names the eno.vn
 * team until Reach records Lập's own approvals (article-authors.ts VI_REVIEWER_RECORDED). Change the process, change this page in the same commit.
 * ⚠️ AUTHORED IN BOTH LANGUAGES (<Bilingual>, harvested into the UI catalogue): the plain path negotiates and `/vi` + it is the
 * Vietnamese twin (lang-pinned.ts VI_TWIN_FAMILIES), canonical and hreflang by `langAlternatesFor`, in the sitemap by
 * `langUrlEntries` (pages.xml). The other languages get the English, machine-translated, as every UI string.
 * ⚠️ MARKETPLACE ONLY, like the guides library (library-guide.tsx): eno.forum answers 404 and the sitemap leaves it out there.
 */
const PATH = HOW_WE_MAKE_GUIDES.en

const TITLE = { en: `How we make guides | ${SITE_NAME}`, vi: `Cách chúng tôi làm bài hướng dẫn | ${SITE_NAME}` }
const DESCRIPTION = {
  en: 'How eno.vn guides are made: drafted with AI from published sources, named reviewers, machine translations, and how to report an error.',
  vi: 'Cách eno.vn làm bài hướng dẫn: soạn bằng AI từ các nguồn công khai, người duyệt có tên, bản dịch máy và cách báo lỗi.',
}

export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  const v = lang === 'vi' ? 'vi' : 'en'
  const title = TITLE[v]
  const description = DESCRIPTION[v]
  const metadata: Metadata = {
    title,
    description,
    alternates: { canonical: PATH },
    ...pageShare({ title, description, url: v === 'vi' ? HOW_WE_MAKE_GUIDES.vi : PATH }),
  }
  const twin = langAlternatesFor(PATH, lang, metadata.robots)
  // Last: a language folder Google may not index is `noindex, follow` for Googlebot, with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, twin ? { ...metadata, alternates: twin } : metadata)
}

const LINK = 'font-semibold text-accent-foreground hover:underline'

const RAIL = [
  { id: 'draft', label: 'Drafted with AI', labelVi: 'Soạn bằng AI' },
  { id: 'approval', label: 'Reviewed and approved', labelVi: 'Kiểm tra và duyệt' },
  { id: 'languages', label: 'Other languages', labelVi: 'Ngôn ngữ khác' },
  { id: 'errors', label: 'Report an error', labelVi: 'Báo lỗi' },
]

function Para({ children }: { children: React.ReactNode }) {
  return <p className="mt-3 text-base leading-relaxed text-body">{children}</p>
}

export default async function HowWeMakeGuidesPage({ params }: { params: Promise<{ lang: string }> }) {
  if (IS_SERVICES) notFound()
  const { lang } = await params
  const en = ARTICLE_REVIEWERS.en
  return (
    <ContentPage
      title="How we make guides"
      titleVi="Cách chúng tôi làm bài hướng dẫn"
      intro={
        <Bilingual
          en="Guides on eno.vn are drafted with AI from published sources. Each guide says so under its title."
          vi="Các bài hướng dẫn trên eno.vn được soạn bằng AI từ các nguồn công khai. Mỗi bài đều ghi rõ điều này dưới tiêu đề."
        />
      }
      sections={RAIL}
    >
      <ContentSection id="draft" title="Drafted with AI" titleVi="Soạn bằng AI">
        <Para>
          <Bilingual
            en="The “Drafted with AI” line under each guide’s title links to this page. The AI is never named as an author."
            vi="Dòng “Soạn bằng AI” dưới tiêu đề mỗi bài dẫn tới trang này. AI không bao giờ được ghi là tác giả."
          />
        </Para>
      </ContentSection>

      <ContentSection id="approval" title="Reviewed and approved" titleVi="Kiểm tra và duyệt">
        <Para>
          <Bilingual
            en="Where a guide names a reviewer, that person read and approved that version on the date shown: {enName}, {enRole}, for English guides. Where another guide shows an approval date, the eno.vn team approved that version on that date."
            vi="Bài nào ghi tên người duyệt thì người đó đã đọc và duyệt phiên bản đó vào ngày ghi trên bài: {enName}, {enRole}, với bài tiếng Anh. Bài khác có ghi ngày duyệt thì đội ngũ eno.vn đã duyệt phiên bản đó vào ngày ấy."
            values={{ enName: en.name, enRole: `${en.jobTitle}, ${SITE_NAME}` }}
          />
        </Para>
      </ContentSection>

      <ContentSection id="languages" title="Other languages" titleVi="Ngôn ngữ khác">
        <Para>
          <Bilingual
            en="A guide in another language is a machine translation of the original. It says so at the top and links to the original."
            vi="Bài bằng ngôn ngữ khác là bản dịch máy của bài gốc. Trang dịch ghi rõ điều này ở đầu trang và dẫn tới bài gốc."
          />
        </Para>
      </ContentSection>

      <ContentSection id="errors" title="Found a mistake?" titleVi="Bạn thấy sai sót?">
        <Para>
          <Bilingual
            en="Tell us the guide's address and what is wrong."
            vi="Hãy cho chúng tôi biết địa chỉ bài viết và điểm chưa đúng."
          />{' '}
          <Link href="/contact" className={LINK}>
            <Bilingual en="Contact us" vi="Liên hệ với chúng tôi" />
          </Link>
        </Para>
      </ContentSection>
      <ViTwinLink path={PATH} lang={lang} name="Cách chúng tôi làm bài hướng dẫn" />
    </ContentPage>
  )
}

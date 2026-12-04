import { REGULATIONS_VERSION } from '@/lib/site-legal'
import { Bilingual } from '@/components/marketplace/bilingual'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { linkifyLegal } from '@/components/marketplace/legal-linkify'
import { ARTICLE_17, changeLogParts, changeLogPath, type Para } from './change-log'

const LINK = 'text-sm font-semibold text-accent-foreground hover:underline'

/** The log is one document in {@link changeLogParts} pages: each says which document, which version, and which language governs. */
const META: Para = {
  vi: `Đây là Điều 17 của Quy chế hoạt động, phiên bản ${REGULATIONS_VERSION}, đăng tại /regulations; trang này là một phần của Quy chế. Bản tiếng Việt là bản có giá trị pháp lý; bản tiếng Anh là bản dịch tham khảo.`,
  en: `This is Article 17 of the Operating Regulations, version ${REGULATIONS_VERSION}, published at /regulations; this page is part of them. The Vietnamese text is the authoritative one; the English is a translation provided for convenience.`,
}

/** Part `n` (1-based) of Article 17, laid out as /regulations lays out an article: both languages always, Vietnamese first. */
export function ChangeLogPage({ n }: { n: number }) {
  const parts = changeLogParts()
  return (
    <ContentPage
      // The words of /regulations' link to it, so the two are one translation in every language.
      title="Full change history"
      titleVi="Toàn bộ lịch sử sửa đổi"
      meta={
        <div className="mt-3 max-w-[70ch] space-y-1">
          <p className="text-sm text-ink-4" lang="vi">{linkifyLegal(META.vi + (parts.length > 1 ? ` Trang ${n}/${parts.length}.` : ''))}</p>
          <p className="text-sm text-ink-4" lang="en">{linkifyLegal(META.en + (parts.length > 1 ? ` Page ${n} of ${parts.length}.` : ''))}</p>
        </div>
      }
    >
      <ContentSection id="changelog" wide>
        <div className="grid grid-cols-1 gap-1 xl:grid-cols-[4fr_3fr] xl:items-baseline xl:gap-x-10">
          <h2 className="h-title text-foreground" lang="vi">{ARTICLE_17.vi}</h2>
          <p className="text-balance text-sm font-semibold text-body xl:text-lg xl:leading-snug xl:font-bold xl:text-foreground" lang="en">{ARTICLE_17.en}</p>
        </div>
        {parts[n - 1].map((e) => (
          <div key={e.en} className="grid grid-cols-1 gap-1.5 xl:grid-cols-[4fr_3fr] xl:items-baseline xl:gap-x-10">
            <p className="max-w-[60ch] text-base leading-relaxed text-body" lang="vi">{linkifyLegal(e.vi)}</p>
            <p className="max-w-[60ch] text-sm leading-relaxed text-body" lang="en">{linkifyLegal(e.en)}</p>
          </div>
        ))}
        <p className="flex flex-wrap gap-x-6 gap-y-2">
          <a href="/regulations" className={LINK}><Bilingual en="Operating Regulations" vi="Quy chế hoạt động" /></a>
          {n > 1 && <a href={changeLogPath(n - 1)} className={LINK}><Bilingual en="Previous page" vi="Trang trước" /></a>}
          {n < parts.length && <a href={changeLogPath(n + 1)} className={LINK}><Bilingual en="Next page" vi="Trang sau" /></a>}
        </p>
      </ContentSection>
    </ContentPage>
  )
}

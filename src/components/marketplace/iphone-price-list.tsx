import { SITE_NAME } from '@/lib/edition'
import { compactVndRange, formatInteger } from '@/lib/vnd'
import { HereLink } from '@/components/marketplace/here-link'
import { modelPagePath } from '@/lib/model-pages'
import { IPHONE_PRICES_CSV, IPHONE_PRICES_HOME, type IphonePrices } from '@/lib/iphone-prices'

/**
 * "iPhone asking prices on eno.vn" — the lede row of /buying-a-used-iphone-vietnam (the dataset's home) and
 * /best-place-to-buy-iphone-vietnam (src/lib/iphone-prices.ts has the rules). The answer to "how much is a used iPhone N in
 * Vietnam", stated the only way it is true here: the middle half of live asking prices, all conditions and storage sizes, with
 * the count, each model linked to its own price page (most of those pages had never been crawled, 2026-12-11).
 *
 * The guides' lede-row look (NewIphoneBlock's): a hairline under it, not a bordered card (C-BOXES). The chrome follows the article's
 * language, as the guides' chrome does, so the strings are literals per language, never `tr()`.
 * `cite`: on the dataset's home the CSV and the terms are on this page (#cite); anywhere else the link goes to that home.
 */
export function IphonePriceList({ lang, prices, cite }: { lang: 'en' | 'vi'; prices: IphonePrices; cite: 'here' | 'home' }) {
  if (!prices.rows.length) return null
  const vi = lang === 'vi'
  const title = vi ? `Giá rao iPhone trên ${SITE_NAME}` : `iPhone asking prices on ${SITE_NAME}`
  const citeHref = cite === 'here' ? '#cite' : `${IPHONE_PRICES_HOME}#cite`
  return (
    <section aria-label={title} className="mt-6 max-w-3xl border-b border-border pb-6">
      <p className="text-sm font-bold text-accent-foreground">{title}</p>
      <ul className="mt-3 max-w-[60ch] list-disc space-y-2 pl-5 text-base leading-relaxed text-body marker:text-ink-4 lg:text-lg">
        {prices.rows.map((r) => (
          <li key={r.slug}>
            <HereLink href={modelPagePath(r.slug, vi ? 'vi' : 'en')}>{r.name}</HereLink>
            {vi ? ': thường rao ' : ': typically '}
            <span className="whitespace-nowrap">{compactVndRange(r.p25, r.p75, lang)}</span>
            {vi ? ` (${formatInteger(r.n, lang)} tin)` : ` (${formatInteger(r.n, lang)} listings)`}
          </li>
        ))}
      </ul>
      <p className="mt-3 max-w-[60ch] text-sm leading-relaxed text-muted-foreground">
        {vi
          ? 'Nửa giữa của các mức giá rao trong tin đang đăng, gồm máy mới và đã qua sử dụng, mọi dung lượng; cập nhật mỗi một đến hai giờ. Đây là giá người bán đưa ra, không phải giá đã bán. '
          : 'The middle half of asking prices in live listings, new and used, every storage size; updated every hour or two. These are what sellers ask, not what phones sold for. '}
        <HereLink href={IPHONE_PRICES_CSV}>{vi ? 'Tải CSV' : 'Download CSV'}</HereLink>
        {' · '}
        <HereLink href={citeHref}>{vi ? 'Cách trích dẫn' : 'How to cite'}</HereLink>
      </p>
    </section>
  )
}

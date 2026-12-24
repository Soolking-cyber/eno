import { ShopBuyAnchor } from '@/components/marketplace/shop-buy-button'
import { guideTicket } from '@/lib/guide-tickets'

/** The guide's one ticket link with its disclosure beside it (src/lib/guide-tickets.ts). English and Vietnamese pages only. */
export function GuideTicket({ slug, lang }: { slug: string; lang: 'en' | 'vi' }) {
  const t = guideTicket(slug)
  if (!t) return null
  const vi = lang === 'vi'
  return (
    <p className="mt-6 text-sm text-body" data-commission-disclosure="">
      <ShopBuyAnchor id={t.key} from="guide" label={vi ? t.vi : t.en} lang={lang} />
      <span className="block text-t-meta">
        {vi ? 'Quảng cáo · Chúng tôi có thể nhận hoa hồng nếu bạn đặt qua liên kết này, bạn không phải trả thêm.' : 'Ad · We may earn a commission if you book through this link, at no extra cost to you.'}
      </span>
    </p>
  )
}

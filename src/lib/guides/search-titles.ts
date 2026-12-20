import { formatMoneyFull } from '@/lib/vnd'

/**
 * WHAT GOOGLE SHOWS FOR A LIBRARY GUIDE, where the guide's own title does not say what people search for (owner, 2026-12-20: "focus on existing impression rich
 * pages"; the pages with the most views and the fewest clicks, Search Console 2026-11-21 to 2026-12-18). As the salary guide's
 * (teach-guides/search-titles.ts): here and not in the guide, because a new title there is a new text, so every language folder would lose the page until it was
 * translated and read again. Only the page in the guide's own language; a folder copy keeps its translated title.
 *
 * ⛔ NOTHING THE GUIDE DOES NOT SAY: `says` is the guide's own wording for each claim, and search-titles.test.ts fails when a rewrite drops one. Money only
 * through vnd.ts. No year in a title: nothing here would take it out on 1 January. The H1, the share text inside the page and the approval digest stay the guide's.
 */
export type SearchTitle = { title: string; description: string; says: readonly string[] }

const vi = (n: number) => formatMoneyFull(n, '₫', 'vi')

export const GUIDE_SEARCH: Readonly<Record<string, SearchTitle>> = {
  // "văn miếu quốc tử giám mở cửa đến mấy giờ" and "… giờ mở cửa": 445 views; "giá vé …", "vé … 2026": 200; 5 clicks. Hours and prices read again on vanmieu.gov.vn, 2026-12-20.
  'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua': {
    title: 'Văn Miếu Quốc Tử Giám mở cửa đến mấy giờ? Giá vé, tour đêm',
    description: `Mở cửa 8:00–17:00 hằng ngày, nên vào trước 16:30. Vé ${vi(70_000)}, học sinh, sinh viên ${vi(35_000)}, dưới 16 tuổi miễn phí. Tour đêm từ ${vi(299_000)}, ba tối mỗi tuần.`,
    says: ['từ 8:00 đến 17:00', 'có mặt trước 16:30', 'Vé thường giá {{vnd:70000}}, vé ưu tiên giá {{vnd:35000}}, và trẻ em dưới 16 tuổi được miễn vé', 'Học sinh, sinh viên các trường của Việt Nam', 'tối thứ Tư, thứ Bảy, Chủ nhật, giá từ {{vnd:299000}}'],
  },
  // "bằng lái xe ở úc có lái được ở việt nam không", "bằng lái xe canada …": 31 views, no click; the title named no country.
  'bang-lai-xe-quoc-te-lai-xe-o-viet-nam': {
    title: 'Bằng lái quốc tế, bằng Úc, Canada có dùng được ở Việt Nam?',
    description: 'Bằng quốc tế của Úc, Canada, Mỹ không được công nhận; của Anh, Pháp, Đức dùng được nếu đúng mẫu 1968 và kèm bằng gốc. Mức phạt, cách đổi bằng.',
    says: ['như Mỹ, Canada hay Úc, không được công nhận theo Công ước', 'Anh, Pháp, Đức', 'Công ước Viên 1968', 'Kiểm tra bằng gốc', 'Mức phạt theo Điều 18', 'Thủ tục đổi bằng lái nước ngoài'],
  },
  'where-to-sell-used-items-vietnam': {
    title: 'Where to sell used items in Vietnam: 7 sites, fees compared',
    description: 'Seven places to sell used furniture, phones and clothes in Vietnam: what each charges, which work in English, and how to sell everything before you leave.',
    says: ['**Chợ Tốt**', '**Facebook Marketplace**', '**Oreka**', '**Voggee**', '**SafeMart Vietnam**', '**EcoRing**', '**eno.vn**', 'Can I sell used items in Vietnam in English?', 'How do I sell everything before leaving Vietnam?'],
  },
}

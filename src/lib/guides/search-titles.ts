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
  // "thuê xe máy sài gòn" (5,400 searches a month) and its wordings: 6th to 15th, 20 views, no click (Search Console, 2026-11-26 to 2026-12-25). Every result above it names a
  // day price; this one named none, and its own title's "(2026)" is out of date on 1 January.
  'thue-xe-may-sai-gon-kinh-nghiem': {
    title: 'Thuê xe máy Sài Gòn: giá thuê, tiền cọc, giấy tờ',
    description: `Giá thuê xe máy Sài Gòn tham khảo: Wave từ ${vi(90_000)}/ngày, Vision từ ${vi(120_000)}/ngày, SH từ ${vi(250_000)}/ngày. Kèm giá tháng, mức cọc và giấy tờ cần có.`,
    says: ['Giá tham khảo năm 2026: xe số Wave Alpha {{vnd:90000-120000}} một ngày, Honda Vision {{vnd:120000-150000}}', 'SH {{vnd:250000-350000}}', 'Thuê theo tháng rẻ hơn nhiều', 'đặt cọc tiền mặt {{vnd:2000000-5000000}}', 'giấy đăng ký xe và giấy bảo hiểm trách nhiệm dân sự bắt buộc'],
  },
  'where-to-sell-used-items-vietnam': {
    title: 'Where to sell used items in Vietnam: 7 sites, fees compared',
    description: 'Seven places to sell used furniture, phones and clothes in Vietnam: what each charges, which work in English, and how to sell everything before you leave.',
    says: ['**Chợ Tốt**', '**Facebook Marketplace**', '**Oreka**', '**Voggee**', '**SafeMart Vietnam**', '**EcoRing**', '**eno.vn**', 'Can I sell used items in Vietnam in English?', 'How do I sell everything before leaving Vietnam?'],
  },
  // "app bán đồ cũ (việt nam)", "web bán đồ cũ", "trang bán đồ cũ", "app thanh lý đồ cũ": 6th to 9th, no click (Search Console, 2026-11-27 to 2026-12-24); the title said neither app nor fee.
  'ban-do-cu-o-dau-web-app-thanh-ly': {
    title: 'App, web bán đồ cũ ở Việt Nam: so sánh phí 7 nơi',
    description: 'Bán đồ cũ ở đâu? So sánh Chợ Tốt, Facebook Marketplace, Oreka, Voggee, eno.vn và hai nơi khác: phí, ngôn ngữ, và cách bán hết đồ trước khi rời Việt Nam.',
    says: ['**Chợ Tốt**', '**Facebook Marketplace**', '**Oreka**', '**Voggee**', '**SafeMart Vietnam**', '**EcoRing**', '**eno.vn**', 'ứng dụng', 'Làm sao bán hết đồ trước khi rời Việt Nam?'],
  },
  // "thuê căn hộ quận 8", "cho thuê căn hộ quận 8", "cho thuê chung cư tara residence": 15th to 33rd, no click (Search Console, 2026-11-27 to 2026-12-24). The guide's own
  // title ends in "(2026)", out of date on 1 January, and its description names no price.
  'thue-can-ho-quan-8': {
    title: 'Thuê căn hộ Quận 8 TP.HCM: giá thuê theo từng tòa nhà',
    description: `Giá thuê căn hộ Quận 8: 1 phòng ngủ ${vi(4_500_000)}–${vi(9_000_000)}, 2 phòng ngủ ${vi(7_000_000)}–${vi(10_000_000)} mỗi tháng. Kèm giá từng tòa nhà.`,
    says: ['{{vnd:4500000-9000000}} cho căn 1 phòng ngủ', '{{vnd:7000000-10000000}} cho căn 2 phòng ngủ', '{{vnd:15000000}} mỗi tháng, tùy tòa nhà', 'Giá thuê hỏi theo tháng theo tòa nhà ở Quận 8'],
  },
}

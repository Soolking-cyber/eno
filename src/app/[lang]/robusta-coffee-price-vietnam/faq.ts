import { folderText } from '@/lib/i18n/folder-copy'

/**
 * The page's questions, in both authored languages, for the FAQPage JSON-LD. ⚠️ page.tsx renders the SAME pairs as literal
 * <Bilingual> elements (scripts/gen-ui-strings.mjs harvests only literals for the nine machine-translated languages);
 * coffee-price-page.test.ts fails when the two drift.
 */
export const FAQS: readonly { q: string; qVi: string; a: string; aVi: string }[] = [
  {
    q: 'What is the minimum order for green coffee on eno.vn?',
    qVi: 'Đơn hàng tối thiểu khi mua cà phê nhân xanh trên eno.vn là bao nhiêu?',
    a: 'One bag. eno Trading sells every lot from one 60 kg bag, the standard jute export bag for green coffee, and packs 50 kg PP bags on request. A 20 ft container holds 320 bags, or 19.2 tonnes.',
    aVi: 'Một bao. eno Trading bán mọi lô từ một bao 60 kg, bao đay tiêu chuẩn cho cà phê nhân xuất khẩu, và đóng bao PP 50 kg theo yêu cầu. Một container 20 feet chứa 320 bao, tức 19,2 tấn.',
  },
  {
    q: 'How much does a 60 kg bag cost?',
    qVi: 'Một bao 60 kg giá bao nhiêu?',
    a: 'Sixty times the price per kilogram. The table gives the per-bag and per-tonne figure for every lot, worked out from the listed price per kilogram.',
    aVi: 'Bằng 60 lần giá mỗi kg. Bảng trên trang ghi giá mỗi bao và mỗi tấn của từng lô, tính từ giá niêm yết theo kg.',
  },
  {
    q: 'Why do green coffee prices change from day to day?',
    qVi: 'Vì sao giá cà phê nhân thay đổi hằng ngày?',
    a: 'Robusta is a world commodity: its price follows the London futures market, the Vietnamese harvest (the main crop is picked from November to January), the weather in the Central Highlands and the dollar against the đồng, and sellers reprice as those move. The table gives each lot’s seven-day change; the chart draws the graded lots’ changes over 90 days.',
    aVi: 'Robusta là hàng hóa toàn cầu: giá đi theo sàn kỳ hạn London, vụ thu hoạch ở Việt Nam (vụ chính hái từ tháng 11 đến tháng 1), thời tiết Tây Nguyên và tỷ giá đô la với đồng, và người bán điều chỉnh giá theo đó. Bảng ghi mức thay đổi 7 ngày của từng lô; biểu đồ vẽ các lần đổi giá của hàng đã phân loại trong 90 ngày.',
  },
  {
    q: 'Are these the prices farmers are paid?',
    qVi: 'Đây có phải giá thu mua của nông dân không?',
    a: 'No. They are sellers’ asking prices for graded, cleaned green coffee: screened, sorted and checked for moisture and defects. The daily farm-gate price Vietnamese news sites publish is for ungraded coffee (cà phê nhân xô), so it is lower and not the same product.',
    aVi: 'Không. Đây là giá chào bán của người bán cho cà phê nhân đã phân loại và làm sạch: đã qua sàng, lọc và kiểm tra độ ẩm, hạt lỗi. Giá thu mua hằng ngày mà báo chí đăng là giá cà phê nhân xô chưa phân loại, nên thấp hơn và không cùng loại hàng.',
  },
  {
    q: 'Why are the prices in đồng?',
    qVi: 'Vì sao giá tính bằng đồng?',
    a: 'This is coffee sold in Vietnam, and Vietnamese law requires domestic prices in đồng. Green coffee is traded abroad per tonne: the per-tonne column is the kilogram price times 1,000.',
    aVi: 'Đây là cà phê bán tại Việt Nam, và pháp luật Việt Nam yêu cầu niêm yết giá trong nước bằng đồng. Cà phê nhân được giao dịch quốc tế theo tấn: cột giá mỗi tấn bằng giá mỗi kg nhân 1.000.',
  },
]

export function faqPageJsonLd(lang: string): Record<string, unknown> {
  const vi = lang === 'vi'
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: FAQS.map((f) => ({
      '@type': 'Question',
      name: vi ? f.qVi : folderText(f.q, lang),
      acceptedAnswer: { '@type': 'Answer', text: vi ? f.aVi : folderText(f.a, lang) },
    })),
  }
}

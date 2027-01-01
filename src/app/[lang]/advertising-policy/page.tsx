import { SITE_NAME } from '@/lib/edition'
import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import { Tr } from '@/context/language-context'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { LegalLanguageNote } from '@/components/legal/legal-language-note'
import { COMPANY } from '@/lib/site-legal'
import { ADVERTISING_LAW } from '@/lib/compliance/legal-basis'
import { AD_QUESTIONS, AD_QUESTION_KEYS, PERMIT_CLASSES } from '@/lib/ads/review-jev'
import { REVIEW_REASONS } from '@/lib/ads/review-reasons'
import { AD_FIELD_LIMITS, AD_IMAGE_ASPECT, AD_IMAGE_MIN_EDGE } from '@/lib/ads/creative-review'
import { AD_CREATIVE_MAX_HOURS } from '@/lib/ads/book'
import { BANK_ORDER_DAYS, BANK_PERIOD } from '@/lib/ads/bank-periods'
import { formatMoneyFull } from '@/lib/vnd'

// One language per variant (Seobility crawl 10: the Vietnamese half of "Advertising policy | Chính sách quảng cáo" was in no text
// on the English page). The share cards stay English on both, as on /safety: a share scraper sends no language.
const METADATA: Metadata = withShare({
  title: `Advertising policy | ${SITE_NAME}`,
  description: `Where ads appear on ${SITE_NAME}, what is never accepted under Vietnamese law, the review every ad passes before payment, and removal and refunds.`,
  alternates: { canonical: '/advertising-policy' },
})
export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  return lang === 'vi' ? { ...METADATA, title: `Chính sách quảng cáo | ${SITE_NAME}` } : METADATA
}

// ── THE ADVERTISING POLICY (owner 2026-11-25: "enable any type of ads except the restricted ones by vietnamese law, jev
// should check before they pay … standardized places where they show up"; permit classes allowed, any language).
// ⛔ THE RULES ARE THE CODE'S, NOT A COPY OF THEM: the refused classes come from the review's own questions and reasons
// (src/lib/ads/review-jev.ts, review-reasons.ts), the sizes from creative-review.ts, the label from creative-card.ts — so
// this page cannot promise a rule the review does not apply, or miss one it does.
// ⚠️ RENDERS ON BOTH EDITIONS, like /prohibited: every string is true on both (the site names itself through SITE_NAME).
// Curated Vietnamese, rendered on the server: each pair's `vi` prints for a Vietnamese reader, `en` (and the nine
// machine-translated languages) go through <Tr text={en}> — variables, so scripts/gen-ui-strings.mjs harvests none of it.
// ⛔ DRAFT FOR COUNSEL, like the other legal pages (<LegalLanguageNote />).
// ⚖️ AND GOOGLE'S ADS (owner, 2026-11-29: Google AdSense in the feed and inline on public pages; since 2026-11-30, owner: "no
// need to ask just serve everyone" — every website visitor, personalised only with Advertising consent): the "Google ads"
// section says where they appear, who vets their advertisers, what eno blocks and reviews, who sees them and what Advertising
// changes, and reports with removal or a block within 24 hours (legal-basis.ts ADVERTISING_LAW, Art. 23). The facts are the
// code's: src/lib/adsense.ts, src/components/marketplace/adsense-slot.tsx, src/lib/consent.ts. Quy chế Article 14 and
// /privacy say the same. ⚖️ AND THE APPS (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same
// slots as website", "No prompt, non-personalised"; the Quy chế's version 10): from iOS 1.4 and Android 1.0.6, through
// Google's Mobile Ads SDK (src/lib/adsense.ts appShowsAds), always non-personalised (src/lib/consent.ts isNativeContext).
// "Who advertises" (IDENTITY) is scoped to the ads eno sells itself: Google's
// advertisers are Google's to verify, and eno records no legal name for them.
// ⚠️ NOT PART OF THE QUY CHẾ AND UNDATED: Article 16 does not list this page among its inseparable documents (unlike
// /prohibited, PROHIBITED_AMENDMENT), and the page prints no "Last updated" — so no amendment record or date moves for it.

type Pair = { en: string; vi: string }
const P = (en: string, vi: string): Pair => ({ en, vi })

const INTRO = P(
  `Any lawful business with a shop on ${SITE_NAME} can advertise. This page says where ads appear, what is never accepted, how every ad is checked before anything is paid, and when ${SITE_NAME} removes one — and, at the end, how the Google ads (Google AdSense) on the website and in the eno apps work.`,
  `Mọi doanh nghiệp hợp pháp có cửa hàng trên ${SITE_NAME} đều có thể quảng cáo. Trang này nêu vị trí hiển thị quảng cáo, nội dung không bao giờ được chấp nhận, cách mỗi quảng cáo được kiểm duyệt trước khi thanh toán, và khi nào ${SITE_NAME} gỡ quảng cáo — và, ở cuối trang, cách quảng cáo của Google (Google AdSense) trên website và trong ứng dụng eno hoạt động.`,
)

const PLACEMENT: Pair[] = [
  P(
    `Your own ad appears in one standard place: the first card on page one of the home feed, category and search results, in the grid view, the same size as the listing cards around it. It is labelled "Ad" in the reader's own language ("Quảng cáo" in Vietnamese).`,
    `Quảng cáo của bạn hiển thị ở một vị trí chuẩn duy nhất: thẻ đầu tiên của trang một trên bảng tin trang chủ, trang danh mục và kết quả tìm kiếm, ở chế độ lưới, cùng kích thước với các thẻ tin đăng xung quanh. Quảng cáo luôn được gắn nhãn "Quảng cáo" bằng ngôn ngữ của người xem ("Ad" trong tiếng Anh).`,
  ),
  P(
    `The whole card links to your own https web page, opened in a new tab and marked as a paid link. One purchase runs for 1 to ${AD_CREATIVE_MAX_HOURS} hours in USDC, or a week, a month or a quarter by bank transfer; ads running at the same time take turns in the slot.`,
    `Toàn bộ thẻ dẫn đến trang web https của chính bạn, mở trong thẻ mới và được đánh dấu là liên kết trả phí. Mỗi lần mua chạy từ 1 đến ${AD_CREATIVE_MAX_HOURS} giờ khi thanh toán bằng USDC, hoặc một tuần, một tháng hay một quý khi chuyển khoản ngân hàng; các quảng cáo chạy cùng lúc luân phiên hiển thị ở vị trí này.`,
  ),
  P(
    'A shop can also promote one of its own live listings: it is shown first, labelled "Ad", in matching search and category results.',
    'Cửa hàng cũng có thể quảng bá một tin đăng đang hiển thị của mình: tin được hiển thị đầu tiên, gắn nhãn "Quảng cáo", trong kết quả tìm kiếm và danh mục phù hợp.',
  ),
]

const CREATIVE: Pair[] = [
  P(
    `A square picture: JPEG, PNG or WebP, at least ${AD_IMAGE_MIN_EDGE} × ${AD_IMAGE_MIN_EDGE} pixels, width to height between ${AD_IMAGE_ASPECT.min} and ${AD_IMAGE_ASPECT.max}, up to 5 MB. ${SITE_NAME} keeps its own copy of the picture it reviewed, so what runs is what was checked.`,
    `Một ảnh vuông: JPEG, PNG hoặc WebP, tối thiểu ${AD_IMAGE_MIN_EDGE} × ${AD_IMAGE_MIN_EDGE} điểm ảnh, tỉ lệ rộng trên cao từ ${String(AD_IMAGE_ASPECT.min).replace('.', ',')} đến ${String(AD_IMAGE_ASPECT.max).replace('.', ',')}, tối đa 5 MB. ${SITE_NAME} lưu bản sao của chính ảnh đã được kiểm duyệt, nên nội dung hiển thị đúng là nội dung đã được kiểm tra.`,
  ),
  P(
    `A headline of up to ${AD_FIELD_LIMITS.headline} characters and an optional line of up to ${AD_FIELD_LIMITS.body}, in any language: each viewer reads them machine-translated into their own. The picture and your name are shown as they are.`,
    `Một tiêu đề tối đa ${AD_FIELD_LIMITS.headline} ký tự và một dòng mô tả tùy chọn tối đa ${AD_FIELD_LIMITS.body} ký tự, bằng bất kỳ ngôn ngữ nào: mỗi người xem đọc bản dịch máy sang ngôn ngữ của họ. Ảnh và tên của bạn được giữ nguyên.`,
  ),
  P(
    `The name shown on the card (up to ${AD_FIELD_LIMITS.advertiserName} characters) and a landing page that is a web page over https, not a file to download.`,
    `Tên hiển thị trên thẻ (tối đa ${AD_FIELD_LIMITS.advertiserName} ký tự) và một trang đích là trang web qua https, không phải tệp để tải về.`,
  ),
]

// Any advertiser, in Vietnam or abroad (owner 2026-11-25: "yes all allowed to advertise"): the legal name always, the tax or
// company registration number when there is one (creative-review.ts advertiserTaxId).
// ⚠️ "EVERY AD … SELLS ITSELF" (2026-11-30, Google AdSense): eno records the legal name of the advertisers IT sells to; a
// Google ad's advertiser is verified by Google and never known to eno, so "every ad" alone would no longer be true.
const IDENTITY = P(
  `Advertisers in Vietnam and abroad are welcome. Every ad ${SITE_NAME} sells itself records the advertiser's registered legal name, as Vietnam's Advertising Law asks of whoever publishes an ad, and its tax code (MST) or company registration number when it has one; a business registered in Vietnam should give its MST. The advertiser is responsible for the content of its ad and of the page it links to. Google's ads are another matter: Google verifies its own advertisers (see "Google ads" below).`,
  `Bên quảng cáo ở Việt Nam và nước ngoài đều có thể quảng cáo. Mỗi quảng cáo do chính ${SITE_NAME} bán đều lưu tên pháp lý đã đăng ký của bên quảng cáo, theo yêu cầu của Luật Quảng cáo đối với bên phát hành quảng cáo, cùng mã số thuế (MST) hoặc số đăng ký doanh nghiệp nếu có; doanh nghiệp đăng ký tại Việt Nam nên ghi mã số thuế của mình. Bên quảng cáo chịu trách nhiệm về nội dung quảng cáo và trang mà quảng cáo dẫn đến. Quảng cáo của Google thì khác: Google tự xác minh bên quảng cáo của mình (xem mục "Quảng cáo của Google" bên dưới).`,
)

/** The refusing classes, in the review's own words (review-reasons.ts) — the Vietnamese is curated there. */
const refusal = (family: 'banned' | 'claim'): Pair[] =>
  AD_QUESTION_KEYS.filter((k) => AD_QUESTIONS[k].family === family).map((k) => {
    const code = (AD_QUESTIONS[k] as { refusal: keyof typeof REVIEW_REASONS }).refusal
    return REVIEW_REASONS[code]
  })

const PERMIT_NAMES: Record<string, Pair> = {
  medicine: P('medicines', 'thuốc'),
  cosmetics: P('cosmetics', 'mỹ phẩm'),
  supplements: P('food supplements and functional food', 'thực phẩm bảo vệ sức khỏe, thực phẩm chức năng'),
  medical: P('medical devices and medical services', 'trang thiết bị y tế và dịch vụ khám chữa bệnh'),
  finance: P('banking, credit, insurance and investment', 'ngân hàng, tín dụng, bảo hiểm và đầu tư'),
  real_estate_project: P('real-estate projects', 'dự án bất động sản'),
  study_work_abroad: P('study and work abroad', 'du học và đưa người lao động đi làm việc ở nước ngoài'),
  pesticides: P('pesticides', 'thuốc bảo vệ thực vật'),
  veterinary: P('veterinary drugs', 'thuốc thú y'),
  fertiliser: P('fertiliser', 'phân bón'),
  household_insecticide: P('household insecticides and disinfectants', 'chế phẩm diệt côn trùng, diệt khuẩn gia dụng'),
}
const PERMIT_LIST: Pair = {
  en: PERMIT_CLASSES.map((k) => PERMIT_NAMES[k]?.en ?? k).join(', '),
  vi: PERMIT_CLASSES.map((k) => PERMIT_NAMES[k]?.vi ?? k).join(', '),
}
const PERMIT = P(
  `Ads in sectors that Vietnamese law regulates are accepted: ${PERMIT_LIST.en}. In these sectors the advertiser must hold the ad-content confirmation or licence the law requires before the ad runs, and can give its number with the ad (up to ${AD_FIELD_LIMITS.permitRef} characters); ${SITE_NAME}'s reviewers see it with the ad.`,
  `Quảng cáo trong các lĩnh vực có điều kiện theo pháp luật Việt Nam được chấp nhận: ${PERMIT_LIST.vi}. Trong các lĩnh vực này, bên quảng cáo phải có giấy xác nhận nội dung quảng cáo hoặc giấy phép theo quy định trước khi quảng cáo chạy, và có thể ghi số của giấy đó kèm quảng cáo (tối đa ${AD_FIELD_LIMITS.permitRef} ký tự); bộ phận kiểm duyệt của ${SITE_NAME} xem được số này cùng quảng cáo.`,
)

const REVIEW: Pair[] = [
  P(
    'Before any price is offered, every ad is checked automatically: its words, its picture and the page it links to, against the rules above, by a list of banned terms and by AI models. Nothing is paid for an ad that is refused; the answer gives each reason in English and Vietnamese.',
    'Trước khi báo giá, mỗi quảng cáo đều được kiểm duyệt tự động: nội dung chữ, hình ảnh và trang đích, theo các quy định trên, bằng danh sách từ khóa cấm và bằng các mô hình AI. Quảng cáo bị từ chối không phải thanh toán; câu trả lời nêu từng lý do bằng tiếng Anh và tiếng Việt.',
  ),
  P(
    'If the review cannot run (a service is down), nothing can be paid for until it can. The same ad sent again within 24 hours gets the same answer. An approval can be bought on for a week; after that the ad is reviewed again.',
    'Nếu chưa thể kiểm duyệt (một dịch vụ gặp sự cố), sẽ không thể thanh toán cho đến khi kiểm duyệt được. Cùng một quảng cáo gửi lại trong vòng 24 giờ nhận cùng kết quả. Một quảng cáo đã được duyệt có thể được mua tiếp trong một tuần; sau đó quảng cáo được kiểm duyệt lại.',
  ),
]

// The bank-transfer prices and lengths are bank-periods.ts's own (the form sells at them), prices in each language's grouping.
const price = (p: keyof typeof BANK_PERIOD, l: 'en' | 'vi') => formatMoneyFull(BANK_PERIOD[p].priceVnd, '₫', l)
const PAYMENT: Pair[] = [
  P(
    `Ads are paid by VietQR bank transfer to ${SITE_NAME}'s account in đồng, from your shop's Ads page, or in USDC over x402. By bank transfer an ad runs a week (${price('week', 'en')}), a month of ${BANK_PERIOD.month.days} days (${price('month', 'en')}) or a quarter of ${BANK_PERIOD.quarter.days} days (${price('quarter', 'en')}); it starts once ${SITE_NAME} has confirmed the transfer, and an order not paid within ${BANK_ORDER_DAYS} days expires.`,
    `Quảng cáo được thanh toán bằng chuyển khoản ngân hàng qua VietQR vào tài khoản của ${SITE_NAME} bằng đồng Việt Nam, từ trang Quảng cáo của cửa hàng, hoặc bằng USDC qua x402. Khi chuyển khoản, quảng cáo chạy một tuần (${price('week', 'vi')}), một tháng ${BANK_PERIOD.month.days} ngày (${price('month', 'vi')}) hoặc một quý ${BANK_PERIOD.quarter.days} ngày (${price('quarter', 'vi')}); quảng cáo bắt đầu khi ${SITE_NAME} đã xác nhận khoản chuyển, và đơn chưa thanh toán trong vòng ${BANK_ORDER_DAYS} ngày sẽ hết hạn.`,
  ),
  // What bank.ts does with money that lands where no ad can start at once: an expired or cancelled order may still be
  // started (markBankOrderPaid); an ad that can no longer run (a listing gone, a creative eno removed) goes to review and
  // is only ever refunded.
  P(
    `A transfer that reaches ${SITE_NAME} for an order that has expired or been cancelled is either used to start that ad or refunded by hand. One for an ad that can no longer run, because its listing was taken down or ${SITE_NAME} removed the ad, is refunded by hand.`,
    `Khoản chuyển đến ${SITE_NAME} cho một đơn đã hết hạn hoặc đã hủy sẽ được dùng để bật quảng cáo đó hoặc được hoàn lại thủ công. Khoản chuyển cho một quảng cáo không thể chạy nữa, do tin đăng đã bị gỡ hoặc ${SITE_NAME} đã gỡ quảng cáo, sẽ được hoàn lại thủ công.`,
  ),
  P(
    'In USDC over x402 you are charged when the payment settles, and the ad starts running then.',
    'Khi thanh toán bằng USDC qua x402, bạn bị trừ tiền khi giao dịch thanh toán hoàn tất, và quảng cáo bắt đầu chạy từ lúc đó.',
  ),
  // The refund wording, unchanged.
  P(
    `If ${SITE_NAME} removes an ad after its payment settled but before it started, the payment is refunded by hand.`,
    `Nếu ${SITE_NAME} gỡ một quảng cáo sau khi thanh toán đã hoàn tất nhưng trước khi quảng cáo bắt đầu chạy, khoản thanh toán được hoàn lại thủ công.`,
  ),
]

const REMOVAL = P(
  `${SITE_NAME} may remove any ad that breaks Vietnamese law or this policy, at any time; it stops showing within about a minute. For the unused part of a removed ad's run, a pro-rata refund is made on request to ${COMPANY.email}. An ad that a competent state authority identifies as unlawful is removed within 24 hours of the request. A removed ad cannot be submitted again.`,
  `${SITE_NAME} có thể gỡ bất kỳ quảng cáo nào vi phạm pháp luật Việt Nam hoặc chính sách này vào bất kỳ lúc nào; quảng cáo ngừng hiển thị trong khoảng một phút. Phần thời gian chưa chạy của quảng cáo bị gỡ được hoàn tiền theo tỉ lệ khi có yêu cầu gửi đến ${COMPANY.email}. Quảng cáo bị cơ quan nhà nước có thẩm quyền xác định là vi phạm pháp luật được gỡ trong vòng 24 giờ kể từ khi nhận được yêu cầu. Quảng cáo đã bị gỡ không thể được gửi lại.`,
)

const FIGURES = P(
  'Each ad has live figures, to the advertising industry\'s standard: an impression counts when at least half the card is on screen for one second; clicks include middle clicks; each counts once per browser session every 30 minutes; bots, prefetches and other invalid traffic are counted apart, never as views. They are on your dashboard at /dashboard/ads and in the API.',
  'Mỗi quảng cáo có số liệu cập nhật liên tục theo chuẩn ngành quảng cáo: một lượt hiển thị được tính khi ít nhất một nửa thẻ nằm trên màn hình trong một giây; lượt nhấp gồm cả nhấp chuột giữa; mỗi loại được tính một lần cho mỗi phiên trình duyệt trong 30 phút; bot, tải trước và lưu lượng không hợp lệ khác được tính riêng, không bao giờ được tính là lượt xem. Số liệu có trên trang quản lý tại /dashboard/ads và qua API.',
)

// GOOGLE ADSENSE (owner, 2026-11-29). Where (since the Quy chế's version 13 — owner, 2026-12-03: "also double the frequency of
// adds", "look for more creative places to place ads" — src/lib/adsense.ts feedNativeLayout / listAdAfter and
// listings-explorer.tsx: Google's in-feed units, the grid's row after page one, then an ad card after each block of six from
// page two, the list's row after every six, none in the map or video views, the Services feed, the licence aisles
// or a visa search; the lazy load is adsense-slot.tsx whenNear; the inline slots on the content pages the paragraph lists — never
// the legal, account or storefront pages), the "Remove ads" button (src/lib/preferred-source.ts: the ads go only on Google's
// yes; ⚠️ "3 December 2026" below is the day version 13 ships — re-date it with legal-amendment.ts), who vets (Google; AdChoices),
// what eno controls (blocked categories and advertisers, the Ad review center — the AdSense account, 2026-11-29), who sees
// them (every website visitor since 2026-11-30; personalised only with src/lib/consent.ts hasAdsenseConsent, otherwise
// adsense-slot.tsx asks for non-personalised ads; and, since the Quy chế's version 10, the apps from iOS 1.4 and Android 1.0.6,
// always non-personalised — the apps force Advertising off) and reports.
const GOOGLE: Pair[] = [
  P(
    `Besides the ads it sells itself, ${SITE_NAME} shows ads from Google AdSense on its website and, from iOS app version 1.4 and Android app version 1.0.6, in its apps, through Google's Mobile Ads SDK built into the app (Google's WebView API for Ads) — never in earlier app versions, nor in pages an app opens in a separate sheet or in its in-app browser. In both, they appear in the same places. In the grid view of the home feed, category and search results: one row after the first page of 12 cards, then, from the second page of listings, one full-width ad row after each block of 4 listings (on a tablet that shows three listings across, after 3 or 6, so that the rows stay complete), so two ads are never next to each other. In the list view: one row after every 4 listings. The map and video views have none, and neither do the Services category, its aisles or searches for visa, immigration, permit or legal services. Public pages have up to six spaces in the text of a guide or article, and one more beside the end of a long one on a wide screen; up to four on a topic page and the list of guides; up to three on a listing page (below the listing, after the “More like this” row and after the “Recently viewed” row) and a model price page; up to two on a calculator or tool; and one on a help article and a school page. None appear on the legal pages, on account, dashboard, messages, posting, sign-in or admin pages, or on a seller's storefront. Each is labelled "Advertisement" and carries Google's own ad marking (such as an "Ad" badge or the AdChoices icon). In the feeds Google may show an in-feed ad styled like the feed — a picture beside a short text — or a display ad, and an ad loads only when its place comes near the screen. They are not listings and never change the order of listings.`,
    `Ngoài quảng cáo do chính mình bán, ${SITE_NAME} hiển thị quảng cáo của Google AdSense trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng, qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google) — không bao giờ trong các phiên bản ứng dụng trước đó, cũng như trong các trang mà ứng dụng mở trong một khung riêng hoặc trong trình duyệt tích hợp của ứng dụng. Ở cả hai nơi, quảng cáo xuất hiện tại cùng các vị trí. Ở chế độ xem lưới của bảng tin trang chủ, trang danh mục và kết quả tìm kiếm: một hàng sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 4 tin đăng (trên máy tính bảng hiển thị ba tin mỗi hàng, sau 3 hoặc 6 tin để các hàng luôn đầy đủ), để hai quảng cáo không bao giờ đứng liền nhau. Ở chế độ xem danh sách: một hàng sau mỗi 4 tin đăng. Chế độ xem bản đồ và chế độ xem video không có quảng cáo, danh mục Dịch vụ, các mục con của danh mục này và kết quả tìm kiếm dịch vụ thị thực, xuất nhập cảnh, giấy phép hoặc pháp lý cũng vậy. Các trang công khai có tối đa sáu vị trí trong nội dung của bài hướng dẫn và bài viết, thêm một vị trí bên cạnh phần cuối bài đối với bài dài trên màn hình rộng; tối đa bốn vị trí trên trang chủ đề và trang danh sách bài hướng dẫn; tối đa ba vị trí trên trang tin đăng (bên dưới tin đăng, sau mục “Tin tương tự” và sau mục “Đã xem gần đây”) và trang giá theo mẫu sản phẩm; tối đa hai vị trí trên công cụ và trang tính toán; và một vị trí trên bài trợ giúp và trang trường học. Quảng cáo này không xuất hiện trên các trang pháp lý, các trang tài khoản, trang quản lý, tin nhắn, đăng tin, đăng nhập, quản trị, hay tại gian hàng của người bán. Mỗi quảng cáo đều được gắn nhãn "Quảng cáo" và mang dấu hiệu quảng cáo ("Ad") của chính Google. Trong bảng tin, Google có thể hiển thị quảng cáo trong bảng tin mang giao diện của bảng tin — một hình ảnh bên cạnh một đoạn chữ ngắn — hoặc quảng cáo hiển thị, và quảng cáo chỉ được tải khi vị trí của quảng cáo đến gần màn hình. Quảng cáo này không phải là tin đăng và không bao giờ làm thay đổi thứ tự của tin đăng.`,
  ),
  P(
    `Google sells these ads and verifies its advertisers under its own policies, and every Google ad carries Google's AdChoices mark, which says why it is shown. ${SITE_NAME} does not choose individual Google ads: it blocks categories and advertisers that do not belong here — competing classifieds sites, and Google's immigration-law ad category — and reviews ads in Google's Ad review center.`,
    `Google bán các quảng cáo này và xác minh bên quảng cáo theo chính sách của Google; mỗi quảng cáo của Google đều có biểu tượng AdChoices của Google, cho biết vì sao quảng cáo được hiển thị. ${SITE_NAME} không chọn từng quảng cáo cụ thể của Google: ${SITE_NAME} chặn các nhóm quảng cáo và bên quảng cáo không phù hợp — các trang rao vặt cạnh tranh, và nhóm quảng cáo về luật xuất nhập cảnh của Google — và rà soát quảng cáo trong Trung tâm xem xét quảng cáo (Ad review center) của Google.`,
  ),
  P(
    `Google's ads are shown to every visitor of the website, whatever they choose in the cookie settings — except in a browser or app where the visitor tapped “Remove ads” beside an ad and Google confirmed that ${SITE_NAME} was added to, or was already in, their Google favorites. The button opens Google's own confirmation; if the visitor closes it, does not sign in to Google, or Google does not accept the account, the ads stay on. A “Remove ads” tap, or a “No ads” tick on the cookie notice, from before 3 December 2026 no longer counts, because Google never confirmed it. A visitor who has switched on Advertising, in answer to the notice that names Google AdSense, may see ads Google personalises with its cookies; everyone else sees non-personalised ads. Switching Advertising off makes the ads non-personalised from then on. In the ${SITE_NAME} apps, from iOS app version 1.4 and Android app version 1.0.6, Google's ads are shown to every user and are always non-personalised: the apps keep Advertising off whatever is stored, and the iPhone app never asks for Apple's tracking permission; Google receives device identifiers there too — on Android, among them the advertising ID; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple's advertising identifier (IDFA). What Google receives, its cookies and personalised ads are set out at /privacy.`,
    `Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể lựa chọn trong phần cài đặt cookie — trừ trong trình duyệt hoặc ứng dụng nơi người truy cập đã nhấn nút “Tắt quảng cáo” bên cạnh một quảng cáo và Google đã xác nhận ${SITE_NAME} được thêm vào, hoặc đã có sẵn trong, mục yêu thích của người đó trên Google. Nút này mở hộp xác nhận của chính Google; nếu người truy cập đóng hộp xác nhận, không đăng nhập Google, hoặc Google không chấp nhận tài khoản, quảng cáo vẫn được hiển thị. Lần nhấn “Tắt quảng cáo”, hoặc ô “Tắt quảng cáo” đã đánh dấu trên thông báo cookie, trước ngày 3 tháng 12 năm 2026 không còn được tính, vì Google chưa từng xác nhận. Người truy cập đã bật Quảng cáo, theo thông báo có nêu tên Google AdSense, có thể thấy quảng cáo được Google cá nhân hóa bằng cookie của Google; mọi người khác thấy quảng cáo không được cá nhân hóa. Khi tắt Quảng cáo, quảng cáo từ đó trở đi không được cá nhân hóa. Trong ứng dụng ${SITE_NAME}, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, quảng cáo của Google được hiển thị cho mọi người dùng và luôn không được cá nhân hóa: ứng dụng luôn tắt Quảng cáo, bất kể lựa chọn đã lưu, và ứng dụng trên iPhone không bao giờ xin quyền theo dõi của Apple; tại đây Google cũng nhận mã định danh thiết bị — trên Android, trong đó có mã nhận dạng quảng cáo; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA). Dữ liệu Google nhận được, cookie của Google và quảng cáo được cá nhân hóa được nêu tại /privacy.`,
  ),
  P(
    `To report a Google ad, write to ${COMPANY.email} with the address of the page it appeared on and what it showed (a screenshot helps). On a valid request ${SITE_NAME} removes or blocks that ad within 24 hours. Article 23 of the ${ADVERTISING_LAW.en} makes a site that publishes ads responsible for checking them and for removing one on request.`,
    `Để báo cáo một quảng cáo của Google, vui lòng gửi email tới ${COMPANY.email} kèm địa chỉ trang có quảng cáo và nội dung quảng cáo (nên kèm ảnh chụp màn hình). Khi nhận được yêu cầu hợp lệ, ${SITE_NAME} gỡ hoặc chặn quảng cáo đó trong vòng 24 giờ. Điều 23 ${ADVERTISING_LAW.vi} quy định trách nhiệm của website đăng tải quảng cáo trong việc kiểm tra quảng cáo và gỡ bỏ quảng cáo khi có yêu cầu.`,
  ),
]

const sections = [
  { id: 'placement', label: 'Where ads appear', labelVi: 'Vị trí hiển thị' },
  { id: 'creative', label: 'What an ad is made of', labelVi: 'Nội dung quảng cáo' },
  { id: 'identity', label: 'Who advertises', labelVi: 'Bên quảng cáo' },
  { id: 'refused', label: 'Never accepted', labelVi: 'Không bao giờ được chấp nhận' },
  { id: 'regulated', label: 'Regulated sectors', labelVi: 'Lĩnh vực có điều kiện' },
  { id: 'review', label: 'Checked before you pay', labelVi: 'Kiểm duyệt trước khi thanh toán' },
  { id: 'payment', label: 'Payment', labelVi: 'Thanh toán' },
  { id: 'removal', label: 'Removal and refunds', labelVi: 'Gỡ quảng cáo và hoàn tiền' },
  { id: 'figures', label: 'Figures', labelVi: 'Số liệu' },
  { id: 'google-ads', label: 'Google ads', labelVi: 'Quảng cáo của Google' },
]

export default async function AdvertisingPolicyPage({ params }: { params: Promise<{ lang: string }> }) {
  const { lang } = await params
  const vi = lang === 'vi'
  const say = (p: Pair) => (vi ? p.vi : <Tr text={p.en} />)
  const list = (items: Pair[]) => (
    <ul className="list-disc space-y-1.5 pl-5 text-base leading-relaxed text-body">
      {items.map((it) => <li key={it.en}>{say(it)}</li>)}
    </ul>
  )
  const para = (p: Pair) => <p className="text-base leading-relaxed text-body">{say(p)}</p>
  return (
    // Past 20 characters (Seobility crawl 10: "Advertising policy" was an H1 too short).
    <ContentPage title={`Advertising policy on ${SITE_NAME}`} titleVi={`Chính sách quảng cáo trên ${SITE_NAME}`} meta={<LegalLanguageNote />} intro={say(INTRO)} sections={sections}>
      <ContentSection id="placement" title="Where ads appear" titleVi="Vị trí hiển thị">{list(PLACEMENT)}</ContentSection>
      <ContentSection id="creative" title="What an ad is made of" titleVi="Nội dung quảng cáo">{list(CREATIVE)}</ContentSection>
      <ContentSection id="identity" title="Who advertises" titleVi="Bên quảng cáo">{para(IDENTITY)}</ContentSection>
      <ContentSection id="refused" title="Never accepted" titleVi="Không bao giờ được chấp nhận">
        {list(refusal('banned'))}
        {para(P('Nor these claims (Article 8 of the Advertising Law, and misleading claims):', 'Cũng không chấp nhận các nội dung sau (Điều 8 Luật Quảng cáo, và nội dung gây hiểu lầm):'))}
        {list(refusal('claim'))}
      </ContentSection>
      <ContentSection id="regulated" title="Regulated sectors" titleVi="Lĩnh vực có điều kiện">{para(PERMIT)}</ContentSection>
      <ContentSection id="review" title="Checked before you pay" titleVi="Kiểm duyệt trước khi thanh toán">{list(REVIEW)}</ContentSection>
      <ContentSection id="payment" title="Payment" titleVi="Thanh toán">{list(PAYMENT)}</ContentSection>
      <ContentSection id="removal" title="Removal and refunds" titleVi="Gỡ quảng cáo và hoàn tiền">{para(REMOVAL)}</ContentSection>
      <ContentSection id="figures" title="Figures" titleVi="Số liệu">{para(FIGURES)}</ContentSection>
      <ContentSection id="google-ads" title="Google ads (Google AdSense)" titleVi="Quảng cáo của Google (Google AdSense)">{list(GOOGLE)}</ContentSection>
    </ContentPage>
  )
}

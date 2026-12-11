import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import { SITE_NAME } from '@/lib/edition'
import { guideDates } from '@/lib/expat-guides'
import { guideCardPaths } from '@/lib/guide-cards'
import { phoneGuideAlternates, phoneGuidesIn } from '@/lib/phone-guides'
import { HereLink, OfficialLink, P, SeoArticle, Ul, type ArticleContent } from '@/components/marketplace/seo-article'
import { NewIphoneBlock, newIphoneOffers } from '../iphone-18-vietnam/new-offers-block'
import { IphonePriceList } from '@/components/marketplace/iphone-price-list'
import { loadIphonePrices } from '@/lib/iphone-prices'
import { titleWithSite } from '@/lib/meta-description'

/**
 * MUA iPHONE Ở ĐÂU UY TÍN — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately diverge. The English page spends its
 * length on what a foreigner cannot assume — that a passport is enough, what VN/A means, how the VAT
 * refund works. A Vietnamese reader already knows all of that and is asking different questions:
 * which chain is actually cheapest after the promotion, what "máy trưng bày" and "hàng dựng" mean,
 * how to check a shop before paying a deposit, and whether the online price is the real price.
 * Machine-translating either page would answer the wrong questions in both languages.
 *
 * ⚠️ NO SHOP IS NAMED AS "UY TÍN NHẤT". The marketplace lists several of these retailers and earns
 * affiliate revenue from some, so a ranking here would be an advertisement with an editorial byline.
 * ⚠️ The "iPhone 18 trên eno.vn" block under the intro (2026-11-26, new-offers-block.tsx) is outside the article, ranks nothing
 * (the lowest listed price per model and its shop) and carries the commission line — see the English pair's header.
 */
/**
 * ⚠️ ONE HOUR, SINCE 2026-11-26, for the "iPhone 18 on eno.vn" block under the intro (new-offers-block.tsx) — the cheapest new
 * Pro, Pro Max and Duo the shops list here. The article itself is static text; the block reads live listings, so without a
 * `revalidate` a page built before the import would never show it. With none listed (or a failed read) the block is absent and
 * the page is the article as it always was.
 */
export const revalidate = 3600

const SLUG = 'mua-iphone-o-dau-uy-tin'

const CONTENT: ArticleContent = {
  eyebrow: 'Cẩm nang mua sắm',
  h1: 'Mua iPhone ở đâu uy tín',
  intro:
    'Mua iPhone mới chính hãng ở Việt Nam an toàn nhất là qua Apple Store trực tuyến (apple.com/vn) hoặc đại lý ủy quyền của Apple: máy mã VN/A, giá đã gồm thuế, bảo hành Apple 1 năm. Mua iPhone cũ thì so giá rao của đúng mẫu và dung lượng, kiểm tra pin, tra số sê-ri trên trang bảo hành của Apple và giữ giấy bảo hành của cửa hàng.',
  canonical: `/${SLUG}`,
  ...guideDates(SLUG),
  image: guideCardPaths(SLUG),
  lang: 'vi',
  alternate: { lang: 'en', href: '/best-place-to-buy-iphone-vietnam' },
  railAfter: 'dia-chi-mua',
  sections: [
    {
      id: 'dia-chi-mua',
      title: 'Đặt mua online hoặc tìm đại lý gần bạn',
      body: (
        <Ul>
          <li><strong>Mua máy cũ.</strong> Làm theo <HereLink href="/kinh-nghiem-mua-iphone-cu">hướng dẫn kiểm tra iPhone cũ</HereLink> để xem pin, lịch sử sửa chữa và Khóa kích hoạt trước khi mua.</li>
          <li><strong>Muốn xem máy tại quầy.</strong> Tra thành phố trên <OfficialLink href="https://locate.apple.com/vn/vi/sales">trang tìm đại lý ủy quyền của Apple</OfficialLink>, rồi gọi chi nhánh hỏi còn đúng màu và dung lượng bạn cần hay không.</li>
          <li><strong>So sánh giá.</strong> Đối chiếu <HereLink href="/iphone-18-vietnam">giá iPhone 17 và 18 cũ theo dung lượng</HereLink>. Mở tin để xem người bán, hỏi tình trạng pin, linh kiện từng thay và thời hạn đổi trả.</li>
        </Ul>
      ),
    },
    {
      id: 'nam-kieu-cua-hang',
      title: 'Năm kiểu cửa hàng và ai hợp với kiểu nào',
      body: (
        <>
          <P>
            <strong>Đại lý ủy quyền của Apple (AAR)</strong> có tên trên trang tra cứu của Apple. Hỏi chi nhánh giá trả thẳng,
            hóa đơn và chính sách đổi máy nếu phát hiện lỗi.
          </P>
          <P>
            <strong>Chuỗi bán lẻ lớn</strong> bày cả hàng VN/A lẫn hàng nhập trên cùng một kệ. Họ giảm
            giá mạnh hơn, chạy trả góp 0%, và nhân viên thường nói thẳng máy nào là loại nào nếu được
            hỏi. Phần lớn người Việt mua ở đây, và giá niêm yết trên web thường đúng là giá phải trả.
          </P>
          <P>
            <strong>Cửa hàng chuyên hàng xách tay</strong> bán máy nhập từ thị trường khác. Hãy hỏi ai
            tiếp nhận bảo hành và ở đâu. Apple có thể giới hạn dịch vụ bảo hành iPhone tại quốc gia
            nơi máy được bán lần đầu theo{' '}
            <OfficialLink href="https://www.apple.com/legal/warranty/products/ios-warranty-rest-of-apac-vietnamese.html">điều khoản bảo hành của Apple</OfficialLink>.
          </P>
          <P>
            <strong>Cửa hàng máy cũ &ndash; thu cũ đổi mới</strong> bán máy đã qua sử dụng phân loại
            theo tình trạng, hay gọi là &ldquo;99%&rdquo; hoặc &ldquo;likenew&rdquo;. Nơi làm ăn tử tế
            sẽ cho kiểm tra thoải mái trước khi thanh toán và bảo hành 1&ndash;6 tháng. Đây là nhóm
            mà việc kiểm tra máy quan trọng nhất.
          </P>
          <P>
            <strong>Người bán cá nhân</strong> &mdash; chính chủ bán lại máy đang dùng, trên các sàn
            rao vặt như chính trang này. Giá thấp nhất, không bảo hành. Mọi thứ phụ thuộc vào việc gặp
            trực tiếp và kiểm tra máy cho kỹ.
          </P>
        </>
      ),
    },
    {
      id: 'tu-vung-can-biet',
      title: 'Ba từ cần hiểu trước khi đọc bất kỳ tin rao nào',
      body: (
        <>
          <P>
            <strong>Máy trưng bày</strong> là máy đã bày ở quầy cho khách trải nghiệm. Vẫn là máy mới,
            chưa qua sử dụng thực tế, nhưng đã kích hoạt hoặc sắp hết một phần thời gian bảo hành, và
            phải rẻ hơn máy nguyên seal một khoản đáng kể.
          </P>
          <P>
            <strong>Hàng dựng</strong> là máy được lắp lại từ linh kiện của nhiều máy khác nhau, đôi
            khi vỏ mới ruột cũ. Đây là thứ cần tránh, và cũng là lý do phần kiểm tra bên dưới tồn tại
            &mdash; máy dựng nhìn bề ngoài rất khó phân biệt.
          </P>
          <P>
            <strong>Máy lock</strong> là máy còn khóa mạng của nhà mạng nước ngoài, phải dùng SIM ghép
            hoặc chỉ chạy được với một nhà mạng. Giá rẻ hơn hẳn và đi kèm phiền phức lâu dài; máy
            quốc tế (<em>quốc tế</em> hoặc <em>QT</em>) thì không.
          </P>
        </>
      ),
    },
    {
      id: 'kiem-tra-tai-quay',
      title: 'Kiểm tra ngay tại quầy, trước khi trả tiền',
      body: (
        <>
          <P>
            Mọi thứ dưới đây làm được trong vài phút và cửa hàng đàng hoàng sẽ không ngăn bạn. Nếu bị
            từ chối, đó chính là câu trả lời.
          </P>
          <Ul>
            <li>
              <strong>Cài đặt › Cài đặt chung › Giới thiệu</strong>: đọc Số hiệu kiểu máy. Đuôi{' '}
              <code>VN/A</code> là máy Apple Việt Nam phân phối; <code>LL/A</code> là Mỹ,{' '}
              <code>ZA/A</code> là Singapore, <code>J/A</code> là Nhật. Cửa hàng không sửa được con số
              này.
            </li>
            <li>
              Đối chiếu IMEI trên máy và trên hộp nếu còn. Dùng số sê-ri trong mục Giới thiệu để{' '}
              <OfficialLink href="https://checkcoverage.apple.com/">tra cứu bảo hành Apple</OfficialLink>.
            </li>
            <li>
              <strong>Tình trạng pin</strong> (Cài đặt › Pin): máy mới phải là 100%. Máy cũ dưới 85%
              nghĩa là sắp phải thay pin, hãy tính khoản đó vào giá.
            </li>
            <li>
              Chụp thử cả camera trước và sau, bật Face ID, cắm sạc, thử loa và cả hai micro. Lỗi Face
              ID là dấu hiệu máy từng bị mở ra.
            </li>
            <li>
              Xác nhận máy đã <strong>đăng xuất iCloud</strong> hoàn toàn. Còn iCloud của người khác
              thì chiếc máy đó không dùng được, và đây là rủi ro lớn nhất khi mua máy cũ.
            </li>
          </Ul>
        </>
      ),
    },
    {
      id: 'gia-va-hoa-don',
      title: 'Giá niêm yết, giá thật và hóa đơn',
      body: (
        <>
          <P>
            Giá trên web của chuỗi lớn thường là giá thật. Giá rẻ bất thường so với mặt bằng cùng
            model, cùng dung lượng gần như luôn có lý do: máy trưng bày, máy đã kích hoạt, dung lượng
            thấp hơn, hoặc gói kèm phụ kiện &ldquo;tặng&rdquo; đã được cộng vào giá máy.
          </P>
          <P>
            Yêu cầu <strong>hóa đơn đỏ</strong> nếu bạn cần cho công ty hoặc muốn giữ bằng chứng mua
            bán đầy đủ &mdash; hóa đơn có mã số thuế của cửa hàng và IMEI của máy. Phiếu viết tay chỉ
            là căn cứ cho bảo hành của chính cửa hàng đó. Đừng đặt cọc giữ máy ở nơi bạn chưa từng
            đến.
          </P>
          <P>
            Giá chính hãng của dòng mới nhất và giá máy cũ đang rao trên sàn có trên{' '}
            <HereLink href="/iphone-18-vietnam">trang giá iPhone 18</HereLink>.
          </P>
        </>
      ),
    },
  ],
  faqs: [
    {
      q: 'Mua iPhone chính hãng ở đâu uy tín?',
      a: 'Qua Apple Store trực tuyến (apple.com/vn, mở từ tháng 5/2023) hoặc đại lý ủy quyền của Apple, tra trên trang tìm đại lý của Apple. Hai kênh này bán iPhone mã VN/A, giá niêm yết đã gồm thuế, kèm bảo hành giới hạn 1 năm của Apple. Apple có thể chỉ bảo hành iPhone tại quốc gia nơi máy được bán lần đầu, nên dùng ở Việt Nam thì máy VN/A là chắc chắn nhất.',
    },
    {
      q: 'Mua iPhone ở đâu rẻ nhất?',
      a: 'Cửa hàng chuyên hàng xách tay thường có giá máy mới thấp nhất, sau đó là các chuỗi lớn trong đợt khuyến mãi. Rẻ nhất vẫn là mua lại từ người bán cá nhân, nhưng không có bảo hành. Chênh lệch so với đại lý ủy quyền thường vài triệu đồng trên máy flagship đời mới.',
    },
    {
      q: 'iPhone VN/A và xách tay khác nhau thế nào?',
      a: 'VN/A là một mã vùng thường gặp ở máy phân phối cho thị trường Việt Nam. Với máy nhập, hãy hỏi nơi bán ban đầu, xem hóa đơn và xác nhận bên tiếp nhận bảo hành. Apple có thể giới hạn dịch vụ iPhone ở quốc gia nơi máy được bán lần đầu.',
    },
    {
      q: 'Làm sao biết máy có phải hàng dựng không?',
      a: 'Kiểm tra số hiệu kiểu máy và IMEI trên máy và hộp nếu còn, thử Face ID, xem tình trạng pin và chụp thử cả hai camera. Máy dựng thường lỗi Face ID, pin báo bất thường hoặc IMEI không khớp vỏ hộp. Mua ở nơi cho kiểm tra thoải mái trước khi trả tiền.',
    },
    {
      q: 'Máy trưng bày có nên mua không?',
      a: 'Có, nếu giá giảm tương xứng. Đó vẫn là máy mới chưa qua sử dụng thực tế, nhưng thường đã kích hoạt nên thời gian bảo hành còn lại ngắn hơn. Hỏi rõ ngày kích hoạt và tính lại giá theo phần bảo hành còn lại.',
    },
    {
      q: 'Mua trả góp 0% có mất thêm phí không?',
      a: 'Thường có: phí chuyển đổi trả góp qua thẻ tín dụng, hoặc phí hồ sơ và bảo hiểm khoản vay nếu vay qua công ty tài chính. Hãy hỏi tổng số tiền phải trả đến hết kỳ, không hỏi lãi suất — con số tổng là thứ so sánh được.',
    },
    {
      q: 'Mua iPhone cũ cần kiểm tra những gì?',
      a: 'Tình trạng pin, iCloud đã đăng xuất, IMEI khớp, Face ID hoạt động, camera và loa bình thường, màn hình không ám hay hở sáng. Nên hẹn gặp ở nơi công cộng có sóng Wi-Fi để kiểm tra đủ trước khi chuyển tiền.',
    },
    {
      q: 'Có cần hóa đơn đỏ không?',
      a: 'Cần nếu bạn thanh toán cho công ty hoặc muốn hoàn thuế VAT khi xuất cảnh. Mua cá nhân thì không bắt buộc, nhưng một cửa hàng từ chối xuất hóa đơn là một thông tin đáng lưu ý về cách họ làm ăn.',
    },
  ],
  related: phoneGuidesIn('vi', SLUG).map((g) => ({ href: `/${g.slug}`, label: g.label, blurb: g.blurb })),
}

export const metadata: Metadata = withShare({
  title: titleWithSite(`Mua iPhone ở đâu? Đại lý ủy quyền và iPhone cũ`, SITE_NAME),
  description:
    'So sánh giá iPhone cũ theo dung lượng, xem cách mua từ cửa hàng đối tác, tìm đại lý ủy quyền và kiểm tra bảo hành trước khi mua.',
  alternates: phoneGuideAlternates(SLUG),
}, { type: 'article' })

export default async function MuaIPhoneODauUyTinPage() {
  // `ledeRow` only WITH rows: an empty one would still move the phone's "On this page" row up under the lede (SeoArticle).
  const [offers, prices] = await Promise.all([newIphoneOffers(), loadIphonePrices().catch(() => null)])
  // Each block only with rows (the price list fails soft: src/lib/iphone-prices.ts); with neither, no ledeRow at all, since an
  // empty one would move the phone's "On this page" row (seo-article.tsx).
  const priced = prices?.rows.length ? prices : null
  if (!offers.length && !priced) return <SeoArticle content={CONTENT} />
  return <SeoArticle content={{ ...CONTENT, ledeRow: <>{offers.length ? <NewIphoneBlock lang="vi" rows={offers} /> : null}{priced ? <IphonePriceList lang="vi" prices={priced} cite="home" /> : null}</> }} />
}

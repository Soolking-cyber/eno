import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import { SITE_NAME } from '@/lib/edition'
import { guideDates } from '@/lib/expat-guides'
import { guideCardPaths } from '@/lib/guide-cards'
import { phoneGuideAlternates, phoneGuidesIn } from '@/lib/phone-guides'
import { HereLink, OfficialLink, P, SeoArticle, Ul, type ArticleContent } from '@/components/marketplace/seo-article'
import { titleWithSite } from '@/lib/meta-description'

/**
 * CLAIMING THE VAT REFUND ON A PHONE — the English half of the pair; the Vietnamese half is
 * /hoan-thue-vat-mua-dien-thoai and is written from scratch, not translated.
 *
 * ⛔ THE TWO HALVES ANSWER DIFFERENT QUESTIONS BECAUSE THE READERS ARE ON OPPOSITE SIDES OF THE
 * ELIGIBILITY LINE. The airport refund is for departing foreign passport holders, so this page is
 * the operational one: who qualifies, the invoice you can only obtain at the till, the order of
 * counters at the terminal, and the threshold that decides whether the queue pays. A Vietnamese
 * reader is, in the ordinary case, NOT eligible — so the Vietnamese page leads by saying so, then
 * covers the two things that reader actually needs: getting the invoice right when buying for a
 * departing relative, and the domestic red-invoice/input-VAT question they were probably really
 * asking. Translating either page would answer the wrong question in both languages.
 *
 * ⚠️ FIGURES ARE HEDGED WHERE THEY ARE HEDGY. The 85/15 split and the 2,000,000 ₫ floor are
 * regulatory and stated flat (re-checked 2026-12-11: Decree 181/2025 Appendix IV; the procedure is Circular 84/2026/TT-BTC since
 * 1 July 2026, electronic, customs at least 30 minutes before departure). ⚠️ THE RATE ON A PHONE IS 8% UNTIL 31 DECEMBER 2026
 * (Decree 174/2025/NĐ-CP's cut covers phones and tablets), 10% after unless extended: re-check this page in January 2027.
 * ⚠️ REVIEWERS FLAG THE 8% AS WRONG (twice on 2026-12-11) from the older decrees (72/2024, 180/2024), whose cut EXCLUDED IT goods,
 * phones among them. Decree 174/2025 dropped that exclusion list: LuatVietnam "Điện thoại di động, máy tính bảng... được giảm thuế
 * GTGT từ 01/7/2025" (luatvietnam.vn/tin-van-ban-moi/dien-thoai-di-dong-may-tinh-bang-duoc-giam-thue-gtgt-tu-01-7-2025-186-102801-article.html)
 * and Thư Viện Pháp Luật agree. Measure against the decree, not against memory; the airport list, counter opening hours and customs practice vary and
 * are described as varying. No handset price appears here — /iphone-18-vietnam carries live figures
 * read from real listings, and a number typed into prose is stale the week after it ships.
 *
 * ⛔ NO SHOP IS NAMED OR RANKED, and no bank is named. The marketplace lists several of these
 * retailers and earns affiliate revenue from some; what the reader needs is which KIND of shop can
 * issue the document, which is also the version that survives a retailer joining or leaving the
 * scheme.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 */
const SLUG = 'vat-refund-phone-vietnam'

/** The page's sources: the list a reader sees at the end and the Article's `citation` in JSON-LD, from one place. */
const SOURCES: NonNullable<ArticleContent['citations']> = [
  { name: 'LuatVietnam: Điều kiện hoàn thuế GTGT cho người nước ngoài khi xuất cảnh (Thông tư 84/2026/TT-BTC, Nghị định 181/2025 Phụ lục IV)', url: 'https://luatvietnam.vn/thue-phi-le-phi/dieu-kien-hoan-thue-gtgt-cho-nguoi-nuoc-ngoai-khi-xuat-canh-565-110422-article.html' },
  { name: 'LuatVietnam (English): Circular No. 84/2026/TT-BTC of the Ministry of Finance on refund of VAT for goods carried out on departure (30 June 2026)', url: 'https://english.luatvietnam.vn/circular-no-84-2026-tt-btc-dated-june-30-2026-of-the-ministry-of-finance-on-refund-of-value-added-tax-for-goods-purchased-in-vietnam-and-carried-alo-439678-doc1.html' },
  { name: 'LuatVietnam: Điện thoại di động, máy tính bảng... được giảm thuế GTGT từ 01/7/2025', url: 'https://luatvietnam.vn/tin-van-ban-moi/dien-thoai-di-dong-may-tinh-bang-duoc-giam-thue-gtgt-tu-01-7-2025-186-102801-article.html' },
  { name: 'Vietnam Chamber of Commerce and Industry (VCCI): Hoàn thuế GTGT theo phương thức điện tử cho người mua hàng tại Việt Nam mang khi xuất cảnh (10/07/2026)', url: 'https://vcci.com.vn/tin-tuc/hoan-thue-gtgt-theo-phuong-thuc-dien-tu-cho-nguoi-mua-hang-tai-viet-nam-mang-khi-xuat-canh' },
  { name: 'Báo Pháp luật Việt Nam: Giảm thuế GTGT từ 10% xuống 8% hết hạn ngày 31/12/2026 (03/12/2026)', url: 'https://baophapluat.vn/giam-thue-gtgt-tu-10-xuong-8-het-han-ngay-31-12-2026-luu-y-6-nhom-loai-tru-va-quy-tac-xuat-hoa-don.html' },
]

const CONTENT: ArticleContent = {
  eyebrow: 'Buying guide',
  h1: 'Claiming the VAT refund on a phone bought in Vietnam',
  intro:
    'Vietnam refunds most of the VAT on goods a foreign passport holder carries out of the country — on a phone, 8% until 31 December 2026, then 10% unless the cut is extended — and claiming it on a phone is about as easy as it gets: high value, a serial number on the invoice, small enough for hand luggage. The scheme works. It is also narrower than people assume, and both of the usual reasons a claim fails happen long before the airport.',
  canonical: `/${SLUG}`,
  citations: SOURCES,
  ...guideDates(SLUG),
  image: guideCardPaths(SLUG),
  lang: 'en',
  alternate: { lang: 'vi', href: '/hoan-thue-vat-mua-dien-thoai' },
  sections: [
    {
      id: 'who-qualifies',
      title: 'Who qualifies, and what the refund is actually worth',
      body: (
        <>
          <P>
            You qualify if you hold a passport issued by another country and you both entered and
            will leave Vietnam on it. Living here does not disqualify you &mdash; foreigners on a
            work permit and a residence card claim on exactly the same terms as someone here for a
            fortnight, because the passport is what the scheme looks at. Overseas Vietnamese
            travelling on a foreign passport qualify too. Vietnamese citizens travelling on a
            Vietnamese passport do not qualify at all, and nor do crew working the flight they leave
            on.
          </P>
          <P>
            You also have to depart through a port that runs the scheme. In practice that means the
            large international airports &mdash; Tân Sơn Nhất, Nội Bài and Đà Nẵng are the ones most
            people use, with a handful of other airports and seaports on the list. The list is set
            centrally and has been extended over the years, so confirm your own departure point
            rather than assuming. Crossing overland into Cambodia or Laos, there is nothing to claim.
          </P>
          <P>
            Now the part that surprises people: <strong>what lands in your hand is well below the VAT
            rate</strong>, for three reasons. First, until 31 December 2026 a phone carries 8% VAT, not
            the usual 10%: a temporary cut (Decree 174/2025/NĐ-CP) that covers phones and tablets, back
            to 10% from 1 January 2027 unless it is extended. Second, the tax is charged on the pre-tax
            price, so as a share of the price you actually paid it is 8/108, about 7.4% &mdash; at 10%,
            one eleventh, roughly 9%. Third, you receive 85% of that tax; the remaining 15% is the
            service fee of the commercial bank operating the refund counter. Net, budget for about 6.3%
            of the figure on the till receipt through 2026, and about 7.7% at 10%. On a current flagship that is still a real sum, which is what the
            worth-it section below is about.
          </P>
        </>
      ),
    },
    {
      id: 'the-invoice',
      title: 'The invoice you can only get at the till',
      body: (
        <>
          <P>
            The whole claim rests on one document, and it is issued at the moment you pay or not at
            all. It is not the ordinary receipt and it is not quite the ordinary red invoice either:
            it is a <strong>combined VAT invoice and refund declaration</strong> &mdash; hóa đơn kiêm
            tờ khai hoàn thuế &mdash; carrying your name and passport number exactly as printed in
            the passport, alongside the handset&rsquo;s model and IMEI or serial number. A shop that
            is not registered in the refund programme cannot produce one, however willing the staff
            are. Since 1 July 2026 (Circular 84/2026/TT-BTC, which replaced the 2014 and 2019
            circulars) the shop issues it as an e-invoice and sends it to the customs refund system;
            the invoice it prints for you from that system is the one you show at the airport.
          </P>
          <P>
            So take the physical passport to the shop. Not a photo of it, not a residence card, not a
            photocopy: the assistant is transcribing an identity document and most will decline
            anything else. The name on the invoice must be the person who will walk the phone through
            customs, so if a friend or a colleague is paying, the invoice is still yours.
          </P>
          <P>
            Which shops are registered? Broadly, the authorised resellers and the large retail chains
            in the central districts of the big cities, plus the outlets inside the terminals.
            Specialist import shops selling xách tay stock usually are not, and a private seller
            never is. Ask before you choose the handset rather than after &mdash; the question is
            whether the shop issues the VAT refund invoice for foreigners, and it is an entirely
            ordinary thing to ask. Our guide to{' '}
            <HereLink href="/best-place-to-buy-iphone-vietnam">the five kinds of phone shop</HereLink>{' '}
            explains which is which, and{' '}
            <HereLink href="/chinh-hang-vs-xach-tay-vietnam">the chính hãng versus xách tay split</HereLink>{' '}
            covers why the cheapest shop is usually the one that cannot help you here.
          </P>
          <P>Before you leave the counter, check the document against this list:</P>
          <Ul>
            <li>Your name spelled exactly as in the passport, including the order of the names.</li>
            <li>Your passport number, transcribed correctly &mdash; a single wrong character voids it.</li>
            <li>The purchase date. It must fall within 60 days of the day you depart.</li>
            <li>The model and the IMEI or serial, matching the handset and the box.</li>
            <li>The shop&rsquo;s name and tax code.</li>
            <li>That you are holding the invoice the shop printed for you, not a photocopy. Do not count on a photo of it at the airport.</li>
          </Ul>
        </>
      ),
    },
    {
      id: 'airport-process',
      title: 'At the airport: the order of the counters matters',
      body: (
        <>
          <P>
            The single most common operational mistake is doing this in the wrong order. Do the customs
            inspection <strong>before you check in a bag</strong>, because customs has to be able to see
            the goods &mdash; once the bag is on the belt, nobody can &mdash; and since 1 July 2026 they
            must see them no later than 30 minutes before departure. Then you check in, clear security
            and immigration, and collect the money airside.
          </P>
          <Ul>
            <li>
              Arrive early. Half an hour to forty-five minutes on top of your normal buffer is a
              sensible allowance, and more again in the evening departure peak.
            </li>
            <li>
              Find the customs VAT refund desk: at the big airports it has been in the check-in hall,
              before the airline counters, so follow the signs. Present the
              printed invoice the shop gave you, your passport, your boarding document or booking, and the phone
              itself. Keep it in the box if you still have the box.
            </li>
            <li>
              Customs verifies and stamps the declaration. They may ask to see the handset; this is
              routine, not suspicion, and it is why the phone must be in your cabin bag rather than
              your checked luggage.
            </li>
            <li>Check in as normal, then clear security and immigration.</li>
            <li>
              Find the bank&rsquo;s refund counter in the restricted area, past immigration. Hand over
              the stamped declaration and collect the cash.
            </li>
          </Ul>
          <P>
            Two practical notes. The refund is paid in đồng; the counter can often convert it, usually
            at a rate you would not accept anywhere else, so taking đồng and spending it airside is
            frequently the better call. And these counters do not all keep 24-hour hours &mdash; on a
            very early or very late departure, it is worth confirming rather than discovering it at
            05:00 with a stamped form and nowhere to present it.
          </P>
        </>
      ),
    },
    {
      id: 'is-it-worth-it',
      title: 'The threshold, and whether the queue is worth it',
      body: (
        <>
          <P>
            The legal floor is <strong>2,000,000 ₫ of goods from one shop on one day</strong>. Two
            details in that sentence do most of the work. Purchases at the same shop on the same day
            can be added together to reach it, so a handset plus a case and a charger on one invoice
            all count. Invoices from <em>different</em> shops cannot be combined, however much you
            spent in total &mdash; three shops at 1,500,000 ₫ each is three failed claims, not one
            good one.
          </P>
          <P>
            At the floor itself the economics are marginal: a claim on exactly 2,000,000 ₫ returns
            somewhere around 125,000 ₫ through 2026 (about 155,000 ₫ at 10%), against forty-five minutes and two queues. The argument for
            doing it is that the refund scales with the purchase and the queue does not. On a
            mid-range handset it is a decent meal; on a current flagship it is a meaningful fraction
            of an accessory budget, and it costs the same three-quarters of an hour either way. Apple Vietnam&rsquo;s prices for the current iPhones are on{' '}
            <HereLink href="/iphone-18-vietnam">the iPhone 18 price page</HereLink> (the largest model&rsquo;s on{' '}
            <HereLink href="/iphone-18-pro-max-vietnam">the iPhone 18 Pro Max page</HereLink>), if you want to work
            the arithmetic against your own departure.
          </P>
          <P>
            If you are buying accessories anyway, buy them at the same shop on the same day and put
            them on the same invoice &mdash; it is the one free way to make a marginal claim
            worthwhile. Our{' '}
            <HereLink href="/phone-accessories-vietnam">accessories guide</HereLink> covers what is
            worth buying here rather than at home.
          </P>
        </>
      ),
    },
    {
      id: 'what-disqualifies',
      title: 'What disqualifies a claim',
      body: (
        <>
          <P>
            Almost every rejected claim is one of these, and almost all of them are decided before
            the traveller reaches the terminal:
          </P>
          <Ul>
            <li>
              <strong>The phone is in the checked bag.</strong> Far and away the most common failure.
              Customs cannot inspect what has gone through bag drop, and there is no recovering it.
            </li>
            <li>
              <strong>The shop was never registered in the scheme.</strong> An ordinary red invoice,
              however correct, is not the combined refund declaration, and it cannot be upgraded into
              one afterwards.
            </li>
            <li>
              <strong>The invoice is in the wrong name</strong>, or the passport number is mistyped,
              or the name does not match the passport character for character.
            </li>
            <li>
              <strong>The purchase is older than 60 days</strong> counted back from your departure
              date.
            </li>
            <li>
              <strong>You are under the floor at that shop</strong>, or you are trying to reach it by
              adding up invoices from several shops.
            </li>
            <li>
              <strong>You are leaving overland</strong>, or through a port that does not operate the
              scheme.
            </li>
            <li>
              <strong>You do not have the printed invoice with you.</strong> Keep the invoice the shop
              prints for you flat, dry and out of the bag that gets checked.
            </li>
            <li>
              <strong>You bought second-hand from a private seller.</strong> There is no VAT invoice
              in that transaction to refund against; see{' '}
              <HereLink href="/buying-a-used-iphone-vietnam">the used-iPhone guide</HereLink> for what
              you do get instead.
            </li>
          </Ul>
          <P>
            None of this is exotic. It reduces to three habits: buy at a registered shop, hand over
            the passport at the till, and keep the phone and the paperwork in your cabin bag. Do
            those and the claim is a queue, not a gamble.
          </P>
        </>
      ),
    },
    {
      id: 'sources',
      title: 'Sources',
      body: (
        <Ul>
          {SOURCES.map((c) => <li key={c.url}><OfficialLink href={c.url}>{c.name}</OfficialLink></li>)}
        </Ul>
      ),
    },
  ],
  faqs: [
    {
      q: 'Can I get a VAT refund on a phone bought in Vietnam?',
      a: 'Yes, if you hold a foreign passport, entered and leave Vietnam on it, bought the phone within 60 days of departure at a shop registered in the refund programme, spent at least 2,000,000 ₫ at that shop on that day, and carry the handset in your hand luggage when you depart through an airport that operates the scheme.',
    },
    {
      q: 'How much do you actually get back from the VAT refund in Vietnam?',
      a: 'Less than the VAT rate. Until 31 December 2026 a phone carries 8% VAT (10% from 2027 unless the cut is extended). VAT is charged on the pre-tax price, so the tax is about 7.4% of what you paid (about 9% at 10%), and you receive 85% of that — the other 15% is the service fee of the bank running the counter. Expect about 6.3% of the price on the receipt through 2026, and about 7.7% at 10%.',
    },
    {
      q: 'What is the minimum spend for a VAT refund in Vietnam?',
      a: '2,000,000 ₫ of goods from a single registered shop on a single day. Invoices from the same shop on the same day can be added together; invoices from different shops cannot be combined to reach the threshold.',
    },
    {
      q: 'Do I do the VAT refund before or after check-in?',
      a: 'Before you check in a bag. Customs must see the goods, since 1 July 2026 no later than 30 minutes before departure, and nobody can once your bag is on the belt. You get the declaration stamped first, then check in, then collect the cash at the bank counter after immigration.',
    },
    {
      q: 'Can I claim the VAT refund if I live in Vietnam?',
      a: 'Yes. A work permit or a residence card does not disqualify you — the scheme looks at your passport, not your residency. If you entered and leave on a foreign passport you claim on the same terms as a short-stay visitor.',
    },
    {
      q: 'Can I put the phone in my checked luggage and still claim?',
      a: 'No, and this is the most common reason claims fail. Customs must be able to inspect the goods, and nobody can once the bag is checked. Keep the handset, the box and the shop’s printed invoice in your cabin bag.',
    },
    {
      q: 'Which shops in Vietnam issue VAT refund invoices for foreigners?',
      a: 'Shops registered in the programme — in practice the authorised resellers and the large retail chains in central districts of the big cities, plus airport outlets. They display a VAT refund sign. Import specialists selling xách tay stock usually are not registered, and a private seller never is. Ask before you choose the handset.',
    },
  ],
  related: phoneGuidesIn('en', SLUG).map((g) => ({ href: `/${g.slug}`, label: g.label, blurb: g.blurb })),
}

export const metadata: Metadata = withShare({
  title: titleWithSite(`VAT refund on a phone in Vietnam — who qualifies and how to claim`, SITE_NAME),
  description:
    'How the Vietnamese airport VAT refund works on a phone: who qualifies, the combined invoice you can only get at the till, the customs desk before you check in a bag, the 2,000,000 ₫ threshold, and what disqualifies a claim.',
  alternates: phoneGuideAlternates(SLUG),
}, { type: 'article' })

export default function VatRefundPhoneVietnamPage() {
  return <SeoArticle content={CONTENT} />
}

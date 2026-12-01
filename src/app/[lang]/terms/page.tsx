/**
 * ⚠️ KEEP `revalidate`, INSIDE A NOTICE WINDOW AND OUT OF ONE.
 *
 * It was added because the page rendered a clock-derived value and, with no revalidate, Next baked
 * that value into on-disk HTML that would have outlived it. During a notice window (an amendment that has
 * one — versions 3, 4, 5 and 6 had none: immediate, owner 2026-10-07, 2026-11-25 and 2026-11-29, and 2026-12-01) it renders one again: the version headlined and the "not yet in force" line read the clock
 * (tosVersionInForce), and revalidate is what carries the prerendered HTML past the in-force instant — at
 * most an hour late, toward the old version. Outside a window nothing here is time-dependent — but this is
 * a LEGAL page, and the class of bug is the one src/lib/edition.ts records twice over: /regulations once shipped
 * "PayPal" and "e-Visa" welded into prerendered HTML that no runtime gate could reach. An hour of
 * staleness costs nothing; re-adding this line after someone reintroduces a dynamic value costs a
 * silent wrong page.
 */
export const revalidate = 3600

import { IS_MARKETPLACE, IS_SERVICES, SITE_NAME } from '@/lib/edition'
import type { Metadata } from 'next'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import { withShare } from '@/lib/site-identity'
import { Tr } from '@/context/language-context'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { LinkifiedTr } from '@/components/marketplace/linkified-tr'
import { linkifyLegal } from '@/components/marketplace/legal-linkify'
import { Bilingual } from '@/components/marketplace/bilingual'
import { LegalLanguageNote } from '@/components/legal/legal-language-note'
import { COMPANY, OPERATOR_REGISTERED, TOS_PREVIOUS_VERSION, TOS_VERSION, tosVersionInForce } from '@/lib/site-legal'
import { TERMS_SERVICES_COPY } from '@/lib/terms-services-copy'
import { AMENDED, LEGAL_AMENDMENT } from '@/lib/compliance/legal-amendment'
import { TERMS_V2_SUPERSEDED, TERMS_V3_SUPERSEDED, TERMS_V4_SUPERSEDED, V1, V1_PATHS, V1_SUPERSEDED, V2, V2_PATHS, V3, V3_PATHS, V4, V4_PATHS, V5, V5_PATHS, archivedPath } from '@/lib/compliance/legal-archive'

// ── Terms of Service — ONE file, rendered by BOTH deployments ───────────────────────────
// eno.vn is a licensed sàn TMĐT classifieds marketplace. eno.forum is the same marketplace plus
// e-visa services SOLD BY a licensed third-party partner, with eno as the intermediary. The legal
// substance that differs between them is not decoration, so it is not written inline here:
//
//   · the words live in `@/lib/terms-services-copy`, which next.config.ts aliases to an inert stub
//     on a marketplace build — that is what keeps the vocabulary out of eno.vn's artifact;
//   · the render is additionally gated on IS_SERVICES — that is what keeps it off the screen.
//
// ⚠️ BOTH, ALWAYS. A gate leaves the strings in the bundle; an alias without a gate would render
// empty headings. See src/lib/edition.ts for the measurement behind that split.
//
// ⚠️ NO COMPANY NAME, LICENCE NUMBER OR REGISTRATION NUMBER IS EVER TYPED INTO THIS FILE. The
// operator comes from COMPANY (src/lib/site-legal.ts) and the e-visa partner from VISA_PROVIDER
// (src/lib/visa-provider.ts). A number typed into a page is a legal defect no lint can see.
//
// ⚠️ SECTION IDS ARE SEMANTIC, NOT POSITIONAL. They were `s0…s9`, which meant `#s7` pointed at a
// different section on each edition (the services build inserts two sections in the middle) and
// would silently re-point again on the next edit. Anchors in these pages get quoted in emails and
// in complaint threads; they have to keep meaning the same thing.
//
// ⚠️ CURATED VIETNAMESE, RENDERED ON THE SERVER (2026-10-01). Law 122/2025 Art 11.2 requires the
// platform's published terms in Vietnamese, and Vietnamese readers used to get the English body under
// a note declaring the ENGLISH authoritative. Each paragraph is now an {en, vi} pair like
// /regulations: the `vi` variant renders the curated text straight into the server HTML; `en` and the
// nine machine-translated languages keep <LinkifiedTr> over the English. Which language governs is
// LegalLanguageNote's job (LEGAL_VI_APPROVED) — never a sentence typed here.
// ⚠️ THE SERVICES-ONLY PARAGRAPHS STAY ENGLISH-ONLY ({ en } with no vi): they come from the aliased
// module above, which deliberately carries no Vietnamese (see its header), so on eno.forum's `vi`
// variant they still go through the translation layer.
//
// ⛔ SHIPPED WITH (version 2, 2026-10-01): W-C (the "Ad" marker + commission note the `linked` and `fees`
// sections promise, and the "Linked shop" chip `trust` names) and the officialPartner DB flip (+ importers
// that stop creating badged storefronts). Version 2 was an IMMEDIATE amendment — in force from its
// publication day, 01/10/2026, with no notice window and no announcement (owner, 2026-10-01); its text is
// archived at /terms/v2 (src/app/[lang]/terms/v2/page.tsx).
//
// ⛔ VERSION 3 (App Store Guideline 1.2, decision D8 in docs/ios-appstore-release.md): the
// zero-tolerance paragraph in `conduct`, the 24-hour review in `complaints`, the exception in
// `termination`, and its note in `changes`. It reached users IMMEDIATELY — the owner's decision,
// 2026-10-07: published AND in force 07/10/2026, no window, no strip, no bell notice; its change note prints
// one date (V3_NOTE below), a literal since version 4 re-used LEGAL_AMENDMENT. Its text is archived at /terms/v3.
//
// ⛔ VERSION 4 (owner, 2026-11-25 — the renters' free availability check was removed from the product, b6750b930): the
// `linked` section no longer offers to check whether a linked rental is still available, and its note is in `changes`.
// It reached users IMMEDIATELY — the owner's decision, 2026-11-25: "update legal pages no need to warn users": published
// AND in force 25/11/2026, no window, no strip, no bell notice; its change note prints one date (V4_NOTE below), a literal
// since version 5 re-used LEGAL_AMENDMENT. Its text is archived at /terms/v4.
//
// ⛔ VERSION 5 (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our
// internal tool reach app"): the `related` section — AFFILIATION (src/lib/site-legal.ts), the paragraph naming eno.vn and
// eno.forum as related websites in the same brand family — is gone, and its note is in `changes`. It reached users
// IMMEDIATELY — the owner's decision, 2026-11-29 (asked, "Immediately (Recommended)"): published AND in force 29/11/2026, no
// window, no strip, no bell notice; its change note prints one date (V5_NOTE below), a literal since version 6 re-used
// LEGAL_AMENDMENT. Its text is archived at /terms/v5.
//
// ⛔ THIS IS VERSION 6 (2026-12-01 — the operator's own "Buy now" service, src/lib/checkout/*): the `platform` section's "we
// take no payment from you for anything listed" gets a "Buy now" order as its one exception, and the `fees` section says
// the order's price is the only money a user ever pays us — both on eno.vn ONLY (IS_MARKETPLACE: "Buy now" is a marketplace
// feature, like the Quy chế's version 12 in the same deploy), and its note is the last of `changes` (V6_NOTE below).
// It reaches users IMMEDIATELY, like versions 2 to 5 (the owner's final word on THIS amendment's timing is pending —
// legal-amendment.ts): TOS_VERSION '6' (src/lib/site-legal.ts) and LEGAL_AMENDMENT published AND in force 01/12/2026, no
// window, no strip, no bell notice; the change note prints one date. The two-date variant (an amendment with a window) is
// kept and tested on a fixture.
// ⛔ DEPLOY IT ONLY WITH THE `ugc-safety` REVIEW GATE ON — in the same deploy that switches it on, or a later
// one, in BOTH env files (eno-vn.env, eno-forum.env: this page renders on both editions). The severe-term
// filter, Report on reviews and help-centre comments, and blocking — all promised in `conduct` — exist only
// with that gate on (src/lib/app-review-gates.ts); without it the paragraph is false the day it is published.

const METADATA: Metadata = withShare({
  // The h1's words exactly (it carries the site's name since Seobility, 2026-11-23 — the title and the h1 stay identical), the
  // name last: a title that opens on the domain is a "critical" there.
  title: `Terms of Service for ${SITE_NAME}`,
  // ≤150 characters (Seobility, 2026-11-23: over the ~1000 px a result shows).
  description: `The terms for using ${SITE_NAME}: accounts, posted and linked listings, our role as an intermediary, fees, liability, complaints and governing law.`,
  alternates: { canonical: '/terms' },
})
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, { title: `Điều khoản dịch vụ ${SITE_NAME}` })
}

/** One paragraph. `vi` absent = English source only (the services-edition copy). */
type Para = { en: string; vi?: string }
// `rail` / `railVi` (2026-11-06 audit): a shorter contents label where the heading ran past one line of the rail (210px then, 240px now);
// the section heading itself keeps its full title. Navigation chrome, not the Terms' text.
type Section = { id: string; title: string; titleVi?: string; rail?: string; railVi?: string; paras: Para[] }

const en = (p: string): Para => ({ en: p })

// ⚠️ THE OPERATOR SENTENCE FORKS ON `OPERATOR_REGISTERED`, WHICH IS NOT A FORMALITY. "Operated by X,
// business registration no. Y" is a false statement on an edition whose operator is not incorporated
// (eno.forum today), and the placeholder text ("đang cập nhật" in a field labelled "registration
// no.") does not read as a disclaimer to anyone.
const operatorPara: Para = OPERATOR_REGISTERED
  ? {
      en: `These Terms govern your use of ${SITE_NAME}, an online classifieds marketplace operated by ${COMPANY.name} (${COMPANY.nameEn}), business registration no. ${COMPANY.erc}, issued by ${COMPANY.ercAuthority} on ${COMPANY.ercIssued}, head office ${COMPANY.address}.`,
      vi: `Điều khoản dịch vụ này điều chỉnh việc bạn sử dụng ${SITE_NAME} — chợ rao vặt trực tuyến do ${COMPANY.name} (${COMPANY.nameEn}) vận hành, Giấy chứng nhận đăng ký doanh nghiệp số ${COMPANY.erc} do ${COMPANY.ercAuthority} cấp ngày ${COMPANY.ercIssued}, trụ sở chính tại ${COMPANY.address}.`,
    }
  : {
      en: `These Terms govern your use of ${SITE_NAME}, an online classifieds marketplace for people living in, moving to and visiting Vietnam. They are an agreement between you and the operator of ${SITE_NAME}. The operating company is currently being registered in Vietnam; its registered name, business registration number and head-office address will be published here and in the Operating Regulations as soon as the certificate is issued.`,
      vi: `Điều khoản dịch vụ này điều chỉnh việc bạn sử dụng ${SITE_NAME} — chợ rao vặt trực tuyến dành cho người đang sinh sống, chuẩn bị chuyển đến hoặc đến thăm Việt Nam — và là thoả thuận giữa bạn với đơn vị vận hành ${SITE_NAME}. Công ty vận hành hiện đang làm thủ tục đăng ký thành lập tại Việt Nam; tên đăng ký, số giấy chứng nhận đăng ký doanh nghiệp và địa chỉ trụ sở chính sẽ được công bố tại đây và trong Quy chế hoạt động ngay khi giấy chứng nhận được cấp.`,
    }

// ── VERSION 3's CHANGE NOTE — kept as history, word for word what version 3 printed (/terms/v3) ──────────────
// ⚠️ EVERY EDIT VERSION 3 MADE IS LISTED — `conduct`'s new paragraph, `complaints`' 24 hours, `termination`'s
// exception — and nothing else changed (diff /terms/v3 against /terms/v2).
// ⚠️ ITS DATE IS TERMS_V2_SUPERSEDED (src/lib/compliance/legal-archive.ts), A LITERAL 07/10/2026 — no longer
// LEGAL_AMENDMENT, which moved on to version 4 and would re-date version 3's edits. ONE date: version 3 was published
// and took effect the same day (immediate — owner, 2026-10-07).
const V3_CHANGES = {
  en: 'a zero-tolerance rule for objectionable content and abusive users added to the posting rules — what may not be posted, sent or shared, severe terms filtered before they are posted, the Report control on reviews and help-centre comments, and blocking other users; reports of objectionable content or abusive users reviewed within 24 hours, other reports still acknowledged within 3 working days; and objectionable content and abuse of other users made an exception to the chance to put a breach right before suspension or termination',
  vi: 'bổ sung vào mục Quy tắc đăng tin và ứng xử nguyên tắc không khoan nhượng với nội dung phản cảm và người dùng có hành vi lạm dụng — những nội dung không được đăng, gửi hoặc chia sẻ, việc lọc các từ ngữ nghiêm trọng trước khi nội dung được đăng, nút Báo cáo trên đánh giá và bình luận trong Trung tâm trợ giúp, và việc chặn người dùng khác; báo cáo về nội dung phản cảm hoặc người dùng có hành vi lạm dụng được xem xét trong vòng 24 giờ, các báo cáo khác vẫn được xác nhận đã tiếp nhận trong vòng 3 ngày làm việc; và nội dung phản cảm, hành vi lạm dụng người dùng khác trở thành ngoại lệ, không được dành cơ hội khắc phục trước khi bị tạm khoá hoặc chấm dứt quyền truy cập',
}
const V3_NOTE: Para = {
  en: `Changes in force from ${TERMS_V2_SUPERSEDED.inForceEn}: ${V3_CHANGES.en}. The previous wording (version ${V2}) is published at ${V2_PATHS.terms}.`,
  vi: `Các thay đổi có hiệu lực từ ngày ${TERMS_V2_SUPERSEDED.inForceVi}: ${V3_CHANGES.vi}. Nội dung trước sửa đổi (phiên bản ${V2}) được lưu tại ${V2_PATHS.terms}.`,
}

// ── VERSION 4's CHANGE NOTE — kept as history, word for word what version 4 printed (/terms/v4) ──────────────
// ⚠️ EVERY EDIT VERSION 4 MADE IS LISTED — the `linked` section's availability-check paragraph, removed whole — and
// nothing else changed (diff /terms/v4 against /terms/v3).
// ⚠️ ITS DATE IS TERMS_V3_SUPERSEDED (src/lib/compliance/legal-archive.ts), A LITERAL 25/11/2026 — no longer
// LEGAL_AMENDMENT, which moved on to version 5 and would re-date version 4's edit. ONE date: version 4 was published and
// took effect the same day (immediate — owner, 2026-11-25).
// "5" is the limit version 3 printed (RENTAL_CHECK_MAX_ITEMS then): history, typed as it was.
const V4_CHANGES = {
  en: 'the offer to check, free of charge, whether a linked rental is still available (up to 5 rentals per request) removed from the section on linked listings, together with the sentence that this help did not make us the landlord, the agent or a party to the rental — we no longer offer that check',
  vi: 'bỏ khỏi mục Tin đăng liên kết việc chúng tôi nhận kiểm tra miễn phí xem tin cho thuê liên kết còn trống hay không (tối đa 5 tin mỗi lần), cùng câu nêu rằng việc hỗ trợ này không khiến chúng tôi trở thành chủ nhà, bên môi giới hay một bên của hợp đồng thuê — chúng tôi không còn cung cấp việc kiểm tra này',
}
const V4_NOTE: Para = {
  en: `Changes in force from ${TERMS_V3_SUPERSEDED.inForceEn}: ${V4_CHANGES.en}. The previous wording (version ${V3}) is published at ${V3_PATHS.terms}.`,
  vi: `Các thay đổi có hiệu lực từ ngày ${TERMS_V3_SUPERSEDED.inForceVi}: ${V4_CHANGES.vi}. Nội dung trước sửa đổi (phiên bản ${V3}) được lưu tại ${V3_PATHS.terms}.`,
}

// ── VERSION 5's CHANGE NOTE — kept as history, word for word what version 5 printed (/terms/v5) ──────────────
// ⚠️ EVERY EDIT VERSION 5 MADE IS LISTED — the `related` section, removed whole (its one paragraph was AFFILIATION) — and
// nothing else changed (diff /terms/v5 against /terms/v4).
// ⛔ IT NAMES NO DOMAIN: the owner's word is "no more eno.forum" on eno.vn, and this note is part of the live page. The
// removed wording, the domain included, is one tap away at /terms/v4.
// ⚠️ ITS DATE IS TERMS_V4_SUPERSEDED (src/lib/compliance/legal-archive.ts), A LITERAL 29/11/2026 — no longer
// LEGAL_AMENDMENT, which moved on to version 6 and would re-date version 5's edit. ONE date: version 5 was published and
// took effect the same day (immediate — owner, 2026-11-29).
const V5_CHANGES = {
  en: 'the section on related sites, which named another website as a related site in the same ENO brand family, removed — that website is no longer a public sister site of ours',
  vi: 'bỏ mục Các website liên quan, vốn nêu một website khác là website liên kết cùng thuộc nhóm thương hiệu ENO — website đó không còn là website công khai liên kết với chúng tôi',
}
const V5_NOTE: Para = {
  en: `Changes in force from ${TERMS_V4_SUPERSEDED.inForceEn}: ${V5_CHANGES.en}. The previous wording (version ${V4}) is published at ${V4_PATHS.terms}.`,
  vi: `Các thay đổi có hiệu lực từ ngày ${TERMS_V4_SUPERSEDED.inForceVi}: ${V5_CHANGES.vi}. Nội dung trước sửa đổi (phiên bản ${V4}) được lưu tại ${V4_PATHS.terms}.`,
}

// ── VERSION 6's CHANGE NOTE — the last entry of `changes` (the notes are a log: newest last) ──────────────
// ⚠️ EVERY EDIT VERSION 6 MAKES IS LISTED — the `platform` section's "Buy now" exception and the `fees` section's first
// paragraph — and nothing else changed (diff the body against /terms/v5). Its dates are LEGAL_AMENDMENT's, typed once in
// src/lib/compliance/legal-amendment.ts, so nothing here goes stale in HTML.
// ⛔ eno.vn ONLY, LIKE THE EDITS (IS_MARKETPLACE): on eno.forum the text did not change, and its note says so.
// ⚠️ TWO DATES WITH A NOTICE WINDOW (the default), ONE DATE IF IT IS IMMEDIATE (as for version 6): the record's flag picks,
// so that choice needs no edit here.
// ⚠️ THE PREVIOUS WORDING IS LINKED (2026-10-01 review): during a window it is the text in force, and everyone who
// accepted before the in-force instant is stamped version 5 — /terms/v5, permanently.
const V6_CHANGES = IS_MARKETPLACE
  ? {
      en: 'the operator’s own “Buy now” service added: the section on our role as an intermediary says that we take no payment from you for anything listed except a “Buy now” order, where we buy a partner shop’s goods on your behalf as the Operating Regulations (Article 3) set out, and that article governs such an order over anything in these Terms that says otherwise (it previously said that we take no payment from you for anything listed, with no exception); and the section on fees says that the only money you ever pay us is the price of a “Buy now” order, by bank transfer to our company’s account on that order’s own page, which we use to buy the goods for you or refund in full (it previously said that we hold no money at any point)',
      vi: 'bổ sung dịch vụ “Mua ngay” của đơn vị vận hành: mục về vai trò trung gian nêu rằng chúng tôi không thu tiền của bạn cho bất kỳ món hàng nào được rao, trừ đơn “Mua ngay”, khi chúng tôi mua hàng hoá của cửa hàng đối tác thay cho bạn theo Điều 3 Quy chế hoạt động, và Điều 3 được ưu tiên áp dụng cho đơn này so với mọi nội dung khác của Điều khoản này (trước đây ghi là chúng tôi không thu tiền của bạn cho bất kỳ món hàng nào được rao, không có ngoại lệ); và mục Phí nêu rằng khoản tiền duy nhất bạn trả cho chúng tôi là giá của đơn “Mua ngay”, bằng chuyển khoản vào tài khoản của công ty chúng tôi trên chính trang của đơn hàng đó, để chúng tôi mua hàng cho bạn hoặc hoàn lại toàn bộ (trước đây ghi là chúng tôi không giữ tiền của ai vào bất kỳ thời điểm nào)',
    }
  : {
      en: `no change to the text at ${SITE_NAME}`,
      vi: `nội dung tại ${SITE_NAME} không thay đổi`,
    }
const V6_NOTE: Para = LEGAL_AMENDMENT.immediate
  ? {
      en: `Changes in force from ${AMENDED.inForceEn}: ${V6_CHANGES.en}. The previous wording (version ${V5}) is published at ${V5_PATHS.terms}.`,
      vi: `Các thay đổi có hiệu lực từ ngày ${AMENDED.inForceVi}: ${V6_CHANGES.vi}. Nội dung trước sửa đổi (phiên bản ${V5}) được lưu tại ${V5_PATHS.terms}.`,
    }
  : {
      en: `Changes published on ${AMENDED.publishedEn}, in force from ${AMENDED.inForceEn}: ${V6_CHANGES.en}. Until ${AMENDED.inForceEn} the previous wording (version ${V5}) applies; it is published at ${V5_PATHS.terms}.`,
      vi: `Các thay đổi công bố ngày ${AMENDED.publishedVi}, có hiệu lực từ ngày ${AMENDED.inForceVi}: ${V6_CHANGES.vi}. Trước ngày ${AMENDED.inForceVi}, nội dung trước sửa đổi (phiên bản ${V5}) vẫn được áp dụng và được đăng tại ${V5_PATHS.terms}.`,
    }

const sections: Section[] = [
  {
    id: 'acceptance',
    title: 'Acceptance and what these Terms cover',
    titleVi: 'Chấp nhận Điều khoản và phạm vi áp dụng',
    rail: 'Acceptance and scope',
    railVi: 'Chấp nhận và phạm vi',
    paras: [
      operatorPara,
      {
        en: `By accessing or using ${SITE_NAME} you agree to these Terms, to the Operating Regulations published at /regulations and to the Privacy Policy published at /privacy, both of which form part of them. If you do not agree, please do not use the service.`,
        vi: `Khi truy cập hoặc sử dụng ${SITE_NAME}, bạn đồng ý với Điều khoản này cùng Quy chế hoạt động công bố tại /regulations và Chính sách bảo vệ dữ liệu cá nhân công bố tại /privacy — hai văn bản này là một phần của Điều khoản. Nếu không đồng ý, vui lòng không sử dụng dịch vụ.`,
      },
      {
        en: `The version of these Terms in force is shown at the top of this page. When you confirm acceptance in the app, that version and the date are recorded against your account, so that either side can tell later which terms applied at the time.`,
        vi: `Phiên bản Điều khoản đang có hiệu lực được ghi ở đầu trang này. Khi bạn xác nhận chấp nhận trong ứng dụng, số phiên bản và ngày chấp nhận được lưu vào tài khoản của bạn, để về sau mỗi bên đều xác định được điều khoản nào đã áp dụng tại thời điểm đó.`,
      },
    ],
  },
  {
    id: 'accounts',
    title: 'Eligibility and accounts',
    titleVi: 'Điều kiện sử dụng và tài khoản',
    paras: [
      {
        en: `You must be at least 18 years old to use ${SITE_NAME}. Keep your sign-in method secure: you are responsible for everything done through your account. Never share a one-time login code with anyone, including someone claiming to work for us — we will never ask you for one.`,
        vi: `Bạn phải đủ 18 tuổi trở lên để sử dụng ${SITE_NAME}. Hãy bảo vệ phương thức đăng nhập của mình: bạn chịu trách nhiệm về mọi hoạt động thực hiện qua tài khoản của bạn. Không bao giờ chia sẻ mã đăng nhập một lần cho bất kỳ ai, kể cả người tự xưng là nhân viên của chúng tôi — chúng tôi không bao giờ hỏi bạn mã này.`,
      },
      {
        en: `Give accurate information when you register and keep it up to date. Do not impersonate another person or business, and do not create an account to get around a suspension.`,
        vi: `Hãy cung cấp thông tin chính xác khi đăng ký và cập nhật khi có thay đổi. Không mạo danh cá nhân hay doanh nghiệp khác, và không tạo tài khoản mới nhằm trốn tránh biện pháp tạm khoá tài khoản.`,
      },
    ],
  },
  {
    // ⚠️ "EVERY LISTING IS POSTED BY ITS SELLER" WAS REMOVED (2026-10-01): most of the shelf is linked
    // listings that eno imported (src/lib/site-facts.ts measures the share), so the sentence was false
    // of most of what a reader sees. The id stays `sellers` — anchors are quoted in complaint threads.
    id: 'sellers',
    title: 'Who posts the listings',
    titleVi: 'Ai đăng tin trên sàn',
    paras: [
      {
        en: `${SITE_NAME} carries two kinds of listing. A listing posted here is created and published by the person or business offering the item or service — not by us. Those sellers write their own descriptions, set their own prices and must hold whatever licences or permits Vietnamese law requires for what they offer, and they are responsible for the accuracy and the legality of everything they post. The other kind, the linked listing, is explained in the next section.`,
        vi: `${SITE_NAME} có hai loại tin đăng. Tin đăng trực tiếp trên sàn do chính cá nhân hoặc doanh nghiệp cung cấp hàng hoá, dịch vụ tạo và đăng — không phải chúng tôi. Người bán tự viết mô tả, tự định giá, phải có đủ giấy phép, giấy chứng nhận mà pháp luật Việt Nam yêu cầu đối với hàng hoá, dịch vụ mình cung cấp, và chịu trách nhiệm về tính chính xác, tính hợp pháp của mọi nội dung mình đăng. Loại thứ hai là tin đăng liên kết, được giải thích ở mục tiếp theo.`,
      },
      {
        en: `We do not own, hold, inspect, store, ship or deliver the items listed, and showing a listing is not an endorsement of its seller or of what is offered.`,
        vi: `Chúng tôi không sở hữu, không nắm giữ, không kiểm định, không lưu kho, không vận chuyển và không giao nhận hàng hoá được rao; việc một tin đăng được hiển thị không có nghĩa là chúng tôi bảo đảm cho người bán hay cho hàng hoá, dịch vụ đó.`,
      },
    ],
  },
  {
    // The canonical linked-listings regime — the same meaning as Quy chế Art 3 (/regulations#activity).
    // Every claim is a code fact: the CTA names the source (affiliate-booking.tsx CtaLabel), the shop
    // row says "not vetted by eno.vn" (pdp-shop-link.tsx), and there is no checkout.
    // ⛔ VERSION 4 (2026-11-25): the free rental availability check's paragraph is gone — the feature was removed
    // (b6750b930); version 3's wording is at /terms/v3 and the edit in V4_NOTE.
    id: 'linked',
    title: 'Linked listings',
    titleVi: 'Tin đăng liên kết',
    paras: [
      {
        en: `Many listings on ${SITE_NAME} are linked listings: copies, for reference, of listings published on another website — a classifieds or property portal, a job board, or a shop's online catalogue (the "source site"). We import them so that you can find them in one place. Every linked listing names its source site, and its button takes you to the source site.`,
        vi: `Nhiều tin trên ${SITE_NAME} là tin đăng liên kết: bản sao để tham khảo của tin đã đăng trên một website khác — trang rao vặt, trang bất động sản, trang tuyển dụng hoặc danh mục sản phẩm trực tuyến của một cửa hàng (gọi chung là "trang nguồn"). Chúng tôi đưa các tin này về để bạn tìm thấy ở cùng một nơi. Mỗi tin đăng liên kết đều ghi rõ trang nguồn, và nút trên tin sẽ đưa bạn sang trang nguồn đó.`,
      },
      {
        en: `For a linked listing we are neither the seller nor the source site. The listing was written and priced by the seller or advertiser on the source site; we have not vetted the item, the seller or the price, and we take no payment for it. You contact the seller, apply or buy on the source site, under that site's own terms, and any deal you make is with the seller there. An item may already be sold or changed on the source site before our copy catches up.`,
        vi: `Đối với tin đăng liên kết, chúng tôi không phải người bán và cũng không phải trang nguồn. Nội dung và giá của tin do người bán hoặc người đăng tin trên trang nguồn đưa ra; chúng tôi chưa thẩm định hàng hoá, người bán hay mức giá, và không nhận bất kỳ khoản thanh toán nào cho tin đó. Bạn liên hệ người bán, ứng tuyển hoặc mua hàng trên trang nguồn theo điều khoản của chính trang đó, và mọi giao dịch của bạn là với người bán tại đó. Hàng hoá có thể đã được bán hoặc thay đổi trên trang nguồn trước khi bản sao của chúng tôi kịp cập nhật.`,
      },
      {
        en: `Some linked listings can earn us a commission from the shop or partner when you buy through our link. Such links are labelled as advertising, with a note that we may earn a commission; you do not pay that commission, and it changes neither the price you pay nor the order in which listings are ranked.`,
        vi: `Một số tin đăng liên kết có thể mang lại cho chúng tôi hoa hồng từ cửa hàng hoặc đối tác khi bạn mua qua đường dẫn của chúng tôi. Các đường dẫn này được gắn nhãn quảng cáo kèm ghi chú rằng chúng tôi có thể nhận hoa hồng; bạn không phải trả khoản hoa hồng này, và nó không làm thay đổi giá bạn trả cũng như thứ tự xếp hạng tin đăng.`,
      },
    ],
  },
  {
    id: 'conduct',
    title: 'Posting rules and conduct',
    titleVi: 'Quy tắc đăng tin và ứng xử',
    paras: [
      {
        en: `You are solely responsible for what you post. Provide truthful information and real photographs of the actual item, and honour the prices you advertise. Marketplace prices must be shown in Vietnamese dong (VND), inclusive of tax.`,
        vi: `Bạn hoàn toàn chịu trách nhiệm về nội dung mình đăng. Hãy cung cấp thông tin trung thực, dùng ảnh chụp thật của chính món hàng và bán đúng giá đã đăng. Giá trên sàn phải niêm yết bằng đồng Việt Nam (VND) và đã bao gồm thuế.`,
      },
      {
        en: `You may not post illegal, counterfeit, stolen, unsafe or otherwise prohibited items — the full list is published at /prohibited — and you may not engage in scams, bait pricing, harassment, spam, bulk scraping of other users' contact details, or manipulation of reviews and trust scores. We may remove listings, restrict features, and suspend or close accounts that break these Terms or the law.`,
        vi: `Bạn không được đăng hàng hoá bất hợp pháp, hàng giả, hàng do trộm cắp mà có, hàng không an toàn hoặc hàng bị cấm khác — danh mục đầy đủ công bố tại /prohibited — và không được lừa đảo, dùng giá mồi, quấy rối, gửi tin rác, thu thập hàng loạt thông tin liên hệ của người dùng khác, hay thao túng đánh giá và điểm uy tín. Chúng tôi có thể gỡ tin, hạn chế tính năng, tạm khoá hoặc đóng tài khoản vi phạm Điều khoản này hoặc pháp luật.`,
      },
      {
        // ⛔ VERSION 3 (see the header). The D8 draft as approved in principle, its bold lead-in written as the
        // first sentence (these paragraphs are plain strings), with ONE correction: "other users", not "any
        // user" — the API refuses a block on the eno team (cannot_block_staff) and a shop eno lists on a
        // business's behalf has no account to block (src/app/api/blocks/route.ts). True only with `ugc-safety` on:
        // the severe-term filter (src/lib/ugc-filter.ts), Report on reviews and help-centre posts
        // (src/lib/reported-content.ts), Block (src/lib/user-blocks.ts). "Within 24 hours" is a staffing promise.
        en: `We have no tolerance for objectionable content or abusive users. You may not post, send or share content that is hateful or discriminatory, harasses, bullies or threatens anyone, is sexually explicit, sexualises minors or solicits sex, promotes violence, terrorism or self-harm, or is otherwise unlawful, and you may not use the service to abuse other users. Severe terms are filtered before they are posted. You can report any listing, profile, conversation, review or help-centre comment with the Report control on it, and you can block other users. We review reports of objectionable content and abusive users within 24 hours, remove content that breaks this rule, and suspend or close the accounts responsible; serious cases are referred to the competent authorities.`,
        vi: `Chúng tôi không khoan nhượng với nội dung phản cảm và người dùng có hành vi lạm dụng. Bạn không được đăng, gửi hoặc chia sẻ nội dung mang tính thù ghét hoặc phân biệt đối xử; quấy rối, bắt nạt hoặc đe doạ người khác; có tính chất khiêu dâm, tình dục hoá người chưa thành niên hoặc gạ gẫm tình dục; cổ vũ bạo lực, khủng bố hoặc hành vi tự gây hại; hoặc trái pháp luật, và không được lợi dụng dịch vụ để lạm dụng người dùng khác. Các từ ngữ nghiêm trọng được lọc trước khi nội dung được đăng. Bạn có thể báo cáo bất kỳ tin đăng, hồ sơ, cuộc trò chuyện, đánh giá hoặc bình luận nào trong Trung tâm trợ giúp bằng nút Báo cáo trên đó, và có thể chặn người dùng khác. Chúng tôi xem xét báo cáo về nội dung phản cảm và người dùng có hành vi lạm dụng trong vòng 24 giờ, gỡ bỏ nội dung vi phạm và tạm khoá hoặc đóng tài khoản liên quan; các trường hợp nghiêm trọng được chuyển đến cơ quan nhà nước có thẩm quyền.`,
      },
    ],
  },
  {
    id: 'trust',
    title: 'Trust, verification and moderation',
    titleVi: 'Uy tín, xác minh và kiểm duyệt',
    rail: 'Trust and moderation',
    railVi: 'Uy tín và kiểm duyệt',
    paras: [
      {
        en: `Listings posted here go live after automated checks, and every seller who posts here carries a trust score earned from verified activity, reviews and confirmed reports. The method is published in full at /trust. A trust score describes a seller who posts here; it says nothing about a linked listing.`,
        vi: `Tin đăng trực tiếp trên sàn chỉ hiển thị sau khi qua các bước kiểm tra tự động, và mỗi người bán đăng tin trên sàn đều có điểm uy tín hình thành từ hoạt động đã được xác minh, đánh giá và các báo cáo đã được xác nhận. Cách tính được công bố đầy đủ tại /trust. Điểm uy tín chỉ phản ánh người bán đăng tin trên sàn, không nói lên điều gì về tin đăng liên kết.`,
      },
      {
        en: `The Official partner badge marks only a company that has signed an agreement with us; a shop whose catalogue we show without such an agreement is labelled a Linked shop. Both are explained on the Official partners page.`,
        vi: `Huy hiệu Đối tác chính thức chỉ dành cho công ty đã ký thoả thuận với chúng tôi; cửa hàng có danh mục sản phẩm được hiển thị trên sàn mà chưa có thoả thuận như vậy được gắn nhãn Cửa hàng liên kết. Cả hai được giải thích tại trang Đối tác chính thức.`,
      },
      {
        en: `Trust badges and scores reduce risk; they are not a guarantee, an endorsement or a warranty, and they do not make us a party to any transaction. Always inspect an item, meet in a safe public place, and treat an unusually good price as a reason for more caution rather than less.`,
        vi: `Huy hiệu và điểm uy tín giúp giảm rủi ro nhưng không phải là sự bảo đảm, sự xác nhận hay cam kết bảo hành, và không khiến chúng tôi trở thành một bên của giao dịch. Hãy luôn kiểm tra hàng, gặp nhau ở nơi công cộng an toàn, và coi một mức giá rẻ bất thường là lý do để thận trọng hơn chứ không phải ít hơn.`,
      },
    ],
  },
  {
    id: 'platform',
    title: `${SITE_NAME} is a platform, not a party to the deal`,
    titleVi: `${SITE_NAME} là nền tảng trung gian, không phải một bên của giao dịch`,
    rail: 'A platform, not a party',
    railVi: 'Nền tảng trung gian',
    paras: [
      {
        // ⛔ VERSION 6 (2026-12-01): the "Buy now" exception, eno.vn only (IS_MARKETPLACE — the Quy chế's Article 3 says the
        // same in its version 12). Version 5's wording is at /terms/v5 and the edit in V6_NOTE.
        en: `${SITE_NAME} is an intermediary. We provide a place to publish listings, find them and contact the people behind them. We are not the buyer and not the seller, we take no payment from you for anything listed${IS_MARKETPLACE ? ' — except a “Buy now” order, where we buy a partner shop’s goods on your behalf as the Operating Regulations (Article 3) set out, and that article governs such an order over anything in these Terms that says otherwise —' : ','} we hold no escrow, and we are not responsible for the quality, safety, legality, description, delivery or fitness for purpose of what is listed, or for the conduct of any user.`,
        vi: `${SITE_NAME} là bên trung gian. Chúng tôi cung cấp nơi để đăng tin, tìm tin và liên hệ với người đứng sau tin đăng. Chúng tôi không phải người mua cũng không phải người bán, không thu tiền của bạn cho bất kỳ món hàng nào được rao${IS_MARKETPLACE ? ' — trừ đơn “Mua ngay”, khi chúng tôi mua hàng hoá của cửa hàng đối tác thay cho bạn theo Điều 3 Quy chế hoạt động, và Điều 3 được ưu tiên áp dụng cho đơn này so với mọi nội dung khác của Điều khoản này —' : ','} không giữ tiền ký quỹ, và không chịu trách nhiệm về chất lượng, độ an toàn, tính hợp pháp, nội dung mô tả, việc giao nhận hay sự phù hợp với mục đích sử dụng của hàng hoá, dịch vụ được rao, cũng như về hành vi của bất kỳ người dùng nào.`,
      },
      {
        en: `Agreements are made between the parties themselves, so your rights over a deal are the rights the law gives you against the other party to it. What we add on top is the report, moderation and complaint process described below and in the Operating Regulations, and we do use it.`,
        vi: `Thoả thuận được xác lập giữa chính các bên, vì vậy quyền của bạn trong một giao dịch là các quyền mà pháp luật trao cho bạn đối với bên kia. Phần chúng tôi bổ sung là quy trình báo cáo, kiểm duyệt và giải quyết khiếu nại mô tả dưới đây và trong Quy chế hoạt động — và chúng tôi thực sự áp dụng quy trình đó.`,
      },
    ],
  },
  // Services edition only — the words come from an aliased module, the render from the gate.
  ...(IS_SERVICES
    ? [
        { id: 'provider', title: TERMS_SERVICES_COPY.providerSection.title, paras: TERMS_SERVICES_COPY.providerSection.paras.map(en) },
        { id: 'documents', title: TERMS_SERVICES_COPY.documentsSection.title, paras: TERMS_SERVICES_COPY.documentsSection.paras.map(en) },
      ]
    : []),
  {
    id: 'fees',
    title: 'Fees',
    titleVi: 'Phí',
    paras: [
      // ⛔ VERSION 6 (2026-12-01): on eno.vn the second sentence names a "Buy now" order's price as the only money a user
      // pays us (IS_MARKETPLACE); eno.forum keeps version 5's words. The company's name comes from COMPANY (none typed here).
      IS_MARKETPLACE
        ? {
            en: `Creating an account, browsing, posting and contacting sellers are currently free — you pay us nothing. We process no payments between buyers and sellers and hold no one’s money; the only money you ever pay us is the price of a “Buy now” order, by bank transfer to ${COMPANY.nameEn}’s account on that order’s own page, which we use to buy the goods for you or refund in full.`,
            vi: `Việc tạo tài khoản, xem tin, đăng tin và liên hệ người bán hiện đều miễn phí — bạn không phải trả cho chúng tôi bất kỳ khoản nào. Chúng tôi không xử lý thanh toán giữa người mua và người bán và không giữ tiền của ai; khoản tiền duy nhất bạn trả cho chúng tôi là giá của đơn “Mua ngay”, bằng chuyển khoản vào tài khoản của ${COMPANY.name} trên chính trang của đơn hàng đó, để chúng tôi mua hàng cho bạn hoặc hoàn lại toàn bộ.`,
          }
        : {
            en: `Creating an account, browsing, posting and contacting sellers are currently free — you pay us nothing. We process no payments between buyers and sellers and we hold no money at any point.`,
            vi: `Việc tạo tài khoản, xem tin, đăng tin và liên hệ người bán hiện đều miễn phí — bạn không phải trả cho chúng tôi bất kỳ khoản nào. Chúng tôi không xử lý thanh toán giữa người mua và người bán và không giữ tiền của ai vào bất kỳ thời điểm nào.`,
          },
      {
        en: `We may earn a commission from some partners and affiliate shops when you buy through a link on ${SITE_NAME}. You do not pay it, it does not change the price you pay, and every link that can earn it is labelled.`,
        vi: `Chúng tôi có thể nhận hoa hồng từ một số đối tác và cửa hàng liên kết khi bạn mua hàng qua đường dẫn trên ${SITE_NAME}. Bạn không phải trả khoản này, nó không làm thay đổi giá bạn phải trả, và mọi đường dẫn có thể mang lại hoa hồng đều được gắn nhãn.`,
      },
      {
        // 20 days, not 5: Decree 248/2026 Art 8.2 sets 20 days for changes to seller fees (worded for
        // platforms with online ordering; adopted here as the stricter commitment).
        en: `If paid features for sellers are introduced — a subscription, a promoted listing — their prices will be published in VND at least 20 days before they apply, and paid placement will always be visibly labelled as such.`,
        vi: `Nếu sau này có tính năng thu phí dành cho người bán — như gói thuê bao hay tin được ưu tiên hiển thị — mức phí sẽ được công bố bằng đồng Việt Nam ít nhất 20 ngày trước ngày áp dụng, và mọi vị trí hiển thị có trả phí luôn được gắn nhãn rõ ràng.`,
      },
      ...(IS_SERVICES ? TERMS_SERVICES_COPY.feesParas.map(en) : []),
    ],
  },
  {
    id: 'content',
    title: 'Your content',
    titleVi: 'Nội dung của bạn',
    paras: [
      {
        en: `You keep ownership of what you post. By posting it you grant us a non-exclusive, worldwide, royalty-free licence to host, store, reproduce, translate, resize and display that content for the purpose of operating, improving and promoting the service.`,
        vi: `Bạn vẫn là chủ sở hữu nội dung mình đăng. Khi đăng, bạn cấp cho chúng tôi quyền sử dụng không độc quyền, trên phạm vi toàn cầu và không thu phí bản quyền để lưu trữ, sao chép, dịch, thay đổi kích thước và hiển thị nội dung đó nhằm vận hành, cải thiện và quảng bá dịch vụ.`,
      },
      {
        en: `You confirm that you have the right to post what you upload and that it does not infringe anyone else's rights. The licence ends when you delete the content, except for copies the law requires us to keep and copies in backups that are queued for deletion in the ordinary course.`,
        vi: `Bạn xác nhận mình có quyền đăng những gì đã tải lên và nội dung đó không xâm phạm quyền của người khác. Quyền sử dụng nói trên chấm dứt khi bạn xoá nội dung, trừ các bản sao mà pháp luật buộc chúng tôi lưu giữ và các bản sao lưu đang chờ xoá theo quy trình thông thường.`,
      },
    ],
  },
  {
    id: 'liability',
    title: 'Disclaimers and limitation of liability',
    titleVi: 'Miễn trừ và giới hạn trách nhiệm',
    rail: 'Disclaimers and liability',
    railVi: 'Miễn trừ trách nhiệm',
    paras: [
      {
        en: `${SITE_NAME} is provided "as is" and "as available", without warranties of any kind so far as the law allows. We do not promise that the service will be uninterrupted or error-free, and we do not verify or endorse user-posted content.`,
        vi: `${SITE_NAME} được cung cấp theo hiện trạng và theo khả năng sẵn có, không kèm bất kỳ bảo đảm nào trong phạm vi pháp luật cho phép. Chúng tôi không cam kết dịch vụ luôn liên tục hay không có lỗi, và không kiểm chứng hay bảo đảm cho nội dung do người dùng đăng.`,
      },
      {
        en: `Because we act as an intermediary, we are not liable for loss arising out of a transaction, agreement or dealing between you and another user or a third party you found through the service. To the maximum extent Vietnamese law permits, we are not liable for indirect, incidental, special or consequential loss, or for lost profit, revenue, data or goodwill; and our total liability for any claim connected with the service is limited to the amount, if any, you paid us in the twelve months before the claim arose.`,
        vi: `Vì là bên trung gian, chúng tôi không chịu trách nhiệm về tổn thất phát sinh từ giao dịch, thoả thuận hay quan hệ giữa bạn với người dùng khác hoặc với bên thứ ba mà bạn tìm thấy qua dịch vụ. Trong phạm vi tối đa pháp luật Việt Nam cho phép, chúng tôi không chịu trách nhiệm về thiệt hại gián tiếp, ngẫu nhiên, đặc biệt hay thiệt hại phát sinh theo hệ quả, hoặc về việc mất lợi nhuận, doanh thu, dữ liệu hay uy tín; tổng trách nhiệm của chúng tôi đối với mọi khiếu nại liên quan đến dịch vụ được giới hạn ở số tiền (nếu có) bạn đã trả cho chúng tôi trong mười hai tháng trước khi phát sinh khiếu nại.`,
      },
      ...(IS_SERVICES ? TERMS_SERVICES_COPY.liabilityParas.map(en) : []),
      {
        en: `Nothing in these Terms excludes or limits any liability that Vietnamese law does not allow to be excluded — including your rights under the Law on Protection of Consumer Rights, liability for death or personal injury caused by our negligence, and liability for fraud.`,
        vi: `Không điều nào trong Điều khoản này loại trừ hay hạn chế trách nhiệm mà pháp luật Việt Nam không cho phép loại trừ — bao gồm các quyền của bạn theo Luật Bảo vệ quyền lợi người tiêu dùng, trách nhiệm đối với thiệt hại về tính mạng, sức khoẻ do lỗi của chúng tôi gây ra, và trách nhiệm đối với hành vi gian lận.`,
      },
    ],
  },
  {
    id: 'complaints',
    title: 'Complaints and reports',
    titleVi: 'Khiếu nại và báo cáo',
    paras: [
      {
        // ⛔ VERSION 3 (see the header): the 24-hour sentence is the D8 draft's, word for word.
        en: `Report a listing, a seller or a conversation with the Report control on the item itself, or write to ${COMPANY.email}. Reports of objectionable content or abusive users are reviewed within 24 hours; other reports are acknowledged within 3 working days and handled through the process set out in Article 12 of the Operating Regulations, which also lists the deadline for each kind of issue.`,
        vi: `Bạn có thể báo cáo tin đăng, người bán hoặc cuộc trò chuyện bằng nút Báo cáo ngay trên đó, hoặc gửi email tới ${COMPANY.email}. Báo cáo về nội dung phản cảm hoặc người dùng có hành vi lạm dụng được xem xét trong vòng 24 giờ; các báo cáo khác được xác nhận đã tiếp nhận trong vòng 3 ngày làm việc và được xử lý theo quy trình tại Điều 12 Quy chế hoạt động, nơi nêu rõ thời hạn cho từng loại việc.`,
      },
      {
        en: `Complaints about the platform — your account, a moderation decision, the site itself — come to us. A complaint about another user is in the first instance between you and that user: we forward it, we give the parties and the competent authorities the record where the law allows, and we apply our own enforcement where our rules were broken.`,
        vi: `Khiếu nại về nền tảng — tài khoản của bạn, một quyết định kiểm duyệt hay chính website — xin gửi cho chúng tôi. Khiếu nại về một người dùng khác trước hết là việc giữa bạn và người đó: chúng tôi chuyển khiếu nại, cung cấp hồ sơ cho các bên và cơ quan có thẩm quyền trong phạm vi pháp luật cho phép, và áp dụng biện pháp xử lý của mình khi quy định của sàn bị vi phạm.`,
      },
      {
        en: `A complaint about the item, the price or the seller of a linked listing belongs with the source site and its seller. Tell us as well if a linked listing breaks our rules or the law, and we will take our copy down.`,
        vi: `Khiếu nại về hàng hoá, giá hay người bán của một tin đăng liên kết thuộc về trang nguồn và người bán tại đó. Bạn cũng nên báo cho chúng tôi nếu tin đăng liên kết vi phạm quy định của sàn hoặc pháp luật — chúng tôi sẽ gỡ bản sao trên sàn.`,
      },
      ...(IS_SERVICES ? TERMS_SERVICES_COPY.complaintParas.map(en) : []),
    ],
  },
  {
    id: 'termination',
    title: 'Suspension and termination',
    titleVi: 'Tạm khoá và chấm dứt',
    paras: [
      {
        // ⛔ VERSION 3 (see the header): the last sentence takes the zero-tolerance cases in `conduct` out of the
        // chance to put it right — "no tolerance" with a cure period would not be what Guideline 1.2 asks for.
        en: `We may suspend or terminate access where these Terms or the law are broken, or where it is necessary to protect users or the service. Where it is reasonable to do so we will tell you why and, for anything short of a serious breach, give you a chance to put it right. Objectionable content and abuse of other users, described in the section on posting rules and conduct, are the exception: we act on them straight away, without that chance.`,
        vi: `Chúng tôi có thể tạm khoá hoặc chấm dứt quyền truy cập khi Điều khoản này hoặc pháp luật bị vi phạm, hoặc khi cần thiết để bảo vệ người dùng hay dịch vụ. Khi phù hợp, chúng tôi sẽ cho bạn biết lý do và, trừ trường hợp vi phạm nghiêm trọng, cho bạn cơ hội khắc phục. Ngoại lệ là nội dung phản cảm và hành vi lạm dụng người dùng khác, nêu tại mục Quy tắc đăng tin và ứng xử: chúng tôi xử lý ngay mà không dành cơ hội khắc phục đó.`,
      },
      {
        en: `You may stop using ${SITE_NAME} at any time and ask for your account to be deleted, from your account settings or by writing to ${COMPANY.email}. Deletion is handled as described in the Privacy Policy.`,
        vi: `Bạn có thể ngừng sử dụng ${SITE_NAME} bất cứ lúc nào và yêu cầu xoá tài khoản, trong phần cài đặt tài khoản hoặc bằng cách gửi email tới ${COMPANY.email}. Việc xoá tài khoản được thực hiện như mô tả trong Chính sách bảo vệ dữ liệu cá nhân.`,
      },
    ],
  },
  {
    id: 'law',
    title: 'Governing law and disputes',
    titleVi: 'Luật áp dụng và giải quyết tranh chấp',
    paras: [
      {
        en: `These Terms and your use of ${SITE_NAME} are governed by the law of Vietnam. A dispute between you and us that cannot be settled amicably goes to the competent court in Ho Chi Minh City, Vietnam. Consumers keep every protection Vietnamese consumer-protection law gives them, including the right to complain to consumer-protection authorities and organizations, and nothing here takes that away.`,
        vi: `Điều khoản này và việc bạn sử dụng ${SITE_NAME} chịu sự điều chỉnh của pháp luật Việt Nam. Tranh chấp giữa bạn và chúng tôi không giải quyết được bằng thương lượng sẽ được đưa ra Toà án có thẩm quyền tại Thành phố Hồ Chí Minh, Việt Nam. Người tiêu dùng được giữ nguyên mọi sự bảo vệ mà pháp luật về bảo vệ quyền lợi người tiêu dùng của Việt Nam dành cho họ, bao gồm quyền khiếu nại tới cơ quan, tổ chức bảo vệ quyền lợi người tiêu dùng; không điều khoản nào ở đây làm mất các quyền đó.`,
      },
      {
        en: `Disputes between users are between those users. The complaint process described above and in the Operating Regulations sets out how we assist.`,
        vi: `Tranh chấp giữa người dùng với nhau là việc của chính các bên đó. Quy trình khiếu nại nêu trên và trong Quy chế hoạt động mô tả cách chúng tôi hỗ trợ.`,
      },
    ],
  },
  // ⛔ VERSION 5 (2026-11-29): the `related` section is gone — its one paragraph was AFFILIATION (eno.vn and eno.forum as
  // related websites in the same brand family; owner: "remove eno.forum mentions from eno.vn everywhere"), and with it the
  // services edition's cross-link to the marketplace under it. Version 4's wording is at /terms/v4 and the edit in V5_NOTE.
  {
    id: 'changes',
    title: 'Changes to these Terms, and contact',
    titleVi: 'Sửa đổi Điều khoản và liên hệ',
    rail: 'Changes and contact',
    railVi: 'Sửa đổi và liên hệ',
    paras: [
      {
        // ⚠️ "THE VERSION SHOWN … CHANGES WITH THEM" IS THE PRE-EXISTING PROMISE, KEPT WORD FOR WORD: rewording it
        // to "the date" was a substantive edit missing from the change note. It binds a TOS_VERSION bump.
        en: `We may update these Terms as the law or the product changes. Material changes are announced on the platform at least 5 days before they take effect, and the version shown at the top of this page changes with them. Continuing to use the service after the effective date means you accept the new version; if you do not, please stop using it, and you may ask for your account to be deleted.`,
        vi: `Chúng tôi có thể cập nhật Điều khoản này khi pháp luật hoặc sản phẩm thay đổi. Những thay đổi quan trọng được thông báo trên nền tảng ít nhất 5 ngày trước ngày có hiệu lực, và số phiên bản ghi ở đầu trang thay đổi theo. Việc tiếp tục sử dụng dịch vụ sau ngày có hiệu lực đồng nghĩa với việc bạn chấp nhận nội dung mới; nếu không đồng ý, vui lòng ngừng sử dụng và bạn có thể yêu cầu xoá tài khoản.`,
      },
      {
        // VERSION 2's NOTE, KEPT AS HISTORY — word for word what version 2 printed (/terms/v2), newest note last.
        // ⚠️ ITS DATE IS V1_SUPERSEDED (src/lib/compliance/legal-archive.ts), A LITERAL 01/10/2026 — no longer
        // LEGAL_AMENDMENT, which moved on to version 3 and would re-date October's edits to 07/10. ONE date:
        // version 2 was published and took effect the same day (immediate — owner, 2026-10-01).
        // ⚠️ THE PREVIOUS WORDING IS LINKED, NOT "WRITE TO US FOR A COPY" (2026-10-01 review): everyone who
        // accepted before 01/10 — and on 01/10 before this deploy — is stamped version 1, so it stays
        // published at /terms/v1 (src/lib/compliance/legal-archive.ts), permanently.
        en: `Changes in force from ${V1_SUPERSEDED.inForceEn}: the section on who posts listings rewritten to tell the two kinds apart, and a new section on linked listings, including where complaints about them go; automated checks before publication and trust scores described as applying to listings posted here; the Official partner badge reserved for companies with a signed agreement, other shops being labelled Linked shop; disclosure that we may earn a commission on some partner and affiliate links; fee changes announced at least 20 days ahead instead of 5; and a Vietnamese text of these Terms. The previous wording (version ${V1}) is published at ${V1_PATHS.terms}.`,
        vi: `Các thay đổi có hiệu lực từ ngày ${V1_SUPERSEDED.inForceVi}: viết lại mục Ai đăng tin trên sàn để phân biệt hai loại tin đăng, và bổ sung mục Tin đăng liên kết, kể cả nơi tiếp nhận khiếu nại về loại tin này; nêu rõ việc kiểm tra tự động trước khi hiển thị và điểm uy tín chỉ áp dụng cho tin đăng trực tiếp trên sàn; huy hiệu Đối tác chính thức chỉ dành cho công ty đã ký thoả thuận, các cửa hàng khác được gắn nhãn Cửa hàng liên kết; công khai việc chúng tôi có thể nhận hoa hồng từ một số đường dẫn của đối tác và cửa hàng liên kết; mọi thay đổi về phí được công bố trước ít nhất 20 ngày, thay vì 5 ngày như trước đây; và bổ sung bản tiếng Việt của Điều khoản. Nội dung trước sửa đổi (phiên bản ${V1}) được lưu tại ${V1_PATHS.terms}.`,
      },
      V3_NOTE,
      V4_NOTE,
      V5_NOTE,
      V6_NOTE,
      {
        en: `Questions about these Terms: ${COMPANY.email}.`,
        vi: `Mọi câu hỏi về Điều khoản này xin gửi tới ${COMPANY.email}.`,
      },
    ],
  },
  // A stub-fed section is empty on the marketplace edition. The gates above already prevent that,
  // and this is the belt to their braces: a future call site that forgets one renders nothing
  // rather than an untitled heading.
].filter((s) => s.title && s.paras.length > 0)

export default async function TermsPage({ params }: { params: Promise<{ lang: string }> }) {
  const { lang } = await params
  const vi = lang === 'vi'
  // ⚠️ READ AT RENDER, AND THIS PAGE IS ISR (revalidate above): the headline can lag the in-force
  // instant by up to one revalidation. It lags toward the OLD version — toward more notice — which is
  // the direction that is safe to be late in; the site-wide notice (tos-change-notice.tsx, mounted only
  // while an amendment has a window) is client-side and exact.
  const inForce = tosVersionInForce()
  return (
    <ContentPage
      // The site's name in the h1 (Seobility, 2026-11-23: "Terms of Service" was under the 20 characters an h1 should have).
      title={`Terms of Service for ${SITE_NAME}`}
      titleVi={`Điều khoản dịch vụ ${SITE_NAME}`}
      meta={
        <>
          <p className="mt-3 text-sm text-ink-4">
            {/* ⚠️ THE VERSION IN FORCE IS THE HEADLINE, NOT THE NEWEST ONE — the `acceptance` section
                promises "the version of these Terms in force is shown at the top of this page", and
                during a notice window the two differ (tosVersionInForce, src/lib/site-legal.ts). The
                dated change note lives in the `changes` section. */}
            <Bilingual en="Last updated: {date}" vi="Cập nhật lần cuối: {date}" values={{ date: vi ? AMENDED.publishedVi : AMENDED.publishedEn }} datesIso={{ date: LEGAL_AMENDMENT.published }} /> · <Tr text="Version" /> {inForce}
          </p>
          {inForce !== TOS_VERSION ? (
            // Says which text binds TODAY: the body below is the newer version, published but not yet
            // in force. Without this line "published" reads as "in force".
            // The version in force is one tap away, not "write to us" (legal-archive.ts).
            <p className="mt-1 max-w-[70ch] text-sm text-ink-4">
              <Bilingual
                en="The text below is version {next}, published on {published} and in force from {inForce}. Until then, version {prev} remains in force."
                vi="Nội dung dưới đây là phiên bản {next}, công bố ngày {published} và có hiệu lực từ ngày {inForce}. Trước ngày đó, phiên bản {prev} vẫn là phiên bản đang có hiệu lực."
                values={{
                  next: TOS_VERSION,
                  prev: TOS_PREVIOUS_VERSION,
                  published: vi ? AMENDED.publishedVi : AMENDED.publishedEn,
                  inForce: vi ? AMENDED.inForceVi : AMENDED.inForceEn,
                }}
                datesIso={{ published: LEGAL_AMENDMENT.published, inForce: LEGAL_AMENDMENT.inForce }}
              />{' '}
              <a href={archivedPath('terms', TOS_PREVIOUS_VERSION)} className="font-semibold text-accent-foreground hover:underline">
                <Bilingual en="Read version {prev}" vi="Xem phiên bản {prev}" values={{ prev: TOS_PREVIOUS_VERSION }} />
              </a>
            </p>
          ) : null}
          <LegalLanguageNote />
        </>
      }
      sections={sections.map((s) => ({ id: s.id, label: s.rail ?? s.title, labelVi: s.railVi ?? s.titleVi }))}
    >
      {sections.map((s) => (
        <ContentSection key={s.id} id={s.id} title={s.title} titleVi={s.titleVi}>
          <div className="space-y-2">
            {s.paras.map((p, j) => (
              <p key={j} className="text-base leading-relaxed text-body">
                {vi && p.vi ? linkifyLegal(p.vi) : <LinkifiedTr text={p.en} />}
              </p>
            ))}
          </div>
        </ContentSection>
      ))}
    </ContentPage>
  )
}

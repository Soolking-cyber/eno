import { EDITION, type Edition } from '@/lib/edition'
import { LEGAL_AMENDMENT } from '@/lib/compliance/legal-amendment'

/**
 * LEGAL IDENTITY OF THIS DEPLOYMENT'S OPERATOR — the single source of truth.
 *
 * Decree 52/2013 Đ.29/Đ.36 requires the operator's name, head-office address, ERC number (with the
 * date and place of issue) and contact channels to be displayed on the site. Everything below is a
 * PLACEHOLDER: no legal entity exists yet, so nothing here may be worded as if one does — the name
 * fields say "registration in progress" on purpose and must keep saying so until the ERC is issued.
 *
 * ⚠️ NEVER HARDCODE A COMPANY NAME, LICENCE NUMBER OR REGISTRATION NUMBER ANYWHERE ELSE. Change it
 * HERE and the footer, /signin, /terms, /privacy and /regulations all follow. A number typed into a
 * page is a legal defect that no lint can see.
 *
 * ⚠️ WHY THIS IS PER-EDITION RATHER THAN ONE GLOBAL COMPANY. One codebase is deployed twice (see
 * src/lib/edition.ts). eno.vn is registering as a licensed sàn TMĐT; eno.forum additionally lists
 * services sold by licensed third-party partners and is expected to end up as a SEPARATE operating
 * entity. A single shared COMPANY constant would print whichever entity is named here on the OTHER
 * site's mandatory operator notice — the same class of leak the edition split exists to prevent,
 * except that this one misstates who is legally responsible rather than merely advertising the
 * wrong thing.
 *
 * Today both editions resolve to the same pending entity, and that is honest because there is only
 * one. When the second entity is incorporated, fill in `OPERATORS.services` and nothing else in the
 * codebase has to change.
 */
export type LegalOperator = {
  /** Legal (Vietnamese) name, exactly as it reads on the ERC once issued. */
  name: string
  /** English rendering of the same legal name — never a different entity. */
  nameEn: string
  /** Registered head-office address (Đ.29 requires the head office, not a mailing address). */
  address: string
  /** The same address in the parts a machine reads (schema.org PostalAddress), written out, never parsed; site-legal.test.ts holds the two equal. */
  addressParts?: { street: string; city: string; country: string }
  /** ERC = Giấy chứng nhận đăng ký doanh nghiệp — the number. */
  erc: string
  /** ERC date + place of issue ("cấp ngày … tại …"). */
  ercIssued: string
  phone: string
  email: string
  /** Personal-data protection contact (PDPL 91/2025 rights requests). */
  privacyEmail: string
  /**
   * ⚠️ THE THREE FIELDS BELOW ARE MOCKED UNTIL THE ERC EXISTS (owner, 2026-08-02: "place suggested
   * as mock for now then we fill up"). They were identified by reading what Chợ Tốt and Shopee
   * actually publish — the two licensed Vietnamese marketplaces closest to this one — and every one
   * of them is a legal disclosure we currently omit, not a design flourish.
   *
   * They carry PENDING like the rest, so `grep 'đang cập nhật'` still finds the whole set at once
   * and no field silently ships a plausible-looking invention.
   */
  /** Legal representative — `Người đại diện theo pháp luật`. Chợ Tốt: "Nguyễn Trọng Tấn". */
  legalRep: string
  /**
   * Who ISSUED the ERC and when — Chợ Tốt prints "do Sở KH & ĐT TP.HCM cấp ngày 11/01/2013".
   * We already show the number and the date; the issuing authority was the missing third.
   */
  ercAuthority: string
  /**
   * Person accountable for site content — `Chịu trách nhiệm nội dung` (Chợ Tốt), rendered by Shopee
   * as "Person in charge of information management". Required where a site carries user-generated
   * content, which for us is listings, 1:1 chat AND a forum.
   */
  contentManager: string
  /**
   * false while the ERC is still pending.
   *
   * ⚠️ IT IS NOT DECORATION. Copy that asserts an existing company ("operated by X, registered under
   * ERC N") is false until this is true. Gate any such wording on it rather than assuming the
   * placeholder strings read as a disclaimer — "đang cập nhật" in a field labelled "ERC no." does
   * not tell a reader that no company exists.
   */
  registered: boolean
}

/** The one value every unissued registration field carries, so a grep finds all of them at once. */
const PENDING = 'đang cập nhật'

// App store links moved to src/lib/app-store-links.ts (2026-09-17) — ONE source, read by the header and the
// footer alike. The empty constants that lived here kept the footer on "coming soon" after Play went live.

/**
 * ✅ THE COMPANY EXISTS. Transcribed from the two certificates the owner supplied on 2026-08-18:
 * the Giấy chứng nhận đăng ký doanh nghiệp and the Thông báo về cơ quan thuế quản lý trực tiếp,
 * both issued by Phòng Đăng ký Kinh doanh, Sở Tài chính TP. Hồ Chí Minh on 14/08/2026.
 *
 * ⚠️ EVERY FIELD IS COPIED, NOT COMPOSED. A legal notice is a quotation of a certificate, so the
 * address keeps the document's own wording and punctuation ("Số 03-05 đường số 7…") rather than a
 * tidied version, and the Vietnamese name keeps its official casing. If a value here disagrees with
 * the certificate, the certificate is right.
 *
 * ⚠️ THE ISSUING AUTHORITY IS SỞ TÀI CHÍNH, NOT SỞ KẾ HOẠCH & ĐẦU TƯ, and that is not a typo to
 * "correct". Vietnam's 2025 reform folded the Ministry of Planning & Investment into the Ministry
 * of Finance, so business registration now sits under Sở Tài chính. Every older template — and
 * every peer's footer printed before the merger — says Sở KH&ĐT. Ours must match the certificate.
 *
 * ⛔ WHAT IS DELIBERATELY NOT IN THIS FILE: the owner's personal identity number and date of birth
 * appear on the certificate and are NOT transcribed here. They are personal data with no place in a
 * public operator notice; the disclosure duty is the legal representative's NAME and title.
 *
 * ⚠️ `registered: true` IS LOAD-BEARING — it removes the "this company is still being registered"
 * paragraph from /regulations, /privacy, /about and /terms. It means the ERC is IN HAND, which it
 * now is. It does NOT mean the MoIT sàn TMĐT registration is done; that is a separate filing, still
 * pending, and PRELAUNCH below is what tracks it.
 */
const ENO_VN: LegalOperator = {
  name: 'Công ty TNHH ENO',
  nameEn: 'ENO Company Limited',
  address: 'Số 03-05 đường số 7, Phường An Khánh, Thành phố Hồ Chí Minh, Việt Nam',
  addressParts: { street: 'Số 03-05 đường số 7, Phường An Khánh', city: 'Thành phố Hồ Chí Minh', country: 'Việt Nam' },
  erc: '0319679107',
  ercIssued: '14/08/2026',
  ercAuthority: 'Phòng Đăng ký Kinh doanh – Sở Tài chính TP. Hồ Chí Minh',
  phone: '0772007921',
  email: 'support@eno.vn',
  privacyEmail: 'support@eno.vn',
  // Đăng ký thay đổi lần thứ 1, ngày 28/09/2026 (owner, 2026-10-18 — the amended certificate): the owner and
  // legal representative (Tổng giám đốc) is now Nguyễn Quốc Lập; before, Trần Văn Chương — which the site still
  // printed until 18/10/2026. The Quy chế v2 archive pins the name it printed (regulations/v2); the live pages,
  // the footer and /contact read this. A future v3 archive must pin what v3 printed for its dates.
  legalRep: 'Nguyễn Quốc Lập',
  // The certificate names the same person as owner and as legal representative (Tổng giám đốc), so
  // he is also who answers for content. Split them the day someone else does.
  contentManager: 'Nguyễn Quốc Lập',
  registered: true,
}

/**
 * eno.forum's operator — STILL NOT INCORPORATED, and that is why this placeholder survives.
 *
 * ⛔ DO NOT POINT THIS AT `ENO_VN` "because there is only one company". That was true until
 * 2026-08-18 and is the single most tempting wrong edit in this file. Công ty TNHH ENO is the
 * LICENSED Vietnamese sàn TMĐT, and eno.forum exists precisely because that company may not offer
 * visa, itinerary or PayPal services (owner, 2026-07-31). Naming it as eno.forum's operator would
 * put the licensed entity's name, ERC and head office on the site that sells exactly what it is not
 * licensed to sell — the leak the whole edition split exists to prevent, in the one place a
 * regulator is most likely to read.
 *
 * ⚠️ THE FORUM FOOTER NO LONGER PRINTS AN OPERATOR BLOCK AT ALL (owner, 2026-08-17), so today these
 * placeholder values reach only /terms, /privacy and /regulations on eno.forum, where they read as
 * "đang cập nhật". That is honest — no second entity exists yet — and it is a gap to close by
 * incorporating one, never by borrowing this one's identity.
 */
const PENDING_SERVICES_ENTITY: LegalOperator = {
  name: 'Đơn vị vận hành đang đăng ký thành lập',
  nameEn: 'Operating entity — registration in progress',
  address: PENDING,
  erc: PENDING,
  ercIssued: PENDING,
  phone: PENDING,
  email: 'support@eno.forum',
  privacyEmail: 'support@eno.forum',
  legalRep: PENDING,
  ercAuthority: PENDING,
  contentManager: PENDING,
  registered: false,
}

/**
 * Operator identity per edition — THE ONE OBJECT TO EDIT.
 *
 * ✅ eno.vn's ERC IS ISSUED (14/08/2026) and `marketplace` now carries the real entity. The note
 * that used to sit here telling the next person to flip `marketplace.registered` when the
 * certificate arrived has been removed rather than left to rot — it is done.
 *
 * ⚠️ WHEN THE eno.forum ENTITY EXISTS, replace `services` with its real fields and set
 * `registered: true`. Do not touch `marketplace` while doing it, and do not collapse the two back
 * into one constant — from 2026-08-18 they describe genuinely different legal persons, which is the
 * whole reason this map is keyed by edition.
 */
export const OPERATORS: Record<Edition, LegalOperator> = {
  marketplace: { ...ENO_VN },
  /**
   * ⚠️ THE CONTACT ADDRESSES ARE ALREADY PER-DOMAIN EVEN THOUGH THE ENTITY IS NOT (owner,
   * 2026-08-17: "all references should be eno.forum same for support email"). A visitor on
   * eno.forum was given `support@eno.vn` to write to, which is the marketplace's mailbox on the
   * marketplace's domain — it reads as the wrong company answering, and it is the single contact
   * detail a reader is most likely to act on.
   *
   * ⛔ `support@eno.forum` MUST ACTUALLY RECEIVE MAIL BEFORE THIS SHIPS. eno.forum's MX records
   * point at mx1/mx2.privateemail.com (measured 2026-08-17), so the domain CAN take delivery —
   * but MX records prove a mail HOST exists, not that this MAILBOX does, and an SMTP RCPT probe
   * could not settle it (outbound :25 is blocked from here). Verify by sending to it, not by
   * re-reading DNS.
   *
   * ⚠️ AND THE BLAST RADIUS IS WIDER THAN THE FOOTER — a reviewer refuted the first version of
   * this change on exactly that point, correctly. These two fields are not decoration: on the
   * services edition they now appear in BINDING published commitments, each with a deadline
   * attached —
   *   /regulations  "mọi liên hệ xin gửi về …", plus the 3 / 15 / 30-working-day complaint SLA
   *   /privacy      the PDPL data-controller contact, "acknowledged within 2 working days"
   *   /terms        where account-deletion and Terms questions are to be sent
   *   /about, /safety, /signin
   * So an unprovisioned mailbox here does not merely lose a support email; it silently voids
   * promises the site publishes to a regulator's audience.
   *
   * ⚠️ WHY BOTH FIELDS MOVE TOGETHER RATHER THAN JUST THE SUPPORT ONE. Splitting them — footer on
   * eno.forum, privacy requests on eno.vn — was the obvious hedge and it is worse: a data subject
   * reading one page and writing to the address on another is exactly the confusion the PDPL
   * contact exists to remove, and it puts two addresses for one operator on one site. One domain,
   * one inbox, or neither.
   *
   * ⛔ AND THE NAME/ERC/ADDRESS STAY UNFILLED ON PURPOSE — this note USED to say "there is still
   * only one company, and inventing a second would be the exact fabrication this file forbids".
   * Half of that changed on 2026-08-18: a company now exists. The conclusion did not. Công ty TNHH
   * ENO is the LICENSED sàn TMĐT that may not offer visa, itinerary or PayPal, so borrowing its
   * identity for the site that sells them would be worse than a blank field, not better.
   */
  services: { ...PENDING_SERVICES_ENTITY },
}

/**
 * The operator of THIS build. Kept under the historical name `COMPANY` because /privacy, /terms,
 * /regulations, /signin and the footer all import it — the value became edition-aware, the import
 * did not have to change.
 */
export const COMPANY: LegalOperator = OPERATORS[EDITION]

/** Convenience for copy that may only assert an existing company once the ERC is issued. */
export const OPERATOR_REGISTERED = COMPANY.registered

/**
 * HOW THE TWO SITES RELATE — the disclosed-affiliation statement, for the disclosure page and both
 * footers.
 *
 * ⛔ NO LONGER ON ANY CURRENT eno.vn PAGE (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more
 * eno.forum it hosts our internal tool reach app"). /terms (its `related` section — the Terms' version 5), /regulations
 * (Article 2 — the Quy chế's version 7) and /privacy dropped it in one immediate amendment (LEGAL_AMENDMENT,
 * REGULATIONS_AMENDMENT, 2026-11-29); /about and the article colophon had dropped it the same day (abffa5d37). It is read
 * now ONLY by the ARCHIVED legal texts — /terms/v1–v4 and /regulations/v1–v6, which print it as they printed it — and by
 * the services edition (CrossSitePromo's short line), which is no longer built (2026-11-26).
 * ⛔ SO DO NOT EDIT OR DELETE ITS WORDS: an archive reads them live, and a change here rewrites what every archived version
 * said. A new text that needs a sentence about eno.forum gets its own constant.
 *
 * ⚠️ THE ONE THING THIS MAY NOT SAY IS "UNRELATED". eno.vn and eno.forum are built from one
 * codebase, share a brand and (today) a pending operator, and cross-link. Claiming independence
 * would be false, and a false disclosure is worse than none. The honest and legally useful framing
 * is the opposite: disclose the relationship, and be precise about what each site is answerable
 * for.
 *
 * ⚠️ IT ALSO MAY NOT NAME A SERVICE. This constant ships in BOTH bundles, including the licensed
 * marketplace's, so it stays at the level of "services offered on its own domain". Naming any
 * specific service here would put that vocabulary into eno.vn's artifact — see
 * src/lib/edition-services-copy.ts for why a runtime gate would not save you.
 *
 * EN is the authored text and VI is a curated legal pass; render with tr(AFFILIATION.en,
 * AFFILIATION.vi) rather than sending legal copy through the machine translation layer.
 */
export const AFFILIATION = {
  en:
    'eno.vn and eno.forum are related websites in the same ENO brand family. They are not the same service: each site publishes its own operator details, terms and legal notices, and each is responsible only for the services offered on its own domain. Where a service on either site is provided by a licensed third-party partner, that partner is identified on the page offering it and is the provider of record for that service, with the site acting as an intermediary platform.',
  vi:
    'eno.vn và eno.forum là hai website liên kết, cùng thuộc nhóm thương hiệu ENO. Đây không phải là cùng một dịch vụ: mỗi website công bố thông tin đơn vị vận hành, điều khoản và thông báo pháp lý riêng, và chỉ chịu trách nhiệm đối với các dịch vụ được cung cấp trên tên miền của mình. Trường hợp một dịch vụ trên website do đối tác thứ ba có giấy phép cung cấp, đối tác đó được nêu rõ tại trang cung cấp dịch vụ và là bên chịu trách nhiệm cung cấp dịch vụ; website chỉ đóng vai trò nền tảng trung gian.',
  /** One line, for a footer row where the full paragraph does not fit. */
  shortEn:
    'eno.vn and eno.forum are related sites in the same brand family; each is responsible only for the services on its own domain.',
  shortVi:
    'eno.vn và eno.forum là hai website liên kết cùng nhóm thương hiệu; mỗi website chỉ chịu trách nhiệm đối với dịch vụ trên tên miền của mình.',
}

/**
 * The NEWEST published version of the Terms — the text /terms now shows. (It was the Quy chế's number too,
 * through version 2: the two moved together until the Quy chế-only amendment of October 2026 gave the
 * Quy chế its own, {@link REGULATIONS_VERSION}.)
 *
 * ⚠️ IT IS NOT NECESSARILY THE VERSION IN FORCE, AND NOTHING THAT RECORDS AN ACCEPTANCE MAY READ IT.
 * '5' (2026-11-29) withdraws the `related` section — AFFILIATION, the paragraph naming eno.vn and eno.forum as related
 * websites (owner: "remove eno.forum mentions from eno.vn everywhere"; the `changes` note lists the edit), archived version
 * 4 at /terms/v4.
 * '4' (2026-11-25) withdraws the renters' free availability check from the `linked` section (the feature was removed —
 * owner: "update legal pages no need to warn users"; the `changes` note lists the edit), archived version 3 at /terms/v3.
 * '3' is the App Store Guideline 1.2 amendment (decision D8: zero tolerance for objectionable content and
 * abusive users, a 24-hour review of those reports, and no chance to put it right for them — the Terms'
 * `changes` note lists each edit). '2' was the October 2026 amendment (linked listings, commission
 * disclosure, 20-day fee notice, the Vietnamese texts — the Terms' `changes` note and Quy chế Article 17
 * list each edit), archived at /terms/v2. A new version is published on LEGAL_AMENDMENT.published and binds
 * from LEGAL_AMENDMENT.inForce (src/lib/compliance/legal-amendment.ts — the dates are typed THERE and
 * nowhere else). By default the two are ≥ 6 days apart, because the texts promise at least 5 days' notice
 * before a change takes effect (Quy chế Article 15, Terms "Changes"); until that instant
 * {@link TOS_PREVIOUS_VERSION} governs, and {@link tosVersionInForce} is what says which one.
 *
 * ⛔ VERSION 5 IS IMMEDIATE (owner, 2026-11-29, asked: "Immediately (Recommended)" — published and in force 29/11/2026):
 * from midnight Vietnam time on 29/11 tosVersionInForce() is '5' and onboarding stamps '5'; there is no window, no strip
 * and no bell notice (an amendment with a window would show version 4 until its inForce — the tests keep that path on a
 * fixture). Version 4 was immediate too (owner, 2026-11-25 — published and in force 25/11/2026); its dates are literals in
 * legal-archive.ts (TERMS_V3_SUPERSEDED_BY) since version 5 re-used the record.
 * Version 3 was immediate too (owner, 2026-10-07 — published and in force 07/10/2026); its dates are literals in
 * legal-archive.ts (TERMS_V2_SUPERSEDED_BY) since version 4 re-used the record.
 * Version 2 had none either — an IMMEDIATE amendment (owner, 2026-10-01: "just change now we dont have users so its
 * safe to implement just new terms no need for announcement"), in force from 01/10/2026, the day it was
 * published; its dates are literals in legal-archive.ts (V1_SUPERSEDED_BY) since version 3 re-used the record.
 *
 * ⚠️ RECOVERED, NOT REINVENTED (2026-10-01). The effective instant, stamping the version IN FORCE and
 * the site-wide notice existed in August (cc799c24, d067d756) and were removed as premature while
 * there was only version '1'. They stay for the next amendment with a window: an existing user who
 * never opens /terms is told nothing by a page they do not visit, so the notice
 * (src/components/marketplace/tos-change-notice.tsx — kept, but mounted in providers.tsx ONLY while
 * an amendment has a window; legal-amendment.test.ts holds the mount to the flag) comes to them.
 *
 * WHEN THE TERMS CHANGE AGAIN: move this value to TOS_PREVIOUS_VERSION, set the new one here, and
 * set both dates in LEGAL_AMENDMENT on the DEPLOY day (in force ≥ published + 6 calendar days; its
 * test enforces the gap), drop `immediate`, and mount <TosChangeNotice /> again. Archive the outgoing
 * text at src/app/[lang]/terms/v<N>/page.tsx, and type the dates of the amendment the record held until
 * then into legal-archive.ts as literals (legal-archive.test.ts says which) — every text that amendment
 * dated and the new one does not change has to keep them (version 3 did this for version 2's). Never
 * backdate the in-force date to "now" to make a diff tidy — the gap is the whole point; only the owner can
 * waive it for a specific amendment, by `immediate: true`.
 */
export const TOS_VERSION = '5'

/** The version in force until {@link TOS_VERSION} takes effect. */
export const TOS_PREVIOUS_VERSION = '4'

/**
 * The NEWEST published version of the Quy chế (/regulations) — its OWN number since the Quy chế-only
 * amendment of October 2026, which made it '3' while the Terms stayed at version 2. (The Terms reached their
 * own version 3 on 07/10/2026, a Terms-only amendment: the two numbers coincided, and mean nothing to each
 * other.) '4' since 2026-10-28: Article 14's home-page rule — only listings contacted through the platform (immediate,
 * owner: "Immediately (Recommended)"); version 3 is archived at /regulations/v3. '5' since 2026-11-03: partner services and
 * their fees in Articles 1, 3, 7, 8, 10, 11 and 14 (immediate, owner: "all take effect once we deploy"); version 4 is
 * archived at /regulations/v4. '6' since 2026-11-25: Article 7's free availability check withdrawn, in the same deploy as the
 * Terms' version 4 (immediate, owner: "update legal pages no need to warn users"); version 5 is archived at /regulations/v5.
 * '7' since 2026-11-29: Article 2's affiliation paragraph (AFFILIATION, naming eno.forum) withdrawn, in the same deploy as
 * the Terms' version 5 (immediate, owner, asked: "Immediately (Recommended)"); version 6 is archived at /regulations/v6.
 * '8' since 2026-11-30: Article 14 gains the Google AdSense display ads — fixed, labelled places outside the ranking of
 * listings, loaded only with Advertising consent — and says what eno's own ads are; a Quy chế-only amendment, the Terms
 * stay at version 5 (immediate, owner, asked: "Immediate, same as today (Recommended)"); version 7 is archived at
 * /regulations/v7.
 * '9' since 2026-11-30, the same day: Article 14's Google ads are shown to every visitor of the website, in the same fixed,
 * labelled places, and personalised only with Advertising consent (owner, 2026-11-30: "no need to ask just serve everyone");
 * a Quy chế-only amendment again, the Terms stay at version 5 (immediate, like version 8); version 8 is archived at
 * /regulations/v8.
 * '10' since 2026-11-30, the same day again: Article 14's Google ads also appear in the eno apps from iOS app version 1.4 and
 * Android app version 1.0.6, through Google's Mobile Ads SDK built into the app, in the same fixed, labelled places as the
 * website and always non-personalised (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same slots
 * as website", "No prompt, non-personalised"); a Quy chế-only amendment, the Terms stay at version 5 (immediate, owner:
 * legal "Immediate"); version 9 is archived at /regulations/v9.
 * '11' since 2026-11-30, the same day once more: Article 14 places Google's ads in the listing feeds as Google's in-feed
 * (native) ads — in the grid a row after page one, then from page three an ad card two listing cards wide opening each block
 * of ten listings; in the list a row after every ten; none in the map or video views (owner, 2026-11-30: "… no more than 1 ad
 * per 10 products scrolled" → "a 2-card-wide native ad card"); a Quy chế-only amendment, the Terms stay at version 5
 * (immediate, like versions 8 to 10); version 10 is archived at /regulations/v10.
 * '12' since 2026-12-02: Articles 4 and 13 keep the information of removed listings one year, as text, and transaction records
 * at least three (owner, 2026-12-02: "make it a year only info no photos"); a Quy chế-only amendment, the Terms stay at
 * version 5 (immediate, owner, asked: "same day"); version 11 is archived at /regulations/v11.
 * '13' since 2026-12-03: Article 14 gives Google's ads more places — in the grid an ad card after each block of six listings from
 * page two, in the list a row after every six, up to three places in a guide's text and up to two on a listing, topic or model
 * price page — and names the “Remove ads” button, which turns them off only once Google confirms the site is in the user's
 * Google favorites (owner, 2026-12-03: "also double the frequency of adds", "look for more creative places to place ads"); a
 * Quy chế-only amendment, the Terms stay at version 5 (immediate; the owner, asked about the timing: "1 yes",
 * 2026-12-03); version 12 is archived at /regulations/v12.
 * '14' since 2026-12-08: Articles 6 and 7 say who may review a seller, and when — in the chat the buyer may ask the seller to
 * confirm that a purchase, rental, lesson or service took place, and once the seller confirms may review them (a purchase's
 * review reads "Verified buyer" and counts toward the trust score; a rental's, lesson's or service's does not); where no
 * transaction is recorded, the buyer may rate how the seller dealt with them in a conversation, a review labelled "Chatted with
 * this seller" that never counts toward the trust score (owner, 2026-12-08: "both go now"); a Quy chế-only amendment, the Terms
 * stay at version 5 (immediate — the owner's decision, 2026-12-09: "a"); version 13 is
 * archived at /regulations/v13.
 * '15' since 2027-01-01: Article 14 gives Google's ads about twice the places (owner: "double the amount of ads everywhere"); a Quy
 * chế-only amendment, the Terms stay at version 5; version 14 is archived at /regulations/v14.
 * '16' since 2027-01-01, the same day: Article 14 spaces Google's ads further apart in the listing feeds and has two at most on a
 * listing and a price page (owner: "why ads are not placed nicely why 1 after another"); version 15 is archived at /regulations/v15.
 * Published and in force on REGULATIONS_AMENDMENT's dates (src/lib/compliance/legal-amendment.ts); the
 * previous version is archived at /regulations/v{@link REGULATIONS_PREVIOUS_VERSION}.
 *
 * ⚠️ DISPLAY ONLY — NOTHING STAMPS IT. Profile.tosVersion records the Terms version a person accepted; the
 * Terms incorporate the Quy chế "published at /regulations" by reference, and Quy chế Article 15 makes
 * continued use after an amendment's in-force date the acceptance of it.
 *
 * WHEN THE QUY CHẾ CHANGES AGAIN: move this value to REGULATIONS_PREVIOUS_VERSION, set the new one here,
 * archive the outgoing text at src/app/[lang]/regulations/v<N>/page.tsx, type the replaced version's real
 * dates into legal-archive.ts (legal-archive.test.ts says which), and set REGULATIONS_AMENDMENT's dates on
 * the DEPLOY day. If the Terms change in the same amendment, TOS_VERSION and LEGAL_AMENDMENT move too. Its Article 17 entry
 * goes last in src/app/[lang]/regulations/change-log.ts, which also says how the outgoing text's Article 17 is archived.
 */
export const REGULATIONS_VERSION = '16'

/** The Quy chế version {@link REGULATIONS_VERSION} replaced — archived, and linked from /regulations' META. */
export const REGULATIONS_PREVIOUS_VERSION = '15'

/**
 * The instant {@link TOS_VERSION} takes effect — MIDNIGHT IN VIETNAM on LEGAL_AMENDMENT.inForce,
 * compared as a TIMESTAMP.
 *
 * ⚠️ NOT A DATE-STRING COMPARISON, and an external review is why (cc799c24). Comparing
 * `now.toISOString().slice(0, 10)` against the date switched at 07:00 Hanoi (UTC), so for seven
 * hours of the very day the pages NAME as the in-force date they still said the old version
 * governed; `new Date('nonsense').toISOString()` throws a RangeError; and years past 9999 serialise
 * as `+010000-…`, which breaks a lexicographic comparison. Instants have none of those faults.
 *
 * Vietnam is UTC+7 with NO daylight saving, so a fixed offset is exact — no timezone database.
 */
export const TOS_EFFECTIVE_AT = Date.parse(`${LEGAL_AMENDMENT.inForce}T00:00:00+07:00`)

/**
 * The version legally in force at `now` — THE ONE TO STAMP ON Profile.tosVersion, and the one whose
 * text binds a user today.
 *
 * `Profile.tosVersion` is evidence of what a specific person agreed to on a specific day
 * (E-Transactions Law). A person accepting during the notice window accepts the version in force at
 * that moment; stamping the newer one would record agreement to text that has not taken effect and
 * quietly moot the notice period for everyone who signed up inside it.
 *
 * Reads the clock on every call (never cached at module load: a server started before the instant
 * would otherwise serve the old version for ever). An unparseable date fails toward the OLD version,
 * i.e. toward more notice — said deliberately rather than left to NaN comparison semantics.
 */
export function tosVersionInForce(now: Date = new Date()): string {
  const t = now.getTime()
  if (!Number.isFinite(t)) return TOS_PREVIOUS_VERSION
  return t >= TOS_EFFECTIVE_AT ? TOS_VERSION : TOS_PREVIOUS_VERSION
}

/** Midnight in Vietnam on LEGAL_AMENDMENT.published — the instant the amended texts went live. */
const TOS_PUBLISHED_AT = Date.parse(`${LEGAL_AMENDMENT.published}T00:00:00+07:00`)

/**
 * True while {@link TOS_VERSION} is published but not yet binding — the notice window, [published,
 * inForce) in Vietnam time. EMPTY for an immediate amendment — version 5's (the two instants coincide); before the publication day there is nothing published to give notice of.
 */
export function tosInNoticeWindow(now: Date = new Date()): boolean {
  const t = now.getTime()
  return Number.isFinite(t) && t >= TOS_PUBLISHED_AT && t < TOS_EFFECTIVE_AT
}

/**
 * The acceptance stamp for a profile whose stored version is `current`: `{}` when it already holds
 * the version in force, otherwise both columns.
 *
 * ⚠️ ONE CLOCK READ FOR BOTH FIELDS. Calling tosVersionInForce() in the condition AND in the value
 * reads the clock twice, so a request straddling the instant could test against the old version and
 * then store the new one — an acceptance record naming a version the user was never shown
 * (cc799c24). `now` is read once and used for the version and the timestamp alike.
 */
export function tosAcceptanceStamp(
  current: string | null | undefined,
  now: Date = new Date(),
): { tosAcceptedAt?: Date; tosVersion?: string } {
  const accepting = tosVersionInForce(now)
  return current === accepting ? {} : { tosAcceptedAt: now, tosVersion: accepting }
}

// True while the site is in pre-launch test operation (before the MoIT sàn TMĐT
// registration at online.gov.vn is confirmed). Drives the always-visible bilingual
// notice. Flip to false on the day the registration is confirmed — and add the
// "Đã đăng ký Bộ Công Thương" badge to the footer at the same time.
//
// ⚠️ OFF FOR ~4 HOURS ON 2026-08-02 AND BACK ON SINCE — worth recording, because the round trip is
// the argument for leaving it alone. It was flipped off on the owner's instruction ("remove this")
// while chasing a Google OAuth brand rejection that blamed the "under construction" wording, then
// restored the same evening ("put the test mode warning back but bolder more visible").
//
// Restoring it is also the legally correct state: the MoIT sàn TMĐT registration is still pending,
// and this banner is the visible statement that eno.vn is in TEST OPERATION rather than trading —
// the mitigation a sàn relies on while unregistered. With it off, the site presented as operating
// normally while showing neither the notice nor a "Đã đăng ký Bộ Công Thương" badge (there is no
// registration number to put in one yet).
//
// ⚠️ IF GOOGLE BRAND VERIFICATION IS RESUBMITTED WHILE THIS IS TRUE, expect the same rejection —
// Google requires an app to be production-ready and reads "not yet officially launched" as the
// opposite. The two requirements genuinely conflict; the resolution is the ERC, not this flag.
// Keep the consent screen in Testing mode until then (owner can add test users).
//
// ⚠️ MARKETPLACE ONLY (owner, 2026-08-02: "only for eno.vn no forum") — one of the rare cases where
// gating IS right, and it is not cosmetic. The notice is a claim about a SPECIFIC operator's
// licensing status: it is eno.vn, the licensed Vietnamese sàn TMĐT, whose MoIT registration is
// pending. eno.forum is a separate operator not making that filing, so showing it there would
// assert something untrue about a company this notice does not describe — the same class of error
// as eno.forum carrying "© eno.vn" or the eno.vn wordmark, both fixed earlier today.
//
// This is the exception the standing "every fix ships to both sites" rule allows for explicitly
// (CLAUDE.md) — the owner specified it. Do not widen it to eno.forum without a reason of the same
// kind: a filing eno.forum itself has pending.
export const PRELAUNCH = EDITION === 'marketplace'

/**
 * ⛔ THE VISIBLE BANNER IS OFF — AND IT IS A SEPARATE FLAG FROM THE LEGAL DISCLOSURE ON PURPOSE.
 * Owner, 2026-09-16, pointing at the bar: "remove this from eno.vn also". That is their call to make,
 * and it is one line to reverse.
 *
 * ⚠️ WHAT WAS **NOT** REMOVED WITH IT: `PRELAUNCH` above still gates the Quy chế paragraph on
 * /regulations that says the MoIT sàn TMĐT registration is in progress and the platform trades
 * officially only once it completes. Flipping a single flag would have deleted that paragraph too —
 * a statutory disclosure about a filing that is, as far as this repo knows, still pending. Taking a
 * banner down is the owner's judgement about how the site presents; silently dropping the disclosure
 * while the filing is open is a different act, and not one to perform as a side effect.
 * ⚠️ WHEN THE REGISTRATION NUMBER IS ISSUED: set `PRELAUNCH` false as well and add the number to the
 * Quy chế, which is what that paragraph itself promises readers.
 * ⚠️ THE HELP CENTRE SAYS IT TOO (2026-11-06). The pinned "What is eno.vn" answer (`what-is-eno-vn` in
 * scripts/help-center-seed.json) closes its list on "our e-commerce registration with the Ministry of Industry and
 * Trade is in progress", in both languages. A UI-audit pass dropped that bullet while tightening the answer, with the
 * filing still open, and it was put back the same day: removing a true registration disclosure is not a copy edit.
 * Reword it on the day this flag flips, then run scripts/sync-help-center.ts (an owner-approved prod write).
 */
export const PRELAUNCH_BANNER = false

/**
 * ⛔ THE PDPL IMPACT-ASSESSMENT DOSSIERS ARE **NOT** FILED (2026-10-01) — PER EDITION, because the two
 * editions are different data controllers (OPERATORS above). The processing-impact assessment (PDPL
 * Art 21) and the cross-border transfer assessment (Art 20) are drafts in
 * docs/compliance/pdpl-dossier-draft.md, marked "NOT FILED".
 *
 * /privacy's "Processing outside Vietnam" paragraph reads this (src/app/[lang]/privacy/page.tsx). It
 * used to gate "…file them with the Ministry of Public Security" on OPERATOR_REGISTERED alone — which
 * only says the company certificate exists — so eno.vn claimed a filing that had not happened from the
 * day its ERC was issued (PDPL Art 13 accuracy; ND 330/2026 Art 43.1(đ)).
 *
 * Flip an edition to true ONLY when A05 (Bộ Công an) has acknowledged receipt of BOTH of its dossiers —
 * never on submission alone — and give /privacy's "Last updated" its new date in the same commit.
 */
const PDP_DOSSIERS_FILED_BY: Record<Edition, boolean> = {
  marketplace: false,
  services: false,
}

/** Only a registered operator can have filed anything, whatever the map above says. */
export const PDP_DOSSIERS_FILED = OPERATOR_REGISTERED && PDP_DOSSIERS_FILED_BY[EDITION]

/**
 * ⚠️ CURATED VIETNAMESE LEGAL TEXT AWAITING COUNSEL (2026-10-01). Terms, Privacy, Returns and Prohibited
 * now carry a curated Vietnamese body (Law 122/2025 Art 11 requires the platform's terms in Vietnamese)
 * and render LegalLanguageNote (src/components/legal/legal-language-note.tsx), which reads this. Until
 * the lawyer signs the Vietnamese text off, it is shown as a reviewed-translation draft and NO language
 * is declared authoritative on those pages — declaring an unreviewed translation binding would make any
 * translation error the contract. Flip to true after counsel's written sign-off: the pages then state
 * "Bản tiếng Việt là bản có giá trị pháp lý", matching the Quy chế.
 * ⚠️ /privacy IS ONE OF THEM since its { en, vi } rewrite (2026-10-01): its "the English version of this
 * policy is the authoritative one" note was removed on purpose — do not bring it back.
 */
export const LEGAL_VI_APPROVED = false

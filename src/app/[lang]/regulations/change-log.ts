import { IS_MARKETPLACE, SITE_NAME } from '@/lib/edition'
import { OPERATOR_REGISTERED, PRELAUNCH } from '@/lib/site-legal'
import { LEGAL_BASIS } from '@/lib/compliance/legal-basis'
import { PROHIBITED_AMENDED, PROHIBITED_AMENDMENT } from '@/lib/compliance/legal-amendment'
import { V1, V1_PATHS, V1_SUPERSEDED, V2, V2_PATHS, V2_SUPERSEDED, V3, V3_PATHS, V3_SUPERSEDED, V4, V4_PATHS, V4_SUPERSEDED, V5, V5_PATHS, V5_SUPERSEDED, V6, V6_PATHS, V6_SUPERSEDED, V7, V7_PATHS, V7_SUPERSEDED, V8, V8_PATHS, V8_SUPERSEDED, V9, V9_PATHS, V9_SUPERSEDED, V10, V10_PATHS, V10_SUPERSEDED, V11, V11_PATHS, V11_SUPERSEDED, V12, V12_PATHS, V12_SUPERSEDED, V13, V13_PATHS, V13_SUPERSEDED, V14, V14_PATHS, V14_SUPERSEDED, V15, V15_PATHS, V15_SUPERSEDED } from '@/lib/compliance/legal-archive'

/**
 * ARTICLE 17 OF THE QUY CHẾ — THE CHANGE LOG, AND THE PAGES THAT PRINT IT (owner, 2026-12-04: "fix regulations page … make it
 * fit so in future it wont go over").
 *
 * /regulations had grown to 111,000 characters, and an AI reader cuts a page at about 100,000 (ora.ai "Page token budget"); a third
 * of it was this log. So /regulations prints the entry of the version in force, word for word, and says where the rest is; the log
 * in full is /regulations/changes, and it divides itself ({@link changeLogParts}) as it grows.
 *
 * ⛔ A SPLIT OF THE PAGE, NOT AN AMENDMENT (plan review, 2026-12-04): not a word of the text changed and REGULATIONS_VERSION
 * stayed 13. /regulations must go on saying, in both languages, that Article 17 continues there as part of the version in force
 * (Article 15: "the version in force is always published at /regulations"); regulations-size.test.tsx holds that.
 * ⛔ TOO LONG AGAIN? MOVE TEXT TO ANOTHER PAGE THE SAME WAY. Never shorten or drop a word of the legal text to fit: that is an
 * amendment (Article 15). regulations-size.test.tsx fails before a page can go over.
 * ⛔ WHEN A VERSION IS ARCHIVED (regulations/v<N>), its Article 17 prints every entry up to its own version, typed into that file,
 * like /regulations/v12 and /regulations/v13 (2026-12-08, version 14): never only the one entry the live page prints, and never
 * this live list, which later versions lengthen. regulations-size.test.tsx checks every archive from version 13.
 */
const S = SITE_NAME
/** Law 122/2025 and its implementing Decree 248/2026 — typed once, in legal-basis.ts. */
const LAW = LEGAL_BASIS.ecommerceLaw
const ND248 = LEGAL_BASIS.identityDecree

export type Para = { vi: string; en: string }
/** `version`: the Quy chế version the entry brought in; null for an amendment of /prohibited, which is not a version. */
export type ChangeLogEntry = Para & { version: string | null }

/**
 * ARTICLE 17's ENTRY FOR THE OCTOBER 2026 AMENDMENT (version 2) — one item per substantive edit, numbered
 * here. ⛔ FROZEN SINCE IT WAS PUBLISHED: Article 17 is append-only, so a later amendment gets its own list
 * (CHANGES_V3 below) and never edits this one.
 *
 * ⚠️ EVERY EDIT TO THE TEXT IN FORCE BELONGS IN THIS LIST, including the quiet ones: a change log that
 * omits an edit tells the reader (and MoIT) that the omitted text did not change. The first draft
 * missed four — Article 2's MoIT wording, Article 4's registration duty, Article 10 narrowing the
 * pre-display screening to seller-posted listings, and Article 15's effect clause.
 *
 * ⚠️ PER EDITION, BECAUSE ARTICLES 2, 4 AND 15 ARE. The ERC-authority clause only renders once the
 * operator is registered (eno.forum's operator is not — site-legal.ts), the MoIT test-operation
 * paragraph only on eno.vn under PRELAUNCH, and the MoIT registration duty (Article 4) and re-filing
 * paragraph (Article 15) only on eno.vn (REGISTRATION_DUTY). Claiming an edit on a build that did not
 * get it would put a false statement in the change log of a filed document, so every item takes the
 * same gate as the text it describes.
 */
const CHANGES_V2: Para[] = [
  {
    vi: `cập nhật căn cứ pháp lý tại phần mở đầu và Điều 1 theo ${LAW.vi} và ${ND248.vi}, thay cho Nghị định 52/2013/NĐ-CP và Nghị định 85/2021/NĐ-CP đã hết hiệu lực từ ngày 01/07/2026, và xác định sàn là nền tảng thương mại điện tử trung gian tại Điều 1`,
    en: `update the legal basis in the preamble and Article 1 to the ${LAW.en} and ${ND248.en}, replacing Decree 52/2013/ND-CP and Decree 85/2021/ND-CP, which ceased to have effect on 1 July 2026, and describe the platform in Article 1 as an intermediary e-commerce platform`,
  },
  OPERATOR_REGISTERED
    ? {
        vi: 'bổ sung người đại diện theo pháp luật và cơ quan cấp Giấy chứng nhận đăng ký doanh nghiệp tại Điều 2',
        en: 'add the legal representative and the authority that issued the enterprise registration certificate to Article 2',
      }
    : {
        vi: 'bổ sung mục người đại diện theo pháp luật tại Điều 2',
        en: 'add a legal-representative entry to Article 2',
      },
  ...(IS_MARKETPLACE && PRELAUNCH
    ? [
        {
          vi: 'gọi đúng thủ tục đang thực hiện với Bộ Công Thương tại Điều 2 là đăng ký nền tảng thương mại điện tử trung gian, thay cho “đăng ký website cung cấp dịch vụ thương mại điện tử”',
          en: 'describe the registration in progress with the Ministry of Industry and Trade, in Article 2, as that of an intermediary e-commerce platform rather than of a “website providing e-commerce services”',
        },
      ]
    : []),
  IS_MARKETPLACE
    ? {
        vi: 'nêu nghĩa vụ của đơn vị vận hành tại Điều 4 là đăng ký nền tảng thương mại điện tử trung gian với Bộ Công Thương, thay cho “đăng ký, thông báo website với Bộ Công Thương”',
        en: 'state the operator’s duty in Article 4 as registering the platform with the Ministry of Industry and Trade as an intermediary e-commerce platform, in place of “registering or notifying the website”',
      }
    : {
        vi: 'nêu nghĩa vụ đăng ký, thông báo của đơn vị vận hành tại Điều 4 là các thủ tục với cơ quan nhà nước có thẩm quyền mà pháp luật yêu cầu đối với hoạt động của website, thay cho “đăng ký, thông báo website với Bộ Công Thương”',
        en: 'state the operator’s registration duty in Article 4 as whatever registration or notification the law requires of the website’s activity with the competent state authorities, in place of “registering or notifying the website with the Ministry of Industry and Trade”',
      },
  {
    vi: 'bổ sung quy định về tin đăng liên kết, Đối tác chính thức và Cửa hàng liên kết tại các Điều 1, 3, 7, 10, 11 và 12',
    en: 'add rules on linked listings, Official partners and Linked shops to Articles 1, 3, 7, 10, 11 and 12',
  },
  {
    vi: 'giới hạn việc rà soát tự động trước khi hiển thị tại Điều 10 vào tin do người bán đăng trên sàn (trước đây ghi là mọi tin đăng); mọi tin đăng, kể cả tin đăng liên kết, vẫn được rà soát lại khi có báo cáo',
    en: 'limit the automated screening before display, in Article 10, to listings posted by sellers on the platform (it previously said every listing); every listing, linked listings included, is still re-reviewed when reported',
  },
  {
    vi: 'công khai việc đơn vị vận hành có thể nhận hoa hồng từ một số đối tác và cửa hàng liên kết, bổ sung cách tính theo từng loại phí và thời điểm áp dụng vào nội dung phải công bố về phí đối với người bán, và quy định biểu phí phải được công bố ít nhất 20 ngày trước ngày áp dụng thay vì 5 ngày, tại Điều 8',
    en: 'disclose that the operator may earn a commission from some partners and linked shops, add how each type of fee is calculated and when it applies to what must be published about fees for sellers, and require fees to be published at least 20 days before they apply instead of 5, in Article 8',
  },
  {
    vi: 'bổ sung bảng thời hạn phản hồi ban đầu và thời hạn giải quyết cho từng loại việc tại Điều 12',
    en: 'add a table of first-response and resolution deadlines for each kind of issue to Article 12',
  },
  {
    vi: 'bổ sung các tiêu chí hiển thị tại Điều 14: ưu tiên tin khớp tiêu đề khi tìm kiếm, cách sắp xếp khi tìm theo thương hiệu, xếp xen kẽ theo người bán cùng vị trí dùng chung của eSIM và tin tuyển dụng, danh sách tin đăng trên trang hướng dẫn, mục “Dành cho bạn” và mục “Đã xem gần đây”, tin nổi bật và hoa hồng, đồng thời đính chính rằng tỷ trọng các tiêu chí được công bố tại /legal/ranking',
    en: 'add display criteria to Article 14 — title-match-first search, the ordering of a brand search, interleaving by seller with shared seats for eSIM and job-board listings, the listing panels on guide pages, the “For You” and “Recently viewed” rails, featured listings and commission — and correct the statement about weights, which are published at /legal/ranking',
  },
  IS_MARKETPLACE
    ? {
        vi: 'bổ sung tại Điều 15 việc thực hiện thủ tục sửa đổi, bổ sung đăng ký với Bộ Công Thương sau mỗi lần thay đổi, và quy định mỗi lần sửa đổi, bổ sung có hiệu lực từ ngày ghi tại Điều 17 và thay thế nội dung tương ứng của các phiên bản trước đó (trước đây ghi là Quy chế thay thế các phiên bản trước đó kể từ ngày công bố)',
        en: 'add to Article 15 the re-filing of each change with the Ministry of Industry and Trade, and provide that each amendment takes effect on the date recorded in Article 17 and replaces the corresponding text of earlier versions (it previously said the Regulations replace earlier versions from the day they are published)',
      }
    : {
        vi: 'quy định tại Điều 15 mỗi lần sửa đổi, bổ sung có hiệu lực từ ngày ghi tại Điều 17 và thay thế nội dung tương ứng của các phiên bản trước đó (trước đây ghi là Quy chế thay thế các phiên bản trước đó kể từ ngày công bố)',
        en: 'provide in Article 15 that each amendment takes effect on the date recorded in Article 17 and replaces the corresponding text of earlier versions (it previously said the Regulations replace earlier versions from the day they are published)',
      },
  {
    vi: 'bổ sung Điều 17 này để ghi lại lịch sử sửa đổi, bổ sung, và thống nhất cách gọi “điểm uy tín” (trước đây là “điểm tín nhiệm”) trong toàn văn bản tiếng Việt',
    en: 'add this Article 17 to record the change history, and use one Vietnamese term for the trust score, “điểm uy tín” (previously “điểm tín nhiệm”), throughout the Vietnamese text',
  },
]

/**
 * ARTICLE 17's ENTRY FOR VERSION 3 — the Quy chế-only amendment of Article 14 (UX program 2's search and feed
 * ranking; dates: REGULATIONS_AMENDMENT). Same rule as CHANGES_V2: one item per substantive edit, and the
 * quiet ones too. Article 14 is the same on both editions, so no item takes an edition gate.
 * ⚠️ Every item restates WHAT THE TEXT NOW SAYS and, for an amended sentence, what it said before — a reader
 * of the log should not need the archive (/regulations/v2) to know what changed.
 */
const CHANGES_V3: Para[] = [
  {
    vi: 'sửa đổi đoạn về tìm kiếm bằng từ khoá tại Điều 14: kết quả được xếp theo hai nhóm — trước hết là các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã hoặc thương hiệu của chính tin đó, hoặc trong tên của mục mà tin được đăng, sau đó là các tin cần đến danh mục của tin mới khớp được một trong các từ khoá — mỗi nhóm theo điểm tìm kiếm với tỷ trọng không thay đổi, và các tin bằng điểm nhau chỉ được xếp xen kẽ trong cùng một nhóm (trước đây ghi là các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã, thương hiệu hoặc danh mục của chính tin đó được xếp trước, như một nhóm)',
    en: 'amend the keyword-search paragraph of Article 14: results are ordered in two groups — first the listings whose own title, model or brand, or the name of the aisle they are listed in, contains every search word, then the listings that need their category to match one of the words — each group by the search score, whose weights are unchanged, with listings of equal score interleaved within a group only (it previously put the listings containing every search word in their own title, model, brand or category first, as one group)',
  },
  {
    vi: 'bổ sung tại Điều 14 quy định về các từ chỉ tình trạng hàng hoá, như “cũ”, “đồ cũ”, “đã qua sử dụng”, “second hand” hoặc “used”: các từ này không được dùng để tìm trong nội dung tin đăng và không lọc kết quả theo tình trạng, và một tìm kiếm chỉ gồm những từ này hiển thị các món hàng đang được đăng bán',
    en: 'add to Article 14 the rule on words that describe condition, such as “cũ”, “đồ cũ”, “đã qua sử dụng”, “second hand” or “used”: they are not looked for in listing text and do not filter results by condition, and a search made only of such words shows the items for sale',
  },
  {
    vi: 'bổ sung tại Điều 14 vị trí dùng chung của tin cho thuê xe dẫn từ các nền tảng và cửa hàng cho thuê xe trong lượt xếp xen kẽ theo người bán, vị trí riêng của từng nền tảng, cửa hàng khi người sử dụng mở một mục cho thuê xe, và việc tin tuyển dụng, tin cho thuê xe do thành viên tự đăng trên sàn vẫn giữ vị trí riêng của người đăng',
    en: 'add to Article 14 a shared seat in the seller rotation for vehicle rentals linked from rental platforms and shops, each platform’s or shop’s own seat again when the user opens a vehicle-rental aisle, and that job postings and vehicle rentals members post on the platform themselves keep their poster’s own seat',
  },
  {
    vi: 'bổ sung tại Điều 14 quy định về trang chủ: theo thứ tự mặc định, khi có đủ tin, ít nhất hai trong bốn vị trí đầu tiên và ít nhất bốn trong mười hai vị trí đầu tiên là đồ đã qua sử dụng đang được đăng bán',
    en: 'add to Article 14 the home-page rule: in the default order, where enough such listings exist, at least two of the first four positions and at least four of the first twelve are second-hand goods for sale',
  },
]

/**
 * ARTICLE 17's ENTRY FOR VERSION 4 — the Quy chế-only amendment of Article 14 (owner, 2026-10-28: the home page shows
 * only listings contacted through the platform — src/lib/in-app-listing.ts; dates: REGULATIONS_AMENDMENT). Same rule as
 * CHANGES_V2 and CHANGES_V3: one item per substantive edit, the quiet ones too, each saying what the text now says and,
 * for an amended sentence, what it said before. Article 14 is the same on both editions, so no item takes a gate.
 */
const CHANGES_V4: Para[] = [
  {
    vi: 'bổ sung tại Điều 14 quy định về tin đăng liên hệ qua sàn: phần tin đăng theo thứ tự mặc định ở trang chủ, mục “Doanh nghiệp nổi bật” và các mục tin theo từng danh mục ở trang chủ, cùng mục “Dành cho bạn” ở mọi nơi mục này xuất hiện, không bao gồm tin đăng có nút dẫn người sử dụng sang một trang web khác (mọi tin đăng liên kết theo Điều 3 và tin đăng được đặt chỗ hoặc mua trên trang web riêng của đối tác); các tin này vẫn được hiển thị trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán, và mục “Đã xem gần đây” không thay đổi',
    en: 'add to Article 14 the rule on listings contacted through the platform: the home page’s default feed, its “Outstanding businesses” rail and its per-category rails, and the “For You” rail wherever it appears, do not include listings whose button takes the user to another website (every linked listing under Article 3, and listings booked or bought on a partner’s own website); those listings are still shown in their category, in search results and on the seller’s storefront, and the “Recently viewed” rail is unchanged',
  },
  {
    vi: 'sửa đổi đoạn về đa dạng người bán tại Điều 14: trong mỗi lượt, thứ tự theo điểm được giữ nguyên và việc xếp xen kẽ không ẩn tin nào (trước đây ghi là không tin nào bị ẩn)',
    en: 'amend the seller-diversity paragraph of Article 14: within each round the score order is kept and the interleaving hides no listing (it previously said that no listing is hidden)',
  },
  {
    vi: 'sửa đổi đoạn về mục “Dành cho bạn” tại Điều 14: khi tuỳ chọn cá nhân hoá tắt, mục hiển thị các tin liên hệ qua kênh nhắn tin của sàn đang được quan tâm nhiều, giống nhau với mọi người (trước đây ghi là các tin đang được quan tâm nhiều)',
    en: 'amend the “For You” paragraph of Article 14: with personalisation off, the rail shows the listings contacted through the platform’s messaging that are currently drawing the most interest, the same for everyone (it previously said the listings currently drawing the most interest)',
  },
]

/**
 * VERSION 5's entry (owner, 2026-11-03: partner services and their fees, matching partner.eno.vn). Same rule as the lists
 * above: one item per substantive edit, each saying what the text now says and, for an amended sentence, what it said
 * before. ⛔ eno.vn ONLY: partner.eno.vn sells these, and eno.forum's operator is another (pending) entity that can neither
 * sell them nor issue the invoice — every sentence of version 5 is gated on IS_MARKETPLACE, and eno.forum's Article 17 says
 * its text did not change.
 */
const CHANGES_V5: Para[] = [
  {
    vi: 'bổ sung dịch vụ đối tác — dịch vụ tiếp thị và gửi khách tiềm năng — tại các Điều 1, 3 và 7',
    en: 'add the partner service — the marketing and lead service — to Articles 1, 3 and 7',
  },
  {
    vi: 'sửa đổi Điều 3: Đối tác chính thức chỉ trao đổi với người mua qua kênh nhắn tin trên sàn, trừ với khách do đơn vị vận hành gửi theo dịch vụ đối tác (trước đây không có ngoại lệ này)',
    en: 'amend Article 3: an official partner deals with buyers only through the platform’s messaging, except with customers the operator sends it under the partner service (it previously had no such exception)',
  },
  {
    vi: 'bổ sung biểu phí dịch vụ đối tác tại Điều 8',
    en: 'add the partner service price list to Article 8',
  },
  {
    vi: 'sửa đổi Điều 8: việc tự đăng tin hiện miễn phí (trước đây ghi là việc đăng tin hiện miễn phí), và thời hạn công bố 20 ngày áp dụng cho dịch vụ thu phí khác và khi các mức phí trên thay đổi',
    en: 'amend Article 8: posting one’s own listings is currently free (it previously said posting is currently free), and the 20-day publication period applies to other paid services and to changes in the rates above',
  },
  {
    vi: 'sửa đổi Điều 7: việc hỗ trợ kiểm tra tình trạng còn trống tự nó không khiến đơn vị vận hành trở thành bên cho thuê, bên môi giới hay một bên của hợp đồng thuê (trước đây không có các từ “tự nó”)',
    en: 'amend Article 7: the availability check does not of itself make the operator the landlord, the agent or a party to the tenancy (it previously lacked “of itself”)',
  },
  {
    vi: 'bổ sung tại Điều 10 việc rà soát tự động tin do đơn vị vận hành đăng thay mặt đối tác dịch vụ',
    en: 'add to Article 10 the automated screening of listings the operator posts on a service partner’s behalf',
  },
  {
    vi: 'bổ sung tại Điều 11 trách nhiệm của đơn vị vận hành về việc thực hiện dịch vụ đối tác và về thông tin do chính mình trao đổi',
    en: 'add to Article 11 the operator’s responsibility for performing a partner service and for what it says itself',
  },
  {
    vi: 'bổ sung tại Điều 14 rằng việc trả phí dịch vụ đối tác không đem lại vị trí hiển thị và không phải là tiêu chí xếp hạng',
    en: 'add to Article 14 that paying partner service fees buys no display position and is not a ranking criterion',
  },
]

/**
 * VERSION 6's entry (owner, 2026-11-25: the renters' free availability check was removed from the product — b6750b930 — and
 * then "update legal pages no need to warn users"). Same rule as the lists above: one item per substantive edit, saying what
 * the text now says and what it said before. ⛔ BOTH EDITIONS: Article 7 carried the check on eno.vn and eno.forum alike, so
 * this entry renders on both; only the "of itself" words were eno.vn's (version 5), and the quote of the old text takes the
 * same gate. "5" is the limit version 5 printed (RENTAL_CHECK_MAX_ITEMS then): history, typed as it was.
 */
const CHANGES_V6: Para[] = [
  {
    vi: `sửa đổi đoạn về tin đăng liên kết tại Điều 7: bỏ quy định về việc hỗ trợ kiểm tra tình trạng còn trống của tin cho thuê — đơn vị vận hành không còn cung cấp việc hỗ trợ này (trước đây ghi là đối với tin cho thuê, kể cả tin đăng liên kết, người sử dụng đã đăng nhập có thể nhờ đơn vị vận hành kiểm tra tình trạng còn trống của tối đa 5 tin mỗi lần, miễn phí, câu trả lời được gửi trong mục tin nhắn của người sử dụng, và việc hỗ trợ này ${IS_MARKETPLACE ? 'tự nó ' : ''}không khiến đơn vị vận hành trở thành bên cho thuê, bên môi giới hay một bên của hợp đồng thuê)`,
    en: `amend the linked-listings paragraph of Article 7: remove the rule on help checking whether rentals are still available — the operator no longer offers that help (it previously said that for rentals, linked ones included, a signed-in user may ask the operator to check whether up to 5 of them are still available, free of charge, that the answer arrives in the user’s messages, and that the help does not ${IS_MARKETPLACE ? 'of itself ' : ''}make the operator the landlord, the agent or a party to the tenancy)`,
  },
]

/**
 * VERSION 7's entry (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our
 * internal tool reach app"). Same rule as the lists above: one item per substantive edit, saying what the text now says and
 * what it said before. ⛔ BOTH EDITIONS: Article 2 printed AFFILIATION on eno.vn and eno.forum alike, so this entry renders
 * on both. ⛔ IT NAMES NO DOMAIN — "another website", "that website": the owner's word is "no more eno.forum" on eno.vn,
 * and Article 17 is part of the live text. The words removed, the domain included, are at /regulations/v6. The "it
 * previously said" part restates all three of AFFILIATION's sentences (the relationship, each site answering for its own
 * domain, a licensed partner as the provider of record) — the whole paragraph went.
 */
const CHANGES_V7: Para[] = [
  {
    vi: `sửa đổi Điều 2: bỏ đoạn về website liên kết cùng thuộc nhóm thương hiệu ENO — website đó không còn là website công khai liên kết với sàn (trước đây ghi là ${S} và một website khác là hai website liên kết, cùng thuộc nhóm thương hiệu ENO; mỗi website công bố thông tin đơn vị vận hành, điều khoản và thông báo pháp lý riêng, và chỉ chịu trách nhiệm đối với các dịch vụ được cung cấp trên tên miền của mình; dịch vụ do đối tác thứ ba có giấy phép cung cấp thì đối tác đó được nêu rõ tại trang cung cấp dịch vụ và là bên chịu trách nhiệm cung cấp dịch vụ, website chỉ đóng vai trò nền tảng trung gian)`,
    en: `amend Article 2: remove the paragraph on a related website in the same ENO brand family — that website is no longer a public sister site of the platform (it previously said that ${S} and another website are related websites in the same ENO brand family; that each publishes its own operator details, terms and legal notices and is responsible only for the services offered on its own domain; and that where a service is provided by a licensed third-party partner, that partner is identified on the page offering it and is the provider of record, the site acting as an intermediary platform)`,
  },
]

/**
 * VERSION 8's entry (owner, 2026-11-29: Google AdSense display ads — "best integrated into product feed like our ads", "also in
 * most clicked pages inline ad not annoying one", "you can put in all pages actually to future proof"; only with Advertising
 * consent). Same rule as the lists above: one item per substantive edit, saying what the text now says and, for an amended
 * sentence, what it said before. ⛔ BOTH EDITIONS: Article 14 is the same on eno.vn and eno.forum, so this entry renders on
 * both. Item (2) is the correction the AdSense paragraph forced: a paragraph that now describes paid display advertising
 * could not go on saying no display position is sold — and eno's own ads (src/lib/ads, /advertising-policy) had made that
 * untrue already.
 */
const CHANGES_V8: Para[] = [
  {
    vi: 'bổ sung tại Điều 14 quy định về quảng cáo hiển thị của Google: website của sàn hiển thị quảng cáo hiển thị trả phí của bên thứ ba qua dịch vụ Google AdSense, tách biệt với việc sắp xếp tin đăng — chỉ trên website, tại các vị trí cố định có gắn nhãn “Quảng cáo” (một hàng riêng ở cuối mỗi trang gồm 12 thẻ trong danh sách tin đăng ở trang chủ, trang danh mục và trang kết quả tìm kiếm, và một vị trí trên các trang nội dung công khai), không xuất hiện trên các trang văn bản pháp lý, các trang tài khoản và tại gian hàng của người bán; quảng cáo này không phải là tin đăng, không được xếp hạng cùng tin đăng và không làm thay đổi thứ tự hiển thị của tin đăng; mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense; đơn vị vận hành chặn các nhóm quảng cáo và bên quảng cáo không phù hợp, rà soát quảng cáo, và gỡ hoặc chặn một quảng cáo trong vòng 24 giờ khi nhận được yêu cầu hợp lệ',
    en: 'add to Article 14 the rule on Google display ads: the platform’s website shows paid third-party display advertising through Google AdSense, separate from the ranking of listings — on the website only, in fixed places labelled “Advertisement” (one separate row at the end of each page of 12 cards in the listing grids of the home page, category pages and search results, and one place of public content pages), never on the legal pages, account pages or a seller’s storefront; these ads are not listings, are never ranked among listings and never change the order in which listings are shown; Google’s ad code loads only for a user who has switched on “Advertising” in the cookie settings under the notice that names Google AdSense; the operator blocks categories and advertisers that do not belong on the platform, reviews ads, and removes or blocks an ad within 24 hours of a valid request',
  },
  {
    vi: 'sửa đổi đoạn về tin nổi bật, quảng cáo và hoa hồng tại Điều 14: không ai có thể trả phí để nâng điểm xếp hạng của tin đăng, và quảng cáo do đơn vị vận hành bán — quảng cáo của bên quảng cáo và tin đăng mà cửa hàng trả phí để quảng bá — chỉ hiển thị tại các vị trí và theo các quy định công bố tại /advertising-policy, luôn được gắn nhãn “Quảng cáo” và không làm thay đổi điểm xếp hạng của tin đăng nào (trước đây ghi là hiện không có vị trí hiển thị nào được bán hay trả phí để nâng thứ hạng, và nếu sau này có, vị trí đó được gắn nhãn “Quảng cáo” hoặc “Tin ưu tiên” ngay tại chỗ hiển thị)',
    en: 'amend the featured-listings, advertising and commission paragraph of Article 14: no one can pay to raise a listing’s ranking score, and the advertising the operator sells itself — advertisers’ own ads and listings a shop pays to promote — appears only in the positions and under the rules published at /advertising-policy, is always labelled “Ad” and changes no listing’s ranking score (it previously said that no display position is currently sold and no one can pay to rank higher, and that if that changes, such positions are labelled “Advertisement” or “Promoted” where they appear)',
  },
]

/**
 * VERSION 9's entry (owner, 2026-11-30: "no need to ask just serve everyone" — Google's ads for every visitor of the website,
 * the same day as version 8). Same rule as the lists above: one item per substantive edit, saying what the text now says and
 * what it said before. ⛔ BOTH EDITIONS, like version 8's. Only the controls paragraph changed: where the ads appear, the
 * labels, the blocks, the reviews and the 24-hour removal are version 8's words, unchanged.
 */
const CHANGES_V9: Para[] = [
  {
    vi: 'sửa đổi đoạn về cách hiển thị quảng cáo của Google tại Điều 14: quảng cáo của Google được hiển thị cho mọi người truy cập website, tại cùng các vị trí cố định có gắn nhãn; với người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense, Google có thể cá nhân hóa quảng cáo bằng cookie của Google, còn mọi người sử dụng khác thấy quảng cáo không được cá nhân hóa, Google vẫn dùng cookie của Google để ngăn chặn gian lận, giới hạn số lần hiển thị và lập báo cáo tổng hợp; khi tắt mục “Quảng cáo”, quảng cáo từ đó trở đi không được cá nhân hóa (trước đây ghi là mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo”, với mọi người sử dụng khác cùng vị trí đó hiển thị thông tin về dịch vụ quảng cáo của chính sàn và không có yêu cầu nào được gửi tới Google, và khi tắt mục “Quảng cáo”, quảng cáo của Google ngừng hiển thị chậm nhất từ trang tiếp theo được mở)',
    en: 'amend the paragraph of Article 14 on how Google’s ads are shown: Google’s ads are shown to every visitor of the website, in the same fixed, labelled places; for a user who has switched on “Advertising” in the cookie settings under the notice that names Google AdSense, Google may personalise the ads with its cookies, and every other user sees non-personalised ads, for which Google still uses its cookies to prevent fraud, limit how often an ad is shown and report in aggregate; switching “Advertising” off makes the ads non-personalised from then on (it previously said that Google’s ad code loads only for a user who has switched on “Advertising”, that for every other user the same place shows information about the platform’s own advertising and nothing is requested from Google, and that switching “Advertising” off stops Google’s ads from the next page opened at the latest)',
  },
]

/**
 * VERSION 10's entry (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same slots as website", "No
 * prompt, non-personalised"; legal "Immediate" — the same day as versions 8 and 9). Same rule as the lists above: one item per
 * substantive edit, saying what the text now says and, for an amended sentence, what it said before. ⛔ BOTH EDITIONS, like
 * versions 8's and 9's. Item (1) is the places paragraph (website only → the website and, from the named app versions, the
 * apps); item (2) adds the apps' rule to the controls paragraph, whose website sentences are version 9's, unchanged.
 */
const CHANGES_V10: Para[] = [
  {
    vi: 'sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14: website và ứng dụng di động của sàn hiển thị quảng cáo của Google — trong ứng dụng, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, qua Google Mobile Ads SDK được tích hợp trong ứng dụng (WebView API for Ads của Google), tại cùng các vị trí cố định có gắn nhãn như trên website; quảng cáo không xuất hiện trong các phiên bản ứng dụng trước đó, cũng như trong các trang mà ứng dụng mở trong một khung riêng hoặc trong trình duyệt tích hợp của ứng dụng (trước đây ghi là quảng cáo này chỉ xuất hiện trên website, không xuất hiện trong ứng dụng di động của sàn)',
    en: 'amend the paragraph of Article 14 on Google display ads: the platform’s website and mobile apps show Google’s ads — in the apps from iOS app version 1.4 and Android app version 1.0.6, through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), in the same fixed, labelled places as on the website; they never appear in earlier app versions, nor in pages an app opens in a separate sheet or in its in-app browser (it previously said that these ads appear on the website only, never in the platform’s mobile apps)',
  },
  {
    vi: 'bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về quảng cáo trong ứng dụng: từ các phiên bản nêu trên, quảng cáo của Google trong ứng dụng luôn là quảng cáo không được cá nhân hóa — ứng dụng luôn tắt mục “Quảng cáo”, bất kể lựa chọn đã lưu, và ứng dụng trên iPhone không bao giờ xin quyền theo dõi của Apple — và Google nhận các dữ liệu được liệt kê, trong đó có mã định danh thiết bị (trên Android có mã nhận dạng quảng cáo; trên iPhone là mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo IDFA của Apple), để hiển thị quảng cáo, ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp',
    en: 'add to the paragraph of Article 14 on how Google’s ads are shown the rule for the apps: from those versions, Google’s ads in the apps are always non-personalised — the apps keep “Advertising” switched off whatever is stored, and the iPhone app never asks for Apple’s permission to track — and Google receives the data listed, device identifiers among it (on Android, the advertising ID; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier, the IDFA), to show the ads, prevent fraud and invalid traffic, limit how often an ad is shown and report in aggregate',
  },
]

/**
 * VERSION 11's entry (owner, 2026-11-30: "adsense study it well for maximum profitability and least annoyingness … no more than
 * 1 ad per 10 products scrolled" → "a 2-card-wide native ad card" — the same day as versions 8 to 10). Same rule as the lists
 * above: one item per substantive edit, saying what the text now says and what it said before. ⛔ BOTH EDITIONS, like
 * versions 8's to 10's. Only the places paragraph changed; the apps sentence and the controls paragraph are version 10's.
 */
const CHANGES_V11: Para[] = [
  {
    vi: 'sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, một hàng ngang sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ ba, một thẻ quảng cáo rộng bằng hai thẻ tin đăng (rộng hết màn hình trên điện thoại) ở đầu mỗi nhóm 10 tin đăng, để giữa hai quảng cáo luôn có ít nhất 10 tin đăng; ở chế độ xem danh sách, một hàng sau mỗi 10 tin đăng; không có quảng cáo ở chế độ xem bản đồ và chế độ xem video, trong danh mục Dịch vụ và các mục con của danh mục này, hay trong kết quả tìm kiếm dịch vụ thị thực, xuất nhập cảnh, giấy phép hoặc pháp lý; tại các vị trí trong danh sách tin đăng, Google có thể hiển thị quảng cáo trong bảng tin (quảng cáo gốc) mang giao diện của danh sách tin, hoặc quảng cáo hiển thị; mỗi vị trí là một khoảng trống được trang dành sẵn trước khi quảng cáo được hiển thị, và Google còn tự gắn dấu hiệu quảng cáo của mình (như nhãn “Ad” hoặc biểu tượng AdChoices) (trước đây ghi là trong danh sách tin đăng, quảng cáo chiếm một hàng riêng ở cuối mỗi trang gồm 12 thẻ, tại các vị trí có kích thước cố định)',
    en: 'amend the paragraph of Article 14 on Google display ads, on where the ads sit in the listing feeds: in the grid view, one row after the first page of 12 cards, then, from the third page of listings, an ad card two listing cards wide (the full width of a phone screen) at the start of each block of 10 listings, so that at least 10 listings always separate two ads; in the list view, one row after every 10 listings; none in the map or video views, in the Services category or its aisles, or in the results of a search for visa, immigration, permit or legal services; in the listing feeds Google may show an in-feed (native) ad that takes the look of the feed, or a display ad; each place is a space the page sets aside before an ad is shown, and Google adds its own ad marking (such as an “Ad” badge or the AdChoices icon) (it previously said that in the listing grids the ads take one separate row at the end of each page of 12 cards, in places of a fixed size)',
  },
]

/**
 * VERSION 12's entry (owner, 2026-12-02: "make it a year only info no photos", then "same day", and "ok" to the wording). Same
 * rule as the lists above. ⛔ BOTH EDITIONS: Articles 4 and 13 are the same on both.
 */
const CHANGES_V12: Para[] = [
  {
    vi: 'bổ sung vào nghĩa vụ lưu trữ của đơn vị vận hành tại Điều 4: thông tin của tin đăng đã gỡ được lưu giữ theo thời hạn nêu tại Điều 13',
    en: 'add to the operator’s duty to retain records in Article 4 that information in removed listings is kept for the period set out in Article 13',
  },
  {
    vi: 'sửa đổi thời hạn lưu giữ tại Điều 13: thông tin của tin đăng đã gỡ khỏi sàn được lưu giữ 01 năm kể từ ngày gỡ, chỉ dưới dạng văn bản; hình ảnh và video được xóa chậm nhất khi hết thời hạn này; hồ sơ giao dịch, hợp đồng (gồm nội dung văn bản của tin đăng có giao dịch mua bán, đặt mua hoặc thỏa thuận được ghi nhận trên sàn) và các hồ sơ khác về hoạt động của sàn được lưu giữ tối thiểu 3 năm kể từ ngày phát sinh; dữ liệu cần cho báo cáo, tranh chấp đang mở hoặc yêu cầu của cơ quan nhà nước được giữ cho đến khi giải quyết xong (trước đây ghi là hồ sơ, chứng từ liên quan đến hoạt động của sàn được lưu trữ tối thiểu 3 năm kể từ ngày phát sinh theo quy định)',
    en: 'amend the retention periods in Article 13: information in listings removed from the platform is kept for 1 year from removal, as text only, and their photos and videos are deleted by the end of that year at the latest; transaction and contract records (including the text of a listing whose sale, order or agreement was recorded on the platform), and other records of the platform’s operation, are kept for at least 3 years from the date they arise; anything needed for an open report, dispute or request from the authorities is kept until it is settled (it previously said that records relating to the platform’s operation are retained for at least 3 years from the date they arise, as required)',
  },
]

/**
 * VERSION 13's entry (owner, 2026-12-03: "also double the frequency of adds and make the remove ads button that will pop out
 * nicely …", "look for more creative places to place ads", "both on mobile and desktop apps also if user clicks button and goes
 * back without signing in to google to prefer or is not in the list put ads back on for that user"). Same rule as the lists
 * above. ⛔ BOTH EDITIONS, like versions 8's to 11's. Items (1) and (2) are the places paragraph; item (3) adds the “Remove ads”
 * rule to the controls paragraph, whose other sentences are versions 9's and 10's, unchanged.
 */
const CHANGES_V13: Para[] = [
  {
    vi: 'sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, một hàng ngang sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ hai, một thẻ quảng cáo sau mỗi nhóm 6 tin đăng — chiếm trọn một hàng của lưới trên điện thoại và máy tính bảng, rộng bằng hai thẻ tin đăng trên màn hình rộng — để giữa hai quảng cáo luôn có ít nhất 6 tin đăng; ở chế độ xem danh sách, một hàng sau mỗi 6 tin đăng (trước đây ghi là từ trang tin đăng thứ ba, một thẻ quảng cáo rộng bằng hai thẻ tin đăng, rộng hết màn hình trên điện thoại, ở đầu mỗi nhóm 10 tin đăng, để giữa hai quảng cáo luôn có ít nhất 10 tin đăng, và ở chế độ xem danh sách, một hàng sau mỗi 10 tin đăng)',
    en: 'amend the paragraph of Article 14 on Google display ads, on where the ads sit in the listing feeds: in the grid view, one row after the first page of 12 cards, then, from the second page of listings, one ad card after each block of 6 listings — a whole row of the grid on phones and tablets, two listing cards wide on a wide screen — so that at least 6 listings always separate two ads; in the list view, one row after every 6 listings (it previously said that, from the third page of listings, an ad card two listing cards wide, the full width of a phone screen, stands at the start of each block of 10 listings, so that at least 10 listings always separate two ads, and that the list view has one row after every 10 listings)',
  },
  {
    vi: 'sửa đổi cùng đoạn đó, về vị trí quảng cáo trên các trang nội dung công khai: tối đa ba vị trí trong nội dung của bài hướng dẫn và bài viết, thêm một vị trí bên cạnh phần cuối bài đối với bài dài trên màn hình rộng; tối đa hai vị trí trên trang tin đăng, trang giới thiệu theo chủ đề, trang giá theo mẫu sản phẩm và trang danh sách bài hướng dẫn; một vị trí trên công cụ và trang tính toán, bài trợ giúp và trang trường học (trước đây ghi là một vị trí trên mỗi trang, và không nêu công cụ, trang tính toán và trang danh sách bài hướng dẫn)',
    en: 'amend the same paragraph, on where the ads sit on public content pages: up to three places in the text of a guide or article, and one more beside the end of a long one on a wide screen; up to two on a listing page, a topic page, a model price page and the list of guides; one on a calculator or tool, a help article and a school page (it previously said one place per page, and did not name calculators, tools and the list of guides)',
  },
  {
    vi: `bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về nút “Tắt quảng cáo” bên cạnh mỗi quảng cáo: quảng cáo của Google chỉ được tắt trong trình duyệt hoặc ứng dụng nơi người sử dụng đã nhấn nút này khi Google xác nhận ${S} đã được thêm vào, hoặc đã có sẵn trong, mục yêu thích của người sử dụng trên Google (trước đây đoạn này không nêu nút “Tắt quảng cáo”)`,
    en: `add to the paragraph of Article 14 on how Google’s ads are shown the rule on the “Remove ads” button beside each ad: Google’s ads are turned off in the browser or app where the user pressed it only when Google confirms that ${S} was added to, or was already in, the user’s Google favorites (the paragraph previously did not mention the “Remove ads” button)`,
  },
]

/**
 * VERSION 14's entry (owner, 2026-12-08: "both go now" — who may review a seller, and when). Same rule as the lists above: one
 * item per substantive edit, saying what the text now says and, for an amended sentence, what it said before. ⛔ BOTH EDITIONS:
 * Articles 6 and 7 are the same on both. Item (1) is Article 6's rights sentence; (2) and (3) are the two paragraphs it now points
 * to — B, the buyer's "I bought this", and A, "Chatted with this seller"; (4) is Article 7's Step 6.
 */
const CHANGES_V14: Para[] = [
  {
    vi: 'sửa đổi quyền của người mua tại Điều 6: người mua được đánh giá người bán theo hai đoạn tiếp theo của Điều này (trước đây ghi là người mua được đánh giá người bán sau khi giao dịch hoàn tất)',
    en: 'amend the buyers’ rights in Article 6: a buyer may review a seller as set out in the two paragraphs that follow (it previously said that a buyer may review a seller after a completed transaction)',
  },
  {
    vi: 'bổ sung tại Điều 6 đoạn về đánh giá sau giao dịch: người mua được đánh giá người bán sau khi giao dịch hoàn tất; trong cuộc trò chuyện giữa hai bên trên sàn, người mua có thể yêu cầu người bán xác nhận việc mua hàng, thuê, học hoặc sử dụng dịch vụ đã diễn ra, và khi người bán xác nhận, giao dịch được coi là đã hoàn tất và được cả hai bên xác nhận; đánh giá sau khi mua hàng, kể cả khi người bán xác nhận việc mua theo yêu cầu của người mua, được ghi “Người mua đã xác minh” và được tính vào điểm uy tín của người bán, còn đánh giá sau khi việc thuê, học hoặc sử dụng dịch vụ đã được xác nhận thì không',
    en: 'add to Article 6 the paragraph on reviews after a transaction: a buyer may review a seller after a completed transaction; in their conversation on the platform the buyer may ask the seller to confirm that a purchase, rental, lesson or service took place, and once the seller confirms, the transaction counts as completed and confirmed by both parties; a review after a purchase, including one the seller confirmed at the buyer’s request, reads “Verified buyer” and counts toward the seller’s trust score, and one after a confirmed rental, lesson or service does not',
  },
  {
    vi: 'bổ sung tại Điều 6 đoạn về đánh giá cuộc trò chuyện: người mua cũng được đánh giá cách người bán trao đổi với mình trong một cuộc trò chuyện trên sàn chưa ghi nhận giao dịch nào, khi người mua đã nhắn ít nhất 2 tin trong cuộc trò chuyện đó, tin nhắn trả lời đầu tiên của người bán trong cuộc trò chuyện đó đã được gửi từ ít nhất 3 ngày trước, tài khoản của người mua đã được tạo từ ít nhất 7 ngày trước hoặc có số điện thoại đã xác minh, tin đăng chưa được đánh dấu đã bán cho người mua, trong cuộc trò chuyện chưa ghi nhận đề nghị giá được chấp nhận, yêu cầu xác nhận hay xác nhận nào, người mua chưa cho biết mình không mua, và người mua chưa để lại đánh giá như vậy cho người bán đó; đánh giá này được ghi “Đã trò chuyện với người bán”, được hiển thị cùng các đánh giá của người bán nhưng không được tính vào điểm đánh giá, số lượt đánh giá hiển thị hay điểm uy tín của người bán, và là đánh giá duy nhất của cuộc trò chuyện đó',
    en: 'add to Article 6 the paragraph on reviews of a conversation: a buyer may also rate how a seller dealt with them in a conversation on the platform where no transaction is recorded, once the buyer has written at least twice in that conversation, the seller’s first reply in that conversation is at least 3 days old, if the buyer’s account is at least 7 days old or has a verified phone number, the listing has not been marked sold to the buyer, no accepted offer, request or confirmation is recorded in the conversation, the buyer has not said they did not buy, and the buyer has not already left such a review of that seller; such a review reads “Chatted with this seller”, is shown with the seller’s reviews but counts neither in the seller’s shown rating and number of reviews nor toward the trust score, and remains that conversation’s only review',
  },
  {
    vi: 'sửa đổi Bước 6 tại Điều 7: sau giao dịch, người bán đánh dấu tin đã bán, hoặc xác nhận trong cuộc trò chuyện việc mua hàng, thuê, học hoặc sử dụng dịch vụ đã diễn ra, và người mua có thể đánh giá người bán theo Điều 6 (trước đây ghi là người bán đánh dấu tin đã bán và người mua có thể đánh giá người bán)',
    en: 'amend Step 6 of Article 7: afterwards the seller marks the listing sold, or confirms in the conversation that the purchase, rental, lesson or service took place, and the buyer may review the seller as set out in Article 6 (it previously said that the seller marks the listing sold and the buyer may review the seller)',
  },
]

/**
 * VERSION 15's entry (owner, 2027-01-01: "now double the amount of ads everywhere so we can promote add to google favorites
 * button"). Same rule as the lists above. ⛔ BOTH EDITIONS: Article 14 is the same on both.
 */
const CHANGES_V15: Para[] = [
  {
    vi: 'sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, từ trang tin đăng thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 4 tin đăng (trên máy tính bảng hiển thị ba tin mỗi hàng, sau 3 hoặc 6 tin để các hàng luôn đầy đủ), để hai quảng cáo không bao giờ đứng liền nhau; ở chế độ xem danh sách, một hàng sau mỗi 4 tin đăng (trước đây ghi là một thẻ quảng cáo sau mỗi nhóm 6 tin đăng, chiếm trọn một hàng của lưới trên điện thoại và máy tính bảng, rộng bằng hai thẻ tin đăng trên màn hình rộng, để giữa hai quảng cáo luôn có ít nhất 6 tin đăng, và một hàng sau mỗi 6 tin đăng)',
    en: 'amend the paragraph on Google display ads in Article 14, on the places in the listing feeds: in the grid view, from the second page of listings, one full-width ad row after each block of 4 listings (on a tablet that shows three listings across, after 3 or 6, so that the rows stay complete), so that two ads are never next to each other; in the list view, one row after every 4 listings (it previously said one ad card after each block of 6 listings, a whole row of the grid on phones and tablets and two listing cards wide on a wide screen, so that at least 6 listings always separate two ads, and one row after every 6 listings)',
  },
  {
    vi: 'sửa đổi cùng đoạn đó, về vị trí quảng cáo trên các trang nội dung công khai: tối đa sáu vị trí trong nội dung của bài hướng dẫn và bài viết; tối đa bốn vị trí trên trang giới thiệu theo chủ đề và trang danh sách bài hướng dẫn; tối đa ba vị trí trên trang tin đăng, thêm vị trí sau mục “Đã xem gần đây”, và trang giá theo mẫu sản phẩm; tối đa hai vị trí trên công cụ và trang tính toán (trước đây ghi là tối đa ba vị trí trong bài hướng dẫn và bài viết, tối đa hai vị trí trên trang tin đăng, trang giới thiệu theo chủ đề, trang giá theo mẫu sản phẩm và trang danh sách bài hướng dẫn, và một vị trí trên công cụ và trang tính toán)',
    en: 'amend the same paragraph, on the places on public content pages: up to six in the text of a guide or article; up to four on a topic page and the list of guides; up to three on a listing page, the new one after the “Recently viewed” row, and a model price page; up to two on a calculator or tool (it previously said up to three in a guide or article, up to two on a listing page, a topic page, a model price page and the list of guides, and one on a calculator or tool)',
  },
]

/**
 * VERSION 16's entry (owner, 2027-01-01, a screenshot of two ads one paragraph apart: "why ads are not placed nicely why 1 after another
 * … not too annoying but best practices"). Same rule as the lists above. ⛔ BOTH EDITIONS: Article 14 is the same on both.
 */
const CHANGES_V16: Para[] = [
  {
    vi: 'sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, từ trang tin đăng thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại và sau mỗi nhóm 12 tin đăng trên màn hình rộng hơn; ở chế độ xem danh sách, một hàng sau mỗi 8 tin đăng (trước đây ghi là một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 4 tin đăng ở chế độ xem lưới (trên máy tính bảng hiển thị ba tin mỗi hàng, sau 3 hoặc 6 tin để các hàng luôn đầy đủ), và một hàng sau mỗi 4 tin đăng ở chế độ xem danh sách)',
    en: 'amend the paragraph on Google display ads in Article 14, on the places in the listing feeds: in the grid view, from the second page of listings, one full-width ad row after each block of 6 listings on a phone and of 12 listings on a wider screen; in the list view, one row after every 8 listings (it previously said one full-width ad row after each block of 4 listings in the grid view (on a tablet that shows three listings across, after 3 or 6, so that the rows stay complete), and one row after every 4 listings in the list view)',
  },
  {
    vi: 'sửa đổi cùng đoạn đó, về vị trí quảng cáo trên các trang nội dung công khai: tối đa hai vị trí trên trang tin đăng, bỏ vị trí sau mục “Đã xem gần đây”, và trang giá theo mẫu sản phẩm (trước đây ghi là tối đa ba vị trí)',
    en: 'amend the same paragraph, on the places on public content pages: up to two on a listing page, without the one after the “Recently viewed” row, and on a model price page (it previously said up to three)',
  },
]

const numbered = (changes: Para[], lang: 'vi' | 'en') => changes.map((c, i) => `(${i + 1}) ${c[lang]}`).join('; ')

// ⚠️ APPEND-ONLY. One dated entry per amendment, newest last; never rewrite an old entry. Dates are
// typed, not computed, so nothing here can drift in prerendered HTML.
// The 2026-10 entry was re-dated ON ITS OWN PUBLICATION DAY (owner, 2026-10-01: in force at once, no
// announcement — LEGAL_AMENDMENT.immediate): it first said "published 01/10, in force 07/10; until then
// version 1 applies". One date now, because it was published and took effect the same day.
// ⚠️ ITS DATE NOW COMES FROM V1_SUPERSEDED (legal-archive.ts) — a literal 01/10/2026 since LEGAL_AMENDMENT
// moved on to the Terms' version 3 (2026-10-07), so this entry can never take a later amendment's date.
// Its words are unchanged.
// VERSION 3's entry (2026-10-05) is the second — immediate like version 2, so it has one date too. Dated
// through V2_SUPERSEDED for the same reason — literals since version 4 re-used REGULATIONS_AMENDMENT (2026-10-28).
// VERSION 4's entry is the last (after the /prohibited entry below — newest last), dated through V3_SUPERSEDED.
// ⛔ THE THIRD ENTRY IS eno.vn's ONLY, AND IT IS NOT A VERSION (owner, 2026-10-14: the e-Visa listing rules join
// eno.vn's /prohibited, "dated amendment, 5-day notice"). /prohibited is an inseparable part of these Regulations
// (Articles 9 and 16) and Article 15 dates every amendment here, so the list's own amendment is logged — with
// its window, from PROHIBITED_AMENDMENT — while Articles 1–16 and the version number stay as they are (codex +
// opus, plan review). eno.forum's list carried these rules since August: its copy changed only editorially (the
// curated Vietnamese, the note about eno.vn), so it logs nothing. Made immediate on its publication day (owner,
// 2026-10-15: "apply from now no need for warning"), so it carries one date. ⛔ Before PROHIBITED_AMENDMENT is re-used,
// type this entry's dates as literals (the record's own note says the same of /prohibited).
export const CHANGE_LOG: ChangeLogEntry[] = [
{
  version: '2',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V1_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V1}) được lưu tại ${V1_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V2, 'vi')}.`,
  en: `Amendments published on and in force from ${V1_SUPERSEDED.inForceEn}; the previous text (version ${V1}) is archived at ${V1_PATHS.regulations}. They: ${numbered(CHANGES_V2, 'en')}.`,
},
{
  version: '3',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V2_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V2}) được lưu tại ${V2_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V3, 'vi')}.`,
  en: `Amendments published on and in force from ${V2_SUPERSEDED.inForceEn}; the previous text (version ${V2}) is archived at ${V2_PATHS.regulations}. They: ${numbered(CHANGES_V3, 'en')}.`,
},
...(IS_MARKETPLACE
  ? [
      // Immediate since the owner's "apply from now" (2026-10-15): one date, the shape the version entries have.
      PROHIBITED_AMENDMENT.immediate
        ? {
            version: null,
            vi: `Sửa đổi, bổ sung Danh mục hàng hoá, dịch vụ cấm đăng — một phần không tách rời của Quy chế này theo Điều 9 và Điều 16 — được công bố và có hiệu lực từ ngày ${PROHIBITED_AMENDED.inForceVi}: bổ sung mục “Dịch vụ thị thực và xuất nhập cảnh — quy định bổ sung” tại /prohibited, gồm các quy định riêng đối với tin đăng dịch vụ thị thực và xuất nhập cảnh. Các điều khoản của Quy chế này và số phiên bản không thay đổi.`,
            en: `An amendment to the list of prohibited goods and services — an inseparable part of these Regulations under Articles 9 and 16 — published on and in force from ${PROHIBITED_AMENDED.inForceEn}: it adds the section “Visa & immigration services — extra rules” at /prohibited, the rules that apply to visa and immigration service listings. The articles of these Regulations and their version number are unchanged.`,
          }
        : {
            version: null,
            vi: `Sửa đổi, bổ sung Danh mục hàng hoá, dịch vụ cấm đăng — một phần không tách rời của Quy chế này theo Điều 9 và Điều 16 — được công bố ngày ${PROHIBITED_AMENDED.publishedVi} và có hiệu lực từ ngày ${PROHIBITED_AMENDED.inForceVi}: bổ sung mục “Dịch vụ thị thực và xuất nhập cảnh — quy định bổ sung” tại /prohibited, gồm các quy định riêng đối với tin đăng dịch vụ thị thực và xuất nhập cảnh. Trước ngày có hiệu lực, Danh mục được áp dụng mà không có các quy định này. Các điều khoản của Quy chế này và số phiên bản không thay đổi.`,
            en: `An amendment to the list of prohibited goods and services — an inseparable part of these Regulations under Articles 9 and 16 — published on ${PROHIBITED_AMENDED.publishedEn} and in force from ${PROHIBITED_AMENDED.inForceEn}: it adds the section “Visa & immigration services — extra rules” at /prohibited, the rules that apply to visa and immigration service listings. Before it takes effect, the list applies without those rules. The articles of these Regulations and their version number are unchanged.`,
          },
    ]
  : []),
// VERSION 4's entry (owner, 2026-10-28) — immediate like versions 2 and 3, so one date. Dated through V3_SUPERSEDED:
// REGULATIONS_AMENDMENT's dates today, a literal once a version 5 re-uses that record (legal-archive.test.ts).
{
  version: '4',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V3_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V3}) được lưu tại ${V3_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V4, 'vi')}.`,
  en: `Amendments published on and in force from ${V3_SUPERSEDED.inForceEn}; the previous text (version ${V3}) is archived at ${V3_PATHS.regulations}. They: ${numbered(CHANGES_V4, 'en')}.`,
},
// VERSION 5's entry (owner, 2026-11-03) — immediate: "all take effect once we deploy", so one date. Dated through
// V4_SUPERSEDED: a literal 03/11/2026 since version 6 re-used REGULATIONS_AMENDMENT.
IS_MARKETPLACE
  ? {
      version: '5',
      vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V4_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V4}) được lưu tại ${V4_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V5, 'vi')}.`,
      en: `Amendments published on and in force from ${V4_SUPERSEDED.inForceEn}; the previous text (version ${V4}) is archived at ${V4_PATHS.regulations}. They: ${numbered(CHANGES_V5, 'en')}.`,
    }
  : {
      version: '5',
      vi: `Phiên bản 5 được công bố và có hiệu lực từ ngày ${V4_SUPERSEDED.inForceVi}; nội dung tại ${S} không thay đổi so với phiên bản ${V4}, được lưu tại ${V4_PATHS.regulations}.`,
      en: `Version 5 published on and in force from ${V4_SUPERSEDED.inForceEn}; the text at ${S} is unchanged from version ${V4}, archived at ${V4_PATHS.regulations}.`,
    },
// VERSION 6's entry (owner, 2026-11-25) — immediate: "update legal pages no need to warn users", so one date. BOTH
// editions (CHANGES_V6). Dated through V5_SUPERSEDED: a literal 25/11/2026 since version 7 re-used REGULATIONS_AMENDMENT.
{
  version: '6',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V5_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V5}) được lưu tại ${V5_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V6, 'vi')}.`,
  en: `Amendments published on and in force from ${V5_SUPERSEDED.inForceEn}; the previous text (version ${V5}) is archived at ${V5_PATHS.regulations}. They: ${numbered(CHANGES_V6, 'en')}.`,
},
// VERSION 7's entry (owner, 2026-11-29) — immediate: asked, "Immediately (Recommended)", so one date. BOTH editions
// (CHANGES_V7). Dated through V6_SUPERSEDED: a literal 29/11/2026 since version 8 re-used REGULATIONS_AMENDMENT.
{
  version: '7',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V6_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V6}) được lưu tại ${V6_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V7, 'vi')}.`,
  en: `Amendments published on and in force from ${V6_SUPERSEDED.inForceEn}; the previous text (version ${V6}) is archived at ${V6_PATHS.regulations}. They: ${numbered(CHANGES_V7, 'en')}.`,
},
// VERSION 8's entry (owner, 2026-11-29) — immediate: asked, "Immediate, same as today (Recommended)", so one date. BOTH
// editions (CHANGES_V8). Dated through V7_SUPERSEDED: a literal 30/11/2026 since version 9 re-used REGULATIONS_AMENDMENT.
{
  version: '8',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V7_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V7}) được lưu tại ${V7_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V8, 'vi')}.`,
  en: `Amendments published on and in force from ${V7_SUPERSEDED.inForceEn}; the previous text (version ${V7}) is archived at ${V7_PATHS.regulations}. They: ${numbered(CHANGES_V8, 'en')}.`,
},
// VERSION 9's entry (owner, 2026-11-30: "no need to ask just serve everyone") — immediate like version 8, on its day, so
// one date. BOTH editions (CHANGES_V9). Dated through V8_SUPERSEDED: a literal 30/11/2026 since version 10 re-used
// REGULATIONS_AMENDMENT. The closing sentence is the one-time re-ask (owner,
// 2026-11-30: "re-ask everyone and start serving"): src/lib/consent.ts consentCardDue / adsense.ts adsReaskDue — website only, never the apps;
// the earlier choice holds until the visitor answers. Not an edit of this text, so outside the numbered list. Its cut-off
// is V7_SUPERSEDED (a literal 30/11/2026 — the day the card first named Google's ads, version 8's), NOT V8_SUPERSEDED:
// the code's cut-off is fixed at 2026-11-30 00:00 ICT and must not move if this record is re-dated.
{
  version: '9',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V8_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V8}) được lưu tại ${V8_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V9, 'vi')}. Cùng với sửa đổi này, website hiển thị lại thông báo cookie một lần cho mọi người truy cập đã trả lời thông báo đó trước ngày ${V7_SUPERSEDED.inForceVi}, khi thông báo chưa nêu tên quảng cáo của Google; lựa chọn trước đó của họ vẫn được áp dụng cho đến khi họ trả lời lại.`,
  en: `Amendments published on and in force from ${V8_SUPERSEDED.inForceEn}; the previous text (version ${V8}) is archived at ${V8_PATHS.regulations}. They: ${numbered(CHANGES_V9, 'en')}. With this amendment the website shows its cookie notice once more to every visitor who answered it before ${V7_SUPERSEDED.inForceEn}, when it did not yet name Google’s ads; their earlier choice applies until they answer again.`,
},
// VERSION 10's entry (owner, 2026-11-30: "ios and android apps next they should show ads too"; legal "Immediate") —
// immediate like versions 8 and 9, on their day, so one date. BOTH editions (CHANGES_V10). Dated through V9_SUPERSEDED:
// a literal 30/11/2026 since version 11 re-used REGULATIONS_AMENDMENT. No closing sentence: the apps ask nothing again
// ("No prompt").
{
  version: '10',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V9_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V9}) được lưu tại ${V9_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V10, 'vi')}.`,
  en: `Amendments published on and in force from ${V9_SUPERSEDED.inForceEn}; the previous text (version ${V9}) is archived at ${V9_PATHS.regulations}. They: ${numbered(CHANGES_V10, 'en')}.`,
},
// VERSION 11's entry (owner, 2026-11-30: "… no more than 1 ad per 10 products scrolled" → "a 2-card-wide native ad card")
// — immediate like versions 8 to 10, on their day, so one date. BOTH editions (CHANGES_V11). Dated through V10_SUPERSEDED:
// a literal 30/11/2026 since version 12 re-used REGULATIONS_AMENDMENT.
{
  version: '11',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V10_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V10}) được lưu tại ${V10_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V11, 'vi')}.`,
  en: `Amendments published on and in force from ${V10_SUPERSEDED.inForceEn}; the previous text (version ${V10}) is archived at ${V10_PATHS.regulations}. They: ${numbered(CHANGES_V11, 'en')}.`,
},
// VERSION 12's entry (owner, 2026-12-02: "make it a year only info no photos") — immediate ("same day"), so one date.
// BOTH editions (CHANGES_V12). Dated through V11_SUPERSEDED: a literal 02/12/2026 since version 13 re-used
// REGULATIONS_AMENDMENT.
{
  version: '12',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V11_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V11}) được lưu tại ${V11_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V12, 'vi')}.`,
  en: `Amendments published on and in force from ${V11_SUPERSEDED.inForceEn}; the previous text (version ${V11}) is archived at ${V11_PATHS.regulations}. They: ${numbered(CHANGES_V12, 'en')}.`,
},
// VERSION 13's entry (owner, 2026-12-03: "also double the frequency of adds") — immediate (the owner, asked: "1 yes"), so one
// date. BOTH editions (CHANGES_V13). Dated through V12_SUPERSEDED: a literal 03/12/2026 since version 14 re-used
// REGULATIONS_AMENDMENT.
{
  version: '13',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V12_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V12}) được lưu tại ${V12_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V13, 'vi')}.`,
  en: `Amendments published on and in force from ${V12_SUPERSEDED.inForceEn}; the previous text (version ${V12}) is archived at ${V12_PATHS.regulations}. They: ${numbered(CHANGES_V13, 'en')}.`,
},
// VERSION 14's entry (owner, 2026-12-08: "both go now") — immediate, the owner's decision (2026-12-09: "a", legal-amendment.ts),
// so one date. BOTH editions (CHANGES_V14). Dated through V13_SUPERSEDED: a literal 09/12/2026 since version 15
// re-used REGULATIONS_AMENDMENT.
{
  version: '14',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V13_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V13}) được lưu tại ${V13_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V14, 'vi')}.`,
  en: `Amendments published on and in force from ${V13_SUPERSEDED.inForceEn}; the previous text (version ${V13}) is archived at ${V13_PATHS.regulations}. They: ${numbered(CHANGES_V14, 'en')}.`,
},
// VERSION 15's entry (owner, 2027-01-01: "double the amount of ads everywhere") — immediate (the owner, asked:
// "yes"), so one date. BOTH editions (CHANGES_V15). Dated through V14_SUPERSEDED: a literal 01/01/2027 since version 16; before, REGULATIONS_AMENDMENT's dates
// today, a literal once a version 16 re-uses that record (legal-archive.test.ts).
{
  version: '15',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V14_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V14}) được lưu tại ${V14_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V15, 'vi')}.`,
  en: `Amendments published on and in force from ${V14_SUPERSEDED.inForceEn}; the previous text (version ${V14}) is archived at ${V14_PATHS.regulations}. They: ${numbered(CHANGES_V15, 'en')}.`,
},
// VERSION 16's entry, immediate (the owner, asked: "now no need for notice"), so one date. BOTH editions (CHANGES_V16). Dated through V15_SUPERSEDED.
{
  version: '16',
  vi: `Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${V15_SUPERSEDED.inForceVi}; nội dung trước sửa đổi (phiên bản ${V15}) được lưu tại ${V15_PATHS.regulations}. Nội dung sửa đổi, bổ sung gồm: ${numbered(CHANGES_V16, 'vi')}.`,
  en: `Amendments published on and in force from ${V15_SUPERSEDED.inForceEn}; the previous text (version ${V15}) is archived at ${V15_PATHS.regulations}. They: ${numbered(CHANGES_V16, 'en')}.`,
},
]

/** Article 17's heading, on both pages that print it. */
export const ARTICLE_17: Para = { vi: 'Điều 17. Lịch sử sửa đổi, bổ sung', en: 'Article 17. Change history' }

/** What /regulations prints: the entry of `version`, and any later one. */
export function changeLogSince(version: string, log: readonly ChangeLogEntry[] = CHANGE_LOG): ChangeLogEntry[] {
  const from = log.findIndex((e) => e.version === version)
  if (from < 0) throw new Error(`Article 17 has no entry for version ${version}`)
  return log.slice(from)
}

/**
 * Entries to a page of the log: 20 of them are about 50,000 characters (13 were 33,600 on 2026-12-04), and
 * regulations-size.test.tsx fails before a page can get too long (then: fewer entries on the pages not yet published).
 * ⛔ NEVER CHANGE IT, and never take an entry out or put one in between: counted, not measured, so an entry keeps its page whatever
 * its words become (PRELAUNCH and OPERATOR_REGISTERED change some), and the published address of an old entry stays what it was.
 */
export const CHANGE_LOG_PER_PAGE = 20

/** The log in pages, oldest first. */
export function changeLogParts(log: readonly ChangeLogEntry[] = CHANGE_LOG): ChangeLogEntry[][] {
  const parts: ChangeLogEntry[][] = []
  for (let i = 0; i < log.length; i += CHANGE_LOG_PER_PAGE) parts.push(log.slice(i, i + CHANGE_LOG_PER_PAGE))
  return parts
}

/** Part `n` (1 is the oldest): /regulations/changes, /regulations/changes/2, … */
export const changeLogPath = (n: number) => (n === 1 ? '/regulations/changes' : `/regulations/changes/${n}`)

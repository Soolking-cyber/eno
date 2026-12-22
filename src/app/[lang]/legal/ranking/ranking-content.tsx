'use client'

// ── Search & ranking transparency, the rendered copy ─────────────────────────────────────────────
//
// Required disclosure of the main ranking parameters and their relative importance
// (Luật Thương mại điện tử 122/2025/QH15; Nghị định 248/2026/NĐ-CP Điều 11). Architecture:
// docs/compliance-2026.md §4.1. The Quy chế's Article 14 (/regulations#ranking) says the same things in
// the filed document — change one and change the other.
//
// ⚠️ THIS IS A CLIENT COMPONENT ON PURPOSE, so every sentence can use `tr(en, vi)` with CURATED
// Vietnamese. The machine-translation path is fine for product copy and wrong here: this text is a
// legal statement about our own ranker, served to Vietnamese regulators and users, and a machine
// rendering of "buyer interest saturates" is not something we want to discover after the fact.
//
// ⚠️ NOT ONE NUMBER ON THIS PAGE IS TYPED BY HAND. The weights come from
// `@/lib/compliance/ranking-disclosure`, which derives them from the live `RANK` constants
// (`ranking-disclosure.test.ts` fails the build if the two diverge), and the diversity window arrives
// as a prop from page.tsx, which reads FEED_DIVERSITY_WINDOW on the server — importing
// feed-diversity here would drag the publish guard into the client bundle.
//
// ⛔ THREE SENTENCES THIS PAGE USED TO PUBLISH WERE FALSE (corrected 2026-10-01):
//   · "no result is reordered based on who you are" / "we do not use your browsing history" — TWO rails
//     use on-device history: For You (recent searches + viewed categories/brands; for-you-rail.tsx,
//     src/lib/reco-signals.ts — home view, and the `recovery` rail under a sparse search) and Recently
//     viewed (listings opened on this device; recently-viewed-rail.tsx — home view and every PDP), both
//     gated on personalizationAllowed(). Both are now disclosed, with how to switch them off.
//   · "[the boost] cannot be increased by paying more" implied featured placement is bought at all. It
//     is not: `featured` is set only by the admin listings route, never by any payment path.
//   · "featured listings … are always visibly labelled" — no featured label renders anywhere. The page
//     states the rule only: NOT "none is featured today" (a database fact one admin click falsifies)
//     and NOT a promised label (nothing renders one).
// ⚠️ THE PERSONALISATION COPY NAMES THE SWITCH, NOT ITS DEFAULT — true before Consent v2 (on unless
// declined) and after it (off until chosen); /privacy states the default.
// ⛔ THE "Ads and commission" SECTION SHIPS ONLY WITH W-C (the Ad marker and commission note).
// ⚖️ AND, SINCE THE QUY CHẾ'S VERSION 8 (2026-11-30, owner 2026-11-29), WITH GOOGLE ADSENSE (src/lib/adsense.ts,
// adsense-slot.tsx): the section names eno's own paid ads and Google's display ads — fixed, labelled places, never ranked
// among listings, no effect on their order; since version 9 (the same day, owner: "no need to ask just serve everyone")
// shown to every website visitor and personalised only with Advertising consent (since version 13, 2026-12-03, in more places,
// and off once Google confirms a "Remove ads" choice) — and the opening line no longer says
// placement is not sold (paid ad places exist; the ranking SCORE is what cannot be bought). Article 14 says the same, and
// this page is dated with that amendment (ranking-disclosure.ts RANKING_DISCLOSURE_UPDATED).

import { useLanguage } from '@/context/language-context'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { SITE_NAME } from '@/lib/edition'
import { LEGAL_BASIS } from '@/lib/compliance/legal-basis'
import { dateEn, dateVi } from '@/lib/compliance/legal-amendment'
import {
  browseFactors,
  searchFactors,
  FEATURED_BOOST_PCT,
  RANKING_DISCLOSURE_UPDATED,
  type RankingFactor,
} from '@/lib/compliance/ranking-disclosure'

function FactorList({ factors }: { factors: RankingFactor[] }) {
  const { tr } = useLanguage()
  // 2026-11-07 audit: the factor on its own line beside its weight and what it measures under it, so the browsing and the
  // searching breakdowns compare down two aligned columns (weight, then factor) instead of three rows of prose. The weight
  // is a step up (18px): it is the figure this list exists to state. Same words in the same order; the line break replaces
  // the dash that joined factor and explanation.
  return (
    <ul className="space-y-4">
      {factors.map((f) => (
        <li key={f.key} className="flex items-baseline gap-4">
          {/* tabular-nums keeps the percentage column aligned down the list. */}
          <span className="w-12 shrink-0 text-right text-lg font-bold tabular-nums text-foreground">
            {f.weightPct}%
          </span>
          <span className="min-w-0">
            {/* A label, set in the heading weight — not <strong>: the factors list renders more than once on the page, and the
                same phrase strong twice is "duplicate bold" to Seobility (crawl 10). No word changes. */}
            <span className="block font-semibold text-foreground">{tr(f.labelEn, f.labelVi)}</span>
            <span className="mt-0.5 block">{tr(f.explainEn, f.explainVi)}</span>
          </span>
        </li>
      ))}
    </ul>
  )
}

export function RankingContent({ diversityWindow }: { diversityWindow: number }) {
  const { tr } = useLanguage()
  return (
    <ContentPage
      // 20 characters and more (Seobility crawl 3: "How we rank results", 19, "H1 too short").
      title="How we rank search results"
      titleVi="Cách chúng tôi sắp xếp kết quả"
      // ⚠️ THE PAGE'S OWN DATE (ranking-disclosure.ts RANKING_DISCLOSURE_UPDATED, set on deploy day), not the
      // legal amendment's: this disclosure follows the code and changes between amendments.
      // ⚠️ IN THE FAMILY'S META LINE (2026-11-06 audit): a bare string landed straight under the h1 at body size in the
      // primary ink — heavier than the lede — where /privacy, /terms, /returns and /prohibited set it small and quiet.
      meta={
        <p className="mt-3 text-sm text-ink-4">
          {tr(
            `Published under ${LEGAL_BASIS.ecommerceLaw.en} · Last updated: ${dateEn(RANKING_DISCLOSURE_UPDATED)}`,
            `Công bố theo ${LEGAL_BASIS.ecommerceLaw.vi} · Cập nhật lần cuối: ${dateVi(RANKING_DISCLOSURE_UPDATED)}`,
          )}
        </p>
      }
      intro={tr(
        `${SITE_NAME} does not sell ranking: no listing’s score can be bought. Paid ads appear only in their own labelled places, described under “Ads and commission” below. Category browsing and search results are the same for everyone; the two rails that can adapt to you, For You and Recently viewed, are explained below — and they adapt only while personalisation is on in your cookie settings.`,
        `${SITE_NAME} không bán thứ hạng: không ai có thể trả tiền để nâng điểm xếp hạng của tin đăng. Quảng cáo trả phí chỉ xuất hiện ở các vị trí riêng có gắn nhãn, được nêu tại mục “Quảng cáo và hoa hồng” bên dưới. Kết quả duyệt danh mục và kết quả tìm kiếm giống nhau với mọi người; hai mục có thể thay đổi theo bạn là “Dành cho bạn” và “Đã xem gần đây”, được giải thích bên dưới — và chúng chỉ thay đổi khi cá nhân hoá trong phần cài đặt cookie đang bật.`,
      )}
      sections={[
        { id: 'browse', label: 'Browsing', labelVi: 'Khi duyệt' },
        { id: 'search', label: 'Searching', labelVi: 'Khi tìm kiếm' },
        { id: 'home', label: 'The home page', labelVi: 'Trang chủ' },
        { id: 'diversity', label: 'Seller diversity', labelVi: 'Đa dạng người bán' },
        { id: 'guides', label: 'Guide pages', labelVi: 'Trang hướng dẫn' },
        { id: 'for-you', label: 'Personalised rails', labelVi: 'Các mục cá nhân hoá' },
        { id: 'featured', label: 'Featured listings', labelVi: 'Tin nổi bật' },
        { id: 'commission', label: 'Ads and commission', labelVi: 'Quảng cáo và hoa hồng' },
        { id: 'not-used', label: 'What we do not use', labelVi: 'Điều chúng tôi không dùng' },
        { id: 'your-score', label: 'Your own score', labelVi: 'Điểm của bạn' },
      ]}
    >
      <ContentSection id="browse" title="When you browse a category" titleVi="Khi bạn duyệt một danh mục">
        <p>
          {tr(
            'With no search query, the order is a single weighted score. Seller trust leads, buyer interest follows, and freshness breaks ties:',
            'Khi không có từ khoá tìm kiếm, thứ tự được tính bằng một điểm tổng hợp có trọng số. Điểm uy tín của người bán dẫn đầu, tiếp đến là mức độ quan tâm của người mua, và độ mới dùng để phân định:',
          )}
        </p>
        <FactorList factors={browseFactors()} />
      </ContentSection>

      <ContentSection id="search" title="When you search" titleVi="Khi bạn tìm kiếm">
        <p>
          {tr(
            'Once you type a query, matching what you asked for takes the lead — a trusted seller with the wrong item does not help you — but trust remains a heavyweight co-factor:',
            'Khi bạn nhập từ khoá, mức độ phù hợp với yêu cầu của bạn được ưu tiên — một người bán uy tín nhưng không đúng món hàng thì không giúp được gì — nhưng điểm uy tín của người bán vẫn là yếu tố quan trọng:',
          )}
        </p>
        <FactorList factors={searchFactors()} />
        {/* keyword-rank.ts, header steps 1–4 (the title/model/brand tier before the category tier — text-relevance.ts
            MatchClass); feed-query.ts `priorityCategory` for the brand rule — a stable sort of each returned PAGE
            (api/listings/route.ts, `ordered`), never across pages.
            ⚖️ UX PROGRAM 2 (2026-10-04) CHANGED THIS PAGE, AND THE QUY CHẾ FOLLOWED (2026-10-05): Article 14
            (/regulations#ranking) states the title tier, the condition words (next paragraph), the vehicle
            storefronts' shared seat and the home feed's second-hand floor (#diversity) in version 3 — an
            immediate amendment (owner: "apply best recommended"; REGULATIONS_AMENDMENT, legal-amendment.ts),
            dated with this page (RANKING_DISCLOSURE_UPDATED). Change one, change the other. */}
        {/* 2026-11-06 audit: the default order's four rules as a numbered list, in the order they apply (the match tier,
            what matches only elsewhere, ties, then the brand rule on each page) instead of one 700-character paragraph
            after the weights. The same sentences, word for word, both languages; each now fits the 400-character harvest
            limit noted under #diversity. */}
        <ol className="list-decimal space-y-2 pl-5 marker:font-semibold marker:text-foreground">
          <li>
            {tr(
              'With the default order, listings come first when every word you typed is in their own title, model or brand, or is the name of the aisle they are listed in; then come listings that need their category for one of the words, each group ranked by the score above.',
              'Với thứ tự mặc định, các tin mà mọi từ bạn nhập đều có trong tiêu đề, mẫu mã hoặc thương hiệu của chính tin đó, hoặc là tên của mục mà tin được đăng, sẽ được xếp trước; tiếp theo là các tin cần đến danh mục của tin để khớp một trong các từ, mỗi nhóm được xếp theo điểm nêu trên.',
            )}
          </li>
          <li>
            {tr(
              'Listings that match only elsewhere, such as in the description, follow in the browse order.',
              'Các tin chỉ khớp ở phần khác, như phần mô tả, được xếp sau theo thứ tự khi duyệt.',
            )}
          </li>
          <li>
            {tr(
              'Listings with exactly equal scores are interleaved by seller and by model.',
              'Các tin bằng điểm nhau được xếp xen kẽ theo người bán và mẫu sản phẩm.',
            )}
          </li>
          <li>
            {tr(
              'If you search for a brand while browsing a category, each page of results puts that brand’s listings in your category ahead of the rest of that page; no listing moves from one page to another.',
              'Nếu bạn tìm một thương hiệu khi đang xem một danh mục, trong mỗi trang kết quả, tin của thương hiệu đó thuộc danh mục bạn đang xem được đưa lên trước các tin còn lại của trang; không tin nào bị chuyển từ trang kết quả này sang trang khác.',
            )}
          </li>
        </ol>
        {/* search-synonyms.ts splitConditionWords → feed-query.ts: the words leave the text and filter NOTHING
            (commit gate, 2026-10-04 — the wizard stores "Như mới" / like-new as 'new'); a query of condition
            words only gets the sale scope (`listingType: 'sell'`, `saleScopeFromWords`); an explicit
            `?condition=` applies as usual and an explicit `?type=` replaces the sale scope.
            ⚠️ The English stays ≤ 400 characters (below). */}
        <p>
          {tr(
            'Words that describe condition, such as “second hand”, “used”, “cũ” or “đồ cũ”, are not looked for in the listing text and do not filter by condition. A search made only of such words shows the items for sale. A condition or listing type you pick in the filters applies as usual.',
            'Các từ chỉ tình trạng, như “second hand”, “used”, “cũ” hoặc “đồ cũ”, không được dùng để tìm trong nội dung tin và không lọc theo tình trạng. Nếu từ khoá chỉ gồm những từ này, kết quả là các món hàng đang được đăng bán. Tình trạng hoặc loại tin bạn tự chọn trong bộ lọc vẫn được áp dụng như bình thường.',
          )}
        </p>
        {/* 2026-12-22 — search-synonyms.ts FILLER_PHRASES (left out of the text) and SearchUnit.cities (search-match.ts unitClause:
            a typed city also matches `Listing.city`). */}
        <p>
          {tr(
            'Words that only say you are searching, such as “looking for”, are left out. The names of some cities, such as “Da Nang” or “Hanoi”, also find listings located there, even if their text does not mention the city.',
            'Các từ chỉ cho biết bạn đang tìm kiếm, như “looking for”, được bỏ qua. Tên một số thành phố, như “Đà Nẵng” hoặc “Hà Nội”, cũng tìm ra các tin ở thành phố đó, kể cả khi nội dung tin không nhắc đến.',
          )}
        </p>
        {/* 2026-12-11 — search-synonyms.ts splitIntentWords → feed-query.ts `intentScopeFromWords` (the type, unless a type
            is picked; dropped by resolveFeedFilters when it finds nothing), and api/listings/route.ts: the spelling retry
            (spell-correct.ts) and the word drop (word-drop.ts), both shown through `correctedQuery`'s line. Plurals and the
            synonym groups (search-synonyms.json) only widen what a word matches and are not stated.
            ⚠️ The English stays ≤ 400 characters and plain (gen-ui-strings). */}
        <p>
          {tr(
            'Words that say what kind of listing you want, such as “for rent”, “for sale”, “jobs” or “cho thuê”, are not looked for in the listing text; unless you pick a listing type yourself, they show that kind of listing, or every kind if there is none. If nothing matches all your words, results for a corrected spelling or for fewer of your words may be shown, and the page says which words were used.',
            'Các từ cho biết loại tin bạn muốn, như “for rent”, “for sale”, “jobs” hoặc “cho thuê”, không được dùng để tìm trong nội dung tin; trừ khi bạn tự chọn loại tin, kết quả là các tin thuộc loại đó, hoặc mọi loại tin nếu không có tin nào thuộc loại đó. Nếu không có tin nào khớp mọi từ bạn nhập, kết quả cho cách viết đã được sửa hoặc cho một phần các từ đó có thể được hiển thị, và trang cho biết những từ đã được dùng.',
          )}
        </p>
        <p>
          {tr(
            'You can always choose your own order instead — newest, price low to high, price high to low — and filter by category, area, price and other details. Your choice replaces the default order.',
            'Bạn luôn có thể tự chọn cách sắp xếp khác — mới nhất, giá từ thấp đến cao, giá từ cao đến thấp — và lọc theo danh mục, khu vực, giá cùng các thông tin khác. Lựa chọn của bạn thay cho thứ tự mặc định.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="home" title="On the home page" titleVi="Ở trang chủ">
        {/* ⚖️ src/lib/in-app-listing.ts IN_APP_ONLY (owner, 2026-10-28: "no product with link shows there") — the home
            feed ((home)/page.tsx + /api/listings on goodsSeatsFor), Outstanding businesses (core/business-rail.ts), the
            per-category shelves (/api/category-rails) and For You, home slot and sparse-search recovery alike
            (/api/recommendations, core/trending-rail.ts). Recently viewed is untouched. Quy chế v4 Article 14 states
            the same rule (legal-copy.test.tsx holds the two together). ⚠️ Each English string stays ≤ 400 characters
            and PLAIN (no template placeholder): gen-ui-strings harvests only literal strings, and the nine
            machine-translated languages read their warmed translations from that harvest — so "the platform", not
            SITE_NAME. */}
        <p>
          {tr(
            'On the home page, the feed, the Outstanding businesses and category rails, and the For You rail wherever it appears show only listings whose seller you contact through the platform’s own messaging. They leave out every listing whose button takes you to another website — linked listings from a source site, and listings booked or bought on a partner’s own website.',
            'Ở trang chủ, phần tin đăng, mục “Doanh nghiệp nổi bật”, các mục theo danh mục và mục “Dành cho bạn” ở mọi nơi mục này xuất hiện chỉ gồm các tin mà bạn liên hệ người bán qua kênh nhắn tin của sàn. Các mục này không gồm các tin có nút dẫn bạn sang một trang web khác — tin đăng liên kết từ trang nguồn và tin được đặt chỗ hoặc mua trên trang web riêng của đối tác.',
          )}
        </p>
        <p>
          {tr(
            'Those listings still appear in their category, in search results and on their seller’s storefront, in the order described here. This rule does not change the Recently viewed rail.',
            'Các tin đó vẫn xuất hiện trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán, theo thứ tự nêu tại trang này. Quy định này không thay đổi mục “Đã xem gần đây”.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="diversity" title="Seller diversity" titleVi="Đa dạng người bán">
        {/* src/lib/feed-diversity.ts: FEED_DIVERSITY_WINDOW, SHARED_SEAT_SUBCATEGORIES, SHARED_SEAT_SELLERS.
            ⚠️ "the rotation itself hides nothing" (2026-10-29), no longer "nothing is hidden": the home page leaves
            partner-link listings out before the rotation (#home above), and the old words would deny that. */}
        <p>
          {tr(
            `On the home page and when you browse a category in the default order, the first ${diversityWindow} positions are dealt out by seller: every seller’s best listing first, then every seller’s second, and so on. Within each round the score order is kept, and the rotation itself hides nothing — a seller with many listings simply cannot fill the first screen.`,
            `Ở trang chủ và khi bạn duyệt một danh mục theo thứ tự mặc định, ${diversityWindow} vị trí đầu tiên được chia lần lượt theo người bán: tin tốt nhất của mỗi người bán trước, rồi đến tin thứ hai của mỗi người bán, và cứ thế tiếp tục. Trong mỗi lượt, thứ tự theo điểm được giữ nguyên và bản thân việc chia lượt không ẩn tin nào — chỉ là một người bán có nhiều tin không thể chiếm hết màn hình đầu.`,
          )}
        </p>
        {/* ⚠️ THE ENGLISH STAYS ≤ 400 CHARACTERS: scripts/gen-ui-strings.mjs drops longer strings, and with them
            the warmed translations the nine machine-translated languages read (the 2026-10-01 sentence fit). */}
        <p>
          {tr(
            'eSIM plans from every carrier share one seat in that rotation, as do job postings linked from job boards and vehicle rentals linked from rental platforms and shops, so that a catalogue split across many storefronts cannot take over the first page either. Open the eSIM aisle, the Jobs category or a vehicle rental aisle itself and every carrier, job board and rental shop gets its own seat again.',
            'Các gói eSIM của mọi nhà mạng dùng chung một vị trí trong lượt chia đó, tin tuyển dụng dẫn từ các trang tuyển dụng và tin cho thuê xe dẫn từ các nền tảng, cửa hàng cho thuê xe cũng vậy, để một danh mục do nhiều gian hàng cung cấp cũng không chiếm hết trang đầu. Khi bạn mở riêng mục eSIM, danh mục Việc làm hoặc một mục cho thuê xe, mỗi nhà mạng, mỗi trang tuyển dụng, mỗi cửa hàng cho thuê xe lại có vị trí riêng.',
          )}
        </p>
{/* THE HOME FEED'S SECOND-HAND FLOOR — feed-diversity.ts GOODS_SEATS / reserveGoodsSeats (UX program 2,
            plan C7, owner 2026-10-05). On the home page's unfiltered default feed only (goodsSeatsFor), a USED
            for-sale listing in a category of things (isSecondHandGoods) is moved up into the seats — nothing is
            hidden and no score changes. "two of the first four … four of the first twelve" ARE GOODS_SEATS, and
            Quy chế v3 Article 14 states the same rule; legal-copy.test.tsx holds all three together.
            ⚠️ The English stays ≤ 400 characters (gen-ui-strings). */}
        <p>
          {tr(
            'On the home page, in the default order, at least two of the first four listings and four of the first twelve are second-hand goods for sale, when there are enough of them.',
            'Ở trang chủ, theo thứ tự mặc định, ít nhất hai trong bốn tin đầu tiên và bốn trong mười hai tin đầu tiên là đồ đã qua sử dụng đang được đăng bán, khi có đủ tin như vậy.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="activity" title="Teachers and job posts" titleVi="Giáo viên và tin tuyển dụng">
        {/* src/lib/ranking-formula.ts RANK.TEACHER_AWAY_DAYS / TEACHER_AWAY_PENALTY (owner 2026-12-10 "Active first") and
            src/lib/job-post-expiry.ts JOB_POSTER_AWAY_DAYS (owner 2026-12-10 "Expire after 30 days"). "Default order" = the stored rankScore
            order (category, district, home, storefront, recommendation pages); a search with words uses its own score. "Signed in or sent a
            message" is the code's "here": Profile.lastSeenAt OR a Message within the window. ranking-disclosure.test.ts holds
            the "30" in both sentences to both constants. ⚠️ Each English string stays ≤ 400 characters and PLAIN (gen-ui-strings). */}
        <p>
          {tr(
            'In the default order, wherever teacher profiles are listed, a teacher who has not signed in or sent a message on the platform for 30 days gets a lower score than every listing this rule does not lower, every teacher who has included, and so is placed after them. Within each group the order follows the score above. No profile is hidden, and a teacher who comes back moves up again within a day.',
            'Theo thứ tự mặc định, ở mọi nơi hiển thị hồ sơ giáo viên, giáo viên không đăng nhập và không gửi tin nhắn nào trên sàn trong 30 ngày có điểm thấp hơn mọi tin không chịu quy định này, kể cả mọi giáo viên vẫn hoạt động trong thời gian đó, nên được xếp sau các tin ấy. Trong mỗi nhóm, thứ tự theo điểm nêu trên. Không hồ sơ nào bị ẩn, và giáo viên quay lại sẽ được xếp lên trong vòng một ngày.',
          )}
        </p>
        <p>
          {tr(
            'A job post an employer wrote on the platform leaves the listings once it is more than 30 days old and its poster has not signed in or sent a message on the platform for 30 days. The poster is told in their notifications and can relist it from My listings at any time. Job posts linked from job boards are not affected.',
            'Tin tuyển dụng do nhà tuyển dụng tự đăng trên sàn được gỡ khỏi danh sách khi tin đã đăng hơn 30 ngày và người đăng không đăng nhập, không gửi tin nhắn nào trên sàn trong 30 ngày. Người đăng được báo trong mục thông báo và có thể đăng lại tin bất cứ lúc nào tại Tin của tôi. Tin tuyển dụng dẫn từ các trang tuyển dụng không chịu quy định này.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="guides" title="On guide and topic pages" titleVi="Trên trang hướng dẫn và trang chủ đề">
        {/* seo-listing-rail.tsx `orderBy` and its photo-first partition. */}
        <p>
          {tr(
            'The live listing panels on our guides show the cheapest first when they cover one product type or one model, because what it costs is the question those pages answer. A panel for a whole category shows featured listings first, then the newest; a panel spanning several kinds of home puts listings with three or more photos first.',
            'Danh sách tin đăng trên các trang hướng dẫn hiển thị tin rẻ nhất trước khi danh sách đó dành cho một loại sản phẩm hoặc một mẫu cụ thể, vì giá là điều những trang ấy trả lời. Danh sách dành cho cả một danh mục hiển thị tin nổi bật trước, rồi đến tin mới nhất; danh sách gồm nhiều loại nhà ở ưu tiên tin có từ ba ảnh trở lên.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="for-you" title="For You and Recently viewed" titleVi="“Dành cho bạn” và “Đã xem gần đây”">
        {/* for-you-rail.tsx + src/lib/reco-signals.ts + /api/recommendations; recently-viewed-rail.tsx.
            Both read personalizationAllowed() (src/lib/consent.ts). The copy names the switch, not its
            default — see the header. */}
        <p>
          {tr(
            'The For You rail appears on the home page, and below a search or filter that finds only a few listings. It is personalised only while personalisation is on in the cookie settings. Then your recent searches, and the categories and brands you have viewed, are used to choose its listings. Those are kept on your own device and sent only with the request that loads the rail.',
            'Mục “Dành cho bạn” xuất hiện ở trang chủ, và bên dưới kết quả tìm kiếm hoặc lọc khi chỉ có ít kết quả. Mục này chỉ được cá nhân hoá khi tuỳ chọn cá nhân hoá trong phần cài đặt cookie đang bật. Khi đó, các từ khoá bạn tìm gần đây cùng các danh mục, thương hiệu bạn đã xem được dùng để chọn tin cho mục này. Những dữ liệu này được lưu trên chính thiết bị của bạn và chỉ được gửi kèm yêu cầu tải mục này.',
          )}
        </p>
        <p>
          {tr(
            'With personalisation off, the rail shows the listings contacted through the platform that draw the most interest right now — the same for everyone. If you arrive through a link or an ad that carries search words, those words may shape the rail for that visit only; they are not stored. Personalisation changes only which listings appear in this rail: their order still follows the scores above.',
            'Khi tắt cá nhân hoá, mục này hiển thị những tin liên hệ qua kênh nhắn tin của sàn đang được quan tâm nhiều — giống nhau với mọi người. Nếu bạn đến từ một đường dẫn hoặc quảng cáo có kèm từ khoá, từ khoá đó có thể được dùng cho riêng lượt truy cập ấy và không được lưu lại. Cá nhân hoá chỉ quyết định tin nào xuất hiện trong mục này; thứ tự của chúng vẫn theo các điểm nêu trên.',
          )}
        </p>
        <p>
          {tr(
            'Also only while personalisation is on, a Recently viewed rail on the home page and on listing pages shows the listings you opened on this device, the most recent first. That list is kept on your device too, and sent only with the request that loads the rail.',
            'Cũng chỉ khi cá nhân hoá đang bật, mục “Đã xem gần đây” ở trang chủ và trang tin đăng hiển thị các tin bạn đã mở trên thiết bị này, tin mở gần nhất xếp trước. Danh sách đó cũng được lưu trên thiết bị của bạn và chỉ được gửi kèm yêu cầu tải mục này.',
          )}
        </p>
        <p>
          {tr(
            'To switch personalisation on or off, use the Cookie settings link in the footer. You can also remove recent searches one by one in the search box, or clear this site’s data in your browser.',
            'Để bật hoặc tắt cá nhân hoá, hãy dùng liên kết “Cài đặt cookie” ở chân trang. Bạn cũng có thể xoá từng từ khoá gần đây trong ô tìm kiếm, hoặc xoá dữ liệu của trang web này trong trình duyệt.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="featured" title="Featured listings" titleVi="Tin nổi bật">
        {/* `featured` is written only by the admin listings route (action 'feature'); no payment path
            touches it. FEATURED_BOOST_PCT is derived from RANK.FEATURED_BOOST. ⚠️ The rule only — see the
            header for why there is no "none today" and no promised label. */}
        <p>
          {tr(
            `Featured placement is assigned by the ${SITE_NAME} team. It is never sold, and no payment is taken for it. A featured listing gets a fixed, disclosed boost of ${FEATURED_BOOST_PCT}% added to its score — the same for every featured listing.`,
            `Vị trí tin nổi bật do đội ngũ ${SITE_NAME} chỉ định. Vị trí này không bao giờ được bán và không nhận bất kỳ khoản thanh toán nào. Tin nổi bật được cộng thêm ${FEATURED_BOOST_PCT}% vào điểm xếp hạng — mức cố định, được công bố, như nhau với mọi tin nổi bật.`,
          )}
        </p>
      </ContentSection>

      <ContentSection id="commission" title="Ads and commission" titleVi="Quảng cáo và hoa hồng">
        {/* browseRankScore() (src/lib/ranking-formula.ts) takes trust, recency, featured and demand —
            nothing about commission. */}
        <p>
          {tr(
            'Some linked listings and partner links can earn us a commission when you buy through them. They carry an “Ad” label and a note saying so. Whether a listing can earn us a commission is not part of its score: it neither raises nor lowers its position.',
            'Một số tin đăng liên kết và đường dẫn của đối tác có thể mang lại hoa hồng cho chúng tôi khi bạn mua hàng qua đó. Các tin, đường dẫn này có nhãn “Quảng cáo” kèm ghi chú về việc đó. Việc một tin có thể mang lại hoa hồng hay không không nằm trong điểm xếp hạng: nó không làm tin được xếp cao hơn hay thấp hơn.',
          )}
        </p>
        {/* eno's own paid ads (src/lib/ads/serve.ts: one pick, first on page 1, "Ad"/"Quảng cáo"; never an input to
            browseRankScore) and Google AdSense (src/lib/adsense.ts feedNativeLayout / listAdAfter since Quy chế v13 — the grid's
            row after page one, then an ad card after each block of six from page two; the list's row after every six; none in
            the map or video views; adsense-slot.tsx — the boxes, the label, "Remove ads"; non-personalised without Advertising).
            Quy chế v13 Article 14 states the same — since v10 (owner, 2026-11-30: "ios and android apps next they should show
            ads too") also in the apps from iOS 1.4 and Android 1.0.6, through Google's Mobile Ads SDK (src/lib/adsense.ts
            appShowsAds), always non-personalised. ⚠️ Each English string stays ≤ 400 characters and PLAIN (gen-ui-strings). */}
        <p>
          {tr(
            'Ads sold by the platform itself — an advertiser’s own ad card, or a listing its shop pays to promote — appear only in the places set out at /advertising-policy, and always carry an “Ad” label. Paying for one does not change any listing’s score.',
            'Quảng cáo do chính sàn bán — thẻ quảng cáo của bên quảng cáo, hoặc tin đăng mà cửa hàng trả phí để quảng bá — chỉ xuất hiện tại các vị trí nêu tại /advertising-policy, và luôn có nhãn “Quảng cáo”. Việc trả phí không làm thay đổi điểm xếp hạng của bất kỳ tin nào.',
          )}
        </p>
        <p>
          {tr(
            'Google ads (Google AdSense) appear on the website and, from iOS app version 1.4 and Android app version 1.0.6, in our apps, in the same fixed places. In the grid view of the home, category and search results: a row after the first page of 12 cards, then, from the second page, an ad card after each block of 6 listings (a whole row on phones and tablets, two listings wide on a wide screen).',
            'Quảng cáo của Google (Google AdSense) xuất hiện trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng của chúng tôi, tại cùng các vị trí cố định. Ở chế độ xem lưới của kết quả ở trang chủ, trang danh mục và tìm kiếm: một hàng sau trang đầu tiên gồm 12 thẻ, rồi từ trang thứ hai, một thẻ quảng cáo sau mỗi nhóm 6 tin đăng (chiếm trọn một hàng trên điện thoại và máy tính bảng, rộng bằng hai tin đăng trên màn hình rộng).',
          )}
        </p>
        <p>
          {tr(
            'In the list view there is a row after every 6 listings; the map and video views have none. Public pages have up to three spaces in a guide or article (and one beside a long one on a wide screen), up to two on listing, topic and model price pages and the list of guides, and one on tools, help articles and school pages.',
            'Ở chế độ xem danh sách, có một hàng sau mỗi 6 tin đăng; chế độ xem bản đồ và chế độ xem video không có quảng cáo. Các trang công khai có tối đa ba vị trí trong bài hướng dẫn và bài viết (thêm một vị trí bên cạnh bài dài trên màn hình rộng), tối đa hai vị trí trên trang tin đăng, trang chủ đề, trang giá theo mẫu sản phẩm và trang danh sách bài hướng dẫn, và một vị trí trên công cụ, bài trợ giúp và trang trường học.',
          )}
        </p>
        <p>
          {tr(
            'Each ad is labelled “Advertisement” and carries Google’s own ad marking (such as an “Ad” badge or the AdChoices icon); in the feeds it may take the look of the feed. “Remove ads” beside an ad turns Google’s ads off in that browser or app only when Google confirms that this site is in your Google favorites.',
            'Mỗi vị trí đều có nhãn “Quảng cáo” và mang dấu hiệu quảng cáo của chính Google (như nhãn “Ad” hoặc biểu tượng AdChoices); trong bảng tin, quảng cáo có thể mang giao diện của bảng tin. Nút “Tắt quảng cáo” bên cạnh quảng cáo chỉ tắt quảng cáo của Google trong trình duyệt hoặc ứng dụng đó khi Google xác nhận website này có trong mục yêu thích của bạn trên Google.',
          )}
        </p>
        <p>
          {tr(
            'Google’s ads are not listings: they are never ranked among listings and never change the order of the listings around them. Unless “Remove ads” turned them off, they appear for every visitor of the website and of our apps from those versions; switching on Advertising in the cookie settings only lets Google personalise them on the website — in the apps they are always non-personalised.',
            'Quảng cáo của Google không phải là tin đăng: chúng không bao giờ được xếp hạng cùng tin đăng và không làm thay đổi thứ tự của các tin đăng xung quanh. Trừ khi đã được tắt bằng nút “Tắt quảng cáo”, quảng cáo này hiển thị cho mọi người truy cập website và người dùng ứng dụng của chúng tôi từ các phiên bản đó; việc bật Quảng cáo trong phần cài đặt cookie chỉ cho phép Google cá nhân hóa quảng cáo trên website — trong ứng dụng, quảng cáo luôn không được cá nhân hóa.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="not-used" title="What we do not use" titleVi="Điều chúng tôi không dùng">
        <p>
          {tr(
            'Category browsing and search results are not reordered using your personal data, your browsing history, demographics, nationality or device. Two people running the same search at the same moment see the same order. The only exceptions are the For You and Recently viewed rails above, and only while personalisation is on.',
            'Kết quả duyệt danh mục và kết quả tìm kiếm không được sắp xếp lại dựa trên dữ liệu cá nhân, lịch sử duyệt web, nhân khẩu học, quốc tịch hay thiết bị của bạn. Hai người tìm cùng một từ khoá tại cùng một thời điểm sẽ thấy cùng một thứ tự. Ngoại lệ duy nhất là hai mục “Dành cho bạn” và “Đã xem gần đây” nêu trên, và chỉ khi cá nhân hoá đang bật.',
          )}
        </p>
      </ContentSection>

      <ContentSection id="your-score" title="Your own trust score" titleVi="Điểm uy tín của bạn">
        <p>
          {/* ⚠️ DESCRIBE ONLY WHAT SHIPS. An earlier draft promised "see every event that changed
              your score in your dashboard, and dispute any event" — neither surface exists (there
              is no TrustEvent history UI under /dashboard). codex caught it. On an ordinary page
              that is marketing overreach; on a page published under Luật TMĐT 122/2025 as a
              statement about our own system, it is a false representation. If the history and
              dispute surfaces get built, extend this — never the other way round. */}
          {tr(
            'If you sell here, your trust score is built from evidence — completed transactions, buyer reviews, how quickly you reply, whether your identity is verified, and any confirmed reports against you. It is never adjusted by payment. If you believe your score is wrong, contact support and we will review it.',
            'Nếu bạn là người bán, điểm uy tín của bạn được xây dựng từ bằng chứng — giao dịch đã hoàn tất, đánh giá của người mua, tốc độ phản hồi, danh tính đã xác minh, và các báo cáo đã được xác nhận. Điểm này không bao giờ thay đổi vì lý do thanh toán. Nếu bạn cho rằng điểm của mình chưa chính xác, vui lòng liên hệ bộ phận hỗ trợ để được xem xét.',
          )}
        </p>
      </ContentSection>
    </ContentPage>
  )
}

import type { ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * /advertising-policy and Google AdSense (owner, 2026-11-29: Google display ads in the feed and inline on public pages; since
 * 2026-11-30, "no need to ask just serve everyone" — every website visitor, personalised only with Advertising; the Quy chế's
 * versions 8 and 9, Article 14; and since its version 10, the same day — owner: "ios and android apps next they should show ads
 * too" — the eno apps from iOS 1.4 and Android 1.0.6, through Google's Mobile Ads SDK, always non-personalised; and since its
 * version 11, the same day — "… no more than 1 ad per 10 products scrolled" — the feeds' native ad placements; and since its version
 * 13, 2026-12-03 — "also double the frequency of adds" — more places, and "Remove ads" on Google's word). The page names eno's own ads AND Google's: "Who advertises" is scoped to the ads eno sells
 * itself (eno records no legal name for Google's advertisers), and a "Google ads" section says where they appear, who vets
 * them, what eno blocks and reviews, who sees them and what Advertising changes, and reports with removal or a block within
 * 24 hours. Both languages.
 * The chrome is replaced by thin stand-ins (as in legal-copy.test.tsx), and the ad modules the page reads its numbers from are
 * replaced by their constants: those modules talk to the database, and none of their numbers is what this file pins.
 */
vi.mock('@/context/language-context', () => ({ Tr: ({ text }: { text?: string | null }) => text ?? null }))
vi.mock('@/components/legal/legal-language-note', () => ({ LegalLanguageNote: () => null }))
vi.mock('@/components/marketplace/content-page', () => ({
  ContentPage: ({ title, titleVi, intro, sections, children }: {
    title: string; titleVi?: string; intro?: ReactNode; sections?: { id: string; label: string; labelVi?: string }[]; children: ReactNode
  }) => (
    <main>
      <h1>{titleVi ?? title}</h1>
      <p>{intro}</p>
      <nav>{sections?.map((s) => <a key={s.id} href={`#${s.id}`}>{s.label}</a>)}</nav>
      {children}
    </main>
  ),
  ContentSection: ({ id, title, titleVi, children }: { id?: string; title?: string; titleVi?: string; children: ReactNode }) => (
    <section id={id}>
      <h2>{title}</h2>
      <h3>{titleVi}</h3>
      {children}
    </section>
  ),
}))
vi.mock('@/lib/ads/creative-review', () => ({
  AD_FIELD_LIMITS: { legalName: 120, taxCode: 40, advertiserName: 40, headline: 60, body: 120, permitRef: 80, url: 2048 },
  AD_IMAGE_ASPECT: { min: 0.8, max: 1.25 },
  AD_IMAGE_MIN_EDGE: 600,
}))
vi.mock('@/lib/ads/book', () => ({ AD_CREATIVE_MAX_HOURS: 168 }))

vi.setConfig({ testTimeout: 30_000 })

afterEach(() => {
  vi.unstubAllEnvs()
})

async function render(lang: 'en' | 'vi') {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  const { default: Page } = await import('./page')
  const html = renderToStaticMarkup(await Page({ params: Promise.resolve({ lang }) }))
  return html.replace(/&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&')
}

const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

describe('/advertising-policy — Google AdSense', () => {
  it('scopes the advertiser’s legal name to the ads eno sells itself, and says Google verifies its own — both languages', async () => {
    const en = section(await render('en'), 'identity')
    expect(en).toContain('Every ad eno.vn sells itself records the advertiser\'s registered legal name')
    expect(en).toContain('Google\'s ads are another matter: Google verifies its own advertisers')
    expect(en).not.toContain('Every ad records the advertiser')
    const vi = section(await render('vi'), 'identity')
    expect(vi).toContain('Mỗi quảng cáo do chính eno.vn bán đều lưu tên pháp lý đã đăng ký của bên quảng cáo')
    expect(vi).toContain('Quảng cáo của Google thì khác: Google tự xác minh bên quảng cáo của mình')
  })

  it('has a Google ads section: places, labels, outside the ranking, AdChoices, blocks and review, everyone sees them (personalised only with Advertising), 24-hour removal', async () => {
    const { COMPANY } = await import('@/lib/site-legal')
    const html = await render('en')
    expect(html).toContain('<a href="#google-ads">Google ads</a>')
    const g = section(html, 'google-ads')
    for (const fact of [
      'shows ads from Google AdSense on its website and, from iOS app version 1.4 and Android app version 1.0.6, in its apps, through Google\'s Mobile Ads SDK built into the app (Google\'s WebView API for Ads) — never in earlier app versions, nor in pages an app opens in a separate sheet or in its in-app browser. In both, they appear in the same places.',
      // The feeds' and the public pages' places (the Quy chế's version 13), the labels, the formats and the lazy load.
      'In the grid view of the home feed, category and search results: one row after the first page of 12 cards, then, from the second page of listings, one full-width ad row after each block of 4 listings (on a tablet that shows three listings across, after 3 or 6, so that the rows stay complete), so two ads are never next to each other.',
      'In the list view: one row after every 4 listings. The map and video views have none, and neither do the Services category, its aisles or searches for visa, immigration, permit or legal services.',
      'Public pages have up to six spaces in the text of a guide or article, and one more beside the end of a long one on a wide screen; up to four on a topic page and the list of guides; up to three on a listing page (below the listing, after the “More like this” row and after the “Recently viewed” row) and a model price page; up to two on a calculator or tool; and one on a help article and a school page.',
      'Each is labelled "Advertisement" and carries Google\'s own ad marking (such as an "Ad" badge or the AdChoices icon).',
      'In the feeds Google may show an in-feed ad styled like the feed — a picture beside a short text — or a display ad, and an ad loads only when its place comes near the screen.',
      'None appear on the legal pages, on account, dashboard, messages, posting, sign-in or admin pages, or on a seller\'s storefront.',
      'They are not listings and never change the order of listings.',
      'Google sells these ads and verifies its advertisers under its own policies, and every Google ad carries Google\'s AdChoices mark',
      'competing classifieds sites, and Google\'s immigration-law ad category',
      'reviews ads in Google\'s Ad review center',
      'Google\'s ads are shown to every visitor of the website, whatever they choose in the cookie settings — except in a browser or app where the visitor tapped “Remove ads” beside an ad and Google confirmed that eno.vn was added to, or was already in, their Google favorites. The button opens Google\'s own confirmation; if the visitor closes it, does not sign in to Google, or Google does not accept the account, the ads stay on.',
      'A “Remove ads” tap, or a “No ads” tick on the cookie notice, from before 3 December 2026 no longer counts, because Google never confirmed it.',
      'A visitor who has switched on Advertising, in answer to the notice that names Google AdSense, may see ads Google personalises with its cookies; everyone else sees non-personalised ads.',
      'Switching Advertising off makes the ads non-personalised from then on.',
      // The apps (the Quy chế's version 10): every user, always non-personalised, the identifiers named.
      'In the eno.vn apps, from iOS app version 1.4 and Android app version 1.0.6, Google\'s ads are shown to every user and are always non-personalised: the apps keep Advertising off whatever is stored, and the iPhone app never asks for Apple\'s tracking permission;',
      'Google receives device identifiers there too — on Android, among them the advertising ID; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple\'s advertising identifier (IDFA).',
      `To report a Google ad, write to ${COMPANY.email}`,
      'On a valid request eno.vn removes or blocks that ad within 24 hours.',
      'Article 23 of the Law on Advertising (as amended by Law No. 75/2025/QH15)',
    ]) expect(g, fact.slice(0, 40)).toContain(fact)
    const vi = section(await render('vi'), 'google-ads')
    for (const fact of [
      'hiển thị quảng cáo của Google AdSense trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng, qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google)',
      'Ở chế độ xem lưới của bảng tin trang chủ, trang danh mục và kết quả tìm kiếm: một hàng sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 4 tin đăng (trên máy tính bảng hiển thị ba tin mỗi hàng, sau 3 hoặc 6 tin để các hàng luôn đầy đủ), để hai quảng cáo không bao giờ đứng liền nhau.',
      'Ở chế độ xem danh sách: một hàng sau mỗi 4 tin đăng.',
      'tối đa bốn vị trí trên trang chủ đề và trang danh sách bài hướng dẫn; tối đa ba vị trí trên trang tin đăng (bên dưới tin đăng, sau mục “Tin tương tự” và sau mục “Đã xem gần đây”) và trang giá theo mẫu sản phẩm; tối đa hai vị trí trên công cụ và trang tính toán; và một vị trí trên bài trợ giúp và trang trường học.',
      'quảng cáo chỉ được tải khi vị trí của quảng cáo đến gần màn hình',
      'Quảng cáo này không phải là tin đăng và không bao giờ làm thay đổi thứ tự của tin đăng.',
      'mỗi quảng cáo của Google đều có biểu tượng AdChoices của Google',
      'Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể lựa chọn trong phần cài đặt cookie — trừ trong trình duyệt hoặc ứng dụng nơi người truy cập đã nhấn nút “Tắt quảng cáo” bên cạnh một quảng cáo và Google đã xác nhận eno.vn được thêm vào, hoặc đã có sẵn trong, mục yêu thích của người đó trên Google.',
      'trước ngày 3 tháng 12 năm 2026 không còn được tính, vì Google chưa từng xác nhận.',
      'Người truy cập đã bật Quảng cáo, theo thông báo có nêu tên Google AdSense, có thể thấy quảng cáo được Google cá nhân hóa bằng cookie của Google; mọi người khác thấy quảng cáo không được cá nhân hóa.',
      'Khi tắt Quảng cáo, quảng cáo từ đó trở đi không được cá nhân hóa.',
      'Trong ứng dụng eno.vn, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, quảng cáo của Google được hiển thị cho mọi người dùng và luôn không được cá nhân hóa',
      'trên Android, trong đó có mã nhận dạng quảng cáo; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA)',
      'Khi nhận được yêu cầu hợp lệ, eno.vn gỡ hoặc chặn quảng cáo đó trong vòng 24 giờ.',
      'Điều 23 Luật Quảng cáo (được sửa đổi, bổ sung bởi Luật số 75/2025/QH15)',
    ]) expect(vi, fact.slice(0, 40)).toContain(fact)
    // ⛔ Version 8's consent-only rule is gone in both languages.
    expect(g).not.toMatch(/loads only for a visitor|nothing is requested from Google|stops Google\'s ads from the next page/)
    expect(vi).not.toMatch(/chỉ được tải cho người truy cập|không có yêu cầu nào được gửi tới Google|ngừng hiển thị chậm nhất/)
    // ⛔ …and version 9's "never in its apps" (the Quy chế's version 10 put Google's ads in the apps).
    expect(g).not.toContain('on its website, never in its apps')
    expect(vi).not.toContain('trên website, không bao giờ trong ứng dụng')
    // ⛔ …and version 10's one row per page of 12 (the Quy chế's version 11 replaced it).
    expect(g).not.toContain('at the end of each page of 12 cards')
    expect(vi).not.toContain('ở cuối mỗi trang gồm 12 thẻ')
    // ⛔ …and version 12's card per ten listings, one space per page, and the tap that removed ads by itself (version 13).
    expect(g).not.toMatch(/10 listings|one space each|preferred source|whether or not they make that choice/)
    expect(vi).not.toMatch(/10 tin đăng|nguồn ưu tiên|dù người đó có chọn hay không/)
  })

  it('keeps eno’s own ads as they were: one standard feed card, labelled "Ad" / "Quảng cáo"', async () => {
    const en = section(await render('en'), 'placement')
    expect(en).toContain('Your own ad appears in one standard place: the first card on page one of the home feed, category and search results')
    expect(en).toContain('It is labelled "Ad" in the reader\'s own language')
  })
})

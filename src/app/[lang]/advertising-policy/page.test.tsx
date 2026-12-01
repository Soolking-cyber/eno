import type { ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * /advertising-policy and Google AdSense (owner, 2026-11-29: Google display ads in the feed and inline on public pages; since
 * 2026-11-30, "no need to ask just serve everyone" — every website visitor, personalised only with Advertising; the Quy chế's
 * versions 8 and 9, Article 14; and since its version 10, the same day — owner: "ios and android apps next they should show ads
 * too" — the eno apps from iOS 1.4 and Android 1.0.6, through Google's Mobile Ads SDK, always non-personalised; and since its
 * version 11, the same day — "… no more than 1 ad per 10 products scrolled" — the feeds' native ad placements). The page names eno's own ads AND Google's: "Who advertises" is scoped to the ads eno sells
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
      // The Quy chế's version 11: the feeds' places, the labels, the formats and the lazy load.
      'In the grid view of the home feed, category and search results: one row after the first page of 12 cards, then, from the third page of listings, an ad card two listing cards wide (the full width of a phone screen) at the start of each block of 10 listings, so at least 10 listings always separate two ads.',
      'In the list view: one row after every 10 listings. The map and video views have none, and neither do the Services category, its aisles or searches for visa, immigration, permit or legal services.',
      'Each is labelled "Advertisement" and carries Google\'s own ad marking (such as an "Ad" badge or the AdChoices icon).',
      'In the feeds Google may show an in-feed ad styled like the feed — a picture beside a short text — or a display ad, and an ad loads only when its place comes near the screen.',
      'None appear on the legal pages, on account, dashboard, messages, posting, sign-in or admin pages, or on a seller\'s storefront.',
      'They are not listings and never change the order of listings.',
      'Google sells these ads and verifies its advertisers under its own policies, and every Google ad carries Google\'s AdChoices mark',
      'competing classifieds sites, and Google\'s immigration-law ad category',
      'reviews ads in Google\'s Ad review center',
      'Google\'s ads are shown to every visitor of the website, whatever they choose in the cookie settings — except where the visitor tapped “Remove ads” beside an ad (or ticked the cookie notice\'s earlier “No ads”), which opens Google\'s page for choosing eno.vn as a preferred source in Google Search',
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
      'Ở chế độ xem lưới của bảng tin trang chủ, trang danh mục và kết quả tìm kiếm: một hàng sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ ba, một thẻ quảng cáo rộng bằng hai thẻ tin đăng (rộng hết màn hình trên điện thoại) ở đầu mỗi nhóm 10 tin đăng, để giữa hai quảng cáo luôn có ít nhất 10 tin đăng.',
      'Ở chế độ xem danh sách: một hàng sau mỗi 10 tin đăng.',
      'quảng cáo chỉ được tải khi vị trí của quảng cáo đến gần màn hình',
      'Quảng cáo này không phải là tin đăng và không bao giờ làm thay đổi thứ tự của tin đăng.',
      'mỗi quảng cáo của Google đều có biểu tượng AdChoices của Google',
      'Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể lựa chọn trong phần cài đặt cookie — trừ khi người truy cập đã nhấn nút “Tắt quảng cáo” bên cạnh một quảng cáo (hoặc đã đánh dấu ô “Tắt quảng cáo” trước đây trên thông báo cookie)',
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
  })

  it('keeps eno’s own ads as they were: one standard feed card, labelled "Ad" / "Quảng cáo"', async () => {
    const en = section(await render('en'), 'placement')
    expect(en).toContain('Your own ad appears in one standard place: the first card on page one of the home feed, category and search results')
    expect(en).toContain('It is labelled "Ad" in the reader\'s own language')
  })
})

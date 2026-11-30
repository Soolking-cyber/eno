import type { ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * /advertising-policy and Google AdSense (owner, 2026-11-29: Google display ads in the feed and inline on public pages; since
 * 2026-11-30, "no need to ask just serve everyone" — every website visitor, personalised only with Advertising; the Quy chế's
 * versions 8 and 9, Article 14). The page names eno's own ads AND Google's: "Who advertises" is scoped to the ads eno sells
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
      'shows display ads from Google AdSense on its website, never in its apps',
      'one row labelled "Advertisement" at the end of each page of 12 cards in the home feed, category and search results',
      'None appear on the legal pages, on account, dashboard, messages, posting, sign-in or admin pages, or on a seller\'s storefront.',
      'They are not listings and never change the order of listings.',
      'Google sells these ads and verifies its advertisers under its own policies, and every Google ad carries Google\'s AdChoices mark',
      'competing classifieds sites, and Google\'s immigration-law ad category',
      'reviews ads in Google\'s Ad review center',
      'Google\'s ads are shown to every visitor of the website, whatever they choose in the cookie settings.',
      'A visitor who has switched on Advertising, in answer to the notice that names Google AdSense, may see ads Google personalises with its cookies; everyone else sees non-personalised ads.',
      'Switching Advertising off makes the ads non-personalised from then on.',
      `To report a Google ad, write to ${COMPANY.email}`,
      'On a valid request eno.vn removes or blocks that ad within 24 hours.',
      'Article 23 of the Law on Advertising (as amended by Law No. 75/2025/QH15)',
    ]) expect(g, fact.slice(0, 40)).toContain(fact)
    const vi = section(await render('vi'), 'google-ads')
    for (const fact of [
      'hiển thị quảng cáo hiển thị của Google AdSense trên website, không bao giờ trong ứng dụng',
      'một hàng có nhãn "Quảng cáo" ở cuối mỗi trang gồm 12 thẻ',
      'Quảng cáo này không phải là tin đăng và không bao giờ làm thay đổi thứ tự của tin đăng.',
      'mỗi quảng cáo của Google đều có biểu tượng AdChoices của Google',
      'Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể lựa chọn trong phần cài đặt cookie.',
      'Người truy cập đã bật Quảng cáo, theo thông báo có nêu tên Google AdSense, có thể thấy quảng cáo được Google cá nhân hóa bằng cookie của Google; mọi người khác thấy quảng cáo không được cá nhân hóa.',
      'Khi tắt Quảng cáo, quảng cáo từ đó trở đi không được cá nhân hóa.',
      'Khi nhận được yêu cầu hợp lệ, eno.vn gỡ hoặc chặn quảng cáo đó trong vòng 24 giờ.',
      'Điều 23 Luật Quảng cáo (được sửa đổi, bổ sung bởi Luật số 75/2025/QH15)',
    ]) expect(vi, fact.slice(0, 40)).toContain(fact)
    // ⛔ Version 8's consent-only rule is gone in both languages.
    expect(g).not.toMatch(/loads only for a visitor|nothing is requested from Google|stops Google\'s ads from the next page/)
    expect(vi).not.toMatch(/chỉ được tải cho người truy cập|không có yêu cầu nào được gửi tới Google|ngừng hiển thị chậm nhất/)
  })

  it('keeps eno’s own ads as they were: one standard feed card, labelled "Ad" / "Quảng cáo"', async () => {
    const en = section(await render('en'), 'placement')
    expect(en).toContain('Your own ad appears in one standard place: the first card on page one of the home feed, category and search results')
    expect(en).toContain('It is labelled "Ad" in the reader\'s own language')
  })
})

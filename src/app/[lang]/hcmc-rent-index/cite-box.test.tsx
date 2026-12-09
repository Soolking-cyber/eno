// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { renderToString } from 'react-dom/server'
import { LanguageProvider } from '@/context/language-context'
import { CiteBox } from './cite-box'

/**
 * ⛔ CC BY 4.0 (owner, 2026-12-09: "pick one for maximum backlinks", reversing decision 9's "a link welcome"): credit eno.vn with
 * a link, AND the same sentence says the link may be nofollow — terms requiring a link the linking site may not qualify are
 * what Google's spam policies list as link spam.
 */
const PAGE_URL = 'https://eno.vn/hcmc-rent-index'
type Chart = { src: string; alt: string; snippet: string }
const render = (lang: 'en' | 'vi', chart?: Chart) => {
  const el = document.createElement('div')
  el.innerHTML = renderToString(
    <LanguageProvider initialLang={lang} initialViDict={{}}>
      <CiteBox url={PAGE_URL} htmlSnippet={`<a href="${PAGE_URL}">HCMC Rent Index, eno.vn (October 2026)</a>`} citation={`eno.vn (2026). Ho Chi Minh City Rent Index, 20 October 2026. ${PAGE_URL}`} chart={chart} />
    </LanguageProvider>,
  )
  return el
}

describe('the cite box', () => {
  it.each([
    ['en', 'Free to reuse under the CC BY 4.0 licence: credit eno.vn with a link to this page (a nofollow link is fine).', 'Read the licence'],
    ['vi', 'Được tự do sử dụng lại theo giấy phép CC BY 4.0: vui lòng ghi nguồn eno.vn kèm liên kết đến trang này (liên kết nofollow cũng được).', 'Xem giấy phép'],
  ] as const)('%s: states the CC BY 4.0 terms in one sentence, a nofollow link allowed in it, and links the licence', (lang, terms, label) => {
    const el = render(lang)
    const first = el.querySelector('#cite p')!
    expect(first.textContent).toBe(`${terms} ${label}`)
    const licence = first.querySelector('a')!
    expect([licence.getAttribute('href'), licence.getAttribute('rel')]).toEqual(['https://creativecommons.org/licenses/by/4.0/', 'license noopener'])
  })

  it.each(['en', 'vi'] as const)('%s: still shows the address to credit, as a link, under the terms', (lang) => {
    const links = [...render(lang).querySelectorAll('#cite p a')].slice(1)
    expect(links.map((a) => [a.getAttribute('href'), a.textContent])).toEqual([[PAGE_URL, PAGE_URL]])
  })

  it('offers the chart inside the box (owner, 2026-12-09), on the same terms, with no second credit link', () => {
    const chart = { src: '/og/charts/hcmc-rent-index.vi.png', alt: 'Biểu đồ', snippet: '<img src="https://eno.vn/og/charts/hcmc-rent-index.png">\n<p>Source: <a href="https://eno.vn/hcmc-rent-index">eno.vn</a></p>' }
    const el = render('vi', chart)
    const img = el.querySelector('#cite img')!
    expect([img.getAttribute('src'), img.getAttribute('alt'), img.getAttribute('width'), img.getAttribute('height')]).toEqual([chart.src, 'Biểu đồ', '1200', '630'])
    expect([...el.querySelectorAll('#cite code')].map((c) => c.textContent)).toContain(chart.snippet)
    expect(el.textContent).toContain('Nhúng biểu đồ này')
    expect(el.querySelectorAll('#cite p a'), 'the licence and the address, no second credit link').toHaveLength(2)
    expect(render('en').querySelector('#cite img'), 'no chart, no picture').toBeNull()
  })
})

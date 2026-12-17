import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { hagaPageBody, hagaTextOf, parseHagaList, parseHagaPage, walkHagaList, type HagaFetch } from './haga-read'

const fixture = (name: string) => readFileSync(join(__dirname, '__fixtures__/haga-sync', name), 'utf8')

/** A list page in HAGA's own markup (the shapes of list-used-p1.html): `count` products, the pager saying `current`. */
function listPage(current: number, lastIndex: number, paths: string[]): string {
  const cards = paths.map((p, i) => `<div class="b03_item">
      <a href='${p}'>
        <p class="b03_itm_img"><img class="lazyload"src="data:image/svg+xml;base64,PHN2Zz4=" data-src='/UserFile/Products/${i}_smallSize.jpg' alt="x" /></p>
        <h3 class="b03_itm_ttl">Product ${p}</h3>
      </a>
      <p class="b03_itm_bottom">
          <span class="price"><span class='new'>1.${String(100 + i).padStart(3, '0')}.000đ</span></span>
      </p>
  </div>`).join('\n')
  const link = (i: number, text: string) => `<a href="javascript:__doPostBack(&#39;ctl00$MainContent$PQTPager1&#39;,&#39;${i}&#39;)">${text}</a>`
  const pages = Array.from({ length: lastIndex + 1 }, (_, i) => (i + 1 === current ? `<strong>${current}</strong>` : link(i, String(i + 1)))).join('&nbsp;')
  return `<input type="hidden" name="__VIEWSTATE" id="__VIEWSTATE" value="VS&#43;1" />
<input type="hidden" name="__VIEWSTATEGENERATOR" id="__VIEWSTATEGENERATOR" value="ABC" />
<div class="b03_list">${cards}</div>
<ul id="ctl00_MainContent_div_page" class="pager"><span id="ctl00_MainContent_PQTPager1" name="ctl00$MainContent$PQTPager1">${pages}</span></ul>`
}

/** A site of `pages` list pages, `size` products each (the last `lastSize`), served from page 1's POST bodies. */
function site(pages: number, size: number, lastSize: number, tamper: (index: number, html: string) => string | { status: number } = (_, h) => h): HagaFetch {
  const html = (index: number) => listPage(index + 1, pages - 1, Array.from({ length: index === pages - 1 ? lastSize : size }, (_, k) => `/p-${index}-${k}.html`))
  return async (url, init) => {
    const index = init?.method === 'POST' ? Number(new URLSearchParams(init.body).get('__EVENTARGUMENT')) : 0
    if (init?.method === 'POST') expect(new URLSearchParams(init.body).get('__VIEWSTATE')).toBe('VS+1')
    const out = tamper(index, html(index))
    return typeof out === 'string' ? { status: 200, text: out, url } : { status: out.status, text: '', url }
  }
}
const noSleep = async () => {}

describe('HAGA list pages', () => {
  it('reads a real page 1: twenty cards, the pager (page 1 of 12) and the form state', () => {
    const p = parseHagaList(fixture('list-used-p1.html'))
    expect([p.items.length, p.blocks, p.current, p.lastIndex]).toEqual([20, 20, 1, 11])
    expect(p.items[0]).toEqual({ path: '/iphone-17-256gb-cu-dep.html', name: 'iPhone 17 256GB Cũ Đẹp', price: 24_690_000, thumb: '/UserFile/Products/2026_11_12_23_08_30_36_smallSize.jpg' })
    expect(p.form).toEqual({ __EVENTTARGET: 'ctl00$MainContent$PQTPager1', __EVENTARGUMENT: '', __VIEWSTATE: 'VIEWSTATE-OF-PAGE-1', __VIEWSTATEGENERATOR: expect.any(String) })
  })
  it('reads the real last page: ten cards, page 12, the same last index', () => {
    const p = parseHagaList(fixture('list-used-p12.html'))
    expect([p.items.length, p.current, p.lastIndex]).toEqual([10, 12, 11])
    expect(p.items.every((i) => /^\/[a-z0-9-]+\.html$/.test(i.path) && i.price! > 1_000_000)).toBe(true)
  })
  it('a card that says "Liên hệ" (ask) has no price; a struck-through old price is not the price', () => {
    const p = parseHagaList(listPage(1, 0, ['/a.html', '/b.html'])
      .replace("<span class='new'>1.100.000đ</span>", '<span class=\'new\'>Liên hệ</span>')
      .replace("<span class='new'>1.101.000đ</span>", "<span class='new'>900.000đ</span><span class='old'>1.200.000đ</span>"))
    expect(p.items.map((i) => i.price)).toEqual([null, 900_000])
  })
  it('asks for a page by posting page 1’s own state with the page’s 0-based index', () => {
    const body = new URLSearchParams(hagaPageBody({ __EVENTTARGET: 'x', __EVENTARGUMENT: '', __VIEWSTATE: 'a+b/c=', __VIEWSTATEGENERATOR: 'G' }, 4))
    expect(Object.fromEntries(body)).toEqual({ __EVENTTARGET: 'ctl00$MainContent$PQTPager1', __EVENTARGUMENT: '4', __VIEWSTATE: 'a+b/c=', __VIEWSTATEGENERATOR: 'G' })
  })
})

describe('walkHagaList — complete only when it proves it', () => {
  it('walks every page once and hands back every product', async () => {
    const w = await walkHagaList('https://hagasmartech.com', '/san-pham-cu/', site(4, 20, 7), noSleep, 0)
    expect(w).toMatchObject({ complete: true, pages: 4 })
    expect(w.items).toHaveLength(67)
  })
  it.each([
    ['a page that answers an error', (i: number, h: string) => (i === 2 ? { status: 503 } : h)],
    ['a page that is not the page asked for', (i: number, h: string) => (i === 2 ? h.replace('<strong>3</strong>', '<strong>1</strong>') : h)],
    ['a short page before the last', (i: number, h: string) => (i === 1 ? h.replace(/<div class="b03_item">[\s\S]*?<\/div>\s*(?=<div class="b03_item">)/, '') : h)],
    ['a card the parser cannot read', (i: number, h: string) => (i === 1 ? h.replace("<h3 class=\"b03_itm_ttl\">", '<h4>') : h)],
    ['a list that grew a page during the walk', (i: number, h: string) => (i === 3 ? h.replace('</span></ul>', '&nbsp;<a href="javascript:__doPostBack(&#39;ctl00$MainContent$PQTPager1&#39;,&#39;4&#39;)">5</a></span></ul>') : h)],
    ['a product on two pages (the order moved under the walk)', (i: number, h: string) => (i === 2 ? h.replace("href='/p-2-0.html'", "href='/p-1-5.html'") : h)],
    ['a page with no pager at all', (i: number, h: string) => (i === 0 ? h.replace(/<ul id="ctl00_MainContent_div_page"[\s\S]*<\/ul>/, '') : h)],
  ])('%s → incomplete', async (_, tamper) => {
    const w = await walkHagaList('https://hagasmartech.com', '/san-pham-cu/', site(4, 20, 7, tamper), noSleep, 0)
    expect(w.complete).toBe(false)
  })
  it('a fetch that throws is an incomplete read, never an exception', async () => {
    const w = await walkHagaList('https://hagasmartech.com', '/x/', async () => { throw new Error('reset') }, noSleep, 0)
    expect(w).toMatchObject({ complete: false, items: [] })
  })
})

describe('HAGA product pages — parse_products.py in TypeScript', () => {
  it('reads a page saved by the 2026-11-25 research exactly as the import read it (data.json)', () => {
    const p = parseHagaPage(fixture('page-used-vi-2026-11-25.html'))!
    expect({ title: p.title, sku: p.sku, price: p.price, stock: p.stock, intro: p.intro, image: p.image, gallery: p.gallery, crumbs: p.crumbs }).toEqual({
      title: 'iPhone 13 128GB Cũ Đẹp', sku: 'IP13-128-BLUE-LN', price: 11_700_000, stock: 1,
      intro: 'iPhone 13 128GB Cũ Đẹp 99% với chip A15 Bionic, màn hình 6.1 inch. Máy kiểm tra kỹ trước khi giao, bảo hành 6 tháng tại HAGA An Khánh (Thảo Điền), TP.HCM.',
      image: '/UserFile/Products/2026_11_16_21_31_54_87.jpg', gallery: ['/UserFile/Products/2026_11_16_21_31_54_87.jpg'], crumbs: ['Sản phẩm cũ', 'Pre-owned iPhone'],
    })
    // The description, byte for byte what the research's data.json holds for this page (37 lines).
    expect(createHash('sha256').update(p.description!).digest('hex')).toBe('5c503d3443166fcb84c239947470371245912697f8b67dfa6727c1cd0e1b85e1')
    expect(p.kind).toBe('used')
  })
  it('reads today’s used page in both languages, and finds the English twin by its hreflang link', () => {
    const vi = parseHagaPage(fixture('page-used-vi.html'))!
    const en = parseHagaPage(fixture('page-used-en.html'))!
    expect([vi.kind, vi.price, en.price, vi.image]).toEqual(['used', 38_180_000, 38_180_000, '/UserFile/Products/2026_12_02_13_09_32_08.jpg'])
    expect(vi.enUrl).toBe('https://hagasmartech.com/en/macbook-air-m4-15-inch-2025-10-core-cpu-10-core-gpu-16gb-512gb-70w-adapter-pre-owned-like-new.html')
    expect(en.title).toBe('MacBook Air M4 15-inch 2025 10-Core CPU 10-Core GPU 16GB 512GB 70W Adapter Pre-Owned Like New')
    expect(en.crumbs).toEqual(['Pre-owned Products', 'Pre-owned MacBook'])
    expect(vi.description).toMatch(/^# MacBook Air M4 15 inch 2025/)
  })
  it('a repair page is a service; a sold device’s page is "Ngừng kinh doanh" (discontinued), still a 200', () => {
    const svc = parseHagaPage(fixture('page-service-vi.html'))!
    expect([svc.kind, svc.crumbs, svc.price]).toEqual(['service', ['Dịch vụ sửa chữa', 'Sửa chữa iPhone'], 1_940_000])
    expect(parseHagaPage(fixture('page-service-en.html'))!.title).toBe('iPhone 15 Pro Max Back Housing Replacement')
    expect(parseHagaPage(fixture('page-discontinued-vi.html'))).toMatchObject({ kind: 'discontinued', title: 'iPhone 15 256GB Cũ Đẹp' })
  })
  it('a page that is not a product page reads as null', () => {
    expect(parseHagaPage('<html><body><h1>404</h1></body></html>')).toBeNull()
  })
  it('text_of: headings, list items, breaks and entities as the research wrote them', () => {
    expect(hagaTextOf('<h2>Specs</h2><ul><li>A15 &ndash; fast</li><li></li></ul><p>Line one<br/>Line&nbsp;two &minus; 5</p><script>x()</script>'))
      .toBe('# Specs\n- A15 – fast\nLine one\nLine two − 5')
  })
})

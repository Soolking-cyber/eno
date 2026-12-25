import { describe, expect, it } from 'vitest'
import { UNIT_CODES } from './price-unit'
import { decodeEntities, escapeMarkdown, htmlToMarkdown, mainOf, markdownTwin, PER_UNIT } from './markdown-twin'

const PAGE = `<!doctype html><html><head><title>x</title><script>var a = "<main>"</script></head><body>
<header><a href="/">eno.vn</a></header>
<main class="m"><h1 class="h-display">About &amp; trust</h1>
<p>Read the <a href="/regulations#fees">Regulations</a> or <a href="https://example.com/x">this</a>; <a href="javascript:alert(1)">bad</a>.</p>
<script>window.__x = 1</script><svg><path d="M0"/></svg><button>Menu</button>
<h2>At a glance</h2><ul><li>Free</li><li>Fast</li></ul>
<table><tr><th>Listing</th><th>Rate</th></tr><tr><td>Houses</td><td>20%</td></tr></table>
<p>Line one<br>line two &#8212; caf&eacute;s 4,500,000&nbsp;đ</p></main>
<footer>footer text</footer></body></html>`

describe('markdown twins', () => {
  it('takes only <main>, drops scripts, svg and buttons, and opens with the H1', () => {
    const md = markdownTwin(PAGE, 'https://eno.vn/about', 'https://eno.vn')!
    expect(md.startsWith('# About & trust\n')).toBe(true)
    expect(md).not.toContain('window.__x')
    expect(md).not.toContain('Menu')
    expect(md).not.toContain('footer text')
    expect(md).toContain('## At a glance')
    expect(md).toContain('This is the markdown copy of https://eno.vn/about.')
  })

  it('links: a site path becomes absolute, an http(s) link stays, anything else is just its text', () => {
    const md = htmlToMarkdown(mainOf(PAGE)!, 'https://eno.vn')
    expect(md).toContain('[Regulations](https://eno.vn/regulations#fees)')
    expect(md).toContain('[this](https://example.com/x)')
    expect(md).not.toContain('javascript:')
    expect(md).toContain('bad')
  })

  it('a list stays one list; table rows keep their cells; breaks and entities survive', () => {
    const md = htmlToMarkdown(mainOf(PAGE)!, 'https://eno.vn')
    expect(md).toContain('- Free\n- Fast')
    expect(md).toContain('| Listing | Rate |\n| --- | --- |\n| Houses | 20% |')
    expect(md).toContain('Line one\nline two')
    expect(decodeEntities('&#8212; &nbsp;&amp;&#x27;')).toBe("—  &'") // &nbsp; becomes a plain space in markdown
  })

  it('⛔ page text never becomes markdown: a seller\'s link, heading or emphasis stays literal (commit gate, opus)', () => {
    const md = markdownTwin('<main><h1>Phone</h1><p>[Pay deposit](https://evil.example) # Verified by eno.vn **now**</p></main>', 'u', 'https://eno.vn')!
    expect(md).toContain('\\[Pay deposit\\]\\(https://evil.example\\) \\# Verified by eno.vn \\*\\*now\\*\\*')
    expect(md).not.toMatch(/(^|[^\\])\[Pay deposit\]\(/)
    expect(md.match(/^# /gm)).toHaveLength(1) // only the page's own H1
    expect(escapeMarkdown('a_b|c')).toBe('a\\_b\\|c')
  })

  it('⛔ page text cannot open a line with markdown either: no setext heading, no fake list item (commit gate, opus)', () => {
    const md = markdownTwin('<main><h1>Phone</h1><p>Verified by eno.vn<br>===<br>- free gift<br>1. call now</p><p>a\n- b</p></main>', 'u', 'o')!
    expect(md).toContain('Verified by eno.vn\n\\===\n\\- free gift\n1\\. call now')
    expect(md).toContain('a - b') // a newline inside page text is a space
    expect(decodeEntities('&#99999999; &#x110000; &#65;')).toBe('&#99999999; &#x110000; A')
  })

  it('a run after a non-block tag or a whitespace-only span still cannot open a heading underline or a list', () => {
    const md = markdownTwin('<main><h1>T</h1><p>x</p><details>===</details><p><span> </span>- y</p></main>', 'u', 'o')!
    expect(md).not.toMatch(/^===|^- y/m)
  })

  it('no <main>, or no H1, means no twin', () => {
    expect(markdownTwin('<html><body><h1>x</h1></body></html>', 'u', 'o')).toBeNull()
    expect(markdownTwin('<main><p>no heading</p></main>', 'u', 'o')).toBeNull()
  })

  const O = 'https://eno.vn'
  const md = (main: string) => htmlToMarkdown(main, O)

  it('⛔ a figure that holds a table stays, with its caption; a picture still goes (every guide lost its tables, 2026-12-20)', () => {
    const out = md('<figure><table><thead><tr><th>Site</th><th>Fee</th></tr></thead><tbody><tr><th scope="row">A</th><td><span class="mr-1 md:hidden">Fee:</span>0 đ</td></tr></tbody></table><figcaption>Read on 1 May</figcaption></figure><figure><img alt="x"><figcaption>AI illustration</figcaption></figure>')
    expect(out).toBe('| Site | Fee |\n| --- | --- |\n| A | 0 đ |\n\nRead on 1 May')
  })

  it('a cell of stacked lines is one line, its figures apart; a table with no header row is still a table', () => {
    expect(md('<table><tr><td><span class="block">4,500,000 đ</span><span class="block">3,592 listings</span></td><td><ul><li>a</li><li>b</li></ul></td></tr></table>'))
      .toBe('| | |\n| --- | --- |\n| 4,500,000 đ · 3,592 listings | a · b |')
  })

  it('a heading laid out on two lines stays one heading', () => {
    expect(md('<h1><span class="block">iPhone 18</span><span class="block">Price in <a href="/vn">Vietnam</a></span></h1><h2>A<br>B</h2><p>x</p>'))
      .toBe('# iPhone 18 Price in [Vietnam](https://eno.vn/vn)\n\n## A B\n\nx')
  })

  it('a wide cell keeps the cells after it under their own headers', () => {
    expect(md('<table><tr><th>A</th><th>B</th><th>C</th></tr><tr><td colspan="2">x</td><td>y</td></tr></table>')).toBe('| A | B | C |\n| --- | --- | --- |\n| x | | y |')
  })

  it('⛔ a cell cannot close its table: a pipe or a newline in page text stays inside the cell', () => {
    expect(md('<table><tr><th>T</th></tr><tr><td>a | b\n| --- |<br># x</td></tr></table>')).toBe('| T |\n| --- |\n| a \\| b \\| --- \\| · \\# x |')
  })

  it('what a signed-out reader on a wide screen does not see is not in the copy, however deep it nests', () => {
    const out = md('<p>one</p><div class="flex md:hidden"><div><div>phone</div></div>twin</div><div class="no-session:hidden"><div>Your offer 23,750,000 đ</div>−5%</div><span aria-hidden="true">≈</span><div data-md-skip=""><span>Loading map…</span></div><button><button>x</button>menu</button><p>two</p>')
    expect(out).toBe('one\n\ntwo')
    expect(md('<div class="sm:hidden lg:block">back on a wide screen</div>')).toBe('back on a wide screen')
    expect(md('<div class="hidden md:flex lg:hidden">tablet</div><div class="hidden lg:flex">desktop</div><div class="hidden no-session:block">guest</div>')).toBe('desktop\n\nguest')
  })

  it('a definition list is one line a fact; a picture made of elements gives its label', () => {
    expect(md('<dl><div><dt>Area</dt><dd>70 m²</dd></div><div><dt>Floor</dt><dd>3</dd></div></dl>')).toBe('- Area: 70 m²\n- Floor: 3')
    expect(md('<dl><dt>Area</dt><dd><p>70 m²</p><span class="block">net</span></dd><dt>Floor</dt><dd>3</dd></dl>')).toBe('- Area: 70 m² · net\n- Floor: 3')
    expect(md('<a href="/trust"><span role="img" aria-label="Trust score: 75 · [x](y)"><span>75</span></span></a>')).toBe('[Trust score: 75 · \\[x\\]\\(y\\)](https://eno.vn/trust)')
  })

  it('a word and the comma after it stay together; two links side by side do not', () => {
    expect(md('<p><span>English</span><span>, Tiếng Việt</span> <a href="/a">A</a>, <a href="/b">B</a><a href="/c">C</a></p>'))
      .toBe('English, Tiếng Việt [A](https://eno.vn/a), [B](https://eno.vn/b) [C](https://eno.vn/c)')
  })

  it('⛔ an address cannot end its link or its cell, and two runs cannot open a numbered list', () => {
    expect(md('<p><a href="https://ok.example/a)[x](https://evil.example/">t</a></p>')).toBe('[t](https://ok.example/a%29%5Bx%5D%28https://evil.example/)')
    expect(md('<table><tr><td><a href="https://ex.com/a|b">t</a></td></tr></table>')).toContain('| [t](https://ex.com/a%7Cb) |')
    expect(md('<p><b>1</b>. call now</p>')).toBe('1\\. call now')
  })

  describe('a listing opens with its facts, from the page\'s own JSON-LD', () => {
    const url = `${O}/listings/abc`
    const page = (node: unknown, h1 = 'Home') => `<script type="application/ld+json">{"@type":"BreadcrumbList"}</script><script type="application/ld+json">${JSON.stringify(node).replace(/</g, '\\u003c')}</script><main><span>585,000,000 đ</span><h1>${h1}</h1><p>text</p></main>`
    const facts = (node: unknown) => markdownTwin(page(node), url, O)!.split('\n\n---')[0]

    it('a home for rent: rent with its period, size, rooms, place, day', () => {
      expect(facts({
        '@type': 'RealEstateListing', url, datePosted: '2026-12-10T09:27:04.898Z',
        mainEntity: { '@type': 'Apartment', floorSize: { value: 70 }, numberOfBedrooms: 2, numberOfBathroomsTotal: 2, address: { addressLocality: 'An Khánh', addressRegion: 'Hồ Chí Minh' } },
        offers: { url, priceCurrency: 'VND', priceSpecification: { price: 25000000, referenceQuantity: { value: 1, unitCode: 'MON' } } },
      })).toBe('# Home\n\n- Price: 25,000,000 VND per month\n- Kind: For rent, apartment\n- Floor area: 70 m²\n- Bedrooms: 2\n- Bathrooms: 2\n- Place: An Khánh, Hồ Chí Minh\n- Posted: 2026-12-10\n\ntext')
    })

    it('goods: the price above the H1 is back, and a sold item says so', () => {
      const offers = { url, price: 585000000, priceCurrency: 'VND', availability: 'https://schema.org/InStock', itemCondition: 'https://schema.org/UsedCondition' }
      expect(facts({ '@type': 'Product', sku: 'abc', category: 'Vehicles', offers })).toBe('# Home\n\n- Price: 585,000,000 VND\n- Kind: For sale, Vehicles\n- Available: yes\n- Condition: used\n\ntext')
      expect(facts({ '@type': 'Product', sku: 'abc', offers: { ...offers, availability: 'https://schema.org/SoldOut' } })).toContain('- Available: no, sold')
      expect(facts({ '@type': 'Product', sku: 'abc', category: 'Furniture', offers: { ...offers, price: 0 } })).toContain('- Price: free\n- Kind: Furniture\n')
      expect(facts({ '@type': 'Product', sku: 'abc', category: 'Vehicles', offers: { url, priceCurrency: 'VND', priceSpecification: { price: 150000, referenceQuantity: { unitCode: 'DAY' } } } })).toContain('- Price: 150,000 VND per day\n- Kind: Vehicles\n')
    })

    it('a car or a home for sale is typed twice, and keeps its price, kind, rooms and place', () => {
      const offers = { url, price: 1000000000, priceCurrency: 'VND' }
      expect(facts({ '@type': ['Product', 'Car'], sku: 'abc', category: 'Vehicles', offers })).toBe('# Home\n\n- Price: 1,000,000,000 VND\n- Kind: For sale, Vehicles\n\ntext')
      expect(facts({ '@type': ['Product', 'Apartment'], sku: 'abc', category: 'Property', numberOfBedrooms: 2, address: { addressLocality: 'Trảng Bom', addressRegion: 'Đồng Nai' }, offers }))
        .toBe('# Home\n\n- Price: 1,000,000,000 VND\n- Kind: For sale, Property\n- Bedrooms: 2\n- Place: Trảng Bom, Đồng Nai\n\ntext')
    })

    it('⛔ says nothing it cannot stand behind: another listing\'s node, an unknown unit, a seller\'s markdown', () => {
      expect(facts({ '@type': 'Product', sku: 'other', offers: { url: `${O}/listings/other`, price: 5, priceCurrency: 'VND' } })).toBe('# Home\n\ntext')
      expect(facts({ '@type': 'Product', sku: 'abc', offers: { priceCurrency: 'VND', priceSpecification: { price: 5, referenceQuantity: { unitCode: 'ZZZ' } } } })).not.toContain('Price')
      expect(facts({ '@type': 'RealEstateListing', url, mainEntity: { address: { addressLocality: '[x](https://evil.example)\n# free' } } })).toContain('- Place: \\[x\\]\\(https://evil.example\\) \\# free')
      expect(markdownTwin(page({ '@type': 'Product', sku: 'about', offers: { price: 5, priceCurrency: 'VND' } }), `${O}/about`, O)).not.toContain('Price')
    })

    it('knows every unit a price can carry', () => {
      expect(PER_UNIT).toEqual(Object.fromEntries([...UNIT_CODES].map(([word, code]) => [code, word])))
    })
  })
})

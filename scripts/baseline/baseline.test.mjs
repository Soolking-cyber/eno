// The comparers must see a planted fault and stay quiet without one.   bun test ./scripts/baseline/baseline.test.mjs
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, test } from 'node:test'
import { chromium } from '@playwright/test'
import { extract } from './extract.mjs'
import { comparePictures } from './pixel-diff.mjs'
import { applyRules, diffFacts, loadRules, unmet } from './seo-diff.mjs'

const PAGE = `<!DOCTYPE html><html lang="en"><head><title>Rent in Vietnam | eno.vn</title>
<meta name="description" content="5,330 homes for rent."/><meta name="eno-guide-digest" content="0123456789abcdef"/><meta name="robots" content="max-image-preview:large"/>
<link rel="canonical" href="https://eno.vn/c/rentals"/><link rel="alternate" hrefLang="vi-VN" href="https://eno.vn/vi/c/rentals"/>
<meta property="og:title" content="Rent in Vietnam"/>
<script type="application/ld+json">{"@type":"JobPosting","title":"Teacher","baseSalary":{"value":100},"datePosted":"2026-12-01"}</script>
<style>body{font:16px sans-serif;margin:20px}a{color:#0a58ca}</style></head>
<body><header><a href="/">eno</a></header><main><h1 id="top">Apartments</h1><p>Two rooms near the river.</p><p>Posted 3 hours ago</p>
<a href="/c/jobs">Jobs</a><button aria-label="Save"></button><noscript>Turn on JavaScript</noscript><img src="/a.webp" alt="A room" width="10" height="10"/></main></body></html>`

const META = { status: 200, headers: { 'content-type': 'text/html; charset=utf-8', 'content-language': 'en' } }
const page = { id: 'x', key: 'x.en' }
const compare = (html, meta = META, rules = loadRules()) => diffFacts(applyRules(extract(PAGE, META), rules, page), applyRules(extract(html, meta), rules, page))
const swap = (a, b) => { assert.ok(PAGE.includes(a), `not in the page: ${a}`); return PAGE.replace(a, b) }

test('the same page has no differences', () => assert.deepEqual(compare(PAGE), []))

const FAULTS = {
  'title': ['Rent in Vietnam | eno.vn', 'Rent in Hanoi | eno.vn', /^title/],
  'canonical': ['canonical" href="https://eno.vn/c/rentals', 'canonical" href="https://eno.vn/c/rental', /^canonical/],
  'JSON-LD value': ['"value":100', '"value":101', /^jsonld\.JobPosting#1\.baseSalary\.value: 100 → 101/],
  'JobPosting key order': ['"@type":"JobPosting","title":"Teacher"', '"title":"Teacher","@type":"JobPosting"', /^jobPostingKeyOrder|^reach\.jobPosting/],
  'paragraph': ['near the river', 'by the river', /^text/],
  'paragraph moved into a hidden block': ['<p>Two', '<p hidden>Two', /^textHidden/],
  'description': ['5,330 homes for rent', '5,330 houses for rent', /^description/],
  'robots': ['max-image-preview:large', 'noindex', /^robots/],
  'hreflang': ['hrefLang="vi-VN"', 'hrefLang="vi"', /^hreflang/],
  'Open Graph': ['og:title" content="Rent', 'og:title" content="Let', /^openGraph/],
  'heading id': ['id="top"', 'id="start"', /^headings/],
  'internal link': ['/c/jobs', '/c/job', /^links/],
  'button name': ['aria-label="Save"', '', /^controls/],
  'noscript': ['Turn on JavaScript', '', /^noscript/],
  'picture sizes': ['width="10" height="10"/>', 'width="10" height="10" srcset="/b.webp 2x"/>', /^images/],
  'picture alt': ['A room', 'Room', /^images/],
  'digest attribute order': ['<meta name="eno-guide-digest" content="0123456789abcdef"/>', '<meta content="0123456789abcdef" name="eno-guide-digest"/>', /^reach\.guideDigest/],
}
for (const [name, [a, b, field]] of Object.entries(FAULTS)) {
  test(`caught: ${name}`, () => {
    const d = compare(swap(a, b))
    assert.ok(d.some((line) => field.test(line)), `not caught; differences: ${JSON.stringify(d)}`)
  })
}

test('caught: status, content language and redirect', () => {
  assert.match(compare(PAGE, { ...META, status: 404 }).join(), /status: 200 → 404/)
  assert.match(compare(PAGE, { ...META, headers: { ...META.headers, 'content-language': 'vi' } }).join(), /headers\.content-language/)
  assert.match(compare(PAGE, { ...META, hops: [{ status: 307, url: 'a', location: 'b' }] }).join(), /redirects/)
})

test('another key order outside JobPosting is no difference', () => {
  const a = extract('<script type="application/ld+json">{"@type":"Article","a":1,"b":2}</script>'), b = extract('<script type="application/ld+json">{"b":2,"a":1,"@type":"Article"}</script>')
  assert.deepEqual(diffFacts(a, b), [])
})

test('caught: a page that no longer shows what it is listed for', () => {
  const facts = extract(PAGE, META)
  assert.deepEqual(unmet(facts, { jsonld: 'JobPosting', digest: true }), [])
  assert.deepEqual(unmet(extract('<p>Gone</p>', { status: 410 }), { jsonld: 'JobPosting', digest: true }).length, 3)
})

test('the age of a listing is allowed, the words around it are not', () => {
  const at = (t) => applyRules(extract(`<main><p>${t}</p></main>`), loadRules(), page)
  assert.deepEqual(diffFacts(at('Hanoi · 12h ago'), at('Hanoi · 13h ago')), [])
  assert.ok(diffFacts(at('Hanoi · 12h ago'), at('Hue · 13h ago')).length > 0)
})

const dir = mkdtempSync(join(tmpdir(), 'baseline-'))
after(() => rmSync(dir, { recursive: true, force: true }))
test('caught: a colour, in the picture only', { timeout: 60_000 }, async () => {
  const recoloured = swap('#0a58ca', '#0d5bd0')
  assert.deepEqual(compare(recoloured), []) // seo-diff does not read CSS, so only the picture can catch it
  const browser = await chromium.launch()
  try {
    const files = []
    for (const [i, html] of [PAGE, PAGE, recoloured].entries()) {
      const p = await browser.newPage({ viewport: { width: 390, height: 300 } })
      await p.setContent(html)
      files.push(join(dir, `${i}.png`))
      await p.screenshot({ path: files[i] })
      await p.close()
    }
    assert.equal((await comparePictures(files[0], files[1])).pixels, 0)
    assert.ok((await comparePictures(files[0], files[2])).pixels > 0)
  } finally { await browser.close() }
})

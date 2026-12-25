// What a search engine, Reach and a reader without JavaScript get from one page, taken from its raw HTML.
import { createHash } from 'node:crypto'
import { parse } from 'parse5' // jsdom's own parser (hoisted with it): a whole jsdom per page is six times slower

const BLOCK = new Set('address article aside blockquote body caption dd details dialog div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol option p pre section select summary table tbody td tfoot th thead tr ul button label legend'.split(' '))
const SKIP = new Set(['script', 'style', 'template', 'noscript', 'svg'])
const clean = (s) => s.replace(/\s+/g, ' ').trim()

const attr = (el, name) => el.attrs.find((a) => a.name === name)?.value ?? null
const PLACES = new Set(['main', 'header', 'footer'])

/** One walk over the document. Text is split where a reader sees a break; hidden parts are kept apart, because text that moves into a hidden
 *  streaming block is lost to a crawler. `el` is every element with its place and its text. */
function read(html) {
  const els = [], main = [], around = [], hidden = []
  let line = ''
  const flush = (to) => { const t = clean(line); if (t) to.push(t); line = '' }
  const visit = (node, at, to, mute) => {
    if (node.nodeName === '#text') { if (!mute) line += node.value; return node.value }
    if (!node.childNodes) return ''
    const tag = node.tagName
    const e = tag ? { tag, node, place: at, head: at === 'head', svg: mute === 'svg', text: '' } : null
    if (e) els.push(e)
    if (tag === 'br') { line += ' '; return ' ' }
    const silent = mute || (tag === 'head' ? 'head' : SKIP.has(tag) ? tag : null)
    const inside = tag === 'head' ? 'head' : PLACES.has(tag) && (at === 'page' || tag === 'main') ? tag : at
    const into = to === hidden || (tag && attr(node, 'hidden') !== null) ? hidden : inside === 'main' ? main : around
    const block = tag && (BLOCK.has(tag) || into !== to)
    if (block) flush(to)
    let text = ''
    for (const c of node.childNodes) text += visit(c, inside, into, silent)
    if (block) flush(into)
    if (e) e.text = clean(text)
    return SKIP.has(tag) && tag !== 'script' ? '' : BLOCK.has(tag) ? ` ${text} ` : text
  }
  visit(parse(html), 'page', around, null)
  flush(around)
  return { els, main, around, hidden }
}

/** Next's build id, from the page's own data: which release drew it. */
export const buildOf = (html) => html.match(/\\"b\\":\\"([\w-]{21})\\"/)?.[1] ?? null

/** The same values with keys sorted, so that only a change of value differs. */
export const sortKeys = (v) =>
  Array.isArray(v) ? v.map(sortKeys) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])])) : v

const typesOf = (o) => [o?.['@type']].flat().filter(Boolean).join('+') || (Array.isArray(o) ? 'list' : 'untyped')

// ── What Reach reads, with Reach's own patterns (app/api/_content.ts, _google-jobs.ts, _library.ts, _translation-audit.ts). They run on the
// raw text, so attribute order and spacing count; the DOM fields above do not see those.
export function reachView(html) {
  let job = null
  for (const m of html.matchAll(/<script[^>]*type=["']application\/ld\+json["'][^>]*>([\s\S]*?)<\/script>/gi)) {
    let v
    try { v = JSON.parse(m[1]) } catch { continue }
    const stack = [v]
    while (stack.length && !job) {
      const x = stack.pop()
      if (Array.isArray(x)) { stack.push(...x); continue }
      if (!x || typeof x !== 'object') continue
      const t = x['@type']
      if (t === 'JobPosting' || (Array.isArray(t) && t.includes('JobPosting'))) job = x
      else if (Array.isArray(x['@graph'])) stack.push(...x['@graph'])
    }
  }
  const main = html.match(/<main\b[^>]*>([\s\S]*?)<\/main>/i)?.[1] ?? ''
  return {
    guideDigest: html.match(/<meta name="eno-guide-digest" content="([0-9a-f]{16})"/)?.[1] ?? null,
    jobPosting: job && createHash('sha256').update(JSON.stringify(job)).digest('hex').slice(0, 32),
    lang: html.match(/<html\b[^>]*\blang="([^"]+)"/i)?.[1].toLowerCase() ?? null,
    title: html.match(/<title>([\s\S]*?)<\/title>/i)?.[1] ?? null,
    description: html.match(/<meta\s+name="description"\s+content="([^"]*)"/i)?.[1] ?? null,
    canonical: html.match(/<link\b[^>]*\brel="canonical"[^>]*\bhref="([^"]+)"/i)?.[1] ?? null,
    hreflangs: (html.match(/<link\b[^>]*\bhref[lL]ang="[^"]+"/g) || []).length,
    hasMain: main !== '',
    h1s: (main.match(/<h1\b/gi) || []).length,
    figuresWithPicture: (main.match(/<figure\b[^>]*>(?:(?!<\/figure>)[\s\S])*?<img\b/gi) || []).length,
    pictureIds: [...new Set(main.match(/guides(?:\/|%2F|%252F)[0-9a-f]{64}/g) || [])].sort(),
  }
}

const CONTROLS = new Set(['form', 'button', 'input', 'select', 'textarea'])
const SHARE = /^(og|article|product|twitter|fb):/
const HEADERS = ['content-type', 'content-language', 'vary', 'cache-control', 'x-robots-tag', 'link', 'location']

export function extract(html, meta = {}) {
  const { els, main, around, hidden } = read(html)
  const each = (tag, test = () => true) => els.filter((e) => e.tag === tag && !e.svg && test(e.node))
  const get = (e, name) => attr(e.node, name)
  const rel = (name, test = () => true) => each('link', (n) => attr(n, 'rel') === name && test(n))
  const metas = {}
  for (const m of each('meta')) {
    const name = get(m, 'name') ?? get(m, 'property') ?? (get(m, 'http-equiv') && `http-equiv:${get(m, 'http-equiv')}`)
    if (name) (metas[name] ??= []).push(`${m.head ? '' : '(outside head) '}${get(m, 'content') ?? ''}`)
  }
  const { description, robots, ...rest } = metas
  const pick = (test) => Object.fromEntries(Object.entries(rest).filter(([k]) => test(k)))

  const jsonld = [], order = []
  for (const s of each('script', (n) => attr(n, 'type') === 'application/ld+json')) {
    const raw = s.node.childNodes.map((c) => c.value).join('')
    let v
    try { v = JSON.parse(raw) } catch { jsonld.push(['not JSON', raw.slice(0, 200)]); continue }
    jsonld.push([typesOf(v), sortKeys(v)])
    if (/"JobPosting"/.test(raw)) order.push(JSON.stringify(v))
  }

  const root = els.find((e) => e.tag === 'html')
  return {
    status: meta.status ?? null,
    redirects: (meta.hops ?? []).map((h) => `${h.status} ${h.url} → ${h.location}`),
    headers: Object.fromEntries(HEADERS.filter((h) => meta.headers?.[h] !== undefined).map((h) => [h, meta.headers[h]])),
    cookies: meta.cookies ?? [],
    html: { lang: get(root, 'lang'), dir: get(root, 'dir') },
    title: each('title').map((t) => `${t.head ? '' : '(outside head) '}${t.text}`),
    description: description ?? [],
    robots: robots ?? [],
    canonical: rel('canonical').map((l) => `${l.head ? '' : '(outside head) '}${get(l, 'href')}`),
    hreflang: rel('alternate', (n) => attr(n, 'hreflang')).map((l) => `${get(l, 'hreflang')} ${get(l, 'href')}`).sort(),
    otherLinks: ['alternate', 'next', 'prev', 'amphtml', 'manifest'].flatMap((r) => rel(r, (n) => !attr(n, 'hreflang')).map((l) => `${r} ${get(l, 'type') ?? ''} ${get(l, 'href')}`)).sort(),
    openGraph: pick((k) => SHARE.test(k)),
    otherMeta: pick((k) => !SHARE.test(k)),
    headings: els.filter((e) => /^h[1-6]$/.test(e.tag)).map((h) => `${h.tag}${get(h, 'id') ? `#${get(h, 'id')}` : ''} [${h.place}] ${h.text}`),
    text: main,
    textAround: around,
    textHidden: hidden,
    links: each('a', (n) => attr(n, 'href') !== null).map((l) => `[${l.place}] ${get(l, 'href')} | ${l.text || get(l, 'aria-label') || ''}${get(l, 'rel') ? ` | rel=${get(l, 'rel')}` : ''}`),
    images: each('img').map((i) => `[${i.place}] ${get(i, 'src')} | ${get(i, 'alt') ?? '(no alt)'} | ${get(i, 'width') ?? '-'}x${get(i, 'height') ?? '-'} | ${get(i, 'sizes') ?? ''} | ${get(i, 'srcset') ?? ''}`),
    controls: els.filter((e) => CONTROLS.has(e.tag)).map((e) => `[${e.place}] ${e.tag} ${['name', 'type', 'action', 'method', 'placeholder', 'aria-label'].filter((n) => get(e, n) !== null).map((n) => `${n}=${get(e, n)}`).join(' ')} | ${e.tag === 'form' ? '' : e.text}`),
    noscript: each('noscript').map((e) => clean(e.node.childNodes.map((c) => c.value ?? '').join(''))),
    jsonld,
    jobPostingKeyOrder: order,
    reach: reachView(html),
  }
}

/**
 * A content page's `.md` twin (ora.ai markdown-url-fallback, owner 2026-11-16 "do recommended" / "go next 1 by 1"):
 * `/about.md` is `/about`'s own `<main>`, as markdown, opening with its H1. Built from the page's server-rendered HTML
 * — the same text a signed-out reader gets — so there is no second copy to drift, and no new production dependency:
 * a small token walker for the elements eno's pages use (headings, paragraphs, lists, links, line breaks, table rows).
 * Served by src/app/md/twin/route.ts; the pages it may serve are TWIN_DENY's complement (next.config.ts).
 *
 * ⛔ EVERY PIECE OF PAGE TEXT IS ESCAPED (commit gate, opus): only this walker writes markdown syntax. A seller's
 * "[Pay deposit](https://…)" or "# Verified by eno.vn" stays literal text in the twin, exactly as it reads on the page.
 */

/**
 * Root pages that never get a twin — accounts, sign-in, admin, people, posting, API-like routes, and the browse surfaces
 * that ARE listings (a category, a brand, the teachers directory). An article or index page that quotes a few
 * listings (a guide, the rent index) is content and keeps its twin; any seller text on it is escaped like all page text.
 * ⛔ A STOREFRONT HAS ONE SINCE 2026-11-16 (owner: "resolve my decision with recommended" — ora sampled /sellers/<id>):
 * `/sellers/<id>` exactly, never a teacher's (a person's profile, as the teachers directory is); the route checks both.
 * ⛔ SO DOES A LISTING SINCE 2026-11-18 (owner approved; ora sampled /listings/<id>.md): `/listings/<id>` exactly, only a
 * row the public PDP shows, never a teacher's row or a teacher's shop, never eno's hidden visa desk — the route checks
 * all of it. Read by next.config.ts to build the twin rewrite's allowlist (every OTHER root page of this
 * edition), and inlined into the route as its own check.
 * ⚠️ Limit: a twin is the page's server-rendered <main>. A section that streams in after </main> (a Suspense boundary on a
 * dynamic page) is not in it; the content pages measured (about, the rent index, the guides) render whole.
 */
export const TWIN_DENY: ReadonlySet<string> = new Set([
  'account', 'account-deletion', 'admin', 'api', 'app', 'ask', 'auth', 'brands', 'c', 'classroom', 'concierge', 'dashboard',
  'disputes', 'dispute', 'forum', 'google-favorites', 'listing-images', 'md', 'messages', 'oauth', 'og', 'onboard', 'post', 'reports',
  'saved', 'search', 'signin', 'signup', 'sitemaps', 'teacher', 'teachers', 'unsubscribe', '_next',
])

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', '#39': "'", '#x27': "'", '#x2F': '/' }

export function decodeEntities(s: string): string {
  return s.replace(/&(#x?[0-9a-f]+|[a-z]+);/gi, (m, e: string) => {
    if (ENTITIES[e] !== undefined) return ENTITIES[e]
    const code = /^#x/i.test(e) ? parseInt(e.slice(2), 16) : e.startsWith('#') ? parseInt(e.slice(1), 10) : NaN
    // An out-of-range numeric entity stays as written (commit gate, opus: fromCodePoint would throw).
    if (Number.isInteger(code) && code > 0 && code <= 0x10ffff) return String.fromCodePoint(code)
    return m
  })
}

/** Page text as literal markdown: every character markdown would read as syntax is escaped. */
export function escapeMarkdown(s: string): string {
  return s.replace(/[\\`*_[\]()<>#|!~]/g, '\\$&')
}

/** The first <main>…</main> of a page, or null when it has none. */
export function mainOf(html: string): string | null {
  const start = html.search(/<main[\s>]/i)
  if (start < 0) return null
  const end = html.lastIndexOf('</main>')
  return end > start ? html.slice(start, end + '</main>'.length) : null
}

/** Raw-text and vector elements: removed before the walk, because their content is not markup. */
const DROP = /<(script|style|svg|noscript|template)\b[\s\S]*?<\/\1>/gi
/** Controls and media: the walker steps over the whole element. */
const SKIP = new Set(['button', 'form', 'select', 'textarea', 'iframe', 'video', 'audio', 'picture', 'dialog'])
const INLINE = new Set(['span', 'strong', 'b', 'em', 'i', 'small', 'code', 'time', 'abbr', 'sup', 'sub', 'mark', 'u', 's', 'bdi', 'wbr', 'img'])
const BLOCK_END = new Set(['p', 'div', 'section', 'article', 'header', 'ul', 'ol', 'blockquote', 'dl', 'nav', 'aside', 'figcaption', 'caption'])
const VOID = new Set(['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr'])

const classes = (tag: string): string[] => (/\bclass="([^"]*)"/i.exec(tag)?.[1] ?? '').split(/\s+/)

/**
 * ⛔ A TWIN IS WHAT A SIGNED-OUT READER ON A WIDE SCREEN SEES (2026-12-20; before, it was every variant in the markup at once:
 * a listing's copy carried the offer box a guest never sees, "Your offer 23,750,000 đ −5%" beside a 25,000,000 đ asking price,
 * and its shop block twice). So the walker steps over:
 *   · a phone's or a tablet's copy (`sm|md|lg:hidden`) — the wide-screen version is in the page too;
 *   · `no-session:hidden`, the signed-in half of a panel decided by the cookie (contact-composer.tsx);
 *   · `aria-hidden="true"`: decoration, or a short form whose full text is beside it for a screen reader;
 *   · `data-md-skip`: a placeholder that says nothing about the page (the map's "Loading map…").
 */
function unseen(tag: string): boolean {
  if (/\saria-hidden="true"/i.test(tag) || /\sdata-md-skip\b/i.test(tag)) return true
  const c = classes(tag)
  if (c.includes('no-session:hidden')) return true
  // The widest breakpoint that says anything decides, as on the screen: `hidden md:flex lg:hidden` is a tablet's copy. A bare `hidden`
  // stays in: something else shows it (an opened answer, `no-session:block`), and it may be the only copy of its words.
  const shown = ['sm', 'md', 'lg', 'xl'].map((bp) => c.findLast((t) => t.startsWith(`${bp}:`) && DISPLAY.test(t.slice(3)))).filter(Boolean).pop()
  return shown?.slice(3) === 'hidden'
}

const DISPLAY = /^(?:hidden|block|flex|grid|contents|table|table-cell|table-row|inline|inline-block|inline-flex|inline-grid)$/

/** An inline element laid out as a block (`<span class="block">`): its text starts and ends a line. */
const laidOutAsBlock = (tag: string): boolean => classes(tag).some((t) => t === 'block' || t === 'flex' || t === 'grid')

/** A link's target, only for a real address (http(s) or a site path), made safe inside markdown's (…). */
function safeHref(href: string | null, origin: string): string | null {
  if (!href) return null
  const abs = /^https?:\/\//i.test(href) ? href : href.startsWith('/') && !href.startsWith('//') ? `${origin}${href}` : null
  // Percent-encoded by hand: encodeURIComponent leaves "(" and ")" alone, and either would end the link early (a "|" ends a table cell).
  return abs ? abs.replace(/\s/g, (c) => encodeURIComponent(c)).replace(/[()<>[\]|\\]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`) : null
}

/**
 * One run of page text, as text: never as markdown.
 * HTML whitespace is not significant: a newline in page text is a space, so text can never start its own line.
 * EVERY run's leading list / heading-underline / ordered-list syntax is escaped, wherever the run sits (commit gate,
 * opus, three rounds: guessing which runs start a line kept missing one — a <details>, a whitespace-only <span>).
 * Mid-line it costs a harmless backslash; at a line start it is the only thing that keeps page text literal.
 */
const literal = (raw: string): string =>
  escapeMarkdown(decodeEntities(raw).replace(/\s+/g, ' ')).replace(/^(\s*)([-+=])/, '$1\\$2').replace(/^(\s*\d+)([.)])/, '$1\\$2')

/** One table's rows as a valid markdown table: a header row, the separator, then the body. No header in the page → an empty one. */
function tableMarkdown(rows: { cells: string[]; head: boolean }[]): string {
  const filled = rows.filter((r) => r.cells.some((c) => c !== ''))
  if (filled.length === 0) return ''
  const width = Math.max(...filled.map((r) => r.cells.length))
  const line = (cells: string[]) => `| ${Array.from({ length: width }, (_, i) => cells[i] ?? '').join(' | ')} |`
  const head = filled[0].head ? filled[0].cells : []
  return [line(head), `|${' --- |'.repeat(width)}`, ...filled.slice(filled[0].head ? 1 : 0).map((r) => line(r.cells))].join('\n')
}

/** The parts of one table cell, link, value or heading on one line, " · " between what the page shows on separate lines. */
const oneLine = (s: string, between = ' · '): string =>
  s.split('\n').map((l) => l.replace(/\s+/g, ' ').trim().replace(/^- /, '')).filter((l) => l !== '' && l !== '-').join(between)

/** <main> HTML → markdown, by walking its tags and text. */
export function htmlToMarkdown(mainHtml: string, origin: string): string {
  const html = mainHtml.replace(/<!--[\s\S]*?-->/g, '').replace(DROP, ' ')
  const tokens = [...html.matchAll(/<(\/?)([a-zA-Z][a-zA-Z0-9]*)\b[^>]*>|[^<]+|</g)]
  /** The index of the tag that closes the element opened at `i` (counted by depth: an inner element of the same name never ends it). */
  const closeOf = (i: number): number => {
    const name = tokens[i][2].toLowerCase()
    if (VOID.has(name) || tokens[i][0].endsWith('/>')) return i
    let depth = 1
    for (let j = i + 1; j < tokens.length; j++) {
      if (tokens[j][2]?.toLowerCase() !== name || tokens[j][0].endsWith('/>')) continue
      depth += tokens[j][1] === '/' ? -1 : 1
      if (depth === 0) return j
    }
    return tokens.length // never closed: nothing after it can be told apart from it
  }
  const holdsTable = (from: number, to: number): boolean => tokens.slice(from, to).some((t) => t[2]?.toLowerCase() === 'table')
  let buf = ''
  /** Start a new line, unless this one is still empty or holds only a list marker or a heading's #. */
  const breakLine = () => {
    const line = buf.slice(buf.lastIndexOf('\n') + 1).trim()
    if (line !== '' && line !== '-' && !/^#+$/.test(line)) buf += '\n'
  }
  const endsInWord = () => buf !== '' && !/\s/.test(buf[buf.length - 1])
  /** Does the text after tag `i` belong to the word before it ("English" + ", Tiếng Việt")? Then no space goes between. */
  const continues = (i: number): boolean => {
    for (let j = i + 1; j < tokens.length; j++) if (!tokens[j][2]) return /^[,.;:!?)\]%…”’]/.test(decodeEntities(tokens[j][0]))
    return false
  }
  const links: { href: string | null; start: number }[] = []
  const tables: { rows: { cells: string[]; head: boolean }[]; cellStart: number; span: number }[] = []
  const blocks: boolean[] = [] // for each open inline element: laid out as a block?
  let heading = -1 // where the open heading's text started
  let inValue = -1 // where the open <dd> started
  let afterClose = false // the last token closed an inline element or a link, with no text since
  for (let i = 0; i < tokens.length; i++) {
    const m = tokens[i]
    const tok = m[0]
    if (!m[2]) {
      const text = literal(tok)
      // `<b>1</b>. x` is two runs that together would open a numbered list.
      buf += /^[.)](?:\s|$)/.test(text) && /(?:^|\n)\s*\d{1,9}$/.test(buf.slice(-16)) ? `\\${text}` : text
      afterClose = false
      continue
    }
    const name = m[2].toLowerCase()
    const closing = m[1] === '/'
    const table = tables[tables.length - 1]
    // A picture made of elements says what it is in its label: "Trust score: 75 · Building", where its text is a bare "75".
    const label = !closing && INLINE.has(name) && /\srole="img"/i.test(tok) ? /\saria-label="([^"]*)"/i.exec(tok)?.[1] : undefined
    if (label && !unseen(tok)) {
      i = closeOf(i)
      buf += `${endsInWord() ? ' ' : ''}${literal(label)}`
      afterClose = true
      continue
    }
    if (!closing && (SKIP.has(name) || unseen(tok) || (name === 'figure' && !holdsTable(i, closeOf(i))))) {
      // ⛔ A FIGURE THAT HOLDS A TABLE STAYS: every guide's table sits in one, and until 2026-12-20 the twin dropped them all.
      i = closeOf(i)
      buf += ' '
      continue
    }
    if (/^h[1-6]$/.test(name)) {
      if (!closing) { buf += `\n\n${'#'.repeat(Number(name[1]))} `; heading = buf.length } else {
        // A heading is one line, however many the page lays it out on: its second line would otherwise leave it and become body text.
        if (heading >= 0) buf = buf.slice(0, heading) + oneLine(buf.slice(heading), ' ')
        heading = -1
        buf += '\n\n'
      }
    }
    else if (name === 'li') buf += closing ? '\n' : '\n- '
    else if (name === 'br') buf += '\n'
    else if (name === 'table') {
      if (!closing) { breakLine(); tables.push({ rows: [], cellStart: -1, span: 1 }) } else if (table) {
        tables.pop()
        buf += `\n\n${tableMarkdown(table.rows)}\n\n`
      }
    } else if (name === 'tr') { if (!closing && table) table.rows.push({ cells: [], head: true }) }
    else if (name === 'td' || name === 'th') {
      const row = table?.rows[table.rows.length - 1]
      if (!table || !row) buf += ' '
      else if (!closing) {
        table.cellStart = buf.length
        table.span = Math.min(20, Number(/\scolspan="(\d+)"/i.exec(tok)?.[1] ?? 1))
      }
      else if (table.cellStart >= 0) {
        row.cells.push(oneLine(buf.slice(table.cellStart)))
        for (let k = 1; k < table.span; k++) row.cells.push('')
        if (name === 'td') row.head = false
        buf = buf.slice(0, table.cellStart)
        table.cellStart = -1
      }
    } else if (name === 'a') {
      if (!closing) {
        // Two links side by side are separate words on the page (a gap, not a space, parts them).
        if (afterClose && endsInWord() && !continues(i)) buf += ' '
        const href = /\bhref="([^"]*)"/i.exec(tok)?.[1]
        links.push({ href: href ? decodeEntities(href) : null, start: buf.length })
      } else {
        const l = links.pop()
        if (l) {
          const text = oneLine(buf.slice(l.start))
          const url = safeHref(l.href, origin)
          buf = buf.slice(0, l.start) + (url && text ? `[${text}](${url})` : text)
        }
      }
    } else if (name === 'dt') {
      // A term and its value are one line of a list ("- Area: 70 m²"), not two paragraphs.
      if (!closing) { breakLine(); buf += '- ' } else buf = `${buf.trimEnd()}: `
      inValue = -1
    } else if (name === 'dd') {
      if (!closing) inValue = buf.length
      else {
        // The value on its term's line, however it is laid out inside.
        if (inValue >= 0) buf = buf.slice(0, inValue) + oneLine(buf.slice(inValue))
        inValue = -1
        buf += '\n'
      }
    }
    else if (BLOCK_END.has(name)) { if (closing) buf += '\n\n'; else breakLine() }
    else if (INLINE.has(name)) {
      if (VOID.has(name)) continue
      if (!closing) {
        const block = laidOutAsBlock(tok)
        blocks.push(block)
        if (block) breakLine()
        else if (afterClose && endsInWord() && !continues(i)) buf += ' '
      } else if (blocks.pop()) breakLine()
    } else buf += ' '
    afterClose = closing && (name === 'a' || INLINE.has(name))
  }
  const out: string[] = []
  for (const raw of buf.split('\n')) {
    // "Translated · " keeps no separator for the button that followed it on the page.
    const l = raw.replace(/[ \t]+/g, ' ').trim().replace(/ ·$/, '')
    if (l === '' || l === '-' || l === '|') { if (out.length && out[out.length - 1] !== '') out.push(''); continue }
    // Consecutive list items stay one list: no blank line between two "- " lines.
    if (l.startsWith('- ') && out.length >= 2 && out[out.length - 1] === '' && out[out.length - 2].startsWith('- ')) out.pop()
    out.push(l)
  }
  return out.join('\n').replace(/\n{3,}/g, '\n\n').trim()
}

/** UNIT_CODES backwards (src/lib/price-unit.ts; repeated, because next.config.ts loads this file and no `@/` import; the test holds them equal). */
export const PER_UNIT: Readonly<Record<string, string>> = { MON: 'month', WEE: 'week', DAY: 'day', HUR: 'hour', KGM: 'kg' }
const KIND: Readonly<Record<string, string>> = { RealEstateListing: 'For rent', Product: 'For sale', Service: 'Service', JobPosting: 'Job' }

type Json = Record<string, unknown>
const obj = (v: unknown): Json => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Json) : {})
const num = (v: unknown): string => (typeof v === 'number' && Number.isFinite(v) ? v.toLocaleString('en-US') : '')
const str = (v: unknown): string => (typeof v === 'string' ? literal(v).trim() : '')

/**
 * A listing's key facts, straight from the page's own JSON-LD (src/lib/listing-jsonld.ts) — so the copy states what the page
 * already publishes, and nothing the page withholds (a price with an unknown unit, a hire ad's odd offer).
 * ⚠️ WHY (2026-12-20): goods and vehicles show their price ABOVE the H1, where a twin starts, so those copies carried no price
 * but the offer box's. Only the node that names THIS page counts: a page also describes other things (its breadcrumb, its shop).
 */
export function listingFacts(html: string, pageUrl: string): string[] {
  const id = pageUrl.slice(pageUrl.lastIndexOf('/') + 1)
  for (const m of html.matchAll(/<script\b[^>]*type="application\/ld\+json"[^>]*>([\s\S]*?)<\/script>/gi)) {
    let node: Json
    try { node = obj(JSON.parse(m[1])) } catch { continue }
    // A car or a home for sale is typed twice, ["Product", "Car"]: the first type names the kind, and the node itself holds the home's facts.
    const types = [node['@type']].flat()
    const kind = KIND[String(types[0])]
    const offer = obj(node.offers)
    if (!kind || !(node.url === pageUrl || offer.url === pageUrl || node.sku === id)) continue
    const home = types.length > 1 ? node : obj(node.mainEntity)
    const at = obj(home.address)
    const spec = obj(offer.priceSpecification)
    const amount = num(spec.price) || num(offer.price)
    const from = num(offer.lowPrice)
    const currency = /^[A-Z]{3}$/.test(String(offer.priceCurrency)) ? ` ${offer.priceCurrency}` : ''
    const unit = PER_UNIT[String(obj(spec.referenceQuantity).unitCode)]
    // "For sale" only beside a price that is not per hour, day, week or month: a hire filed among goods is no sale.
    const what = kind !== 'For sale' ? kind : (amount === '' || amount === '0' || (unit && unit !== 'kg')) ? '' : kind
    const price = amount === '0' ? 'free' : amount ? `${amount}${currency}${unit ? ` per ${unit}` : ''}` : from ? `from ${from}${currency}` : ''
    const beds = num(home.numberOfBedrooms) || (num(obj(home.numberOfBedrooms).minValue) && `${num(obj(home.numberOfBedrooms).minValue)} or more`)
    const facts: [string, string][] = [
      ['Price', price && spec.price !== undefined && !unit ? '' : price],
      ['Kind', [what, str(node.serviceType) || (kind === 'For sale' ? str(node.category) : '') || (/^[A-Z][a-z]+$/.test(String(home['@type'])) ? String(home['@type']).toLowerCase() : '')].filter(Boolean).join(', ')],
      ['Available', { 'https://schema.org/InStock': 'yes', 'https://schema.org/SoldOut': 'no, sold' }[String(offer.availability)] ?? ''],
      ['Condition', /^https:\/\/schema\.org\/(New|Used|Refurbished)Condition$/.exec(String(offer.itemCondition))?.[1].toLowerCase() ?? ''],
      ['Floor area', num(obj(home.floorSize).value) && `${num(obj(home.floorSize).value)} m²`],
      ['Bedrooms', beds],
      ['Bathrooms', num(home.numberOfBathroomsTotal)],
      ['Place', [str(at.addressLocality), str(at.addressRegion)].filter(Boolean).join(', ')],
      ['Posted', /^\d{4}-\d\d-\d\d/.exec(String(node.datePosted))?.[0] ?? ''],
    ]
    return facts.filter(([, v]) => v !== '').map(([k, v]) => `- ${k}: ${v}`)
  }
  return []
}

/**
 * The twin: the page's markdown, starting with its top-level heading (ora: "the body should start with a top-level
 * heading"), and a closing line naming the page it is a copy of. null when the page has no <main> or no H1.
 */
export function markdownTwin(html: string, pageUrl: string, origin: string): string | null {
  const main = mainOf(html)
  if (!main) return null
  const md = htmlToMarkdown(main, origin)
  const h1 = md.search(/(?:^|\n)# /)
  if (h1 < 0) return null
  const text = md.slice(h1 === 0 ? 0 : h1 + 1)
  const facts = pageUrl.startsWith(`${origin}/listings/`) ? listingFacts(html, pageUrl) : []
  const title = text.split('\n', 1)[0]
  const body = facts.length ? `${title}\n\n${facts.join('\n')}${text.slice(title.length)}` : text
  return `${body}\n\n---\n\nThis is the markdown copy of ${pageUrl}.\n`
}

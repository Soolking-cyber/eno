/**
 * Reading what Premier Realty sends: its spreadsheet's XML and its own listing pages (scripts/import-premier-realty.ts does the
 * unzipping and the fetching). Pure string work, so the parsing is tested without a file or a network.
 */
import { PRICE_COLUMNS, type PremierPage, type SheetRow } from './premier-realty'

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' }
export const decodeXml = (s: string) => s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (m, e: string) => {
  if (e[0] !== '#') return ENTITIES[e.toLowerCase()] ?? m
  const n = e[1].toLowerCase() === 'x' ? parseInt(e.slice(2), 16) : Number(e.slice(1))
  return n > 0 && n <= 0x10ffff ? String.fromCodePoint(n) : m
})
const attr = (tag: string, name: string) => { const m = new RegExp(`(?:^|\\s)${name}="([^"]*)"`).exec(tag); return m ? decodeXml(m[1]) : null }
const textOf = (xml: string) => [...xml.matchAll(/<t(?:\s[^>]*)?>([^<]*)<\/t>/g)].map((m) => decodeXml(m[1])).join('')

/** The columns that mark the header row (one per deal), and the one with the agency page. */
const HEADERS: string[] = [PRICE_COLUMNS.sale.column, PRICE_COLUMNS.rent.column]
const LINK = 'Link website Premier Realty'
const clean = (s: string) => s.normalize('NFC').replace(/\s+/g, ' ').trim()

/** The first sheet: one record per row under the header row, by column name, with the page its link cell points at. */
export function parseSheet(file: (name: string) => string | null): { row: SheetRow; link: string | null }[] {
  const sheet = file('xl/worksheets/sheet1.xml')
  if (!sheet) throw new Error('no first sheet in this file')
  const strings = [...(file('xl/sharedStrings.xml') ?? '').matchAll(/<si>([\s\S]*?)<\/si>/g)].map((m) => textOf(m[1]))
  const targets = new Map([...(file('xl/worksheets/_rels/sheet1.xml.rels') ?? '').matchAll(/<Relationship\s[^>]*>/g)].map((m) => [attr(m[0], 'Id'), attr(m[0], 'Target')]))
  // A shown text such as "Xem bài đăng" hides its address in the hyperlink, so the link wins over the text.
  const links = new Map([...sheet.matchAll(/<hyperlink\s[^>]*>/g)].map((m) => [attr(m[0], 'ref'), targets.get(attr(m[0], 'r:id')) ?? null]))
  let head: Map<string, string> | null = null
  let header = ''
  const out: { row: SheetRow; link: string | null }[] = []
  for (const r of sheet.matchAll(/<row\s[^>]*>([\s\S]*?)<\/row>/g)) {
    const cells = new Map<string, { ref: string; value: string }>()
    for (const c of r[1].matchAll(/<c\s([^>]*?)(?:\/>|>([\s\S]*?)<\/c>)/g)) {
      const ref = attr(c[1], 'r') ?? ''
      const raw = /<v>([^<]*)<\/v>/.exec(c[2] ?? '')?.[1]
      const kind = attr(c[1], 't')
      const value = kind === 'inlineStr' ? textOf(c[2] ?? '') : raw === undefined ? '' : kind === 's' ? strings[Number(raw)] ?? '' : decodeXml(raw)
      cells.set(ref.replace(/\d+$/, ''), { ref, value })
    }
    if (!head) {
      const found = [...cells.values()].map((c) => clean(c.value)).filter((v) => HEADERS.includes(v))
      if (found.length > 1) throw new Error(`one sheet with ${found.join(' and ')}: split it, a row must be a sale or a rental`)
      if (found.length) { header = found[0]; head = new Map([...cells].map(([col, c]) => [col, clean(c.value)])) }
      continue
    }
    const row: SheetRow = { [header]: '' } // always there: it says sale or rent
    let link: string | null = null
    for (const [col, c] of cells) {
      const name = head.get(col)
      if (!name || !c.value.trim()) continue
      row[name] = c.value.trim()
      if (name === LINK) link = links.get(c.ref) ?? (/^https:\/\/\S+$/.test(c.value.trim()) ? c.value.trim() : null)
    }
    // A home whose price cell is empty is still a home: readUnit holds it and says so. Only a row with nothing but notes is skipped.
    if (row[header] || link || row['Tòa']) out.push({ row, link: link?.trim() ?? null })
  }
  if (!head) throw new Error(`no header row with "${HEADERS.join('" or "')}" — has the sheet's layout changed?`)
  return out
}

const flat = (html: string) => decodeXml(html.replace(/<(script|style)\b[\s\S]*?<\/\1>/gi, ' ').replace(/<[^>]+>/g, '\n')).split('\n').map((l) => l.replace(/\s+/g, ' ').trim()).filter(Boolean)

/** The agency's listing page: its facts, and the gallery's photos with their full-size addresses. */
export function parseAgencyPage(html: string, url: string): { page: PremierPage; photos: { full: string; shown: string }[] } {
  // Below this heading the page shows OTHER homes, with their photos and prices.
  const cut = html.indexOf('THUỘC DỰ ÁN')
  // No such heading = the page's layout changed: nothing is read from it, so the row is held for want of a code.
  const own = cut > 0 ? html.slice(0, cut) : ''
  const lines = flat(own)
  const from = lines.indexOf('Mã căn:')
  const at = (label: string) => { const i = from < 0 ? -1 : lines.indexOf(label, Math.max(0, from - 4)); return i < 0 ? null : lines[i + 1] ?? null }
  const code = at('Mã căn:')
  const sale = at('Giá bán'), rent = at('Giá thuê')
  const price = /^([\d.,]+)\s*(tỷ|triệu)$/.exec(sale ?? rent ?? '')
  const facts = from < 0 ? [] : lines.slice(from)
  // ⛔ A title deed is NEVER read off the page: "chưa có sổ hồng", "sổ hồng đang chờ cấp" and "sổ hồng" differ by words no pattern
  // covers. The contract is read only where it is the whole value of the page's own "Pháp lý" line; any other value, or a deed named
  // anywhere, holds the row (readUnit) until a person states the papers in copy.json.
  const legal = facts.findIndex((l) => /^pháp lý/iu.test(l))
  const legalValue = legal < 0 ? null : facts[legal].replace(/^[^:]*:?\s*/u, '') || (facts[legal + 1] ?? '')
  const papers = /(?:sổ\s+(?:hồng|đỏ|riêng)|(?:có|chờ|ra)\s+sổ)(?!\p{L})|giấy chứng nhận/iu.test(facts.join(' ')) ? 'unclear' as const
    : legalValue === null ? null : /^hợp đồng mua bán(?: \(HĐMB\))?\.?$/iu.test(legalValue) ? 'sale-contract' as const : 'unclear' as const
  const seen = new Set<string>()
  const photos: { full: string; shown: string }[] = []
  for (const m of own.matchAll(/https:\/\/premierrealty\.vn\/wp-content\/uploads\/[^"'\s,)\\]+-855x\d+\.(?:jpe?g|png|webp)/gi)) {
    if (seen.has(m[0])) continue
    seen.add(m[0])
    photos.push({ full: m[0].replace(/-855x\d+(?=\.\w+$)/, ''), shown: m[0] })
  }
  return {
    page: {
      url, code: code && /^[\d-]{6,}$/.test(code) ? code : null,
      bathrooms: /^\d$/.test(at('Phòng tắm:') ?? '') ? Number(at('Phòng tắm:')) : null,
      bedroomsLabel: at('Phòng ngủ:'),
      priceVnd: price ? Math.round(Number(price[1].replace(',', '.')) * (price[2] === 'tỷ' ? 1e9 : 1e6)) : null,
      deal: sale && !rent ? 'sale' : rent && !sale ? 'rent' : null,
      leaseMonths: Number(/hợp đồng thuê (\d{1,2}) tháng/iu.exec(facts.join(' '))?.[1]) || null,
      papers,
      title: decodeXml(/<title>([^<]*)<\/title>/i.exec(html)?.[1] ?? '').trim(),
    },
    photos,
  }
}

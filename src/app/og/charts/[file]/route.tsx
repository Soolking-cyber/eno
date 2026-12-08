import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { ImageResponse } from 'next/og'
import { IS_SERVICES } from '@/lib/edition'
import { fontMetrics, woff2ToSfnt } from '@/lib/sfnt'
import {
  CHART_COLORS as C,
  CHART_SIZE,
  coffeeChart,
  endLabels,
  parseChartFile,
  rentChart,
  type BarChart,
  type ChartLang,
  type ChartName,
  type LineChart,
} from '@/lib/infographics'
import { loadRentIndex } from '@/app/[lang]/hcmc-rent-index/load-rent-index'
import { loadCoffeePrices } from '@/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices'
import type { CoffeePriceList } from '@/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices'

/**
 * /og/charts/<page>.png and /og/charts/<page>.vi.png — a data page's chart as a picture (src/lib/infographics.ts says what each
 * shows and why). Drawn by next/og from the page's OWN snapshot: the rent index's daily cached one (loadRentIndex), and the
 * coffee lots read at most every ten minutes here.
 * ⚠️ UNDER /og/ ON PURPOSE (plan review): /og is already outside `[lang]`, excluded from src/proxy.ts's matcher, on the
 * root-directory allow-list (lang-segment.guard.test.ts) and no shop handle can claim it; `/charts` would have been none of these.
 * ⚠️ DYNAMIC, NOT force-static: the figures are live, and the cache handler keeps no build-time prerender anyway.
 * ⚠️ CACHE: an hour in a browser, six at the edge and one more served stale while it refreshes (nginx tags `location /`
 * eno-public, so a deploy's purge refreshes it sooner). The picture may lag the page by those hours; it prints its own
 * snapshot date, so it never claims to be newer than it is. Its words are eno's own (district names, eno Trading's lots),
 * never another seller's, so there is nothing a takedown would need to chase out of it.
 * ⚠️ LOAD: a query string would key a fresh edge entry and cost a database read and a render each, so it is redirected to the
 * bare path; the drawn bytes are kept per chart and language with EVERYTHING they show (the spec), so any change of a figure,
 * a lot or a name draws again, and an unchanged chart is never drawn twice (gate review: a key of the date alone kept a
 * renamed or withdrawn lot in the picture).
 * ⚠️ A FAILED READ IS A 503 THE EDGE DOES NOT KEEP (no-store), like /hcmc-rent-index.csv: never a "no data" picture held for
 * six hours. A page with no chart (too few districts, no coffee lot that moved) is a 404, and names no picture.
 * ⛔ MARKETPLACE ONLY: eno.forum answers 404.
 */
export const dynamic = 'force-dynamic'

const CACHE_CONTROL = 'public, max-age=3600, s-maxage=21600, stale-while-revalidate=3600'
const UNAVAILABLE = () => new Response('The figures could not be read just now.', { status: 503, headers: { 'Cache-Control': 'no-store', 'Retry-After': '120' } })

/** Open Runde, bold and regular — the app's face; decoded once per process (src/lib/sfnt.ts: the renderer reads no WOFF2). */
type Face = { bold: Buffer; regular: Buffer; has: (char: string) => boolean }
let faces: Promise<Face> | undefined
function chartFaces() {
  faces ??= Promise.all([
    readFile(join(process.cwd(), 'src', 'fonts', 'open-runde-bold.woff2')),
    readFile(join(process.cwd(), 'src', 'fonts', 'open-runde-regular.woff2')),
  ])
    .then(([b, r]) => {
      const bold = woff2ToSfnt(b), regular = woff2ToSfnt(r)
      const mb = fontMetrics(bold), mr = fontMetrics(regular)
      // Seller text is drawn in both weights: a character either face lacks is dropped rather than fetched.
      return { bold, regular, has: (c: string) => /\s/.test(c) || (mb.advance(c) !== undefined && mr.advance(c) !== undefined) }
    })
    // A failure is not kept: the next request reads the files again (as the teach cards do).
    .catch((e: unknown) => {
      faces = undefined
      throw e
    })
  return faces
}

/**
 * The coffee lots, read at most every ten minutes, one read at a time, and a failure held for a minute (load-rent-index's
 * pattern). Ten minutes, not an hour (gate review): the page reads them on every request, and the longer this copy is
 * kept, the longer the page could name a picture this route no longer draws, or the reverse.
 */
const COFFEE_TTL_MS = 600_000
const FAILURE_HOLD_MS = 60_000
let coffee: { at: number; list: CoffeePriceList } | null = null
let coffeeInflight: Promise<CoffeePriceList | null> | null = null
let coffeeFailedAt = 0
async function coffeeList(now = Date.now()): Promise<CoffeePriceList | null> {
  if (coffee && now - coffee.at < COFFEE_TTL_MS) return coffee.list
  if (now - coffeeFailedAt < FAILURE_HOLD_MS) return null
  coffeeInflight ??= loadCoffeePrices()
    .then((list) => {
      if (list) coffee = { at: Date.now(), list }
      else coffeeFailedAt = Date.now()
      return list
    })
    .finally(() => { coffeeInflight = null })
  return coffeeInflight
}

/** The drawn bytes by chart and language, with the spec they show: any change to it replaces the entry. */
const drawn = new Map<string, { spec: string; png: ArrayBuffer }>()

/** The chart for a page, or 'failed' when its figures could not be read, or null when the page has none. */
async function chartFor(name: ChartName, lang: ChartLang, keep: (c: string) => boolean): Promise<BarChart | LineChart | null | 'failed'> {
  if (name === 'hcmc-rent-index') {
    const lookup = await loadRentIndex()
    return lookup.known ? rentChart(lookup.index, lang) : 'failed'
  }
  const list = await coffeeList()
  return list ? coffeeChart(list, lang, keep) : 'failed'
}

export async function GET(req: Request, { params }: { params: Promise<{ file: string }> }) {
  if (IS_SERVICES) return new Response('Not found', { status: 404 })
  const parsed = parseChartFile((await params).file)
  if (!parsed) return new Response('Not found', { status: 404 })
  const url = new URL(req.url)
  if (url.search) return new Response(null, { status: 308, headers: { Location: url.pathname, 'Cache-Control': CACHE_CONTROL } })
  // A face that could not be read is a 503 nobody keeps, like a failed read of the figures (never a bare 500).
  const face = await chartFaces().catch((e: unknown) => {
    console.error('[og/charts] font read failed', e)
    return null
  })
  if (!face) return UNAVAILABLE()
  const chart = await chartFor(parsed.name, parsed.lang, face.has)
  if (chart === 'failed') return UNAVAILABLE()
  if (!chart) return new Response('Not found', { status: 404 })
  const key = `${parsed.name}:${parsed.lang}`
  const spec = JSON.stringify(chart)
  let png = drawn.get(key)?.spec === spec ? drawn.get(key)!.png : null
  if (!png) {
    // A renderer that throws on some shape of the data is a 503 nobody keeps, never a bare 500 (gate review).
    png = await new ImageResponse(chart.kind === 'bars' ? <Bars c={chart} /> : <Lines c={chart} />, {
      ...CHART_SIZE,
      fonts: [
        { name: 'Open Runde', data: face.bold, weight: 700, style: 'normal' },
        { name: 'Open Runde', data: face.regular, weight: 400, style: 'normal' },
      ],
    })
      .arrayBuffer()
      .catch((e: unknown) => {
        console.error(`[og/charts] ${key} render failed`, e)
        return null
      })
    if (!png) return UNAVAILABLE()
    drawn.set(key, { spec, png })
  }
  return new Response(png, { headers: { 'Content-Type': 'image/png', 'Cache-Control': CACHE_CONTROL } })
}

// ── Drawing ────────────────────────────────────────────────────────────────────
const PAD_X = 56
const INNER = CHART_SIZE.width - 2 * PAD_X

function Frame({ c, children }: { c: { eyebrow: string; title: string; subtitle: string; source: string }; children: React.ReactNode }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: '100%', height: '100%', padding: `40px ${PAD_X}px 30px`, backgroundColor: C.ground, color: C.ink, fontFamily: 'Open Runde' }}>
      <div style={{ display: 'flex', fontSize: 18, fontWeight: 700, letterSpacing: '0.06em', textTransform: 'uppercase', color: C.brand }}>{c.eyebrow}</div>
      <div style={{ display: 'flex', marginTop: 8, fontSize: 36, fontWeight: 700, lineHeight: 1.15 }}>{c.title}</div>
      <div style={{ display: 'flex', marginTop: 8, fontSize: 18, fontWeight: 400, lineHeight: 1.3, color: C.body }}>{c.subtitle}</div>
      <div style={{ display: 'flex', flexDirection: 'column', flexGrow: 1, marginTop: 18 }}>{children}</div>
      <div style={{ display: 'flex', alignItems: 'flex-end', justifyContent: 'space-between', marginTop: 14 }}>
        <div style={{ display: 'flex', fontSize: 30, fontWeight: 700, lineHeight: 1, color: C.brand }}>eno.vn</div>
        <div style={{ display: 'flex', fontSize: 17, fontWeight: 400, color: C.muted }}>{c.source}</div>
      </div>
    </div>
  )
}

const LABEL_W = 250
const VALUE_W = 170
const BAR_W = INNER - LABEL_W - VALUE_W - 24

function Bars({ c }: { c: BarChart }) {
  const rowH = Math.min(40, Math.floor(352 / c.rows.length))
  const at = (v: number) => Math.round((v / c.max) * BAR_W)
  return (
    <Frame c={c}>
      <div style={{ display: 'flex', flexDirection: 'column', position: 'relative' }}>
        {c.rows.map((r) => (
          <div key={r.label} style={{ display: 'flex', alignItems: 'center', height: rowH }}>
            <div style={{ display: 'flex', width: LABEL_W, fontSize: 17, fontWeight: 400, color: C.ink }}>{r.label}</div>
            <div style={{ display: 'flex', position: 'relative', width: BAR_W, height: rowH, marginRight: 24 }}>
              <div style={{ position: 'absolute', left: at(r.p25), width: Math.max(2, at(r.p75) - at(r.p25)), top: Math.round(rowH * 0.18), height: Math.round(rowH * 0.64), backgroundColor: C.brand100, borderRadius: 4 }} />
              <div style={{ position: 'absolute', left: 0, width: Math.max(2, at(r.median)), top: Math.round(rowH * 0.32), height: Math.round(rowH * 0.36), backgroundColor: C.brand, borderRadius: 3 }} />
            </div>
            <div style={{ display: 'flex', justifyContent: 'flex-end', width: VALUE_W, fontSize: 17, fontWeight: 700, color: C.ink }}>{r.text}</div>
          </div>
        ))}
        {c.reference && (
          <div style={{ position: 'absolute', left: LABEL_W + at(c.reference.value), top: 0, width: 2, height: rowH * c.rows.length, backgroundColor: C.muted }} />
        )}
      </div>
      {c.reference && (
        <div style={{ display: 'flex', alignItems: 'center', marginTop: 6, marginLeft: LABEL_W, fontSize: 15, fontWeight: 400, color: C.muted }}>
          <div style={{ display: 'flex', width: 2, height: 16, marginRight: 8, backgroundColor: C.muted }} />
          {c.reference.text}
        </div>
      )}
    </Frame>
  )
}

const AXIS_W = 150
/** Room right of the lines for their numbers: two digits at 15 px and a gap. */
const LABEL_GUTTER = 34
/** The room under the subtitle: the plot takes what the legend (two lots a line) leaves. */
const LINES_BODY_H = 372

function Lines({ c }: { c: LineChart }) {
  const plotW = INNER - AXIS_W
  const at = new Map(c.days.map((d, i) => [d, i]))
  const span = c.hi - c.lo || 1
  // The lines stop LABEL_GUTTER short of the plot's right edge, so a lot's number sits past its line, never on it.
  const x = (day: string) => ((at.get(day) ?? 0) / Math.max(1, c.days.length - 1)) * (plotW - LABEL_GUTTER - 4) + 4
  const y = (v: number) => 10 + (1 - (v - c.lo) / span) * (PLOT_H - 20)
  const legendSize = c.series.length > 10 ? 14 : 16
  const legendLines = Math.ceil((c.series.length + (c.more ? 1 : 0)) / 2)
  // Never under 140 px: the lots drawn are capped (COFFEE_CHART_LOTS), and this floor holds even if that cap is raised.
  const PLOT_H = Math.max(140, LINES_BODY_H - 30 - legendLines * Math.round(legendSize * 1.35) - 8)
  return (
    <Frame c={c}>
      <div style={{ display: 'flex' }}>
        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: AXIS_W, height: PLOT_H, fontSize: 15, color: C.muted }}>
          <div style={{ display: 'flex' }}>{c.hiText}</div>
          <div style={{ display: 'flex' }}>{c.loText}</div>
        </div>
        <div style={{ display: 'flex', position: 'relative', width: plotW, height: PLOT_H, borderLeft: `2px solid ${C.line}`, borderBottom: `2px solid ${C.line}` }}>
          {/* Lines only inside the svg: next/og draws no <text> there, so every number is a div on top. */}
          <svg width={plotW} height={PLOT_H} viewBox={`0 0 ${plotW} ${PLOT_H}`}>
            {c.series.map((s) => (
              <polyline key={s.n} points={s.points.map((p) => `${x(p.day)},${y(p.price)}`).join(' ')} fill="none" stroke={C.brand} strokeWidth={3} strokeLinejoin="round" />
            ))}
          </svg>
          {endLabels(c.series, x, y, PLOT_H).map((l) => (
            <div key={l.n} style={{ position: 'absolute', left: l.x + 8, top: l.top, fontSize: 15, lineHeight: 1, fontWeight: 700, color: C.brand }}>{String(l.n)}</div>
          ))}
        </div>
      </div>
      <div style={{ display: 'flex', justifyContent: 'space-between', marginLeft: AXIS_W, marginTop: 4, fontSize: 15, color: C.muted }}>
        <div style={{ display: 'flex' }}>{c.firstDay}</div>
        <div style={{ display: 'flex' }}>{c.lastDay}</div>
      </div>
      <div style={{ display: 'flex', flexWrap: 'wrap', marginTop: 8 }}>
        {c.series.map((s) => (
          <div key={s.n} style={{ display: 'flex', width: '50%', fontSize: legendSize, lineHeight: 1.35, color: C.body }}>{s.legend}</div>
        ))}
        {c.more && <div style={{ display: 'flex', width: '50%', fontSize: legendSize, lineHeight: 1.35, color: C.muted }}>{c.more}</div>}
      </div>
    </Frame>
  )
}

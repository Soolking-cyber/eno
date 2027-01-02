import { formatInputValue } from '@/lib/tools/input-format'
import { formatOutput, runTool } from '@/lib/tools/run'
import type { CalculatorSpec, Copy } from '@/lib/tools/spec'
import { P, T } from '@/components/marketplace/rent-tool-page'

/**
 * Answers for common figures, printed by the server (owner 2026-12-25): people search "350 số điện bao nhiêu tiền", and the calculator alone
 * answers only once it is used. Three tools have them: the electricity bill, the rented room's bill by people, the air conditioner by hours.
 * ⛔ EVERY FIGURE IS THE TOOL'S OWN FORMULA AND OFFICIAL PRICES (runTool), never typed here: new prices carried from Reach change it.
 * ⚠️ The electricity bill prints BOTH VAT RATES ON PURPOSE: the cut to 8% ran to 31 December 2026 and bills for December still carry it.
 * A choice is named by the tool's own reviewed words, so only the headings and "{n} …" are new text.
 */
const KWH: Copy = { en: '{n} kWh', vi: '{n} số điện' }
type Table = {
  title: Copy
  /** The output every cell prints. */
  output: string
  /** Each row sets this input; `text` names the row, or a choice's own words do. */
  row: { id: string; values: number[]; text?: Copy }
  /** Each column sets this input, and is headed by its choice's words, by `text`, or by the output's name with the percent. */
  col: { id: string; values: number[]; text?: Copy }
  /** The line under the table: this input's own help. */
  help: string
  /** What the tool's other inputs are set to, where its example is not the plain case. */
  set?: Record<string, number>
}
const TABLES: Readonly<Record<string, Table>> = {
  'electricity-bill-calculator': {
    title: { en: 'How much common amounts of electricity cost', vi: 'Bao nhiêu số điện hết bao nhiêu tiền?' },
    output: 'evnBill',
    row: { id: 'kwh', values: [50, 100, 150, 200, 250, 300, 350, 400, 450, 500, 600, 700, 800, 900, 1000], text: KWH },
    col: { id: 'vat', values: [8, 10] },
    help: 'vat',
  },
  'rental-electricity-bill-calculator': {
    title: { en: 'Room electricity bill by number of people, with 10% VAT', vi: 'Tiền điện phòng trọ theo số người ở, gồm thuế 10%' },
    output: 'evnBill',
    row: { id: 'newReading', values: [50, 100, 150, 200, 250, 300, 400], text: KWH },
    col: { id: 'people', values: [1, 2, 4] },
    help: 'people',
    set: { oldReading: 0, vat: 10 }, // the title says the rate
  },
  'air-conditioner-running-cost-calculator': {
    title: { en: 'Air conditioner cost a month by hours a day, at 70% power', vi: 'Tiền điện máy lạnh mỗi tháng theo số giờ bật mỗi ngày, chạy 70% công suất' },
    output: 'monthlyCost',
    row: { id: 'powerKw', values: [1, 1.26, 1.92, 2.06] },
    col: { id: 'hoursPerDay', values: [4, 8, 12], text: { en: '{n} hours', vi: '{n} giờ' } },
    help: 'pricePerKwh',
    set: { loadPercent: 70 }, // the title says it
  },
}

export function readyAnswers(spec: CalculatorSpec, locale: 'en' | 'vi'): { title: Copy; body: React.ReactNode } | undefined {
  const t = Object.hasOwn(TABLES, spec.slug) ? TABLES[spec.slug] : undefined
  if (!t) return undefined
  const input = (id: string) => spec.inputs.find((i) => i.id === id)
  const row = input(t.row.id)
  const col = input(t.col.id)
  const out = spec.outputs.find((o) => o.id === t.output)
  const help = input(t.help)
  if (!row || !col || !out || !help) return undefined
  const rows = t.row.values.map((r) => ({ r, cells: t.col.values.map((c) => runTool(spec, { ...spec.example.inputs, ...t.set, [row.id]: r, [col.id]: c }).outputs[out.id]) }))
  // A formula that cannot answer prints no table, never a gap in one.
  if (rows.some((x) => x.cells.some((c) => c === null))) return undefined
  const name = (i: typeof row, v: number, text?: Copy) => {
    const choice = i.choices?.find((c) => c.value === v)
    if (choice) return <T c={choice.label} />
    const figure = formatInputValue(i, v, locale)
    const n = typeof figure === 'string' ? figure : figure[locale]
    return text ? <T c={text} values={{ n }} /> : <><T c={out.label} /> ({n})</>
  }
  // A reading set from zero is the electricity used: the column is headed by that output's words, not the meter's.
  const heading = row.id === 'newReading' ? spec.outputs.find((o) => o.id === 'usage')?.label ?? row.label : row.label
  return {
    title: t.title,
    body: (
      <>
      {/* Small phones: smaller type and tighter columns, and the table scrolls by itself rather than the page. */}
      <div className="overflow-x-auto">
      <table className="w-full text-sm sm:text-base">
        <thead>
          <tr className="border-b border-border align-bottom text-t-meta text-body sm:text-sm">
            <th scope="col" className="py-2.5 pe-2 text-start sm:pe-3 font-semibold"><T c={heading} /></th>
            {t.col.values.map((c) => <th key={c} scope="col" className="py-2.5 ps-2 text-end sm:ps-3 font-semibold">{name(col, c, t.col.text)}</th>)}
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {rows.map((x) => (
            <tr key={x.r}>
              <th scope="row" className={`py-2.5 pe-2 text-start font-normal text-body sm:pe-3 ${t.row.text ? 'whitespace-nowrap' : ''}`}>{name(row, x.r, t.row.text)}</th>
              {x.cells.map((c, i) => <td key={t.col.values[i]} className="whitespace-nowrap py-2.5 ps-2 text-end sm:ps-3 font-bold text-foreground">{formatOutput(c!, out.format, locale)}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
      </div>
      {/* Which column is the reader's: the tool's own line on that field. */}
      <div className="mt-3"><P c={help.help} /></div>
      </>
    ),
  }
}

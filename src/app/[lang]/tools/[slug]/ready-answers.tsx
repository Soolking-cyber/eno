import { formatInputValue } from '@/lib/tools/input-format'
import { formatOutput, runTool } from '@/lib/tools/run'
import type { CalculatorSpec, Copy } from '@/lib/tools/spec'
import { P, T } from '@/components/marketplace/rent-tool-page'

/**
 * The electricity bill for common monthly amounts, printed by the server (owner 2026-12-25): people search "350 số điện bao nhiêu
 * tiền", and the calculator alone answers only once it is used.
 * ⛔ EVERY FIGURE IS THE TOOL'S OWN FORMULA AND OFFICIAL PRICES (runTool), never typed here: new prices carried from Reach change it.
 * ⚠️ BOTH VAT RATES ON PURPOSE: the cut to 8% runs to 31 December 2026 and 10% is the full rate, so neither column goes wrong with the
 * year. The column names are the tool's reviewed label, so only the heading and "{n} kWh" are new text.
 */
const SLUG = 'electricity-bill-calculator'
const KWH = [50, 100, 150, 200, 250, 300, 350, 400, 450, 500, 600, 700, 800, 900, 1000]
const VAT = [8, 10]
const TEXT = {
  title: { en: 'How much common amounts of electricity cost', vi: 'Bao nhiêu số điện hết bao nhiêu tiền?' },
  amount: { en: '{n} kWh', vi: '{n} số điện' },
}

export function readyAnswers(spec: CalculatorSpec, locale: 'en' | 'vi'): { title: Copy; body: React.ReactNode } | undefined {
  if (spec.slug !== SLUG) return undefined
  const kwh = spec.inputs.find((i) => i.id === 'kwh')
  const bill = spec.outputs.find((o) => o.id === 'evnBill')
  const vatInput = spec.inputs.find((i) => i.id === 'vat')
  if (!kwh || !bill || !vatInput) return undefined
  const rows = KWH.map((n) => ({ n, bills: VAT.map((vat) => runTool(spec, { ...spec.example.inputs, kwh: n, vat }).outputs.evnBill) }))
  // A formula that cannot answer prints no table, never a gap in one.
  if (rows.some((r) => r.bills.some((b) => b === null))) return undefined
  const figure = (n: number) => {
    const v = formatInputValue(kwh, n, locale)
    return typeof v === 'string' ? v : v[locale]
  }
  const rates = VAT.map((v) => `(${v}%)`)
  return {
    title: TEXT.title,
    body: (
      <>
      <table className="w-full text-base">
        <thead>
          <tr className="border-b border-border align-bottom text-sm text-body">
            <th scope="col" className="py-2.5 pe-3 text-start font-semibold"><T c={kwh.label} /></th>
            {rates.map((rate) => <th key={rate} scope="col" className="py-2.5 ps-3 text-end font-semibold"><T c={bill.label} /> {rate}</th>)}
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {rows.map((r) => (
            <tr key={r.n}>
              <th scope="row" className="whitespace-nowrap py-2.5 pe-3 text-start font-normal text-body"><T c={TEXT.amount} values={{ n: figure(r.n) }} /></th>
              {r.bills.map((b, i) => <td key={VAT[i]} className="whitespace-nowrap py-2.5 ps-3 text-end font-bold text-foreground">{formatOutput(b!, 'money', locale)}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
      {/* Which column is the reader's: the tool's own line on where the rate is printed. */}
      <div className="mt-3"><P c={vatInput.help} /></div>
      </>
    ),
  }
}

import type { CalculatorSpec } from '@/lib/tools/spec'

/**
 * THE FIGURE A READER CAME FOR, FIRST (owner 2027-01-03: calculators with "best ui ux"). A spec's outputs are in the order its formulas need
 * (kWh before the cost), so the big number on the page was often a step on the way: the salary tool led with "Employee insurance".
 * Presentation only: no spec, label or figure changes, so no approval digest moves. A tool not named here keeps its own order.
 */
const ANSWER: Readonly<Record<string, string>> = {
  'air-conditioner-running-cost-calculator': 'monthlyCost',
  'break-lease-early-cost-calculator': 'extraCost',
  'electricity-bill-calculator': 'evnBill',
  'fuel-cost-per-month-calculator': 'monthlyCost',
  'gross-to-net-salary-calculator': 'netPay',
  'home-loan-payment-calculator': 'promoPayment',
  'installment-plan-true-cost-calculator': 'extraCost',
  'motorbike-rent-vs-buy-calculator': 'buyingSaves',
  'moving-truck-trips-calculator': 'trips',
  'prepay-rent-discount-calculator': 'netGain',
  'rental-electricity-bill-calculator': 'evnBill',
  'rental-yield-calculator': 'netYield',
  'school-fees-total-cost-calculator': 'total',
  'sell-or-move-furniture-calculator': 'totalSaved',
  'used-item-asking-price-calculator': 'askingPrice',
  'vehicle-registration-fee-calculator': 'fee',
}
export const ANSWERED_TOOLS = Object.entries(ANSWER)

export function answerFirst(spec: Pick<CalculatorSpec, 'slug' | 'outputs'>): CalculatorSpec['outputs'] {
  const answer = spec.outputs.find((o) => o.id === ANSWER[spec.slug])
  return answer ? [answer, ...spec.outputs.filter((o) => o !== answer)] : spec.outputs
}

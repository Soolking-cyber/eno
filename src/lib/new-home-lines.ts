/**
 * ── NEW TVs AND HEADPHONES FROM CellphoneS: A FIXED LIST ────────────────────────────────────────────────────────────
 *
 * Owner, 2026-12-24 ("only highes margins relatable to eno.vn that direct to product page to checkout" → yes): CellphoneS pays 3.24 % / 2.59 %
 * on TVs and 6.48 % / 5.19 % on accessories, headphones among them (AccessTrade terms read that day; new / returning customer, before VAT).
 *
 * ⛔ A LIST OF MODELS, NEVER A RULE ON WORDS: the feed holds 264 TVs and 222 headphones, and copying a shop's catalogue is what Google calls
 * thin affiliation. A model is here because the TV guides' readers or a phone buyer would compare it; adding one is an edit to this file.
 * ⚠️ `from` is the feed's price on 2026-12-24, for the typo guard only (plausibleNewPrice), never shown. A model whose real price leaves the
 * band reads UNKNOWN, never wrong: refresh the figure then.
 */
type Tv = { brand: string; name: string; model: string; from: number }
type Headphones = { brand: string; name: string; model: string; /** As CellphoneS spells it, when that is not `model`. */ shop?: string; type: 'over' | 'buds' | 'open'; from: number }

const tv = (brand: string, name: string, rows: Record<string, number>): Tv[] => Object.entries(rows).map(([model, m]) => ({ brand, name, model, from: Math.round(m * 1_000_000) }))
export const TV_LINES: readonly Tv[] = [
  ...tv('samsung', 'Samsung', {
    '43M1EH': 10.79, '55Q6FA': 9.89, '55U8500H': 11.39, '55QN70F': 13.49, '55M1EH': 14.69, '55M8EH': 16.69, '55QN70H': 17.99, '55LS03H': 20.99,
    '55QN80H': 21.49, '55S90F': 24.99, '65Q6FA': 12.99, '65M77H': 16.59, '65M8EH': 19.69, '65QN80H': 25.49,
  }),
  ...tv('lg', 'LG', {
    '43UA8450PSA': 8.199, '43NU855BPSA': 9.199, '43QNED80BSA': 10.59, '55QNED70ASA': 10.88, '55NU855BPSA': 11.29, '55QNED80ASA': 12.999,
    '55QNED86BSA': 17.699, OLED55B6PSA: 25.19, '65NU805BPSB': 13.89, '65QNED81BSA': 16.09,
  }),
  ...tv('sony', 'Sony', { 'K-43S30': 13.69, 'K-55S30': 15.99, 'K-55S20M2': 16.89, 'K-65S20M2': 22.19, 'K-55XR50': 34.49 }),
  ...tv('tcl', 'TCL', { '55T6D': 10.99, '55A400 Pro': 21.99, '65P69K': 10.99, '65P7K': 12.699, '65T6D': 13.39, '65A400 Pro': 24.99 }),
  ...tv('coocaa', 'Coocaa', { '55V75': 8.29, '55Y79SE': 8.89, '65Y84': 11.89, '65V75': 14.99 }),
  ...tv('aqua', 'Aqua', { AQT43S800UX: 6.29, AQT55K85FUX: 9.99, AQT55S800UX: 10.99 }),
]

const hp = (brand: string, name: string, type: Headphones['type'], rows: Record<string, number | [number, string]>): Headphones[] =>
  Object.entries(rows).map(([model, v]) => ({ brand, name, type, model, from: Math.round((Array.isArray(v) ? v[0] : v) * 1_000_000), ...(Array.isArray(v) ? { shop: v[1] } : {}) }))
export const HEADPHONE_LINES: readonly Headphones[] = [
  ...hp('sony', 'Sony', 'over', { 'WH-1000XM5': 6.49, 'WH-ULT900N': 3.35, 'WH-CH730N': 2.79, 'WH-CH530': 1.09, 'WH-CH520': 0.89, 'INZONE H5': 2.49 }),
  ...hp('sony', 'Sony', 'buds', { 'WF-1000XM6': 7.49, 'WF-1000XM5': 4.99, 'WF-C710N': 1.89, 'LinkBuds Fit': 2.99 }),
  ...hp('sony', 'Sony', 'open', { 'LinkBuds Open': 2.89 }),
  ...hp('jbl', 'JBL', 'over', { 'Tour One M3': 7.52, 'Live 680NC': 2.69, 'Live 670NC': 2.26, 'Tune 680NC': 2.25, 'Tune 520BT': 0.82 }),
  ...hp('jbl', 'JBL', 'buds', { 'Live Beam 4': 4.79, 'Live Beam 3': 3.29, 'Wave Beam 2': 1.25 }),
  ...hp('jbl', 'JBL', 'open', { 'Sense Pro': 3.99, 'Soundgear Clips': 2.99 }),
  ...hp('marshall', 'Marshall', 'over', { 'Major 5': 3.1, 'Major 4': 2.19, 'Milton ANC': [3.99, 'Milton A.N.C'] }),
  ...hp('marshall', 'Marshall', 'buds', { 'Motif II ANC': 5.4, 'Minor IV': 2.39 }),
  ...hp('bose', 'Bose', 'over', { 'QuietComfort Ultra': 7.77 }),
  ...hp('bose', 'Bose', 'buds', { 'QuietComfort Ultra Earbuds 2': 7.49 }),
  ...hp('bose', 'Bose', 'open', { 'Ultra Open Earbuds': 5.49 }),
]

const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\s+/g, '\\s+')
/** "Smart Tivi LG QNED 4K 55 inch 2026 (55QNED86BSA)": a TV by its first word, 4K and a size named (the title states both), the exact code in brackets at the end. */
export const tvTest = (l: Tv) => new RegExp(`^(?=.*\\s4K\\s)(?=.*\\d{2}\\s*inch)(?:google|smart)\\s+tivi\\s+${esc(l.name)}\\s.*\\(${esc(l.model)}\\)$`, 'iu')
/** "Tai nghe Bluetooth chụp tai Sony WH-1000XM5": headphones by the first words, the brand, and the model ENDING the name but for a code in brackets ("(WF-L910)"; never "(2nd Gen)" or "(Tai trái)", other products). */
export const headphoneTest = (l: Headphones) => new RegExp(`^tai\\s+nghe\\s(?:.*\\s)?${esc(l.name)}\\s(?:.*\\s)?${esc(l.shop ?? l.model)}(?:\\s+\\((?!gen)[a-z]{2,}-?[a-z]*\\d+[a-z]*\\))?$`, 'iu')

/** Diagonal inches → the picture's width and height in whole cm. Every TV here is 16:9. */
export const screenCm = (inches: number) => {
  const per = (inches * 2.54) / Math.hypot(16, 9)
  return { w: Math.round(per * 16), h: Math.round(per * 9) }
}

/** What CellphoneS' own TV name states: size, panel, year. Null when the size cannot be read. */
export function tvFacts(name: string): { inches: number; panel: string; year: string | null; os: 'Google TV' | 'Smart TV' } | null {
  const inches = Number(name.match(/(\d{2,3})\s*inch/iu)?.[1])
  if (!inches) return null
  const panel = [
    [/neo\s*qled/iu, 'Neo QLED 4K'], [/qd-?\s*mini\s*-?led/iu, 'QD-Mini LED 4K'], [/mini\s*-?led/iu, 'Mini LED 4K'], [/oled/iu, 'OLED 4K'], [/qned/iu, 'QNED 4K'], [/qled/iu, 'QLED 4K'],
    [/khung\s*tranh/iu, 'picture-frame 4K'], [/uhd/iu, 'UHD 4K'],
  ].find(([re]) => (re as RegExp).test(name.replace(/\([^)]*\)/g, '')))?.[1] as string | undefined
  return { inches, panel: panel ?? '4K', year: name.match(/(?<!\d)(20\d\d)(?!\d)/)?.[1] ?? null, os: /^google/iu.test(name) ? 'Google TV' : 'Smart TV' }
}

export const homeLineOf = (model: string) => ({ tv: TV_LINES.find((l) => l.model === model), headphones: HEADPHONE_LINES.find((l) => l.model === model) })

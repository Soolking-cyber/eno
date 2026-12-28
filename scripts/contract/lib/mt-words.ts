// The patterns and word lists of src/lib/mt-job-words.ts as data, for rust/contract/mt-words.json.
// Most of them are built inside closures, so the module is loaded once with its own source instrumented in memory: the two
// `{ test }` objects and the units keep the RegExps they were made of, and the private lists are exported. Nothing is retyped.
// Every edit must apply exactly once, and every "after an amount" pattern must be prefix + (?:word), or the export throws.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

type Build = { onLoad: (o: { filter: RegExp }, f: () => { contents: string; loader: 'ts' }) => void }
const { plugin } = (globalThis as unknown as { Bun: { plugin: (p: { name: string; setup: (b: Build) => void }) => void } }).Bun

const EDITS: [string, string][] = [
  ['return { test: (text: string) => alone.test(text) && full.test(text) }', 'return { after: [alone, full], test: (text: string) => alone.test(text) && full.test(text) }'],
  ['return { test: (text: string) => capitals.test(text) || before.test(text) || beside.test(text) }', 'return { code: [capitals, before, beside], test: (text: string) => capitals.test(text) || before.test(text) || beside.test(text) }'],
  ['  return {\n    read: (tail) => {', '  return {\n    data: { one, next, factors: scales.map((s) => s[1]), first: UNIT_FIRST[lang], table: UNIT_FIRST[lang] ? SCALES[lang].map(([s, n]) => [rx(`^(?:${s})$`), n]) : [] },\n    read: (tail) => {'],
]

/** `wordsFile`: the absolute path of mt-job-words.ts (by default the one beside this script's repository). */
export async function mtWords(wordsFile = fileURLToPath(new URL('../../../src/lib/mt-job-words.ts', import.meta.url))) {
  plugin({
    name: 'mt-words-data',
    setup(build) {
      build.onLoad({ filter: /mt-job-words\.ts$/ }, () => {
        let source = readFileSync(wordsFile, 'utf8')
        for (const [from, to] of EDITS) {
          if (source.split(from).length !== 2) throw new Error(`mt-words export: not found exactly once: ${from}`)
          source = source.replace(from, () => to)
        }
        source += '\nexport const __private = { UNCLEAR, COMMON_WORDS, ENGLISH_LITTLE, ENGLISH_LISTING, VIETNAMESE_WORDS, VIETNAMESE_SMALL, VIETNAMESE_UNMARKED, FRENCH_LITTLE, chineseSets }\n'
        return { contents: source, loader: 'ts' }
      })
    },
  })
  const m = (await import(wordsFile)) as any
  const p = m.__private

  const patterns: [string, string][] = []
  const index = new Map<string, number>()
  const at = (r: RegExp): number => {
    const key = `${r.flags} ${r.source}`
    let i = index.get(key)
    if (i === undefined) { i = patterns.push([r.source, r.flags]) - 1; index.set(key, i) }
    return i
  }
  const nullable = (n: number) => (Number.isNaN(n) ? null : n)
  const amountPrefix: Record<string, string> = {}
  const langs: Record<string, unknown> = {}
  for (const lang of m.NEW_LISTING_LANGS as string[]) {
    // [pattern, 0] = the pattern; [word, 1] = the word, and then amountPrefix[lang] + (?:word).
    const after = ([alone, full]: RegExp[]): [number, number] => {
      const tail = `(?:${alone.source})`
      if (!full.source.endsWith(tail) || full.flags !== alone.flags || alone.flags !== 'iu') throw new Error(`mt-words export: ${lang}: an "after" pattern changed shape`)
      const prefix = full.source.slice(0, -tail.length)
      if ((amountPrefix[lang] ??= prefix) !== prefix) throw new Error(`mt-words export: ${lang}: two amount prefixes`)
      return [at(alone), 1]
    }
    const matcher = (x: any): [number, number][] => {
      if (x instanceof RegExp) return [[at(x), 0]]
      if (x.after) return [after(x.after)]
      if (x.code) return [[at(x.code[0]), 0], [at(x.code[1]), 0], ...matcher(x.code[2])]
      throw new Error(`mt-words export: ${lang}: an unknown matcher`)
    }
    const u = m.NEW_UNITS[lang].data
    langs[lang] = {
      one: at(u.one), next: at(u.next), factors: u.factors.map(nullable),
      ...(u.first ? { unitFirst: at(u.first), unitFirstTable: u.table.map(([r, n]: [RegExp, number]) => [at(r), nullable(n)]) } : {}),
      currencies: m.NEW_CURRENCIES[lang].map((f: any) => [f.kind, f.re.flatMap(matcher)]),
      forbidden: m.NEW_FORBIDDEN[lang].map(([kind, r]: [string, RegExp]) => [kind, at(r)]),
    }
  }
  const words = (s: Set<string>) => [...s].join(' ')
  const han = p.chineseSets()
  const rest = {
    unclear: at(p.UNCLEAR),
    permitSource: m.PERMIT_SOURCE.map(at),
    registerSource: at(m.REGISTER_SOURCE),
    card: at(m.NEW_CARD),
    messengers: m.MESSENGERS.map(([r, name]: [RegExp, string]) => [at(r), name]),
    commonWords: Object.fromEntries(Object.entries(p.COMMON_WORDS).map(([l, s]) => [l, words(s as Set<string>)])),
    englishLittle: words(p.ENGLISH_LITTLE), englishListing: words(p.ENGLISH_LISTING), viWords: words(p.VIETNAMESE_WORDS),
    viSmall: words(p.VIETNAMESE_SMALL), viUnmarked: words(p.VIETNAMESE_UNMARKED), frenchLittle: words(p.FRENCH_LITTLE),
    hanSimplified: [...han.simplified].join(''), hanTraditional: [...han.traditional].join(''),
  }
  return { amountPrefix, langs, ...rest, patterns }
}

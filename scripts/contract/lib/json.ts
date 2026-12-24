// JSON read the way it is written. JSON.parse cannot be used for a comparison by key order: it moves number-like keys ("79") to
// the front and drops the first of two equal keys, so two different bodies can look the same afterwards.
export type Json =
  | { t: 'object'; entries: [string, Json][] }
  | { t: 'array'; items: Json[] }
  | { t: 'number'; raw: string; value: number }
  | { t: 'string'; value: string }
  | { t: 'boolean'; value: boolean }
  | { t: 'null' }

const NUMBER = /-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/y
const STRING = /"(?:[^"\\\u0000-\u001f]|\\(?:["\\/bfnrt]|u[0-9a-fA-F]{4}))*"/y
const SPACE = /[ \t\n\r]*/y

export function parseJson(text: string): Json {
  let at = 0
  const fail = (what: string): never => { throw new SyntaxError(`not JSON at offset ${at}: ${what}, found ${JSON.stringify(text.slice(at, at + 20))}`) }
  const take = (re: RegExp): string | null => { re.lastIndex = at; const m = re.exec(text); if (!m) return null; at += m[0].length; return m[0] }
  const eat = (c: string): boolean => { take(SPACE); if (text[at] !== c) return false; at++; return true }
  const str = (): string => { take(SPACE); const s = take(STRING); return s === null ? fail('expected a string') : JSON.parse(s) as string }

  const value = (depth: number): Json => {
    if (depth > 500) fail('nested too deep')
    take(SPACE)
    if (eat('{')) {
      const entries: [string, Json][] = []
      if (eat('}')) return { t: 'object', entries }
      do { const k = str(); if (!eat(':')) fail('expected ":"'); entries.push([k, value(depth + 1)]) } while (eat(','))
      return eat('}') ? { t: 'object', entries } : fail('expected "}"')
    }
    if (eat('[')) {
      const items: Json[] = []
      if (eat(']')) return { t: 'array', items }
      do items.push(value(depth + 1)); while (eat(','))
      return eat(']') ? { t: 'array', items } : fail('expected "]"')
    }
    if (text[at] === '"') return { t: 'string', value: str() }
    for (const [word, v] of [['true', { t: 'boolean', value: true }], ['false', { t: 'boolean', value: false }], ['null', { t: 'null' }]] as [string, Json][]) {
      if (text.startsWith(word, at)) { at += word.length; return v }
    }
    const n = take(NUMBER)
    return n === null ? fail('expected a value') : { t: 'number', raw: n, value: Number(n) }
  }
  const v = value(0)
  take(SPACE)
  if (at !== text.length) fail('something after the end')
  return v
}

export function show(v: Json): string {
  switch (v.t) {
    case 'object': return `{${v.entries.map(([k, x]) => `${JSON.stringify(k)}:${show(x)}`).join(',')}}`
    case 'array': return `[${v.items.map(show).join(',')}]`
    case 'number': return v.raw
    case 'null': return 'null'
    default: return JSON.stringify(v.value)
  }
}

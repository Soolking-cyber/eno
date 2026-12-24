import { readFileSync } from 'node:fs'

const FILE = new URL('../../e2e/baseline/pages.json', import.meta.url)

/** The page list as single reads: `guide.en`, `guide.vi`, … */
export function variants({ only } = {}) {
  const { pages } = JSON.parse(readFileSync(FILE, 'utf8'))
  const out = pages.flatMap((p) =>
    ['en', 'vi'].filter((lang) => p[lang]).map((lang) => ({ key: `${p.id}.${lang}`, id: p.id, lang, path: p[lang], shots: p.shots !== false, expect: p.expect ?? {} })))
  if (!only) return out
  const unknown = only.filter((o) => !out.some((v) => v.key === o || v.id === o))
  if (unknown.length) throw new Error(`not in pages.json: ${unknown.join(', ')}`)
  return out.filter((v) => only.some((o) => v.key === o || v.id === o))
}

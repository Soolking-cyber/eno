import { readFileSync } from 'node:fs'

const FILE = new URL('../../e2e/baseline/pages.json', import.meta.url)

/** The page list as single reads: `guide.en`, `guide.vi`, … */
export function variants({ only } = {}) {
  const { pages } = JSON.parse(readFileSync(FILE, 'utf8'))
  const out = pages.flatMap((p) =>
    ['en', 'vi'].filter((lang) => p[lang]).map((lang) => ({ key: `${p.id}.${lang}`, id: p.id, lang, path: p[lang], shots: p.shots !== false, expect: p.expect ?? {} })))
  return only ? out.filter((v) => only.some((o) => v.key === o || v.id === o)) : out
}

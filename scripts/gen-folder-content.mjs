#!/usr/bin/env node
/**
 * Writes the two indexes of the translated articles (src/content/i18n/<lang>/<family>/<slug>.json, from scripts/translate-content.mjs):
 *   src/lib/i18n/article-text.generated.ts  a lazy import per file, so each lands in the standalone server and loads only when asked for
 *   src/generated/folder-missing.ts         per LIVE folder, the article paths whose translation is not complete
 * Complete = every title, description, h1, intro, section title and FAQ, and 95 % of the remaining characters.
 * Runs at the head of `npm run build`, so a guide carried in without its translation never leaves a broken folder link.
 */
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'
import { leaves, sources } from './translate-content.mjs'

const ROOT = join(fileURLToPath(import.meta.url), '..', '..')
process.chdir(ROOT)
const I18N = 'src/content/i18n'
const PATHS = { guides: '/guides', 'teach-in-vietnam': '/teach-in-vietnam', tools: '/tools' }
// Where code holds a line in two languages that the UI harvest does not take (src/generated/ui-strings.ts). Legal pages have no folder copy.
const COPY = ['src/lib/rentals-faq.ts', 'src/app/[lang]/vietnamese-price-converter', 'src/app/[lang]/move-in-cost-calculator', 'src/app/[lang]/rent-affordability-calculator', 'src/app/[lang]/rental-cost-comparison', 'src/app/[lang]/tools', 'src/app/[lang]/hcmc-rent-index', 'src/app/[lang]/robusta-coffee-price-vietnam', 'src/app/[lang]/c', 'src/app/[lang]/safety/page.tsx', 'src/components/schools', 'src/components/marketplace', 'src/lib/rent-tools', 'src/lib/tools/spec.ts', 'src/lib/partner-strip.ts', 'src/lib/i18n/place-names.ts']
const dirs = (d) => (existsSync(d) ? readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort() : [])
const files = (d) => (existsSync(d) ? readdirSync(d).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort() : [])

export function isComplete(doc, strings) {
  // A tool holds each text as { en, vi }; an article as the English alone.
  const must = new Set([doc.title, doc.description, doc.h1, doc.intro, ...(doc.sections ?? []).map((s) => s.title), ...(doc.faqs ?? []).flatMap((f) => [f.q, f.a])].map((t) => t?.en ?? t))
  let all = 0, got = 0
  for (const t of leaves(doc)) {
    if (strings[t] === undefined) { if (must.has(t)) return false } else got += t.length
    all += t.length
  }
  return all > 0 && got / all >= 0.95
}
export function liveFolders() {
  const m = /export const LIVE_FOLDERS: readonly FolderLang\[\] = \[([^\]]*)\]/.exec(readFileSync('src/lib/lang-pinned.ts', 'utf8'))
  if (!m) throw new Error('gen-folder-content: LIVE_FOLDERS not found in src/lib/lang-pinned.ts')
  return [...m[1].matchAll(/'([^']+)'/g)].map((x) => x[1])
}
const text = (n) => {
  if (!n) return null
  if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) return n.text
  if (ts.isJsxExpression(n)) return text(n.expression)
  if (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.PlusToken) { const a = text(n.left), b = text(n.right); return a === null || b === null ? null : a + b }
  return null
}
/** The English of every `{ en, vi }` pair in COPY that the UI harvest lacks, and the FAQ lines written `q`/`a` beside `qVi`/`aVi`. */
export function copyStrings() {
  const ui = new Set([...readFileSync('src/generated/ui-strings.ts', 'utf8').matchAll(/^\s+("(?:[^"\\]|\\.)*"),?$/gm)].map((m) => JSON.parse(m[1])))
  const out = new Set()
  const file = (f) => {
    // trip-cards.tsx prints cards another edition wrote into a chat; no folder page shows it.
    if (!/\.tsx?$/.test(f) || /\.test\.|\.svc\.|\/trip-cards\.tsx$/.test(f)) return
    const s = ts.createSourceFile(f, readFileSync(f, 'utf8'), ts.ScriptTarget.Latest, true, f.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
    const visit = (n) => {
      const v = {}
      if (ts.isObjectLiteralExpression(n)) for (const p of n.properties) if (ts.isPropertyAssignment(p)) v[p.name.getText(s)] = p.initializer
      if (ts.isJsxAttributes(n)) for (const p of n.properties) if (ts.isJsxAttribute(p) && p.initializer) v[p.name.getText(s)] = p.initializer
      for (const [en, vi] of [['en', 'vi'], ['q', 'qVi'], ['a', 'aVi']]) if (v[en] && v[vi]) { const t = text(v[en]); if (t && !t.startsWith('/') && /\p{L}{2}/u.test(t) && !ui.has(t)) out.add(t) }
      ts.forEachChild(n, visit)
    }
    visit(s)
  }
  const walk = (p) => { if (statSync(p).isFile()) file(p); else for (const f of readdirSync(p).sort()) walk(join(p, f)) }
  COPY.forEach(walk)
  return [...out]
}
/** The help center's curated answers (scripts/help-center-seed.json): an answer edited in the database no longer matches and stays English. */
export function helpStrings() {
  return [...new Set(JSON.parse(readFileSync('scripts/help-center-seed.json', 'utf8')).flatMap((x) => [x.title, x.body]))]
}
/** The names and one-line answers of the guide cards (the three registries), for the cards on a folder's pages. */
export function cardStrings() {
  const out = new Set()
  for (const f of ['src/lib/expat-guides.ts', 'src/lib/phone-guides.ts', 'src/lib/teach-guides/registry.ts']) {
    const s = ts.createSourceFile(f, readFileSync(f, 'utf8'), ts.ScriptTarget.Latest, true)
    const visit = (n) => {
      if (ts.isObjectLiteralExpression(n)) {
        const v = {}
        for (const p of n.properties) if (ts.isPropertyAssignment(p)) v[p.name.getText(s)] = text(p.initializer)
        if (v.label && v.blurb && v.lang !== 'vi') for (const t of [v.label, v.blurb]) if (!/[ăđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ]{1}.*[ăđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ]/i.test(t)) out.add(t)
      }
      ts.forEachChild(n, visit)
    }
    visit(s)
  }
  return [...out]
}
export function renderText() {
  const lines = ['// GENERATED by scripts/gen-folder-content.mjs from src/content/i18n — do not edit by hand.', '', 'type Load = () => Promise<{ default: { strings: Record<string, string> } }>', '', 'export const ARTICLE_TEXT: Readonly<Record<string, Load>> = {']
  for (const lang of dirs(I18N)) for (const fam of dirs(join(I18N, lang))) for (const slug of files(join(I18N, lang, fam)))
    lines.push(`  '${lang}/${fam}/${slug}': () => import('@/content/i18n/${lang}/${fam}/${slug}.json') as unknown as ReturnType<Load>,`)
  return [...lines, '}', ''].join('\n')
}
/** A help answer's path as lang-pinned.ts folderPathTag writes it: the list ships to browsers, and some of these addresses hold a word eno.vn may not print there. */
export function pathTag(path) {
  let h = 0x811c9dc5
  for (let i = 0; i < path.length; i++) h = Math.imul(h ^ path.charCodeAt(i), 0x01000193)
  return `#${(h >>> 0).toString(36)}`
}
export function renderMissing() {
  const out = {}
  for (const lang of liveFolders()) {
    const miss = []
    for (const [fam, base] of Object.entries(PATHS)) for (const s of sources(fam)) {
      const p = join(I18N, lang, fam, `${s.slug}.json`)
      if (!existsSync(p) || !isComplete(s.doc, JSON.parse(readFileSync(p, 'utf8')).strings)) miss.push(`${base}/${s.slug}`)
    }
    // A curated help answer with no translated title or body (a text the translator refused) is not a page in that language.
    const hp = join(I18N, lang, 'article-chrome', 'help.json')
    const help = existsSync(hp) ? JSON.parse(readFileSync(hp, 'utf8')).strings : {}
    for (const x of JSON.parse(readFileSync('scripts/help-center-seed.json', 'utf8'))) if (help[x.title] === undefined || help[x.body] === undefined) miss.push(pathTag(`/help/help-${x.slugHint}`))
    out[lang] = miss.sort()
  }
  return [
    '// GENERATED by scripts/gen-folder-content.mjs — do not edit. Per LIVE language folder: the article paths whose translation',
    '// (src/content/i18n/<lang>) is missing or incomplete, so they get no folder page (src/lib/lang-pinned.ts hasFolderTwin). `#…` = a help answer (folderPathTag).',
    `export const FOLDER_MISSING: Readonly<Record<string, readonly string[]>> = ${JSON.stringify(out)}`, '',
  ].join('\n')
}
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  writeFileSync('src/content/article-chrome/copy.json', JSON.stringify({ strings: copyStrings() }, null, 1) + '\n')
  writeFileSync('src/content/article-chrome/help.json', JSON.stringify({ strings: helpStrings() }, null, 1) + '\n')
  writeFileSync('src/content/article-chrome/cards.json', JSON.stringify({ strings: cardStrings() }, null, 1) + '\n')
  writeFileSync('src/lib/i18n/article-text.generated.ts', renderText())
  writeFileSync('src/generated/folder-missing.ts', renderMissing())
}

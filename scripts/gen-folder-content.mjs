#!/usr/bin/env node
/**
 * Checks every translated article (src/content/i18n/<lang>/<family>/<slug>.json, from scripts/translate-content.mjs): the server reads them
 * from disk when a page asks (src/lib/i18n/article-text.ts), so a broken one must stop the build and not a reader's page. Then writes
 *   src/generated/folder-missing.ts         per LIVE folder, the article paths whose translation is not complete
 *   src/generated/shared-title-heads.ts     per LIVE folder, the article paths whose translated title opens, up to the colon, as another's does
 * Complete = every title, description, h1, intro, section title and FAQ, and 95 % of the remaining characters.
 * Runs at the head of `npm run build`, so a guide carried in without its translation never leaves a broken folder link.
 * ⛔ The phone guides (2026-12-15, step 2 of the phone-guides plan) are pages at the site root (`/<slug>`, PATHS '') and their sources are
 * the ENGLISH lines of their ledger (src/lib/phone-guide-reviews.ts), never src/content/phone-guides as a whole: the Vietnamese pairs there are
 * articles of their own, never a folder's source. Until a language's file is complete, each of the eight is listed missing in that folder.
 */
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'
import { leaves, sources } from './translate-content.mjs'

const ROOT = join(fileURLToPath(import.meta.url), '..', '..')
process.chdir(ROOT)
const I18N = 'src/content/i18n'
const PATHS = { guides: '/guides', 'teach-in-vietnam': '/teach-in-vietnam', tools: '/tools', 'phone-guides': '' }
/**
 * ⛔ THE FAMILIES A LIVE FOLDER MAY LACK: a folder without one of these is a folder with none of its pages translated, never a broken one
 * (src/lib/i18n/article-text.ts folderCopy does not read them, so nothing on the server needs the directory).
 */
const OPTIONAL = new Set(['phone-guides'])
// Where code holds a line in two languages that the UI harvest does not take (src/generated/ui-strings.ts). Legal pages have no folder copy.
const COPY = ['src/lib/rentals-faq.ts', 'src/app/[lang]/vietnamese-price-converter', 'src/app/[lang]/move-in-cost-calculator', 'src/app/[lang]/rent-affordability-calculator', 'src/app/[lang]/rental-cost-comparison', 'src/app/[lang]/hcmc-rent-check', 'src/app/[lang]/tools', 'src/app/[lang]/hcmc-rent-index', 'src/app/[lang]/robusta-coffee-price-vietnam', 'src/app/[lang]/c', 'src/app/[lang]/safety/page.tsx', 'src/components/schools', 'src/components/marketplace', 'src/lib/rent-tools', 'src/lib/tools/spec.ts', 'src/lib/partner-strip.ts', 'src/lib/i18n/place-names.ts']
const dirs = (d) => (existsSync(d) ? readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort() : [])
const files = (d) => (existsSync(d) ? readdirSync(d).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort() : [])
/** The English phone guides of the ledger (src/lib/phone-guide-reviews.ts), in its order: the slugs of its lines with `lang: 'en'`. */
export function phoneGuideSlugs(file = 'src/lib/phone-guide-reviews.ts') {
  const s = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true)
  const out = []
  const visit = (n) => {
    if (ts.isObjectLiteralExpression(n)) {
      const v = {}
      for (const p of n.properties) if (ts.isPropertyAssignment(p) && ts.isStringLiteral(p.initializer)) v[p.name.getText(s)] = p.initializer.text
      if (v.slug && v.lang === 'en') out.push(v.slug)
    }
    ts.forEachChild(n, visit)
  }
  visit(s)
  if (!out.length) throw new Error(`gen-folder-content: no English phone guide in ${file}`)
  return out
}
/** A family's English documents: translate-content.mjs `sources`, except the phone guides, which are the ledger's English lines. */
export function familySources(family) {
  if (family !== 'phone-guides') return sources(family)
  return phoneGuideSlugs().map((slug) => {
    const raw = readFileSync(`src/content/phone-guides/${slug}.json`, 'utf8')
    return { slug, raw, doc: JSON.parse(raw) }
  })
}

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
const FAMILIES = ['article-chrome', 'guides', 'phone-guides', 'teach-in-vietnam', 'tools']
/** What is wrong with the files under `root`, one line each: a name the server would not read, broken JSON, an empty text, a live folder without a family (OPTIONAL ones aside). */
export function textProblems(root = I18N, live = liveFolders()) {
  const out = []
  const list = (p) => readdirSync(p, { withFileTypes: true }).filter((e) => !e.name.startsWith('.'))
  for (const lang of existsSync(root) ? list(root) : []) for (const fam of lang.isDirectory() ? list(join(root, lang.name)) : [lang]) {
    const at = `${lang.name}/${fam.name}`
    if (!fam.isDirectory() || !FAMILIES.includes(fam.name)) { out.push(`${at}: not one of ${FAMILIES.join(', ')}`); continue }
    for (const f of list(join(root, at))) {
      if (!/^[a-z0-9]+(?:-[a-z0-9]+)*\.json$/.test(f.name)) { out.push(`${at}/${f.name}: not a file name the server reads`); continue }
      try {
        const { strings } = JSON.parse(readFileSync(join(root, at, f.name), 'utf8'))
        const all = strings && typeof strings === 'object' && !Array.isArray(strings) ? Object.values(strings) : null
        if (!all) out.push(`${at}/${f.name}: no "strings"`)
        else if (all.some((t) => typeof t !== 'string' || !t.trim())) out.push(`${at}/${f.name}: an empty translation`)
      } catch (e) { out.push(`${at}/${f.name}: ${e.message}`) }
    }
  }
  for (const lang of live) for (const fam of FAMILIES) if (!OPTIONAL.has(fam) && !files(join(root, lang, fam)).length) out.push(`${lang}/${fam}: a live folder without it`)
  for (const lang of live) for (const f of files('src/content/article-chrome')) if (!existsSync(join(root, lang, 'article-chrome', `${f}.json`))) out.push(`${lang}/article-chrome/${f}.json: a live folder without it`)
  return out
}
/** A help answer's path as lang-pinned.ts folderPathTag writes it: the list ships to browsers, and some of these addresses hold a word eno.vn may not print there. */
export function pathTag(path) {
  let h = 0x811c9dc5
  for (let i = 0; i < path.length; i++) h = Math.imul(h ^ path.charCodeAt(i), 0x01000193)
  return `#${(h >>> 0).toString(36)}`
}
/** Per live folder (`live`), the article paths whose translation under `root` is missing or incomplete: FOLDER_MISSING's value. */
export function folderMissing(root = I18N, live = liveFolders()) {
  const out = {}
  for (const lang of live) {
    const miss = []
    for (const [fam, base] of Object.entries(PATHS)) for (const s of familySources(fam)) {
      const p = join(root, lang, fam, `${s.slug}.json`)
      if (!existsSync(p) || !isComplete(s.doc, JSON.parse(readFileSync(p, 'utf8')).strings)) miss.push(`${base}/${s.slug}`)
    }
    // A curated help answer with no translated title or body (a text the translator refused) is not a page in that language.
    const hp = join(root, lang, 'article-chrome', 'help.json')
    const help = existsSync(hp) ? JSON.parse(readFileSync(hp, 'utf8')).strings : {}
    for (const x of JSON.parse(readFileSync('scripts/help-center-seed.json', 'utf8'))) if (help[x.title] === undefined || help[x.body] === undefined) miss.push(pathTag(`/help/help-${x.slugHint}`))
    out[lang] = miss.sort()
  }
  return out
}
export function renderMissing() {
  const out = folderMissing()
  return [
    '// GENERATED by scripts/gen-folder-content.mjs — do not edit. Per LIVE language folder: the article paths whose translation',
    '// (src/content/i18n/<lang>) is missing or incomplete, so they get no folder page (src/lib/lang-pinned.ts hasFolderTwin). `#…` = a help answer (folderPathTag).',
    `export const FOLDER_MISSING: Readonly<Record<string, readonly string[]>> = ${JSON.stringify(out)}`, '',
  ].join('\n')
}
/**
 * The articles whose translated titles share their words up to the colon (site-identity.ts withinResult cuts a long title there): those
 * keep what follows it, or two pages would carry one <title>. The same split as withinResult's.
 */
export function renderSharedHeads() {
  const out = {}
  for (const lang of liveFolders()) {
    const by = new Map()
    for (const [fam, base] of Object.entries(PATHS)) for (const s of familySources(fam)) {
      const p = join(I18N, lang, fam, `${s.slug}.json`)
      if (!existsSync(p)) continue
      const title = JSON.parse(readFileSync(p, 'utf8')).strings?.[s.doc.title?.en ?? s.doc.title]
      if (!title) continue
      const head = title.split(/:\s|\s[—–|]\s/)[0].trim()
      by.set(head, [...(by.get(head) ?? []), `${base}/${s.slug}`])
    }
    const shared = [...by.values()].filter((v) => v.length > 1).flat().sort()
    if (shared.length) out[lang] = shared
  }
  return [
    '// GENERATED by scripts/gen-folder-content.mjs — do not edit. Per LIVE language folder: the articles whose title opens, up to the',
    '// colon, as another article\'s does (src/lib/shared-title-heads.ts).',
    `export const SHARED_TITLE_HEADS: Readonly<Record<string, readonly string[]>> = ${JSON.stringify(out)}`, '',
  ].join('\n')
}
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  // Only a LIVE folder's broken file stops the build: a draft language must not hold up a fix. The test refuses both.
  const live = liveFolders(), bad = textProblems(), stop = bad.filter((x) => live.includes(x.split('/')[0]))
  if (bad.length) console.error(`gen-folder-content: ${bad.length} broken translation file(s), ${stop.length} in a live folder\n  ${[...stop, ...bad.filter((x) => !stop.includes(x))].slice(0, 40).join('\n  ')}`)
  if (stop.length) process.exit(1)
  writeFileSync('src/content/article-chrome/copy.json', JSON.stringify({ strings: copyStrings() }, null, 1) + '\n')
  writeFileSync('src/content/article-chrome/help.json', JSON.stringify({ strings: helpStrings() }, null, 1) + '\n')
  writeFileSync('src/content/article-chrome/cards.json', JSON.stringify({ strings: cardStrings() }, null, 1) + '\n')
  writeFileSync('src/generated/folder-missing.ts', renderMissing())
  writeFileSync('src/generated/shared-title-heads.ts', renderSharedHeads())
}

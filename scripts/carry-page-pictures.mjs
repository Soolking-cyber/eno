#!/usr/bin/env bun
/**
 * Carries the pictures a person approved in Reach for the pages Reach never wrote: the Teach in Vietnam guides and the library
 * guides written by hand (owner, 2026-12-09: "check how many articles on eno.vn dont have images … add them into queue so they will
 * look nicer and easier to read for humans"; Reach's app/api/_page-pictures.ts draws them and shows them for approval), and since
 * 2026-12-15 (step 3 of the phone-guides plan) the phone buying guides whose words are data (src/content/phone-guides; Reach's family
 * 'phone-guides', one row a page: a Vietnamese pair is its own slug, so its row writes its own file).
 *
 *   set -a; . ~/eno.vn/.env; set +a   # NEXT_PUBLIC_SUPABASE_URL + SUPABASE_SECRET_KEY, for the upload (as carry-guides.mjs)
 *   bun scripts/carry-page-pictures.mjs [--dry-run] [--max 10]
 * Rows are read from Reach only (no --from-file): a file of rows could claim an approval no person gave (review, 2026-12-09).
 *
 * For each approved row, read-only on the box:
 * - ⛔ approved by a PERSON (Reach refuses Claude's token and the jobs; here a row with no approver is refused again), and the
 *   pictures are exactly what that person saw (their digest);
 * - ⛔ the page is still the one the pictures were drawn for (its digest = the row's source_digest), and its registry entry's
 *   reviewedDigest is that same digest: a page edited since is skipped and named, never given pictures for other words;
 * - the PNGs go to eno's storage first (carry-guides.mjs carryPictures: same checks, nothing in storage replaced);
 * - then `images` is added to the page's JSON (the folder's own formatting) and the registry's reviewedDigest becomes the new
 *   content's digest. The reviewed DATE stays: the words are the ones reviewed then; the pictures were approved in Reach.
 *   ⚠️ A phone guide's digest lives in its LEDGER (src/lib/phone-guide-reviews.ts), not in src/lib/phone-guides.ts: that is the line the
 *   loader (src/lib/phone-guides/content.ts) checks, so it is the one that moves. Its `updated` date stays, as every family's dates do.
 * eno.vn's own tests then run over the real files; any failure puts every file back.
 * ⛔ After a carry, BEFORE gen-folder-content.mjs or a commit: `bun scripts/translate-content.mjs` for the alt texts and captions in the
 * language folders. Until then they are English, and they count against a folder page's 95% of characters (gen-folder-content.mjs), so a
 * short guide's folder page could drop out. Then commit; the pictures go live with that commit's deploy (Reach marks them live once
 * eno.vn's page names them). (The phone guides' translations are Reach's, not translate-content.mjs's: their alt texts and captions
 * arrive with those, step 4 of the phone-guides plan.)
 */
import { execFileSync } from 'node:child_process'
import { readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { carryPictures, digestOf } from './carry-guides.mjs'

const ROOT = join(fileURLToPath(import.meta.url), '..', '..')
const FAMILIES = {
  // Exact files where a path has brackets: vitest reads a filter's [lang] as a character class (review, 2026-12-09).
  'teach-in-vietnam': { dir: 'src/content/teach-in-vietnam', registry: 'src/lib/teach-guides/registry.ts', indent: 1, quote: '"', tests: ['src/lib/teach-guides', 'src/app/[lang]/teach-in-vietnam/[slug]/page.test.ts'] },
  guides: { dir: 'src/content/guides', registry: 'src/lib/guides/registry.ts', indent: 2, quote: "'", tests: ['src/lib/guides', 'src/components/marketplace/library-guide.test.tsx'] },
  // `registry` is the ledger: the file with each page's digest, one line each. Tests: every one that reads these JSON files or renders them.
  'phone-guides': {
    dir: 'src/content/phone-guides',
    registry: 'src/lib/phone-guide-reviews.ts',
    indent: 2,
    quote: "'",
    tests: [
      'src/lib/phone-guides/phone-guides-content.test.ts',
      'src/lib/phone-guides/carry-page-pictures.test.ts',
      'src/components/marketplace/phone-guide.test.tsx',
      'src/components/marketplace/phone-guide.folders.test.tsx',
      'src/components/marketplace/phone-guide.pictures.test.tsx',
      'src/lib/phone-guide-price-claims.test.ts',
      'src/lib/phone-guides-rail.test.ts',
      'src/lib/retired-trust-claims.guard.test.ts',
      'src/app/[lang]/article-money-format.test.ts',
      'src/app/[lang]/iphone-18-vietnam/new-offers-block.test.tsx',
    ],
  },
}
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const MISSING = 'src/generated/folder-missing.ts'
// Every file gen-folder-content.mjs writes: a failure puts them back with the rest (review, 2026-12-09).
const FOLDER_FILES = [MISSING, 'src/content/article-chrome/copy.json', 'src/content/article-chrome/help.json', 'src/content/article-chrome/cards.json']
const DIGEST = /^[0-9a-f]{16}$/

/** Read-only on the box: the approved rows, newest first, with whether a person approved (approved_by references users: an account, never the agent or a job) and the pictures as stored (json: the text as written). */
function readFromBox() {
  const key = process.env.ENO_SSH_KEY || join(homedir(), '.ssh/CS-Linux-20260920135129228.pem')
  const sql = `select coalesce(json_agg(json_build_object('family', family, 'slug', slug, 'lang', lang, 'sourceDigest', source_digest, 'images', images::text,
      'imagesDigest', images_digest, 'approved', approved_by is not null and approved_at is not null) order by approved_at desc, family, slug), '[]')
    from page_pictures where status = 'approved';
`
  const out = execFileSync('ssh', ['-o', 'IdentitiesOnly=yes', '-i', key, '-p', '24700', '-o', 'ConnectTimeout=20', 'root@162.4.176.233',
    "runuser -u reach -- env PGOPTIONS='-c default_transaction_read_only=on' psql -h /var/run/postgresql -p 5440 -d reach -At -v ON_ERROR_STOP=1 -f -"], { input: sql, encoding: 'utf8', stdio: ['pipe', 'pipe', 'inherit'], maxBuffer: 64 * 1024 * 1024 })
  return JSON.parse(out)
}

/**
 * The registry line of one slug, and the reviewedDigest it holds (undefined when the page was never reviewed). Null unless the entry is
 * one whole line, and unless a reviewed entry names its digest on it: an entry over several lines would read as never reviewed (review,
 * 2026-12-09), and its old digest would stay beside the new content.
 */
export function registryLine(source, slug, quote) {
  const lines = source.split('\n').filter((l) => l.includes(`slug: ${quote}${slug}${quote}`))
  if (lines.length !== 1 || !/^\s*\{.*\},?\s*$/.test(lines[0])) return null
  const m = lines[0].match(new RegExp(`reviewedDigest: ${quote}([0-9a-f]{16})${quote}`))
  if (!m && /\breviewed:/.test(lines[0])) return null
  return { line: lines[0], digest: m?.[1] }
}

/**
 * What to write, from the approved rows and the files as they are: { carry: [{ family, slug, file, doc, registry, source }], skipped: [why] }.
 * Pure over `read` (path → text), so src/lib/teach-guides/carry-page-pictures.test.ts runs it on fixtures.
 */
export function planPictures(rows, read, { max = 10 } = {}) {
  const carry = [], skipped = []
  const registries = new Map(), seen = new Set()
  // Reach keeps one row a page (its key is family + slug). Two rows for a page mean something is wrong there: neither is carried (review, 2026-12-09).
  const count = new Map()
  for (const r of rows) count.set(`${r.family}/${r.slug}`, (count.get(`${r.family}/${r.slug}`) ?? 0) + 1)
  for (const r of rows) {
    const fam = FAMILIES[r.family]
    const name = `${r.family}/${r.slug}`
    if (!fam || !SLUG.test(r.slug)) { skipped.push(`${name}: not a page this carries`); continue }
    if (count.get(name) > 1) { if (!seen.has(name)) skipped.push(`${name}: approved more than once in Reach; none carried`); seen.add(name); continue }
    if (!r.approved) { skipped.push(`${name}: no person approved these pictures`); continue }
    let images
    try { images = JSON.parse(r.images) } catch { skipped.push(`${name}: its pictures could not be read`); continue }
    if (!images?.hero && !images?.figures?.length) { skipped.push(`${name}: no pictures`); continue }
    if (digestOf(images) !== r.imagesDigest) { skipped.push(`${name}: these are not the pictures the person approved`); continue }
    const file = `${fam.dir}/${r.slug}.json`
    let text
    try { text = read(file) } catch { skipped.push(`${name}: eno.vn has no such page`); continue }
    let doc
    try { doc = JSON.parse(text) } catch { skipped.push(`${name}: its page file is not JSON`); continue }
    if (doc.images) { skipped.push(`${name}: the page has pictures already`); continue }
    if (digestOf(doc) !== r.sourceDigest) { skipped.push(`${name}: the page changed after its pictures were drawn; draw them again in Reach ("New pictures")`); continue }
    if (!registries.has(fam.registry)) registries.set(fam.registry, read(fam.registry))
    const reg = registryLine(registries.get(fam.registry), r.slug, fam.quote)
    if (!reg) { skipped.push(`${name}: not one whole line with its review digest in ${fam.registry}`); continue }
    if (reg.digest !== undefined && reg.digest !== r.sourceDigest) { skipped.push(`${name}: its review is of other words than these`); continue }
    if (carry.length >= max) { skipped.push(`${name}: waiting for the next run (--max ${max})`); continue }
    const next = { ...doc, images }
    let line = reg.line
    if (reg.digest !== undefined) {
      const was = `reviewedDigest: ${fam.quote}${reg.digest}${fam.quote}`
      line = reg.line.replace(was, `reviewedDigest: ${fam.quote}${digestOf(next)}${fam.quote}`)
      if (!DIGEST.test(digestOf(next)) || line === reg.line) { skipped.push(`${name}: its registry line could not be updated`); continue }
    }
    registries.set(fam.registry, registries.get(fam.registry).replace(reg.line, () => line))
    carry.push({ family: r.family, slug: r.slug, file, doc: next, text: `${JSON.stringify(next, null, fam.indent)}\n` })
  }
  return { carry, skipped, registries: [...registries].filter(([file]) => carry.some((c) => FAMILIES[c.family].registry === file)) }
}

/** The folder pages FOLDER_MISSING gained: "<lang> <path>" for each. */
export function missingAdded(was, now) {
  const parse = (t) => JSON.parse(t.slice(t.indexOf('= {') + 2, t.lastIndexOf('}') + 1))
  const a = parse(was), b = parse(now)
  return Object.entries(b).flatMap(([lang, paths]) => paths.filter((p) => !(a[lang] ?? []).includes(p)).map((p) => `${lang} ${p}`))
}

async function main() {
  const args = process.argv.slice(2)
  const value = (flag) => { const i = args.indexOf(flag); return i < 0 ? undefined : args[i + 1] }
  const max = Number(value('--max') ?? 10)
  if (!Number.isInteger(max) || max < 1) throw new Error('--max must be a whole number, 1 or more')
  const dryRun = args.includes('--dry-run')
  const rows = readFromBox()
  const read = (p) => readFileSync(join(ROOT, p), 'utf8')
  const plan = planPictures(rows, read, { max })
  // What the files were when the plan was made: what a failure puts back (review, 2026-12-09: not a second read after the upload).
  const before = new Map([...plan.carry.map((c) => c.file), ...plan.registries.map(([f]) => f), ...FOLDER_FILES].map((f) => [f, read(f)]))
  for (const s of plan.skipped) console.log(`skipped ${s}`)
  if (!plan.carry.length) { console.log('No approved pictures waiting to be carried.'); return }
  for (const c of plan.carry) console.log(`${dryRun ? 'would carry' : 'carrying'} pictures for ${c.family}/${c.slug}`)
  try {
    await carryPictures(plan.carry, { dryRun })
  } catch (e) {
    console.error(`Nothing written: ${e.message}`)
    process.exit(1)
  }
  if (dryRun) return
  for (const [f, text] of before) if (read(f) !== text) { console.error(`Nothing written: ${f} changed while the pictures were uploaded. Run again.`); process.exit(1) }
  try {
    for (const c of plan.carry) writeFileSync(join(ROOT, c.file), c.text)
    for (const [f, text] of plan.registries) writeFileSync(join(ROOT, f), text)
    const tests = [...new Set(plan.carry.flatMap((c) => FAMILIES[c.family].tests))]
    execFileSync('bunx', ['--bun', 'vitest', 'run', ...tests], { cwd: ROOT, stdio: 'inherit' })
    // The alt texts and captions are English in every language folder until translate-content.mjs runs: a page whose translation then
    // falls under gen-folder-content's 95 % leaves its folder's list (it never breaks), and is named here (review, 2026-12-09).
    execFileSync(process.execPath, [join(ROOT, 'scripts/gen-folder-content.mjs')], { cwd: ROOT, stdio: 'inherit' })
    const gone = missingAdded(before.get(MISSING), read(MISSING))
    if (gone.length) console.log(`⚠️ Until translate-content.mjs runs, these language pages wait (src/generated/folder-missing.ts):\n${gone.map((g) => `  ${g}`).join('\n')}`)
  } catch (e) {
    for (const [f, text] of before) writeFileSync(join(ROOT, f), text)
    console.error(`Stopped: ${e.message}\nThe files were put back. Pictures already uploaded stay in storage: named by their SHA-256, they are only ever these pictures.`)
    process.exit(1)
  }
  console.log('Carried. ⛔ Now scripts/translate-content.mjs (the alt texts and captions), then gen-folder-content.mjs and commit; the pictures go live with that deploy.')
}

if (process.argv[1] && fileURLToPath(import.meta.url) === realpathSync(process.argv[1])) await main()

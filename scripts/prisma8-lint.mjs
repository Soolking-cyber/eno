#!/usr/bin/env node
// Prisma 7 → 8 move (docs/prisma8-move.md), plan review 2026-12-20, defect 6: a file that queries through Prisma 8
// (`@/lib/db8`) must not ALSO open a Prisma 7 transaction. Inside one, a db8 call runs on another connection — not
// atomic, blind to the transaction's uncommitted rows, and able to wait on a saturated pool. A helper therefore moves in
// the same batch as every caller that hands it a transaction. Exit 1 lists the offenders.
import { readFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'

const files = execFileSync('git', ['ls-files', '-z', '--', 'src', 'scripts'], { encoding: 'utf8' })
  .split('\0').filter((f) => /\.(ts|tsx|mts|mjs)$/.test(f) && !/\.test\.(ts|tsx)$/.test(f))
const bad = []
for (const f of files) {
  let s
  try { s = readFileSync(f, 'utf8') } catch { continue }
  if (!/from\s+['"]@\/lib\/db8['"]/.test(s)) continue
  if (/\$transaction\s*\(/.test(s)) bad.push(`${f}: imports @/lib/db8 and calls Prisma 7's $transaction(`)
  if (/Prisma\.TransactionClient/.test(s)) bad.push(`${f}: imports @/lib/db8 and takes a Prisma 7 TransactionClient`)
}
if (bad.length) {
  console.error(`prisma8-lint: ${bad.length} file(s) mix Prisma 8 with a Prisma 7 transaction:\n  ${bad.join('\n  ')}`)
  process.exit(1)
}
console.log('prisma8-lint: ok')

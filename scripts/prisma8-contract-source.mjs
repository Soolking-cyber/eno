// Prisma 8 reads the Prisma 7 schema as its contract source, but refuses index FIELD ARGUMENTS
// (`(sort: Desc)`, `(ops: raw(...))`): "Prisma 8 indexes carry none". Prisma 7 still owns the live
// schema (db push), so prisma/schema.prisma keeps them — removing them there would make the next
// push rebuild those indexes. This writes the copy Prisma 8 reads, with only those arguments removed.
// Run by `bun run db:contract` (and postinstall) before `prisma contract emit`.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'

const src = readFileSync('prisma/schema.prisma', 'utf8')
const out = src.replace(/(@@(?:index|unique|id)\(\[)([^\]]*)(\])/g, (_, open, fields, close) =>
  open + fields.replace(/(\w+)\((?:sort|ops|length):[^()]*(?:\([^()]*\))?[^()]*\)/g, '$1') + close)
mkdirSync('prisma/prisma8', { recursive: true })
writeFileSync('prisma/prisma8/schema.prisma',
  '// GENERATED from prisma/schema.prisma by scripts/prisma8-contract-source.mjs — do not edit.\n' + out)
const removed = (src.match(/\((?:sort|ops|length):/g) || []).length
console.log(`prisma8 contract source: prisma/prisma8/schema.prisma (${removed} index field arguments removed)`)

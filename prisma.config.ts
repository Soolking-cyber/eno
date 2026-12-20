// Prisma 8's CLI config (docs/prisma8-move.md). Prisma 7's CLI, still used for the client and CI's schema SQL while code
// moves, runs under the alias `prisma7` with prisma7.config.ts.
import 'dotenv/config'
import { defineConfig as ormConfig, postgres17, postgresDriver, prisma7Schema } from '@prisma/orm-postgres/config'
import { definePrismaConfig } from 'prisma/config'

/**
 * ⛔ THIS CLI RUNS ONLY WHAT CANNOT TOUCH A DATABASE, UNLESS THE EXACT COMMAND IS NAMED (gates 2026-12-20).
 * `DATABASE_URL` in the main checkout is the SSH tunnel to the PRODUCTION database. Prisma 8's CLI can write to it in many
 * ways — `db init/update/sign/migrate`, `migration …`, `studio` (edits rows) — and also drives Prisma's cloud (`deploy`,
 * `postgres`, `project` …), none of which eno.vn uses. So this is an ALLOWLIST: `contract emit|format|print` (no database:
 * `bun run db:contract`, CI's check), `lsp`, and help. Anything else runs only when ENO_PRISMA8_DB_WRITE equals the whole
 * command line after `prisma` — the owner's call for anything that reaches production. The allowlist compares the leading
 * non-option words: options (`-x`, `--x=y`) are skipped, so an option VALUE given apart (`--config x contract emit`) shifts
 * the words and is refused — closed, not open. A command run with another config (`--config other.ts`), or one that
 * loads none, is outside this guard: eno.vn has no other Prisma 8 config, and no Prisma Cloud login.
 * The refusal names only the command's plain words — never the line itself, which can carry a database password.
 */
const argv = process.argv.slice(2)
const words = argv.filter((a) => !a.startsWith('-'))
const SAFE: readonly (readonly string[])[] = [['contract', 'emit'], ['contract', 'format'], ['contract', 'print'], ['lsp']]
const safe = words.length === 0 || SAFE.some((cmd) => words.length >= cmd.length && cmd.every((w, i) => words[i] === w))
if (!safe && process.env['ENO_PRISMA8_DB_WRITE'] !== argv.join(' ')) {
  const shown = words.filter((w) => /^[a-z][a-z-]*$/.test(w)).join(' ')
  throw new Error(`prisma ${shown} …: refused (prisma.config.ts) — this CLI runs only commands that cannot touch a database. ` +
    `If the owner asked for this exact command, set ENO_PRISMA8_DB_WRITE to the whole command line after \`prisma\` ` +
    `(password included, as typed).`)
}

export default definePrismaConfig({
  orm: ormConfig({
    // The derived copy (scripts/prisma8-contract-source.mjs says why); Supabase runs Postgres 17.
    contract: prisma7Schema('prisma/prisma8/schema.prisma', { requiredCapabilities: [...postgres17, ...postgresDriver] }),
    output: 'src/prisma',
    db: {
      connection: process.env['DATABASE_URL']!,
    },
  }),
})

/**
 * One-off (owner-approved 2026-12-25, hub question 79): write where the face is in the photo of every teacher saved before the photo
 * check said it (src/lib/teachers/photo-focus.ts), so their cards show the whole head too. Input: a JSON file of
 * `{"<listing id>":{"url":"<the photo that was read>","y":<0-100>}}`, made by reading each public photo once, by hand, outside this repo.
 *
 *   bun scripts/teacher-photo-focus-backfill.ts --file focus.json            # dry run
 *   bun scripts/teacher-photo-focus-backfill.ts --file focus.json --apply    # write it
 *
 * Touches only Listing.attributes of teacher rows where it is NULL and the first photo is still the one that was read: a teacher who
 * changed their photo since got their own from the save. Raw SQL on purpose: no @updatedAt bump. Re-runnable. Undo: set
 * `attributes` back to NULL on teacher rows.
 */
import { readFileSync } from 'node:fs'
import { config } from 'dotenv'
import { PrismaPg } from '@prisma/adapter-pg'
import { PrismaClient } from '../src/generated/prisma/client'
import { photoFocusAttributes, storedPhotoFocusY } from '../src/lib/teachers/photo-focus'

config({ quiet: true })
const APPLY = process.argv.includes('--apply')
const file = process.argv[process.argv.indexOf('--file') + 1]
const DB_URL = process.env.DIRECT_URL || process.env.DATABASE_URL || ''
if (!DB_URL || !process.argv.includes('--file') || !file) { console.error('Set DATABASE_URL / DIRECT_URL and give --file <focus.json>'); process.exit(1) }
const db = new PrismaClient({ adapter: new PrismaPg({ connectionString: DB_URL }) })

async function main() {
  const read = JSON.parse(readFileSync(file, 'utf8')) as Record<string, { url: string; y: number }>
  const rows = await db.listing.findMany({ where: { id: { in: Object.keys(read) }, listingType: 'teacher' }, select: { id: true, images: true, attributes: true } })
  const tally = { write: 0, has: 0, changed: 0, bad: 0 }
  for (const row of rows) {
    const { url, y } = read[row.id]
    if (row.attributes !== null) { tally.has++; continue }
    if ((JSON.parse(row.images) as string[])[0] !== url) { tally.changed++; continue }
    const attributes = photoFocusAttributes(url.split('/public/listings/')[1] ?? null, y)
    if (storedPhotoFocusY(attributes, url) !== y) { tally.bad++; continue }
    if (APPLY) tally.write += await db.$executeRaw`update "Listing" set "attributes" = ${attributes} where "id" = ${row.id} and "listingType" = 'teacher' and "attributes" is null and "images" = ${row.images}`
    else tally.write++
  }
  console.log(`${Object.keys(read).length} read, ${rows.length} teacher rows found; ${APPLY ? 'written' : 'to write'}: ${tally.write}, already set: ${tally.has}, photo changed: ${tally.changed}, refused: ${tally.bad}`)
}

main().catch((e) => { console.error(e); process.exitCode = 1 }).finally(() => db.$disconnect())

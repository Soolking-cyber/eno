#!/usr/bin/env node
/**
 * ⛔ THE vercel/next.js#98168 BACKPORT IS GONE (2026-12-20). Next 16.3.x let one dropped request wedge a `/_next/image`
 * variant until the server restarted (its mocked response carried the requester's dead socket), and this script backported
 * the upstream fix. Next 16.4.0-canary.26 shipped it and eno.vn is on 16.5, so the backport was deleted as its own note
 * asked. This script now REFUSES a Next older than 16.4, and the Dockerfile's runner stage still refuses an image whose
 * image-optimizer.js has the vulnerable shape (`socket: _req.socket, maximumResponseBody`). It runs at the start of
 * `npm run build`, so every build path (the box's Docker builder, CI's e2e job, a local build) applies what remains:
 *
 * ⛔ THE PATCH: EVERY PHOTO WAITS FOR A SCAN OF THE WHOLE IMAGE CACHE AFTER EACH RESTART. Next 16's
 * disk LRU learns its entries' sizes by READING EVERY CACHED IMAGE, one at a time (`initCacheEntries`), and
 * `get()` awaits that even for a hit. 28,000 images, then every `/_next/image` that reached the origin hung
 * and then released in the same instant, while pages kept answering: measured 2026-11-02 and 11-03, 8 and
 * 16 minutes after a swap, under the deploy's warm-up, with nginx answering 504 at 60 s (127 of them to 51
 * clients on 11-02). So: the scan stats instead of reading, in batches, and neither a hit nor a new photo
 * waits for it. The LRU catches up when the scan ends. Without the warm-up the scan took 10.5 s on a Mac.
 * This one has no upstream fix to compare with, so an unknown shape fails the build the same way.
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'

/** The first Next with vercel/next.js#98168 (16.4.0-canary.26). An older one would need the deleted backport again. */
export const FIXED_IN = [16, 4]

/** True when `version` (x.y.z…) is at least FIXED_IN. */
export function hasDroppedRequestFix(version) {
  const [maj, min] = String(version).split('.').map((n) => parseInt(n, 10))
  return maj > FIXED_IN[0] || (maj === FIXED_IN[0] && min >= FIXED_IN[1])
}

/** Written into the patched file; the Dockerfile's guard looks for it. Bump the suffix if the AFTER blocks change. */
export const SCAN_MARK = 'eno-patch: image cache scan v1'

export const SCAN_BEFORE = `    const entries = [];
    for (const cacheKey of cacheKeys){
        try {
            const { expireAt, buffer } = await readFromCacheDir(cacheDir, cacheKey);
            entries.push({
                key: cacheKey,
                size: buffer.byteLength,
                expireAt
            });
        } catch  {
        // Skip entries that can't be read from disk
        }
    }`

export const SCAN_AFTER = `    const entries = [];
    // ${SCAN_MARK} (scripts/patch-next-image-optimizer.mjs). Sizes only, 64 at a time: reading every
    // image one by one held every photo for minutes after a restart. A file with no size is skipped,
    // which is what reading it did: \`LRUCache.set()\` refuses a size of 0.
    for (let i = 0; i < cacheKeys.length; i += 64) {
        await Promise.all(cacheKeys.slice(i, i + 64).map(async (cacheKey)=>{
            try {
                const dir = (0, _path.join)(/* turbopackIgnore: true */ cacheDir, cacheKey);
                const file = (await _fs.promises.readdir(dir))[0];
                if (!file) return;
                const { size } = await _fs.promises.stat((0, _path.join)(/* turbopackIgnore: true */ dir, file));
                if (size > 0) entries.push({
                    key: cacheKey,
                    size,
                    expireAt: Number(file.split('.', 5)[1])
                });
            } catch  {
            // Skip entries that can't be read from disk
            }
        }));
    }`

export const HIT_BEFORE = `            const lru = await this.cacheDiskLRU;
            lru == null ? void 0 : lru.get(cacheKey);`

export const HIT_AFTER = `            // ${SCAN_MARK}: a hit never waits for the scan; the promotion lands when it is done.
            Promise.resolve(this.cacheDiskLRU).then((lru)=>lru == null ? void 0 : lru.get(cacheKey)).catch(()=>{});`

export const SET_BEFORE = `            const lru = await this.cacheDiskLRU;
            const success = lru == null ? void 0 : lru.set(cacheKey, value.buffer.byteLength);`

export const SET_AFTER = `            // ${SCAN_MARK}: nor does a new photo. Once the scan is done this is Next's own admission, unchanged.
            const size = value.buffer.byteLength;
            const lru = await Promise.race([this.cacheDiskLRU, null]);
            const success = lru ? lru.set(cacheKey, size) : size > 0;`

export const WRITE_BEFORE = `            await writeToCacheDir(this.cacheDir, cacheKey, value.extension, revalidate, expireAt, value.buffer, value.etag, value.upstreamEtag);`

export const WRITE_AFTER = `${WRITE_BEFORE}
            // ${SCAN_MARK}: written during the scan, the LRU hears of it when the scan ends, and one it refuses is deleted.
            // After the write, so the delete can never run ahead of the file.
            if (!lru) Promise.resolve(this.cacheDiskLRU).then((later)=>{
                if (later && later.set(cacheKey, size) === false) return deleteFromCacheDir(this.cacheDir, cacheKey);
            }).catch((err)=>_log.error(\`Failed to track image in cache \${cacheKey}\`, err));`

/**
 * ⛔ A STILL WEBP READ AS ANIMATED IS SENT UNRESIZED (2026-11-29, SEO Site Checkup "oversized images"). Up to Next 16.3,
 * next/dist/compiled/is-animated decided a WebP was animated if the four bytes "ANIM" occurred ANYWHERE in the file, and the
 * optimizer then returned the original for every width: measured on /c/rentals, a Saigon Cribs card asked for w=256 and got its
 * 1280x960 original. This script patched that check to read the VP8X header's animation flag (offset 20, bit 0x02).
 * Next 16.5 does exactly that itself (`webp_isAnimated`), so the patch is gone (2026-12-20). What stays is the CHECK: the build
 * fails if Next's own WebP test stops reading the VP8X flag, because the old bug would silently come back with it.
 */
export const ANIM_NATIVE = 'e.read(12,16)==="VP8X"&&(e.at(20)&2)!==0'

/** `native` when Next's WebP check reads the VP8X animation flag (once), `unknown` otherwise. Unknown fails the build. */
export function classifyAnim(source) {
  return source.split(ANIM_NATIVE).length === 2 ? 'native' : 'unknown'
}

/** Throws unless Next's own WebP check reads the VP8X animation flag. */
export function checkIsAnimated(source) {
  if (classifyAnim(source) !== 'native') {
    throw new Error("next/dist/compiled/is-animated: Next's WebP check no longer reads the VP8X animation flag. A still photo holding the bytes \"ANIM\" would be sent at full size again: re-read the module and restore a header check (this script's history has the 2026-11-29 patch).")
  }
}

/** `unpatched`, `patched`, or `unknown` when any block has moved. Unknown fails the build. */
export function classifyScan(source) {
  if (source.includes(SCAN_AFTER) && source.includes(HIT_AFTER) && source.includes(SET_AFTER) && source.includes(WRITE_AFTER)) return 'patched'
  if (source.split(SCAN_BEFORE).length === 2 && source.split(HIT_BEFORE).length === 2 && source.split(SET_BEFORE).length === 2 && source.split(WRITE_BEFORE).length === 2) return 'unpatched'
  return 'unknown'
}

/** Pure: returns the source with the cache scan patch, or throws when the file is not a shape this knows. */
export function patchImageOptimizer(source) {
  const scan = classifyScan(source)
  if (scan === 'unknown') {
    throw new Error('next/dist/server/image-optimizer.js: the image cache scan has a shape this patch does not know. Read initCacheEntries and ImageOptimizerCache.get again before changing it: a silent no-op holds every photo behind a full cache read after each restart.')
  }
  const out = scan === 'unpatched' ? source.replace(SCAN_BEFORE, () => SCAN_AFTER).replace(HIT_BEFORE, () => HIT_AFTER).replace(SET_BEFORE, () => SET_AFTER).replace(WRITE_BEFORE, () => WRITE_AFTER) : source
  if (classifyScan(out) !== 'patched') throw new Error('scan patch applied but the result does not classify as patched')
  return { scan, source: out }
}

// CLI: patch the installed copy in place. `--check` only reports, and fails unless both checks hold.
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const require = createRequire(import.meta.url)
  const file = require.resolve('next/dist/server/image-optimizer.js', { paths: [process.cwd()] })
  const { version } = require(require.resolve('next/package.json', { paths: [process.cwd()] }))
  const src = readFileSync(file, 'utf8')
  const check = process.argv.includes('--check')
  try {
    if (!hasDroppedRequestFix(version)) throw new Error(`next ${version} predates vercel/next.js#98168 (fixed in ${FIXED_IN.join('.')}): the backport this script carried until 2026-12-20 would be needed again`)
    const animFile = require.resolve('next/dist/compiled/is-animated/index.js', { paths: [process.cwd()] })
    const animSrc = readFileSync(animFile, 'utf8')
    if (check) {
      const scan = classifyScan(src)
      const anim = classifyAnim(animSrc)
      console.log(`next ${version}: cache scan ${scan}, webp ANIM check ${anim}`)
      process.exit(scan === 'patched' && anim === 'native' ? 0 : 1)
    }
    // Both checked before the file is written: a WebP check that moved leaves image-optimizer.js untouched too.
    const { source } = patchImageOptimizer(src)
    checkIsAnimated(animSrc)
    if (source !== src) writeFileSync(file, source)
    console.log(source !== src ? `next ${version}: patched image-optimizer.js (cache scan)` : `next ${version}: image-optimizer.js already patched`)
    console.log(`next ${version}: compiled/is-animated reads the WebP VP8X animation flag itself (no patch needed)`)
  } catch (e) {
    console.error(`✗ ${e.message}`)
    process.exit(1)
  }
}

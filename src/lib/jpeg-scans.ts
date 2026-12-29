// ⛔ EVERY PLACE THAT GIVES SHARP A PICTURE FROM OUTSIDE ASKS THIS FIRST (jpeg-scans.callers.test.ts lists them).
// Pure and without `server-only`: scripts import some of those modules.

/** A camera writes 1 or 3 scans, libjpeg's progressive files have 10 (18 at most, with four colours), and the encoders that
 *  try more keep about as many. */
const JPEG_MAX_SCANS = 100

/**
 * Whether a JPEG has more scans than any real photo. The decoder goes over the whole picture once for each, so the size in
 * the header and the bytes of the file do not say how long it takes; this reads the markers only, as libjpeg does (what
 * stands between two is skipped, nothing counts after the end). Any other format: false.
 */
export function hasTooManyScans(buf: Buffer): boolean {
  if (buf[0] !== 0xff || buf[1] !== 0xd8) return false
  let scans = 0
  let at = 2
  while (at < buf.length) {
    if (buf[at++] !== 0xff) continue // byte by byte: a call of indexOf for each marker is a hundred times slower on a file full of them
    while (buf[at] === 0xff) at++ // any number of them may stand before a marker
    const marker = buf[at++]
    if (marker === undefined || marker === 0xd9) return false // cut off, or the end of the picture
    // No marker, one without a length, or one below 0xc0: libjpeg skips those two bytes alone when it looks for a restart.
    if (marker < 0xc0 || (marker >= 0xd0 && marker <= 0xd8)) continue
    if (marker === 0xda && ++scans > JPEG_MAX_SCANS) return true
    if (at + 1 >= buf.length) return false
    at += buf.readUInt16BE(at)
  }
  return false
}

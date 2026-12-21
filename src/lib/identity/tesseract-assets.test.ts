import { describe, it, expect } from 'vitest'
import { readFileSync, existsSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { TESSERACT_ASSETS } from './mrz-ocr-tesseract'

/**
 * ⛔ THE SELF-HOSTED OCR FILES MUST BE THE INSTALLED PACKAGES' OWN. public/tesseract/<version>/ is copied by hand (PROVENANCE.md),
 * so a tesseract.js bump leaves the old worker and cores behind: the page then loads a new main thread against an old worker, and
 * since 7.0 the worker asks for `tesseract-core-relaxedsimd-lstm.wasm.js` on current Chrome, which 6.x never shipped (404, no
 * scan). This fails on any bump until the files are re-copied into a folder named for the new version.
 */
const ROOT = process.cwd()
const require = createRequire(join(ROOT, 'package.json'))
// Resolved the way tesseract.js itself resolves them, so a nested copy is the one compared.
const tessDir = dirname(require.resolve('tesseract.js/package.json'))
const coreDir = dirname(createRequire(join(tessDir, 'package.json')).resolve('tesseract.js-core/package.json'))
const version = JSON.parse(readFileSync(join(tessDir, 'package.json'), 'utf8')).version as string
const PUB = join(ROOT, 'public', TESSERACT_ASSETS)
const same = (a: string, b: string) => readFileSync(a).equals(readFileSync(b))

describe('self-hosted tesseract assets', () => {
  it('sit in a folder named for the installed tesseract.js version', () => {
    expect(TESSERACT_ASSETS).toBe(`/tesseract/${version}`)
  })

  it('the worker is the installed tesseract.js worker', () => {
    expect(same(join(PUB, 'worker.min.js'), join(tessDir, 'dist/worker.min.js'))).toBe(true)
  })

  // The adapter asks for the LSTM engine only (OEM.LSTM_ONLY): the worker picks the relaxed-SIMD or the SIMD `-lstm` core by
  // browser. The plain no-SIMD core is left out ON PURPOSE (PROVENANCE.md): such a browser types the MRZ by hand, as before.
  const cores = ['tesseract-core-simd-lstm.wasm.js', 'tesseract-core-relaxedsimd-lstm.wasm.js']
  it.each(cores)('%s is named by the worker, present, and the installed core', (core) => {
    expect(readFileSync(join(PUB, 'worker.min.js'), 'utf8')).toContain(`"/${core}"`)
    expect(existsSync(join(PUB, core))).toBe(true)
    expect(same(join(PUB, core), join(coreDir, core))).toBe(true)
  })
})

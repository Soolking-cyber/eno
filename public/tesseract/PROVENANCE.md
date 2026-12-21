# Self-hosted Tesseract assets (on-device passport MRZ OCR)

Served at `/tesseract/*` (the worker and its cores under `/tesseract/<tesseract.js version>/`, the language file at `/tesseract/`) for the stage-1 identity verification passport scan
(`src/lib/identity/mrz-ocr-tesseract.ts`). Self-hosted, NOT from a CDN, because the
site CSP is `connect-src 'self'` / `worker-src 'self' blob:` — a CDN would be blocked.

| file | source | version | license |
|---|---|---|---|
| `worker.min.js` | tesseract.js | 7.0.0 | Apache-2.0 |
| `tesseract-core-simd-lstm.wasm.js` | tesseract.js-core | 7.0.0 | Apache-2.0 |
| `tesseract-core-relaxedsimd-lstm.wasm.js` | tesseract.js-core | 7.0.0 | Apache-2.0 |
| `worker.min.js`, `tesseract-core-simd-lstm.wasm.js` at `/tesseract/` (the root) | tesseract.js 6.0.1 / tesseract.js-core 6.1.2 | 6.x | Apache-2.0 |
| `eng.traineddata` (UNCOMPRESSED — the adapter fetches the bare name with `gzip:false` to avoid a `.gz` double-decompress if a CDN sets `Content-Encoding: gzip`) | tessdata_fast 4.0.0 (tessdata.projectnaptha.com, gunzipped) | 4.0.0 fast | Apache-2.0 |

Integrity (verified byte-identical to the pinned npm packages before commit):
`worker.min.js` == `node_modules/tesseract.js/dist/worker.min.js`,
`tesseract-core-simd-lstm.wasm.js` and `tesseract-core-relaxedsimd-lstm.wasm.js` == `node_modules/tesseract.js-core/…`,
`eng.traineddata` sha256 = `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2`.

⛔ Since 7.0 the worker picks `tesseract-core-relaxedsimd-lstm.wasm.js` wherever the browser has relaxed SIMD (current Chrome)
and the plain SIMD file elsewhere, so BOTH must be here: a missing one is a 404 and no scan on that browser.
LSTM cores only (non-threaded — no SharedArrayBuffer/COOP-COEP needed). A browser
without WASM SIMD gets no core and the scan degrades to manual MRZ entry (the pre-existing
fallback). To refresh: copy worker.min.js and the two LSTM cores from `node_modules/tesseract.js*` into a NEW folder named for the
version, point `TESSERACT_ASSETS` (mrz-ocr-tesseract.ts) at it and delete the old folder (fixed names + a 4-hour browser cache:
reusing a folder pairs new and old files for hours). `src/lib/identity/tesseract-assets.test.ts` fails until this is done, and re-fetch the traineddata.

⏳ The 6.x worker and core at the ROOT stay for ONE release after 7.0.0 ships: a passport page opened before that deploy runs the old
bundle, which asks for them by those names. Delete them in the next tesseract-touching change (nothing current loads them).

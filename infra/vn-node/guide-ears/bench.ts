// How fast this machine listens: `bun /app/bench.ts DIR` reads DIR/<lang>.pcm (16 kHz mono PCM16) as the page would send it.
import { Ears, loadAll } from './ears'
import { PACK } from './packs'
const t0 = performance.now(); loadAll(); console.log(`packages loaded in ${Math.round(performance.now() - t0)} ms, ${Math.round(process.memoryUsage().rss / 1048576)} MB`)
for (const lang of Object.keys(PACK)) {
  const f = Bun.file(`${process.argv[2]}/${lang}.pcm`); if (!(await f.exists())) continue
  const raw = new Int16Array(await f.arrayBuffer()), all = new Int16Array(raw.length + 56000); all.set(raw, 5600)
  for (let k = 0; k < all.length; k++) all[k]! += (Math.random() - 0.5) * 120
  let last: any; const e = new Ears((o) => { last = o }, 2, [...new Set([lang, 'en', 'vi'])])
  // `late`: how long after its last frame arrives the answer goes out, on the page's own clock.
  let clock = 0, total = 0, worst = 0, k = 0
  for (; k < all.length; k += 1920) {
    const due = (k + 1920) / 16, t = performance.now(); e.hear(all.slice(k, k + 1920)); const d = performance.now() - t
    clock = Math.max(clock, due) + d; total += d; worst = Math.max(worst, d)
    if (last.tokens.at(-1)?.text === '<end>') break
  }
  console.log(`${lang}: ${Math.round((100 * total) / ((k + 1920) / 16))}% of real time, worst frame ${Math.round(worst)} ms, answer ${Math.round(clock - 350 - raw.length / 16)} ms after speech, "${last.tokens.slice(0, -1).map((t: any) => t.text).join('').trim()}"`)
  e.close()
}
process.exit(0)

// Extend the visible colour through transparent texels before subsampling.
// The alpha channel stays untouched. Otherwise AV1 blends blue with black
// around the silhouette and spends bits encoding the same edge twice.
export function bleed(input, width) {
  const data = input
  const n = width * width
  let active = new Uint8Array(n)
  for (let j = 0; j < n; j++) active[j] = Number(data[j * 4 + 3] > 7)
  for (let pass = 0; pass < 6; pass++) {
    const next = active.slice()
    for (let j = 0; j < n; j++) {
      if (active[j]) continue
      let r = 0, g = 0, b = 0, count = 0
      for (const i of [j - width, j - 1, j + 1, j + width]) {
        if (!active[i] || Math.abs(j % width - i % width) > 1) continue
        r += data[i * 4]
        g += data[i * 4 + 1]
        b += data[i * 4 + 2]
        count++
      }
      if (!count) continue
      next[j] = 1
      data[j * 4] = Math.round(r / count)
      data[j * 4 + 1] = Math.round(g / count)
      data[j * 4 + 2] = Math.round(b / count)
    }
    active = next
  }
  return data
}

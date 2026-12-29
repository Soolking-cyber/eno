// TinyASR's source and packages at one commit, each file checked against SHA256SUMS before anything reads it.
const COMMIT = '8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0', OUT = process.argv[2]!
for (const line of (await Bun.file(`${import.meta.dir}/SHA256SUMS`).text()).trim().split('\n')) {
  const [sum, path] = line.split(/\s+/) as [string, string]
  const r = await fetch(`https://raw.githubusercontent.com/dkaraush/tinyasr/${COMMIT}/${path}`)
  if (!r.ok) throw new Error(`${path}: ${r.status}`)
  const body = new Uint8Array(await r.arrayBuffer())
  if (new Bun.CryptoHasher('sha256').update(body).digest('hex') !== sum) throw new Error(`${path}: not the file that was read before use`)
  await Bun.write(`${OUT}/${path.replace(/\.gz$/, '')}`, path.endsWith('.gz') ? Bun.gunzipSync(body) : body)
}

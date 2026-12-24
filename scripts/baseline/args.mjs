/** `--name value` pairs and `--flag`; an unknown name stops the run instead of being ignored. */
export function args(defaults, argv = process.argv.slice(2)) {
  const out = { ...defaults, _: [] }
  for (let i = 0; i < argv.length; i++) {
    if (!argv[i].startsWith('--')) { out._.push(argv[i]); continue }
    const name = argv[i].slice(2)
    if (!Object.hasOwn(defaults, name)) throw new Error(`unknown option --${name}`)
    out[name] = typeof defaults[name] === 'boolean' ? true : argv[++i]
  }
  return out
}

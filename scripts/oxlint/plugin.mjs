/**
 * The two rules oxlint has no exact match for, run from ESLint's own code (oxlint JS plugins, alpha): `no-restricted-syntax`
 * (our selector bans) and eslint-plugin-react's `jsx-no-literals` (oxlint's native one also reports `{' '}`).
 * An `eslint-disable-next-line <rule>` comment names the ESLint rule, so it is honoured here.
 */
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const { builtinRules } = require('eslint/use-at-your-own-risk')
const react = createRequire(require.resolve('eslint-config-next'))('eslint-plugin-react')

// oxlint hands JSX text over undecoded, so `&nbsp;` is still an entity: ESLint sees a space there and trims it.
const nbspOnly = (node, allowed) => {
  const text = node?.type === 'JSXText' && node.value.includes('&nbsp;') ? node.value.replaceAll('&nbsp;', ' ').trim() : null
  return text !== null && (text === '' || allowed.includes(text))
}

const honourDisables = (rule, name) => ({
  ...rule,
  create(context) {
    const lines = context.sourceCode.lines
    // `/* eslint-disable rule */` … `/* eslint-enable rule */`: the lines between them.
    const blocks = []
    lines.forEach((text, i) => {
      const m = /\/\*\s*eslint-(disable|enable)(?![-\w])([^*]*)/.exec(text)
      const named = m?.[2].split('--')[0].trim() // empty = every rule
      if (!m || (named && !named.includes(name))) return
      if (m[1] === 'disable') blocks.push([i + 1, Infinity])
      else if (blocks.length) blocks.at(-1)[1] = i + 1
    })
    const off = (line) => {
      if (blocks.some(([from, to]) => line >= from && line <= to)) return true
      for (const [text, word] of [[lines[line - 2], 'eslint-disable-next-line'], [lines[line - 1], 'eslint-disable-line']]) {
        const at = text?.indexOf(word) ?? -1
        if (at >= 0 && text.slice(at).split('--')[0].includes(name)) return true
      }
      return false
    }
    const allowed = context.options?.[0]?.allowedStrings ?? []
    const wrapped = Object.create(context, {
      report: {
        value: (d) => {
          if (!nbspOnly(d.node, allowed) && !off((d.loc?.start ?? d.loc ?? d.node.loc.start).line)) context.report(d)
        },
      },
    })
    return rule.create(wrapped)
  },
})

const plugin = {
  meta: { name: 'eno' },
  rules: {
    'no-restricted-syntax': honourDisables(builtinRules.get('no-restricted-syntax'), 'no-restricted-syntax'),
    'jsx-no-literals': honourDisables(react.rules['jsx-no-literals'], 'react/jsx-no-literals'),
  },
}

export default plugin

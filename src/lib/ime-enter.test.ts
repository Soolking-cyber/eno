import { readFileSync, readdirSync, statSync } from 'node:fs'
import path from 'node:path'
import { describe, expect, it } from 'vitest'
import { isComposingEnter } from './ime-enter'

describe('isComposingEnter', () => {
  it('Chrome/Firefox: isComposing on the confirming Enter', () => {
    expect(isComposingEnter({ isComposing: true, keyCode: 229 })).toBe(true)
    expect(isComposingEnter({ nativeEvent: { isComposing: true, keyCode: 13 } })).toBe(true)
  })
  it('Safari (iPhone app too): isComposing already false, keyCode still 229', () => {
    expect(isComposingEnter({ nativeEvent: { isComposing: false, keyCode: 229 } })).toBe(true)
  })
  it('a plain Enter sends', () => {
    expect(isComposingEnter({ nativeEvent: { isComposing: false, keyCode: 13 } })).toBe(false)
  })
})

// Every check of the Enter key in the app (any quote style, any variable name, .ts or .tsx, one-line or multi-line
// handler) must ask isComposingEnter on the same line, or a Vietnamese (Telex/VNI), Japanese, Chinese or Korean
// user sends or picks on a half-typed word. Only the lines below are exempt, each for its reason.
const EXEMPT: Array<[file: string, reason: string]> = [
  ['components/ui/combobox.tsx', 'a read-only trigger: Enter opens the sheet, no text is typed in it'],
  ['components/ui/picker-sheet-kit.tsx', 'a button trigger: no text field'],
  ['components/teachers/closed-combobox.tsx', 'only keeps the list open; Base UI handles the Enter itself'],
]
describe('no Enter check skips the IME check', () => {
  const root = path.join(__dirname, '..')
  const files: string[] = []
  const walk = (d: string) => {
    for (const n of readdirSync(d)) {
      const p = path.join(d, n)
      if (statSync(p).isDirectory()) { if (n !== 'node_modules' && n !== 'generated') walk(p) }
      else if (/\.tsx?$/.test(n) && !/\.test\./.test(n) && n !== 'ime-enter.ts') files.push(p)
    }
  }
  walk(root)
  it('every key === "Enter" line guards with isComposingEnter, or is exempt with a reason', () => {
    const bad: string[] = []
    for (const f of files) {
      const rel = path.relative(root, f)
      if (EXEMPT.some(([x]) => x === rel)) continue
      readFileSync(f, 'utf8').split('\n').forEach((line, i) => {
        if (/key\s*===?\s*['"`]Enter['"`]/.test(line) && !line.includes('isComposingEnter(')) bad.push(`${rel}:${i + 1}`)
      })
    }
    expect(bad).toEqual([])
  })
  it('the "Enter returns early" form guards on its next line (chat composer)', () => {
    const s = readFileSync(path.join(root, 'components/marketplace/chat-composer.tsx'), 'utf8')
    expect(s).toMatch(/if \(e\.key !== 'Enter'\) return\n\s*if \(composingRef\.current \|\| isComposingEnter\(e\)\) return/)
  })
})

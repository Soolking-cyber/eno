import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { MASCOT_VOICE } from '@/lib/classroom/voices'
import { SPOKEN_LANGUAGES } from '@/lib/concierge/i18n'
import { SPOKEN_LINES } from './mascot-spoken'
import { MASCOT_CLIPS } from './mascot-voice'

describe('the mascot\'s clips — else run scripts/mascot-voice-clips.mjs', () => {
  it('say today\'s words in the mascot\'s voice', () => {
    expect(JSON.parse(readFileSync('public/avatar/voice/manifest.json', 'utf8'))).toEqual({ voice: MASCOT_VOICE.soniox, lines: SPOKEN_LINES })
  })
  it('one per line in every language the guide speaks, stamped with its own bytes', () => {
    expect(Object.keys(MASCOT_CLIPS).sort()).toEqual([...SPOKEN_LANGUAGES].sort())
    for (const lang of SPOKEN_LANGUAGES) {
      expect(Object.keys(MASCOT_CLIPS[lang]!)).toEqual(Object.keys(SPOKEN_LINES[lang]))
      for (const [line, url] of Object.entries(MASCOT_CLIPS[lang]!)) {
        const [file, stamp] = url.split('?v=')
        expect(file).toBe(`/avatar/voice/${line}-${lang}.mp3`)
        const bytes = readFileSync(`public${file}`)
        expect(stamp).toBe(createHash('sha256').update(bytes).digest('hex').slice(0, 8))
        expect(bytes.length).toBeGreaterThan(5_000)
        expect(bytes.length).toBeLessThan(120_000)
      }
    }
  })
})

import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { HOME_ABOUT } from './home-about'

/**
 * ⛔ EVERY PLACE THAT SAYS WHAT eno.vn COSTS SAYS THE SAME THING (A04, 2026-12-15). The help answer still promised "no paid boosts"
 * and 5 days' notice after the Regulations began to set partner fees (Art. 8), paid ads (Art. 14) and a 20-day notice. The
 * Regulations are the source; this reads them and fails when an answer contradicts them.
 */
const read = (p: string) => readFileSync(p, 'utf8')
const regulations = read('src/app/[lang]/regulations/page.tsx')
const help = (JSON.parse(read('scripts/help-center-seed.json')) as { slugHint: string; body: string; bodyVi: string }[]).find((p) => p.slugHint === 'is-eno-free-fees')!
const home = HOME_ABOUT.flatMap((s) => [...s.open, ...s.more.flat()])

const ANSWERS: [string, string][] = [
  ['the help answer, English', help.body],
  ['the help answer, Vietnamese', help.bodyVi],
  ['the home page, English', home.map((t) => t.en).join(' ')],
  ['the home page, Vietnamese', home.map((t) => t.vi).join(' ')],
  ['pricing.md', read('src/lib/pricing-md.ts')],
  ['llms.txt', read('src/lib/llms-txt.ts')],
  ['the about page', read('src/app/[lang]/about/page.tsx')],
  ['the Vietnamese "post for free" page', read('src/app/[lang]/dang-tin-ban-hang-mien-phi/page.tsx')],
]

describe('the fee answers agree with the Regulations', () => {
  it('the Regulations still say what the answers repeat', () => {
    for (const clause of ['are currently free', 'Partner service fees.', 'at least 20 days before they apply', 'ít nhất 20 ngày trước ngày áp dụng', 'listings a shop pays to promote', 'No one can pay to raise a listing’s ranking score']) expect(regulations, clause).toContain(clause)
  })
  it.each(ANSWERS)('%s denies no paid service the Regulations allow', (_name, text) => {
    expect(text).not.toMatch(/no paid boosts|no featured slots|no paid (placement|position)s?|không vị trí trả tiền|không có vị trí nổi bật trả tiền|không có đường nào (để )?trả tiền/i)
  })
  it('the "is my listing pushed down if I don\'t pay?" answer does not say no while a labelled ad can sit above it', () => {
    const page = read('src/app/[lang]/dang-tin-ban-hang-mien-phi/page.tsx')
    const answer = page.slice(page.indexOf('có bị đẩy xuống dưới không?')).match(/a: '([^']*)'/)![1]
    expect(answer).not.toMatch(/^Không\b/)
    expect(answer).toContain('“Quảng cáo”')
    expect(answer).not.toContain('`')
  })
  it('the help answer names each paid service, and the Regulations\' notice period', () => {
    for (const p of ['eno.vn/regulations', 'eno.vn/advertising-policy', 'eno.vn/safety']) { expect(help.body).toContain(p); expect(help.bodyVi).toContain(p) }
    expect(help.body).toContain('at least 20 days before they apply')
    expect(help.bodyVi).toContain('ít nhất 20 ngày trước khi áp dụng')
    expect(`${help.body} ${help.bodyVi}`).not.toMatch(/\b5 (days|ngày)\b/)
  })
})

import { describe, expect, it } from 'vitest'
import { cardTitle, dropEmployerTail, rowTitle } from './card-title'

// Hub question 81 (owner-approved 2026-12-25): a job's title does not repeat its employer in another language, and has no pictures.
const job = { lang: 'en', sellerId: 'x', categorySlug: 'jobs', listingType: 'job' }

describe('a translated title', () => {
  const stored = 'Igcse ESL Teacher - Full Time (After Tet Holiday) — Trường Nguyễn Siêu'
  const title = 'IGCSE ESL Teacher - Full Time (After Tet Holiday) — Nguyen Sieu School'
  it('loses its own employer tail when the stored title ends in the employer', () => {
    expect(cardTitle({ ...job, title, storedTitle: stored, employer: 'Trường Nguyễn Siêu' })).toBe('IGCSE ESL Teacher - Full Time (After Tet Holiday)')
  })
  it('keeps every word when the stored title names no employer, or the parts do not line up', () => {
    expect(dropEmployerTail('Teacher needed — part time', 'ILA', 'Cần giáo viên — bán thời gian')).toBe('Teacher needed — part time')
    expect(dropEmployerTail('Maths teacher at ILA', 'ILA', 'Giáo viên Toán — ILA')).toBe('Maths teacher at ILA')
    expect(dropEmployerTail(title, 'Trường Nguyễn Siêu')).toBe(title)
  })
  it('keeps every word when the translation put the employer first, or shares no word with it', () => {
    expect(dropEmployerTail('Nguyen Sieu School — Maths Teacher', 'Trường Nguyễn Siêu', 'Giáo viên Toán — Trường Nguyễn Siêu')).toBe('Nguyen Sieu School — Maths Teacher')
    expect(dropEmployerTail('Maths Teacher — International School', 'Trường Quốc tế', 'Giáo viên Toán — Trường Quốc tế')).toBe('Maths Teacher — International School')
  })
  it('never cuts down to fewer than two words', () => {
    expect(dropEmployerTail('Teacher — ILA School', 'Trường ILA', 'Giáo viên — Trường ILA')).toBe('Teacher — ILA School')
  })
})

describe('pictures in a job title', () => {
  it('go, with what joins them', () => {
    expect(rowTitle({ ...job, title: '🔥 Now Hiring ESL Teachers In Ho Chi Minh, Viet Nam! 🏙️💫' })).toBe('Now Hiring ESL Teachers In Ho Chi Minh, Viet Nam')
    expect(rowTitle({ ...job, title: 'Teacher for kids 👩🏽‍🏫' })).toBe('Teacher for kids')
  })
  it('a long run of them costs nothing (each toned picture used to double the time)', () => {
    for (const run of ['👍🏻', '👍🏻 ', '👩🏽\u200D🏫', '\u{1F3FB}', '🔥   ']) {
      const t0 = performance.now()
      rowTitle({ ...job, title: `a ${run.repeat(400)}x` })
      expect(performance.now() - t0, run).toBeLessThan(500)
    }
  })
  it('leave ™, digits and flags, and titles that are not jobs', () => {
    expect(rowTitle({ ...job, title: 'Montessori™ teacher 🇬🇧 2 posts' })).toBe('Montessori™ teacher 🇬🇧 2 posts')
    const england = '\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}'
    expect(rowTitle({ ...job, title: `${england} teacher wanted` })).toBe(`${england} teacher wanted`)
    expect(rowTitle({ ...job, title: 'Teacher wanted 👩‍♀️' })).toBe('Teacher wanted')
    for (const t of ['Receptionist, 5⭐ hotel', 'Chef at a 5🌟 resort', 'Driver Hanoi ↔ HCMC', '🔟 teachers needed', 'Teacher 🏳️‍🌈']) expect(rowTitle({ ...job, title: t })).toBe(t)
    expect(rowTitle({ ...job, title: '🔥 Senior .NET trainer 🎉, apply now 🏙️💫' })).toBe('Senior .NET trainer 🎉, apply now')
    expect(rowTitle({ ...job, title: '🔥🔥' })).toBe('🔥🔥')
    expect(rowTitle({ ...job, categorySlug: 'electronics', listingType: 'sell', title: 'Phone 🔥 cheap' })).toBe('Phone 🔥 cheap')
  })
})

import { describe, expect, it, vi } from 'vitest'

/** `listing.teacher` for the native app: what the profile page prints, and nothing it does not. */
const mark = vi.hoisted(() => ({ shown: async (): Promise<boolean> => true }))
vi.mock('./identity-mark', () => ({ identityMarkShownOnCard: () => mark.shown() }))
const { appTeacherListing, appTeacherProfile } = await import('./app-profile')
const { COVER_CONSENT_VERSION } = await import('./cover')
type Row = Parameters<typeof appTeacherProfile>[0]

const row = (over: object = {}) => ({
  fullName: 'Anna Lee', headline: 'IELTS teacher', bio: 'I teach.', photoUrl: 'https://x/p.jpg', videoUrl: 'https://x/v.mp4', nationality: 'ZA',
  languages: ['French'], availableFrom: new Date('2027-01-15T00:00:00Z'), jobTypes: ['online', 'fulltime'], ageGroups: ['kids'], subjects: ['ielts', 'other-language'], teachLanguages: ['Korean'],
  experience: [{ role: 'Teacher', employer: 'School', city: 'Hanoi', from: '2023-03', to: '', salary: 'SECRET-SALARY' }],
  degreeLevel: 'bachelor', degreeMajor: 'Arts', degreeInstitution: null, degreeYear: 2012, certificates: [{ type: 'tefl', hours: 120, provider: '', year: null, fileUrl: 'SECRET-FILE' }, { type: '' }],
  expectedSalaryM: 42, updatedAt: new Date(0), livesIn: 'city', currentCity: 'ha-noi', currentDistrictKey: '', currentProvince: '', teachAreas: ['online', 'ha-noi'], englishLevel: 'native', experienceBand: '3-5-years',
  coverOpen: false, coverSlots: ['mon-am'], coverRateVnd: 500_000, coverConfirmedAt: new Date('2026-12-21T03:00:00Z'), coverConsentVersion: COVER_CONSENT_VERSION,
  videoOnRequest: false, private: { videoPath: 'SECRET-PATH' }, hideFromSearch: true, profileId: 'SECRET-ID', identityMarkOn: true, identityMarkWithdrawnAt: null, listing: { identityMarkNotice: 'SECRET-NOTICE' }, ...over,
}) as unknown as Row
const of = (over: object = {}) => appTeacherProfile(row(over), { images: ['https://x/first.jpg'], video: null })

describe('appTeacherListing', () => {
  it('⛔ carries no field of the row the page does not print: a video since kept private, the map point, stored tokens', async () => {
    const stored = { id: 'L1', listingType: 'teacher', title: 'Anna Lee', video: 'SECRET-VIDEO', lat: 21.0123, lng: 105.8, location: 'SECRET', city: 'SECRET', attributes: { a: 'SECRET' }, district: 'SECRET', description: 'SECRET', images: ['SECRET'], affiliateUrl: 'SECRET', seller: { id: 's', name: 'Anna Lee', phone: 'SECRET', responseRate: 'SECRET' } }
    const l = appTeacherListing(stored as never, await appTeacherProfile(row({ videoOnRequest: true, videoUrl: null }), { images: ['https://x/first.jpg'], video: 'SECRET-VIDEO' }))
    expect(JSON.stringify(l)).not.toContain('SECRET')
    expect(l).not.toHaveProperty('lat')
    expect(l.teacher).toMatchObject({ videoUrl: null, videoOnRequest: true })
  })
})

describe('appTeacherProfile', () => {
  it('a broken stored row is left out, not a crash', async () => {
    expect(await of({ experience: [null, 'x'], certificates: [null, 3] })).toMatchObject({ experience: [], certificates: [] })
  })
  it('names things in both languages, as the page does', async () => {
    const t = await of()
    expect(t.nationality).toEqual({ en: 'South Africa', vi: 'Nam Phi' })
    expect(t.livesIn).toEqual({ kind: 'place', place: { en: 'Hanoi', vi: 'Hà Nội' } })
    expect(t.subjects.map((s) => s.en)).toEqual(['IELTS', 'Korean'])
    expect(t.jobTypes).toHaveLength(1)
    expect(t.availableFrom).toBe('2027-01-15')
    expect(t.certificates).toEqual([{ type: { en: 'TEFL', vi: 'TEFL' }, hours: 120, provider: null, year: null }])
    expect(t.experience).toEqual([{ role: 'Teacher', employer: 'School', city: 'Hanoi', from: '2023-03', to: null }])
  })
  it('⛔ lets nothing private out: no account id, private-video path, mark inputs, search choice or stray stored key', async () => {
    const said = JSON.stringify(await of({ videoOnRequest: true }))
    expect(said).not.toContain('SECRET')
    expect(said).not.toMatch(/profileId|hideFromSearch|identityMark|videoPath/)
  })
  it('⛔ a video kept private is never played, only said to be there', async () => {
    expect(await of()).toMatchObject({ videoUrl: 'https://x/v.mp4', videoOnRequest: false })
    expect(await of({ videoOnRequest: true })).toMatchObject({ videoUrl: null, videoOnRequest: true })
    expect(await of({ videoOnRequest: true, private: null })).toMatchObject({ videoUrl: null, videoOnRequest: false })
  })
  it('⛔ cover lessons only while switched on, under today’s notice', async () => {
    expect((await of()).cover).toBeNull()
    expect((await of({ coverOpen: true, coverConsentVersion: 'old' })).cover).toBeNull()
    expect((await of({ coverOpen: true })).cover).toMatchObject({ slots: ['mon-am'], rateVnd: 500_000, confirmedAt: '2026-12-21T03:00:00.000Z' })
  })
  it('⛔ the identity mark fails closed', async () => {
    mark.shown = async () => { throw new Error('db') }
    expect((await of()).identityVerified).toBe(false)
  })
})

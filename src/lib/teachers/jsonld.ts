/**
 * Structured data for a teacher profile page (2026-09-30): a ProfilePage whose mainEntity is a
 * Person. ⛔ NEVER Product/Offer — a person is not a product, and Google treats that markup as
 * misrepresentation (the same rule the PDP applies to jobs). ⛔ No contact data: telephone, email
 * and the CV stay behind the teacher's "Share" tap, so they are never in the page at all.
 */
export type TeacherLdInput = {
  url: string
  fullName: string
  headline: string
  photoUrl: string | null
  nationality: string
  /** languages the teacher speaks and teaches, readable names (English first when they teach in it) */
  languages: string[]
  /**
   * Where the teacher LIVES, in English — the city, or the province for "somewhere else in Vietnam"
   * (src/lib/teachers/profile-view.ts homeLocationName). ⛔ null for a teacher abroad or unanswered (teacher
   * onboarding redesign, 2026-10-08): homeLocation is then LEFT OUT — it used to print `${cityLabel}, Vietnam`
   * whatever the city, so a teacher abroad read ", Vietnam" or the old Hồ Chí Minh fallback.
   */
  homeLocation: string | null
  degreeLevel: string | null
  degreeMajor: string | null
  degreeInstitution: string | null
  certificates: { type: string; provider: string }[]
  /**
   * The profile page's `dateCreated` — its LISTING's createdAt (SEO plan P1 item 14, 2026-10-20): the page IS the listing,
   * made by the save that first published the profile (publish.ts, in the transaction that writes the profile). An
   * invalid date is left out rather than thrown on.
   */
  createdAt: Date | string
  updatedAt: Date
}

const DEGREE_NAMES: Record<string, string> = {
  phd: 'Doctoral degree', master: "Master's degree", bachelor: "Bachelor's degree", associate: 'Associate degree',
}

/** The two certificate answers that are no acronym: the stored code ("OTHER-CERT") is not a name. */
const CERT_NAMES: ReadonlyMap<string, string> = new Map([['other-cert', 'Teaching certificate'], ['teaching-license', 'Teaching licence']])

export function teacherProfileLd(t: TeacherLdInput) {
  const credentials = [
    ...(t.degreeLevel && DEGREE_NAMES[t.degreeLevel]
      ? [{ '@type': 'EducationalOccupationalCredential', credentialCategory: 'degree', name: [DEGREE_NAMES[t.degreeLevel], t.degreeMajor].filter(Boolean).join(', ') }]
      : []),
    ...t.certificates.filter((c) => c.type).map((c) => ({
      '@type': 'EducationalOccupationalCredential',
      credentialCategory: 'certificate',
      name: CERT_NAMES.get(c.type) ?? c.type.toUpperCase(),
      ...(c.provider ? { recognizedBy: { '@type': 'Organization', name: c.provider } } : {}),
    })),
  ]
  return {
    '@context': 'https://schema.org/',
    '@type': 'ProfilePage',
    url: t.url,
    ...(Number.isFinite(new Date(t.createdAt).getTime()) ? { dateCreated: new Date(t.createdAt).toISOString() } : {}),
    dateModified: t.updatedAt.toISOString(),
    mainEntity: {
      '@type': 'Person',
      name: t.fullName,
      description: t.headline,
      jobTitle: 'Teacher',
      ...(t.photoUrl ? { image: t.photoUrl } : {}),
      ...(t.nationality ? { nationality: { '@type': 'Country', name: t.nationality } } : {}),
      ...(t.languages.length ? { knowsLanguage: t.languages } : {}),
      // ⚠️ No addressRegion: a city chip is sometimes a town (Nha Trang is in Khánh Hoà, Phú Quốc in An Giang), and a
      // wrong region is worse than none. The country is the one field that holds for every teacher it is printed for.
      ...(t.homeLocation ? { homeLocation: { '@type': 'Place', name: `${t.homeLocation}, Vietnam`, address: { '@type': 'PostalAddress', addressCountry: 'VN' } } } : {}),
      ...(t.degreeInstitution ? { alumniOf: { '@type': 'CollegeOrUniversity', name: t.degreeInstitution } } : {}),
      ...(credentials.length ? { hasCredential: credentials } : {}),
    },
  }
}

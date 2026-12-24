import 'server-only'
import { CATEGORY_BY_SLUG } from '@/lib/taxonomy'
import { storedLanguageLabel } from '@/components/teachers/language-list'
import { TEACHERS_CATEGORY_SLUG } from './constants'
import { countryName } from './countries'
import { COVER_CONSENT_VERSION, coverAreaLabel } from './cover'
import { identityMarkShownOnCard } from './identity-mark'
import type { TeacherPageRow } from './page-row'
import { coverReachOf, placeLabel } from './places'
import { TEACHER_OPTIONS } from './profile'
import { availableStart, livesInLine, publicSituation, teachAreaRows } from './profile-view'
import { teacherPublicVideo } from './search-floor'
import type { SerializedListing } from '@/lib/types'

/**
 * A TEACHER'S PUBLIC PROFILE FOR THE NATIVE APP (GET /api/listings/[id] → `listing.teacher`, 2026-12-24): what the profile page
 * prints (teacher-profile-view.tsx), as data, so the app draws the page itself.
 * ⛔ NOTHING THE PAGE DOES NOT PRINT. No phone, email, CV, Zalo or private-video path; not why a mark is hidden, nor that a
 * profile keeps out of search engines. Each rule below is the view's own, through the same helper: change them together.
 * Names of places, subjects and the like come in both languages: the app picks, and place names are never machine-translated.
 */
export type AppWords = { en: string; vi: string }
type Opt = { value: string; label: string; labelVi?: string }
type Experience = { role?: unknown; employer?: unknown; city?: unknown; from?: unknown; to?: unknown }
type Certificate = { type?: unknown; hours?: unknown; provider?: unknown; year?: unknown }

const both = (f: (lang: 'en' | 'vi') => string): AppWords => ({ en: f('en'), vi: f('vi') })
const option = (opts: readonly Opt[], value: string): AppWords => {
  const o = opts.find((x) => x.value === value)
  return { en: o?.label ?? value, vi: o?.labelVi ?? o?.label ?? value }
}
const said = (v: unknown): string | null => (typeof v === 'string' && v.trim() ? v : null)
/** Stored JSON's rows, whatever else stands in it: a broken element is no row, never a crash. */
const rows = <T,>(v: unknown): T[] => (Array.isArray(v) ? v : []).filter((x) => !!x && typeof x === 'object') as T[]
const figure = (v: unknown): number | null => (typeof v === 'number' && v > 0 ? v : null)

export async function appTeacherProfile(row: TeacherPageRow, listing: { images: string[]; video: string | null }) {
  const situation = publicSituation(row)
  const en = livesInLine(situation, 'en')
  const vi = livesInLine(situation, 'vi')
  const areas = teachAreaRows(situation)
  const place = (key: string) => both((lang) => placeLabel(key, lang))
  const language = (stored: string) => both((lang) => storedLanguageLabel(stored, lang))
  const taught = row.teachLanguages ?? []
  const coverAreas = coverReachOf(situation)
  const slots = row.coverSlots ?? []
  const degrees = CATEGORY_BY_SLUG[TEACHERS_CATEGORY_SLUG]?.facets.find((f) => f.key === 'degree')?.options ?? []
  // Fails closed, as on the page: a read that throws shows no mark.
  const identityVerified = await identityMarkShownOnCard({
    profileId: row.profileId, fullName: row.fullName, identityMarkOn: row.identityMarkOn, identityMarkWithdrawnAt: row.identityMarkWithdrawnAt,
  }, row.listing?.identityMarkNotice ?? null, new Date()).catch(() => false)
  return {
    fullName: row.fullName,
    photoUrl: row.photoUrl ?? listing.images[0] ?? null,
    headline: row.headline,
    bio: row.bio || null,
    nationality: row.nationality ? both((lang) => countryName(row.nationality!, lang)) : null,
    englishLevel: row.englishLevel ?? null,
    experienceBand: row.experienceBand ?? null,
    livesIn: en?.kind === 'place' && vi?.kind === 'place' ? { kind: 'place' as const, place: { en: en.place, vi: vi.place } } : en?.kind === 'abroad' ? en : null,
    identityVerified,
    videoUrl: teacherPublicVideo(row, listing.video),
    videoOnRequest: row.videoOnRequest === true && !!row.private?.videoPath,
    subjects: (row.subjects ?? []).flatMap((s) => (s === 'other-language' && taught.length ? taught.map(language) : [option(TEACHER_OPTIONS.subject, s)])),
    ageGroups: (row.ageGroups ?? []).map((s) => option(TEACHER_OPTIONS.ageGroup, s)),
    // Online is a place since 2026-10-08: an old row's 'online' job type is not printed as a job.
    jobTypes: (row.jobTypes ?? []).filter((j) => TEACHER_OPTIONS.jobType.some((o) => o.value === j)).map((j) => option(TEACHER_OPTIONS.jobType, j)),
    canTeachIn: areas.canTeachIn.map(place),
    wouldMoveTo: areas.wouldMoveTo.map(place),
    availableFrom: availableStart(row.availableFrom),
    expectedSalaryM: figure(row.expectedSalaryM),
    languages: (row.languages ?? []).map(language),
    // ⛔ Only while switched on, complete, and consented to under TODAY'S notice.
    cover: row.coverOpen && row.coverConsentVersion === COVER_CONSENT_VERSION && slots.length > 0 && coverAreas.length > 0 && row.coverRateVnd != null
      ? { slots, areas: coverAreas.map((a) => both((lang) => coverAreaLabel(a, lang))), rateVnd: row.coverRateVnd, confirmedAt: row.coverConfirmedAt?.toISOString() ?? null }
      : null,
    // Stored JSON: field by field, so a key the page does not print can never ride along.
    experience: rows<Experience>(row.experience).map((x) => ({
      role: said(x.role) ?? '', employer: said(x.employer) ?? '', city: said(x.city), from: said(x.from), to: said(x.to),
    })),
    degree: row.degreeLevel
      ? { level: option(degrees, row.degreeLevel), major: said(row.degreeMajor), institution: said(row.degreeInstitution), year: figure(row.degreeYear) }
      : null,
    certificates: rows<Certificate>(row.certificates).flatMap((c) => (said(c.type)
      ? [{ type: option(TEACHER_OPTIONS.cert, c.type as string), hours: figure(c.hours), provider: said(c.provider), year: figure(c.year) }]
      : [])),
  }
}

/**
 * The listing around the profile, key by key. ⛔ NEVER `{ ...serialized }`: the row holds what the page leaves out — a video the
 * teacher has since kept private (`video`), the place as stored and its map point (the profile's `livesIn` is the public one), the stored tokens (`attributes`) — and a key added to
 * serializeListing later would follow.
 */
export function appTeacherListing(l: SerializedListing, teacher: Awaited<ReturnType<typeof appTeacherProfile>>) {
  return {
    id: l.id, listingType: l.listingType, status: l.status, title: l.title, titleVi: null, description: '', descriptionVi: null,
    price: l.price, priceUnit: l.priceUnit, currency: l.currency, negotiable: false, prevPrice: null,
    location: null, city: null, condition: null, year: null, mileageKm: null, postedAt: l.postedAt,
    images: teacher.photoUrl ? [teacher.photoUrl] : [], video: null, attributes: null, category: l.category, sellerId: l.sellerId,
    seller: {
      id: l.seller.id, name: l.seller.name, avatarUrl: l.seller.avatarUrl, avatarColor: l.seller.avatarColor, trustScore: l.seller.trustScore,
      isBusiness: l.seller.isBusiness, unrated: l.seller.unrated, responseTime: null,
    },
    teacher,
  }
}

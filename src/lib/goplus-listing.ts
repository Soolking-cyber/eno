/**
 * GoPlus (goplus.com.vn) → eno PARTNER LISTINGS: the PURE half.
 *
 * Owner, 2026-10-19: "remove all apartments and fetch all apartments from https://goplus.com.vn/ once a week for
 * availability they will become our strategic partner for property rental sector" — then "create goplus account
 * contact@goplus.com.vn … users should message that account to ask for availability", "import all available info about
 * apartments and display properly like managment fee electricity rate car access etc", "also fetch videos".
 *
 * Everything here is a function of its arguments — no fetch, no DB, no sharp — so it is unit tested
 * (goplus-listing.test.ts) and scripts/import-goplus.ts stays an I/O shell around it.
 *
 * ─── WHAT IS DIFFERENT FROM EVERY OTHER PROPERTY IMPORTER ────────────────────────────────────────
 * ⛔ THESE ARE NOT REFERENCE LISTINGS. Nhà Tốt, Muaban, Batdongsan… rows belong to an OWNERLESS import storefront and
 * carry an `affiliateUrl` (the PDP then shows an outbound button, never a chat). GoPlus is a PARTNER with its own eno
 * ACCOUNT (scripts/register-partner-seller.mjs goplus): its rows belong to that OWNED storefront and carry NO
 * affiliateUrl — POST /api/conversations answers 409 `reference_listing` for any row with one — so a renter MESSAGES
 * GoPlus on eno about a room, which is the whole point. Consequences, each deliberate:
 *  · the daily age sweep (scripts/expire-rentals.ts) and expire-apartment-rentals.ts act only on ownerless import
 *    sellers with an affiliateUrl, so they NEVER touch these rows: availability is this importer's own job — a room
 *    GoPlus stops listing as vacant ("Trống"), or last edited more than GOPLUS_MAX_AGE_DAYS ago (goplusAge, owner
 *    2026-12-01), is expired here, daily since that day (planGoplusExpiry);
 *  · the seller is NOT pinned by a fixed id (it is minted at registration): it is resolved by its Handle (`goplus`)
 *    AND the owning Profile's email — both, or nothing is written (goplusSellerRefusal);
 *  · GoPlus is NOT in src/lib/import-sellers.ts — that list is the ownerless import storefronts, and every operator
 *    script that acts on "all imports" (hide-imageless, rank recompute, the sweep) must keep its hands off a partner's
 *    own shop;
 *  · and, being an OWNED storefront, it is NOT outside the seller identity gate the way an ownerless import is: every
 *    create and revival asks it (goplusPublishGate), and a refusal writes the room held, never public.
 *
 * ⛔ PERSONAL / CONTACT DATA NEVER LEAVES stageGoplusRoom. Every room carries GoPlus's hotline, Zalo link and email
 * (`contact`, `saleContact`) — eno's contact path for these rows is the chat, and an official partner shares no
 * phone number (set-official-partner.mjs). Both stagers are WHITELISTS: a field is copied only if it is named below.
 *
 * ⚠️ MEASURED 2026-10-19 (all 2,669 rooms, 819 buildings, read through the public JSON API the site itself uses):
 * HCMC only; status "Trống" (vacant) 2,648 · "Đã thuê" (let) 21; types Duplex 1,272 · Studio 1,158 · 1PN 133 · 2PN 73 ·
 * 3PN 4 · Penhouse 4 · Kiot 7 · MB 1 · none 5 (+ typos: "Studio ", "Studiô", "StudioStudio", "Diplex", "duplex");
 * fees: electricity (đ/kWh) 2,652 · service 2,525 · water per person 2,472 / per m³ 152 · parking (đ/vehicle/month)
 * 1,283; 23 amenity keys; 768 rooms with a video (773 MP4s, 19–35 s sampled, median 5.9 MB); photos 0–34 a room
 * (171 rooms under 3); every photo and video on goplus.com.vn itself; every photo carries GoPlus's own watermark.
 * ⚠️ "HCMC ONLY" IS HISTORY (2026-11-12): by then GoPlus listed 5,812 rooms and 1,586 buildings, and the weekly import's
 * own by-district line placed vacant rooms in Cần Thơ (Ninh Kiều, Cái Răng), Hà Nội (Tây Hồ, Cầu Giấy, Hoàng Mai, Nam Từ
 * Liêm…), Đà Nẵng (Hải Châu, Ngũ Hành Sơn…), Biên Hòa, Cao Lãnh and Long Xuyên — every one stored in Hồ Chí Minh until
 * the city came from GoPlus's own `region` (goplusCity).
 */
import { createHash } from 'node:crypto'
import { buildSearchText, fold } from './fold'
import { facetsFor, listingMoneyFor } from './taxonomy'
import { PublishBlockedError, assertCleanTexts, minPhotosFor } from './publish-guard'
import { dropNearDuplicates, type ImageSizeFloor, type PhotoOutcome } from './import-photo-check'
import { buildFacetTokens, facetValues } from './facet-tokens'
import { districtOf } from './honeycomb-listing'
import { NHATOT_CITIES, nhatotCoords, nhatotStreetName } from './nhatot-listing'
import { haversineKm } from './geo'
import { deriveVerification, type VerificationRow } from './compliance/derive-verification'
import { decideBeforeStatus, decideOwned, type SellerPublishDecision } from './compliance/seller-publish-decision'
import { ELECTRICITY_ESTIMATED, plausibleFee } from './rental-facts'
import { VN_PROVINCES, type AreaGeo } from './vn-areas'

/** Ho Chi Minh City's centre (District 1) and the radius a GoPlus building's point must fall within — see toListing. */
const HCMC_CENTRE = { lat: 10.7769, lng: 106.7009 }
const HCMC_RADIUS_KM = 100
/**
 * Old Ho Chi Minh City's districts — the only ones goplusDistrict canonicalises — all lie within ~57 km of District 1 (Củ
 * Chi's north-west edge; Cần Giờ's coast ~47 km). A building point farther than this beside one of their NAMES is another
 * province's namesake — Đồng Nai's Tân Phú (~97 km), Vĩnh Long's Bình Tân (~124 km) — never HCMC (goplusCity).
 */
const HCMC_DISTRICT_KM = 70

// ─── the source ─────────────────────────────────────────────────────────────────────────────────

export const GOPLUS_ORIGIN = 'https://goplus.com.vn'
/** Every room, vacant AND let, newest first; `?page=N&limit=M` (the server caps `limit` at 200 — measured). */
export const GOPLUS_ROOMS_API = `${GOPLUS_ORIGIN}/api/public/apartments`
/** Every building ("project") in one answer — district, ward, street and the building's map point. */
export const GOPLUS_PROJECTS_API = `${GOPLUS_ORIGIN}/api/public/projects`
export const GOPLUS_PAGE_MAX = 200
/** The robots.txt product token; the full User-Agent names eno and where to find it. */
export const GOPLUS_UA_TOKEN = 'eno-goplus-import'
export const GOPLUS_UA = `${GOPLUS_UA_TOKEN}/1.0 (+https://eno.vn)`

/**
 * ⛔ THE STOREFRONT IS RESOLVED BY BOTH — the handle alone could be re-claimed by someone else's storefront, and the
 * email alone says nothing about which storefront. scripts/register-partner-seller.mjs creates exactly this pair.
 */
export const GOPLUS_HANDLE = 'goplus'
export const GOPLUS_EMAIL = 'contact@goplus.com.vn'

/** Same category and subcategory as every other apartment (taxonomy.ts): rentals › apartment-rental. */
export const GOPLUS_CATEGORY_SLUG = 'rentals'
export const GOPLUS_SUBCAT = 'apartment-rental'
/**
 * GoPlus's shopfronts and shop floors (Kiot, MB — mặt bằng) — rentals › office-rental, the taxonomy's commercial space
 * ("Mặt bằng"). Owner, 2026-10-29: "import all their inventory" → asked about the 11 commercial units: "Yes, as
 * commercial rentals". The importer owns rows under EITHER subcategory (GOPLUS_SUBCATS), never anything else.
 */
export const GOPLUS_COMMERCIAL_SUBCAT = 'office-rental'
export const GOPLUS_SUBCATS: readonly string[] = [GOPLUS_SUBCAT, GOPLUS_COMMERCIAL_SUBCAT]

/** GoPlus's own page for one room — `/phong/<id>` answers 301 to the room's slug page (measured 2026-10-29). */
export function goplusRoomPageUrl(externalId: unknown): string | null {
  const id = goplusRoomIdOf(externalId)
  return id ? `https://goplus.com.vn/phong/${id}` : null
}
/** 'VND/month' — the app decides a rent's unit (nhatot-listing.ts NHATOT_PRICE_UNIT says why). */
export const GOPLUS_PRICE_UNIT = listingMoneyFor({ categorySlug: GOPLUS_CATEGORY_SLUG, listingType: 'rent' }).priceUnit
/** The rentals publish floor: 3 DISTINCT photos — the bar a person's own post has to clear (publish-guard). */
export const GOPLUS_MIN_PHOTOS = minPhotosFor(GOPLUS_CATEGORY_SLUG)
/** Photos kept per room. GoPlus sends up to 34 (median 7); ten covers every room's real gallery but the outliers. */
export const GOPLUS_MAX_PHOTOS_DEFAULT = 10
/** GoPlus serves 1280x960 originals; the floor only refuses a thumbnail or a sliver (Nhà Tốt's rule). */
export const GOPLUS_PHOTO_FLOOR: ImageSizeFloor = { minShortEdge: 300 }
/**
 * The folder inside the `listings` bucket. ⛔ NOT `affiliate/m/`: that folder is what overlayMarkFromUrl()
 * (image-mark-url.ts) draws eno's mark over, and these photos already carry GoPlus's own — the owner chose to copy them
 * without a second mark on 2026-10-19. The host stores them with `mark: 'none'` (host-product-image.ts).
 */
export const GOPLUS_PHOTO_PREFIX = 'partner/goplus'
/** The project-wide upload ceiling (core/media.ts VIDEO_MAX_BYTES — a script cannot import that server-only file). */
export const GOPLUS_VIDEO_MAX_BYTES = 50 * 1024 * 1024
/** A listing video is one clip of at most 60 s (schema.prisma Listing.video; the post wizard's own gate). */
export const GOPLUS_VIDEO_MAX_SECONDS = 60
/** A monthly rent outside this is a typo or a sale price, never a room (measured: 1.4 M – 25 M). */
export const GOPLUS_PRICE_MIN = 1_000_000
export const GOPLUS_PRICE_MAX = 200_000_000
/**
 * ⚠️ A SIZE THAT CONTRADICTS THE ROOM IS NOT PUBLISHED (owner, 2026-10-29: "many apartments have wron area like 3 bedroom 20
 * meter square" → "Hide size + tell GoPlus"). Measured that day: GoPlus's OWN page says "Cho thuê 2PN 20m²" — their data
 * entry, copied faithfully — and 58 of their 2PN/3PN/penthouse rooms sit under 35 m². Two or more bedrooms, or a penthouse,
 * under this floor → the room is published with no size, like a "1820 m²" typo (GOPLUS_AREA_MAX below).
 */
export const GOPLUS_MULTI_ROOM_MIN_AREA = 30
/** The Size facet's own range (taxonomy.ts areaM2: 0–500) — a "1820 m²" room is a typo, published as no size. */
export const GOPLUS_AREA_MAX = 500

// ─── staging (the whitelists) ───────────────────────────────────────────────────────────────────

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v)
/** One line: every run of whitespace (newlines included) is one space, so no source value can forge a fact line. */
const s = (v: unknown): string | null => {
  const t = typeof v === 'string' ? v.normalize('NFC').replace(/\s+/g, ' ').trim() : ''
  return t ? t : null
}
const n = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const strs = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [])

/** A GoPlus room id: a 24-hex Mongo ObjectId (every one of the 2,669, measured). Anything else is not staged. */
const ROOM_ID = /^[a-f0-9]{24}$/
const PROJECT_ID = /^PRJ-[a-f0-9]{20}$/

export type GoplusFee = { id: 'electric' | 'water' | 'service' | 'parking'; price: number; unit: string | null }
/** The room, as staged: the public row minus every contact field. See the header. */
export type GoplusRoom = {
  id: string
  /** GoPlus's own room code ("002", "A201") — a door label, used only to tell the building's rooms apart in a log. */
  code: string | null
  area: number | null
  maxTenants: number | null
  deposit: number | null
  /** "1" = Trống (vacant), "2" = Đã thuê (let). */
  statusId: string | null
  statusTitle: string | null
  availableDate: string | null
  floor: string | null
  type: string | null
  ward: string | null
  street: string | null
  price: { base: number | null; electric: number | null; water: number | null; waterUnit: string | null; service: number | null }
  fees: GoplusFee[]
  amenityKeys: string[]
  /** Free-text extras typed by GoPlus staff ("Máy giặt riêng") — screened ONE BY ONE before any is published. */
  amenities: string[]
  negotiable: boolean
  projectId: string | null
  updatedAt: string | null
  images: string[]
  videos: string[]
}
export type GoplusProject = {
  projectId: string
  /** GoPlus's own province for the building ("Thành phố Hồ Chí Minh", "Thành phố Cần Thơ") — the room's city (goplusCity). */
  region: string | null
  district: string | null
  ward: string | null
  street: string | null
  geo: { lat: number; lng: number; approx: boolean } | null
  /**
   * The BUILDING's own amenity keys — what GoPlus's room page lists under "Tiện ích chung của toà" (the building's shared
   * amenities) beside the room's own. ⚠️ Only the per-building DETAIL endpoint (/api/public/projects/<id>) carries the
   * full list (`amenityKeys`); the list endpoint carries a 4-key preview (`feats`). Missing them lost "No live-in
   * landlord", "Car access" and "No curfew" on ~31% of rooms (field QA, 2026-10-20).
   */
  amenityKeys: string[]
  /** true when `amenityKeys` is the detail endpoint's full list; false = the list's 4-key preview (or nothing). */
  amenitiesComplete: boolean
  roomCount: number | null
}

const FEE_IDS = new Set<GoplusFee['id']>(['electric', 'water', 'service', 'parking'])

/** WHITELIST a raw room. Null when it has no usable id. ⛔ `contact`, `saleContact` (hotline, Zalo, email) never copied. */
export function stageGoplusRoom(raw: unknown): GoplusRoom | null {
  if (!isObj(raw)) return null
  const id = typeof raw.id === 'string' ? raw.id : typeof raw._id === 'string' ? raw._id : null
  if (!id || !ROOM_ID.test(id)) return null
  const status = isObj(raw.status) ? raw.status : {}
  const price = isObj(raw.price) ? raw.price : {}
  const fees: GoplusFee[] = []
  for (const f of Array.isArray(raw.fees) ? raw.fees : []) {
    if (!isObj(f) || typeof f.id !== 'string' || !FEE_IDS.has(f.id as GoplusFee['id'])) continue
    const p = n(f.price)
    if (p === null) continue
    fees.push({ id: f.id as GoplusFee['id'], price: p, unit: s(f.unit) })
  }
  const projectId = typeof raw.projectId === 'string' && PROJECT_ID.test(raw.projectId) ? raw.projectId : null
  return {
    id,
    code: s(raw.code),
    area: n(raw.area),
    maxTenants: n(raw.maxTenants),
    deposit: n(raw.deposit),
    statusId: typeof status.id === 'string' || typeof status.id === 'number' ? String(status.id) : null,
    statusTitle: s(status.title),
    availableDate: goplusCalendarDay(raw.availableDate),
    floor: isObj(raw.floor) ? s(raw.floor.name) : null,
    type: isObj(raw.type) ? s(raw.type.name) : null,
    ward: s(raw.ward),
    street: s(raw.street),
    price: { base: n(price.base), electric: n(price.electric), water: n(price.water), waterUnit: s(price.waterUnit), service: n(price.service) },
    fees,
    amenityKeys: strs(raw.amenityKeys),
    amenities: strs(raw.amenities).map((a) => s(a)).filter((a): a is string => a !== null),
    negotiable: raw.negotiable === true,
    projectId,
    updatedAt: typeof raw.updatedAt === 'string' && Number.isFinite(Date.parse(raw.updatedAt)) ? raw.updatedAt : null,
    images: strs(raw.images),
    videos: strs(raw.videos),
  }
}

/** WHITELIST a raw building. ⛔ Its `contact` is never copied either. */
export function stageGoplusProject(raw: unknown): GoplusProject | null {
  if (!isObj(raw) || typeof raw.projectId !== 'string' || !PROJECT_ID.test(raw.projectId)) return null
  const g = isObj(raw.geo) ? raw.geo : null
  const lat = g ? n(g.lat) : null, lng = g ? n(g.lng) : null
  const keys = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string' && /^[a-z_]{2,30}$/.test(x)) : null)
  const full = keys(raw.amenityKeys)
  const roomCount = n(raw.roomCount)
  return {
    projectId: raw.projectId,
    region: s(raw.region),
    district: s(raw.district),
    ward: s(raw.ward),
    street: s(raw.street),
    geo: lat !== null && lng !== null ? { lat, lng, approx: g?.approx === true } : null,
    // The detail endpoint's `amenityKeys` is the building's whole list; the list endpoint's `feats` only a preview.
    amenityKeys: full ?? keys(raw.feats) ?? [],
    // Complete only when EVERY entry was a key we read (a reviewer's catch): an array of objects or renamed keys is a
    // changed shape, never "this building has no amenities".
    amenitiesComplete: full !== null && Array.isArray(raw.amenityKeys) && full.length === raw.amenityKeys.length,
    roomCount: roomCount !== null && Number.isInteger(roomCount) && roomCount >= 0 ? roomCount : null,
  }
}

/**
 * The building's amenities a room may show as its own. ⛔ ONLY THE BUILDING-WIDE ONES, unless the building is this one
 * room: "no live-in landlord", "no curfew", "car alley", "pets", a lift, a fingerprint lock, parking, security, wifi,
 * a shared washer, a drying yard are facts of the BUILDING (GoPlus shows them on every room's page) — but a building
 * listing "private bathroom" or "air conditioning" does not make it true of every room, so room-kind keys stay the
 * room's own list (a building of ONE room passes all of them: it IS the room).
 */
export const GOPLUS_BUILDING_WIDE_KEYS: ReadonlySet<string> = new Set([
  'no_landlord', 'free_hours', 'car_alley', 'pet', 'elevator', 'fingerprint', 'parking', 'ev_parking', 'security', 'wifi',
  'washer', 'drying_yard',
])
export function goplusBuildingAmenityKeys(project: Pick<GoplusProject, 'amenityKeys' | 'roomCount'> | null): string[] {
  if (!project) return []
  return project.roomCount === 1 ? [...project.amenityKeys] : project.amenityKeys.filter((k) => GOPLUS_BUILDING_WIDE_KEYS.has(k))
}

/**
 * An EXISTING row's amenity tokens on a run whose building list was only the preview (amenitiesPartial): the room's own
 * amenities as read now, plus the BUILDING-WIDE ones the row already holds — never the stored list whole (a room's own
 * change still lands) and never a building-wide amenity dropped because one request failed (reviewers' catch, 2026-10-20).
 * In taxonomy order, so a partial week writes the same string a full week would.
 */
export function goplusPartialTokens(mapped: string | null, stored: string | null): string | null {
  const wide = new Set([...GOPLUS_BUILDING_WIDE_KEYS].map((k) => GOPLUS_AMENITY_VALUES[k]).filter(Boolean))
  const keep = new Set([...facetValues(mapped, 'amenities'), ...facetValues(stored, 'amenities').filter((v) => wide.has(v))])
  return buildFacetTokens({ amenities: amenityOptions().map((o) => o.value).filter((v) => keep.has(v)) })
}

export const goplusExternalId = (roomId: string) => `goplus:${roomId}`

/**
 * A move-in date as a real Vietnamese calendar day, or null. GoPlus sends a plain `YYYY-MM-DD` (all 612 dated rooms,
 * 2026-10-19); a full timestamp is read as the day it is IN VIETNAM (Mongo stores local midnight as 17:00Z the day
 * before), and a day that does not exist (2026-02-31) is null — never rolled into the next month (reviewers' catches).
 */
export function goplusCalendarDay(raw: unknown): string | null {
  if (typeof raw !== 'string') return null
  const s = raw.trim()
  const day = /^\d{4}-\d{2}-\d{2}$/.test(s) ? s
    : /^\d{4}-\d{2}-\d{2}T/.test(s) && !Number.isNaN(Date.parse(s)) ? new Date(Date.parse(s) + 7 * 3_600_000).toISOString().slice(0, 10)
    : null
  if (!day) return null
  const t = Date.parse(`${day}T00:00:00Z`)
  return !Number.isNaN(t) && new Date(t).toISOString().slice(0, 10) === day ? day : null
}
/** The room id back out of a stored externalId ('goplus:<24 hex>'), or null. */
export function goplusRoomIdOf(externalId: unknown): string | null {
  const m = typeof externalId === 'string' ? /^goplus:([a-f0-9]{24})$/.exec(externalId) : null
  return m ? m[1] : null
}

/** A GoPlus photo: on goplus.com.vn's own image folder, a plain file name, a raster extension. Anything else is dropped. */
export const isGoplusImageUrl = (u: unknown): u is string =>
  typeof u === 'string' && /^https:\/\/goplus\.com\.vn\/images\/img\/[A-Za-z0-9_-]{8,80}\.(?:webp|jpe?g|png)$/i.test(u)
/** A GoPlus video: the same host's video folder, MP4 or MOV only (the duration check reads ISO-BMFF; WebM is not). */
export const isGoplusVideoUrl = (u: unknown): u is string =>
  typeof u === 'string' && /^https:\/\/goplus\.com\.vn\/images\/video\/[A-Za-z0-9_-]{8,80}\.(?:mp4|mov)$/i.test(u)

// ─── the room's facts ───────────────────────────────────────────────────────────────────────────

/** "1" is GoPlus's id for "Trống" (vacant) — the ONLY status that is published. */
export const GOPLUS_VACANT_STATUS = '1'

export type GoplusUnit = 'studio' | 'duplex' | 'penthouse' | '1br' | '2br' | '3br' | 'room' | 'commercial' | 'unknown'
/**
 * GoPlus's unit type, typos folded ("Studiô", "StudioStudio", "Diplex", "Penhouse"). A room with no type is a plain
 * "Phòng" (the five measured are titled "403 - Phòng", "G01 - Phòng"). Kiot and MB (mặt bằng — a shop floor) are
 * COMMERCIAL premises, never an apartment: filed as commercial space (GOPLUS_COMMERCIAL_SUBCAT, owner 2026-10-29). An
 * unseen type is 'unknown' and dropped rather than guessed.
 */
export function goplusUnit(type: string | null): GoplusUnit {
  if (!type) return 'room'
  const t = fold(type).replace(/[^a-z0-9]/g, '')
  if (!t) return 'room'
  if (t.startsWith('studio')) return 'studio'
  if (t === 'duplex' || t === 'diplex' || t === 'duplec') return 'duplex'
  if (t === 'penthouse' || t === 'penhouse') return 'penthouse'
  const pn = /^([123])pn$/.exec(t)
  if (pn) return `${pn[1]}br` as GoplusUnit
  if (t === 'kiot' || t === 'kiosk' || t === 'mb' || t === 'matbang' || t === 'mbkd') return 'commercial'
  if (t === 'phong') return 'room'
  return 'unknown'
}
const UNIT_LABEL: Record<Exclude<GoplusUnit, 'unknown'>, { vi: string; en: string; aptType: string | null; bedrooms: string | null }> = {
  // ⚠️ A STUDIO AND A DUPLEX COUNT AS ONE BEDROOM, as every other source lists them (taxonomy.ts aptType: "STUDIO LIVES
  // HERE, not as bedrooms=0") — the Studio/Duplex distinction is `aptType`, so the 1-bedroom chip still finds them.
  studio: { vi: 'Studio', en: 'Studio', aptType: 'studio', bedrooms: '1' },
  duplex: { vi: 'Duplex', en: 'Duplex', aptType: 'duplex', bedrooms: '1' },
  penthouse: { vi: 'Penthouse', en: 'Penthouse', aptType: 'penthouse', bedrooms: null },
  // GoPlus lets serviced flats in small buildings ("căn hộ dịch vụ") — the taxonomy's "Serviced / mini".
  '1br': { vi: 'Căn hộ 1 phòng ngủ', en: '1-bedroom apartment', aptType: 'serviced', bedrooms: '1' },
  '2br': { vi: 'Căn hộ 2 phòng ngủ', en: '2-bedroom apartment', aptType: 'serviced', bedrooms: '2' },
  '3br': { vi: 'Căn hộ 3 phòng ngủ', en: '3-bedroom apartment', aptType: 'serviced', bedrooms: '3' },
  room: { vi: 'Phòng', en: 'Room', aptType: null, bedrooms: null },
  commercial: { vi: 'Mặt bằng', en: 'Commercial space', aptType: null, bedrooms: null },
}

/**
 * Whether a GoPlus room's title NAMES its `aptType`, BY CONSTRUCTION — never a text search (page.tsx's ⛔ "no row goes because
 * the title contains its value" stands for every other page). mapGoplusRoom writes the title as "<unit label>[ <area> m²] ·
 * <ward, district>" (titleVi the same from the Vietnamese label), and for a studio, a duplex and a penthouse that label IS the
 * facet value the row stores ('studio' ↔ "Studio", in both languages). True only when the stored type is one of those three
 * and the given title is still exactly that shape — its whole first run is that label, then " · " or the area. A serviced
 * flat ("1-bedroom apartment" over aptType 'serviced') never matches: its title does not say "Serviced / mini".
 * Read by the rental sheet's phone Details (owner-approved 2026-11-15 (build 7), cook r07 "rental"), which is not drawn when
 * this is its only row.
 */
export function goplusTitleNamesAptType(aptType: unknown, title: string | null | undefined): boolean {
  const unit = (Object.keys(UNIT_LABEL) as (keyof typeof UNIT_LABEL)[]).find((u) => (u === 'studio' || u === 'duplex' || u === 'penthouse') && UNIT_LABEL[u].aptType === aptType)
  if (!unit || typeof title !== 'string') return false
  const { en, vi } = UNIT_LABEL[unit]
  return [en, vi].some((label) => title.startsWith(`${label} · `) || new RegExp(`^${label} \\d+(\\.\\d)? m² · `).test(title))
}

/**
 * The floor as the `floor` attribute stores it: '0' = ground floor, 'mezzanine', or the floor number as typed ('1' =
 * "Tầng 1", the first floor ABOVE the ground — GoPlus lists "Tầng Trệt" separately). 56 spellings measured
 * ("Tầng Trệt ", "Tầngg Trệt", "Tầng G`", "Tret", "lững", "Tầngv 4", "03"…). A number over 40 is a room number typed
 * into the floor field ("402"), never a floor of a mini building: null, like anything unreadable.
 */
export function goplusFloor(raw: string | null): string | null {
  if (!raw) return null
  const tokens = fold(raw).replace(/[^a-z0-9]+/g, ' ').trim().split(' ').filter(Boolean)
  while (tokens.length && /^(?:tang|tangg|tangv|lau)$/.test(tokens[0])) tokens.shift()
  const v = tokens.join(' ')
  if (!v) return null
  if (/^(?:tret|g|ground)$/.test(v)) return '0'
  if (/^(?:lung|l)$/.test(v)) return 'mezzanine'
  const num = /^0*(\d{1,2})$/.exec(v)
  if (num) {
    const k = Number(num[1])
    return k === 0 ? '0' : k <= 40 ? String(k) : null
  }
  return null
}

export type GoplusFees = { electricity: number | null; water: number | null; waterUnit: 'person' | 'm3' | null; service: number | null; parking: number | null }
/**
 * The building's running costs. `fees[]` (with units) wins; `price.*` (no parking, no unit but water's) is the
 * fallback. ⛔ A ZERO IS NOT PUBLISHED: "0 đ/kWh" would read as free electricity, and a missing number is more often
 * "not entered" than "free" — none of the 2,669 rooms carried one, so this costs nothing measured today.
 */
export function goplusFees(room: Pick<GoplusRoom, 'fees' | 'price'>): GoplusFees {
  const pos = (v: number | null | undefined): number | null => (typeof v === 'number' && Number.isFinite(v) && v > 0 ? Math.round(v) : null)
  const fee = (id: GoplusFee['id']) => room.fees.find((f) => f.id === id) ?? null
  const water = fee('water')
  const unitOf = (u: string | null): 'person' | 'm3' | null => {
    const f = fold(u ?? '')
    if (f === 'nguoi' || f === 'person' || f === 'nguoi/thang') return 'person'
    if (f === 'm3' || f === 'm³' || f === 'khoi') return 'm3'
    return null
  }
  // ⚠️ THE UNIT COMES FROM WHERE THE PRICE CAME FROM (a reviewer's catch, 2026-10-19): a fees[] water line with a unit we
  // cannot read must not borrow the price block's unit — "28,000 đ per person" for a per-m³ rate would be a wrong basis.
  const waterFromFees = pos(water?.price)
  const waterPrice = waterFromFees ?? pos(room.price.water)
  return {
    // `pos(a) ?? pos(b)`, never `pos(a ?? b)`: a fees[] line priced 0 must not hide the price block's real figure.
    electricity: pos(fee('electric')?.price) ?? pos(room.price.electric),
    water: waterPrice,
    waterUnit: waterPrice === null ? null : waterFromFees !== null ? unitOf(water!.unit) : unitOf(room.price.waterUnit),
    service: pos(fee('service')?.price) ?? pos(room.price.service),
    parking: pos(fee('parking')?.price),
  }
}

/**
 * GoPlus's typical electricity rate, đ/kWh: the median AND the mode of the 2,757 plausible rates (measured 2026-10-20 —
 * 4,000 ×1,442 · 3,800 ×783 · 3,500 ×322 · 3,900 ×128). goplusElectricityGuess reads a mistyped rate as the candidate
 * nearest it.
 */
export const GOPLUS_ELECTRICITY_TYPICAL = 4_000
/**
 * ⛔ HOW FAR A GUESS MAY LAND FROM GOPLUS_ELECTRICITY_TYPICAL: 2× either way, 2,000 … 8,000 đ/kWh (a reviewer's catch,
 * 2026-10-20). Every plausible rate GoPlus states is 3,100 … 5,000 (all 2,757, measured that day), so a reading beyond
 * 2× is no reading: a bare "10", "100" or "1,000,000" printed "≈ 10,000 đ / kWh" — the page's ceiling, 2.5× the typical
 * rate — decided by nothing but its count of zeros. Such a rate is dropped, as before the guess existed.
 */
export const GOPLUS_ELECTRICITY_GUESS_MAX_OFF = 2

/**
 * ⚠️ AN IMPOSSIBLE ELECTRICITY RATE IS READ AS ITS CLOSEST PLAUSIBLE TYPO, NOT DROPPED (owner, 2026-10-20: "fix error
 * electricity prices with closest guess"). 30 rooms state a rate no tariff has — 44,000 · 400,000 · 3,800,000 · 3,900,000
 * · 4,000,000 · 40,000 · 33,800 · 400 đ/kWh (measured 2026-10-20) — and the plausibility test (rental-facts.ts plausibleFee)
 * used to drop all of them. Each is a slip of the keys on a real rate: zeros added or lost (3,800,000 → 3,800; 400 →
 * 4,000) or one key struck twice (44,000 → 4,000; 33,800 → 3,800). So the candidates are exactly those two slips undone:
 * the figure times 10^k (k = −6…3, whole numbers only), and the figure with ONE digit deleted that REPEATS the digit
 * before it. ⚠️ ONLY A REPEATED DIGIT (a reviewer's catch, 2026-10-20): deleting any digit read 43,000 — 4,300 with a
 * zero added, a live GoPlus rate on 11 rooms — as 4,000, and 150,000 as 10,000: a significant digit lost, because the
 * result sat nearer 4,000. The plausible candidates compete, and the one nearest GOPLUS_ELECTRICITY_TYPICAL on a log
 * scale wins (|ln(c / typical)| — "how many times off", so 2,000 and 8,000 are equally far from 4,000); a tie goes to the
 * smaller figure (none is reachable from these two slips — a deleted-digit candidate keeps the figure's first digit, so
 * it sits on the same side of 4,000 as the ÷10^k one; the rule only keeps the answer off the Set's order). A winner more
 * than GOPLUS_ELECTRICITY_GUESS_MAX_OFF times off, or no plausible candidate → null, and no rate is stored. A plausible
 * figure is itself, `estimated: false`.
 * ⛔ A GUESS IS NEVER STATED AS FACT: the mapper stores the guessed figure a second time, as `electricityEstimated`, and
 * the page prints the rate as "≈ 4,000 đ / kWh estimate" while the two agree (rental-facts.ts ELECTRICITY_ESTIMATED).
 */
export function goplusElectricityGuess(v: number | null | undefined): { value: number; estimated: boolean } | null {
  if (typeof v !== 'number' || !Number.isFinite(v) || v <= 0) return null
  const plausible = (c: number) => plausibleFee('electricityPrice', String(c))
  const stated = plausible(v)
  if (stated !== null) return { value: stated, estimated: false }
  const candidates = new Set<number>()
  // Divided for k < 0, never multiplied by 10^k: 380,000,000 × 10^-5 is 3,800.0000000000005 in floating point (not whole,
  // so the candidate would be lost); 380,000,000 / 10^5 is exactly 3,800.
  for (let k = -6; k <= 3; k++) {
    const c = k < 0 ? v / 10 ** -k : v * 10 ** k
    if (Number.isInteger(c)) candidates.add(c)
  }
  // One key struck twice, undone: a digit equal to the one before it is deleted — so never the first digit, never a
  // leading zero (a doubled 0 is the ÷10 above). A digit with no twin is a real digit of the rate and is never dropped.
  const digits = String(v)
  if (/^\d+$/.test(digits)) {
    for (let i = 1; i < digits.length; i++) if (digits[i] === digits[i - 1]) candidates.add(Number(digits.slice(0, i) + digits.slice(i + 1)))
  }
  // |ln(c / typical)|, ordered by the ratio ≥ 1 itself: the same order, and a true tie stays a tie — 5,000 and 3,200 are
  // both exactly 1.25 off, while Math.log puts ln 1.25 and |ln 0.8| two ulps apart (measured), deciding by rounding noise.
  const off = (c: number) => (c >= GOPLUS_ELECTRICITY_TYPICAL ? c / GOPLUS_ELECTRICITY_TYPICAL : GOPLUS_ELECTRICITY_TYPICAL / c)
  let best: number | null = null
  for (const c of candidates) {
    if (plausible(c) === null) continue
    if (best === null || off(c) < off(best) || (off(c) === off(best) && c < best)) best = c
  }
  return best === null || off(best) > GOPLUS_ELECTRICITY_GUESS_MAX_OFF ? null : { value: best, estimated: true }
}

/**
 * GoPlus amenity key → eno's `amenities` facet VALUE (kebab-case — facet-tokens.ts SAFE_VALUE). The values are storage:
 * `balcony` and `pets` keep the spelling the taxonomy already had. `furnished` is not here — it is the `furnishing`
 * attribute ('fully'), a facet of its own.
 * ⛔ NO LABELS HERE. What an amenity is CALLED, and in what order a room's amenities are listed, is the taxonomy's — the
 * `amenities` facet of rentals › apartment-rental (src/lib/taxonomy.ts), which the filter chips and the PDP read too.
 * A second wording here once said "Car-accessible alley" beside the chip's "Car access" (UI review, 2026-10-19).
 */
export const GOPLUS_AMENITY_VALUES: Readonly<Record<string, string>> = {
  no_landlord: 'no-landlord', free_hours: 'free-hours', car_alley: 'car-alley', pet: 'pets', window: 'window',
  balcony: 'balcony', private_wc: 'private-wc', elevator: 'elevator', fingerprint: 'fingerprint-lock', mezzanine: 'mezzanine',
  aircon: 'aircon', water_heater: 'water-heater', kitchen: 'kitchen', fridge: 'fridge', washer: 'washer',
  drying_yard: 'drying-yard', bed: 'bed', wardrobe: 'wardrobe', parking: 'parking', ev_parking: 'ev-parking',
  security: 'security', wifi: 'wifi',
}
/** The taxonomy's `amenities` options for an apartment — value, English and Vietnamese label — in chip order. */
export function amenityOptions(): ReadonlyArray<{ value: string; label: string; labelVi: string }> {
  return facetsFor(GOPLUS_CATEGORY_SLUG, GOPLUS_SUBCAT).find((f) => f.key === 'amenities')?.options ?? []
}
export type GoplusAmenity = { value: string; en: string; vi: string }

/**
 * The room's amenities in the TAXONOMY's order and wording, deduped; `furnished` reported apart. A key this file does not
 * map — or one mapped to a value the taxonomy does not offer — is `unknown`: counted and reported, never published, so a
 * token can never exist that no chip can find.
 */
export function goplusAmenities(keys: readonly string[]): { list: GoplusAmenity[]; furnished: boolean; unknown: string[] } {
  const options = amenityOptions()
  const offered = new Set(options.map((o) => o.value))
  const want = new Set<string>()
  const unknown: string[] = []
  for (const k of new Set(keys)) {
    if (k === 'furnished') continue
    const v = GOPLUS_AMENITY_VALUES[k]
    if (v && offered.has(v)) want.add(v)
    else unknown.push(k)
  }
  return {
    list: options.filter((o) => want.has(o.value)).map((o) => ({ value: o.value, en: o.label, vi: o.labelVi })),
    furnished: keys.includes('furnished'),
    unknown,
  }
}

/**
 * The free-text extras worth publishing (812 rooms carry some: "Máy giặt riêng", "Bàn ăn,Giường, Máy giặt"). Staff
 * type several into one field, so each is split on , ; + | first. Kept: ≤ 60 characters, NO DIGIT (a digit is a
 * surcharge — "bếp từ,máy giặt riêng +500k" — or worse, never an amenity), not a repeat of a structured amenity, and
 * passing the publish screen ON ITS OWN — one bad item is left out, it never costs the room (assertCleanTexts on the
 * whole description would drop the row). At most 8.
 */
export const GOPLUS_EXTRA_MAX = 8
export function goplusExtras(items: readonly string[], structured: readonly { vi: string }[]): string[] {
  const seen = new Set(structured.map((a) => fold(a.vi)))
  const out: string[] = []
  // ⚠️ A SEGMENT THAT CARRIES A NUMBER IS DROPPED WHOLE, BEFORE '+' SPLITS IT (a reviewer's catch, 2026-10-19):
  // "máy giặt riêng +500k" is a surcharge, and splitting first published "Máy giặt riêng" as included.
  const segments = items.flatMap((i) => i.split(/[,;|]/)).filter((seg) => !/\p{N}/u.test(seg))
  for (const raw of segments.flatMap((seg) => seg.split('+'))) {
    const t = raw.replace(/\s+/g, ' ').trim()
    if (!t || t.length > 60) continue
    const k = fold(t)
    if (seen.has(k)) continue
    try { assertCleanTexts([t]) } catch (e) { if (e instanceof PublishBlockedError) continue; throw e }
    seen.add(k)
    out.push(t.charAt(0).toUpperCase() + t.slice(1))
    if (out.length >= GOPLUS_EXTRA_MAX) break
  }
  return out
}

/** Strips Vietnamese marks for an English place name, keeping case: "Trung Mỹ Tây" → "Trung My Tay". */
export function unaccent(v: string): string {
  return v.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').normalize('NFC')
}

/**
 * The ward in both languages. GoPlus sends the POST-2025 ward ("Phường Trung Mỹ Tây"; it keeps the pre-2025 district
 * beside it, as Nhà Tốt does). ⛔ A ward with a door or alley shape ("12/4") is dropped whole (Nhà Tốt's place rule).
 */
export function goplusWard(raw: string | null): { vi: string; en: string } | null {
  const v = raw?.replace(/\s+/g, ' ').trim()
  if (!v || v.length > 60 || /\d+\s*\/\s*\d+/.test(v)) return null
  const m = /^(Phường|Xã|Thị trấn)\s+(.+)$/iu.exec(v)
  if (!m) return { vi: v, en: unaccent(v) }
  const kind = fold(m[1]), name = m[2].trim()
  if (kind === 'phuong') return { vi: v, en: /^\d{1,2}$/.test(name) ? `Ward ${Number(name)}` : `${unaccent(name)} Ward` }
  if (kind === 'xa') return { vi: v, en: `${unaccent(name)} Commune` }
  return { vi: v, en: `${unaccent(name)} Town` }
}

/**
 * The district as `Listing.district` stores it — 'Quận 12', 'Quận Gò Vấp', 'Huyện Nhà Bè', 'TP. Thủ Đức' — through
 * honeycomb-listing.ts districtOf(), the canonicaliser whose strings the HCMC district chips substring-match (its test
 * asserts that), i.e. exactly the values Nhà Tốt's rows carry. GoPlus sends the bare name ("Gò Vấp", "Quận 12").
 * ⚠️ Bến Cát and Thuận An (old Bình Dương, in HCMC since the 2025 merger; 6 rooms) have no HCMC district chip: they
 * keep `district` NULL — never an invented district string — and their name in the location text.
 * ⛔ `hcmc: false` (a building goplusCity places OUTSIDE Ho Chi Minh City) never canonicalises: HCMC's district strings are
 * what the HCMC district chips match, and Đồng Nai's Tân Phú or Vĩnh Long's Bình Tân share a name with one.
 */
export function goplusDistrict(raw: string | null, opts: { hcmc?: boolean } = {}): { vi: string; en: string; canonical: boolean } | null {
  if (!raw) return null
  const d = opts.hcmc === false ? null : districtOf(raw, null)
  if (d) return { ...d, canonical: true }
  const v = raw.replace(/\s+/g, ' ').trim()
  if (!v || v.length > 40 || /\d+\s*\/\s*\d+/.test(v)) return null
  return { vi: v, en: unaccent(v), canonical: false }
}

const HCM = NHATOT_CITIES.hcm

// ─── the city ───────────────────────────────────────────────────────────────────────────────────

/** The room's province as `Listing.city` stores it (the vn-units name — what the Area filter matches, province-match.ts),
 *  and the names the description and the search text use. */
export type GoplusCity = { code: string; city: string; cityVi: string; cityEn: string }

/** vn-units' code for Ho Chi Minh City (vn-areas.ts VN_PROVINCES). */
export const GOPLUS_HCMC_CODE = HCM.provinceCode
/** HCMC and the provinces that border it INSIDE the 100 km point radius (after the July 2025 merger: Đồng Nai with Bình
 *  Phước, Tây Ninh with Long An, Đồng Tháp with Tiền Giang) — the only cities whose rooms may keep a building's point
 *  (mapGoplusRoom `coords`). Codes are vn-areas VN_PROVINCES'. */
export const GOPLUS_NEAR_HCMC: ReadonlySet<string> = new Set([GOPLUS_HCMC_CODE, '75', '80', '82'])

/**
 * THE 63 → 34 MERGER (in force 1 July 2025): every FORMER province (one that is no longer a unit) → the unit it merged
 * into, whole — no former province was split. A `region` still written the old way names the province it is in today.
 * ⚠️ Bình Dương and Bà Rịa–Vũng Tàu are HO CHI MINH CITY (GoPlus's Thuận An, Dĩ An, Bến Cát, Tân Uyên, Thủ Dầu Một and Phú
 * Mỹ rooms) — without them those rooms would stop counting as HCMC. Same table as job-listing.ts PLACES (its free-text
 * aliases aside); goplus-listing.test.ts proves every target is one of the 34.
 */
export const GOPLUS_FORMER_PROVINCES: Readonly<Record<string, string>> = {
  'Hà Giang': 'Tuyên Quang', 'Yên Bái': 'Lào Cai', 'Bắc Kạn': 'Thái Nguyên',
  'Vĩnh Phúc': 'Phú Thọ', 'Hoà Bình': 'Phú Thọ', 'Bắc Giang': 'Bắc Ninh', 'Thái Bình': 'Hưng Yên',
  'Hải Dương': 'Hải Phòng', 'Hà Nam': 'Ninh Bình', 'Nam Định': 'Ninh Bình', 'Quảng Bình': 'Quảng Trị',
  'Thừa Thiên Huế': 'Huế', 'Quảng Nam': 'Đà Nẵng', 'Kon Tum': 'Quảng Ngãi', 'Bình Định': 'Gia Lai',
  'Ninh Thuận': 'Khánh Hoà', 'Đắk Nông': 'Lâm Đồng', 'Bình Thuận': 'Lâm Đồng', 'Phú Yên': 'Đắk Lắk',
  'Bình Dương': 'Hồ Chí Minh', 'Bà Rịa - Vũng Tàu': 'Hồ Chí Minh', 'Bình Phước': 'Đồng Nai', 'Long An': 'Tây Ninh',
  'Sóc Trăng': 'Cần Thơ', 'Hậu Giang': 'Cần Thơ', 'Bến Tre': 'Vĩnh Long', 'Trà Vinh': 'Vĩnh Long',
  'Tiền Giang': 'Đồng Tháp', 'Bạc Liêu': 'Cà Mau', 'Kiên Giang': 'An Giang',
}

/** Variant spellings of a province's name in common use (k ↔ c) → the name in vn-units or GOPLUS_FORMER_PROVINCES
 *  (a reviewer's catch, codex 2026-11-12: "Tỉnh Đắc Lắc" named no province). */
export const GOPLUS_PROVINCE_SPELLINGS: Readonly<Record<string, string>> = {
  'Đắc Lắc': 'Đắk Lắk', 'Đắc Nông': 'Đắk Nông', 'Bắc Cạn': 'Bắc Kạn',
}

/**
 * A province name as a lookup key: no tone marks, no case, no spaces or punctuation, and without its "Thành phố" /
 * "Tỉnh" / "TP." in front or "City" / "Province" behind — so "Thanh Hóa" and "Thanh Hoá", "Thành phố Huế" and "Huế",
 * "Bà Rịa - Vũng Tàu" and "Bà Rịa–Vũng Tàu", "Hanoi" and "Hà Nội" are one key each (fold.ts: NFD, marks off, đ → d).
 */
const provinceKey = (v: string) => fold(v).replace(/[^a-z0-9]+/g, ' ').trim()
  // "t p": "T.P. Hồ Chí Minh" (its dots are spaces by now — a reviewer's catch, codex 2026-11-12).
  .replace(/^(?:thanh pho|tinh|tp|t p)\s+/, '').replace(/\s+(?:city|province)$/, '').replace(/ /g, '')

const PROVINCE_BY_KEY: ReadonlyMap<string, AreaGeo> = (() => {
  const m = new Map<string, AreaGeo>()
  for (const p of VN_PROVINCES) { m.set(provinceKey(p.name), p); m.set(provinceKey(p.nameEn), p) }
  for (const [former, now] of Object.entries(GOPLUS_FORMER_PROVINCES)) {
    const unit = m.get(provinceKey(now))
    if (unit) m.set(provinceKey(former), unit)
  }
  // The other accepted spellings of a province's own name (k/c, as "Đắc Lắc" for Đắk Lắk) → the name they spell.
  for (const [variant, name] of Object.entries(GOPLUS_PROVINCE_SPELLINGS)) {
    const unit = m.get(provinceKey(name))
    if (unit) m.set(provinceKey(variant), unit)
  }
  const hcmc = VN_PROVINCES.find((p) => p.code === GOPLUS_HCMC_CODE)
  // The city's everyday short names, as a staff member might type them ("TP.HCM", "TPHCM", "Sài Gòn").
  if (hcmc) for (const k of ['hcm', 'tphcm', 'hcmc', 'saigon']) m.set(k, hcmc)
  return m
})()

const cityOfUnit = (u: AreaGeo): GoplusCity =>
  u.code === GOPLUS_HCMC_CODE ? { code: u.code, city: HCM.city, cityVi: HCM.cityVi, cityEn: HCM.cityEn }
    // vn-units writes the capital "Ha Noi"; English prose writes "Hanoi" (as Nhà Tốt's rows do — NHATOT_CITIES).
    : u.code === NHATOT_CITIES.hn.provinceCode ? { code: u.code, city: u.name, cityVi: u.name, cityEn: NHATOT_CITIES.hn.cityEn }
      : { code: u.code, city: u.name, cityVi: u.name, cityEn: u.nameEn }

/** The province a `region` value names — one of the 34, or a former one (GOPLUS_FORMER_PROVINCES) — or null. */
export function goplusProvince(region: string | null | undefined): GoplusCity | null {
  if (typeof region !== 'string') return null
  const k = provinceKey(region)
  const unit = k ? PROVINCE_BY_KEY.get(k) : undefined
  return unit ? cityOfUnit(unit) : null
}

/**
 * ⛔ THE ROOM'S CITY IS ITS BUILDING'S OWN `region` (owner, 2026-11-12: "deploy and fix do all with recommended"). Every room was
 * stored in Hồ Chí Minh — the 2026-10-19 catalogue was HCMC only — and by 2026-11-12 GoPlus also let rooms in Cần Thơ, Hà
 * Nội, Đà Nẵng and more (the header): /c/rentals printed "in Ho Chi Minh City" over a Cái Răng card, the Area filter found
 * every one of them under Hồ Chí Minh and none under its own province, and a Ninh Kiều room's page placed it in "Ho Chi
 * Minh City" (structured data too).
 *  · `region` names a province (goplusProvince) → that province;
 *  · NO `region` at all → Ho Chi Minh City only when the district is one of HCMC's own (goplusDistrict `canonical`: the
 *    districts the HCMC chips match) AND the building's map point, when it has one inside Vietnam, is within HCMC_DISTRICT_KM of
 *    District 1 — a far point refuses it (a reviewer's catch, codex 2026-11-12: Đồng Nai's Tân Phú and Vĩnh Long's Bình
 *    Tân share a name with an HCMC district) — else none. ⚠️ With no region, a namesake whose point is missing or wrongly
 *    pinned near HCMC still reads as HCMC (and an HCMC room pinned far away reads as none — the safe way): the importer's
 *    "by region" line counts every "(none → …)" before an --apply;
 *  · a `region` that names no province (a new spelling, a typo) → NONE. ⛔ The safe direction: such a room still
 *    publishes, it only stops claiming HCMC — never a city guessed from its ward, its district or its map point. The
 *    importer's report lists every `region` value it saw, so a new spelling is added here rather than guessed.
 * Null is stored as `city` '' (Listing.city is NOT NULL — the teacher rows' empty city, teachers/projection.ts).
 */
export function goplusCity(
  region: string | null | undefined,
  district: { canonical: boolean } | null,
  point: { lat: number; lng: number } | null = null,
): GoplusCity | null {
  if (typeof region === 'string' && region.trim()) return goplusProvince(region)
  if (!district?.canonical) return null
  return point && haversineKm(point, HCMC_CENTRE) > HCMC_DISTRICT_KM ? null : goplusProvince(HCM.city)
}

// ─── the row ────────────────────────────────────────────────────────────────────────────────────

export type GoplusDropReason =
  | 'notVacant' | 'tooOld' | 'undated' | 'commercial' | 'unknownType' | 'noPrice' | 'priceRange' | 'noProject' | 'noDistrict'
  | 'noImages' | 'tooFewImages' | 'contactInText' | 'bannedWords'

/**
 * ⛔ ONLY FRESH ROOMS (owner, 2026-12-01). A renter asked about eno.vn/listings/cmwr1nm5600cohhq43i6ma0qn and was told
 * "rented" — a room GoPlus still listed vacant ("Trống"), last edited on goplus.com.vn 19 days before. Owner: import only
 * fresh rooms, for "more chances to have non rented apartments" → chose 14 days, refreshed daily. A vacant room is
 * published only while GoPlus's own last change to it (`updatedAt`, the ONE date its API exposes — there is no created or
 * posted date) is at most GOPLUS_MAX_AGE_DAYS old; past that the importer's expiry takes the row down, and a new edit on
 * goplus.com.vn brings it back (revival). A room with no date is not published (`undated`): its freshness is unproven,
 * and if GoPlus ever drops the field the expiry's share guard refuses rather than taking the whole shop down.
 * A date up to a day ahead of `now` (a clock or time-zone skew) counts as fresh — clamped to now for postedAt below; one
 * further ahead is `undated` (a reviewer's catch, 2026-12-01: a room dated 2099 would otherwise stay "fresh" forever).
 * ⚠️ MEASURED 2026-12-01 (all 9,535 rooms): 9,310 vacant, last edit ≤ 7 d 1,754 · ≤ 14 d 2,709 · ≤ 30 d 5,149 · oldest
 * 71 d; of eno's 7,969 live GoPlus rows 2,041 were ≤ 14 d. An imperfect signal, chosen knowingly: the 225 rooms GoPlus
 * marks let had the same age profile (median 28 d) as the vacant ones.
 */
export const GOPLUS_MAX_AGE_DAYS = 14
export function goplusAge(updatedAt: string | null, now: number, maxAgeDays: number = GOPLUS_MAX_AGE_DAYS): 'fresh' | 'tooOld' | 'undated' {
  const t = updatedAt ? Date.parse(updatedAt) : NaN
  if (!Number.isFinite(t) || t - now > 86_400_000) return 'undated'
  return now - t <= maxAgeDays * 86_400_000 ? 'fresh' : 'tooOld'
}

export type GoplusMapped = {
  externalId: string
  roomId: string
  /** Source photo URLs, capped — to be RE-HOSTED (scripts/import-goplus.ts), never stored as they are. */
  images: string[]
  /** Source videos in GoPlus's order; the first that passes the checks is re-hosted. */
  videos: string[]
  /** GoPlus's own last change to the room, clamped to `now` — postedAt at create (and forward on a newer change). */
  sourceAt: Date
  /** Amenity keys GoPlus sent that this file does not know yet — a report, never stored. */
  unknownAmenities: string[]
  /**
   * True when the building's full amenity list was NOT read this run (its detail request failed — the list's 4-key preview
   * stood in): the importer then keeps an EXISTING row's amenity tokens rather than rewrite them from a partial list, so a
   * flaky request never flips a room's amenities week to week. A NEW row is created with what is known.
   */
  amenitiesPartial: boolean
  /** The refreshable fields: written on create AND on update. Never status / verified / images / video. */
  mutable: {
    title: string
    titleVi: string
    description: string
    descriptionVi: string
    price: number
    priceUnit: string
    currency: '₫'
    negotiable: boolean
    listingType: 'rent'
    subcategorySlug: string
    location: string
    district: string | null
    /** The province (goplusCity) — '' when GoPlus's `region` names none: no city is claimed (the column is NOT NULL). */
    city: string
    lat: number | null
    lng: number | null
    areaM2: number | null
    attributes: string
    facetTokens: string | null
    searchText: string
  }
}

/** `maxAgeDays`: the freshness limit (goplusAge) — GOPLUS_MAX_AGE_DAYS unless the operator passes --max-age-days. */
export type GoplusMapOptions = { now: number; maxPhotos: number; maxAgeDays?: number }

/** The closing line of every description — OUR text: a renter reaches GoPlus by eno chat. */
export const GOPLUS_OUTRO_VI = 'Nhắn tin cho GoPlus để kiểm tra phòng trống và đặt lịch xem phòng.'
export const GOPLUS_OUTRO_EN = 'Message GoPlus to check availability and book a viewing.'

const GOPLUS_LABELS = { en: Object.values(UNIT_LABEL).map((l) => l.en), vi: Object.values(UNIT_LABEL).map((l) => l.vi) }
const GOPLUS_CITY_NAMES = (() => {
  const all = VN_PROVINCES.map(cityOfUnit)
  return { en: [...new Set(all.map((c) => c.cityEn))], vi: [...new Set(all.map((c) => c.cityVi))] }
})()

/**
 * One language's half of isGoplusTemplateDescription: is `sentence` exactly the one mapGoplusRoom writes for the room whose
 * title is `title`? REBUILT FROM THE TITLE, NOT GUESSED — the title is "<label>[ <area> m²] · <ward, district>", and the
 * sentence is that label and area ("of <area> m²" in English), then "in" (or "on" after a street) / "tại", then the place:
 * an optional street, the title's ward and district, and optionally one of the 34 provinces' names, then a full stop. The
 * only free text left is GoPlus's own street field; an edit anywhere else fails.
 */
function goplusSentenceOfTitle(sentence: string, title: string, lang: 'en' | 'vi'): boolean {
  const cut = title.indexOf(' · ')
  if (cut < 0 || !sentence.endsWith('.')) return false
  const head = title.slice(0, cut)
  const where = title.slice(cut + 3)
  const label = GOPLUS_LABELS[lang].find((l) => head === l || head.startsWith(`${l} `))
  if (!label) return false
  const area = head.slice(label.length) // '' or ' <n> m²'
  if (area && !/^ [\d.,]+ m²$/.test(area)) return false
  const lead = lang === 'en' ? `${label}${area ? ` of${area}` : ''} ` : `${label}${area} tại `
  if (!sentence.startsWith(lead)) return false
  let rest = sentence.slice(lead.length, -1)
  let street: boolean | null = null // English says which: "on" a street, "in" a ward
  if (lang === 'en') {
    if (rest.startsWith('on ')) street = true
    else if (rest.startsWith('in ')) street = false
    else return false
    rest = rest.slice(3)
  }
  const city = GOPLUS_CITY_NAMES[lang].find((c) => rest === c || rest.endsWith(`, ${c}`))
  if (city) rest = rest === city ? '' : rest.slice(0, -(city.length + 2))
  if (rest === where && street !== true) return true
  // a street before the ward and district: GoPlus's own field, one comma-free run with no full stop or line break
  const lead2 = where ? rest.slice(0, rest.length - where.length) : rest
  const tailOk = where ? rest.endsWith(where) && lead2.endsWith(', ') : true
  const streetText = where ? lead2.slice(0, -2) : lead2
  return street !== false && tailOk && streetText !== '' && !/[.,\n]/.test(streetText)
}

/**
 * ⛔ THE DESCRIPTION mapGoplusRoom WRITES, UNCHANGED, IS NOT SHOWN ON THE LISTING PAGE (UI climb batch 83, 2026-11-13; blind
 * A/B, Opus 7.40 → 7.64). Its place sentence repeats the title and the pin line, and its closing line repeats Chat now, so the
 * section said nothing the page does not already say. EXACT SHAPE ONLY (commit review: a looser first cut would have hidden
 * an edited sentence): the English column is the sentence goplusSentenceOfTitle rebuilds from the room's own English title +
 * "\n\n" + GOPLUS_OUTRO_EN, nothing else; and, when the caller passes the Vietnamese column (the Vietnamese page, which shows
 * it), that is the sentence rebuilt from the Vietnamese title + GOPLUS_OUTRO_VI — so it carries NO "Tiện ích khác:" extras,
 * which GoPlus staff typed and which appear nowhere else: a Vietnamese reader of a room that has them keeps its Description.
 * The English column never carries them. Display only: the stored text, the page's metadata and its JSON-LD still read it.
 */
export function isGoplusTemplateDescription(row: { description: string; title: string; descriptionVi?: string | null; titleVi?: string | null }): boolean {
  const en = row.description.split('\n\n')
  if (en.length !== 2 || en[1] !== GOPLUS_OUTRO_EN || !goplusSentenceOfTitle(en[0], row.title, 'en')) return false
  if (row.descriptionVi == null) return true
  const vi = row.descriptionVi.split('\n\n')
  return vi.length === 2 && vi[1] === GOPLUS_OUTRO_VI && !!row.titleVi && goplusSentenceOfTitle(vi[0], row.titleVi, 'vi')
}

/** The tenant note on every GoPlus apartment (owner, 2026-12-27), as the page prints it: its <Tr> pair is pinned to these by test. */
export const GOPLUS_TENANT_NOTE_EN = 'Vietnamese tenants only. This apartment is not available to foreigners.'
export const GOPLUS_TENANT_NOTE_VI = 'Chỉ dành cho khách thuê Việt Nam. Căn hộ này không cho người nước ngoài thuê.'

/** Does this row carry the tenant note? A GoPlus apartment of the official partner's shop; its shopfronts (office-rental) do not. */
export function goplusTenantNoteApplies(row: { externalId: string | null; subcategorySlug: string | null; seller: { officialPartner: boolean } }): boolean {
  return row.seller?.officialPartner === true && row.subcategorySlug === GOPLUS_SUBCAT && goplusRoomPageUrl(row.externalId) !== null
}

/**
 * The note put before a description, for readers that show the text itself: the apps (GET /api/listings/[id]) and AI agents (MCP).
 * Said when read, never stored: the import is off and the rooms are being phased out, so no row is rewritten.
 */
export function withGoplusTenantNote(row: Parameters<typeof goplusTenantNoteApplies>[0], text: string, lang: 'en' | 'vi'): string {
  if (!goplusTenantNoteApplies(row)) return text
  const note = lang === 'vi' ? GOPLUS_TENANT_NOTE_VI : GOPLUS_TENANT_NOTE_EN
  return text ? `${note}\n\n${text}` : note
}

/**
 * One staged room (and its building) → the row as it would be stored, or the single reason it is not published.
 * `now` clamps the source date and judges `availableDate` (published only while it is still ahead).
 */
export function mapGoplusRoom(room: GoplusRoom, project: GoplusProject | null, opts: GoplusMapOptions): { ok: true; row: GoplusMapped } | { ok: false; reason: GoplusDropReason } {
  if (room.statusId !== GOPLUS_VACANT_STATUS) return { ok: false, reason: 'notVacant' }
  // ⛔ Fresh before anything else (goplusAge): an old room is decided by its age alone — even one whose building the
  // list lacks this run (noProject keeps a row as it is; an old one must still come down).
  const age = goplusAge(room.updatedAt, opts.now, opts.maxAgeDays)
  if (age !== 'fresh') return { ok: false, reason: age }
  const unit = goplusUnit(room.type)
  if (unit === 'unknown') return { ok: false, reason: 'unknownType' }
  const price = room.price.base
  if (price === null || price <= 0) return { ok: false, reason: 'noPrice' }
  if (price < GOPLUS_PRICE_MIN || price > GOPLUS_PRICE_MAX) return { ok: false, reason: 'priceRange' }
  if (!project) return { ok: false, reason: 'noProject' }
  /**
   * ⚠️ A WARD IS ENOUGH (owner, 2026-10-29: "import all their inventory"). GoPlus sends NO district for its buildings in
   * former Bình Dương — Dĩ An, Đông Hòa, Tân Uyên, Lái Thiêu: 116 vacant rooms measured that day — which are in HCMC since
   * the 2025 merger and have no HCMC district chip. Those keep `district` NULL and their ward in the location text, as
   * Bến Cát and Thuận An already did; a room with neither a district nor a ward is still not published.
   */
  const hcmcDistrict = goplusDistrict(project.district)
  /** The building's point inside Vietnam's box (nhatotCoords), or null — goplusCity's veto, and `coords` below. */
  const rawCoords = project.geo ? nhatotCoords(project.geo.lat, project.geo.lng) : null
  /** The room's province (goplusCity) — the city column, the description's place sentence and the search text, all one. */
  const where = goplusCity(project.region, hcmcDistrict, rawCoords)
  /** ⛔ An HCMC district string only for a room stored IN HCMC (goplusDistrict `hcmc: false`): never a district chip's
   *  string beside another province, or a city of none. */
  const district = hcmcDistrict?.canonical && where?.code !== GOPLUS_HCMC_CODE ? goplusDistrict(project.district, { hcmc: false }) : hcmcDistrict
  const ward = goplusWard(room.ward ?? project.ward)
  if (!district && !ward) return { ok: false, reason: 'noDistrict' }
  /**
   * `maxPhotos` below the floor would drop every row, so the floor wins. ⚠️ TWICE THE CAP AS CANDIDATES (a reviewer's catch,
   * 2026-10-19): the importer judges them in GoPlus's order and keeps the first `maxPhotos` real ones (goplusPhotoPlan
   * maxKeep) — a cap applied BEFORE judging dropped a room whose first ten held a few placeholders.
   */
  const images = [...new Set(room.images.filter(isGoplusImageUrl))].slice(0, 2 * Math.max(GOPLUS_MIN_PHOTOS, opts.maxPhotos))
  if (!images.length) return { ok: false, reason: 'noImages' }
  if (images.length < GOPLUS_MIN_PHOTOS) return { ok: false, reason: 'tooFewImages' }
  const videos = [...new Set(room.videos.filter(isGoplusVideoUrl))]

  const label = UNIT_LABEL[unit]
  const multiRoom = unit === '2br' || unit === '3br' || unit === 'penthouse'
  const area = typeof room.area === 'number' && room.area > 0 && room.area <= GOPLUS_AREA_MAX && !(multiRoom && room.area < GOPLUS_MULTI_ROOM_MIN_AREA)
    ? Math.round(room.area * 10) / 10
    : null
  /** ⛔ A STREET NAME, NEVER AN ADDRESS — Nhà Tốt's fail-closed rule (nhatotStreetName): GoPlus's street field holds
   *  door and alley numbers on some rooms ("237/38A1 Phạm Văn Chiêu", "A75 Bạch Đằng, Tân Sơn Hòa"), dropped whole. */
  const street = nhatotStreetName(room.street ?? project.street)
  const floor = goplusFloor(room.floor)
  const fees = goplusFees(room)
  // The room's own keys + its building's building-wide ones (goplusBuildingAmenityKeys) — what GoPlus's room page shows.
  const am = goplusAmenities([...room.amenityKeys, ...goplusBuildingAmenityKeys(project)])
  const extras = goplusExtras(room.amenities, am.list)
  const tenants = typeof room.maxTenants === 'number' && room.maxTenants >= 1 && room.maxTenants <= 20 ? Math.floor(room.maxTenants) : null
  const deposit = typeof room.deposit === 'number' && room.deposit > 0 && room.deposit <= GOPLUS_PRICE_MAX ? Math.round(room.deposit) : null
  // Vietnam's calendar (UTC+7, no DST) — the day a move-in date is written in, and the one the listing page judges it by
  // (rental-facts.ts). Only a date still ahead is stored; one that passes before next week's run the page stops printing.
  const vnToday = new Date(opts.now + 7 * 3_600_000).toISOString().slice(0, 10)
  const availableFrom = room.availableDate && /^\d{4}-\d{2}-\d{2}$/.test(room.availableDate) && room.availableDate > vnToday ? room.availableDate : null
  // ⚠️ A BUILDING'S POINT MUST BE NEAR HO CHI MINH CITY, where nearly every GoPlus home is — AND ITS ROOM MUST BE STORED IN
  // HCMC OR A NEIGHBOUR INSIDE THAT RADIUS (GOPLUS_NEAR_HCMC: Đồng Nai, Tây Ninh, Đồng Tháp) (commit review rounds 1-2,
  // codex + opus, 2026-11-12): since that day a room in another province is stored in its own city (goplusCity). A Hà Nội
  // room pinned near HCMC by a bad GoPlus point would otherwise sit on the HCMC Rentals map while the Area filter files it
  // under Hà Nội, and a room of no city would keep a pin its city check had just rejected; while a Biên Hòa room (~25 km)
  // keeps the genuine point it always had. A Hà Nội or Cần Thơ room carries no pin, as before (its point was over 100 km
  // out anyway); the page falls back to the district's area, as for any unknown point. nhatotCoords checks
  // only Vietnam's bounding box, and one HCMC rental came pinned in Hà Nội (21.17, 105.93): the Rentals map fitted the
  // whole country with every HCMC pin stacked at its edge (sweep, 2026-10-22). A point more than 100 km from District 1
  // → no point: the page falls back to the district's area, as for any unknown point. 100 km, not less: the city merged
  // in July 2025 reaches former Bình Dương and Bà Rịa–Vũng Tàu (Vũng Tàu ~64 km, Hồ Tràm ~85 km; Côn Đảo aside).
  const coords = rawCoords && where && GOPLUS_NEAR_HCMC.has(where.code) && haversineKm(rawCoords, HCMC_CENTRE) <= HCMC_RADIUS_KM ? rawCoords : null
  const sourceTime = room.updatedAt ? Date.parse(room.updatedAt) : NaN
  const sourceAt = new Date(Number.isFinite(sourceTime) ? Math.min(sourceTime, opts.now) : opts.now)

  const whereVi = [ward?.vi, district?.vi].filter(Boolean).join(', ')
  const whereEn = [ward?.en, district?.en].filter(Boolean).join(', ')
  const titleVi = `${label.vi}${area ? ` ${area} m²` : ''} · ${whereVi}`
  const title = `${label.en}${area ? ` ${area} m²` : ''} · ${whereEn}`
  const location = district?.canonical ? `${district.vi}${ward ? ` (${ward.vi})` : ''}` : [ward?.vi, district?.vi].filter(Boolean).join(', ')

  /**
   * ⛔ ONE OR TWO SENTENCES, NOT A FACT SHEET (UI review, 2026-10-19). The PDP renders the costs (rent, deposit,
   * electricity, water, service fee, parking), the amenities and the details (floor, occupants, move-in date) in their
   * own sections from `attributes` / `facetTokens` (src/lib/rental-facts.ts) — a description repeating them would say
   * everything twice. It names what and where, and how to reach GoPlus. The free-text extras GoPlus staff typed have no
   * section of their own, so they stay — in Vietnamese only, the language they were typed in.
   */
  // The room's own city (goplusCity), left out when none is known — never Ho Chi Minh City by default.
  const placeEn = [street, ward?.en, district?.en, where?.cityEn].filter(Boolean).join(', ')
  const placeVi = [street, ward?.vi, district?.vi, where?.cityVi].filter(Boolean).join(', ')
  const sentenceEn = `${label.en}${area ? ` of ${area} m²` : ''} ${street ? 'on' : 'in'} ${placeEn}.`
  const sentenceVi = `${label.vi}${area ? ` ${area} m²` : ''} tại ${placeVi}.${extras.length ? ` Tiện ích khác: ${extras.join(', ')}.` : ''}`

  /**
   * ⛔ THE CONTACT / BANNED-WORD SCREEN A PERSON'S OWN POST GOES THROUGH (publish-guard assertCleanTexts), on everything
   * this row publishes that came from GoPlus — titles, location, both sentences (the free-text extras were also screened
   * one by one). The closing line is our fixed text.
   */
  try {
    assertCleanTexts([title, titleVi, location, sentenceEn, sentenceVi])
  } catch (e) {
    if (e instanceof PublishBlockedError) return { ok: false, reason: e.code === 'banned_words' ? 'bannedWords' : 'contactInText' }
    throw e
  }

  /** ⛔ ALL STRINGS — attr-match.ts filters with a substring `"key":"value"`, so a number would never match. */
  const attrs: Record<string, string> = {}
  if (label.bedrooms) attrs.bedrooms = label.bedrooms
  if (label.aptType) attrs.aptType = label.aptType
  if (am.furnished) attrs.furnishing = 'fully'
  if (tenants) attrs.maxTenants = String(tenants)
  if (floor) attrs.floor = floor
  if (availableFrom) attrs.availableFrom = availableFrom
  /**
   * ⛔ EVERY AMOUNT THROUGH THE PAGE'S OWN PLAUSIBILITY TEST (rental-facts.ts plausibleFee — RENTAL_FEE_MIN/MAX): GoPlus's
   * own data holds 4,000,000 đ "per kWh" and 10,000,000 đ parking a month (measured 2026-10-19). A figure outside its
   * range is not what its unit says, so it is not stored at all — the page would refuse to print it anyway, and a stored
   * one would sit in the generic table as a raw number. Water only with its unit (an amount without its basis says nothing).
   * ⚠️ ELECTRICITY ALONE IS GUESSED INSTEAD (owner, 2026-10-20: "fix error electricity prices with closest guess"): an
   * impossible rate is read as its closest plausible typo (goplusElectricityGuess) and stored FLAGGED — the same figure
   * again as `electricityEstimated` — so the page prints "≈ … estimate", never a guessed number as fact. Re-read every
   * week like every attribute: the flag goes the week GoPlus corrects the figure. Every other fee keeps the drop rule.
   */
  const fee = (key: string, v: number | null, unit?: string | null) => (v ? plausibleFee(key, String(v), unit ?? undefined) : null)
  const depositOk = fee('deposit', deposit)
  if (depositOk) attrs.deposit = String(depositOk)
  const electricity = goplusElectricityGuess(fees.electricity)
  if (electricity) {
    attrs.electricityPrice = String(electricity.value)
    if (electricity.estimated) attrs[ELECTRICITY_ESTIMATED] = attrs.electricityPrice
  }
  const water = fees.waterUnit ? fee('waterPrice', fees.water, fees.waterUnit) : null
  if (water && fees.waterUnit) { attrs.waterPrice = String(water); attrs.waterUnit = fees.waterUnit }
  const service = fee('serviceFee', fees.service)
  if (service) attrs.serviceFee = String(service)
  const parking = fee('parkingFee', fees.parking)
  if (parking) attrs.parkingFee = String(parking)

  return {
    ok: true,
    row: {
      externalId: goplusExternalId(room.id),
      roomId: room.id,
      images,
      videos,
      sourceAt,
      unknownAmenities: am.unknown,
      amenitiesPartial: !project.amenitiesComplete,
      mutable: {
        title,
        titleVi,
        description: `${sentenceEn}\n\n${GOPLUS_OUTRO_EN}`,
        descriptionVi: `${sentenceVi}\n\n${GOPLUS_OUTRO_VI}`,
        price: Math.round(price),
        priceUnit: GOPLUS_PRICE_UNIT,
        currency: '₫',
        // ⛔ NEVER NEGOTIABLE ON eno (owner, 2026-11-20: "why people can send offer to goplus listings make them all non
        // negotiable"), whatever GoPlus's own `negotiable` says (`room.negotiable`, still parsed above): an offer needs a
        // counterparty who sets the price, and GoPlus's rooms are a partner's catalogue answered through the Partner inbox,
        // like every other importer's rows (Rever, Honeycomb, eSIM, partners: all `negotiable: false`). It is a MUTABLE key,
        // so the weekly import also turns the rooms already listed off; takesOffers() then refuses offers on them server-side.
        negotiable: false,
        listingType: 'rent',
        subcategorySlug: unit === 'commercial' ? GOPLUS_COMMERCIAL_SUBCAT : GOPLUS_SUBCAT,
        location,
        district: district?.canonical ? district.vi : null,
        city: where?.city ?? '',
        lat: coords?.lat ?? null,
        lng: coords?.lng ?? null,
        areaM2: area,
        attributes: JSON.stringify(attrs),
        /** Multi-valued, so its own column (facet-tokens.ts) — the `amenities` facet filters it. Apartments only: commercial
         *  space has no amenities facet (taxonomy.ts), so a shopfront carries none (review, opus). */
        facetTokens: unit === 'commercial' ? null : buildFacetTokens({ amenities: am.list.map((a) => a.value) }),
        /** ⚠️ title and titleVi FIRST, as every importer writes it (import-i18n.ts rebaseSearchText relies on it). */
        searchText: buildSearchText([
          title, titleVi, location, district?.vi, district?.en, ward?.vi, street, where?.cityVi, where?.cityEn, 'GoPlus',
          // An apartment's amenities are searchable; a shopfront's are not (no amenities facet there — "balcony" finds homes).
          ...(unit === 'commercial' ? [] : am.list.flatMap((a) => [a.vi, a.en])), am.furnished ? 'nội thất đầy đủ fully furnished' : null, ...extras,
        ]),
      },
    },
  }
}

// ─── photos ─────────────────────────────────────────────────────────────────────────────────────

/** One photo's verdict: the shared measure's outcome, or 'gone' (the source answered 404/410 — it no longer exists). */
export type GoplusPhotoOutcome = PhotoOutcome | 'gone'
export type GoplusPhotoPlan = {
  decision: 'create' | 'photoFailed' | 'tooFewRealPhotos'
  keep: number[]
  refused: Partial<Record<'placeholder' | 'tooSmall' | 'undecodable' | 'gone', number>>
  duplicates: number
}
/**
 * ⛔ ONE PHOTO RULE FOR THE PROBE AND --apply (Nhà Tốt's nhatotPhotoPlan, for a partner's gallery):
 *  - a fetch that never got an answer (a timeout, a 5xx after retries) fails the row ('photoFailed') — the next run
 *    retries it rather than publishing a gallery short of a photo we could not see;
 *  - a photo the partner deleted (404/410), one that will not decode, a text card / logo, a thumbnail: LEFT OUT — a
 *    partner's one broken file must not keep the room off eno for good, which fail-closed-on-the-row would do;
 *  - the same shot twice counts once (the publish gate counts DISTINCT angles);
 *  - fewer than `minPhotos` left → 'tooFewRealPhotos', the row is not created.
 */
export function goplusPhotoPlan(judged: { outcome: GoplusPhotoOutcome; hash?: string | null }[], minPhotos = GOPLUS_MIN_PHOTOS, maxKeep = Infinity): GoplusPhotoPlan {
  const refused: GoplusPhotoPlan['refused'] = {}
  const keep: number[] = []
  let failed = false
  judged.forEach((j, i) => {
    if (j.outcome === 'ok') keep.push(i)
    else if (j.outcome === 'fetchFailed') failed = true
    else refused[j.outcome] = (refused[j.outcome] ?? 0) + 1
  })
  if (failed) return { decision: 'photoFailed', keep: [], refused, duplicates: 0 }
  const d = dropNearDuplicates(keep, judged.map((j) => j.hash ?? null))
  const keepCapped = d.keep.slice(0, Math.max(minPhotos, maxKeep))
  return { decision: keepCapped.length >= minPhotos ? 'create' : 'tooFewRealPhotos', keep: keepCapped, refused, duplicates: d.duplicates }
}

/** 16 hex of the SOURCE URL's SHA-256 — the photo's stable name in our bucket (re-runs land on the same object). */
export function goplusSourceKey(url: string): string {
  return createHash('sha256').update(url).digest('hex').slice(0, 16)
}

/**
 * ⛔ THE eno.vn MARK, LIKE EVERY OTHER LISTING PHOTO (owner, 2026-10-20: "why goplus apartments dont have eno.vn wordmark";
 * standing rule 2026-09-13: "consistent sizing and placement of eno.vn watermark on all images"). Photos are stored CLEAN
 * in the app-drawn overlay folder (`listings/affiliate/m/`, image-mark-url.ts — the name carries the mark's ink and the
 * photo's size), under the slug `goplus-<source key>`, so the app draws the same eno.vn mark in the same corner as on
 * every import; GoPlus's own logo sits mid-photo, the mark in a corner. The first import (2026-10-20, until this change)
 * stored them unmarked under `partner/goplus/` — LEGACY: still recognised as the importer's, and re-hosted once into the
 * overlay folder by the next run (goplusPhotoAction).
 */
export const goplusOverlaySlug = (sourceKey: string) => `goplus-${sourceKey}`
/** The legacy (unmarked, 2026-10-20 first import) photo folder's public URL prefix. */
export const goplusPhotoUrlPrefix = (storageUrl: string) => `${storageUrl.replace(/\/+$/, '')}/storage/v1/object/public/listings/${GOPLUS_PHOTO_PREFIX}/`
/** The overlay folder's public URL prefix (image-mark-url.ts overlayPrefix — the app marks exactly these). */
export const goplusOverlayUrlPrefix = (storageUrl: string) => `${storageUrl.replace(/\/+$/, '')}/storage/v1/object/public/listings/affiliate/m/`
/** A legacy, unmarked GoPlus photo (re-hosted into the overlay folder on the next run). */
export function isLegacyGoplusPhoto(url: unknown, storageUrl: string): boolean {
  const tail = storedTail(url, goplusPhotoUrlPrefix(storageUrl))
  return tail !== null && /^[0-9a-f]{16}(?:-h[0-9a-f]{16})?\.webp$/.test(tail)
}
/** The source key a stored photo URL carries — overlay or legacy — or null when it is not one of ours (a person's upload). */
export function goplusStoredPhotoKey(url: unknown, storageUrl: string): string | null {
  const legacy = storedTail(url, goplusPhotoUrlPrefix(storageUrl))
  const lm = legacy === null ? null : /^([0-9a-f]{16})(?:-h[0-9a-f]{16})?\.webp$/.exec(legacy)
  if (lm) return lm[1]
  // overlayImagePath: `goplus-<key>-<ts36>-<rand>-i<cover><contain>-<W>x<H>[-h<16hex>].webp`
  const over = storedTail(url, goplusOverlayUrlPrefix(storageUrl))
  const om = over === null ? null : /^goplus-([0-9a-f]{16})-[0-9a-z]+-[0-9a-z]+-i[dl][dl]-\d{1,5}x\d{1,5}(?:-h[0-9a-f]{16})?\.webp$/.exec(over)
  return om ? om[1] : null
}
/**
 * The object name after a storage prefix — matched on the URL's PATH, not its host (a reviewer's catch, 2026-10-19):
 * moving NEXT_PUBLIC_SUPABASE_URL to another domain must not turn every stored GoPlus photo into "a person's upload" and
 * freeze its gallery. The path (`…/listings/partner/goplus/`, `…/listing-videos/<ms>-gp<hex>`) is what says it is ours.
 */
function storedTail(url: unknown, prefix: string): string | null {
  if (typeof url !== 'string') return null
  let path: string, want: string
  try { path = new URL(url).pathname; want = new URL(prefix).pathname } catch { return null }
  return path.startsWith(want) ? path.slice(want.length) : null
}

/**
 * What an EXISTING row's photos need this run.
 *  · 'human'     — a stored photo is not one this importer wrote (GoPlus staff changed the gallery in eno's editor):
 *                  their edit stands, the importer leaves the gallery alone;
 *  · 'unchanged' — every stored photo is still in GoPlus's list: nothing to fetch. ⚠️ A photo GoPlus ADDED is not
 *                  picked up by this (the first run judged the gallery and may have left some out on purpose, so "not
 *                  stored" cannot be told from "refused") — `--refresh-media` re-judges every gallery;
 *  · 'rehost'    — GoPlus removed or replaced a stored photo, or the gallery is empty: judged and re-hosted again (an
 *                  unchanged photo lands on its existing object — the host reuses it).
 */
export function goplusPhotoAction(stored: readonly string[], desired: readonly string[], storageUrl: string, refresh: boolean): 'human' | 'unchanged' | 'rehost' {
  const keys = stored.map((u) => goplusStoredPhotoKey(u, storageUrl))
  if (keys.some((k) => k === null)) return 'human'
  // A legacy, unmarked gallery is re-hosted once into the overlay folder — the eno.vn mark (goplusOverlaySlug).
  if (refresh || !keys.length || stored.some((u) => isLegacyGoplusPhoto(u, storageUrl))) return 'rehost'
  const want = new Set(desired.map(goplusSourceKey))
  return keys.every((k) => want.has(k!)) ? 'unchanged' : 'rehost'
}

// ─── video ──────────────────────────────────────────────────────────────────────────────────────

/** 8 hex of the source URL's SHA-256: the tail of the stored object's name, so a re-run can tell the same clip. */
export const goplusVideoHex = (srcUrl: string) => createHash('sha256').update(srcUrl).digest('hex').slice(0, 8)
/**
 * The object name in `listing-videos`, in the MINTED shape every stored listing video must have (core/media.ts
 * VIDEO_PATH_RE `^\d{10,16}-[a-z0-9]{4,12}\.(mp4|webm|mov)$`, checked by isCanonicalVideoUrl → parseVideoField: a stored
 * URL that fails it is IGNORED by the listing editor). The tail is the source's hash (goplusVideoHex), not a random
 * string, so the importer knows next week which clip it already holds; the head is the real mint time, which the
 * nightly video GC (cron/video-gc) reads only for an object no listing references.
 */
export function goplusVideoObjectName(srcUrl: string, now: number): string {
  const ext = /\.mov$/i.test(srcUrl) ? 'mov' : 'mp4'
  // `gp` + 8 hex: a tail the editor never mints (it mints 6 base-36 characters — upload/video/sign), so a person's own
  // upload can never read as this importer's (a reviewer's catch, 2026-10-19). 10 characters, inside VIDEO_PATH_RE.
  return `${Math.floor(now)}-gp${goplusVideoHex(srcUrl)}.${ext}`
}
export const goplusVideoUrlPrefix = (storageUrl: string) => `${storageUrl.replace(/\/+$/, '')}/storage/v1/object/public/listing-videos/`
/** The source hash a stored video URL carries, or null when it is not one this importer stored (a person's upload). */
export function goplusStoredVideoHex(url: unknown, storageUrl: string): string | null {
  const tail = storedTail(url, goplusVideoUrlPrefix(storageUrl))
  const m = tail === null ? null : /^\d{10,16}-gp([0-9a-f]{8})\.(?:mp4|mov)$/.exec(tail)
  return m ? m[1] : null
}
/**
 * What an EXISTING row's video needs: 'human' (someone set it in eno's editor — it stands), 'unchanged' (the stored clip
 * is one of GoPlus's current ones), 'clear' (GoPlus has no video any more), 'fetch' (no clip yet, or GoPlus replaced it).
 * ⚠️ A ROW WHOSE ONLY CLIP FAILED THE CHECKS (over 60 s, over 50 MB) IS 'fetch' AGAIN NEXT WEEK — the clip is downloaded
 * and judged again; measured, every sampled GoPlus clip passed, so this costs a handful of downloads at most.
 */
export function goplusVideoAction(stored: string | null, desired: readonly string[], storageUrl: string): 'human' | 'unchanged' | 'clear' | 'fetch' {
  if (stored) {
    const hex = goplusStoredVideoHex(stored, storageUrl)
    if (hex === null) return 'human'
    if (desired.some((u) => goplusVideoHex(u) === hex)) return 'unchanged'
    return desired.length ? 'fetch' : 'clear'
  }
  return desired.length ? 'fetch' : 'unchanged'
}

export type Mp4Info = { brand: string | null; durationS: number | null; tracks: string[]; width: number | null; height: number | null }
/**
 * Read an ISO-BMFF (MP4/MOV) file's own header: its `ftyp` brand, the movie duration (`moov/mvhd`), each track's
 * handler (`vide`/`soun`) and the video track's size (`tkhd`). Pure; null when the buffer is not ISO-BMFF at all.
 * ⚠️ The whole file, not its head: a clip that was not "fast-started" keeps `moov` at the END.
 */
export function mp4Info(buf: Uint8Array): Mp4Info | null {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength)
  const type = (o: number) => String.fromCharCode(buf[o], buf[o + 1], buf[o + 2], buf[o + 3])
  if (buf.length < 16 || type(4) !== 'ftyp') return null
  /** The child boxes of [start, end): [type, payloadStart, end] — a box that overruns its parent ends the walk. */
  const boxes = (start: number, end: number): [string, number, number][] => {
    const out: [string, number, number][] = []
    let o = start
    while (o + 8 <= end) {
      let size = dv.getUint32(o)
      let head = 8
      if (size === 1) {
        if (o + 16 > end) break
        const big = dv.getBigUint64(o + 8)
        if (big > BigInt(end - o)) break
        size = Number(big); head = 16
      } else if (size === 0) size = end - o
      if (size < head || o + size > end) break
      out.push([type(o + 4), o + head, o + size])
      o += size
    }
    return out
  }
  const top = boxes(0, buf.length)
  const ftyp = top.find((b) => b[0] === 'ftyp')
  const brand = ftyp && ftyp[2] - ftyp[1] >= 4 ? type(ftyp[1]).trim() : null
  const moov = top.find((b) => b[0] === 'moov')
  const info: Mp4Info = { brand, durationS: null, tracks: [], width: null, height: null }
  if (!moov) return info
  for (const [t, s0, e0] of boxes(moov[1], moov[2])) {
    if (t === 'mvhd' && e0 - s0 >= 20) {
      const v = buf[s0]
      const [scale, dur] = v === 1 && e0 - s0 >= 32
        ? [dv.getUint32(s0 + 20), Number(dv.getBigUint64(s0 + 24))]
        : [dv.getUint32(s0 + 12), dv.getUint32(s0 + 16)]
      if (scale > 0) info.durationS = dur / scale
    }
    if (t === 'trak') {
      let handler: string | null = null
      let size: [number, number] | null = null
      for (const [t2, s2, e2] of boxes(s0, e0)) {
        if (t2 === 'tkhd' && e2 - s2 >= 8) size = [dv.getUint32(e2 - 8) >>> 16, dv.getUint32(e2 - 4) >>> 16]
        if (t2 === 'mdia') for (const [t3, s3, e3] of boxes(s2, e2)) if (t3 === 'hdlr' && e3 - s3 >= 12) handler = type(s3 + 8)
      }
      if (handler) info.tracks.push(handler)
      if (handler === 'vide' && size && size[0] > 0 && size[1] > 0 && info.width === null) [info.width, info.height] = size
    }
  }
  return info
}

export type GoplusVideoVerdict = 'ok' | 'tooBig' | 'notMp4' | 'noDuration' | 'tooLong' | 'noVideoTrack'
/** The listing-video rules, on the downloaded bytes: ≤ 50 MB, ISO-BMFF, a readable duration ≤ 60 s, a picture track. */
export function goplusVideoVerdict(bytes: number, info: Mp4Info | null): GoplusVideoVerdict {
  if (bytes > GOPLUS_VIDEO_MAX_BYTES) return 'tooBig'
  if (!info) return 'notMp4'
  if (info.durationS === null || !Number.isFinite(info.durationS) || info.durationS <= 0) return 'noDuration'
  if (info.durationS > GOPLUS_VIDEO_MAX_SECONDS + 0.5) return 'tooLong'
  /** ⛔ A clip with no picture is a sound file (memory: the 10-18 no-picture clip) — never a listing video. */
  if (!info.tracks.includes('vide')) return 'noVideoTrack'
  return 'ok'
}

// ─── the seller identity gate ───────────────────────────────────────────────────────────────────

/**
 * ⛔ GOPLUS IS AN OWNED STOREFRONT, SO ITS PUBLISHES ASK THE SELLER IDENTITY GATE — unlike Nhà Tốt's ownerless one,
 * which has nobody to verify. The app's own PURE rules (src/lib/compliance/seller-publish-decision.ts), wired exactly as
 * scripts/publish-held.ts wires them: decideBeforeStatus (gate off → allowed, nothing read) → the owner's
 * identity_verifications, derived (derive-verification.ts) → decideOwned (the grace window by account age; revoked and
 * expired refused even inside it). `verifications` is called ONLY when the answer depends on it.
 * A refusal is not an error: the importer writes the room HELD (verified false, identityHold true — never public), and
 * releaseIdentityHolds (src/lib/compliance/identity-holds.ts) publishes it the moment the GoPlus account verifies.
 */
export function goplusPublishGate(
  i: { enforced: boolean; ownerId: string | null; accountCreatedAt: Date | null; now: Date },
  verifications: () => readonly VerificationRow[],
): SellerPublishDecision {
  const early = decideBeforeStatus({ enforced: i.enforced, ownerId: i.ownerId, accountCreatedAt: i.accountCreatedAt, now: i.now })
  if (early) return early
  return decideOwned(deriveVerification([...verifications()], i.now).status, i.accountCreatedAt, i.now)
}

// ─── the read, the storefront, the expiry ───────────────────────────────────────────────────────

/**
 * ⛔ THE READ MUST BE WHOLE BEFORE ANYTHING IS WRITTEN — the expiry below takes every live room the read did not see
 * as vacant, so a short read would expire real rooms. Whole = every page answered, the server's `total` never moved,
 * and exactly `total` distinct rooms collected (a room that shifted pages mid-read shows up twice or not at all).
 * Null = whole; otherwise why not.
 */
export function goplusReadProblem(r: { totals: number[]; collected: number; pages: number; lastPageSize: number }): string | null {
  if (!r.totals.length) return 'no page answered'
  const total = r.totals[0]
  if (!Number.isInteger(total) || total <= 0) return `the server's total is ${total} — not a catalogue`
  if (r.totals.some((t) => t !== total)) return `the server's total moved during the read (${[...new Set(r.totals)].join(' → ')}) — rooms were added or let while paging`
  if (r.collected !== total) return `collected ${r.collected} distinct rooms of the ${total} the server counts — pages shifted during the read`
  // The pagination itself must add up (reviewers' catch): exactly ceil(total / page size) pages, the last one the rest.
  const expected = Math.ceil(total / GOPLUS_PAGE_MAX)
  if (r.pages !== expected) return `${r.pages} pages for ${total} rooms at ${GOPLUS_PAGE_MAX} a page (expected ${expected}) — the server's paging changed`
  if (r.lastPageSize !== total - (expected - 1) * GOPLUS_PAGE_MAX) return `the last page held ${r.lastPageSize} rooms, not the ${total - (expected - 1) * GOPLUS_PAGE_MAX} the total leaves — the server's paging changed`
  return null
}

/** The storefront the rows are written into, as read: the Handle's seller, its owner's email and badges. */
export type GoplusSeller = { id: string; name: string; ownerId: string | null; ownerEmail: string | null; officialPartner: boolean; trustScore: number }
/**
 * ⛔ NOTHING IS WRITTEN INTO A STOREFRONT THAT IS NOT PLAINLY GOPLUS'S: no Handle `goplus` (not registered yet), an
 * ownerless one (chat would reach nobody), or one whose owner is not contact@goplus.com.vn (the handle was claimed by
 * someone else — writing 2,600 rooms into a stranger's shop). Null = fine.
 */
export function goplusSellerRefusal(seller: GoplusSeller | null): string | null {
  if (!seller) return `no storefront with the handle "${GOPLUS_HANDLE}" — register it first: PARTNER_PASSWORD='…' bun --env-file=.env scripts/register-partner-seller.mjs goplus --apply`
  if (!seller.ownerId) return `the "${GOPLUS_HANDLE}" storefront (${seller.id}) has no owning account — a renter's message would reach nobody; refusing`
  if ((seller.ownerEmail ?? '').toLowerCase() !== GOPLUS_EMAIL) return `the "${GOPLUS_HANDLE}" storefront (${seller.id}) is owned by ${seller.ownerEmail ?? 'an account with no email'}, not ${GOPLUS_EMAIL} — refusing to write into someone else's shop`
  // ⛔ CHAT-ONLY BEFORE A SINGLE ROOM (a reviewer's catch, 2026-10-19): the official-partner flag is what keeps its rooms
  // out of eno's availability check (rental-check/shared.ts isChatOnlyPartner) and its phone private — so it comes first.
  if (seller.officialPartner !== true) return `the "${GOPLUS_HANDLE}" storefront (${seller.id}) is not marked an official partner yet — run  bun --env-file=.env scripts/set-official-partner.mjs goplus --apply  first`
  return null
}

/** Below this many live rows the share guard proves nothing (a first run, a test); at or above it, it applies. Low on
 *  purpose (a reviewer's catch): 99 live rooms and a broken read keeping 1 must refuse too. */
export const GOPLUS_EXPIRY_GUARD_FLOOR = 20
/** The share of the LIVE rows that must survive the expiry, or it reads as a broken read and refuses. */
export const GOPLUS_EXPIRY_MIN_SHARE = 0.6
/**
 * THE AVAILABILITY EXPIRY: every LIVE GoPlus row whose room is not in this run's available set (let, gone from the
 * catalogue, or no longer publishable) → expired. ⛔ Two refusals, both the shape of a broken read or a broken mapper
 * rather than a real week: fewer than GOPLUS_EXPIRY_MIN_SHARE of the live rows SURVIVING (from GOPLUS_EXPIRY_GUARD_FLOOR
 * live rows), or EVERY live row going (from 3). `force` overrides both — for an operator holding independent evidence
 * (GoPlus really did let 40% of its stock in a week).
 * ⚠️ THE SURVIVORS, NEVER THE SIZE OF THE AVAILABLE SET (both reviewers, 2026-10-19): 2,600 live rows and a read of 2,000
 * rooms of which only 1,100 are already live passes a size test (2,000 ≥ 60% of 2,600) and expires 1,500 — exactly what a
 * mapper regression looks like when new stock happens to offset it.
 */
export function planGoplusExpiry(o: { live: readonly { id: string; externalId: string | null }[]; available: ReadonlySet<string>; force: boolean }): { expire: string[]; keep: number; refusal: string | null } {
  // ⛔ ONLY THIS IMPORTER'S ROWS (`goplus:<room id>`): a room GoPlus staff post by hand in eno's editor is theirs, never
  // expired by the feed — and never counted in the guard's share (a reviewer's catch; the importer's query pins it too).
  const ours = o.live.filter((r) => goplusRoomIdOf(r.externalId) !== null)
  const expire = ours.filter((r) => !o.available.has(r.externalId!)).map((r) => r.id)
  const keep = ours.length - expire.length
  let refusal: string | null = null
  if (!o.force && ours.length >= GOPLUS_EXPIRY_GUARD_FLOOR && keep < GOPLUS_EXPIRY_MIN_SHARE * ours.length) {
    refusal = `only ${keep} of the ${ours.length} live GoPlus rows would survive (under ${GOPLUS_EXPIRY_MIN_SHARE * 100}%) — the shape of a broken read or mapper, not a week of lettings; pass --force only with independent evidence`
  } else if (!o.force && ours.length >= 3 && expire.length === ours.length) {
    refusal = `every one of the ${ours.length} live GoPlus rows would expire — refusing; pass --force only with independent evidence`
  }
  return { expire, keep, refusal }
}

/**
 * An --apply run's exit status — the weekly job reads it (scripts/apartments-weekly.sh run_goplus):
 * 2 = a stop (429, a challenge, robots) ended the run early · 3 = the rows were written but the expiry was REFUSED by its
 * guard (alert; no success stamp) · 1 = some row failed on OUR side (an error, an upload, an ISR tombstone) · 0 = all done.
 * A row left out on the SOURCE's photos (too few real ones) is the rule working, not a failure.
 */
export function goplusApplyExitCode(stat: { errored: number; uploadFailed: number; tombstoneFailed: boolean }, stopped: string | null, expiryRefused: boolean): number {
  if (stopped) return 2
  if (expiryRefused) return 3
  return stat.errored + stat.uploadFailed > 0 || stat.tombstoneFailed ? 1 : 0
}

import type { SerializedListingCard } from '@/lib/types'
import { canonicalDistrictSlug } from '@/lib/district-canonical'

// Lean geo helpers (no Leaflet) — safe to import anywhere without pulling the map
// bundle. Prefer stored coordinates; fall back to a deterministic district-based
// guess so every listing has a plottable point.
/**
 * Is this a real point on earth, or a zero that a writer left behind?
 *
 * ⚠️ (0, 0) is "Null Island" — open ocean in the Gulf of Guinea, ~1,600km off Ghana. It is
 * never a real eno.vn location, and it arrives whenever something defaults a missing
 * coordinate to 0 instead of null: importers, seeders, and any listing whose category has
 * no meaningful place at all (a visa service is not *somewhere*). On 2026-07-22 EIGHT of
 * 24 live listings sat at (0,0).
 *
 * The damage is not limited to those listings. `typeof lat === 'number'` is true for 0, so
 * the district fallback below was skipped and the pin was plotted mid-Atlantic — and one
 * such pin in a result set drags the explorer map's fitBounds across the entire planet,
 * zooming every OTHER listing into invisibility. One bad row broke the map for all of them.
 */
export function hasRealCoords(lat: number | null | undefined, lng: number | null | undefined): boolean {
  if (typeof lat !== 'number' || typeof lng !== 'number') return false
  if (!Number.isFinite(lat) || !Number.isFinite(lng)) return false
  if (lat === 0 && lng === 0) return false
  // Out-of-range values can only be corrupt; plotting them throws inside Leaflet.
  return lat >= -90 && lat <= 90 && lng >= -180 && lng <= 180
}


/**
 * City/province → a point in that city, for listings that carry no stored coordinate.
 *
 * ⛔ THIS TABLE REPLACED A THREE-CITY `if` CHAIN THAT MATCHED ALMOST NOTHING. It tested
 * `city.includes('hanoi')` and `city.includes('danang')` — no space — while every city in the
 * database is written with one: 'Ha Noi', 'Da Nang', 'Nha Trang', 'Phu Quoc', 'Hai Phong'. Not one
 * of them matched, so EVERY listing without a stored coordinate fell through to the Ho Chi Minh
 * City default. Measured on production 2026-08-24: seventeen partner tickets in Phu Quoc, Nha
 * Trang, Hoi An, Hai Phong, Nghe An and Ha Tinh were all pinned in Saigon, on top of the thirty
 * visa listings that genuinely are there. The map was confidently, invisibly wrong.
 *
 * ⚠️ KEYS ARE NORMALISED (see `normalizePlace`): lowercased, diacritics stripped, punctuation and
 * spaces removed. So one key 'hanoi' answers 'Ha Noi', 'Hà Nội', 'HANOI' and 'ha-noi' alike. That
 * is the whole reason the old chain failed, and matching on a normalised form is what stops the
 * next spelling from silently reintroducing it.
 *
 * ⚠️ PROVINCES AND THEIR CAPITALS SHARE AN ENTRY where a listing may carry either — a seller in
 * Vinh writes 'Nghe An' as often as 'Vinh'. The point is the city, which is what a map pin means.
 */
const PLACE_COORDS: Record<string, readonly [number, number]> = {
  hochiminhcity: [10.7769, 106.7009], hochiminh: [10.7769, 106.7009], saigon: [10.7769, 106.7009], tphcm: [10.7769, 106.7009],
  hanoi: [21.0285, 105.8542],
  danang: [16.0471, 108.2068],
  haiphong: [20.8449, 106.6881],
  cantho: [10.0452, 105.7469],
  nhatrang: [12.2388, 109.1967], khanhhoa: [12.2388, 109.1967],
  dalat: [11.9404, 108.4583], lamdong: [11.9404, 108.4583],
  hue: [16.4637, 107.5909], thuathienhue: [16.4637, 107.5909],
  hoian: [15.8801, 108.3380],
  quangnam: [15.5394, 108.0191],
  phuquoc: [10.2270, 103.9670], kiengiang: [10.0125, 105.0809],
  vungtau: [10.3460, 107.0843], bariavungtau: [10.3460, 107.0843],
  quynhon: [13.7829, 109.2196], binhdinh: [13.7829, 109.2196],
  vinh: [18.6733, 105.6922], nghean: [18.6733, 105.6922],
  hatinh: [18.3559, 105.8877],
  thanhhoa: [19.8067, 105.7852],
  quangninh: [20.9599, 107.0448], halong: [20.9599, 107.0448],
  hungyen: [20.6464, 106.0511],
  bacninh: [21.1861, 106.0763],
  binhduong: [11.0000, 106.6500], thudaumot: [11.0000, 106.6500],
  dongnai: [10.9453, 106.8133], bienhoa: [10.9453, 106.8133],
  buonmathuot: [12.6667, 108.0500], daklak: [12.6667, 108.0500],
  phanthiet: [10.9333, 108.1000], binhthuan: [10.9333, 108.1000],
  sapa: [22.3364, 103.8438], laocai: [22.4809, 103.9755],
  ninhbinh: [20.2506, 105.9744],
  camranh: [11.9214, 109.1591],
  conda: [8.6833, 106.6000], condao: [8.6833, 106.6000],
}

/**
 * Lowercase, strip Vietnamese diacritics, drop everything that is not a letter or digit.
 * 'Hà Nội', 'Ha Noi', 'ha-noi' and 'HANOI' all collapse to 'hanoi'.
 * ⚠️ đ/Đ NEEDS ITS OWN RULE — it is a distinct letter, not a d with a mark, so NFD leaves it
 * alone and 'Đà Nẵng' would normalise to 'đanang' and miss.
 */
export function normalizePlace(value: string | null | undefined): string {
  return (value || '')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[đĐ]/g, 'd')
    .toLowerCase()
    .replace(/[^a-z0-9]/g, '')
}

/**
 * ⛔ EVERY CURATED HCMC DISTRICT HAS A CENTRE (owner, 2026-10-29: "rentals map sorting is wrong i select thu duc city it
 * selects many other places"). The ten hand keys in placeCoordinates know spellings like "thuduc" but not "TP. Thủ Đức"
 * (→ "tpthuduc"), "Quận Tân Bình" or "Huyện Nhà Bè", so every such row WITHOUT a stored point fell back to the city
 * centre — Nguyễn Huệ, District 1: measured that day, 125 of the 382 Thủ Đức rentals and 877 of 3,699 live rentals
 * (24%) were drawn on that one spot, and a Thủ Đức filter fitted the map out to District 1. The district text now goes
 * through the same canonicaliser the district chips use (district-canonical.ts), keyed by curated slug.
 * Each centre is the area centroid of the outline the map itself draws for it (/api/geo/boundary, kind=district,
 * measured 2026-10-30; every one checked to lie inside its outline). Districts 2, 7 and 9 have no outline there (2 and 9
 * merged into Thủ Đức in 2021), and Thủ Đức keeps the hand key's point: theirs are the hand points, kept as they were.
 */
const HCMC_DISTRICT_CENTRES: Record<string, readonly [number, number]> = {
  // The hand key's point, so "Thủ Đức" and "TP. Thủ Đức" land on ONE spot (review, codex — the outline's centroid,
  // 10.8203, 106.7895, sat 4 km from it).
  'thu-duc': [10.8500, 106.7700],
  d1: [10.7762, 106.6972], d2: [10.8016, 106.7368], d3: [10.7815, 106.6828], d4: [10.7585, 106.7055],
  d5: [10.7549, 106.6694], d6: [10.7459, 106.6353], d7: [10.7226, 106.7271], d8: [10.7245, 106.6405],
  d9: [10.8428, 106.8287], d10: [10.7724, 106.6683], d11: [10.7641, 106.6477], d12: [10.8646, 106.6570],
  'binh-tan': [10.7647, 106.5975], 'binh-thanh': [10.8121, 106.7162], 'go-vap': [10.8383, 106.6674],
  'phu-nhuan': [10.8003, 106.6782], 'tan-binh': [10.8088, 106.6524], 'tan-phu': [10.7926, 106.6269],
  'binh-chanh': [10.7338, 106.5759], 'can-gio': [10.5162, 106.8715], 'cu-chi': [11.0097, 106.5107],
  'hoc-mon': [10.8858, 106.5898], 'nha-be': [10.6543, 106.7305],
}

/**
 * The point to plot a listing on when it has no stored coordinate, and whether we actually
 * recognised the place.
 *
 * ⚠️ `matched: false` MEANS THE PIN IS A GUESS. It is still Ho Chi Minh City — changing the
 * fallback to "no pin" would make listings vanish from the map, which is a product decision and
 * not this fix — but callers can now TELL, which they could not before, and a test can assert
 * that our own cities are all recognised.
 */
export function placeCoordinates(city: string | null | undefined, district?: string | null) {
  const cityKey = normalizePlace(city)
  const districtKey = normalizePlace(district)

  // District refinements, kept from the original: within the three biggest cities a district is
  // a materially better pin than the city centre.
  const DISTRICTS: Record<string, readonly [number, number]> = {
    tayho: [21.0718, 105.8152], hoankiem: [21.0285, 105.8522], caugiay: [21.0264, 105.7977],
    sontra: [16.0820, 108.2435], nguhanhson: [16.0279, 108.2494], haichau: [16.0594, 108.2199],
    district2: [10.8016, 106.7368], quan2: [10.8016, 106.7368], thaodien: [10.8016, 106.7368],
    binhthanh: [10.7981, 106.7061],
    district1: [10.7769, 106.7009], quan1: [10.7769, 106.7009],
    district7: [10.7226, 106.7271], quan7: [10.7226, 106.7271], phumyhung: [10.7226, 106.7271],
    thuduc: [10.8500, 106.7700],
  }
  // The hand keys first (they also know a few wards — Thảo Điền, Phú Mỹ Hưng), then every curated HCMC district by its
  // canonical slug. Still only inside its own city — the guard below.
  const byDistrict = districtKey ? (DISTRICTS[districtKey] ?? (district ? HCMC_DISTRICT_CENTRES[canonicalDistrictSlug(district)] : undefined)) : undefined
  const byCity = PLACE_COORDS[cityKey]
  // ⚠️ THE DISTRICT ONLY WINS INSIDE ITS OWN CITY. 'District 1' in Da Nang is not Saigon's
  // District 1, and a global district lookup would teleport the pin 600km.
  const districtBelongsHere = !byCity || !byDistrict ? false
    : Math.abs(byCity[0] - byDistrict[0]) < 0.6 && Math.abs(byCity[1] - byDistrict[1]) < 0.6
  const point = (districtBelongsHere ? byDistrict : byCity) ?? PLACE_COORDS.hochiminhcity
  return { lat: point[0], lng: point[1], matched: Boolean(byCity), byDistrict: districtBelongsHere }
}

/**
 * THE AREA A LISTING WITHOUT A STORED COORDINATE IS IN — drawn as a circle, never as a pin (owner,
 * 2026-09-30, P-MAP). A pin says "here"; for these rows all we know is the district or the city, and
 * `getListingCoordinates` jitters the centroid by ±1km so pins do not stack — a precise-looking point
 * that is not the item's place. The circle is centred on the UNJITTERED centroid and sized to the
 * level we actually matched: ~1.5km for a known district, ~4km for a city.
 * ⚠️ null WHEN THE CITY IS NOT RECOGNISED. placeCoordinates then falls back to Ho Chi Minh City, and
 * an area drawn there would be exactly the confident wrong answer this replaces — show no map.
 */
export function approximateArea(listing: { city?: string | null; district?: string | null }): { lat: number; lng: number; radiusM: number } | null {
  const p = placeCoordinates(listing.city, listing.district)
  if (!p.matched) return null
  return { lat: p.lat, lng: p.lng, radiusM: p.byDistrict ? 1500 : 4000 }
}

/**
 * THE WARD TO OUTLINE, for a listing whose district no hand point places (owner 2026-12-10, a seller in Hội An whose map
 * showed the Đà Nẵng city centre): its name and province, for the listing page to ask /api/geo/boundary and draw the
 * ward's own area (geo-boundary.ts outlineArea). null when there is no district, when it only repeats the city
 * ("Đà Nẵng, Đà Nẵng"), when the city is not one we know (approximateArea draws no map then), or when a hand point
 * already places it — those keep their point, as before.
 * ⚠️ A pre-2025 district name that is now also a ward's ("Long Biên", "Cẩm Lệ") is drawn as that ward: a part of the old
 * district rather than all of it, which is still inside it — where the city centre was not.
 */
export function unplacedWard(listing: { city?: string | null; district?: string | null }): { name: string; province: string } | null {
  const name = listing.district?.trim()
  const province = listing.city?.trim()
  if (!name || !province || normalizePlace(name) === normalizePlace(province)) return null
  const p = placeCoordinates(province, name)
  return p.matched && !p.byDistrict ? { name, province } : null
}

/** The key a ward's area is filed under for the browse map (`wardAreas`, /api/geo/ward-areas): city and ward, each normalised. */
export function wardAreaKey(city: string | null | undefined, district: string | null | undefined): string {
  return `${normalizePlace(city)}|${normalizePlace(district)}`
}

/**
 * Where to draw a listing's pin. `wardAreas` (the browse map, from /api/geo/ward-areas): the centres of the wards no hand point
 * places, so a listing in Hội An is pinned in Hội An and not on the Đà Nẵng city centre (owner 2026-12-10, a seller's report).
 */
export function getListingCoordinates(
  listing: Pick<SerializedListingCard, 'id' | 'lat' | 'lng' | 'city' | 'district'>,
  wardAreas?: Readonly<Record<string, { lat: number; lng: number }>> | null,
) {
  if (hasRealCoords(listing.lat, listing.lng)) {
    return { lat: listing.lat as number, lng: listing.lng as number }
  }

  const area = wardAreas && listing.district ? wardAreas[wardAreaKey(listing.city, listing.district)] : undefined
  const { lat: baseLat, lng: baseLng } = area ?? placeCoordinates(listing.city, listing.district)

  // A deterministic per-listing offset (≈±1km) so several listings in one city do not stack into
  // a single unclickable pin. Derived from the id, so it never moves — in particular it does NOT
  // change when the feed is re-sorted, which is what makes a pin's position trustworthy.
  const idHash = listing.id.split('').reduce((acc, char) => acc + char.charCodeAt(0), 0)
  const latOffset = ((idHash % 20) - 10) * 0.0009
  const lngOffset = (((idHash >> 2) % 20) - 10) * 0.0009
  return { lat: baseLat + latOffset, lng: baseLng + lngOffset }
}

/** Great-circle distance in km between two {lat,lng} points (Haversine). */
export function haversineKm(a: { lat: number; lng: number }, b: { lat: number; lng: number }): number {
  const R = 6371
  const dLat = ((b.lat - a.lat) * Math.PI) / 180
  const dLng = ((b.lng - a.lng) * Math.PI) / 180
  const la1 = (a.lat * Math.PI) / 180
  const la2 = (b.lat * Math.PI) / 180
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(la1) * Math.cos(la2) * Math.sin(dLng / 2) ** 2
  return 2 * R * Math.asin(Math.sqrt(h))
}

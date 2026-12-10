import 'server-only'
import vnUnits from '@/data/vn-units.json'
import { normalizePlace } from '@/lib/geo'

/**
 * IS THIS A WARD OF THAT PROVINCE — the 3,321 wards of data/vn-units.json, in both spellings, built on first use and kept
 * for the life of the process. Shared by /api/geo/boundary (its allow-list: every name it sends OSM must be a real ward
 * IN that province, never any ward with any province — sweep 2026-10-22) and the listing page, which asks for a ward's
 * outline only when the answer here is yes (owner 2026-12-10), so a district that is not a ward ("Bắc Từ Liêm") costs no
 * request at all.
 * ⚠️ SERVER ONLY: the dataset is ~190 KB.
 */
const fold = (v: string) => v.normalize('NFC').trim().toLowerCase()

type Unit = { name: string; nameEn?: string; wards?: { name: string; nameEn: string }[] }

let provinceNames: Set<string> | undefined
// `province|ward` (each spelling) → the ward's vn-units Vietnamese name.
let wardPairs: Map<string, string> | undefined

/** One of the 34 provinces, by its Vietnamese or English name. */
export function isKnownProvince(province: string): boolean {
  if (!provinceNames) {
    provinceNames = new Set<string>()
    for (const p of vnUnits as Unit[]) {
      provinceNames.add(fold(p.name))
      if (p.nameEn) provinceNames.add(fold(p.nameEn))
    }
  }
  return provinceNames.has(fold(province))
}

/**
 * The ward's own Vietnamese name when `name` is a ward of that province (either spelling of each), else null. One name per
 * ward, so "Hoi An" and "Hội An" share one cached outline (Opus gate 2026-12-10).
 */
export function wardOf(name: string, province: string): string | null {
  if (!wardPairs) {
    wardPairs = new Map<string, string>()
    for (const p of vnUnits as Unit[]) {
      for (const pn of [p.name, p.nameEn].filter((v): v is string => !!v)) {
        for (const w of p.wards ?? []) { wardPairs.set(`${fold(pn)}|${fold(w.name)}`, w.name); wardPairs.set(`${fold(pn)}|${fold(w.nameEn)}`, w.name) }
      }
    }
  }
  return wardPairs.get(`${fold(province)}|${fold(name)}`) ?? null
}

/** A ward of that province — each name in either spelling. */
export function isWardOf(name: string, province: string): boolean {
  return wardOf(name, province) !== null
}

/**
 * OTHER NAMES A STORED `Listing.city` USES FOR A PROVINCE (owner 2026-12-10): the partner API's "Ho Chi Minh City", "Saigon",
 * a city named for its province ("Nha Trang", "Phú Quốc"), and the provinces Vietnam's 2025 reform merged away (Resolution
 * 202/2025/QH15: "Quảng Nam" is Đà Nẵng now, "Bình Dương" Hồ Chí Minh). Keys and targets are normalizePlace forms; the
 * target is a province's English name.
 */
export const PROVINCE_ALIASES: Readonly<Record<string, string>> = {
  hochiminhcity: 'hochiminh', tphochiminh: 'hochiminh', thanhphohochiminh: 'hochiminh', tphcm: 'hochiminh', hcm: 'hochiminh', hcmc: 'hochiminh', saigon: 'hochiminh',
  binhduong: 'hochiminh', thudaumot: 'hochiminh', bariavungtau: 'hochiminh', vungtau: 'hochiminh',
  hanoi: 'hanoi', tphanoi: 'hanoi', thanhphohanoi: 'hanoi',
  quangnam: 'danang', hoian: 'danang', tamky: 'danang',
  haiduong: 'haiphong', thuathienhue: 'hue',
  soctrang: 'cantho', haugiang: 'cantho',
  nhatrang: 'khanhhoa', camranh: 'khanhhoa', ninhthuan: 'khanhhoa', phanrangthapcham: 'khanhhoa',
  dalat: 'lamdong', daknong: 'lamdong', binhthuan: 'lamdong', phanthiet: 'lamdong',
  buonmathuot: 'daklak', phuyen: 'daklak', tuyhoa: 'daklak',
  binhdinh: 'gialai', quynhon: 'gialai', pleiku: 'gialai',
  kontum: 'quangngai', quangbinh: 'quangtri', donghoi: 'quangtri',
  kiengiang: 'angiang', phuquoc: 'angiang', rachgia: 'angiang',
  bienhoa: 'dongnai', binhphuoc: 'dongnai', longan: 'tayninh',
  bentre: 'vinhlong', travinh: 'vinhlong', tiengiang: 'dongthap', mytho: 'dongthap', baclieu: 'camau',
  hanam: 'ninhbinh', namdinh: 'ninhbinh', thaibinh: 'hungyen', bacgiang: 'bacninh',
  vinhphuc: 'phutho', hoabinh: 'phutho', backan: 'thainguyen', yenbai: 'laocai', sapa: 'laocai', hagiang: 'tuyenquang',
  halong: 'quangninh', vinh: 'nghean',
}

let provinceByKey: Map<string, string> | undefined

/** The vn-units province (its Vietnamese name) a stored city names, or null. */
export function provinceOf(city: string | null | undefined): string | null {
  if (!provinceByKey) {
    provinceByKey = new Map<string, string>()
    for (const p of vnUnits as Unit[]) {
      provinceByKey.set(normalizePlace(p.name), p.name)
      if (p.nameEn) provinceByKey.set(normalizePlace(p.nameEn), p.name)
    }
  }
  const k = normalizePlace(city)
  if (!k) return null
  return provinceByKey.get(k) ?? provinceByKey.get(PROVINCE_ALIASES[k] ?? '') ?? null
}

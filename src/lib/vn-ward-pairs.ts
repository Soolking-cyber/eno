import 'server-only'
import vnUnits from '@/data/vn-units.json'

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
let wardPairs: Set<string> | undefined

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

/** A ward of that province — each name in either spelling. */
export function isWardOf(name: string, province: string): boolean {
  if (!wardPairs) {
    wardPairs = new Set<string>()
    for (const p of vnUnits as Unit[]) {
      for (const pn of [p.name, p.nameEn].filter((v): v is string => !!v)) {
        for (const w of p.wards ?? []) { wardPairs.add(`${fold(pn)}|${fold(w.name)}`); wardPairs.add(`${fold(pn)}|${fold(w.nameEn)}`) }
      }
    }
  }
  return wardPairs.has(`${fold(province)}|${fold(name)}`)
}

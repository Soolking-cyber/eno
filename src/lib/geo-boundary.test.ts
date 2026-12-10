import { describe, expect, it } from 'vitest'
import {
  boundaryCacheKey,
  countPoints,
  districtQueryAliases,
  districtQueryCandidates,
  outlineArea,
  pickBoundary,
  simplifyGeometry,
  simplifyRing,
  type OsmResult,
} from './geo-boundary'

const poly = (coords: unknown) => ({ type: 'Polygon', coordinates: coords })

describe('pickBoundary', () => {
  /**
   * ⛔ THESE ARE THE ACTUAL COLLISIONS, measured against the live Nominatim API before this code
   * existed: "Phường Thảo Điền" returns a landuse point, "Phường Bến Nghé" a customs office, and
   * "Thành phố Thủ Đức" a university. `results[0]` would have outlined a car park and called it a
   * ward, and nothing on screen would have said otherwise.
   */
  it('ignores a landuse, an office and a campus in favour of the admin boundary', () => {
    const results: OsmResult[] = [
      { category: 'landuse', type: 'residential', geojson: { type: 'Point', coordinates: [0, 0] } },
      { category: 'office', type: 'government', geojson: { type: 'Polygon', coordinates: [] } },
      { category: 'amenity', type: 'university', geojson: { type: 'Polygon', coordinates: [] } },
      { category: 'boundary', type: 'administrative', display_name: 'Phường An Khánh', geojson: poly([]) },
    ]
    expect(pickBoundary(results, 'ward')?.display_name).toBe('Phường An Khánh')
  })

  it('refuses a boundary that has no polygon to draw', () => {
    expect(pickBoundary([{ category: 'boundary', type: 'administrative', geojson: { type: 'Point', coordinates: [0, 0] } }], 'ward')).toBeNull()
    expect(pickBoundary([{ category: 'boundary', type: 'administrative', geojson: null }], 'ward')).toBeNull()
  })

  /**
   * ⚠️ `historic` IS ACCEPTED FOR DISTRICTS AND REFUSED FOR WARDS. The 2025 reform abolished
   * districts, so OSM carries "Quận 1" and "Bình Thạnh" as `boundary=historic` — which is still the
   * vocabulary this marketplace's listings use. Both plan reviewers predicted districts would be
   * unmatchable; refusing historic would have thrown away 10 of the 19 that actually work.
   */
  it('accepts a historic boundary for a district', () => {
    const r: OsmResult[] = [{ category: 'boundary', type: 'historic', display_name: 'Quận 1', geojson: poly([]) }]
    expect(pickBoundary(r, 'district')?.display_name).toBe('Quận 1')
    expect(pickBoundary(r, 'ward')).toBeNull()
  })

  it('prefers a current administrative area over a historic one', () => {
    const r: OsmResult[] = [
      { category: 'boundary', type: 'historic', display_name: 'old', geojson: poly([]) },
      { category: 'boundary', type: 'administrative', display_name: 'current', geojson: poly([]) },
    ]
    expect(pickBoundary(r, 'district')?.display_name).toBe('current')
  })

  /**
   * ⛔ A CORRECTLY-TYPED OUTLINE OF THE WRONG PLACE IS STILL A GUESS, which is what the name check
   * is for. Both reviewers noted the type and geometry tests say "this is an administrative area",
   * not "this is THE area you asked for" — the enclosing province would pass the first and fail the
   * second.
   */
  it('refuses an administrative area that is not the one asked for', () => {
    const r: OsmResult[] = [
      { category: 'boundary', type: 'administrative', display_name: 'Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]) },
    ]
    expect(pickBoundary(r, 'district', 'Quận 1')).toBeNull()
    expect(pickBoundary(r, 'district')).not.toBeNull() // without an expectation, unchanged
  })

  it('matches the right area despite diacritics and a long display name', () => {
    const r: OsmResult[] = [
      { category: 'boundary', type: 'historic', display_name: 'Quận 1, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]) },
    ]
    expect(pickBoundary(r, 'district', 'Quan 1')?.type).toBe('historic')
    expect(pickBoundary(r, 'district', 'Quận 1')?.type).toBe('historic')
  })

  /**
   * ⛔ THE TWO LOOK-ALIKES THE ABOLISHED DISTRICTS ACTUALLY RETURN, probed against the live API on
   * 2026-09-24 when `d2`/`d9` were added to the curated list. Neither Quận 2 nor Quận 9 has had an
   * administrative boundary since the 2021 merger into Thủ Đức, and the country-scoped fallback
   * (see `districtQueryCandidates`) reaches nationwide — so these are exactly what it finds:
   * a NEIGHBOURHOOD 600km away in Hội An, and a MEKONG DELTA MILITARY REGION. Outlining either as
   * a Saigon district would be the "outline that is a guess" this module exists to refuse, and the
   * name check is the only thing between us and the first one (it is a real `administrative`
   * boundary with real geometry). Pinned so a future loosening of that check fails here.
   */
  it('refuses the real look-alikes for the abolished districts', () => {
    const hoiAn: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Tổ dân phố Quan Châu 2, Phường Hòa Xuân, Hội An, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(hoiAn, 'district', 'Quận 2', 'Hồ Chí Minh')).toBeNull()

    const militaryRegion: OsmResult[] = [{
      category: 'boundary', type: 'military_district',
      display_name: 'Quân khu 9, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(militaryRegion, 'district', 'Quận 9', 'Hồ Chí Minh')).toBeNull()

    /**
     * ⚠️ THE POSITIVE CONTROL, without which the two rejections above prove nothing (reviewer): the
     * fixtures carry EMPTY geometry, so if `pickBoundary` refused them for their coordinates rather
     * than their NAME and TYPE, the test would pass while testing nothing. The same empty polygon,
     * correctly named and typed, must be accepted.
     */
    const realOne: OsmResult[] = [{
      category: 'boundary', type: 'historic',
      display_name: 'Quận 2, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(realOne, 'district', 'Quận 2', 'Hồ Chí Minh')).not.toBeNull()
  })

  /**
   * ⛔ THE 2025-REFORM BUG THIS GUARD EXISTS FOR, and it was outlining nine of twenty-two districts
   * wrong in production. The reform abolished HCMC's districts and reused their names for new
   * WARDS, so a bare-name lookup now returns a current unit of the same name: measured against the
   * live API, "Bình Thạnh" returns `Phường Bình Thạnh` (3.3 km² against the district's 20.8) and
   * "Củ Chi" returns `Ấp Củ Chi`, a HAMLET (0.7 km² against 434.7). Both are real `administrative`
   * boundaries with real geometry and exactly the right name, so every other check here passed them.
   */
  it('refuses a ward or hamlet that answers to a district name', () => {
    const ward: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Phường Bình Thạnh, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(ward, 'district', 'Bình Thạnh', 'Hồ Chí Minh')).toBeNull()

    const hamlet: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Ấp Củ Chi, Xã Tân An Hội, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(hamlet, 'district', 'Củ Chi', 'Hồ Chí Minh')).toBeNull()

    // …while the real district, which announces itself as one, is still accepted.
    const district: OsmResult[] = [{
      category: 'boundary', type: 'historic',
      display_name: 'Quận Bình Thạnh, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(district, 'district', 'Bình Thạnh', 'Hồ Chí Minh')).not.toBeNull()
  })

  /**
   * ⛔ A TOWNLET IS COMMUNE-LEVEL AND EVERY RURAL DISTRICT HAS ONE WITH ITS EXACT NAME. Three
   * reviewers found `thị trấn` missing from the guard independently: it would have cleared both the
   * guard and the name check on the bare-name fallback candidate, outlining a ~10 km² town as a
   * 434.7 km² huyện — the same bug one candidate later.
   * ⚠️ `Thị xã` is the opposite case and MUST still pass: it is a district-level town, not a commune.
   */
  it('refuses a thị trấn for a district, but still accepts a thị xã', () => {
    const townlet: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Thị trấn Củ Chi, Huyện Củ Chi, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(townlet, 'district', 'Củ Chi', 'Hồ Chí Minh')).toBeNull()

    const town: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Thị xã Bến Cát, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(town, 'district', 'Bến Cát', 'Hồ Chí Minh')).not.toBeNull()
  })

  /** ⚠️ A WARD LOOKUP must still accept a ward — the guard is scoped to `kind === 'district'`. */
  it('still accepts a ward when a ward is what was asked for', () => {
    const ward: OsmResult[] = [{
      category: 'boundary', type: 'administrative',
      display_name: 'Phường An Khánh, Thành phố Hồ Chí Minh, Việt Nam', geojson: poly([]),
    }]
    expect(pickBoundary(ward, 'ward', 'An Khánh', 'Hồ Chí Minh')).not.toBeNull()
  })

  /** No match is a real answer: the map must draw nothing rather than draw a guess. */
  it('returns null when nothing is an administrative area', () => {
    expect(pickBoundary([], 'ward')).toBeNull()
    expect(pickBoundary([{ category: 'place', type: 'suburb', geojson: poly([]) }], 'ward')).toBeNull()
    expect(pickBoundary([{ category: 'boundary', type: 'postal_code', geojson: poly([]) }], 'district')).toBeNull()
  })
})

describe('simplifyRing', () => {
  it('drops points that sit on the line between their neighbours', () => {
    const straight: [number, number][] = [[0, 0], [1, 1], [2, 2], [3, 3], [4, 4]]
    expect(simplifyRing(straight, 0.0002)).toEqual([[0, 0], [4, 4]])
  })

  it('keeps a corner that carries the shape', () => {
    const corner: [number, number][] = [[0, 0], [1, 0], [1, 1]]
    expect(simplifyRing(corner, 0.0002)).toEqual(corner)
  })

  it('never drops the endpoints', () => {
    const r: [number, number][] = [[0, 0], [0.5, 0.00001], [1, 0]]
    const s = simplifyRing(r, 0.0002)
    expect(s[0]).toEqual([0, 0])
    expect(s[s.length - 1]).toEqual([1, 0])
  })
})

describe('simplifyGeometry', () => {
  /** A square with 200 collinear points per side is the shape OSM actually sends. */
  const denseSquare = (): [number, number][] => {
    const pts: [number, number][] = []
    for (let i = 0; i <= 200; i++) pts.push([i / 200, 0])
    for (let i = 0; i <= 200; i++) pts.push([1, i / 200])
    for (let i = 0; i <= 200; i++) pts.push([1 - i / 200, 1])
    for (let i = 0; i <= 200; i++) pts.push([0, 1 - i / 200])
    return pts
  }

  it('collapses a dense outline to its corners', () => {
    const before = poly([denseSquare()])
    const after = simplifyGeometry(before, 0.0002)!
    expect(countPoints(after)).toBeLessThan(20)
    expect(countPoints(before)).toBeGreaterThan(700)
  })

  it('keeps every ring closed', () => {
    const after = simplifyGeometry(poly([denseSquare()]), 0.0002)!
    const ring = (after.coordinates as [number, number][][])[0]
    expect(ring[0]).toEqual(ring[ring.length - 1])
  })

  /**
   * ⛔ A RING THAT WOULD COLLAPSE TO A LINE IS KEPT WHOLE. Simplifying a small island down to two
   * points renders as a hairline scratched across the map, which looks like a rendering bug rather
   * than a small island.
   */
  it('does not reduce a small island to a line', () => {
    const island: [number, number][] = [[0, 0], [0.00001, 0], [0.00001, 0.00001], [0, 0.00001], [0, 0]]
    const after = simplifyGeometry(poly([island]), 0.01)!
    expect((after.coordinates as unknown[][])[0].length).toBeGreaterThanOrEqual(4)
  })

  it('handles a MultiPolygon, which is what an area with islands returns', () => {
    const after = simplifyGeometry({ type: 'MultiPolygon', coordinates: [[denseSquare()], [denseSquare()]] }, 0.0002)!
    expect(after.type).toBe('MultiPolygon')
    expect((after.coordinates as unknown[]).length).toBe(2)
  })

  it('refuses a geometry that is not an area', () => {
    expect(simplifyGeometry({ type: 'Point', coordinates: [0, 0] })).toBeNull()
    expect(simplifyGeometry({})).toBeNull()
  })
})

describe('boundaryCacheKey', () => {
  it('is stable across case, padding and inner whitespace', () => {
    const a = boundaryCacheKey('ward', 'Phường An Khánh', 'Hồ Chí Minh')
    expect(boundaryCacheKey('ward', '  phường   an khánh ', 'hồ chí minh')).toBe(a)
  })
  it('separates the two kinds and the two provinces', () => {
    expect(boundaryCacheKey('ward', 'X', 'P')).not.toBe(boundaryCacheKey('district', 'X', 'P'))
    expect(boundaryCacheKey('ward', 'X', 'P')).not.toBe(boundaryCacheKey('ward', 'X', 'Q'))
  })
})

describe('districtQueryAliases', () => {
  /**
   * ⛔ THE TWO DISTRICTS THIS FUNCTION EXISTS FOR, both measured against the live API on
   * 2026-09-24 before it was written: asking OSM for our display name "Quận 7 (Phú Mỹ Hưng)"
   * returns nothing usable, while "Quận 7" returns a `boundary/historic` polygon; and "Nhà Bè"
   * returns nothing while "Huyện Nhà Bè" returns one.
   */
  it('drops our own parenthetical gloss', () => {
    expect(districtQueryAliases('Quận 7 (Phú Mỹ Hưng)')).toContain('Quận 7')
  })

  it('prefixes a bare rural district the way OSM files it', () => {
    expect(districtQueryAliases('Nhà Bè')).toContain('Huyện Nhà Bè')
  })

  it('spells out our TP abbreviation', () => {
    expect(districtQueryAliases('TP Thủ Đức')).toContain('Thành phố Thủ Đức')
  })

  /**
   * ⛔ THE "EXACT NAME FIRST" RULE IS DEAD FOR BARE NAMES, AND THAT INVERSION IS THE 2025-REFORM FIX.
   * It held while a bare name resolved to the district. It does not now: the reform reused the
   * district names for new wards, so "Bình Thạnh" returns a 3.3km² WARD and "Củ Chi" a 0.7km²
   * HAMLET, while "Quận Bình Thạnh"/"Huyện Củ Chi" return the real 20.8 and 434.7km² districts.
   * A name that already carries its own prefix is still asked for exactly as given.
   */
  it('asks the prefixed forms first for a bare name, and the given name first otherwise', () => {
    for (const n of ['Quận 1', 'Quận 7 (Phú Mỹ Hưng)', 'TP Thủ Đức']) {
      expect(districtQueryAliases(n)[0]).toBe(n)
    }
    const bare = districtQueryAliases('Nhà Bè')
    expect(bare[0]).toBe('Quận Nhà Bè')
    expect(bare).toContain('Huyện Nhà Bè')
    expect(bare).toContain('Nhà Bè')
    expect(bare.indexOf('Nhà Bè')).toBeGreaterThan(bare.indexOf('Huyện Nhà Bè'))
  })

  /**
   * ⛔ BOTH PREFIXES, BECAUSE WHICH ONE A DISTRICT TAKES IS NOT DERIVABLE from the curated list —
   * urban districts are `Quận`, rural ones `Huyện`, and nothing stored says which. Measured: Gò Vấp
   * and Bình Tân are Quận; Củ Chi, Hóc Môn and Bình Chánh are Huyện. Dropping either loses half.
   */
  it('offers Quận, Huyện and Thành phố for a bare name', () => {
    for (const n of ['Gò Vấp', 'Củ Chi', 'Hóc Môn', 'Bình Tân']) {
      const a = districtQueryAliases(n)
      expect(a).toContain(`Quận ${n}`)
      expect(a).toContain(`Huyện ${n}`)
      // ⚠️ A district-level CITY stored without its prefix would otherwise never be asked for in
      // the only form that resolves it (reviewer) — "Thủ Đức" must still reach "Thành phố Thủ Đức".
      expect(a).toContain(`Thành phố ${n}`)
    }
  })

  /** ⚠️ `Thị xã`/`TX` count as ALREADY prefixed — no "Quận Thị xã …" nonsense on top of a town. */
  it('does not prefix a name that already carries a district-level one', () => {
    for (const n of ['Thị xã Bến Cát', 'TX Bến Cát', 'Quận 1', 'TP Thủ Đức']) {
      expect(districtQueryAliases(n)[0]).toBe(n)
      expect(districtQueryAliases(n).some((a) => /^(Quận|Huyện)\s+(Thị xã|TX|Quận|TP)/i.test(a))).toBe(false)
    }
  })

  /**
   * ⚠️ A NAME THAT ALREADY CARRIES A PREFIX MUST NOT GAIN A SECOND ONE. "Huyện Quận 1" would be
   * a nonsense query, and the sixteen districts that already resolve must keep costing exactly
   * one request — the alias path is only for the ones that do not.
   */
  it('does not double-prefix, and leaves a working name alone', () => {
    expect(districtQueryAliases('Quận 1')).toEqual(['Quận 1'])
    expect(districtQueryAliases('Bình Thạnh').some((a) => /^Huyện Huyện/i.test(a))).toBe(false)
    expect(districtQueryAliases('Quận 12').some((a) => /Huyện/i.test(a))).toBe(false)
  })

  it('never repeats a candidate', () => {
    for (const n of ['Quận 1', 'Nhà Bè', 'TP Thủ Đức', 'Quận 7 (Phú Mỹ Hưng)']) {
      const a = districtQueryAliases(n)
      expect(new Set(a.map((x) => x.toLowerCase())).size).toBe(a.length)
    }
  })
})

describe('districtQueryCandidates', () => {
  const qs = (n: string) => districtQueryCandidates(n, 'Hồ Chí Minh').map((c) => c.q)

  /** The province form is right for the eighteen that work, so it must be tried first. */
  it('asks the province before the country', () => {
    const q = qs('Quận 1')
    expect(q[0]).toBe('Quận 1, Hồ Chí Minh')
    expect(q).toContain('Quận 1, Việt Nam')
    expect(q.indexOf('Quận 1, Hồ Chí Minh')).toBeLessThan(q.indexOf('Quận 1, Việt Nam'))
  })

  /**
   * ⛔ THE TWO THE COUNTRY FALLBACK EXISTS FOR, measured 2026-09-24. "Thành phố Thủ Đức" is filed
   * with NO province component ("…, Việt Nam"), and Cần Giờ was moved under Đồng Nai by the 2025
   * reform — so for both, the province-scoped query cannot return the right relation at all.
   */
  it('reaches Thủ Đức and Cần Giờ through the country scope', () => {
    expect(qs('TP Thủ Đức')).toContain('Thành phố Thủ Đức, Việt Nam')
    // ⚠️ Cần Giờ is a huyện, and the country scope is what reaches it since the reform moved it
    // out from under Hồ Chí Minh — both halves matter, so assert the exact pair.
    expect(qs('Cần Giờ')).toContain('Huyện Cần Giờ, Việt Nam')
  })

  /** ⚠️ The wider query must NOT come with a looser name check — `expect` travels with each query. */
  it('carries the expected name on every candidate', () => {
    for (const c of districtQueryCandidates('TP Thủ Đức', 'Hồ Chí Minh')) {
      expect(c.expect).toBeTruthy()
      expect(c.q.startsWith(c.expect)).toBe(true)
    }
  })

  it('never repeats a query and stays bounded', () => {
    for (const n of ['Quận 1', 'TP Thủ Đức', 'Cần Giờ', 'Quận 7 (Phú Mỹ Hưng)']) {
      const q = qs(n)
      expect(new Set(q).size).toBe(q.length)
      expect(q.length).toBeLessThanOrEqual(6)
    }
  })

  /**
   * ⛔ THE COUNTRY SCOPE MUST SURVIVE A NAME WITH MANY ALIASES. A flat "first four" budget let
   * province-scoped queries crowd it out entirely for a three-alias name — deleting the fallback
   * the reform-era districts depend on, then caching the miss for 30 days. Asserted on a synthetic
   * worst case rather than on today's list, because the bug was that nothing enforced the shape.
   */
  it('always reaches the country scope, however many aliases a name generates', () => {
    const many = 'TP Cần Giờ (Rừng Sác)' // parenthetical + TP + bare → the most aliases a name can make
    expect(districtQueryAliases(many).length).toBeGreaterThan(2)
    const q = districtQueryCandidates(many, 'Hồ Chí Minh').map((c) => c.q)
    expect(q.some((x) => x.endsWith(', Hồ Chí Minh'))).toBe(true)
    expect(q.some((x) => x.endsWith(', Việt Nam'))).toBe(true)
  })

  /**
   * ⛔ THE ASSERTION THE PREVIOUS TEST WAS MISSING, AND ALL THREE REVIEWERS FOUND THE GAP. Checking
   * only that both SCOPES appear let a budget that kept [exact, gloss-stripped] pass while silently
   * dropping the administrative-prefix expansion — the one variant OSM actually recognises for the
   * reform-era districts. Assert the useful alias SURVIVES, not merely that four queries exist.
   */
  it('keeps the prefix-expanded alias even when a name generates more than two', () => {
    const q = districtQueryCandidates('TP Cần Giờ (Rừng Sác)', 'Hồ Chí Minh').map((c) => c.q)
    expect(q.some((x) => x.startsWith('Thành phố Cần Giờ'))).toBe(true)
    // …and it must be tried in BOTH scopes, since that is the pair the reform districts need.
    // (The expansion strips the gloss first, so the alias is the clean "Thành phố Cần Giờ".)
    expect(q).toContain('Thành phố Cần Giờ, Hồ Chí Minh')
    expect(q).toContain('Thành phố Cần Giờ, Việt Nam')
  })

  /** A province equal to the country must not produce the same query twice. */
  it('collapses a duplicate scope', () => {
    const q = districtQueryCandidates('Quận 1', 'Việt Nam').map((c) => c.q)
    expect(q).toEqual(['Quận 1, Việt Nam'])
  })
})

describe('outlineArea — the circle a ward takes up (owner 2026-12-10: a Hội An listing drawn on the Đà Nẵng centre)', () => {
  // Hội An ward's live outline box (measured 2026-12-10): lng 108.304–108.361, lat 15.855–15.886.
  const box = (w: number, s: number, e: number, n: number): [number, number][] => [[w, s], [e, s], [e, n], [w, n], [w, s]]
  const hoiAn = box(108.304, 15.855, 108.361, 15.886)

  it('a rectangle: its centre, and the radius of a circle of its area', () => {
    const a = outlineArea({ type: 'Polygon', coordinates: [hoiAn] })!
    expect(a.lat).toBeCloseTo(15.8705, 3)
    expect(a.lng).toBeCloseTo(108.3325, 3)
    // ~6.1 km × ~3.4 km ≈ 20.8 km² → r ≈ 2.57 km
    const areaM2 = (108.361 - 108.304) * 111320 * Math.cos((15.855 * Math.PI) / 180) * (15.886 - 15.855) * 110540
    expect(a.radiusM).toBeGreaterThan(Math.sqrt(areaM2 / Math.PI) * 0.97)
    expect(a.radiusM).toBeLessThan(Math.sqrt(areaM2 / Math.PI) * 1.03)
    // …about 25 km south of the old city-centre point the map used to draw (geo.ts PLACE_COORDS.danang).
    expect(a.lat).toBeLessThan(16.0471 - 0.15)
  })

  it('the winding does not matter', () => {
    const cw = outlineArea({ type: 'Polygon', coordinates: [[...hoiAn].reverse()] })!
    const ccw = outlineArea({ type: 'Polygon', coordinates: [hoiAn] })!
    expect(cw.lat).toBeCloseTo(ccw.lat, 6)
    expect(cw.lng).toBeCloseTo(ccw.lng, 6)
    expect(cw.radiusM).toBe(ccw.radiusM)
  })

  it('a MultiPolygon is weighted by area: the mainland pulls the centre, the island adds its area', () => {
    const main = box(108.0, 15.0, 108.2, 15.2)
    const island = box(108.5, 15.0, 108.52, 15.02)
    const a = outlineArea({ type: 'MultiPolygon', coordinates: [[main], [island]] })!
    const m = outlineArea({ type: 'Polygon', coordinates: [main] })!
    expect(a.lng).toBeGreaterThan(m.lng)
    expect(a.lng).toBeLessThan(m.lng + 0.01)
    expect(a.radiusM).toBeGreaterThan(m.radiusM)
  })

  it('the radius is kept readable for a tiny ward and bounded for a huge commune', () => {
    expect(outlineArea({ type: 'Polygon', coordinates: [box(106.7, 10.77, 106.701, 10.771)] })!.radiusM).toBe(600)
    expect(outlineArea({ type: 'Polygon', coordinates: [box(107.0, 15.0, 108.0, 16.0)] })!.radiusM).toBe(15000)
  })

  it('null for anything it cannot place: no geometry, a point, a degenerate ring, junk, or outside Vietnam', () => {
    expect(outlineArea(null)).toBeNull()
    expect(outlineArea(undefined)).toBeNull()
    expect(outlineArea({ type: 'Point', coordinates: [108.3, 15.8] })).toBeNull()
    expect(outlineArea({ type: 'Polygon', coordinates: [[[108.3, 15.8], [108.4, 15.8], [108.3, 15.8], [108.3, 15.8]]] })).toBeNull()
    expect(outlineArea({ type: 'Polygon', coordinates: 'x' })).toBeNull()
    expect(outlineArea({ type: 'Polygon', coordinates: [[[108.3, 15.8], ['a', 15.9], [108.4, 15.9], [108.3, 15.8]]] })).toBeNull()
    expect(outlineArea({ type: 'Polygon', coordinates: [box(2.0, 48.8, 2.1, 48.9)] })).toBeNull()
  })
})

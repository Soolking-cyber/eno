import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { stripContactInfo } from './contact-strip'
import { containsPhoneNumber, findPhoneSpans } from './phone'
import { containsContactInfo, findContactSpans } from './publish-guard'

const clean = (s: string) => !containsPhoneNumber(s) && !containsContactInfo(s)

describe('stripContactInfo — what a seller wrote, taken out on one tap (2026-11-30)', () => {
  it.each([
    ['Bán xe Wave 2019 giá 12tr. LH 0901 234 567', 'Bán xe Wave 2019 giá 12tr.', ['0901 234 567']],
    ['Cho thuê phòng 25m2 Quận 7, giá 5tr/tháng.\nLiên hệ: 090.123.4567 (Anh Nam)\nCó máy lạnh, wifi.', 'Cho thuê phòng 25m2 Quận 7, giá 5tr/tháng.\n(Anh Nam)\nCó máy lạnh, wifi.', ['090.123.4567']],
    ['iPhone 13 128GB, zalo: 0912345678, ship toàn quốc', 'iPhone 13 128GB, ship toàn quốc', ['zalo: 0912345678']],
    ['Selling sofa, call +84 90 123 4567 or email me at shop@gmail.com', 'Selling sofa', ['+84 90 123 4567', 'shop@gmail.com']],
    ['Nhà 1 trệt 2 lầu DT 5x18 giá 6 tỷ — hotline 028 3823 4567', 'Nhà 1 trệt 2 lầu DT 5x18 giá 6 tỷ', ['028 3823 4567']],
    ['Bàn học giá 500k, xem tại số nhà 123 đường số 7', 'Bàn học giá 500k, xem tại đường số 7', ['số nhà 123']],
    ['Laptop Dell, website www.myshop.vn/laptop', 'Laptop Dell, website', ['www.myshop.vn/laptop']],
    ['Sofa da 3 chỗ, còn mới. More photos on IG @nguyen_shop', 'Sofa da 3 chỗ, còn mới. More photos on IG', ['@nguyen_shop']],
    // The label goes with what it labels, wherever it stands: the seller reads the result before tapping Publish again.
    ['Contact me @nguyen_shop for photos', 'for photos', ['@nguyen_shop']],
    ['Giường 1m6\nSĐT 0901234567\nGiao hàng miễn phí', 'Giường 1m6\nGiao hàng miễn phí', ['0901234567']],
  ])('%j', (input, text, found) => {
    const r = stripContactInfo(input)
    expect(r).toEqual({ text, found })
    expect(clean(r!.text)).toBe(true)
  })

  it('⛔ never eats the listing\'s own numbers: a digit after the phone, prices, sizes, years stay', () => {
    expect(stripContactInfo('Phòng đẹp 0901234567 2 phòng ngủ')?.text).toBe('Phòng đẹp 2 phòng ngủ')
    expect(stripContactInfo('Giá 12.500.000đ, 75m2, đời 2019. LH 0912 345 678')?.text).toBe('Giá 12.500.000đ, 75m2, đời 2019.')
  })

  it('⛔ ALL OR NOTHING: a form with no span (spelled out, obfuscated) gets null, so no button promises a clean text', () => {
    expect(stripContactInfo('Gọi không chín không một hai ba bốn năm sáu bảy')).toBeNull()
    expect(stripContactInfo('Bán tủ lạnh, mail: shop at gmail dot com')).toBeNull()
    // …even beside a number it COULD take out: half-cleaned would bounce on the next tap.
    expect(stripContactInfo('LH 0901234567 hoặc không chín không một hai ba bốn năm sáu bảy')).toBeNull()
  })

  it('a clean text comes back untouched, with nothing found', () => {
    for (const s of [
      'Bán iPhone 13 Pro Max 256GB, pin 89%, máy zin, giá 12.500.000đ',
      'Cho thuê căn hộ 2PN 75m2 Vinhomes Central Park, tầng 15, giá 18 triệu/tháng',
      'Room for rent in District 7, 25 m2, 5.500.000 VND per month incl. wifi',
      'Phòng trọ 20m2 đường số 7, phường An Khánh, giá 4tr',
      'Căn hộ số 12A05 tòa S2.03 Vinhomes Grand Park',
      'Xe Toyota Vios 2018 số tự động, odo 65000km, giá 385 triệu',
      '  indented\n\nand  spaced  ',
    ]) expect(stripContactInfo(s)).toEqual({ text: s, found: [] })
  })

  it('line by line: the seller\'s blank paragraph lines stay, a number split ACROSS lines is left to the seller', () => {
    expect(stripContactInfo('Bàn gỗ 1m2\n\nGiá 900k\n\nLH 0901 234 567')?.text).toBe('Bàn gỗ 1m2\n\nGiá 900k')
    expect(stripContactInfo('Bàn gỗ\n\nLH: 0901 234\n567')).toBeNull()
  })

  it('a label is a whole word: the search window cut mid-word does not read "…xLH" as "LH"', () => {
    const long = `${'a'.repeat(40)}LH 0901234567`
    expect(stripContactInfo(long)?.text).toBe(`${'a'.repeat(40)}LH`)
    expect(stripContactInfo(`${'a'.repeat(40)} LH 0901234567`)?.text).toBe('a'.repeat(40))
  })

  it('lines nobody touched keep the seller\'s own spacing; only the line that lost something is tidied', () => {
    expect(stripContactInfo('Tình trạng:  rất mới\nZalo: 0901234567\n- Có hóa đơn')?.text).toBe('Tình trạng:  rất mới\n- Có hóa đơn')
  })
})

describe('the span finders agree with the screens they mirror', () => {
  it('findPhoneSpans: lazy end, dotted form on the original text, the "+" goes with the number, full-width digits', () => {
    const at = (s: string) => findPhoneSpans(s).map((sp) => s.slice(sp.start, sp.end))
    expect(at('Phòng 0901234567 2 phòng')).toEqual(['0901234567'])
    expect(at('LH 090.123.4567 nhé')).toEqual(['090.123.4567'])
    expect(at('call +84 90 123 4567')).toEqual(['+84 90 123 4567'])
    expect(at('ĐT ０９０１２３４５６７')).toEqual(['０９０１２３４５６７'])
    expect(at('Giá 1.080.000.000, 12.500.000đ, đời 2019')).toEqual([])
  })

  it('findContactSpans: the handle span starts at the "@", not the space before it', () => {
    const s = 'xem @shop.vn nhé'
    expect(findContactSpans(s).map((sp) => s.slice(sp.start, sp.end))).toEqual(['@shop.vn'])
  })
})

describe('⛔ the post wizard names it under the field and offers the removal (source)', () => {
  const wizard = readFileSync(join(__dirname, '../components/marketplace/post-wizard.tsx'), 'utf8')
  it('the title and description notes carry the contact note after the job-text one', () => {
    expect(wizard).toMatch(/const titleNote = \(.*\) \?\? contactNoteFor\(title\)/)
    expect(wizard).toMatch(/const descNote = \(.*\) \?\? contactNoteFor\(description\)/)
  })
  it('both refusal paths flag it — the client screen and the server\'s contact_in_text', () => {
    expect(wizard).toMatch(/countAttempt\('client_contact_in_text'\)\s*setContactFlagged\(true\)/)
    expect(wizard).toContain("if (msg === 'contact_in_text') setContactFlagged(true)")
  })
  it('the button shows only while the removal would leave both fields clean', () => {
    expect(wizard).toMatch(/\{contactFix && \(\s*<Button type="button" variant="outline" size="sm" className="w-fit" onClick=\{applyContactFix\}>/)
    expect(wizard).toContain('if (!ti || !de || ti.found.length + de.found.length === 0) return null')
  })
  it('the title control keeps its id (scrollToMissing)', () => {
    expect(wizard).toContain('id="pw-title"')
  })
})

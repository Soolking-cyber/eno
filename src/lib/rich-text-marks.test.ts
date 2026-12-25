import { describe, expect, it } from 'vitest'
import { richTextGroups } from './rich-text-blocks'

const words = (t: string) => richTextGroups(t).map((g) => (g.kind === 'ul' ? g.items : 'text' in g ? g.text : g))

describe("a seller's marks", () => {
  it('⛔ a mark that carries meaning stays', () => {
    for (const t of ['❌ Pets', '🚫 Smoking', '⛔ No parties', '⚠️ Deposit', '🐶 OK', '🛏 2', '📞 0900', '4⭐ hotel', '3✖4m', 'Airport ➡ District 1', '👨‍👩‍👧 family', '🏳️‍🌈 friendly', 'We ❤️‍🔥 it', '👉🏻 Call first', '📍: Thao Dien', '🏠 12 Nguyen Hue', '5🌟 hotel', 'Spice 🔥🔥🔥', '🚫🔥 inside'])
      expect(words(t), t).toEqual([t])
  })
  it('squares are bullets, at the start of a line and as separators', () => {
    expect(words('▪️ Area 70 m²\n▪️ Pool')).toEqual([['Area 70 m²', 'Pool']])
    expect(words('Home ▪️ 2 bedrooms ▪️ Gym')).toEqual(['Home', ['2 bedrooms', 'Gym']])
    expect(words('▪️▪️ FOR RENT ▪️▪️')).toEqual([['FOR RENT']])
    expect(words('Size 3 ▪ 4')).toEqual(['Size 3 ▪ 4'])
  })
  it('flowers, smiles and hearts after the last word go; anything else there stays', () => {
    expect(words('2 bathrooms☺️💗')).toEqual(['2 bathrooms'])
    expect(words('- Tower B🌿')).toEqual([['Tower B']])
    expect(words('**Tower B 💗**')).toEqual(['**Tower B**'])
    for (const t of ['No pets 🚫', 'We ❤️‍🔥', 'Made with ❤️', 'Colours: red ❤️ blue 💙', 'Rating: 😍', 'Dogs 🐶', 'Hot 🔥']) expect(words(t), t).toEqual([t])
  })
  it('lines opened by ornaments stay separate lines', () => {
    expect(words('✨ Two bedrooms\n✨ New\n🌸 Thao Dien')).toEqual([['Two bedrooms', 'New', 'Thao Dien']])
  })
  it('keeps headings, list markers and bold whole', () => {
    expect(richTextGroups('## 🔹 Amenities')).toEqual([{ kind: 'h', text: 'Amenities' }])
    expect(richTextGroups('## 🔹 Amenities 🔹')).toEqual([{ kind: 'h', text: 'Amenities' }])
    expect(words('**🔸 Deposit 🔸**')).toEqual(['**Deposit**'])
    expect(words('- 🔹 A 🔹 B')).toEqual([['A 🔹 B']])
    expect(words('- ✨ Call')).toEqual([['Call']])
    expect(words('**✨ Deposit**')).toEqual(['**Deposit**'])
  })
  it('a drawn rule is a break; plain text is untouched', () => {
    expect(words('One\n--------\nTwo')).toEqual(['One', 'Two'])
    expect(words('Plain  text')).toEqual(['Plain  text'])
  })
})

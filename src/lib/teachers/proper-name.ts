/** A name typed with no capital at all ("ouazdou abdellah") gets its capitals on a card. Any capital in it: the teacher's own spelling stands. */
export function properName(name: string): string {
  if (name !== name.toLowerCase()) return name
  return name.replace(/(^|[\s-])(\p{L})/gu, (_, before: string, letter: string) => before + letter.toUpperCase())
}

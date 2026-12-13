/**
 * THE "FIND US ON ENO.VN" BADGE a shop puts on its own website, linking to its own storefront (owner, 2026-12-14).
 *
 * ⛔ OPTIONAL, AND NOTHING ON ENO DEPENDS ON IT: no rank, no perk, no listing. Google's spam policies name exchanged links
 * and terms that require one as link spam.
 * ⛔ IT SAYS WHERE THE SHOP IS, NEVER "PARTNER" OR "VERIFIED": the file is public and anyone can paste it, while those words
 * are claims eno makes itself (/partners).
 * The two SVGs are outlines (an <img> cannot load a web font) and the picture itself reads "eno.vn", so the address is written
 * out here too; SIZE is their own width and height.
 */
export const STORE_BADGE_SIZE = { width: 130, height: 48 }

export const storeBadge = (lang: string) =>
  lang === 'vi' ? { src: '/badges/on-eno-vi.svg', alt: 'Có mặt trên eno.vn' } : { src: '/badges/on-eno.svg', alt: 'Find us on eno.vn' }

const escapeAttr = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;')

/** The HTML the shop pastes. `url` is the shop's link as the SERVER gave it (handle-editor.tsx `link`), never rebuilt from
 *  the handle. The picture's address is absolute: the code runs on somebody else's site. */
export function storeBadgeHtml(url: string, lang: string): string {
  const { src, alt } = storeBadge(lang)
  return `<a href="${escapeAttr(url)}"><img src="https://eno.vn${src}" alt="${alt}" width="${STORE_BADGE_SIZE.width}" height="${STORE_BADGE_SIZE.height}"></a>`
}

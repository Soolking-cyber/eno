/**
 * THE PARTNER LOGOS SERVED FROM public/ GO OUT AS WEBP WHERE A PAGE DRAWS THE AVATAR (SEO Site Checkup 2026-11-29, "Modern
 * image format"; owner: "do it if it improves load"). VietKite 17.2 → 9.4 KB, GoPlus 6.9 → 4.0 KB, GMBR 67.7 KB (a 500 px
 * original) → 5.2 KB at 192 px (partner-avatar-logos.test.ts: 192 px covers the 64 px storefront avatar at DPR 3).
 *
 * ⚠️ `Seller.avatarUrl` KEEPS THE PNG: no database write, and anything else that reads the field (an email, an export) still
 * gets a format every client shows. Only ui/avatar swaps it.
 * ⚠️ STAMPED, so next.config.ts's STAMPABLE_STATIC lane serves them `immutable` for a year; avatar-src.test.ts pins each
 * stamp to the bytes on disk — replace a file and that test names the stamp to write here.
 */
export const WEBP_AVATARS: Readonly<Record<string, string>> = {
  '/vietkite-logo.png': '/vietkite-logo.webp?v=4f111243',
  // Owner 2026-11-30 ("full logos"): the swoosh AND the GoPlus wordmark (goplus.com.vn/logo.png, its tagline cut as on the
  // strip), fitted inside the circle; it was the swoosh alone.
  '/goplus-logo.png': '/goplus-logo.webp?v=69acb3b3',
  '/gmbr-logo.png': '/gmbr-logo.webp?v=da64b3c4',
}

/** The URL ui/avatar draws for a stored avatar: its WebP twin when there is one, otherwise the URL itself. */
export function webAvatarSrc(url: string): string {
  return WEBP_AVATARS[url] ?? url
}

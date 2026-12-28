'use client'

import { Button } from '@/components/ui/button'
import { DisclosureItem } from '@/components/ui/disclosure'
import { DISCLOSURE_GROUP } from '@/components/ui/disclosure-group'
import { FrozenUntilNear } from '@/components/ui/frozen-until-near'
import { usePathname } from 'next/navigation'
import { localizedHref } from '@/lib/lang-pinned'
import { useLanguage } from '@/context/language-context'
import { isPostFlowPath } from '@/lib/post-flow-path'
// ⚠️ FORUM_URL IS GONE FROM THIS FILE, goToForum IS NOT. No footer link crosses origin any more,
// but the `forumPath` machinery below stays for a future forum link: goToForum() is a plain same-tab
// hop to the canonical forum host, and in the native apps that hop LEAVES the app for the system
// browser — on purpose: eno.forum is not in allowNavigation (owner decision D18, 2026-10-06). The
// single-use SSO hand-off it used to take (/auth/bridge, /api/auth/forum-handoff) was deleted 2026-10-06.
import { goToForum } from '@/lib/forum-nav'
import { handleExternalClick } from '@/lib/native-browser'
import { COMPANY, OPERATOR_REGISTERED } from '@/lib/site-legal'
import { ANDROID_APP_URL, IOS_APP_URL } from '@/lib/app-store-links'
import { NAV_CATEGORIES } from '@/lib/taxonomy-nav'
import { categoryEntryLabel } from '@/lib/category-entry-label'
import { leadFirst } from '@/lib/category-lead'
import { UNLINKED_CATEGORIES } from '@/lib/retired-categories'
import { FooterStats } from '@/components/marketplace/footer-stats'
import { FooterPreferences } from '@/components/marketplace/footer-preferences'
import { SOCIALS, formatFollowers, type Social } from '@/lib/socials'
import { SERVICES_FOOTER_LINKS } from '@/lib/edition-services-copy'
import { IS_MARKETPLACE, IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { POSTING_IS_FREE } from '@/lib/site-identity'
import { TEACH_HUB_PATH } from '@/lib/teach-guides/hub-path'
import { teacherSurfaceHref } from '@/lib/teachers/host'
import { useSiteHref } from '@/components/marketplace/site-href'
import { filterLinkRel } from '@/lib/filter-link-rel'
import { appPageRel } from '@/lib/noindex-app-links'

/** The two app stores, in the order every "Get the app" surface lists them (src/lib/app-store-links.ts holds the URLs). */
const STORES = [
  { name: 'App Store', href: IOS_APP_URL, os: 'ios' },
  { name: 'Google Play', href: ANDROID_APP_URL, os: 'play' },
] as const

/**
 * One footer entry.
 *
 * ⚠️ TYPED EXPLICITLY RATHER THAN INFERRED, because inference across a heterogeneous array is what
 * broke here: with three shapes of link object in `columns` (plain, +forumPath, +rel), TypeScript
 * widened the optional properties to `unknown`, so `link.rel` failed to typecheck even behind an
 * `'rel' in link` guard. One named type makes every optional property readable directly and keeps
 * the render below free of narrowing tricks.
 */
type FooterLink = {
  label: string
  href: string
  /** Cross-site links only — `noopener`, never nofollow. See src/lib/cross-site-links.ts. A link into a noindex app page gets its rel from appPageRel. */
  rel?: string
  /** eno.forum links only — routes the click through goToForum(): a plain same-tab hop that leaves the apps for the system browser. */
  forumPath?: string
  /** The target page's language where it is not the reader's choice — the English-only teacher library. */
  hrefLang?: string
}

// ── Social brand marks — the mono single-path pattern ─────────────────────────────
// The foundation's brand-glyph policy: third-party social marks render as ONE official
// single-path silhouette filled with currentColor (share-button.tsx is the sibling
// consumer — its FacebookIcon is byte-identical to this one, so the two surfaces can
// never drift apart). This replaces lucide's Facebook/Instagram/Youtube, which are
// DEPRECATED upstream and drew stroke outlines that matched neither the official marks
// nor share-button's filled set. currentColor keeps them on the footer's muted ink →
// hover accent, correct in both themes; multicolor stays reserved for the allowlisted
// marks (Google, Zalo, WhatsApp — icon-language §6), which these are not.
function FacebookIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M24 12.073c0-6.627-5.373-12-12-12s-12 5.373-12 12c0 5.99 4.388 10.954 10.125 11.854v-8.385H7.078v-3.47h3.047V9.43c0-3.007 1.792-4.669 4.533-4.669 1.312 0 2.686.235 2.686.235v2.953H15.83c-1.491 0-1.956.925-1.956 1.874v2.25h3.328l-.532 3.47h-2.796v8.385C19.612 23.027 24 18.062 24 12.073z" /></svg>)
}
function InstagramIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M12 0C8.74 0 8.333.015 7.053.072 5.775.132 4.905.333 4.14.63c-.789.306-1.459.717-2.126 1.384S.935 3.35.63 4.14C.333 4.905.131 5.775.072 7.053.012 8.333 0 8.74 0 12s.015 3.667.072 4.947c.06 1.277.261 2.148.558 2.913.306.788.717 1.459 1.384 2.126.667.666 1.336 1.079 2.126 1.384.766.296 1.636.499 2.913.558C8.333 23.988 8.74 24 12 24s3.667-.015 4.947-.072c1.277-.06 2.148-.262 2.913-.558.788-.306 1.459-.718 2.126-1.384.666-.667 1.079-1.335 1.384-2.126.296-.765.499-1.636.558-2.913.06-1.28.072-1.687.072-4.947s-.015-3.667-.072-4.947c-.06-1.277-.262-2.149-.558-2.913-.306-.789-.718-1.459-1.384-2.126C21.319 1.347 20.651.935 19.86.63c-.765-.297-1.636-.499-2.913-.558C15.667.012 15.26 0 12 0zm0 2.16c3.203 0 3.585.016 4.85.071 1.17.055 1.805.249 2.227.415.562.217.96.477 1.382.896.419.42.679.819.896 1.381.164.422.36 1.057.413 2.227.057 1.266.07 1.646.07 4.85s-.015 3.585-.074 4.85c-.061 1.17-.256 1.805-.421 2.227-.224.562-.479.96-.899 1.382-.419.419-.824.679-1.38.896-.42.164-1.065.36-2.235.413-1.274.057-1.649.07-4.859.07-3.211 0-3.586-.015-4.859-.074-1.171-.061-1.816-.256-2.236-.421-.569-.224-.96-.479-1.379-.899-.421-.419-.69-.824-.9-1.38-.165-.42-.359-1.065-.42-2.235-.045-1.26-.061-1.649-.061-4.844 0-3.196.016-3.586.061-4.861.061-1.17.255-1.814.42-2.234.21-.57.479-.96.9-1.381.419-.419.81-.689 1.379-.898.42-.166 1.051-.361 2.221-.421 1.275-.045 1.65-.06 4.859-.06l.045.03zm0 3.678c-3.405 0-6.162 2.76-6.162 6.162 0 3.405 2.76 6.162 6.162 6.162 3.405 0 6.162-2.76 6.162-6.162 0-3.405-2.76-6.162-6.162-6.162zM12 16c-2.21 0-4-1.79-4-4s1.79-4 4-4 4 1.79 4 4-1.79 4-4 4zm7.846-10.405c0 .795-.646 1.44-1.44 1.44-.795 0-1.44-.646-1.44-1.44 0-.794.646-1.439 1.44-1.439.793-.001 1.44.645 1.44 1.439z" /></svg>)
}
function YoutubeIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z" /></svg>)
}

/**
 * ⛔ THE MARKS BELOW ARE THE OFFICIAL SINGLE PATHS FROM `simple-icons` (CC0), COPIED IN RATHER THAN
 * DRAWN BY HAND — a hand-traced brand mark is wrong in a way nobody reviews. Same mono pattern as
 * the three above: one path, `currentColor`, muted ink → accent on hover.
 * ⚠️ `XTwitterIcon`, not `XIcon`: the app already has an `XIcon` (the close glyph) and one of them
 * would have silently shadowed the other.
 * ⚠️ LINKEDIN IS THE ONE MARK NOT IN THE INSTALLED `simple-icons`: it was removed on the company's
 * request in v14.0.0. Its path below is the CC0 one from simple-icons@13.21.0, the last release that
 * shipped it (byte-identical from 9.21.0 through 13.21.0 — fetched and compared 2026-09-27, not
 * recalled). Added with the URL, as this note asked (owner, 2026-09-27).
 */
function XTwitterIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M14.234 10.162 22.977 0h-2.072l-7.591 8.824L7.251 0H.258l9.168 13.343L.258 24H2.33l8.016-9.318L16.749 24h6.993zm-2.837 3.299-.929-1.329L3.076 1.56h3.182l5.965 8.532.929 1.329 7.754 11.09h-3.182z" /></svg>)
}
function RedditIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M12 0C5.373 0 0 5.373 0 12c0 3.314 1.343 6.314 3.515 8.485l-2.286 2.286C.775 23.225 1.097 24 1.738 24H12c6.627 0 12-5.373 12-12S18.627 0 12 0Zm4.388 3.199c1.104 0 1.999.895 1.999 1.999 0 1.105-.895 2-1.999 2-.946 0-1.739-.657-1.947-1.539v.002c-1.147.162-2.032 1.15-2.032 2.341v.007c1.776.067 3.4.567 4.686 1.363.473-.363 1.064-.58 1.707-.58 1.547 0 2.802 1.254 2.802 2.802 0 1.117-.655 2.081-1.601 2.531-.088 3.256-3.637 5.876-7.997 5.876-4.361 0-7.905-2.617-7.998-5.87-.954-.447-1.614-1.415-1.614-2.538 0-1.548 1.255-2.802 2.803-2.802.645 0 1.239.218 1.712.585 1.275-.79 2.881-1.291 4.64-1.365v-.01c0-1.663 1.263-3.034 2.88-3.207.188-.911.993-1.595 1.959-1.595Zm-8.085 8.376c-.784 0-1.459.78-1.506 1.797-.047 1.016.64 1.429 1.426 1.429.786 0 1.371-.369 1.418-1.385.047-1.017-.553-1.841-1.338-1.841Zm7.406 0c-.786 0-1.385.824-1.338 1.841.047 1.017.634 1.385 1.418 1.385.785 0 1.473-.413 1.426-1.429-.046-1.017-.721-1.797-1.506-1.797Zm-3.703 4.013c-.974 0-1.907.048-2.77.135-.147.015-.241.168-.183.305.483 1.154 1.622 1.964 2.953 1.964 1.33 0 2.47-.81 2.953-1.964.057-.137-.037-.29-.184-.305-.863-.087-1.795-.135-2.769-.135Z" /></svg>)
}
/** simple-icons' GitHub mark (node_modules/simple-icons/icons/github.svg), path verbatim. */
function GithubIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" /></svg>)
}
function ThreadsIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M18.263 11.097c-.03-3.486-1.92-5.586-5.111-5.586-2.13 0-3.922.963-4.863 2.499l2.062 1.438c.535-.843 1.272-1.543 2.628-1.543 1.528 0 2.318.85 2.544 2.431a15 15 0 0 0-2.236-.173c-4.125 0-6.068 1.867-6.068 4.336s1.943 3.99 4.804 3.99c3.139 0 5.013-2.115 5.781-4.735.798.361 1.348 1.204 1.348 2.47 0 3.387-3.907 5.232-7.22 5.232-4.885 0-8.077-3.207-8.077-8.424 0-6.392 4.223-10.487 9.9-10.487 3.808 0 5.69 1.671 6.97 3.914l2.108-1.475C21.44 2.078 18.331 0 13.663 0 6.227 0 1.168 5.277 1.168 12.934c0 7 4.953 11.066 10.856 11.066 4.878 0 9.809-2.846 9.809-7.716 0-2.545-1.46-4.231-3.569-5.187m-6.33 4.855c-1.077 0-2.026-.512-2.026-1.453 0-1.483 1.822-1.934 3.606-1.934.678 0 1.34.045 1.927.173-.422 1.927-1.671 3.215-3.508 3.214Z" /></svg>)
}

function LinkedinIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M20.447 20.452h-3.554v-5.569c0-1.328-.027-3.037-1.852-3.037-1.853 0-2.136 1.445-2.136 2.939v5.667H9.351V9h3.414v1.561h.046c.477-.9 1.637-1.85 3.37-1.85 3.601 0 4.267 2.37 4.267 5.455v6.286zM5.337 7.433c-1.144 0-2.063-.926-2.063-2.065 0-1.138.92-2.063 2.063-2.063 1.14 0 2.064.925 2.064 2.063 0 1.139-.925 2.065-2.064 2.065zm1.782 13.019H3.555V9h3.564v11.452zM22.225 0H1.771C.792 0 0 .774 0 1.729v20.542C0 23.227.792 24 1.771 24h20.451C23.2 24 24 23.227 24 22.271V1.729C24 .774 23.2 0 22.222 0h.003z" /></svg>)
}

/** simple-icons' Telegram and WhatsApp marks (node_modules/simple-icons/icons/{telegram,whatsapp}.svg, 16.27.1), paths verbatim. Mono
 *  like the rest of the row: WhatsApp may be multicolor (icon-language §6), it does not have to be. */
function TelegramIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z" /></svg>)
}
function WhatsappIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M17.472 14.382c-.297-.149-1.758-.867-2.03-.967-.273-.099-.471-.148-.67.15-.197.297-.767.966-.94 1.164-.173.199-.347.223-.644.075-.297-.15-1.255-.463-2.39-1.475-.883-.788-1.48-1.761-1.653-2.059-.173-.297-.018-.458.13-.606.134-.133.298-.347.446-.52.149-.174.198-.298.298-.497.099-.198.05-.371-.025-.52-.075-.149-.669-1.612-.916-2.207-.242-.579-.487-.5-.669-.51-.173-.008-.371-.01-.57-.01-.198 0-.52.074-.792.372-.272.297-1.04 1.016-1.04 2.479 0 1.462 1.065 2.875 1.213 3.074.149.198 2.096 3.2 5.077 4.487.709.306 1.262.489 1.694.625.712.227 1.36.195 1.871.118.571-.085 1.758-.719 2.006-1.413.248-.694.248-1.289.173-1.413-.074-.124-.272-.198-.57-.347m-5.421 7.403h-.004a9.87 9.87 0 01-5.031-1.378l-.361-.214-3.741.982.998-3.648-.235-.374a9.86 9.86 0 01-1.51-5.26c.001-5.45 4.436-9.884 9.888-9.884 2.64 0 5.122 1.03 6.988 2.898a9.825 9.825 0 012.893 6.994c-.003 5.45-4.437 9.884-9.885 9.884m8.413-18.297A11.815 11.815 0 0012.05 0C5.495 0 .16 5.335.157 11.892c0 2.096.547 4.142 1.588 5.945L.057 24l6.305-1.654a11.882 11.882 0 005.683 1.448h.005c6.554 0 11.89-5.335 11.893-11.893a11.821 11.821 0 00-3.48-8.413Z" /></svg>)
}

function TiktokIcon(props: { className?: string }) {
  return (<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}><path d="M12.525.02c1.31-.02 2.61-.01 3.91-.02.08 1.53.63 3.09 1.75 4.17 1.12 1.11 2.7 1.62 4.24 1.79v4.03c-1.44-.05-2.89-.35-4.2-.97-.57-.26-1.1-.59-1.62-.93-.01 2.92.01 5.84-.02 8.75-.08 1.4-.54 2.79-1.35 3.94-1.31 1.92-3.58 3.17-5.91 3.21-1.43.08-2.86-.31-4.08-1.03-2.02-1.19-3.44-3.37-3.65-5.71-.02-.5-.03-1-.01-1.49.18-1.9 1.12-3.72 2.58-4.96 1.66-1.44 3.98-2.13 6.15-1.72.02 1.48-.04 2.96-.04 4.44-.99-.32-2.15-.23-3.02.37-.63.41-1.11 1.04-1.36 1.75-.21.51-.15 1.07-.14 1.61.24 1.64 1.82 3.02 3.5 2.87 1.12-.01 2.19-.66 2.77-1.61.19-.33.4-.67.41-1.06.1-1.79.06-3.57.07-5.36.01-4.03-.01-8.05.02-12.07z" /></svg>)
}

/**
 * ⛔ CATEGORIES THE FOOTER'S "EXPLORE" GRID DOES NOT LINK: ones with nothing in them.
 *
 * Measured 2026-09-27 (`/api/listings?limit=1` → `facets.category`, and each `/c/<slug>`'s robots
 * tag): `property`, `moving-sale` and `community-events` hold ZERO live listings, and their category
 * pages therefore serve `noindex, follow`. The footer is on every page of both editions, so linking
 * them sent the site's most-repeated internal links at three pages it had itself told Google to drop,
 * and sent a reader to an empty grid. The categories still exist and still take new listings — they
 * are only left out of this grid.
 *
 * ⚠️ A HAND-KEPT LIST, AND THAT IS ITS WEAKNESS. /c/[category] computes its own noindex and lifts it
 * the moment a listing lands; this list does not, because the footer is a client component on ~30
 * routes and must not query anything. When one of these fills, delete its slug here (re-measure with
 * the curl above first). footer.test.tsx fails if a slug here stops existing in NAV_CATEGORIES, so a
 * rename cannot leave dead entries behind.
 *
 * ⛔ SINCE 2026-10-03 THE LIST LIVES IN src/lib/retired-categories.ts (UNLINKED_CATEGORIES): the second-hand
 * focus emptied vehicles, pets, books-stationery and hobbies-sports, SuperSports' hide emptied sports, and
 * the "Other categories" chips on every /c/<slug> page must skip the same set — a server page cannot read
 * a constant out of this client module, so the one list sits in a plain one.
 */
export const FOOTER_HIDDEN_CATEGORIES: ReadonlySet<string> = UNLINKED_CATEGORIES

const SOCIAL_ICON: Record<Social['key'], (p: { className?: string }) => React.ReactElement> = {
  facebook: FacebookIcon,
  'facebook-group': FacebookIcon,
  instagram: InstagramIcon,
  threads: ThreadsIcon,
  reddit: RedditIcon,
  x: XTwitterIcon,
  linkedin: LinkedinIcon,
  youtube: YoutubeIcon,
  tiktok: TiktokIcon,
  github: GithubIcon,
  telegram: TelegramIcon,
  whatsapp: WhatsappIcon,
}

/**
 * ⛔ NO FOOTER ON THE POST FLOW (/post, /listings/[id]/edit) — owner, O-30 W-CHROME ("hide both on /post
 * and keep the tab bar"). The wizard ends in its own Publish bar; a full site footer under a form is a
 * second page of exits below the one action the page exists for.
 * ⚠️ DECIDED FROM THE PATHNAME AT RENDER TIME, like the header's Post button: isPostFlowPath answers the
 * same for the server's internal `/en/post` and the browser's `/post`, so the server HTML already omits
 * it — no hydration mismatch, and no footer that paints and then vanishes (a layout jump at the bottom
 * of a page whose sticky bar is measured against it). A wrapper, so the body's hooks never run
 * conditionally.
 */
/** A legal-row link: 44px tall below sm by real height (see the row's note), unchanged from sm up. */
const LEGAL_LINK = 'transition-colors hover:text-accent-foreground max-sm:inline-flex max-sm:min-h-11 max-sm:items-center'

/**
 * `compact`: tool and form pages that are never indexed — the signed-in tools (dashboard, disputes, a teacher's own tools) and, since
 * 2026-11-07, the noindex pages a guest can reach (/saved, /rentals/check, a school's review form, /schools/suggest). The operator's name
 * (its full disclosure is the home page's, `companyDetails`), language, currency, legal links and Help center stay; the link columns are
 * for public, indexed pages, and on a short tool page they outweighed the tool.
 */
/**
 * `companyDetails`: the operator's full disclosure (head office, legal representative, ERC, who answers for content, contacts, the
 * MoIT registration). ⛔ THE HOME PAGE ONLY (owner, 2026-11-26: "have those only on home page other pages just short footer") —
 * Decree 52/2013 Đ.29 asks for them on the site's HOME PAGE; every other page carries the company's name alone.
 */
export function Footer({ compact = false, companyDetails = false }: { compact?: boolean; companyDetails?: boolean } = {}) {
  const pathname = usePathname()
  if (isPostFlowPath(pathname)) return null
  // ⚡ FROZEN UNTIL THE READER COMES NEAR IT (phone speed round 3, 2026-11-30; ui/frozen-until-near.tsx): the server's footer stays as
  // it is through the page's hydration and none of its code runs (Language and Currency pickers, the groups, the links) until it is
  // a screen away or touched — it sits at the end of every page. Same element (`#app-footer`, read by the header's inert and by
  // back-to-top), same classes.
  return (
    <FrozenUntilNear as="footer" id="app-footer" className="mt-auto pt-8 pb-8 text-muted-foreground max-sm:pb-4 max-sm:pt-0">
      <FooterBody compact={compact} companyDetails={companyDetails} />
    </FrozenUntilNear>
  )
}

function FooterBody({ compact, companyDetails }: { compact: boolean; companyDetails: boolean }) {
  const { tr, lang } = useLanguage()
  // On a shop's or the teacher host, a page link names eno.vn — those hosts 301 every page but `/` there (site-href.tsx).
  const siteHref = useSiteHref()
  /**
   * ⚠️ LITERAL `tr()` PAIRS, NOT A TEMPLATE. scripts/gen-ui-strings.mjs harvests `tr('…', '…')` by
   * regex, so the interpolated label this replaced was invisible to it — the nine machine-translated
   * languages would have read an English aria-label forever (a reviewer's catch). Keyed by channel so
   * the list in src/lib/socials.ts stays the single source of what we link to.
   */
  const socialAria: Record<Social['key'], string> = {
    facebook: tr('ENO on Facebook', 'ENO trên Facebook'),
    'facebook-group': tr('ENO on the Facebook group', 'ENO trên nhóm Facebook'),
    instagram: tr('ENO on Instagram', 'ENO trên Instagram'),
    threads: tr('ENO on Threads', 'ENO trên Threads'),
    reddit: tr('ENO on Reddit', 'ENO trên Reddit'),
    x: tr('ENO on X', 'ENO trên X'),
    linkedin: tr('ENO on LinkedIn', 'ENO trên LinkedIn'),
    youtube: tr('ENO on YouTube', 'ENO trên YouTube'),
    tiktok: tr('ENO on TikTok', 'ENO trên TikTok'),
    github: tr('ENO on GitHub', 'ENO trên GitHub'),
    telegram: tr('ENO on Telegram', 'ENO trên Telegram'),
    whatsapp: tr('ENO on WhatsApp', 'ENO trên WhatsApp'),
  }

  const columns: { title: string; links: FooterLink[]; wide?: boolean }[] = [
    {
      title: tr('Customer service', 'Chăm sóc khách hàng'),
      links: [
        { label: tr('Help center', 'Trung tâm trợ giúp'), href: '/help' },
        { label: tr('Safe trading', 'An toàn giao dịch'), href: '/safety' },
        // ⚠️ THE PAGE ALREADY EXISTED AND NOTHING IN THE FOOTER POINTED AT IT (added 2026-08-02
        // after comparing against Chợ Tốt, which lists "Giải quyết tranh chấp" in exactly this
        // column). It is the disclosure a buyer goes looking for at the worst possible moment, so
        // burying it was the wrong default; /disputes has been live and returning 200 throughout.
        { label: tr('Dispute resolution', 'Giải quyết tranh chấp'), href: '/disputes' },
        // ⚠️ THE CONTACT PAGE, NOT A mailto:. /contact exists on both editions (who runs the site,
        // the per-edition mailbox, the phone once the operator is registered, and which route answers
        // fastest), and nothing in the app linked to it but the 404 page. A mailto: here opened a mail
        // client on a phone that often has none set up. The address itself stays one tap away: it is
        // the first link on /contact, and the legal Email row below still carries COMPANY.email.
        { label: tr('Contact us', 'Liên hệ'), href: '/contact' },
      ],
    },
    {
      // ⚠️ TWO LITERAL tr() CALLS, NOT `tr(\`About ${SITE_NAME}\`, …)`. scripts/gen-ui-strings.mjs
      // harvests by matching string LITERALS and silently skips a template expression, so the
      // interpolated version compiles, renders, and then ships untranslated to every other
      // language — the same trap the brand tagline below is spelled out to avoid.
      title: IS_SERVICES ? tr('About eno.forum', 'Về eno.forum') : tr('About eno.vn', 'Về eno.vn'),
      links: [
        { label: tr('About us', 'Giới thiệu'), href: '/about' },
        { label: tr('How it works', 'Cách hoạt động'), href: '/guide' },
        { label: tr('How trust works', 'Điểm uy tín hoạt động thế nào'), href: '/trust' },
        { label: tr('Operating regulations', 'Quy chế hoạt động'), href: '/regulations' },
        { label: tr('Prohibited items', 'Hàng hóa & dịch vụ cấm'), href: '/prohibited' },
        // Beside the prohibited list it extends (owner 2026-11-25): who may advertise, where ads appear, what is refused.
        { label: tr('Advertising policy', 'Chính sách quảng cáo'), href: '/advertising-policy' },
        // ⚠️ ON EVERY PAGE, WHICH IS THE POINT. /developers and the OpenAPI spec existed and
        // scored as "not found" in an agent audit on 2026-08-23 because nothing linked to them:
        // a crawler that never sees a URL cannot report it, and neither can a person. One footer
        // entry is the difference between documentation that exists and documentation that is
        // discoverable. Safe on both editions — the Partner API is served by both.
        { label: tr('Developers & API', 'Nhà phát triển & API'), href: '/developers' },
      ],
    },
    {
      title: tr('Shortcuts', 'Lối tắt'),
      links: [
        { label: tr('Post a listing', 'Đăng tin'), href: '/post' },
        { label: tr('Saved listings', 'Tin đã lưu'), href: '/saved' },
        // Through localizedHref like the Explore links (quality-01): a Vietnamese reader's map is the `/vi`
        // twin, never the English-pinned plain `/`. On eno.forum, which never pilots, it is the identity.
        { label: tr('Map', 'Bản đồ'), href: localizedHref('/?view=map', lang) },
        { label: tr('Browse by brand', 'Duyệt theo thương hiệu'), href: '/brands' },
        /**
         * THE CRAWL PATH TO EVERY LISTING (owner 2026-11-29: "full exa integration"; src/lib/all-listings.ts). Exa's crawler
         * follows links and reads no sitemap; a category links only its first 24 listings.
         * ⚠️ A `noindex, follow` page linked from every page — the shape the UNLINKED_CATEGORIES note above warns against —
         * chosen on purpose: those were EMPTY pages that sent the site's most-repeated links nowhere; this one's whole job is
         * the links it carries onward, and `follow` keeps them counting.
         */
        { label: tr('All listings', 'Tất cả tin đăng'), href: '/all-listings' },
      ],
    },
    {
      title: tr('Popular searches', 'Tìm kiếm phổ biến'),
      // Two grid tracks from lg, its links in two columns (see the grid's note in the render).
      wide: true,
      links: [
        /* ⛔ EVERY LINK IN THIS COLUMN MUST LAND ON A PAGE WITH SOMETHING ON IT THAT GOOGLE MAY INDEX.
           It is on every page of both editions, so a dead end here is a dead end ~250 times over.
           `/motorbikes-for-sale-vietnam` sat here with ZERO motorbikes behind it and served
           `noindex, follow` (measured 2026-09-27) — the site's most-repeated internal link pointed
           at a page it had itself asked Google to drop. It is replaced by the rentals category
           (25,502 live) and two guides backed by the two deepest shelves, rentals and electronics.
           Re-check with `curl -s --compressed <url> | grep -o '<meta name="robots"[^>]*>'` before
           adding a link here; the footer.test.tsx list is the other half of that check. */
        { label: tr('Housing in Vietnam for expats', 'Nhà ở cho người nước ngoài tại Việt Nam'), href: '/housing-vietnam-expats' },
        /* ⚠️ THE THREE LINKS ADDED 2026-09-27 ARE MARKETPLACE ONLY. Every page.tsx also builds on
           eno.forum with a self canonical, so there these would point eno.forum's sitewide footer —
           with the exact "apartments for rent in Ho Chi Minh City" anchor — at eno.forum's COPY of
           /c/rentals and of two guides, promoting duplicates that compete with eno.vn's pages before
           the owner has decided the cross-host canonicals. /llms.txt omits the same forum copies for
           the same reason. Omitting is the reversible choice. */
        // The rent index is a harder gate still: its page is notFound() on eno.forum, so there it is a 404.
        ...(IS_SERVICES
          ? []
          : [
              { label: tr('Apartments for rent in Ho Chi Minh City', 'Căn hộ cho thuê tại TP.HCM'), href: '/c/rentals/ho-chi-minh-city' },
              { label: tr('HCMC Rent Index', 'Chỉ số giá thuê nhà TP.HCM'), href: '/hcmc-rent-index' },
              // The HCMC vehicle-hire hubs (vehicle-hub.tsx): a bilingual pair each, so the href follows
              // the language like the iPhone guide below. Marketplace only, for the same reason as above.
              {
                label: tr('Motorbike rental in Ho Chi Minh City', 'Thuê xe máy Sài Gòn'),
                href: lang === 'vi' ? '/thue-xe-may-tphcm' : '/motorbike-rental-ho-chi-minh-city',
              },
              {
                label: tr('Car rental in Ho Chi Minh City', 'Thuê xe tự lái TP.HCM'),
                href: lang === 'vi' ? '/thue-xe-tu-lai-tphcm' : '/car-rental-ho-chi-minh-city',
              },
            ]),
        /* ⚠️ THE ENGLISH TEACHING JOBS BOARD SINCE 2026-10-18 (teacher visibility plan B2): /jobs-vietnam-expats lists
           Jobs › Teaching only, so "Jobs in Vietnam for expats" promised work the page no longer lists. Both editions —
           each serves the same board (footer.test.tsx). */
        { label: tr('English teaching jobs in Vietnam', 'Việc làm giáo viên tiếng Anh tại Việt Nam'), href: '/jobs-vietnam-expats' },
        // The teacher-ranked school directory (2026-10-04). Marketplace only, for the duplicate reason above.
        ...(IS_SERVICES ? [] : [{ label: tr('Saigon schools ranked by teachers', 'Trường ở Sài Gòn do giáo viên xếp hạng'), href: '/schools' }]),
        /* ⛔ THE TEACHER LIBRARY'S HUB HAD NO LINK FROM ANY PAGE OUTSIDE ITS OWN GUIDES (teacher visibility plan,
           2026-10-18 — src/lib/teach-guides/site-links.ts has the measurement). English-only, so both renders link the
           same page — and, as on every other surface linking the library, the Vietnamese label says so and the link
           declares `hrefLang`. Marketplace only: eno.forum 308s the library to eno.vn, so there it would be a redirect.
           The path comes from the import-free hub-path module, never the registry: the registry imports all 41 guides'
           content, and this component ships on every page (footer.test.tsx). */
        ...(IS_SERVICES ? [] : [{ label: tr('Teach English in Vietnam', 'Dạy tiếng Anh tại Việt Nam (tiếng Anh)'), href: TEACH_HUB_PATH, hrefLang: 'en' }]),
        { label: tr('Moving sales in Vietnam', 'Thanh lý chuyển nhà tại Việt Nam'), href: '/moving-sales-vietnam' },
        { label: tr('Wholesale green coffee', 'Cà phê nhân xanh bán sỉ'), href: '/wholesale-green-coffee-vietnam' },
        ...(IS_SERVICES
          ? []
          : [
              // English-only guide (no Vietnamese pair exists), so both renders link the same article —
              // the same arrangement as the English landing pages above.
              { label: tr('Renting an apartment as a foreigner', 'Kinh nghiệm thuê căn hộ cho người nước ngoài'), href: '/renting-an-apartment-vietnam-foreigner' },
              // ⚠️ A BILINGUAL PAIR, SO THE HREF FOLLOWS THE LANGUAGE: a Vietnamese reader gets the
              // Vietnamese article rather than a Vietnamese label on an English page. The slugs are the
              // reciprocal pair in src/lib/phone-guides.ts — not imported, because this client component
              // ships on every page and that registry is 17 guides × 2 of copy it would never render.
              // ⛔ THE USED-iPHONE GUIDE SINCE 2026-10-03 (second-hand focus): it was "Where to buy an iPhone",
              // a buying-new guide, and the site's most-repeated link to the phone cluster now leads to the
              // guide for what the marketplace sells.
              {
                label: tr('Buying a used iPhone in Vietnam', 'Kinh nghiệm mua iPhone cũ'),
                href: lang === 'vi' ? '/kinh-nghiem-mua-iphone-cu' : '/buying-a-used-iphone-vietnam',
              },
              // ⛔ THE GUIDES HUB (2026-11-22): Search Console had /guides "unknown to Google" and /huong-dan "discovered, not
              // indexed" — nothing but the guides themselves linked them. Each hub lists every guide in its language.
              { label: tr('Guides to living in Vietnam', 'Hướng dẫn cuộc sống ở Việt Nam'), href: lang === 'vi' ? '/huong-dan' : '/guides' },
              // The tools hub (OpenSEO audit 2026-12-07): only the guides hubs linked it, so the calculators sat three to five
              // clicks from the home page. Through localizedHref, like the map link: the Vietnamese one is /vi/tools.
              { label: tr('Tools for renting, buying and moving', 'Công cụ khi thuê, mua và chuyển nhà'), href: localizedHref('/tools', lang) },
            ]),
        /* ⚠️ SERVICES EDITION ONLY. eno.vn is a licensed sàn TMĐT and may not advertise visa,
           itinerary or PayPal services. The footer is the highest-frequency leak in the repo:
           these are real crawlable <a href> anchors on ~250 routes in BOTH languages, baked
           into every prerendered file down to _not-found.html. `IS_SERVICES` is a build-time
           constant, so on a marketplace build the minifier deletes the entry outright rather
           than rendering nothing. */
        /* ⛔ `IS_SERVICES &&` IS NEW, AND ITS ABSENCE WAS THE HIGHEST-FREQUENCY LEAK IN THE REPO.
           Every comment around these spreads asserted an `IS_SERVICES` gate that was never written:
           the ONLY thing emptying them was the `@/lib/edition-services-copy` alias in next.config.ts,
           and that alias is skipped whenever MARKETPLACE_HOSTS_SERVICES is on. So enabling a
           partner's visa CHAT would have baked crawlable <a href> anchors to /vietnam-evisa and
           /itinerary into ~250 prerendered files in both languages — the exact leak these comments
           describe defending against. A gate decides what renders; an alias decides what ships. Keep
           BOTH. */
        // ⛔ 2026-09-13: eno.forum's footer is eno.vn's (owner: "1v1 copy"), plus ONE link — the e-Visa
        // landing, kept because it is the only one-hop crawl path into the /vietnam-evisa cluster (see
        // below). The other forum-only link groups were marketing the copy drops.
        // ⚠️ THE WHOLE SEO HALF OF THE FIX, IN ONE LINE. `grep -rn "vietnam-evisa" src` returned
        // exactly ONE inbound internal link — from /services-for-expats-vietnam, which is itself
        // only reachable from this same column. So the 6-page e-Visa cluster sat TWO footer hops
        // from anywhere, on a site Googlebot visited 15 times in two days. This puts it one hop
        // from every page. A real <a href>, unlike the home tiles, which are Buttons.
        ...(IS_SERVICES ? SERVICES_FOOTER_LINKS.popular.filter((l) => l.href === '/vietnam-evisa').map((l) => ({ label: tr(l.labelEn, l.labelVi), href: l.href })) : []),
      ],
    },
    {
      title: tr('Community', 'Cộng đồng'),
      // ⚠️ A link here that goes to eno.forum carries forumPath, so the click is
      // intercepted by goToForum() below — a plain same-tab hop to the canonical forum
      // host, which in the native apps leaves the app for the system browser (eno.forum
      // is not in allowNavigation; owner decision D18, 2026-10-06). Sessions are
      // per-origin cookies, so the reader arrives there as whoever they are in that
      // browser: the /auth/bridge SSO hand-off this used to take was deleted 2026-10-06.
      links: [
        // ⚠️ SERVICES EDITION ONLY (owner, 2026-08-04: "remove this from eno.vn"). This was the
        // single highest-frequency outbound link in the marketplace artifact — a crawlable,
        // dofollow anchor to eno.forum on ~250 routes in both languages, baked into every
        // prerendered file. eno.forum advertises visa, itinerary and PayPal checkout; eno.vn is
        // the licensed sàn TMĐT that may not, and a sitewide link from the licensed entity to
        // the site selling them is the same leak class the `.svc.` split exists to prevent —
        // it just pointed outward instead of rendering the words.
        //
        // ⚠️ THIS IS A RUNTIME GATE, NOT AN ARTIFACT GATE, AND THE DIFFERENCE IS MEASURED. I first
        // wrote here that the minifier deletes the entry; it does not. `IS_SERVICES` survives
        // minification as a module property (`u.IS_SERVICES` in the built chunk), so the branch is
        // evaluated at runtime and BOTH the label and the FORUM_URL template still ship in the
        // marketplace bundle. What is gone is what the owner asked to remove and what actually
        // matters: `grep -c 'href="https://www.eno.forum' .next/server/**/*.html` is 0, and the
        // prerendered home page contains no occurrence of the string at all — no rendered link, no
        // crawlable anchor, nothing a reader or Googlebot can reach.
        //
        // If the STRING must also leave the artifact, the mechanism is the one the neighbouring
        // services links use: move it into SERVICES_FOOTER_LINKS, which next.config.ts aliases to
        // edition-services-copy.stub.ts on a marketplace build. That is why those entries need no
        // gate at all. It was not done here because this label is not visa/itinerary vocabulary and
        // the move would strand the forumPath/goToForum machinery below as dead code.
        // ⛔ THIS POINTED AT THE STANDALONE FORUM, WHICH NO LONGER EXISTS AS A DESTINATION (owner,
        // 2026-08-17, pointing at the rendered anchor: "linkt this to help page"). The community
        // content became the DB-backed Help Center at /help; the footer was still sending readers
        // to a forum home. Locally the href even rendered as `https://eno.vn/` — FORUM_URL falls
        // back to an env value — so the "Community forum" link on eno.forum pointed at the
        // marketplace's home page.
        //
        // ⚠️ SAME-ORIGIN NOW, SO NO `forumPath` AND NO goToForum. That property sends a click
        // through goToForum(), a full same-tab hop to the canonical forum host; /help is on this
        // origin, so a plain link is the right one.
        //
        // ⚠️ IT NOW DUPLICATES "Help center" IN THE CUSTOMER SERVICE COLUMN — same destination,
        // different words, two columns apart. Flagged rather than silently deduped: which of the
        // two rows should survive is a product call, not a cleanup.
        // ⚠️ THIS COMMENT WAS STALE AND IT MISLED TWO REVIEWERS INTO REPORTING A LICENSING BREACH
        // THAT DOES NOT EXIST. It said (2026-07-25) that the itinerary service had moved TO eno.vn
        // and "/itinerary is a real page here" — true when written, REVERSED by the owner on
        // 2026-07-31: itinerary, visa and PayPal moved to eno.forum, and eno.vn may not so much as
        // mention them. The CODE was already correct, because these entries come from
        // SERVICES_FOOTER_LINKS, which next.config.ts aliases to the empty stub on a marketplace
        // build — measured: 0 occurrences of "Trip planner" or href="/itinerary" in eno.vn's
        // prerendered HTML. Only the prose was wrong, which is the more dangerous half: nobody
        // greps a comment, they trust it. On the SERVICES edition these are same-origin, so they
        // must NOT carry forumPath — goToForum() would turn a same-origin link into a full-page
        // hop to the canonical forum host.
        // ⚠️ SERVICES EDITION ONLY, AND THIS COMMENT ONCE SAID THE OPPOSITE — two lines below the
        // block above that exists to warn about exactly this. It read "e-Visa lives on eno.vn now
        // (ownership row, 2026-07-21): the desk's storefront is where a visitor applies". True when
        // written, REVERSED 2026-07-31: e-Visa belongs to eno.forum and eno.vn may not mention it.
        // The entry is safe because it comes from SERVICES_FOOTER_LINKS, which next.config.ts
        // aliases to the empty stub on a marketplace build — not because of anything on this line.
        // Same-origin ON eno.forum, so no forumPath and no goToForum interception.
        // ⚠️ THE HANDLE IS `eno_visa`, AND `/eno_vietnam` 404s. It had done so sitewide — this is
        // the footer, so every page carried a dead link to the one product that takes money, and
        // both homepage links pointed at it too. Found 2026-07-27 auditing why the site does not
        // rank; the storefront holds 14 of the 34 live listings and nothing reachable pointed at it.
        // `/eno_vietnam` is 301'd in next.config.ts rather than simply dropped, because Bing has it
        // indexed under the title "Eno Visa" — deleting it would strip a real inbound path.
      ],
    },
    /**
     * ⚠️ A WHOLE COLUMN, SERVICES EDITION ONLY, AND IT POINTS OFF-ORIGIN. This is the "On eno.vn"
     * group: absolute, dofollow links from every page of eno.forum to the marketplace's keyword
     * landing pages. On a marketplace build SERVICES_FOOTER_GROUPS is `[]` (the stub), so the
     * column does not exist at all rather than rendering empty — and, more to the point, its labels
     * are not in the artifact. See src/lib/cross-site-links.ts.
     *
     * ⚠️ NO `forumPath`, DELIBERATELY. That property routes a click through goToForum(), which goes
     * to FORUM_URL + the path — a forum page. These links go the other way, to eno.vn; adding
     * forumPath here would send a reader who tapped "Housing in Vietnam" to the forum instead. (This
     * column renders only on eno.forum, which the native apps no longer load — D18, 2026-10-06.)
     */
  // ⚠️ A COLUMN WITH NO LINKS MUST NOT RENDER ITS HEADING. On a marketplace build the Community
  // column's other two entries are already empty (`SERVICES_FOOTER_LINKS.explore`/`.help` are `[]`
  // in the stub), so gating the forum link above empties the column entirely — and without this
  // filter eno.vn would ship a "Community" heading over an empty <ul>, which reads as a broken
  // footer rather than a removed one. This guards every column, not just that one: the same
  // stub-empties-a-column shape applies to any future services-only group.
  ].filter((c) => c.links.length > 0)

  return (
    // ⛔ A COMPACT PAGE END ON A PHONE (owner-approved 2026-11-14, cook r05: "after this cook round build all best options
    // and deploy" — the redesign's "no white band before the footer"): no top padding below 640px, so the gap above the
    // hairline is <main>'s own 24px (globals.css, `main#main:has(~ #app-footer)`); the grid's 24px under it. Desktop and
    // tablet keep the 2026-11-06 audit's footer as it was.
    // The <footer> element itself is Footer's (FrozenUntilNear, above); this is what it holds.
    <div className="mx-auto w-full max-w-7xl px-3 sm:px-6 lg:px-8">
        {/* Blends into the page canvas (no bg-card). The divider is on the GRID, so it spans the
            CONTENT width inset by the gutter — a contained hairline, NOT the full-viewport edge. */}
        {/* Symmetric rows on md: row 1 = brand (2 tracks) + Explore (2 tracks); row 2 = the
            four link columns, one track each. The previous md:col-span-1 brand left row 2 with
            a dangling empty fourth track — three columns and a hole.
            2026-11-06 audit: from lg the brand takes ONE track and Popular searches TWO, its twelve links in two columns of
            six, so the same four tracks hold brand · Explore · Customer service over About · Shortcuts · Popular searches:
            two rows of six links instead of six over twelve, ~190px less footer under every desktop page (judges in every
            group read the tall second tier as the footer outweighing the page). DOM order, tab order and the phone accordion
            do not change, and the inner columns step by the grid's own 32px gap, so every column of links sits on a track. */}
        {!compact && (
        <div className="grid grid-cols-2 gap-8 border-t border-border/60 pt-12 md:grid-cols-4 max-sm:gap-y-4 max-sm:pt-6">
          {/* Brand column. On a phone (owner-approved 2026-11-14) the 36px mark sits BESIDE the tagline, one row instead
              of three, and the social marks take the full row under both: a grid of the mark's 36px and the rest. */}
          <div className="col-span-2 space-y-3 lg:col-span-1 max-sm:grid max-sm:grid-cols-[2.25rem_1fr] max-sm:items-center max-sm:gap-x-3 max-sm:space-y-0">
            {/* alt + tagline are PER-EDITION. Both said "eno.vn" unconditionally, so eno.forum's
                footer introduced itself as the licensed Vietnamese marketplace — the leak class
                SITE_NAME exists for. The two taglines are spelled out as separate literals rather
                than interpolated, because scripts/gen-ui-strings.mjs harvests `tr("…", "…")` by
                matching string literals and silently skips a template expression: interpolating
                SITE_NAME here would compile, render, and then ship untranslated to every other
                language. */}
            {/* ⛔ THE `?v=` IS A CONTENT STAMP, NOT DECORATION — and this is the reference copy of the
                explanation for all four /logo-mark.svg call sites (header.tsx, footer.tsx,
                app/signin/page.tsx, account-panel-body.tsx).

                Measured on production 2026-08-23 (headless chromium, mobile emulation, 4x CPU):
                PageSpeed's Cache insight charged 710 of this file's 1,044 bytes to wasted cache,
                served ttl=14400 — Cloudflare's zone `browser_cache_ttl` FLOOR, applied because the
                origin's max-age was below it. next.config.ts now serves
                `max-age=31536000, immutable` to a request for these paths THAT CARRIES A `v` QUERY,
                and the old four-hour treatment to one that does not, so the stamp is what buys the
                year. Same mechanism as the icon sprite (scripts/gen-icons.mjs): the stamp rides in
                the QUERY, never in the filename, because eno.vn edge-caches its HTML and a hashed
                FILENAME 404s out of already-cached HTML for hours after a deploy.

                ⛔ REDRAW public/logo-mark.svg AND YOU **MUST** BUMP THE STAMP IN ALL FOUR PLACES IN
                THE SAME COMMIT — and the PWA icon srcs in manifest.ts with them. `bash
                scripts/brand-icons.sh` regenerates every raster, prints the stamp and FAILS while
                any `?v=` reference is stale, so run it. Nothing else enforces it,
                and the failure is silent and year-long: a Cloudflare purge cannot reach a browser
                cache, so returning visitors keep the old mark. Recompute with
                `shasum -a 256 public/logo-mark.svg | cut -c1-8` (2b609517 on 2026-09-05 — the crisp-at-small-sizes mark; c781b0dc and d88a7892 before that). */}
            <img src="/logo-mark-40.svg?v=48ffcc4e" alt={SITE_NAME} width={36} height={36} className="h-9 w-9" />
            {/* ⚠️ THIS IS AN <h2>, NOT A <p>, AND IT IS THE FOOTER'S ONLY HEADING AT THAT TIER.
                It carries no new copy and no new classes — it is the same tagline sentence that
                has always been painted here, re-tagged (2026-08-23). Two things made that the
                right element:

                · THE OUTLINE WAS BROKEN AT THE ROOT. The five link-group titles below were each
                  an <h2>, i.e. the SAME tier as a page section, so on every route the footer
                  announced five sibling sections with no parent — and promo-banner.tsx states the
                  house convention in its own comment: "h1 → section h2 → card h3s". They are h3
                  now, and an h3 needs an h2 ABOVE it in its own subtree or the outline skips a
                  level; this is that h2, and it precedes them in DOM order because the brand
                  column is the grid's first child.
                · IT HOLDS ON AN EMPTY CATALOGUE, WHICH IS THE WHOLE POINT. Measured on prod
                  2026-08-23: eno.vn's home renders h1×1, h2×11, **h3×0** — the h3 tier is
                  supplied by listing-card titles, and eno.vn's catalogue is empty by design (the
                  licensing hide-list), so no card exists to supply it. The footer renders on
                  every route in every state, so this pair is the one place the tier can be fixed
                  without inventing merchandise.

                Pixel-identical, verified against the live stylesheet: Tailwind preflight ships
                `h1,h2,h3,h4,h5,h6{font-size:inherit;font-weight:inherit}` and `*{margin:0}`, so a
                heading tag contributes NO typography of its own here — the `text-xs
                leading-relaxed text-muted-foreground` classes are still the only thing painting.
                A screen-reader user gains a heading-navigation stop that names the site; a
                sighted user sees the same sentence in the same place. */}
            {/* Phone: the meta role (13/18) across the column beside the mark, no measure cap; from sm the same 13px, relaxed, in
                its 220px measure (12px until 2026-12-19 — owner, near-miss q41.6: nothing under 13). */}
            {/* ⚠️ role="heading" aria-level=2 since 2026-11-26 (every reason above still holds for a screen reader): not a document
                <h2>, so the footer stops adding headings to every page's count (Seobility's ~25 limit, crawl 10). */}
            <p role="heading" aria-level={2} className="max-w-[220px] text-t-meta text-muted-foreground max-sm:max-w-none sm:leading-relaxed">
              {/* ⛔ NOT "Vietnam's trusted marketplace for the international community" (owner, 2026-10-04):
                  the site's own title dropped "trusted" on 2026-10-01 (src/lib/site-title.ts) and this line is
                  that title, word for word, in both languages; "free" follows POSTING_IS_FREE. */}
              {IS_SERVICES
                ? (POSTING_IS_FREE
                  ? tr('eno.forum — free classifieds for expats and locals in Vietnam.', 'eno.forum — rao vặt miễn phí cho người nước ngoài và người Việt.')
                  : tr('eno.forum — classifieds for expats and locals in Vietnam.', 'eno.forum — rao vặt cho người nước ngoài và người Việt.'))
                : (POSTING_IS_FREE
                  ? tr('eno.vn — free classifieds for expats and locals in Vietnam.', 'eno.vn — rao vặt miễn phí cho người nước ngoài và người Việt.')
                  : tr('eno.vn — classifieds for expats and locals in Vietnam.', 'eno.vn — rao vặt cho người nước ngoài và người Việt.'))}
            </p>
            {/* The only genuinely OFF-SITE links on the page. In the native shell a plain
                cross-origin anchor is a HARD EXIT — Capacitor hands the URL to Safari/Chrome and
                the user has left eno for another app. handleExternalClick keeps them in an in-app
                browser tab presented over the app instead (no-op on web: href/target/rel below
                still do all the work there, modifier-clicks included). */}
            {/* p-2 per anchor grows each ~20px icon into a ~36px target — p-3 (44px) on a touch or
                narrow screen, see below; the matching -mx keeps the first icon optically flush with
                the tagline's left edge at either size. */}
            {/* Mono single-path marks (see the components above) — filled silhouettes on the
                footer's muted ink, matching share-button's set. */}
            {/* ⚠️ THE BRAND NAMES THE ACCOUNTS, NOT THE SITE — AND THAT IS A CORRECTION, NOT A
                SHORTCUT. These said "eno.vn on Facebook" on both editions, so a screen-reader user
                on eno.forum was told the row belonged to the other site. The obvious fix was a
                per-edition label like everything else here, and a reviewer refuted it: the hrefs
                point at ONE set of accounts (`instagram.com/eno.vn`), so "eno.forum on Instagram"
                would describe that profile as eno.forum's own presence, and `rel="me"` is an
                explicit identity claim that makes the assertion stronger, not softer.
                "ENO" is true of both sites AND of the accounts — the only name here true of all three. The hrefs stay: there is one brand and these are its
                live channels — NINE marks since 2026-09-27 (eight channels plus the group; LinkedIn was
                the last added), not the three this comment used to count (a reviewer caught the stale
                number). One `tr()` pair per channel, so nothing
                can drift between editions. */}
            {/* ⚠️ `flex-wrap` BECAUSE SEVEN MARKS PLUS THE "Group" TAG NO LONGER FIT A 320px PHONE —
                measured after adding the tag: the row wanted 313px inside a 312px box, so it
                overflowed by a pixel rather than wrapping. A reviewer called this before the tag
                existed and the measurement at the time said it fit; it fits no longer.
                Re-measured 2026-09-27 with LinkedIn added (nine marks + tag), headless at 320 and 390:
                two lines at both widths, document scrollWidth == viewport, so no overflow. At 390 the
                row used to fit on one line and TikTok now wraps alone — cosmetic, and shrinking the
                36px targets to avoid it would cost tap-target size.
                ⚠️ 44px ON A TOUCH SCREEN (`mobile:p-3`, owner-approved D-TAP 2026-09-29) — so the row is
                TWO lines on every phone now, deliberately: nine 44px targets are 396px before the
                "Group" tag, wider than any phone's row, and a one-line row would have meant 36px
                targets under a thumb. A mouse (`pc`) keeps the 36px row. From lg the brand holds one grid track
                (2026-11-06 audit, the grid's note above) and the row wraps there too: `lg:max-w-60` makes that two even
                lines (five marks over four with a mouse) instead of six over three on a wide screen. Measured, not assumed (2026-11-06,
                from the shipped Open Runde Bold): the second mark carries the "Group" tag and is ~73px, so five marks fill ~233px of
                the 240px row and a sixth needs ~273px; only just above 1024px, where the row is ~232px, does English wrap four over
                five. A reviewer who counted every mark at 36px got six over three here.
                2026-11-06 audit: `max-sm:max-w-72` does the same for a phone's 44px marks, five over four instead of seven over
                two, which read as a stray pair: five marks with the ~81px "Group" one fill ~273px of the 288px row, a sixth needs
                ~321px. Every mark, target size and label is unchanged.
                2026-11-18: GitHub is the tenth mark, so both caps hold five over five — the same first line, the second
                line one 36/44px mark longer (~196/220px of 240/288px; computed from the widths above, not re-measured).
                ⚠️ 2026-11-27: Telegram + WhatsApp make TWELVE marks, and the old caps wrapped them five, six, then ONE stray mark on
                every phone and mouse desktop. MEASURED in headless Chromium (a replica of this column on globals.css compiled for
                these classes, Open Runde, the "Group" tag in all eleven languages, mouse and touch, every px 320–1920): no stray mark
                and no overflow. Phones six over six (max-sm:max-w-84); 640–767 one line (max-md:gap-0: with the sm gap a wide tag
                left the twelfth alone up to ~654px); a mouse from xl six over six (xl:pc:max-w-70); from lg a mouse at 216px
                (pc:max-w-54) and a touch screen at 260px (lg:max-w-65), three lines each.
                ⛔ PER POINTER BECAUSE NO ONE lg CAP SERVES BOTH: a mouse strays from 236px (six 36px marks then fit line two), a
                touch screen strays below 236px (line two holds four 44px marks, and a wide tag — "Kumpulan", "グループ" — leaves
                three on line one). Re-measure after any change to a mark, the tag, a padding or the count. */}
            <div className="-mx-2 mobile:-mx-3 flex flex-wrap items-center gap-1 pt-1 max-sm:col-span-full max-sm:max-w-84 max-md:gap-0 max-sm:pt-0 lg:max-w-65 pc:max-w-54 xl:pc:max-w-70">
              {/* ⛔ ONE LIST, NOT SEVEN HAND-WRITTEN ANCHORS (src/lib/socials.ts). The row carried three
                  channels and the owner asked for all of them plus the community group; a data list is
                  what stops the next addition from being another copy-pasted anchor with a different
                  rel or a missing hover class. A follower count renders only where socials.ts has a
                  verified one — see the ⛔ note there on why they are empty today. */}
              {SOCIALS.map((s) => {
                const Icon = SOCIAL_ICON[s.key]
                // A brand name is the same in every language (label === labelVi) and must not go to the translator
                // ("Threads" would come back as a common noun); the one real phrase does.
                const name = s.label === s.labelVi ? s.label : tr(s.label, s.labelVi)
                return (
                  <a
                    key={s.key}
                    href={s.href}
                    onClick={handleExternalClick}
                    target="_blank"
                    /* `me` only where the channel IS eno — see the flag's note in socials.ts. */
                    rel={s.me ? 'noopener noreferrer me' : 'noopener noreferrer'}
                    aria-label={socialAria[s.key]}
                    /* ⛔ NO `title`. It carried the same string as `aria-label`, which some
                       screen-reader/browser pairs announce twice, and the visible "Group" tag below
                       already does the job it was added for (both reviewers, in the same round). */
                    className="inline-flex items-center gap-1 rounded-full p-2 mobile:p-3 text-muted-foreground transition-colors hover:text-accent-foreground"
                  >
                    <Icon className="h-5 w-5" />
                    {/* ⚠️ A VISIBLE TAG, BECAUSE THE PAGE AND THE GROUP WEAR THE SAME FACEBOOK MARK
                        and a tooltip does not exist on touch (a reviewer's catch, twice). Two
                        alternatives were ruled out: a second path in the brand mark breaks the
                        single-path brand-glyph policy at the top of this file, and the sprite's
                        `Users` glyph is NOT in CRITICAL_GLYPHS — drawing it here would re-bind
                        `glyphs-rest.svg` (~188 KB) to every page, which is the regression the same
                        commit removes (src/lib/critical-glyphs.guard.test.ts). */}
                    {s.key === 'facebook-group' && (
                      <span className="text-t-meta font-semibold">{tr('Group', 'Nhóm')}</span>
                    )}
                    {/* `> 0`, not `!= null`: a channel that genuinely has zero followers should show
                        no badge rather than a literal "0" (a reviewer's catch). */}
                    {s.followers != null && s.followers > 0 && (
                      <span className="text-t-meta font-semibold tabular-nums" title={`${name}: ${s.followers.toLocaleString(lang === 'vi' ? 'vi-VN' : 'en-US')}`}>
                        {formatFollowers(s.followers)}
                      </span>
                    )}
                  </a>
                )
              })}
            </div>
          </div>

          {/* ⚠️ THE LINK GROUPS ARE ONE ACCORDION ON A PHONE, AND THE SAME GRID AS BEFORE FROM sm UP.
              Measured on prod at 390: the footer was 1,748px — five fully expanded groups stacked above
              the legal block, 53 small links a thumb had to scroll past on every page. Each group is a
              ui/disclosure row with `collapse="below-sm"`: its panel is NEVER `hidden`, so its links are in the
              server HTML and displayed for every crawler (Seobility skipped them under `hidden` / until-found:
              crawl 7, 2026-11-25), and only a phone collapses a closed group, by CSS (globals.css). On a phone,
              find-in-page no longer reaches a closed group's links. From 40rem the root is `display: contents`, so each item is a direct
              grid child exactly where its <div> used to be, and globals.css (#app-footer) hides the rows'
              headers and forces every panel open. (Until 2026-11-25 that also had to hold before hydration: the
              server rendered a closed panel as a plain `hidden`, which Tailwind preflight hides with an @layer base
              !important. So the panel's `display` override lives in @layer base with !important. It is
              measured with the JS chunks blocked: desktop is unchanged, pixel for pixel, with no shift
              at hydration. The panels carry no `hidden` now; the rule stays as the desktop's guarantee.)
              Each group keeps its static level-3 heading for sm+ (role="heading" aria-level=3 since 2026-11-19: the HTML held each
              title twice as <h3>, the hidden copy an empty section to answer engines); on a phone the row's own header is the h3, so
              the outline stays h2 → h3 at every width.
              ⚠️ The phone hairlines are the ITEM's own `border-b` (the primitive's, last one dropped),
              not `divide-y` on the root: the item's `sm:border-b-0` would otherwise have to be a bare
              `border-b-0`, and a plain utility outranks divide-y's `:where()` rule, so the lines vanish.
              ⛔ NOT BASE UI'S ACCORDION SINCE 2026-11-25, AND MEASURED BEFORE THE SWAP (UX program 2 A12 item 1, 2026-10-04, had kept
              it and asked for a re-measure first). Mounting its five panels read getComputedStyle once per panel (Base UI 1.6
              useCollapsiblePanel, in a layout effect, unconditionally), and its CompositeList registered the items with a setState in a
              layout effect: a Sync update inside the HYDRATION commit, which makes React flush every passive effect of the page in the
              same task. A React commit probe on the phone home (main b3a89597e) found exactly two components scheduling Sync there:
              this accordion and SortStrip's tabs. The reasons the other options were ruled out (native <details name> included): ui/disclosure.tsx. */}
          <div {...DISCLOSURE_GROUP} className="col-span-2 w-full sm:contents">
            {/* Explore — crawlable internal links to every /c/{slug} category landing that has
                listings (SEO internal linking; the empty ones are FOOTER_HIDDEN_CATEGORIES, above).
                Slugs and bilingual names come from NAV_CATEGORIES, a
                slug/name/nameVi projection of the canonical taxonomy.
                ⚠️ NOT `TAXONOMY` ITSELF. This is a client component rendered by 30 route files, so
                its imports ship with all of them — and taxonomy.ts is 70,775 bytes, almost all of it
                subcategory icons and search-synonym keyword arrays these fifteen links never read.
                src/lib/taxonomy-nav.test.ts asserts the projection still matches, so it cannot
                drift. */}
            <DisclosureItem
              className="border-border/60 sm:col-span-2 sm:space-y-3 sm:border-b-0"
              triggerClassName="min-h-11 items-center py-3 text-sm"
              collapse="below-sm"
              trigger={tr('Explore', 'Khám phá')}
              // ⚠️ h3, NOT h2 — SAME CLASSES, SAME PIXELS. See the tagline <h2> above: a link group
              // inside the footer is a CHILD of the footer, not a peer of the page's own sections,
              // and five sibling h2s with nothing above them is what made the outline flat. The
              // class string is untouched precisely so this stays a semantics-only change.
              // (`hidden … sm:block`: below sm the row's own h3 header right after it is the heading.)
              lead={<p role="heading" aria-level={3} className="hidden text-sm font-bold text-foreground sm:block">{tr('Explore', 'Khám phá')}</p>}
            >
              {/* `text-base leading-normal` restores the 16/24 the list inherited from <body> before it
                  sat in a panel (the accordion panel's text-sm/leading-relaxed would grow every desktop row). */}
              <div className="pb-3 text-base leading-normal text-body sm:pb-0">
                <ul className="grid grid-cols-2 gap-x-6 sm:gap-y-2 lg:gap-x-8">
                  {/* Each link is a way IN, so it wears the entry label — "Find a teacher", not "Teachers"
                      (nav audit N8, category-entry-label.ts); the slug and href are the category's own.
                      ⛔ IN THE OWNER'S LEAD ORDER, read across the two columns (owner, 2026-10-10: "put find a
                      teacher to number 4 everywhere") — Rentals | Jobs, Services | Find a teacher, Electronics
                      | …, the rest in taxonomy order (category-lead.ts). Sorted here, not in TAXONOMY. */}
                  {leadFirst(NAV_CATEGORIES.filter((cat) => !FOOTER_HIDDEN_CATEGORIES.has(cat.slug))).map((cat) => ({ ...cat, ...categoryEntryLabel(cat) })).map((cat) => (
                    <li key={cat.slug}>
                      {/* max-sm: a 44px row per link (D-TAP) with no gap between rows, so no row's hit
                          area can overlap its neighbour's — the tap-44 trap, avoided by real height. */}
                      {/* teacherSurfaceHref: on eno.forum "Find a teacher" is eno.vn's page (the forum 308s it there,
                          src/lib/teachers/surface.ts), linked directly; every other category, and eno.vn, unchanged. */}
                      {/* 2026-11-06 audit: 14px body ink, not 12px tertiary grey — two judges read the desktop link grid as fine print. */}
                      <a href={siteHref(teacherSurfaceHref(localizedHref(`/c/${cat.slug}`, lang)))} className="text-sm text-body transition-colors hover:text-accent-foreground max-sm:flex max-sm:min-h-11 max-sm:items-center">{tr(cat.name, cat.nameVi)}</a>
                    </li>
                  ))}
                </ul>
              </div>
            </DisclosureItem>

            {/* Link columns */}
            {columns.map((col) => (
              <DisclosureItem
                key={col.title}
                className={`border-border/60 sm:space-y-3 sm:border-b-0${col.wide ? ' lg:col-span-2' : ''}`}
                triggerClassName="min-h-11 items-center py-3 text-sm"
                collapse="below-sm"
                trigger={col.title}
                // h3 for the same reason as "Explore" above — one tier below the footer's tagline
                // heading, so the document outline reads h1 → h2 → h3 with no skipped level.
                lead={<p role="heading" aria-level={3} className="hidden text-sm font-bold text-foreground sm:block">{col.title}</p>}
              >
                <div className="pb-3 text-base leading-normal text-body sm:pb-0">
                  <ul className={col.wide ? 'sm:space-y-2 lg:grid lg:grid-cols-2 lg:gap-x-8 lg:gap-y-2 lg:space-y-0' : 'sm:space-y-2'}>
                    {col.links.map((link) => (
                      <li key={link.label}>
                        {/* href stays a REAL url for a11y / middle-click / cmd-click; a plain
                            left-click on a forum link goes through goToForum() — a plain same-tab
                            hop to the canonical forum host, which leaves the native apps for the
                            system browser (D18). Every
                            other link gets handleExternalClick, which is a no-op unless the
                            href is genuinely third-party AND we're in the native shell — so
                            the internal routes behave exactly as before, and a future off-site
                            link here can't silently become a hard exit. */}
                        {/* ⚠️ `rel` IS ONLY EVER `noopener` HERE, NEVER `nofollow`. It is carried on
                            the link object (undefined for every same-origin row) so that the eno.vn
                            column's dofollow decision is made once, in src/lib/cross-site-links.ts,
                            rather than being re-litigated in the footer markup. */}
                        {/* ⛔ THROUGH localizedHref, IN ONE PLACE: every Vietnamese page's footer linked the English /help, /c/rentals,
                            /schools and /hcmc-rent-index, so Google rarely met their /vi pages (GSC 2026-12-22). A link that names
                            its target's language (`hrefLang`) stays where it points. */}
                        <a
                          href={siteHref(link.hrefLang ? link.href : localizedHref(link.href, lang))}
                          rel={link.rel ?? appPageRel(link.href) ?? filterLinkRel(link.href)}
                          hrefLang={link.hrefLang}
                          onClick={link.forumPath
                            ? (e) => {
                                if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
                                e.preventDefault()
                                goToForum(link.forumPath!)
                              }
                            : handleExternalClick}
                          // 2026-11-06 audit: 14px body ink, not 12px tertiary grey, the same as the Explore links above.
                          className="text-sm text-body transition-colors hover:text-accent-foreground max-sm:flex max-sm:min-h-11 max-sm:items-center"
                        >{link.label}</a>
                      </li>
                    ))}
                  </ul>
                </div>
              </DisclosureItem>
            ))}
          </div>
        </div>
        )}

        {/* Legal identity of the operator — Decree 52/2013 Đ.36/Đ.29 requires the
            company name, address, ERC and contacts displayed on the site. Values
            come from src/lib/site-legal.ts (placeholders until the ERC is issued).

            ⛔ MARKETPLACE ONLY (owner, 2026-08-17: "remove Công ty TNHH ENO (đang đăng ký thành
            lập) … Google Play · coming soon part on eno.forum"). Every field in this block is a
            statement about the PENDING VIETNAMESE ENTITY registering as eno.vn's sàn TMĐT — its
            name, head office, ERC, legal representative, and the MoIT registration it has in
            flight. eno.forum is a different operator by design (see src/lib/site-legal.ts), so
            printing that entity's registration status there asserted something untrue about a
            company the notice does not describe. It is the same class of error as eno.forum
            carrying "© eno.vn", which SITE_NAME already fixed two rows down.

            ⚠️ NOT A LEGAL SIMPLIFICATION, AND WORTH SAYING PLAINLY: Decree 52's operator-disclosure
            duty attaches to a site by what it does and who it serves, not by which block a
            component renders. Removing this from eno.forum removes a disclosure about the WRONG
            entity; it does not discharge any duty eno.forum may have of its own. When the second
            entity is incorporated, the fix is to fill in `OPERATORS.services` and drop this gate —
            not to leave the forum with no operator notice indefinitely. */}
        {IS_MARKETPLACE && (
        // 2026-11-06 audit: on the compact footer no link grid sits above this block, so its own top margin only stacked on
        // the footer's pt-8 (80px of air under a desktop tool page, 52px on a phone); there the hairline is the separation.
        // TWO COLUMNS FROM sm (owner, 2026-11-25: "left company info right download app box"): the company's disclosures on the
        // left, the app card on the right, top-aligned; a phone stacks them as before (the card is hidden there anyway).
        <div className={`${compact ? '' : 'mt-12 max-sm:mt-5 '}border-t border-border/60 pt-6 text-t-meta leading-relaxed text-body max-sm:pt-4 sm:flex sm:items-start sm:justify-between sm:gap-10`}>
          <div className="min-w-0 space-y-1">
          <p className="font-semibold text-muted-foreground">{COMPANY.name}</p>
          {companyDetails && (<>
          <p>{tr('Head office', 'Trụ sở')}: {COMPANY.address}</p>
          {/* ⚠️ THE TWO NEW LINES HERE ARE MOCKS AWAITING REAL VALUES (owner, 2026-08-02: "place
              suggested as mock for now then we fill up"). They were chosen by reading what Chợ Tốt
              and Shopee actually publish — the licensed Vietnamese marketplaces closest to this one
              — and each is a disclosure we were simply omitting:
                · legal representative — Chợ Tốt: "Người đại diện theo pháp luật: Nguyễn Trọng Tấn"
                · who is accountable for content — required where a site carries user-generated
                  material, which here is listings, 1:1 chat AND a forum
              The ERC line also gained the ISSUING AUTHORITY: we showed the number and the date but
              never the issuer, which both peers print ("do Sở KH & ĐT TP.HCM cấp ngày…").
              All three render "đang cập nhật" until src/lib/site-legal.ts is filled in — same
              PENDING constant as the ERC, so one grep still finds the whole set and nothing here
              invents a plausible-looking value. */}
          <p>{tr('Legal representative', 'Người đại diện theo pháp luật')}: {COMPANY.legalRep}</p>
          <p>
            {tr('Business registration no.', 'GCN ĐKDN số')}: {COMPANY.erc}
            {' · '}{tr('issued by', 'do')}: {COMPANY.ercAuthority}
            {' · '}{tr('on', 'cấp ngày')}: {COMPANY.ercIssued}
          </p>
          <p>{tr('Responsible for content', 'Chịu trách nhiệm nội dung')}: {COMPANY.contentManager}</p>
          {/* The phone is a tel: link only once the operator is registered — the same gate /contact
              uses. Until then COMPANY.phone is the PENDING placeholder, and a tel: link to "đang cập
              nhật" would dial nothing. */}
          {/* ⚠️ LINKS IN RUNNING TEXT ARE UNDERLINED (axe link-in-text-block; owner-approved 2026-11-14): the two are
              set inside a sentence of the same muted ink, so colour alone cannot say "link". The footer is outside
              <main>, so globals.css's `main p a` rule does not reach it. */}
          <p>
            {tr('Email', 'Email')}: <a href={`mailto:${COMPANY.email}`} className="underline decoration-1 underline-offset-3 transition-colors hover:text-accent-foreground">{COMPANY.email}</a> · {tr('Phone', 'Điện thoại')}:{' '}
            {OPERATOR_REGISTERED
              ? <a href={`tel:${COMPANY.phone.replace(/[^\d+]/g, '')}`} className="underline decoration-1 underline-offset-3 transition-colors hover:text-accent-foreground">{COMPANY.phone}</a>
              : COMPANY.phone}
          </p>
          <p className="text-ink-4">{tr('E-commerce platform registration with the Ministry of Industry and Trade: in progress.', 'Đăng ký sàn giao dịch TMĐT với Bộ Công Thương: đang thực hiện.')}</p>
          </>)}
          {/* ⛔ THE STORE LINKS COME FROM src/lib/app-store-links.ts, THE ONE MODULE THE HEADER'S "Get the
              app" CONTROL ALREADY READS. This slot used to read its own pair of empty constants in
              site-legal.ts, so while the header linked the live Play listing (versionCode 3, 2026-09-15)
              the footer still said "Google Play · coming soon" on every page (owner, 2026-09-17: "add
              google app link") — two sources for one fact, drifting exactly as that module's header
              says it exists to prevent. Those constants are deleted, not left beside this.
              ✅ BOTH STORES ARE LIVE (App Store since 2026-11-07). A phone sees only its own (owner, 2026-11-08:
              "apple device should be shown ios download and android one the android version"): `data-store`
              meets the pre-paint `os-ios` / `os-android` class in globals.css, so the server renders both and
              the other store is gone before the first frame; a desktop keeps both. */}
          {/* ⛔ THE PRODUCT HUNT BADGE IS GONE (owner, 2026-11-24: "remove producthunt"), and the app is asked for with a QR
              (same day: "put qr on footer nicely visibly asking to download the app").
              A PHONE keeps the plain row: it cannot scan its own screen, and it sees only its own store (data-store).
              FROM sm, a card: the code on a white plate (a QR inverted by dark mode does not scan on many readers, as in the
              header's panel, app-download.tsx), the ask, and both stores. The code is public/badges/app-qr.svg, made once
              from https://eno.vn/app with qrcode-generator, the header's encoder: /app sends each scanning device to its own
              store. A static file costs no script, and the payload never changes.
              ⚠️ "FROM sm" IS WIDTH, NOT DEVICE (Opus gate, 2026-11-24): an iPad or a landscape phone is ≥640px and cannot scan its own
              screen either. The pre-paint `os-ios` / `os-android` classes (globals.css) swap the card back for the row there, before
              the first frame, and `data-app-download` drops the card inside the app shell (html.native). */}
          <div data-app-row="" className="mt-3 flex flex-wrap items-center gap-2 sm:hidden">
            <span className="text-ink-4">{tr('Get the app', 'Tải ứng dụng')}:</span>
            {STORES.map((store) => (
              <a
                key={store.name}
                data-store={store.os}
                href={store.href}
                onClick={handleExternalClick}
                target="_blank"
                rel="noopener noreferrer"
                className="rounded-full border border-border/60 px-3 py-1 transition-colors hover:text-accent-foreground"
              >
                {store.name}
              </a>
            ))}
          </div>
          </div>
          <div data-app-qr="" data-app-download="" className="hidden shrink-0 items-center gap-4 rounded-2xl border border-border/60 p-3 pr-5 sm:inline-flex">
            <div className="shrink-0 rounded-xl bg-white p-1.5">
              <img
                src="/badges/app-qr.svg"
                alt={tr('QR code — scan to download the eno app', 'Mã QR — quét để tải ứng dụng eno')}
                width={96}
                height={96}
                loading="lazy"
                decoding="async"
                className="h-24 w-24 [image-rendering:pixelated]"
              />
            </div>
            <div className="min-w-0">
              <p className="text-sm font-bold text-foreground">{tr('Get the eno app', 'Tải ứng dụng eno')}</p>
              <p className="mt-0.5 text-t-meta text-body">{tr('Scan with your phone’s camera — it opens the right store.', 'Quét bằng camera điện thoại — mở đúng cửa hàng ứng dụng.')}</p>
              <div className="mt-2 flex flex-wrap gap-2">
                {STORES.map((store) => (
                  <a
                    key={store.name}
                    data-store={store.os}
                    href={store.href}
                    onClick={handleExternalClick}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="rounded-full border border-border/60 px-3 py-1 text-t-meta transition-colors hover:text-accent-foreground"
                  >
                    {store.name}
                  </a>
                ))}
              </div>
            </div>
          </div>
        </div>
        )}

        {/* ⚠️ THE RULE IS BACK ON THIS ROW. It briefly lived on a separate counters row above; with
            the counters folded in here, that row is gone and this block needs its own separator
            again — otherwise the legal block runs straight into the copyright with no boundary. */}
        {/* ⚠️ TWO ROWS, BECAUSE THREE GROUPS DID NOT FIT IN ONE (owner, 2026-09-17: "stretch it make it
            fit properly or double rows for terms privacy etc links"). Copyright, counters and six
            legal links shared one `sm:flex-row`, so at every width between a phone and a wide desktop
            each group was squeezed until its own text broke mid-phrase: "All rights / reserved.",
            "Made in Saigon / ❤️", "30 / sellers". Row one is identity + counters; the links get a
            row of their own, where they can wrap as a whole row instead of word by word. */}
        <div className="mt-8 flex flex-col gap-4 border-t border-border/60 pt-6 text-t-meta text-body max-sm:mt-4 max-sm:gap-2 max-sm:pt-4">
        <div className="flex flex-col items-center gap-3 max-sm:items-start lg:flex-row lg:flex-wrap lg:justify-between">
          {/* `whitespace-nowrap` on each clause, `flex-wrap` on the line: a clause may move to the next
              line as a unit, but never breaks inside itself. */}
          <p className="flex flex-wrap items-center justify-center gap-x-1.5 gap-y-1 max-sm:justify-start">
            {/* ⚠️ SITE_NAME, NOT A LITERAL — a copyright line is a claim about WHO OPERATES THIS
                SITE, so eno.forum asserting "© eno.vn" was the licensed marketplace claiming
                ownership of a service it is not licensed to run. It survived the 2026-08-02 wordmark
                sweep because it hid among the eno.vn BACKLINKS the forum carries on purpose ("About
                eno.vn", "Browse the eno.vn marketplace") — those are wanted; this was not. Grepping
                the live forum for "eno.vn" returns ~28 hits and almost all of them are correct,
                which is exactly why this one needed reading rather than counting. */}
            <span className="whitespace-nowrap">© {new Date().getFullYear()} {SITE_NAME} — {tr('All rights reserved.', 'Mọi quyền được bảo lưu.')}</span>
            <span aria-hidden="true">·</span>
            <span className="whitespace-nowrap">{tr('Made in Saigon', 'Làm tại Sài Gòn')} <span aria-hidden="true">❤️</span></span>
          </p>
          {/* Live counters — visits, here now, members, sellers. Between the copyright clause and
              the legal links, so `justify-between` seats it in the middle of the row on desktop and
              it centres in the stack on mobile. Both editions carry it; the two visit counts are
              scoped per site (one database, two sites) while members and sellers are the community
              as a whole. */}
          <FooterStats />
          {/* Language + currency for every visitor, guests included — the only other control is in the
              signed-in account panel. Third in the row: right-aligned by `justify-between` on desktop,
              centred in the stack on a phone. Why it is not PreferencesInline: footer-preferences.tsx. */}
          <FooterPreferences />
        </div>

          {/* ⚠️ 44px ROWS ON A TOUCH-WIDTH SCREEN BY REAL HEIGHT, NOT `tap-44` (quality-11). These were bare
              16px text links that wrap to two or three rows on a phone, 8px apart — a `tap-44` hit area on
              each would overlap the row above by 20px, so a tap between rows would land on whichever link
              painted last (globals.css: "PREFER NOT NEEDING IT"). `max-sm:min-h-11` with no row gap is the
              Explore/columns pattern above (D-TAP): rows 44px apart, no overlap, no pseudo-element. From sm
              up the row is unchanged. */}
          <div className="flex flex-wrap items-center justify-center gap-x-6 gap-y-2 max-sm:justify-start max-sm:gap-y-0 lg:justify-end">
            {/* The compact footer's link to help: its link columns, where Help center sat, are gone. */}
            {compact && <a href={siteHref(localizedHref('/help', lang))} className={LEGAL_LINK}>{tr('Help center', 'Trung tâm trợ giúp')}</a>}
            <a href={siteHref('/terms')} className={LEGAL_LINK}>{tr('Terms', 'Điều khoản')}</a>
            <a href={siteHref('/privacy')} className={LEGAL_LINK}>{tr('Privacy', 'Quyền riêng tư')}</a>
            <a href={siteHref('/regulations')} className={LEGAL_LINK}>{tr('Regulations', 'Quy chế')}</a>
            {/* ⚠️ IN THE LEGAL ROW ON EVERY PAGE, AND NOT ONLY FOR TIDINESS. Google Merchant Center
                verifies a store partly by FINDING the return policy on the site, and a page nothing
                links to is a page a crawler cannot report — the same failure /developers had in the
                2026-08-23 audit. It is also what a buyer looks for before paying a stranger. */}
            <a href={siteHref('/returns')} className={LEGAL_LINK}>{tr('Returns', 'Đổi trả')}</a>
            {/* ⚠️ REACHABLE WITHOUT SIGNING IN, AND THAT IS THE POINT. Google Play's Data safety
                form requires a public URL where account + data deletion can be requested by someone
                who has not installed the app and is not logged in — uninstalling must not be the
                only way out. The real control lives behind auth in Settings; this is the doorway to
                it, and a link in the footer is what makes it findable rather than merely existing. */}
            <a href={siteHref('/account-deletion')} className={LEGAL_LINK}>{tr('Delete account', 'Xoá tài khoản')}</a>
            {/* Consent withdrawal entry point — reopens the cookie banner (PDPL). */}
            <Button type="button" variant="bare" size="none" onClick={() => window.dispatchEvent(new CustomEvent('eno:open-consent'))} className="cursor-pointer text-t-meta font-normal transition-colors hover:text-accent-foreground max-sm:min-h-11">{tr('Cookie settings', 'Cài đặt cookie')}</Button>
          </div>
        </div>
      </div>
  )
}

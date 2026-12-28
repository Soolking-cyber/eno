'use client'

import Link from 'next/link'
import type { ComponentProps } from 'react'
import { useLanguage } from '@/context/language-context'
import { filterLinkRel } from '@/lib/filter-link-rel'
import { localizedHref } from '@/lib/lang-pinned'
import { appPageRel } from '@/lib/noindex-app-links'

/**
 * A `next/link` whose href follows the page's language — the `/vi` twin of a live pilot path (`/`,
 * `/c/furniture-appliances`) on a Vietnamese page, so a Vietnamese reader is never sent into the
 * English-pinned plain URL (A1-LANG). Anything else is passed through unchanged (localizedHref).
 *
 * ⚠️ FOR A SERVER COMPONENT THAT CANNOT SEE THE PAGE'S LANGUAGE (a shared block with no `params`). The
 * context's language starts at the variant the server rendered (language-context.tsx `initialLang`), so
 * the SSR href and the hydrating one agree; a later client-side switch to a machine-translated language
 * maps back to `en`, the variant those languages ride on.
 * ⚠️ ON A STOREFRONT'S OWN HOST the rendered `/vi` href is the same cached HTML as eno.vn's; that host has
 * no pilot, so src/proxy.ts answers its live `/vi` twins with a 308 to the apex (the reader lands on the
 * marketplace's Vietnamese page, not a 404).
 * ⛔ NOFOLLOW BY DEFAULT INTO A FILTERED VIEW OR A PRIVATE PAGE: robots.txt blocks `/?…` and `/vi?…` for the search engines, and a
 * followed link to one can end up "Indexed, though blocked by robots.txt" (Search Console, 2026-12-28: 4 home filters). A caller's
 * own `rel` wins.
 */
export function LocalizedLink({ href, rel, ...rest }: Omit<ComponentProps<typeof Link>, 'href'> & { href: string }) {
  const { lang } = useLanguage()
  return <Link href={localizedHref(href, lang)} rel={rel ?? (href.startsWith('/') ? appPageRel(href) ?? filterLinkRel(href) : undefined)} {...rest} />
}

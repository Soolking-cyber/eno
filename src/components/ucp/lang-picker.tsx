'use client'

import { LANGUAGES, rememberLanguageChoice, useLanguage, type Language } from '@/context/language-context'
import { LinkSelect } from '@/components/marketplace/custom-select'
import { hreflangOf } from '@/lib/lang-pinned'
import { ucpPath } from '@/lib/ucp-host'

/**
 * The page in each of its 23 languages: real links (`/`, `/vi`, `/<folder>` on ucp.<base>, src/lib/ucp-host.ts), so crawlers
 * find every copy; a pick loads that copy. Not language-context's setLang: on this host the address IS the language. The pick
 * is still recorded (rememberLanguageChoice): `/` negotiates, and English lives there.
 */
export function UcpLangPicker({ tone = 'light' }: { tone?: 'light' | 'dark' }) {
  const { tr, lang } = useLanguage()
  return (
    <LinkSelect
      value={lang}
      onChange={(code) => { rememberLanguageChoice(code as Language); window.location.assign(ucpPath(code)) }}
      options={LANGUAGES.map((l) => ({ value: l.code, label: l.native }))}
      hrefOf={(code) => ({ href: ucpPath(code), hrefLang: hreflangOf(code), lang: code })}
      label={tr('Language', 'Ngôn ngữ')}
      // Review 12-10: "Tiếng Việt" crowded the phone header; the code is enough there, and the list still names each language.
      shortLabel={lang.split('-')[0].toUpperCase()}
      wrapperClassName="shrink-0"
      className={tone === 'dark' ? DARK : LIGHT}
      activeClassName={tone === 'dark' ? DARK : LIGHT}
    />
  )
}

const LIGHT = 'min-h-10 rounded-full px-3 text-sm text-body hover:bg-muted'
// On the dark hero header: light text, a faint light wash on hover.
const DARK = 'min-h-10 rounded-full px-3 text-sm text-primary-foreground/80 hover:bg-primary-foreground/10 hover:text-primary-foreground'

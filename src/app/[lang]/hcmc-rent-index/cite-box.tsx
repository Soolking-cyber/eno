'use client'

import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Check, Copy } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { copyText } from '@/lib/copy-text'

/**
 * "Cite this data" — THE BACKLINK MECHANISM of /hcmc-rent-index (owner, 2026-09-27), so it is built to
 * be copied, not read: a ready-to-paste HTML link and a plain-text citation, each with its own button.
 *
 * ⚠️ NOT AN OPEN LICENCE. The terms are owner decision 9's: free to cite and quote, credit eno.vn, and a link is
 * WELCOME AND MAY BE NOFOLLOW — never required. It used to ask for the credit "with a link", and Google's spam policies
 * list requiring a link in terms of use, without letting the linking site qualify it (nofollow), as link spam; whether
 * a citing page links, and how, is the citer's call. No CC BY, and no `license` in the Dataset JSON-LD (owner ruling
 * R-f stands). `id="cite"` is the anchor the JSON-LD `usageInfo` points at, so the terms have one home; the page's
 * third FAQ answer says the same.
 *
 * ⚠️ THE SNIPPET IS ENGLISH ON BOTH LANGUAGES. It is pasted into somebody else's article, where the
 * dataset's English name and an English month are the stable form; the chrome around it translates.
 * `copyText` (src/lib/copy-text.ts) because navigator.clipboard is absent in the Android WebView; the
 * text stays selectable either way, so a failed copy costs the shortcut and never shows "Copied".
 *
 * ⚠️ ONE BOX FOR BOTH DATA PAGES, ONE WORDING OF THE TERMS: the HCMC Teacher Cost & Pay Index uses it too
 * (src/app/[lang]/hcmc-teacher-cost-pay-index). That page prints the same English on both language variants until
 * counsel answers (src/lib/teacher-cost-index.ts), so it passes `english` and the box says every word in English
 * there — the same pairs, their English half.
 *
 * `chart` (owner, 2026-12-09: infographics "where it makes sense … seamless integration"): the page's figures as a picture
 * (src/lib/infographics.ts), offered INSIDE this box rather than as a section of its own — the same terms, one more thing to
 * copy. Its snippet is English like the others, and its one link is the brand.
 */
type ChartEmbed = { src: string; alt: string; snippet: string }
export function CiteBox({ url, htmlSnippet, citation, english = false, chart }: { url: string; htmlSnippet: string; citation: string; english?: boolean; chart?: ChartEmbed }) {
  const { tr: visitorTr } = useLanguage()
  const tr: typeof visitorTr = english ? (en) => en : visitorTr
  const [copied, setCopied] = useState<'html' | 'text' | 'chart' | null>(null)

  const copy = async (which: 'html' | 'text' | 'chart') => {
    if (await copyText(which === 'html' ? htmlSnippet : which === 'chart' ? chart?.snippet ?? '' : citation)) {
      setCopied(which)
      setTimeout(() => setCopied((c) => (c === which ? null : c)), 1800)
    }
  }

  const copyButton = (which: 'html' | 'text' | 'chart', label: string) => (
    <Button variant="outline" size="sm" onClick={() => copy(which)} className="shrink-0 gap-1.5">
      {copied === which ? <Check className="size-4 text-success" aria-hidden /> : <Copy className="size-4" aria-hidden />}
      {copied === which ? tr('Copied', 'Đã sao chép') : label}
    </Button>
  )

  return (
    <section id="cite" className="mt-12 max-w-3xl scroll-mt-24 rounded-2xl border-2 border-accent-foreground/30 bg-card p-5" aria-labelledby="cite-heading">
      <h2 id="cite-heading" className="h-section text-foreground mb-2">{tr('Cite this data', 'Trích dẫn dữ liệu này')}</h2>
      {/* One whole sentence (the nine machine-translated languages get it in one piece), then the address it credits. */}
      <p className="text-sm text-body">
        {tr('Free to cite and quote. Please credit eno.vn; a link is welcome and may be nofollow.', 'Được tự do trích dẫn. Vui lòng ghi nguồn eno.vn; chúng tôi hoan nghênh liên kết, kể cả liên kết nofollow.')}
      </p>
      <p className="mt-1 text-sm">
        <a href={url} className="break-words font-semibold text-accent-foreground hover:underline">{url}</a>
      </p>

      <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-bold text-foreground">{tr('Link to this page (HTML)', 'Liên kết đến trang này (HTML)')}</h3>
        {copyButton('html', tr('Copy HTML', 'Sao chép HTML'))}
      </div>
      <pre className="mt-2 overflow-x-auto whitespace-pre-wrap break-all rounded-xl bg-tint p-3 font-mono text-t-meta text-foreground">
        <code>{htmlSnippet}</code>
      </pre>

      <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-bold text-foreground">{tr('Plain-text citation', 'Trích dẫn dạng văn bản')}</h3>
        {copyButton('text', tr('Copy citation', 'Sao chép trích dẫn'))}
      </div>
      <p className="mt-2 rounded-xl bg-tint p-3 text-sm text-foreground">{citation}</p>

      {chart && (
        <>
          <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-sm font-bold text-foreground">{tr('Embed this chart', 'Nhúng biểu đồ này')}</h3>
            {copyButton('chart', tr('Copy embed code', 'Sao chép mã nhúng'))}
          </div>
          {/* A plain <img>: a live picture at its own address, never through the image optimiser. Its size is fixed (1200x630). */}
          <img src={chart.src} alt={chart.alt} width={1200} height={630} loading="lazy" decoding="async" className="mt-2 h-auto w-full rounded-xl border border-border" />
          <pre className="mt-2 overflow-x-auto whitespace-pre-wrap break-all rounded-xl bg-tint p-3 font-mono text-t-meta text-foreground">
            <code>{chart.snippet}</code>
          </pre>
        </>
      )}

      <p className="sr-only" aria-live="polite">{copied ? tr('Copied', 'Đã sao chép') : ''}</p>
    </section>
  )
}

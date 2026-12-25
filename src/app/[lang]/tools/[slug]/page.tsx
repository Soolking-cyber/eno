import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { IS_SERVICES } from '@/lib/edition'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { localizedHref } from '@/lib/lang-pinned'
import { RENT_TOOLS, RENT_TOOL_SLUGS, rentToolPath } from '@/lib/rent-tools/registry'
import { liveTool } from '@/lib/tools/content'
import { formatInputValue } from '@/lib/tools/input-format'
import { formatAsOf, formatOutput, formatRate, runTool } from '@/lib/tools/run'
import { isChecklist, TOOL_LINKS, type Copy } from '@/lib/tools/spec'
import { moneyLocale } from '@/lib/vnd'
import { ExampleRows, Inputs, Limits, P, T, ToolPageShell, toolPageMetadata, type MoreLink } from '@/components/marketplace/rent-tool-page'
import { GeneratedToolCalculator } from './calculator'
import { GeneratedToolChecklist } from './checklist'
import { readyAnswers } from './ready-answers'

/**
 * /tools/<slug> (and /vi/tools/<slug>): a tool eno Reach wrote and a person approved (src/lib/tools/registry.ts), rendered from
 * its spec by the same page as the four rent tools: the answer, the calculator, how it works, a worked example the SERVER
 * computes (so the page answers without JavaScript), the FAQ with its FAQPage node, and links on. Every word is the spec's, as
 * text. An unregistered or unreviewed slug is a 404, and so is every tool on the services build (marketplace only, like the rent tools).
 * A checklist (spec.ts `kind`) has the same page with its list in the calculator's place, every item printed by the server, and no
 * worked example: the same FAQPage node and nothing more (no HowTo).
 */
export const revalidate = 3600

type Params = { params: Promise<{ lang: string; slug: string }> }

const TEXT = {
  example: { en: 'With these figures:', vi: 'Với các số sau:' },
  cannot: { en: 'Cannot compute with these figures', vi: 'Không tính được với các số này' },
  // Official figures (spec.ts `rates`, owner 2026-12-08): each shown with the official page it was read on and when.
  rates: { en: 'The official figures this tool uses, each with the official page it was read on:', vi: 'Các số liệu chính thức công cụ này dùng, kèm trang chính thức đã đọc:' },
  asOf: { en: 'read on {date}', vi: 'tra cứu ngày {date}' },
  // A checklist's line under its list, and its "how it works" heading: "Cách tính" (how it is worked out) would be wrong for one.
  ticks: { en: 'Your ticks stay in this browser and are never sent.', vi: 'Các mục bạn đánh dấu chỉ lưu trên trình duyệt này, không gửi đi đâu.' },
  howToUse: { en: 'How to use it', vi: 'Cách dùng' },
  // ⛔ TRUE ONLY WITH THE PRICE HAND-OFF ON: "Is anything I type stored?" answers no, and that panel keeps what the seller confirms (price-handoff.ts).
  // Added beside the answer, never into the spec: the spec is the text a person approved in Reach, held by its digest.
  handoff: {
    en: 'One exception: if you press “Continue to post with this price”, what you confirmed is kept on this device for the posting form.',
    vi: 'Trừ một trường hợp: nếu bạn nhấn “Tiếp tục đăng với giá này”, những gì bạn đã xác nhận được giữ trên thiết bị này cho biểu mẫu đăng tin.',
  },
}

export async function generateMetadata({ params }: Params): Promise<Metadata> {
  const { lang, slug } = await params
  await primeFolderCopy(lang)
  const spec = IS_SERVICES ? null : liveTool(slug)
  if (!spec) return {}
  return toolPageMetadata(`/tools/${slug}`, lang, { title: spec.title, description: spec.description })
}

export default async function Page({ params }: Params) {
  if (IS_SERVICES) notFound()
  const { lang, slug } = await params
  await primeFolderCopy(lang)
  const spec = liveTool(slug)
  if (!spec) notFound()
  const locale = moneyLocale(lang)
  const paragraphs = (c: Copy) => {
    const en = c.en.split(/\n\s*\n/)
    const vi = c.vi.split(/\n\s*\n/)
    // Paired by position; a language with fewer paragraphs keeps its text whole rather than pair the wrong ones.
    return en.length === vi.length ? en.map((p, i) => ({ en: p.trim(), vi: vi[i].trim() })) : [{ en: c.en, vi: c.vi }]
  }
  const lines = (c: Copy) => {
    const en = c.en.split('\n')
    const vi = c.vi.split('\n')
    return en.length === vi.length ? en.map((l, i) => ({ en: l.trim(), vi: vi[i].trim() })) : [{ en: c.en.replace(/\n/g, ' '), vi: c.vi.replace(/\n/g, ' ') }]
  }
  const more: MoreLink[] = [
    ...spec.related.map((href) => ({ href: localizedHref(href, lang), label: TOOL_LINKS[href] })),
    ...RENT_TOOL_SLUGS.filter((s) => !spec.related.includes(`/${s}`)).map((s) => ({ href: rentToolPath(s, lang), label: RENT_TOOLS[s].label, blurb: RENT_TOOLS[s].blurb })),
  ]
  if (!spec.related.includes('/tools')) more.push({ href: localizedHref('/tools', lang), label: TOOL_LINKS['/tools'] })

  if (isChecklist(spec)) {
    // Each item's page in this language, and the words its link prints, resolved here: the list's client code never loads spec.ts.
    const sections = spec.sections.map((sec) => ({
      title: sec.title,
      items: sec.items.map((it) => ({ text: it.text, why: it.why, ...(it.link && TOOL_LINKS[it.link] ? { href: localizedHref(it.link, lang), linkLabel: TOOL_LINKS[it.link] } : {}) })),
    }))
    return (
      <ToolPageShell
        lang={lang}
        path={`/tools/${slug}`}
        h1={spec.title}
        intro={spec.intro}
        calculator={<GeneratedToolChecklist slug={spec.slug} title={spec.title} sections={sections} />}
        runs={TEXT.ticks}
        howTitle={TEXT.howToUse}
        how={
          <>
            {paragraphs(spec.howItWorks).map((c, i) => <P key={i} c={c} />)}
            <Limits items={lines(spec.limitations)} />
          </>
        }
        faqs={spec.faqs}
        more={more}
      />
    )
  }
  const ex = runTool(spec, spec.example.inputs)
  const handoffOn = process.env.NEXT_PUBLIC_SELLER_PRICE_HANDOFF === '1' && spec.slug === 'used-item-asking-price-calculator'
  const faqs = handoffOn ? spec.faqs.map((f) => (f.q.en === 'Is anything I type stored?' ? { ...f, also: TEXT.handoff } : f)) : spec.faqs

  return (
    <ToolPageShell
      lang={lang}
      path={`/tools/${slug}`}
      h1={spec.title}
      intro={spec.intro}
      calculator={<GeneratedToolCalculator spec={spec} />}
      answers={readyAnswers(spec, locale)}
      how={
        <>
          {paragraphs(spec.howItWorks).map((c, i) => <P key={i} c={c} />)}
          <Inputs items={spec.inputs.map((i) => ({ term: i.label, def: i.help }))} />
          <Limits items={lines(spec.limitations)} />
          {spec.rates?.length ? (
            <>
              <P c={TEXT.rates} />
              <dl className="mt-3 divide-y divide-border border-y border-border">
                {spec.rates.map((r) => (
                  <div key={r.id} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2.5">
                    <dt className="text-base text-body"><T c={r.label} /></dt>
                    <dd className="shrink-0 text-base font-bold text-foreground">{formatRate(r.value, r.unit, locale)}</dd>
                    <dd className="w-full text-sm text-muted-foreground">
                      <a href={r.source.url} target="_blank" rel="nofollow noopener noreferrer" className="underline underline-offset-2">{r.source.name}</a>, <T c={TEXT.asOf} values={{ date: formatAsOf(r.asOf, locale) }} />
                    </dd>
                  </div>
                ))}
              </dl>
            </>
          ) : null}
        </>
      }
      example={
        <>
          <P c={TEXT.example} />
          <ExampleRows
            rows={[
              ...spec.inputs.map((i) => {
                const v = formatInputValue(i, spec.example.inputs[i.id], locale) // at the input's precision, not an output's
                // A choice prints its own words in each language; any other value is a figure in this page's grouping.
                return typeof v === 'string' ? { label: i.label, value: v } : { label: i.label, value: v[locale] }
              }),
              ...spec.outputs.map((o) => {
                const v = ex.outputs[o.id]
                return { label: o.label, value: v === null ? TEXT.cannot[locale] : formatOutput(v, o.format, locale), strong: true }
              }),
            ]}
          />
          {ex.notes.map((i) => <P key={`n${i}`} c={spec.notes[i].text} />)}
        </>
      }
      faqs={faqs}
      more={more}
    />
  )
}

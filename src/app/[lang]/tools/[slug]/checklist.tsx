'use client'

import { useEffect, useState } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { fillBilingual } from '@/components/marketplace/bilingual'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'

/**
 * A generated checklist (src/lib/tools/spec.ts `kind: "checklist"`), ticked in the reader's browser: each section's items with why
 * each matters and, where the spec names one, the eno.vn page of matching listings. The server prints every word (the list is the
 * page's content, read with or without JavaScript); ticking needs JavaScript.
 * ⛔ TICKS LIVE IN localStorage ONLY, by the tool's slug and each item's English (an item keeps its tick wherever a rewrite moves
 * it; a changed item starts unticked). Read after the first render, so the server's page and the first client render agree, and
 * every read and write is in try/catch: with storage blocked (a private window, a WebView) the ticks hold for the visit, nothing breaks.
 * ⛔ UI rules (owner, 2026-11-13: fewer lines and words): one count line with its reset, no progress bar, no extra row per item.
 */
type Copy = { en: string; vi: string }
export type ChecklistViewItem = { text: Copy; why: Copy; href?: string; linkLabel?: Copy }
export type ChecklistViewSection = { title: Copy; items: ChecklistViewItem[] }

export const checklistStorageKey = (slug: string) => `eno:tool-checklist:${slug}`

function readTicks(slug: string, known: ReadonlySet<string>): Set<string> {
  try {
    const raw = localStorage.getItem(checklistStorageKey(slug))
    const list: unknown = raw ? JSON.parse(raw) : []
    return new Set(Array.isArray(list) ? list.filter((x): x is string => typeof x === 'string' && known.has(x)) : [])
  } catch {
    return new Set()
  }
}

function writeTicks(slug: string, ticks: ReadonlySet<string>) {
  try {
    if (ticks.size) localStorage.setItem(checklistStorageKey(slug), JSON.stringify([...ticks]))
    else localStorage.removeItem(checklistStorageKey(slug))
  } catch { /* storage blocked or full: the ticks hold for this visit */ }
}

export function GeneratedToolChecklist({ slug, title, sections }: { slug: string; title: Copy; sections: ChecklistViewSection[] }) {
  const { tr } = useLanguage()
  const c = (x: Copy) => tr(x.en, x.vi)
  const keys = sections.flatMap((s) => s.items.map((it) => it.text.en))
  const [done, setDone] = useState<ReadonlySet<string>>(() => new Set())
  // Once a page: its items never change under it.
  useEffect(() => { setDone(readTicks(slug, new Set(keys))) }, [slug])
  const save = (next: Set<string>) => { setDone(next); writeTicks(slug, next) }
  const toggle = (key: string, on: boolean) => {
    const next = new Set(done)
    if (on) next.add(key)
    else next.delete(key)
    save(next)
  }
  const count = keys.filter((k) => done.has(k)).length
  const doneLine = fillBilingual(tr('{n} of {m} done', 'Đã xong {n}/{m}'), '{n} of {m} done', { n: String(count), m: String(keys.length) })
  const fid = (si: number, ii?: number) => (ii === undefined ? `cl-${si}` : `cl-${si}-${ii}`)

  return (
    <div role="group" aria-label={c(title)}>
      <p className="flex min-h-8 items-center gap-3 text-base text-body">
        <span aria-live="polite">{doneLine}</span>
        {count > 0 && <Button type="button" variant="link" size="sm" className="px-0" onClick={() => save(new Set())}>{tr('Reset', 'Đặt lại')}</Button>}
      </p>
      {sections.map((s, si) => (
        <section key={si} aria-labelledby={fid(si)} className="mt-6">
          <h2 id={fid(si)} className="text-t-h3 text-foreground">{c(s.title)}</h2>
          <ul className="mt-2 divide-y divide-border">
            {s.items.map((it, ii) => {
              const key = it.text.en
              const on = done.has(key)
              return (
                <li key={key} className="py-3">
                  {/* The box and its words are one label; the why and its link sit outside it, so following the link never ticks. */}
                  {/* Named by its words outright: Base UI's box is a span, which a wrapping <label> does not name. */}
                  <label className="flex cursor-pointer items-start gap-3">
                    <Checkbox checked={on} onChange={(v) => toggle(key, v)} aria-labelledby={`${fid(si, ii)}-t`} aria-describedby={`${fid(si, ii)}-w`} className="mt-0.5 h-5 w-5 shrink-0" />
                    <span id={`${fid(si, ii)}-t`} className={on ? 'text-base font-semibold text-muted-foreground' : 'text-base font-semibold text-foreground'}>{c(it.text)}</span>
                  </label>
                  <p id={`${fid(si, ii)}-w`} className="mt-1 pl-8 text-base leading-relaxed text-body">
                    {c(it.why)}
                    {it.href && it.linkLabel ? (
                      <>
                        {' '}
                        <Link href={it.href} className="text-accent-foreground underline underline-offset-2">{c(it.linkLabel)}</Link>
                      </>
                    ) : null}
                  </p>
                </li>
              )
            })}
          </ul>
        </section>
      ))}
    </div>
  )
}

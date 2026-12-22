'use client'

import * as React from 'react'
import Link from 'next/link'
import { Briefcase, MessageSquareText, Search } from '@/components/ui/icons'
import { Chip } from '@/components/ui/chip'
import { Input } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { CustomSelect } from '@/components/marketplace/custom-select'
import { EmptyState } from '@/components/ui/empty-state'
import { useLanguage } from '@/context/language-context'
import { fold } from '@/lib/fold'
import { localizedHref } from '@/lib/lang-pinned'
import { formatInteger, moneyLocale } from '@/lib/vnd'
import { cn } from '@/lib/utils'
import { KIND_LABEL, SCHOOL_KINDS, isSchoolKind, type SchoolKind, areaLabel } from '@/lib/schools/constants'
import { compareSchools, isSchoolSort, normEmployer, positivePct, type SchoolSort } from '@/lib/schools/logic'
import type { SchoolListRow } from '@/lib/schools/queries'
import { schoolPageIndexable } from '@/lib/schools/page-seo'
import { SchoolLiveProvider, useSchoolLive } from './school-live'
import { VoteControl } from './vote-control'
import { KindLabel, PayRange, PCT_MIN_VOTES, SchoolLogo } from './school-bits'
import { AwardBadge } from './award-badge'

type BoardRow = SchoolListRow

const ALL = 'all'

/**
 * The ranking board on /schools. The page hands over EVERY active school (server-rendered, so each is a
 * crawlable link); search, kind, area and sort run here, in the browser, and are mirrored into the URL
 * with replaceState so a filtered view can be shared. ⚠️ The filters are read from `location` AFTER
 * hydration, not with useSearchParams — that hook would put the whole list behind a Suspense boundary,
 * which hides it from crawlers (crawler-visible-html-contract.test.ts).
 * ⚠️ Rows are ORDERED by the counts the page was rendered with, and only re-ordered when a filter or the
 * sort changes: re-sorting on every live vote would move the row out from under the visitor's finger.
 */
export function SchoolsBoard({ rows, areas }: { rows: BoardRow[]; areas: string[] }) {
  const initial = React.useMemo(() => Object.fromEntries(rows.map((r) => [r.id, { up: r.up, down: r.down }])), [rows])
  return (
    <SchoolLiveProvider schoolIds={rows.map((r) => r.id)} initial={initial}>
      <Board rows={rows} areas={areas} />
    </SchoolLiveProvider>
  )
}

function Board({ rows, areas }: { rows: BoardRow[]; areas: string[] }) {
  const { tr, lang } = useLanguage()
  // While no school has a vote the list opens on A–Z, the order Top rated falls back to then (2026-11-07 audit: "Top rated"
  // selected over an alphabetical list read as a ranking nobody had made). Read from the rendered rows, so the server render
  // and the first client render agree; with a vote anywhere on the list it opens on Top rated, as before.
  const defaultSort: SchoolSort = rows.some((r) => r.up + r.down > 0) ? 'top' : 'name'
  const [q, setQ] = React.useState('')
  const [kind, setKind] = React.useState<SchoolKind | typeof ALL>(ALL)
  const [area, setArea] = React.useState<string>(ALL)
  const [sort, setSort] = React.useState<SchoolSort>(defaultSort)
  // A sort the visitor picked or a shared link carried: A–Z then stays in the URL even while it is the default (2026-11-06 gate
  // review). The default follows the votes, so a link that left it out would open on Top rated once the first vote lands.
  const sortPicked = React.useRef(false)

  // Read a shared/filtered URL once, after hydration (see the component note).
  React.useEffect(() => {
    const sp = new URLSearchParams(window.location.search)
    const k = sp.get('kind'), a = sp.get('area'), s = sp.get('sort'), text = sp.get('q')
    if (isSchoolKind(k)) setKind(k)
    if (a && areas.includes(a)) setArea(a)
    // 'net' has no tab: a shared ?sort=net shows as Top rated, so it IS Top rated (Wilson), never a label lie.
    if (isSchoolSort(s) && s !== 'net') { sortPicked.current = true; setSort(s) }
    if (text) setQ(text.slice(0, 80))
  }, [areas])

  // Mirror the filters into the URL without a navigation (no re-render of the server page). Only OUR keys
  // are written: utm_*/fbclid and anything else on a shared link stay for analytics (diff review). And
  // `.toString()`, not `.size`, which older iOS Safari does not have.
  React.useEffect(() => {
    const sp = new URLSearchParams(window.location.search)
    const put = (k: string, v: string | null) => { if (v) sp.set(k, v); else sp.delete(k) }
    put('kind', kind !== ALL ? kind : null)
    put('area', area !== ALL ? area : null)
    put('sort', sort !== defaultSort || (sort === 'name' && sortPicked.current) ? sort : null)
    put('q', q.trim() || null)
    const qs = sp.toString()
    const next = `${window.location.pathname}${qs ? `?${qs}` : ''}`
    if (next !== `${window.location.pathname}${window.location.search}`) window.history.replaceState(window.history.state, '', next)
  }, [kind, area, sort, q, defaultSort])

  // Ranked on the LIVE counts as of the moment a sort or filter is chosen (diff review), but not re-ranked
  // on every vote — a row must not jump from under the visitor's finger. The ref carries the latest counts
  // into the memo without making a vote one of its dependencies.
  const live = useSchoolLive()
  const countsRef = React.useRef(live.counts)
  countsRef.current = live.counts
  const shown = React.useMemo(() => {
    const needle = fold(q).trim()
    const alias = normEmployer(q)
    const c = countsRef.current
    return rows
      .map((r) => ({ ...r, up: c[r.id]?.up ?? r.up, down: c[r.id]?.down ?? r.down }))
      .filter((r) => kind === ALL || r.kind === kind)
      .filter((r) => area === ALL || r.districts.includes(area))
      .filter((r) => !needle || fold(r.name).includes(needle) || (alias.length > 1 && r.aliases.some((a) => a.includes(alias))))
      .sort(compareSchools(sort))
  }, [rows, q, kind, area, sort])

  const kindCounts = React.useMemo(() => {
    const m = new Map<string, number>()
    for (const r of rows) m.set(r.kind, (m.get(r.kind) ?? 0) + 1)
    return m
  }, [rows])

  const ranked = sort === 'top' || sort === 'net'
  // A number only for a school someone has up-voted, and only above the first school nobody has voted on: below
  // that the order is alphabetical, and a "#140" there reads as a verdict on a real employer; a school with only
  // down-votes gets none either, even when a filter has left no unvoted school above it (gate review). The numbers
  // count the ranked rows only, so they run #1, #2, #3 with no gap.
  const ranks = React.useMemo(() => {
    const out = new Map<string, number>()
    if (!ranked) return out
    let n = 0
    for (const r of shown) {
      if (r.up + r.down === 0) break
      if (r.up > 0) out.set(r.id, ++n)
    }
    return out
  }, [shown, ranked])
  // Under Top rated, while no row shown has a vote, the order falls to A–Z (logic.ts compareSchools); the count line says so.
  // Both counts are read (2026-11-06 gate review): the order's, frozen until a filter or the sort changes, so "A–Z" holds, and
  // the live ones every row prints, so a vote cast since, or a cached page's older zeros, never leave "no votes yet" over a row
  // that says "1 vote so far".
  const unranked = ranked && shown.length > 1 && shown.every((r) => { const c = live.counts[r.id] ?? r; return r.up + r.down === 0 && c.up + c.down === 0 })
  return (
    <section aria-labelledby="schools-board-h" className="mt-8">
      <h2 id="schools-board-h" className="sr-only">{tr('Ranking', 'Bảng xếp hạng')}</h2>

      <div className="flex flex-col gap-3 sm:flex-row sm:items-center">
        <label className="relative flex-1">
          <span className="sr-only">{tr('Search schools and centres', 'Tìm trường và trung tâm')}</span>
          <Search aria-hidden className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="search"
            value={q}
            onChange={(e) => setQ(e.target.value.slice(0, 80))}
            placeholder={tr('Search by name, e.g. ILA, VUS, BIS', 'Tìm theo tên, ví dụ ILA, VUS, BIS')}
            className="min-h-11 w-full rounded-xl pl-9"
            enterKeyHint="search"
          />
        </label>
        {/* The house picker (a bottom sheet on a phone — owner, 2026-10-18), in the filled idiom of the search
            field beside it; searchable once the list passes SEARCHABLE_FROM. `activeClassName` repeats the box, so a
            picked area reads as a value, not as the facet pills' accent fill. Its glyph is the facet pills' ⌄, not the form pickers'
            ⇅: a filter a row above the sort tabs, where ⇅ read as a sort control (2026-11-06 audit; custom-select.tsx `indicator`). */}
        <CustomSelect
          value={area}
          onChange={setArea}
          options={[{ value: ALL, label: tr('All areas', 'Mọi khu vực') }, ...areas.map((a) => ({ value: a, label: areaLabel(a, lang) }))]}
          label={tr('Area', 'Khu vực')}
          className="min-h-11 rounded-xl bg-tint px-4 font-normal text-foreground hover:bg-muted"
          activeClassName="min-h-11 rounded-xl bg-tint px-4 font-normal text-foreground hover:bg-muted"
          wrapperClassName="w-full sm:w-56"
          indicator="down"
        />
      </div>

      <div className="-mx-3 mt-3 flex gap-2 overflow-x-auto px-3 pb-1 sm:mx-0 sm:flex-wrap sm:px-0" role="group" aria-label={tr('Type', 'Loại')}>
        <Chip size="md" pressed={kind === ALL} onPressedChange={() => setKind(ALL)}>
          {tr('All', 'Tất cả')} <span className="tabular-nums opacity-70">{formatInteger(rows.length, moneyLocale(lang))}</span>
        </Chip>
        {SCHOOL_KINDS.filter((k) => kindCounts.get(k)).map((k) => (
          <Chip key={k} size="md" pressed={kind === k} onPressedChange={(p) => setKind(p ? k : ALL)}>
            {tr(KIND_LABEL[k].pluralEn, KIND_LABEL[k].pluralVi)} <span className="tabular-nums opacity-70">{formatInteger(kindCounts.get(k) ?? 0, moneyLocale(lang))}</span>
          </Chip>
        ))}
      </div>

      <Segmented
        className="mt-3 sm:max-w-lg"
        aria-label={tr('Sort', 'Sắp xếp')}
        value={sort === 'net' ? 'top' : sort}
        onValueChange={(v) => { sortPicked.current = true; setSort(v) }}
        // Short labels below `sm`: four segments at 390px leave ~85px each, and "Most reviewed" truncated.
        // From `sm` up each segment leaves ~110px of text: "Được đánh giá cao" needed 127 and was cut to "Được đánh gi…"
        // (sweep, 2026-10-22), so the Vietnamese long label is the shorter "Đánh giá cao".
        options={[
          { value: 'top', label: <><span className="sm:hidden">{tr('Top', 'Hàng đầu')}</span><span className="hidden sm:inline">{tr('Top rated', 'Đánh giá cao')}</span></> },
          { value: 'reviews', label: <><span className="sm:hidden">{tr('Reviews', 'Đánh giá')}</span><span className="hidden sm:inline">{tr('Most reviewed', 'Nhiều đánh giá')}</span></> },
          { value: 'hiring', label: <><span className="sm:hidden">{tr('Hiring', 'Tuyển')}</span><span className="hidden sm:inline">{tr('Hiring now', 'Đang tuyển')}</span></> },
          { value: 'name', label: 'A–Z' },
        ]}
      />

      <p className="mt-4 text-sm text-body" aria-live="polite">
        {shown.length === 1
          ? tr('1 school or centre', '1 trường hoặc trung tâm')
          : tr('{n} schools and centres', '{n} trường và trung tâm').replace('{n}', formatInteger(shown.length, moneyLocale(lang)))}
        {/* 2026-11-06 audit: "Top rated" sat over an alphabetical list with nothing to say why. While nobody has voted the order
            is A–Z, and the line says so. */}
        {unranked && ` · ${tr('no votes yet, so A–Z', 'chưa ai bình chọn, xếp A–Z')}`}
      </p>

      {shown.length ? (
        <ol className="mt-2 divide-y divide-border border-y border-border">
          {shown.map((r) => <BoardRowItem key={r.id} row={r} rank={ranks.get(r.id) ?? null} />)}
        </ol>
      ) : (
        <EmptyState
          className="mt-6"
          tone="dashed"
          icon={Search}
          title={tr('No school matches', 'Không có trường phù hợp')}
          subtitle={tr('Try another name or clear a filter. Missing a school? Tell us and we will add it.', 'Thử tên khác hoặc bỏ bớt bộ lọc. Thiếu trường? Hãy báo để chúng tôi bổ sung.')}
          action={<Link href="/schools/suggest" className="font-semibold text-accent-foreground hover:underline">{tr('Suggest a school', 'Đề xuất trường')}</Link>}
        />
      )}
    </section>
  )
}

function BoardRowItem({ row, rank }: { row: BoardRow; rank: number | null }) {
  const { tr, lang } = useLanguage()
  const live = useSchoolLive()
  const c = live.counts[row.id] ?? { up: row.up, down: row.down }
  const votes = c.up + c.down
  const pct = votes >= PCT_MIN_VOTES ? positivePct(c.up, c.down) : null
  const loc = moneyLocale(lang)
  const pay = row.pay.find((p) => p.period === 'hour') ?? row.pay[0]
  return (
    // A ruled row, not a ringed card with a gap under it: 172 boxes were the heaviest thing on the page, against the flat
    // canon (ui/rows.tsx — owner, 2026-07-24: "open borders with lines between elements") (2026-11-06 audit).
    <li className="flex items-start gap-2 py-2 sm:gap-3 sm:py-3">
      <div className="flex w-10 shrink-0 flex-col items-center sm:w-12">
        <VoteControl schoolId={row.id} schoolName={row.name} />
      </div>
      {/* ⚠️ A GRID, SO A PHONE'S DETAIL LINES RUN UNDER THE LOGO (2026-11-09, codex all20): with the vote column AND a 64px logo
          column, the kind, the areas and the vote line had ~240px on a 390px phone and wrapped on most rows. Below sm the logo
          sits beside the name only ('logo name' / 'meta meta'), and everything under the name takes the full width; from sm the
          logo is a column again ('logo name' / 'logo meta'), as before. One logo, one name: nothing is rendered twice.
          ⚠️ `sm:grid-rows-[auto_1fr]` (review r2): where the logo spans both rows and is taller than the name plus the
          details, auto rows would share the extra height and open a gap under the name; the details row takes it all. */}
      <div className="grid min-w-0 flex-1 grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 py-1 [grid-template-areas:'logo_name'_'meta_meta'] sm:grid-rows-[auto_1fr] sm:items-start sm:[grid-template-areas:'logo_name'_'logo_meta']">
        {/* `flex`: the logo is an inline <img> or inline-flex tile, and a block box would add a line-box's descender under it. */}
        <div className="flex [grid-area:logo]">
          <SchoolLogo slug={row.slug} logo={row.logo} name={row.name} kind={row.kind} size="row" />
        </div>
        <p className="flex items-baseline gap-2 [grid-area:name]">
          {rank !== null && <span className="text-xs font-semibold tabular-nums text-muted-foreground">#{rank}</span>}
          {/* nofollow on a thin entry only: its page is noindex (page-seo.ts), and Bing flagged two of them as "important pages
              using meta robots" because this list was a followed link to each (Webmaster Tools, 2026-12-08). Readers lose nothing. */}
          <Link href={localizedHref(`/schools/${row.slug}`, lang)} rel={schoolPageIndexable(row) ? undefined : 'nofollow'} className="line-clamp-2 break-words text-base font-semibold text-foreground hover:underline">
            {row.name}
          </Link>
        </p>
        <div className="min-w-0 [grid-area:meta]">
          {row.award && <p className="mt-1"><AwardBadge year={row.award.year} rank={row.award.rank} /></p>}
          {/* The kind and areas in body ink: they tell two similar names apart (2026-11-06 audit: small and pale on desktop). Up to
              two lines, not one cut short: on a phone the vote column already makes the row that tall, and the cut took the area
              count with it (2026-11-07 audit: "Language centre · District 12, Go V…"). One line on desktop, as before. */}
          <p className="mt-0.5 line-clamp-2 text-sm text-body">
            <KindLabel kind={row.kind} />
            {row.districts.length > 0 && <> · {row.districts.slice(0, 2).map((d) => areaLabel(d, lang)).join(', ')}{row.districts.length > 2 ? ` +${row.districts.length - 2}` : ''}</>}
          </p>
          <p className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            <span className={cn('font-semibold', pct === null ? 'text-muted-foreground' : pct >= 60 ? 'text-success' : pct >= 40 ? 'text-foreground' : 'text-destructive')}>
              {pct !== null ? tr('{n}% recommend', '{n}% đề xuất').replace('{n}', String(pct))
                : votes === 0 ? tr('No votes yet', 'Chưa có bình chọn')
                : votes === 1 ? tr('1 vote so far', 'Mới có 1 phiếu') : tr('{n} votes so far', 'Mới có {n} phiếu').replace('{n}', String(votes))}
            </span>
            {/* Only once there is one: "0 reviews" on all 172 rows was noise beside "No votes yet" (2026-11-06 audit). */}
            {row.reviews > 0 && (
              <span className="inline-flex items-center gap-1 text-muted-foreground">
                <MessageSquareText aria-hidden className="size-4" />
                {row.reviews === 1 ? tr('1 review', '1 đánh giá') : tr('{n} reviews', '{n} đánh giá').replace('{n}', formatInteger(row.reviews, loc))}
              </span>
            )}
            {row.jobs > 0 && (
              <Link href={localizedHref(`/schools/${row.slug}#jobs`, lang)} className="inline-flex items-center gap-1 font-semibold text-accent-foreground hover:underline">
                <Briefcase aria-hidden className="size-4" />
                {row.jobs === 1 ? tr('1 open job', '1 việc đang tuyển') : tr('{n} open jobs', '{n} việc đang tuyển').replace('{n}', formatInteger(row.jobs, loc))}
                {/* Whose jobs, for a screen reader's link list and a crawler (Seobility crawl 5: "1 open job" named five schools' pages). */}
                <span className="sr-only"> — {row.name}</span>
              </Link>
            )}
            {pay && <PayRange s={pay} className="text-foreground" />}
          </p>
        </div>
      </div>
    </li>
  )
}

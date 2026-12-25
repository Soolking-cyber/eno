// @vitest-environment jsdom
import * as React from 'react'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render } from '@testing-library/react'
import { renderToString } from 'react-dom/server'
import { LanguageProvider } from '@/context/language-context'
import { localizedHref, VI_PREFIX_PATHS } from '@/lib/lang-pinned'
import { POSTING_IS_FREE } from '@/lib/site-identity'
import { isPostableCategory, isTeacherSeekingPost, TEACHER_SEEKING_POST, typesFor } from '@/lib/taxonomy'
import { PostJobLink, TeacherProfileLink, TeachGuideLink, TeachingJobsLink } from './teaching-links'

// category-data.ts reads the database; the count's predicate is what is asserted, so the reads are captured.
// PostJobLink warms /post through the App Router on intent; the router is a spy here.
const h = vi.hoisted(() => ({ countArgs: [] as unknown[], scopeArgs: [] as unknown[][], prefetched: [] as string[] }))
vi.mock('next/navigation', () => ({ useRouter: () => ({ prefetch: (href: string) => { h.prefetched.push(href) } }) }))
vi.mock('@/lib/db', () => ({ db: { listing: { count: async (args: unknown) => { h.countArgs.push(args); return 25 } } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (...args: unknown[]) => { h.scopeArgs.push(args); return args[0] } }))
vi.mock('next/cache', () => ({ unstable_cache: (fn: unknown) => fn }))

const { TEACHING_JOBS, loadTeachingJobsCount } = await import('./category-data')

/**
 * ⛔ THE TWO TEACHING SURFACES POINT AT EACH OTHER (nav audit N8, 2026-10-05). /c/teachers holds teacher
 * PROFILES for schools to hire from; the jobs are under Jobs › Teaching. A teacher looking for work tapped
 * "Teachers" and found one profile — now /c/teachers says where the jobs are, with their live count, and /c/jobs
 * offers the profile form to a teacher who would rather be found.
 */
beforeEach(() => {
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['en-US'] })
  h.prefetched = []
})
afterEach(() => {
  cleanup()
  Reflect.deleteProperty(navigator, 'languages')
})

const html = (lang: 'en' | 'vi', node: React.ReactNode) =>
  renderToString(
    <LanguageProvider initialLang={lang} initialViDict={{}}>
      {node}
    </LanguageProvider>,
  )
const text = (lang: 'en' | 'vi', node: React.ReactNode) => {
  const el = document.createElement('div')
  el.innerHTML = html(lang, node)
  return (el.textContent ?? '').replace(/\s+/g, ' ').trim()
}
const anchor = (lang: 'en' | 'vi', node: React.ReactNode) => {
  const el = document.createElement('div')
  el.innerHTML = html(lang, node)
  return el.querySelector('a')
}

// What the page passes: the explorer's Jobs › Teaching view, through localizedHref with the marketplace's
// pilot lists (vitest runs as the services edition, where the pilot is off).
const pilot = { live: VI_PREFIX_PATHS, retired: [] }
const jobsHref = (variant: 'en' | 'vi') => localizedHref(`/?${new URLSearchParams(TEACHING_JOBS).toString()}`, variant, pilot)

describe('<TeachingJobsLink> — on /c/teachers', () => {
  it('says where the teaching jobs are, with the live count, in each language', () => {
    expect(text('en', <TeachingJobsLink count={25} href={jobsHref('en')} />)).toBe('Looking for a teaching job? Jobs › Teaching (25)')
    expect(text('vi', <TeachingJobsLink count={25} href={jobsHref('vi')} />)).toBe('Tìm việc dạy học? Việc làm › Giảng dạy (25)')
  })

  it('groups the count the reader’s way', () => {
    expect(text('en', <TeachingJobsLink count={1234} href={jobsHref('en')} />)).toContain('(1,234)')
    expect(text('vi', <TeachingJobsLink count={1234} href={jobsHref('vi')} />)).toContain('(1.234)')
  })

  it('opens Jobs › Teaching in the explorer — the `/vi` twin for a Vietnamese reader — nofollow, no prefetch', () => {
    expect(jobsHref('vi')).toBe('/vi?category=jobs&subcategory=teaching')
    expect(jobsHref('en')).toBe('/?category=jobs&subcategory=teaching')
    const a = anchor('vi', <TeachingJobsLink count={25} href={jobsHref('vi')} />)
    expect(a?.getAttribute('href')).toBe('/vi?category=jobs&subcategory=teaching')
    expect(a?.getAttribute('rel')).toBe('nofollow')
  })

  it('says nothing while Jobs › Teaching is empty — never a link to an empty aisle', () => {
    expect(html('en', <TeachingJobsLink count={0} href={jobsHref('en')} />)).toBe('')
  })
})

describe('<TeacherProfileLink> — on /c/jobs', () => {
  it('offers the teacher profile form, in each language', () => {
    expect(text('en', <TeacherProfileLink href="/teachers/join" />)).toBe('Want schools to find you? Create a teacher profile')
    expect(text('vi', <TeacherProfileLink href="/teachers/join" />)).toBe('Muốn trường học tìm đến bạn? Tạo hồ sơ giáo viên')
    expect(anchor('vi', <TeacherProfileLink href="/teachers/join" />)?.getAttribute('href')).toBe('/teachers/join')
  })
})

describe('loadTeachingJobsCount — the "(N)" is what the link opens', () => {
  it('counts live jobs in Jobs › Teaching with the explorer feed’s predicate, the default teacher scope kept', async () => {
    expect(await loadTeachingJobsCount()).toBe(25)
    expect(h.countArgs).toEqual([{ where: { verified: true, status: 'active', category: { slug: 'jobs' }, subcategorySlug: 'teaching' } }])
    // No `{ teachers: true }`: the feed applies the default exclusion to `?category=jobs` too.
    expect(h.scopeArgs).toEqual([[{ verified: true, status: 'active', category: { slug: 'jobs' }, subcategorySlug: 'teaching' }]])
  })
})

describe('/c/[category] wires both links through localizedHref, each on its own page', () => {
  // Read as source: an async server page over a live database (scope-parity-contract.test.ts does the same).
  const page = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/page.tsx'), 'utf8')

  it('the hrefs are localized in the page language', () => {
    expect(page).toMatch(/teachingJobsHref = localizedHref\(`\/\?\$\{new URLSearchParams\(TEACHING_JOBS\)\.toString\(\)\}`, lang\)/)
    // Through teacherSurfaceHref too: on eno.forum the form is eno.vn's, linked directly (src/lib/teachers/surface.ts); on
    // eno.vn it returns the localized path untouched (src/lib/teachers/host.surface.test.ts).
    expect(page).toMatch(/teacherJoinHref = teacherSurfaceHref\(localizedHref\('\/teachers\/join', lang\)\)/)
  })

  // /c/jobs' three lines, profile, guide, then the schools' door (`jobLines`).
  const JOB_LINES = String.raw`const jobLines = isJobs \? \(\s*<>\s*<TeacherProfileLink href=\{teacherJoinHref\} />\s*\{!IS_SERVICES && <TeachGuideLink />\}\s*<PostJobLink href=\{postHereHref\} />\s*</>\s*\) : null`
  // /c/teachers' two lines, jobs then guide, built once as `teacherLines` (batch 91 places them, below).
  const TEACHER_LINES = /const teacherLines = isTeachers && \(teachingJobs > 0 \|\| !IS_SERVICES\) \? \(\s*<>\s*<TeachingJobsLink count=\{teachingJobs\} href=\{teachingJobsHref\} \/>\s*\{!IS_SERVICES && <TeachGuideLink \/>\}\s*<\/>\s*\) : null/

  it('the jobs line is on /c/teachers, the profile line on /c/jobs', () => {
    expect(page).toMatch(TEACHER_LINES)
    // /c/jobs' three lines are built once as `jobLines` (owner-approved 2026-11-14, cook r06 jobs: two places, below).
    expect(page).toContain('const isJobs = cat.slug === TEACHING_JOBS.category')
    expect(page).toMatch(new RegExp(JOB_LINES))
  })

  it('the guide line is on both teaching pages, and only on the marketplace', () => {
    expect(page).toMatch(TEACHER_LINES)
    expect(page).toMatch(new RegExp(JOB_LINES))
    expect(page.match(/<TeachGuideLink \/>/g)).toHaveLength(2)
    expect(page.match(/<TeachingJobsLink\b/g)).toHaveLength(1)
  })

  /**
   * ⛔ TEACHERS FIRST ON A PHONE (UI climb batch 91, 2026-11-14): below sm, /c/teachers' two teacher-side lines follow the grid;
   * from sm, and on an empty page, they stay above it. Two server-rendered copies, CSS shows one per width — never a client move.
   */
  describe('batch 91: /c/teachers on a phone — the teacher lines after the grid', () => {
    const at = (re: RegExp) => { const m = re.exec(page); expect(m, String(re)).not.toBeNull(); return m!.index }
    // One row from sm, the schools' cover door first (owner-approved 2026-12-25, hub question 79).
    const above = /<div className=\{cn\('sm:mt-2 sm:flex sm:flex-wrap sm:gap-x-7 sm:gap-y-1 sm:\*:mt-0', listings\.length > 0 && 'max-sm:hidden'\)\}>\s*<TeacherCoverLink className="text-sm text-muted-foreground max-sm:hidden" \/>\s*\{listings\.length === 0 && teacherLines\}\s*<\/div>/
    const after = /\{teacherLines && <div className="mt-6">\{teacherLines\}<\/div>\}/
    it('above the row only on an empty page: over a grid they follow it at every width (25 Dec 2026)', () => {
      expect(at(above)).toBeLessThan(at(/<div aria-hidden className="mt-4 border-t border-border sm:mt-5" \/>/))
      expect(page.match(/\{teacherLines\}/g)).toHaveLength(1)
    })
    it('after the grid, at every width: in the non-empty branch, right after the grid block, before anything else under it', () => {
      const grid = at(/<CategoryListings\b/)
      const branch = at(/\{listings\.length > 0 \? \(/)
      const empty = at(/<EmptyState\b/)
      const a = at(after)
      expect(a).toBeGreaterThan(grid)
      expect(a).toBeGreaterThan(branch)
      expect(a).toBeLessThan(empty)
      expect(a).toBeLessThan(at(/\{homes && <OtherRentalsLink\b/))
      // Nothing but the grid's closing tags and a comment between the grid's end and the lines.
      expect(page.slice(at(/sortable=\{\(homes\?\.total \?\? total\) > 1\}/), a)).toMatch(/^sortable=[^\n]*\n\s*\/>\s*<\/div>\s*\{\/\*[^]*?\*\/\}\s*$/)
    })
    it('the schools\' cover door stays above the grid at every width: the layout\'s copy on a phone, the row\'s from sm', () => {
      const layout = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/layout.tsx'), 'utf8')
      expect(layout.indexOf('<CategoryLedeLinks slug={cat.slug} />')).toBeGreaterThan(-1)
      expect(layout.indexOf('<CategoryLedeLinks slug={cat.slug} />')).toBeLessThan(layout.search(/^\s*\{children\}$/m))
      const block = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/category-lede-block.tsx'), 'utf8')
      expect(block).toMatch(/slug === 'teachers' \? <TeacherCoverLink className="mt-2 text-sm text-muted-foreground sm:hidden" \/> : null/)
    })
    it('every link on those lines is underlined at rest — a link in a run of text, never colour alone (WCAG 1.4.1)', () => {
      for (const node of [<TeachingJobsLink key="j" count={3} href="/x" />, <TeachGuideLink key="g" />]) {
        const cls = (anchor('en', node)?.getAttribute('class') ?? '').split(/\s+/)
        expect(cls).toContain('underline')
      }
      const lede = readFileSync(join(process.cwd(), 'src/components/marketplace/category-lede.tsx'), 'utf8')
      expect(lede).toMatch(/<LocalizedLink href="\/\?category=teachers&attr_cover=open"[^>]*className="[^"]*(?:^|\s)underline(?:\s|")/)
    })
    it('…and so is every other question line of this shape (/c/jobs, /c/services): never one odd line out of three', () => {
      const links = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/teaching-links.tsx'), 'utf8')
      const services = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/services-links.tsx'), 'utf8')
      // ⛔ ONE SHAPE (owner-approved 2026-11-14, cook r04 teachers): the answer an INLINE link, 700 14 accent, a 1px underline 3px
      // under it, no arrow; the question in the muted small step. The cover door (category-lede.tsx) wears the same link.
      const LINK = 'className="font-bold text-accent-foreground underline decoration-1 underline-offset-3"'
      const lede = readFileSync(join(process.cwd(), 'src/components/marketplace/category-lede.tsx'), 'utf8')
      for (const id of ['teaching-jobs', 'teach-guide', 'teacher-profile', 'post-job']) {
        expect(links, id).toContain(`data-cross-link="${id}" ${LINK}`)
      }
      expect(services).toContain(`data-cross-link="offer-service" ${LINK}`)
      expect(lede).toContain(`prefetch={false} ${LINK}`)
      expect(links + services).not.toMatch(/data-cross-link="[a-z-]+" className="[^"]*hover:underline/)
      expect(links + services + lede).not.toMatch(/ArrowRight|inline-flex items-center gap-1 font-semibold/)
      expect((links.match(/text-sm text-muted-foreground/g) ?? []).length).toBe(4)
      expect(services).toContain("'mt-3 max-w-prose text-sm text-muted-foreground'")
    })
    it('rendered: the question muted, the answer an inline underlined link with no glyph', () => {
      for (const node of [<TeachingJobsLink key="j" count={3} href="/x" />, <TeachGuideLink key="g" />]) {
        const a = anchor('en', node)!
        expect(a.parentElement!.getAttribute('class')).toContain('text-muted-foreground')
        expect(a.getAttribute('class')).toBe('font-bold text-accent-foreground underline decoration-1 underline-offset-3')
        expect(a.querySelector('svg')).toBeNull()
      }
    })
    it('no empty wrapper: the lines are built only when one will render (0 jobs on eno.forum = nothing)', () => {
      expect(page).toContain('const teacherLines = isTeachers && (teachingJobs > 0 || !IS_SERVICES) ? (')
    })
  })

  // guidesForCategory itself is edition-blind (its tests run as eno.forum); the PAGE keeps the Guides block — the teach
  // library's links among them — off eno.forum, where the library is a 308 to eno.vn.
  it('the Guides block, teach links included, is computed only on the marketplace', () => {
    // /c/rentals reads the library's renting guides first (rental-guide-links.ts), inside the same gate.
    expect(page).toMatch(/const guides = total > 0 && !IS_SERVICES \? folderGuides\(cat\.slug === 'rentals'\s*\? rentalGuides\([^\n]*guidesForCategory\(cat\.slug[^\n]*\n\s*: guidesForCategory\(/)
  })
})

/**
 * ⛔ THE TEACHER LIBRARY, ONE LINE UNDER /c/teachers' AND /c/jobs' LEDE (teacher visibility plan, 2026-10-18): neither page
 * linked the hub. The guides are English-only — the Vietnamese line says so, and the link declares the target's language.
 */
describe('<TeachGuideLink> — on /c/teachers and /c/jobs', () => {
  it('points at the hub, in each language', async () => {
    const { TEACH_BASE } = await import('@/lib/teach-guides/registry')
    expect(text('en', <TeachGuideLink />)).toBe('New to teaching in Vietnam? Start with the guide')
    expect(text('vi', <TeachGuideLink />)).toBe('Mới dạy học ở Việt Nam? Đọc cẩm nang (tiếng Anh)')
    for (const lang of ['en', 'vi'] as const) {
      const a = anchor(lang, <TeachGuideLink />)
      expect(a?.getAttribute('href')).toBe(TEACH_BASE)
      expect(a?.getAttribute('hreflang')).toBe('en')
      // `lang` would describe the link TEXT, which is Vietnamese on a Vietnamese page.
      expect(a?.hasAttribute('lang')).toBe(false)
    }
  })
})

/**
 * ⛔ THE SCHOOL SIDE'S WAY IN (teacher visibility plan §4 channel 6; copy approved in the plan, 2026-10-18 — owner: "go with
 * recommended"): "Hiring? Post your job ad free on eno" on a teaching job's page, /c/jobs and /schools — to the post form
 * with Jobs picked. It promises a post on eno, not a FULL ad (the publish guard refuses contact details, and the job-text
 * screen certain lines, so a whole pasted ad is refused) and nothing about Google, and says "free" only while
 * POSTING_IS_FREE does.
 */
const POST_JOB = '/post?category=jobs'

/**
 * The prompt as a build with POSTING_IS_FREE = `free` renders it (the vi.doMock route llms.txt's test takes), so both
 * wordings are pinned whatever the flag says today. Fresh modules: the component AND the provider whose context it reads
 * — one module instance, one context.
 */
async function promptWithFee(free: boolean): Promise<{ en: string; vi: string; enRow: string; viRow: string }> {
  vi.resetModules()
  vi.doMock('@/lib/site-identity', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@/lib/site-identity')>()),
    POSTING_IS_FREE: free,
  }))
  try {
    const { PostJobLink: Fresh } = await import('./teaching-links')
    const { LanguageProvider: Provider } = await import('@/context/language-context')
    const say = (lang: 'en' | 'vi', row: boolean) => {
      const el = document.createElement('div')
      el.innerHTML = renderToString(<Provider initialLang={lang} initialViDict={{}}><Fresh href={POST_JOB} row={row} /></Provider>)
      return (el.textContent ?? '').replace(/\s+/g, ' ').trim()
    }
    return { en: say('en', false), vi: say('vi', false), enRow: say('en', true), viRow: say('vi', true) }
  } finally {
    vi.doUnmock('@/lib/site-identity')
    vi.resetModules()
  }
}

describe('<PostJobLink> — on a teaching job, /c/jobs and /schools', () => {
  it('asks a school to post its job, "free" while POSTING_IS_FREE holds, in each language and both forms', async () => {
    expect(await promptWithFee(true)).toEqual({
      en: 'Hiring? Post your job ad free on eno. Ads from business accounts can also appear in Google\'s job search.',
      vi: 'Bạn cần tuyển người? Đăng tin tuyển dụng miễn phí trên eno. Tin của tài khoản doanh nghiệp cũng có thể xuất hiện trên mục việc làm của Google.',
      enRow: 'Hiring? Post your job ad free on eno',
      viRow: 'Bạn cần tuyển người? Đăng tin tuyển dụng miễn phí trên eno',
    })
  })

  it('drops "free" the moment POSTING_IS_FREE does — the flag is the one place a fee is decided', async () => {
    const paid = await promptWithFee(false)
    expect(paid).toEqual({
      en: 'Hiring? Post your job ad on eno. Ads from business accounts can also appear in Google\'s job search.',
      vi: 'Bạn cần tuyển người? Đăng tin tuyển dụng trên eno. Tin của tài khoản doanh nghiệp cũng có thể xuất hiện trên mục việc làm của Google.',
      enRow: 'Hiring? Post your job ad on eno',
      viRow: 'Bạn cần tuyển người? Đăng tin tuyển dụng trên eno',
    })
    for (const s of Object.values(paid)) expect(s).not.toMatch(/free|miễn phí/i)
  })

  it('this build renders the wording its own flag picks', async () => {
    const want = await promptWithFee(POSTING_IS_FREE)
    expect(text('en', <PostJobLink href={POST_JOB} />)).toBe(want.en)
    expect(text('vi', <PostJobLink href={POST_JOB} />)).toBe(want.vi)
  })

  it('Google\'s job search only in the paragraph, only for business accounts, and only as "can" (first-party JobPosting, 2026-12-06)', async () => {
    for (const free of [true, false]) {
      const p = await promptWithFee(free)
      expect(p.en).toMatch(/Ads from business accounts can also appear in Google's job search\.$/)
      expect(p.vi).toMatch(/tài khoản doanh nghiệp cũng có thể xuất hiện trên mục việc làm của Google\.$/)
      // The compact /schools row keeps the one-line link.
      expect(p.enRow).not.toMatch(/google/i)
      expect(p.viRow).not.toMatch(/google/i)
      // Never a promise for every ad: Google decides, and a personal account's job carries no JobPosting.
      expect(p.en).not.toMatch(/will appear|your (job )?ad (will )?appears?/i)
    }
  })

  it('never a FULL ad: the publish guard refuses contact details and the job-text screen certain lines, so no whole ad is promised', async () => {
    for (const free of [true, false]) {
      for (const s of Object.values(await promptWithFee(free))) expect(s).not.toMatch(/\bfull\b|complete|chi tiết|đầy đủ|toàn bộ/i)
    }
  })

  it('the line: the question, then the post form as the link, in the page’s href', () => {
    const a = anchor('vi', <PostJobLink href={POST_JOB} />)
    expect(a?.getAttribute('href')).toBe(POST_JOB)
    expect(a?.getAttribute('data-cross-link')).toBe('post-job')
    // The question stays outside the link; the link is the action; the Google line follows it, outside the link too.
    expect(text('vi', <PostJobLink href={POST_JOB} />)).toBe(`Bạn cần tuyển người? ${(a?.textContent ?? '').trim()}. Tin của tài khoản doanh nghiệp cũng có thể xuất hiện trên mục việc làm của Google.`)
    expect(a?.textContent).not.toMatch(/Google/)
    expect(a?.textContent).toMatch(/^Đăng /)
    expect(html('en', <PostJobLink href={POST_JOB} className="order-12 mt-0" />)).toMatch(/^<p class="[^"]*order-12 mt-0/)
  })

  it('the row form (/schools): the whole prompt is the link, in the row’s classes — no paragraph to nest in its <p>', () => {
    const out = html('en', <PostJobLink row href={POST_JOB} className="font-semibold text-accent-foreground hover:underline" />)
    expect(out).not.toContain('<p')
    const a = anchor('en', <PostJobLink row href={POST_JOB} className="font-semibold text-accent-foreground hover:underline" />)
    expect(a?.getAttribute('href')).toBe(POST_JOB)
    expect(a?.getAttribute('data-cross-link')).toBe('post-job')
    expect(a?.getAttribute('class')).toBe('font-semibold text-accent-foreground hover:underline')
    expect(a?.textContent).toBe(text('en', <PostJobLink row href={POST_JOB} />))
    expect(a?.textContent).toMatch(/^Hiring\? Post your job ad /)
  })

  // ⚠️ No viewport prefetch of /post (the wizard's route chunks — listings-explorer.tsx warmPost has the measurement): the
  // route is warmed on intent instead, pointer-down for touch and mouse-enter for a desktop hover, in both forms.
  it('warms the post form on pointer-down and on hover — the link itself never prefetches', () => {
    for (const row of [false, true]) {
      const { container, unmount } = render(<LanguageProvider initialLang="en" initialViDict={{}}><PostJobLink row={row} href={POST_JOB} /></LanguageProvider>)
      const a = container.querySelector('a[data-cross-link="post-job"]')!
      expect(h.prefetched).toEqual([])
      fireEvent.pointerDown(a)
      expect(h.prefetched).toEqual([POST_JOB])
      fireEvent.mouseEnter(a)
      expect(h.prefetched).toEqual([POST_JOB, POST_JOB])
      unmount()
      h.prefetched = []
    }
    // Both <Link>s in PostJobLink opt out of Next's viewport prefetch and carry the warm (read as source: a rendered <a>
    // shows neither).
    const src = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/teaching-links.tsx'), 'utf8')
    const body = src.slice(src.indexOf('export function PostJobLink'))
    const links = body.match(/<Link\b[^>]*>/g) ?? []
    expect(links).toHaveLength(2)
    for (const l of links) expect(l).toContain('prefetch={false} onPointerDown={warm} onMouseEnter={warm}')
    expect(body).toContain('const warm = () => router.prefetch(href)')
  })

  // What `/post?category=jobs` opens: the wizard picks the category's FIRST intent (post-wizard.tsx, the `?category=` way in;
  // post-wizard.services-entry.test.tsx renders it). That must stay Hiring — "Looking for work" in Teaching would hold a
  // school's Publish behind the teacher-profile card.
  it('the post form it opens takes a hiring post in Jobs › Teaching', () => {
    expect(isPostableCategory('jobs')).toBe(true)
    expect(typesFor('jobs')[0]).toBe('job')
    expect(isTeacherSeekingPost(TEACHER_SEEKING_POST.category, typesFor('jobs')[0], TEACHER_SEEKING_POST.subcategory)).toBe(false)
  })
})

describe('each surface renders <PostJobLink>, to the post form with Jobs picked, on both editions', () => {
  const read = (path: string) => readFileSync(join(process.cwd(), path), 'utf8')

  it('a teaching job’s page: the school’s line right after the teacher’s, same condition, ONE order-12 group', () => {
    const pdp = read('src/app/[lang]/listings/[id]/(pdp)/page.tsx')
    expect(pdp).toMatch(/import \{ PostJobLink, TeacherProfileLink \} from '@\/app\/\[lang\]\/c\/\[category\]\/teaching-links'/)
    // Jobs › Teaching, hiring — no edition gate: the post form is on both. One `order-12` item, so the page's gap falls
    // around the pair and its lines sit 12px apart (space-y-3, each line's own mt-3 zeroed — /c/jobs' rhythm).
    expect(pdp).toMatch(new RegExp([
      String.raw`\{listing\.listingType === 'job' && rawListing\.category\.slug === TEACHER_SEEKING_POST\.category && rawListing\.subcategorySlug === TEACHER_SEEKING_POST\.subcategory && \(`,
      // `max-md:hidden` on a linked job: its phone copy closes the page, after the rails (owner-approved 2026-11-14, cook r06 jobs).
      String.raw`<div className=\{cn\('order-12 space-y-3', isJob && 'max-md:hidden'\)\}>`,
      // Through teacherSurfaceHref, like /c/jobs' (2026-10-20): on eno.forum the form is eno.vn's, linked directly.
      String.raw`<TeacherProfileLink href=\{teacherSurfaceHref\(localizedHref\('/teachers/join', pageVariant\)\)\} className="mt-0" />`,
      String.raw`<PostJobLink href=\{localizedHref\('/post\?category=jobs', pageVariant\)\} className="mt-0" />`,
      String.raw`</div>\s*\)\}`,
    ].join(String.raw`\s*`)))
    // Neither line carries an order of its own any more: the group is the slot.
    expect(pdp).not.toMatch(/<(TeacherProfileLink|PostJobLink) [^>]*order-12/)
  })

  it('/c/jobs: AFTER the teacher lines (profile, then guide), through postHereHref — `/post?category=jobs` on that page', () => {
    const page = read('src/app/[lang]/c/[category]/(index)/page.tsx')
    // The teacher lines stay together and the school's follows them; on eno.forum, where the guide line renders nothing
    // (IS_SERVICES), it follows the profile line.
    expect(page).toMatch(new RegExp(String.raw`const jobLines = isJobs \? \(\s*<>\s*<TeacherProfileLink href=\{teacherJoinHref\} />\s*\{!IS_SERVICES && <TeachGuideLink />\}\s*<PostJobLink href=\{postHereHref\} />\s*</>\s*\) : null`))
    expect(page.match(/<PostJobLink\b/g)).toHaveLength(1)
    expect(page).toMatch(/const postHereHref = localizedHref\(`\/post\?\$\{new URLSearchParams\(\{ category: cat\.slug \}\)\.toString\(\)\}`, lang\)/)
    expect(TEACHING_JOBS.category).toBe('jobs')
    expect(localizedHref(`/post?${new URLSearchParams({ category: TEACHING_JOBS.category }).toString()}`, 'vi', pilot)).toBe(POST_JOB)
  })

  it('/schools: in the intro link row, the row form, after the teachers’ links', () => {
    const schools = read('src/app/[lang]/schools/page.tsx')
    expect(schools).toMatch(/import \{ PostJobLink \} from '@\/app\/\[lang\]\/c\/\[category\]\/teaching-links'/)
    const row = schools.indexOf('<p className="mt-3 flex flex-wrap gap-x-4 text-sm">')
    const rowEnd = schools.indexOf('</p>', row)
    const at = schools.indexOf(`<PostJobLink row href={localizedHref('/post?category=jobs', lang)} className="inline-flex min-h-6 items-center text-accent-foreground hover:underline" />`)
    // The Teachers' Choice link goes straight to the open year's page (plan P1 item 17, 2026-10-20 — schools-page.test.tsx).
    const awards = schools.indexOf('<Link href={`${AWARDS_PATH}/${awardYear}`}', row)
    // Grouped since 2026-11-07: the teachers' links, Teachers' Choice among them, then the two asks at text weight —
    // "Missing a school? Suggest it", then the prompt.
    const suggest = schools.indexOf('<Link href="/schools/suggest" className="inline-flex min-h-6 items-center text-accent-foreground hover:underline">', row)
    expect(row).toBeGreaterThan(-1)
    expect(awards).toBeGreaterThan(row)
    expect(suggest).toBeGreaterThan(awards)
    expect(at).toBeGreaterThan(suggest)
    expect(at).toBeLessThan(rowEnd)
    // ⛔ AT THE ROW'S TOP LEVEL, NO EDITION GATE AROUND IT. The JSX shape is pinned: the suggest link, then only a comment,
    // then the prompt, then the row's own </p> — a `{cond && (` opened anywhere before it (around the suggest link and the
    // prompt, or the prompt alone) would put `)}` or `</>` between the prompt and the </p>.
    expect(schools).toMatch(new RegExp([
      String.raw`<Link href="/schools/suggest"[^\n]*</Link>`,
      String.raw`\{/\*[^]*?\*/\}`,
      String.raw`<PostJobLink row href=\{localizedHref\('/post\?category=jobs', lang\)\} className="inline-flex min-h-6 items-center text-accent-foreground hover:underline" />`,
      String.raw`</p>`,
    ].join(String.raw`\s*`)))
    // …and every expression the row opens before it is closed before it: braces and parens balance from the row's <p> to
    // the prompt, comments aside (a gate opening earlier, say at the hub link, and enclosing the prompt fails here).
    const before = schools.slice(row, at).replace(/\{\/\*[^]*?\*\/\}/g, '')
    const count = (re: RegExp) => before.match(re)?.length ?? 0
    expect(count(/\{/g)).toBe(count(/\}/g))
    expect(count(/\(/g)).toBe(count(/\)/g))
    // No edition gate of its own (the hub link's marketplace gate closes before the suggest link).
    expect(schools.slice(suggest, at)).not.toContain('IS_SERVICES')
  })
})

/**
 * ⛔ /c/jobs ON A PHONE: THE THREE QUESTION LINES FOLLOW THE LIST (owner-approved 2026-11-14, cook r06 jobs — batch 91's
 * /c/teachers pattern), and at every width since 2026-12-23 (hub question 62): one server copy, after the grid-end Filters. On an empty
 * page they stay above.
 */
describe('cook r06 jobs: /c/jobs on a phone — the question lines after the list', () => {
  const page = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/page.tsx'), 'utf8')
  const at = (needle: string) => { const i = page.indexOf(needle); expect(i, needle).toBeGreaterThan(-1); return i }
  const above = '{!jobsPhoneHead && jobLines}'
  const after = '{jobsPhoneHead && <div className="mt-8">{jobLines}</div>}'
  it('only over a grid on /c/jobs', () => {
    expect(page).toContain('const jobsPhoneHead = isJobs && listings.length > 0')
    expect(page.match(/\{jobLines\}/g)).toHaveLength(1) // after the grid
    // + its const and its no-grid branch (JSX comments out: one names it)
    expect(page.replace(/\{\/\*[\s\S]*?\*\/\}/g, '').match(/\bjobLines\b/g)).toHaveLength(3)
  })
  it('above: before the masthead hairline, only without a grid', () => {
    expect(at(above)).toBeLessThan(at('<div aria-hidden className="mt-4 border-t border-border max-sm:hidden sm:mt-5" />'))
  })
  it('after: in the non-empty branch, after the grid and the grid-end Filters, before the guides and the empty state', () => {
    const a = at(after)
    expect(a).toBeGreaterThan(at('<CategoryListings'))
    expect(a).toBeGreaterThan(at('{gridEndFilters && <div'))
    expect(a).toBeLessThan(at('<CategoryGuides '))
    expect(a).toBeLessThan(at('<EmptyState'))
  })
  it('over a grid the city row is gone: its phone copy rides the heading line, and from sm it opens the sort strip (owner-approved 2026-12-24, hub question 70)', () => {
    expect(page).toContain('{jobCities.length > 1 && !jobsPhoneHead && <JobCityChips cities={jobCities} total={total} />}')
    expect(page).toContain('deskLead={jobsPhoneHead && jobCities.length > 1 ? <JobCityChips cities={jobCities} total={total} paid={paidJobs} variant="strip" />\n')
    expect(page).toContain('subhead: jobCities.length > 1 ? <JobCityChips cities={jobCities} total={total} paid={paidJobs} variant="phone" /> : undefined,')
    expect(page).toContain("end: <CategoryFiltersLink slug={cat.slug} query={homesQuery} iconOnly className={cn(PILL_BOX, PILL_REST, 'size-11 justify-center p-0 hover:no-underline')} glyphClassName=\"size-5\" />,")
  })
  it('an empty /c/jobs still names itself below sm (the H1 is sr-only there at every count)', () => {
    expect(page).toContain('{isJobs && <div className="sm:hidden">{jobsHeading}</div>}')
    expect(page).toMatch(/const jobsHeading = <p aria-hidden className="text-t-display text-foreground \[overflow-wrap:anywhere\]"><Bilingual en=\{cat\.name\} vi=\{cat\.nameVi \|\| cat\.name\} \/> <Tr text="in Vietnam" \/><\/p>/)
  })
})

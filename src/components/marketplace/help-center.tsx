'use client'

import { fillTemplate } from '@/lib/i18n/placeholders'
import { useEffect, useMemo, useState } from 'react'
import Link from 'next/link'
import {
  ChevronRight,
  Mail,
  MessageCircle,
  Plane,
  Rocket,
  Search,
  SearchX,
  ShoppingBag,
  Stamp,
  Star,
  Tag,
  UserRoundCog,
  UsersRound,
  ShieldCheck,
  CheckCircle2,
} from '@/components/ui/icons'
import type { IconComponent } from '@/components/ui/icons'
import { Tr, useLanguage, useTr } from '@/context/language-context'
import { Bilingual } from './bilingual'
import { STROKE_UI } from '@/lib/icon-tokens'
// ⚠️ FROM category-glyph, NOT category-icons — importing the renderer from the registry file
// drags its 99-icon map into this route's chunk (see category-glyph.tsx's header).
import { CategoryGlyphArt } from '@/components/marketplace/category-glyph'
import { HelpFeedback } from '@/components/marketplace/help-feedback'
import { HelpVote } from '@/components/marketplace/help-vote'
import { Avatar } from '@/components/ui/avatar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { EmptyState } from '@/components/ui/empty-state'
import { Input } from '@/components/ui/input'
import { Rows, Row } from '@/components/ui/rows'
import { useLocalized } from '@/components/marketplace/listing-content'
import { HELP_TOPICS, splitIntoColumns } from '@/lib/help-center'
import { localizedHref } from '@/lib/lang-pinned'
import { answerExcerpt } from '@/lib/help-excerpt'
import { FORUM_URL, goToForum } from '@/lib/forum-nav'
import type { HelpCenterData, HelpPost, HelpReview } from '@/lib/help-center-data'

/**
 * SERVER-READ TRANSLATIONS FOR THE INDEX (B5-HELP-VI, auth-02): source text → language → text, from the
 * Translation cache (translate.ts cachedTranslations), narrowed to the reader's languages by the page.
 * The curated Vietnamese of every seeded answer lives in that cache (sync-help-center.ts), but `useTr`
 * only reaches it after hydration, so a Vietnamese reader's /help HTML — every question and answer — was
 * English. Each row hands its entry to `useLocalized`, exactly as /help/[id] does for its h1 and body.
 * Optional: the dashboard Help tab passes none and keeps the client path.
 */
export type HelpI18n = Record<string, Record<string, string> | null>

/** An official answer is English BY AUTHORSHIP (useLocalized's 'english' source — see help-thread-client). */
function useHelpText(post: HelpPost, text: string, i18n: HelpI18n | undefined, column: 'title' | 'description') {
  return useLocalized(text, null, i18n?.[text], post.official ? 'english' : column)
}
import { cn } from '@/lib/utils'
import { COMPANY } from '@/lib/site-legal'
import { useAuth } from '@/context/auth-context'
import { useOpenSupportThread } from '@/components/marketplace/use-open-support-thread'
import { SITE_NAME } from '@/lib/edition'

// The Help Center body — shared by the public /help page AND the dashboard "Help" tab.
//
// It is DB-backed (owner 2026-07-21: "turn the forum into help center"). Every answer is
// a real ForumPost in one of the help topics, so it can be upvoted, commented on and
// moderated by the machinery eno.forum already has, and the same rows render on
// www.eno.forum as the public web face. The old hard-coded SECTIONS array is gone: its 22
// Q&A pairs were rewritten, fact-checked against the code and seeded as posts by
// scripts/sync-help-center.ts. That fixed several answers that were simply WRONG
// (we are live in all 34 provinces, not "HCMC with Hanoi and Da Nang coming soon";
// saving a listing needs no account; blocked posts are rejected with a fixable error
// rather than "held for review").
//
// i18n: chrome uses LITERAL tr()/<Tr text="…"> so scripts/gen-ui-strings.mjs can harvest
// it — the previous version rendered its FAQ through <Tr text={variable}>, which the
// harvester cannot see, so every question paid a lazy per-string translation round trip.
// Post titles/bodies are user content: on /help their cached translations are embedded by the
// server (HelpI18n, below) and rendered through useLocalized; without the embed (the dashboard tab)
// useLocalized falls back to useTr, whose Vietnamese is pre-seeded into the cache by the sync script.

// Topic glyphs, keyed by SLUG (the kebab-case `icon` strings in lib/help-center.ts are
// mirrored into DB ForumCommunity.icon — they stay untouched; only artwork maps here).
// 'help-trust-safety' is absent on purpose: first-party trust renders the eno seal, not
// a lucide shield (icon-language §0b), via <HelpTopicIcon> below. 'eno-service-help'
// (services edition only) gets a deliberate entry so it never falls back to UsersRound.
const TOPIC_ICONS: Record<string, IconComponent> = {
  'help-getting-started': Rocket,
  'help-buying': ShoppingBag,
  'help-selling': Tag,
  'help-account': UserRoundCog,
  'vietnam-travel': Plane,
  'eno-service-help': Stamp,
}

/**
 * The one renderer for a help topic's glyph — shared by the /help chips, the grouped
 * answer headings and the thread page's topic chip, so the family cannot drift.
 * Trust renders the eno seal (§0b: the seal replaces lucide Shield* wherever
 * first-party trust is claimed); unknown slugs fall back to UsersRound (community).
 *
 * ⛔ THE PER-SLUG `TOPIC_WASH` MAP IS GONE (owner, 2026-08-07: "use icons filling only
 * when selected, not as default"). It hand-picked one closed region per glyph — rocket
 * body = path 2, tag body = path 1, account head = a <circle>, buying = nothing at all
 * because lucide draws the bag body LAST — so the chip row rendered three different
 * densities side by side, and the one topic with no safe region never filled however you
 * selected it. `<CategoryGlyphArt selected>` draws the glyph twice instead (tinted body
 * under the untouched ink line), which is order-independent, needs no curation, and gives
 * every topic the same density. The idle chip is unchanged: pure line.
 *
 * `selected` is the ONLY thing that fills.
 *
 * ⚠️ TRUST & SAFETY IS THE ONE TOPIC WITH NO SELECTED STATE, AND THAT IS A KNOWN COST OF THE SEAL
 * SWEEP, not an oversight. It used to render <EnoSeal variant={selected ? 'wash' : 'line'}> — the
 * seal's own washed chief was how this row said "active" for that chip. The seal was replaced
 * app-wide with Solar (owner, 2026-08-13: "use solar"), and Solar's bold weight is driven by the
 * `.i-on` layer, which globals.css switches on an ANCESTOR's aria-selected/aria-current — not on a
 * React prop. So this branch takes `className` and ignores `selected`. Every other topic still
 * fills. Flagged to the owner rather than papered over: the fix is either to give the chip a real
 * aria-selected (which would light the glyph for free, and is the better answer) or to accept one
 * topic that marks selection by chip background alone.
 */
export function HelpTopicIcon({ slug, className, selected = false }: { slug: string; className?: string; selected?: boolean }) {
  if (slug === 'help-trust-safety') return <ShieldCheck className={className} />
  const Icon = TOPIC_ICONS[slug] ?? UsersRound
  // STROKE_UI, not the duotone's display default: these mount at 14–16px, where the 1.5
  // display tier scales to under a pixel and goes wispy beside its lucide neighbours (§2).
  return <CategoryGlyphArt Icon={Icon} selected={selected} stroke={STROKE_UI} className={className} />
}

const MORE_LINKS: { label: string; href: string }[] = [
  { label: 'How eno.vn works', href: '/guide' },
  { label: 'How trust works', href: '/trust' },
  { label: 'Safe trading', href: '/safety' },
  { label: 'About eno.vn', href: '/about' },
  { label: 'Post a listing', href: '/post' },
  { label: 'Saved listings', href: '/saved' },
  { label: 'Browse by brand', href: '/brands' },
  // /contact is the contact page (who runs the site, the edition's mailbox, which route is fastest);
  // /about#contact was a section of a different page that pre-dated it.
  { label: 'Contact us', href: '/contact' },
  { label: 'Terms of use', href: '/terms' },
  { label: 'Privacy policy', href: '/privacy' },
]

function matches(post: HelpPost, needle: string, lang: string, i18n?: HelpI18n): boolean {
  if (!needle) return true
  // The source text plus the reader's OWN language — so "hoàn tiền" finds the answer a Vietnamese reader is actually
  // reading, a French reader's visible French matches too, and an English reader never gets a hit from hidden
  // Vietnamese text they cannot see (commit-gate review 2026-10-04).
  const own = i18n && lang !== 'en' ? `${i18n[post.title]?.[lang] ?? ''} ${i18n[post.body]?.[lang] ?? ''}` : ''
  return `${post.title} ${post.body} ${post.flair} ${own}`.toLocaleLowerCase().includes(needle)
}

/**
 * THE POLICY PAGES, SEARCHABLE FROM HERE (C-HELP-CENTER). The search only ever looked inside help
 * posts, so "refund" found nothing while /returns answers it in full. Each entry is matched on its
 * two names plus a handful of words people actually type (both languages); every href exists on BOTH
 * editions — no services surface belongs in this list (see the not-found.tsx note on shared files).
 */
const POLICY_PAGES: { href: string; en: string; vi: string; k: string }[] = [
  { href: '/returns', en: 'Returns and exchanges', vi: 'Đổi trả và hoàn tiền', k: 'refund return exchange warranty hoàn tiền đổi trả bảo hành' },
  { href: '/safety', en: 'Safe trading', vi: 'An toàn giao dịch', k: 'scam safe meet deposit lừa đảo an toàn gặp mặt đặt cọc' },
  { href: '/trust', en: 'How trust works', vi: 'Cách điểm uy tín hoạt động', k: 'trust score badge review điểm uy tín tin cậy đánh giá' },
  { href: '/prohibited', en: 'Prohibited items', vi: 'Hàng hóa bị cấm', k: 'banned prohibited illegal hàng cấm' },
  { href: '/disputes', en: 'Dispute resolution', vi: 'Giải quyết tranh chấp', k: 'dispute complaint tranh chấp khiếu nại' },
  { href: '/terms', en: 'Terms of Service', vi: 'Điều khoản dịch vụ', k: 'terms rules account điều khoản quy định' },
  { href: '/privacy', en: 'Privacy policy', vi: 'Chính sách bảo vệ dữ liệu cá nhân', k: 'privacy data delete export dữ liệu xóa tài khoản quyền riêng tư bảo mật' },
  { href: '/contact', en: 'Contact us', vi: 'Liên hệ', k: 'contact email phone support liên hệ hỗ trợ' },
]

// 2026-11-06 audit: one kind of row for a top question and an answer under its topic (text-base, muted chevron). Since
// 2026-11-25 both open the answer's page (AnswerRow), so both chevrons point right.
/**
 * An answer's page in the reader's variant: `/vi/help/<id>` on the Vietnamese one (lang-pinned.ts, a phase-1 family), so the
 * Vietnamese hub links the Vietnamese answers — they were reached only through each English page's twin link (Seobility
 * crawl 5: /vi/help answers 5–6 clicks deep). English and the nine client-translated languages keep `/help/<id>`.
 */
export function helpHref(id: string, lang: string): string {
  return localizedHref(`/help/${encodeURIComponent(id)}`, lang)
}

/** One link row on the flat canvas: the label, then a chevron on a shared right edge. */
const ROW_LINK = 'group grid grid-cols-[minmax(0,1fr)_1rem] items-center gap-x-3 py-3 text-base font-semibold text-foreground hover:text-accent-foreground'
const ROW_CHEVRON = 'size-4 text-muted-foreground group-hover:text-accent-foreground'

/** A "Top questions" row: the post's title in the reader's language, linking to its thread. */
function TopQuestion({ post, i18n, leftOut }: { post: HelpPost; i18n?: HelpI18n; leftOut: boolean }) {
  const { lang } = useLanguage()
  const title = useHelpText(post, post.title, i18n, 'title')
  return (
    <Row className="py-0 lg:border-t lg:border-border">
      {/* data-topic: the topic group this question is left out of while it is listed here (e2e/guest/help.spec.ts counts by it).
          Only while it IS left out (2026-11-06 gate): with no more answers than Top questions holds, every post stays in its
          group, and a data-topic on every top link made the chip test count those answers twice. */}
      <Link href={helpHref(post.id, lang)} data-topic={leftOut ? post.community : undefined} className={ROW_LINK}>
        <span className="min-w-0">{title}</span>
        <ChevronRight className={ROW_CHEVRON} aria-hidden />
      </Link>
    </Row>
  )
}

/** The policy pages whose names or keywords match the search, listed above the answers. */
function PolicyMatches({ pages }: { pages: typeof POLICY_PAGES }) {
  const { tr } = useLanguage()
  return (
    <section className="mt-8 max-w-3xl" aria-labelledby="help-policies-title">
      <h2 id="help-policies-title" className="h-section text-foreground">
        {tr('Policies and pages', 'Chính sách và trang liên quan')}
      </h2>
      {/* A top rule only: the Answers section below opens with its own, and closing this list too
          stacked two hairlines 32px apart. */}
      <Rows className="mt-3 border-t border-border">
        {pages.map((page) => (
          <Row key={page.href} className="py-0">
            <Link href={page.href} className={ROW_LINK}>
              <span className="min-w-0">{tr(page.en, page.vi)}</span>
              <ChevronRight className={ROW_CHEVRON} aria-hidden />
            </Link>
          </Row>
        ))}
      </Rows>
    </section>
  )
}

/**
 * One answer on the hub: its question, a link to its own page. The industry's help-centre shape (Zendesk, Intercom, Stripe):
 * the hub lists articles; the article page holds the answer, its vote and its discussion (/help/[id] has all three).
 * ⛔ NOT AN ACCORDION ANY MORE (owner, 2026-11-25: "fix it properly to industry standard regarding help articles"). Each answer
 * was a panel with its page link inside, `hidden="until-found"` until opened, so a crawler saw /help link only the six Top
 * questions (Seobility crawl 5: 27 links on /help, its answers 4–6 clicks deep) and the hub carried every body twice over.
 * `data-help-answer` marks the rows for e2e/guest/help.spec.ts.
 */
function AnswerRow({ post, i18n, needle = '' }: { post: HelpPost; i18n?: HelpI18n; needle?: string }) {
  const { lang } = useLanguage()
  const title = useHelpText(post, post.title, i18n, 'title')
  const body = useHelpText(post, post.body, i18n, 'description')
  // While searching, a row found by its answer, not its question, shows the words that found it (help-excerpt.ts).
  const excerpt = needle && !title.toLocaleLowerCase().includes(needle) ? answerExcerpt(body, needle) : null
  return (
    <Row className="py-0">
      <Link href={helpHref(post.id, lang)} data-help-answer="" className={ROW_LINK}>
        <span className="min-w-0">
          {title}
          {/* A space before it, so the link's name reads "question. excerpt", not one run-on word. */}
          {excerpt && <>{' '}<span className="mt-1 block text-sm font-normal leading-relaxed text-body">{excerpt}</span></>}
        </span>
        <ChevronRight className={ROW_CHEVRON} aria-hidden />
      </Link>
    </Row>
  )
}

/** A community question asked inside a help topic — the Reddit half of the page. */
function QuestionCard({ post, i18n }: { post: HelpPost; i18n?: HelpI18n }) {
  const { tr, lang } = useLanguage()
  const title = useHelpText(post, post.title, i18n, 'title')

  return (
    <li>
      <div className="flex items-start gap-3 rounded-2xl border border-border bg-card px-4 py-3">
        <HelpVote id={post.id} kind="post" score={post.score} viewerVote={post.viewerVote} size="sm" className="mt-0.5" />
        <div className="min-w-0 flex-1">
          <Link href={helpHref(post.id, lang)} className="block">
            <p className="line-clamp-2 text-sm font-semibold text-foreground hover:text-accent-foreground">{title}</p>
          </Link>
          <p className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
            <span className="truncate">{post.author.name}</span>
            <span aria-hidden>·</span>
            <span className="inline-flex items-center gap-1">
              <MessageCircle className="size-3.5" aria-hidden />
              {post.commentCount}
              <span className="sr-only">{tr('replies', 'phản hồi')}</span>
            </span>
          </p>
        </div>
      </div>
    </li>
  )
}

/** Business reviews are READ-ONLY here (owner decision): the card links to the seller's
 *  storefront, which stays the canonical, moderated home of the review. */
function ReviewCard({ review }: { review: HelpReview }) {
  const { tr } = useLanguage()
  const text = useTr(review.text)

  return (
    <li>
      <Link
        href={`/sellers/${encodeURIComponent(review.sellerId)}`}
        className="press flex h-full flex-col rounded-2xl border border-border bg-card p-4 transition-colors hover:bg-muted"
      >
        <div className="flex items-center gap-2">
          <Avatar name={review.sellerName} url={review.sellerAvatarUrl} color={review.sellerAvatarColor} size="sm" />
          <span className="min-w-0 flex-1 truncate text-sm font-semibold text-foreground">{review.sellerName}</span>
          {/* First-party verification renders the ONE mark (icon-language §0b: the seal
              replaces lucide badges/shields wherever eno itself vouches) — inline tier,
              wash, on the accent ink the old check used. */}
          {review.sellerVerified && <ShieldCheck className="size-4 shrink-0 text-accent-foreground" />}
        </div>
        {/* --rating is a deliberate token, held apart from --warning so a caution
            colour change never repaints review stars (globals.css). */}
        <div className="mt-2 flex items-center gap-1" aria-label={fillTemplate(tr('{rating} out of 5', '{rating} trên 5'), '{rating} out of 5', { rating: String(review.rating) })}>
          {[1, 2, 3, 4, 5].map((star) => (
            <Star
              key={star}
              aria-hidden
              className={cn('size-3.5', star <= review.rating ? 'fill-rating text-rating' : 'text-muted-foreground')}
            />
          ))}
        </div>
        <p className="mt-2 line-clamp-4 text-sm leading-relaxed text-body [overflow-wrap:anywhere]">{text}</p>
        <p className="mt-3 flex items-center gap-1.5 text-xs text-muted-foreground">
          <span className="truncate">{review.author}</span>
          {review.verifiedBuyer && (
            review.basis ? (
              // ⛔ A SELLER-CONFIRMED rental / lesson / service (Review.basis, spec v3 A1): "Confirmed …", never
              // "Verified", and never the seal — a confirmation plus the buyer's "yes" is not proof of fulfilment.
              <Badge variant="brand" size="sm">
                <CheckCircle2 className="size-3" />
                {review.basis === 'rental' ? <Tr text="Confirmed rental" />
                  : review.basis === 'lesson' ? <Tr text="Confirmed lesson" />
                  : <Tr text="Confirmed service" />}
              </Badge>
            ) : (
              <Badge variant="brand" size="sm">
                {/* Micro-tier seal echo (§0b ladder: trust chips on cards carry the mark
                    at 10–12px) — same construction as the PDP reviews-preview pill, so
                    "verified buyer" is one glyph everywhere it is claimed. */}
                <ShieldCheck className="size-3" />
                <Tr text="Verified buyer" />
              </Badge>
            )
          )}
        </p>
      </Link>
    </li>
  )
}

/**
 * "Still need help?" — the human path out, and since 2026-11-08 the phone's way into support chat (owner: the floating
 * support bubble left phones, support chat moved into Help; back-to-top.tsx). It renders on /help and on Account › Help
 * (dashboard/help), which the guest Account sheet and the signed-in Account menu both reach in one tap.
 *
 * Signed in → "Message support" opens the same support thread the desktop bubble opens (use-open-support-thread.ts),
 * with the email beside it. Signed out → the email, and a sign-in link that comes back here, as the bubble's own guest
 * panel said. While auth is still loading, only the email shows: no sign-in prompt flashes at someone who is signed in.
 * ⚠️ On a failed open the email is the fallback, named in a status line, because it reaches the same inbox.
 */
export function StillNeedHelp() {
  const { tr } = useLanguage()
  const { user, loading } = useAuth()
  const { open, opening } = useOpenSupportThread()
  const [failed, setFailed] = useState(false)
  return (
    // The target of the intro's "ask anything that is missing" (#still-need-help); scroll-mt clears the sticky header after the jump.
    <div id="still-need-help" className="mt-12 flex scroll-mt-24 flex-col items-start gap-3 border-t border-border pt-8 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <p className="text-sm font-bold text-foreground"><Tr text="Still need help?" /></p>
        <p className="text-sm text-body">
          <Tr text="Our team replies within one business day." />
          {!loading && !user && (
            <>
              {' '}
              <Link href="/signin?next=/help" prefetch={false} className="font-semibold text-accent-foreground underline-offset-2 hover:underline">
                {tr('Sign in', 'Đăng nhập')}
              </Link>{' '}
              {tr('to chat with support.', 'để trò chuyện trực tiếp với hỗ trợ.')}
            </>
          )}
        </p>
        {failed && (
          <p role="status" className="mt-1 text-sm text-body">
            {tr('The chat did not open. Email us instead — it reaches the same team.', 'Không mở được cuộc trò chuyện. Hãy gửi email cho chúng tôi — email cũng đến đội hỗ trợ.')}
          </p>
        )}
      </div>
      {/* On a phone the two stack full width — the canon's phone CTA (`cta` + `w-full` → 48px, text-base), with the email
          matched to it — instead of two ragged widths; from `sm` they sit side by side at their own size. */}
      <div className="flex w-full shrink-0 flex-col gap-2 sm:w-auto sm:flex-row sm:flex-wrap sm:items-center">
        {user && (
          <Button
            variant="cta"
            size="none"
            type="button"
            className="w-full px-5 py-2.5 sm:w-auto"
            aria-busy={opening || undefined}
            disabled={opening}
            onClick={async () => { setFailed(!(await open())) }}
          >
            <MessageCircle className="size-4" aria-hidden /> {tr('Message support', 'Nhắn tin cho đội hỗ trợ')}
          </Button>
        )}
        {/* ⚠️ COMPANY.email, NOT A LITERAL: this said support@eno.vn on BOTH editions, so eno.forum's
            help centre sent its readers to the marketplace's mailbox. The footer's "Contact us" was
            fixed for exactly this drift before; site-legal.ts holds the per-edition address. */}
        <Button asChild variant={user ? 'outline' : 'cta'} size="none" className={cn('w-full sm:w-auto', user && 'max-sm:min-h-12 max-sm:text-base')}>
          <a href={`mailto:${COMPANY.email}`} className="px-5 py-2.5">
            <Mail className="size-4" aria-hidden /> {COMPANY.email}
          </a>
        </Button>
      </div>
    </div>
  )
}

/** `titleLevel`: the public /help page opens on the display ramp; inside the dashboard the title is `h-title` like every other
 *  dashboard section (owner 2026-11-29: one consistent layout across the dashboard). */
export function HelpCenter({ data, i18n, titleLevel = 'display' }: { data: HelpCenterData; i18n?: HelpI18n; titleLevel?: 'display' | 'title' }) {
  const { tr, lang } = useLanguage()
  const [query, setQuery] = useState('')
  const [topic, setTopic] = useState<string | null>(null)
  // Explicit hydration signal (same idiom as the forum's data-hydrated). The page is
  // fully server-rendered, so search and the topic chips LOOK ready before React has
  // attached: a keystroke or tap before then is swallowed and no amount of assertion
  // retrying recovers it, because the event is simply gone. Tests wait on this instead
  // of sleeping, and it costs one attribute.
  const [hydrated, setHydrated] = useState(false)
  useEffect(() => {
    setHydrated(true)
    // Deep-linkable search (?q=…): read AFTER hydration so the server-rendered HTML and
    // the first client render agree (this is state, not URL routing — the page itself
    // never navigates on keystroke). Also what lets the zero-result state be reached by
    // URL instead of only by typing.
    const q = new URLSearchParams(window.location.search).get('q')
    if (q) setQuery(q)
  }, [])

  const needle = query.trim().toLocaleLowerCase()

  // The most-read answers, for a reader who arrives without a query (C-HELP-CENTER). Views first, votes
  // to break a tie; shown only on the unfiltered page and only when there are enough to be a list.
  const top = useMemo(
    () => [...data.answers].sort((a, b) => b.viewCount - a.viewCount || b.score - a.score).slice(0, 6),
    [data.answers],
  )
  const policies = useMemo(
    () => (needle ? POLICY_PAGES.filter((page) => `${page.en} ${page.vi} ${page.k}`.toLocaleLowerCase().includes(needle)) : []),
    [needle],
  )

  const answers = useMemo(
    () => data.answers.filter((post) => (!topic || post.community === topic) && matches(post, needle, lang, i18n)),
    [data.answers, topic, needle, lang, i18n],
  )
  const questions = useMemo(
    () => data.questions.filter((post) => (!topic || post.community === topic) && matches(post, needle, lang, i18n)),
    [data.questions, topic, needle, lang, i18n],
  )

  // Grouped by topic when browsing everything; a flat list once the reader has
  // narrowed by topic or typed a query (grouping one bucket is just noise).
  const grouped = !topic && !needle
  // 2026-11-06 audit: while Top questions shows, its posts are left out of their topic groups. The same six questions read
  // twice within a screen (the info and dashboard judges both; then as links and as accordions, now as two links). A topic
  // chip or a search lists every answer again, and when there are no more answers than Top questions holds, none is left
  // out. Opening a top question in place instead was declined in batch 26: it breaks Back and starves the view count that
  // ranks the list.
  const showTop = grouped && top.length >= 3
  const featured = useMemo(
    () => new Set<string>(showTop && answers.length > top.length ? top.map((post) => post.id) : []),
    [showTop, answers.length, top],
  )
  const groups = useMemo(
    () =>
      HELP_TOPICS.map((item) => ({
        topic: item,
        posts: answers.filter((post) => post.community === item.slug && !featured.has(post.id)),
      })).filter((group) => group.posts.length > 0),
    [answers, featured],
  )

  // Two BALANCED columns, packed here rather than by the grid.
  //
  // A plain `lg:grid-cols-2` lays the groups out row by row, so each row grows to its
  // tallest cell and a short topic leaves a visible hole beside a long one — with
  // 3-question "Getting started" next to 6-question "Buying & offers" the gap was most
  // of a screen. CSS `columns-2` fixes the packing but can slice a topic across the
  // column break. Packing the groups ourselves gives independent columns
  // with neither problem.
  //
  // The algorithm and every measured number behind it live in `splitIntoColumns` (and
  // are covered by help-center-columns.test.ts, whose cases are mutation-verified — put
  // the old greedy pack back and six of them fail). The short version: ONE contiguous
  // split, never an alternating greedy pack — the columns stack below `lg`, so
  // interleaving them scrambles the curated topic order on every phone.
  const columns = useMemo(() => splitIntoColumns(groups), [groups])

  const resetFilters = () => {
    setQuery('')
    setTopic(null)
  }

  return (
    <div data-help-center data-hydrated={hydrated ? 'true' : 'false'} className="w-full">
      {/* 20 characters and more (Seobility crawl 3: "How can we help?", 16, "H1 too short"); the Vietnamese one was already 33. */}
      {/* In the dashboard (`title`) the phone's SectionHeader bar already shows "Help": the h1 is sr-only there, like every
          dashboard section's (one h1 on every size, never the title twice). */}
      <h1 className={cn(titleLevel === 'title' ? 'h-title max-lg:sr-only' : 'h-display', 'max-w-4xl text-balance text-foreground')}><Bilingual en="How can we help you with {site}?" vi="Chúng tôi có thể giúp gì cho bạn trên {site}?" values={{ site: SITE_NAME }} /></h1>
      {/* "ask anything that is missing" JUMPS TO "Still need help?" (UI climb 2026-11-09, phone UX hunt): since the support bubble
          left phones (owner, 2026-11-08) the support chat sits at the very end of this page, two screens of answers below an
          intro that invited questions with no way to ask one. Same words, same place; the escalation itself stays last. */}
      {/* sr-only "In brief" over the lede: the same heading, and the same reason, as ContentPage's (content-page.tsx). */}
      <h2 className="sr-only"><Bilingual en="In brief" vi="Tóm tắt" /></h2>
      <p className="mt-4 max-w-[70ch] text-base leading-relaxed text-body">
        {/* Two whole sentences, never a sentence cut at the link (commit review): the nine machine-translated languages translate
            each string on its own, and a fragment ending "…, and" read as a broken sentence in a language with another word order. */}
        {tr('Answers about buying, selling, trust and staying safe on eno.vn — plus practical guides for getting around Vietnam. Upvote what helped you.', 'Giải đáp về mua bán, độ uy tín và an toàn trên eno.vn — cùng cẩm nang thực tế khi đi lại tại Việt Nam. Bình chọn câu trả lời hữu ích.')}{' '}
        <a href="#still-need-help" className="font-semibold text-accent-foreground underline-offset-2 hover:underline">{tr('Ask anything that is missing.', 'Đặt câu hỏi nếu bạn chưa tìm thấy thông tin cần thiết.')}</a>
      </p>

      {/* Search — the page's primary affordance. The wrapper owns the box, so it also
          owns the focus ring (the Input inside is `unstyled` by contract — ui/input). */}
      {/* ⚠️ `ring-ring`, NOT `ring-ring/30`. At 30% alpha over this tinted field the ring measured
          1.57:1 against its surround — present in the DOM, invisible in practice, which is the
          worst of both. The same colour at full alpha measures 5.5:1. The Input inside is
          `unstyled` by contract, so this wrapper's ring is the ONLY focus indicator the field has.
          ⛔ `ring-[var(--ring)]`, NOT `ring-ring` — the bare utility renders a ring with NO COLOUR
          here (measured: five `rgba(0,0,0,0)` shadows while focused, i.e. the ring machinery firing
          with a transparent value). Every other ring in this codebase carries an alpha suffix
          (`ring-ring/30`, `/40`, `/50`), so the colourless bare form was never exercised. The
          arbitrary value resolves the token directly and cannot be affected by that.
          ⚠️ `ring-[color:var(--ring)]` WITH THE TYPE HINT — a bare `ring-[var(--ring)]` is ambiguous
          to Tailwind, which can read an arbitrary `ring-[…]` as a WIDTH. The hint removes the
          guess. A reviewer raised it; the ring measured visible either way, but "it happened to
          parse the way I meant" is not a property worth relying on. */}
      {/* A search field's width, not the page's (owner 2026-11-29: "no overstretched buttons … native desktop and native mobile": it ran 1,252px). */}
      <div className="mt-6 flex max-w-2xl items-center rounded-xl bg-tint px-3 transition-shadow focus-within:ring-2 focus-within:ring-[color:var(--ring)]">
        <Search className="size-5 shrink-0 text-muted-foreground" aria-hidden />
        <Input
          variant="unstyled"
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={tr('Search help', 'Tìm trong trợ giúp')}
          aria-label={tr('Search the help center', 'Tìm trong trung tâm trợ giúp')}
          className="min-w-0 flex-1 px-3 py-3 text-base"
        />
      </div>

      {/* Topics */}
      <div className="no-scrollbar -mx-3 mt-4 flex gap-2 overflow-x-auto px-3 pb-1 sm:mx-0 sm:flex-wrap sm:overflow-visible sm:px-0">
        <Button
          type="button"
          variant="bare"
          size="none"
          aria-pressed={topic === null}
          onClick={() => setTopic(null)}
          className={cn(
            'h-10 shrink-0 rounded-full border border-border px-4 text-xs font-semibold transition-colors',
            // The selected grey (owner, 2026-11-17: "Grey everywhere" — it was the brand edge on the blue tint).
            topic === null ? 'border-transparent bg-line-strong text-foreground' : 'bg-transparent text-body hover:bg-muted',
          )}
        >
          <Tr text="All topics" />
        </Button>
        {HELP_TOPICS.map((item) => {
          const active = topic === item.slug
          return (
            <Button
              key={item.slug}
              type="button"
              variant="bare"
              size="none"
              aria-pressed={active}
              onClick={() => setTopic(active ? null : item.slug)}
              className={cn(
                // `icon-own-ink`: the glyph keeps the label's ink when picked, not the global pressed blue (globals.css).
                // 44px on a phone, 40 from sm up (owner 2026-11-29: "native mobile"). Not `tap-44`: these chips sit in a sideways
                // scroller, where a hit area overflowing the chip would add vertical scroll (commit gate 2026-11-29).
                'icon-own-ink h-11 shrink-0 gap-2 rounded-full border border-border px-4 text-xs font-semibold transition-colors sm:h-10',
                active
                  ? // The selected grey under an ink label, its edge gone transparent (owner, 2026-11-17: "Grey
                    // everywhere" — it was §5's accent ink on the blue tint inside a brand edge); the glyph's own
                    // fill is passed as state below, never as a class here.
                    'border-transparent bg-line-strong text-foreground'
                  : 'bg-transparent text-body hover:bg-muted',
              )}
            >
              {/* `active` is the same boolean that paints the chip and sets aria-pressed —
                  one selection fact, three renderings of it. */}
              <HelpTopicIcon slug={item.slug} selected={active} className="size-4" />
              {tr(item.name, item.nameVi)}
            </Button>
          )
        })}
      </div>

      {showTop && (
        // max-w-3xl, like every other list of links to read: at the page's full width the chevron sat
        // ~900px from a 300px question (the note on MORE_LINKS measured the same failure).
        // 2026-11-06 audit: from lg the list takes the Answers' two columns (gap-x-12) instead, so each chevron ends a ~540px
        // column as the answer rows' do and no empty half sits beside six rows. Each row then draws its own top rule
        // (lg:divide-y-0), so the rules break at the gutter the way the Answers' do; below lg it stays one column.
        <section className="mt-8 max-w-3xl lg:max-w-none" aria-labelledby="help-top-title">
          <h2 id="help-top-title" className="h-section text-foreground">
            {tr('Top questions', 'Câu hỏi được xem nhiều')}
          </h2>
          {/* Top rule only — the Answers section's own hairline closes the list (see PolicyMatches). */}
          <Rows className="mt-3 border-t border-border lg:grid lg:grid-cols-2 lg:gap-x-12 lg:divide-y-0 lg:border-t-0">
            {top.map((post) => (
              <TopQuestion key={post.id} post={post} i18n={i18n} leftOut={featured.has(post.id)} />
            ))}
          </Rows>
        </section>
      )}

      {/* A query that names a policy finds the page that answers it, above the help posts — and above
          the "no answers" state, where it is the whole answer ("refund" → /returns). */}
      {policies.length > 0 && <PolicyMatches pages={policies} />}

      {/* Answers — the hairline below the search/topic block is the family's article
          hero rule (title + lede + hairline), applied to the one page with a toolbar. */}
      <section className="mt-8 border-t border-border pt-8" aria-labelledby="help-answers-title">
        <h2 id="help-answers-title" className="h-section text-foreground">
          <Tr text="Answers" />
        </h2>
        {answers.length === 0 ? (
          <EmptyState
            icon={SearchX}
            title={tr('No answers match your search.', 'Không có câu trả lời phù hợp.')}
            subtitle={tr('Try another wording or topic — or ask the community below.', 'Thử từ khóa hoặc chủ đề khác — hoặc hỏi cộng đồng bên dưới.')}
            action={
              <Button type="button" variant="outline" onClick={resetFilters}>
                <Tr text="Reset search" />
              </Button>
            }
            className="mt-3 bg-transparent ring-0"
          />
        ) : grouped ? (
          /* ⚠️ BARE /* *\/ HERE, NOT {/* *\/} — a JSX comment container is only valid as a
             CHILD, and this is a ternary branch. The braces form parses as an object
             literal and takes the whole file down (TS1005 at the next section).

             `lg:grid-cols-2` only when BOTH columns have something in them. With one
             populated column an unconditional two-column grid renders that topic at half
             width beside a void, the narrower measure making it look like a rendering
             failure rather than a result. Empty columns are dropped rather than rendered
             as empty divs, so the grid has nothing to reserve space for.

             ⚠️ ON REACHABILITY, because a reviewer and I both got this wrong in opposite
             directions. The reviewer said a search matching one topic hits it; that is
             FALSE — `grouped` is `!topic && !needle`, so any search or topic filter drops
             to the flat list below and this grid is not rendered at all. Verified in the
             browser: searching "eSIM", "etiquette" or "notifications" produces no grouped
             grid. What CAN reach it is a thin taxonomy — the edition filter or a sparse
             DB leaving fewer than two topics that have posts. Rarer than claimed, still
             real, and one className either way. */
          <div className={cn('mt-2 grid grid-cols-1 items-start gap-x-12', columns.every((c) => c.length > 0) && 'lg:grid-cols-2')}>
            {columns.filter((column) => column.length > 0).map((column, index) => (
              <div key={index}>
                {column.map((group) => (
                  <section key={group.topic.slug} className="mt-6">
                    {/* The Shelf-header discipline: a 16px line-only glyph on the heading's
                        ink. A heading is not a selection, so no `selected` — including on
                        the trust topic, whose seal drops to its `line` variant here rather
                        than carrying a chief nothing else on the row has. */}
                    <h3 className="flex items-center gap-2 text-base font-bold text-foreground">
                      <HelpTopicIcon slug={group.topic.slug} className="size-4" />
                      {tr(group.topic.name, group.topic.nameVi)}
                    </h3>
                    <Rows className="mt-1">
                      {group.posts.map((post) => (
                        <AnswerRow key={post.id} post={post} i18n={i18n} />
                      ))}
                    </Rows>
                  </section>
                ))}
              </div>
            ))}
          </div>
        ) : (
          <Rows className="mt-3">
            {answers.map((post) => (
              <AnswerRow key={post.id} post={post} i18n={i18n} needle={needle} />
            ))}
          </Rows>
        )}
      </section>

      {/* Community questions */}
      <section className="mt-12 border-t border-border pt-8" aria-labelledby="help-community-title">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 id="help-community-title" className="h-section text-foreground">
            <Tr text="From the community" />
          </h2>
          {/* A real cross-origin URL for a11y / middle-click; a left-click goes through
              goToForum (src/lib/forum-nav.ts), which in the native apps LEAVES the app for
              the system browser — eno.forum is not in allowNavigation since both apps moved
              to eno.vn (2026-10-06). There is no SSO handoff any more: the reader arrives on
              the forum as whoever they are in that browser.
              ⛔ HIDDEN IN THE APPS, UNCONDITIONALLY — not a review gate (native-app-hidden, pre-paint): the apps are published by the licensed
              company and render eno.vn, which sends no one to eno.forum (owner decision D18, 2026-10-06). The
              web keeps the link. The questions below still render in the app — they are read-only there. */}
          <Button variant="outline" size="sm" className="native-app-hidden" asChild>
            <a
              href={`${FORUM_URL}/`}
              onClick={(event) => {
                if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
                event.preventDefault()
                goToForum('/')
              }}
            >
              <Tr text="Ask the community" />
            </a>
          </Button>
        </div>
        {questions.length === 0 ? (
          <p className="mt-3 text-sm text-body">
            <Tr text="No community questions here yet — be the first to ask." />
          </p>
        ) : (
          <ul className="mt-3 space-y-2.5">
            {questions.map((post) => (
              <QuestionCard key={post.id} post={post} i18n={i18n} />
            ))}
          </ul>
        )}
      </section>

      {/* Business reviews */}
      {data.reviews.length > 0 && (
        <section className="mt-12 border-t border-border pt-8" aria-labelledby="help-reviews-title">
          <h2 id="help-reviews-title" className="h-section text-foreground">
            <Tr text="Recent business reviews" />
          </h2>
          <p className="mt-1.5 text-sm text-body">
            <Tr text="Left by buyers after a completed deal. Open a seller to read every review on their storefront." />
          </p>
          <ul className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {data.reviews.map((review) => (
              <ReviewCard key={review.id} review={review} />
            ))}
          </ul>
        </section>
      )}

      {/* More from eno.vn */}
      <section className="mt-12 border-t border-border pt-8">
        <h2 className="h-section text-foreground"><Tr text="More from eno.vn" /></h2>
        {/* ⚠️ The rows below are `gap-1`, NOT `justify-between` — the chevron has to belong
            to the WORD. These rows are 596px wide in the 2-column grid while the labels are
            only 76–114px, so justify-between threw the glyph 466–505px away from the text it
            points at (measured at 1440px). At that distance it stops reading as "this label
            goes somewhere" and becomes a column of loose arrows down the right edge. Sitting
            it against the label keeps the whole row tappable — the Link is still the flex
            container, so its full width and the border-b underline are unchanged — and lets
            the hover slide actually mean something, because the eye is already on the glyph. */}
        <div className="mt-3 grid grid-cols-1 gap-x-6 sm:grid-cols-2">
          {MORE_LINKS.map(({ label, href }) => (
            <Link
              key={label}
              href={href}
              className="group flex items-center gap-1 border-b border-border/60 py-3 text-sm font-semibold text-foreground transition-colors hover:text-accent-foreground"
            >
              <Tr text={label} />
              {/* ⚠️ `motion-reduce:group-hover:translate-x-0` is NOT redundant beside
                  `motion-reduce:transition-none`. Killing the transition only removes the
                  TWEEN — the 2px displacement still happens, instantly, which is precisely
                  the jump a reduced-motion reader asked not to see. Both are needed to make
                  the slide actually not exist; the colour change carries the hover on its
                  own. pdp-shop-link.tsx's chevron, where this idiom came from, was missing
                  the same pair and is fixed in this commit.
                  `translate-x` is physical, not logical, so it would slide the wrong way
                  under dir=rtl. Harmless today — the UI ships EN and VI only, and nothing
                  in src/ sets dir=rtl — but if an RTL locale is ever added this is one of
                  three call sites (here, pdp-shop-link, listing-card) to sweep together. */}
              {/* ⚠️ `transition-[color,translate]`, NOT `[color,transform]`. Tailwind v4's
                  translate-x-* utilities set the `translate` PROPERTY, not `transform`, so an
                  arbitrary transition list naming `transform` animates nothing and the chevron
                  jumps its 2px instead of sliding. Measured: with `transform` the position had
                  ONE distinct value across six samples through the 200ms window; with
                  `translate` it tweens. The bare `transition-transform` utility is safe here
                  (v4 expands it to transform+translate+scale+rotate) — it is only the
                  hand-written arbitrary list that has to name the real property. */}
              <ChevronRight className="size-4 shrink-0 text-muted-foreground transition-[color,translate] duration-200 group-hover:translate-x-0.5 group-hover:text-accent-foreground motion-reduce:transition-none motion-reduce:group-hover:translate-x-0" />
            </Link>
          ))}
        </div>
      </section>

      {/* Send feedback / report a problem */}
      <section className="mt-12 border-t border-border pt-8">
        <h2 className="h-section text-foreground"><Tr text="Send us a message" /></h2>
        <p className="mt-1.5 mb-4 text-sm text-body">
          <Tr text="Share feedback or report a technical problem — it goes straight to our team." />
        </p>
        <HelpFeedback />
      </section>

      {/* Escalation. Kept as the LAST thing on the page on purpose: a reader who got
          here did not find their answer above, and this is the human path out. */}
      <StillNeedHelp />
    </div>
  )
}

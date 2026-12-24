'use client'

import Link from 'next/link'
import { ChevronRight, ShieldCheck } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { VEHICLE_RENTAL_SUBCATS } from '@/lib/rental-places'
import { safetyOneLine, stripLineKind } from '@/lib/pdp-safety-note'

/** The vehicle-hire slugs whose driver needs a licence (a bicycle or an e-bike does not). */
const LICENSED_VEHICLE_HIRE = ['car-rental', 'motorbike-rental']

// Above-the-fold scam inoculation on the listing page — deposit-link fraud is the
// #1 marketplace scam, so the warning must be read BEFORE the buyer contacts the
// seller, not buried in the footer note. Copy is category-aware: vehicles get the
// papers/chassis check, property & rentals get the visit-before-deposit rule.
export function SafetyStrip({ categorySlug, subcategorySlug = null, action, protections, className, variant, job = false, quiet = false, flow = false, homeRental = false }: { categorySlug: string; /** A job listing, whatever its category: the PDP's bottom note left every listingType 'job', so the ID line keys on the same fact (2026-11-06 review). */ job?: boolean; /**
   * The listing's subcategory. Only VEHICLE HIRE inside `rentals` reads it (2026-10-01): a car or a
   * motorbike is not a home, so the housing lines ("meet the landlord or agent", "hold a place") are
   * swapped for vehicle ones, and a car or motorbike adds the driving-licence line. And Vehicles › Parts
   * (2026-10-04): parts and gear take the goods line, not the papers-and-chassis one.
   */ subcategorySlug?: string | null; action?: React.ReactNode; /** The reports-and-disputes row (ProtectionsRow), folded in as the quiet second line — see the note at its render. */ protections?: React.ReactNode; className?: string; /**
   * ⛔ A VARIANT, FOR LISTINGS WHERE THE CATEGORY COPY WOULD BE A FALSE PROMISE. The default advice
   * below is written for an eno seller you meet: "Meet, inspect, then pay". On a PARTNER affiliate
   * listing there is nobody to meet, eno holds no money and runs no dispute for it, so that line —
   * and the reports-and-disputes second line beside it, which describes eno's own report process and
   * paying an eno seller directly — would tell the buyer they have recourse they do not have. The
   * block is not suppressed, because the safety advice is the half that can stop someone losing
   * money; the wording is replaced with one that is true here.
   *
   * ⚠️ A VARIANT RATHER THAN A `line` STRING PROP, AND THAT IS THE POINT. This is a client component
   * that translates its own copy through tr(). A string handed in from the server page cannot be
   * translated — the first draft did exactly that and Vietnamese readers would have got the English
   * sentence, on the one line of the page that exists to prevent someone losing money.
   */ variant?: 'affiliate' | 'affiliate-purchase' | 'affiliate-rental' | 'affiliate-job'; /**
   * ⛔ THE RENTAL SHEET'S WELL, BELOW md (owner-approved 2026-11-14, cook r05 "rental-c": "after this cook round build all best
   * options and deploy"; src/lib/rental-sheet.ts). The quietest voice on that page: 14/20 in body ink, the warning REGULAR
   * (it reverses, there only, the "keeps its font-semibold" of the 2026-11-06 note below — it is still the FIRST line and
   * every word of it shows), 4px between lines, the guide link the one accent, and the actions row on its own 44px line
   * over a hairline. The page passes the well's box (SHEET_WELL) and quiet Report/Block. Every class is `max-md:`.
   */ quiet?: boolean; /**
   * ⛔ THE GOODS SHEET'S COUNSEL WITHOUT THE BOX, BELOW md (owner-approved 2026-11-15 (build 7), cook r07 "item"; with `quiet`;
   * it reverses there r06's "one quiet tint panel" and the actions row's hairline). The page passes no well (COUNSEL_STRIP):
   * the advice is an ordinary section on the 12px text edge. The shield hangs on that edge (20px, ink), the statements run
   * 28px in (14/20 in body ink, 8px apart, every word), and the two link rows hang back out to the edge under the shield:
   * "Reports & disputes ›" (ProtectionsRow, the accent link the guide is) and the guide / Report / Block row, flush with no
   * line over it — each still its own 44px line, wrapping rather than cutting a word. Every class is `max-md:`.
   */ flow?: boolean; /**
   * ⛔ A HOME TO RENT, FROM md (owner-approved 2026-12-24, hub question 75): one short line with the guide as its link, then Report /
   * Block, as a goods listing has at every width (`oneLine`). A phone keeps the long line, the disputes row and the guide link.
   * Never on a listing that links out (`variant`): its own line stands at every width.
   */ homeRental?: boolean }) {
  const { tr } = useLanguage()
  // Vehicle hire inside the one rentals category (taxonomy.ts: vehicle hire is the tail of its list).
  const vehicleHire = categorySlug === 'rentals' && !!subcategorySlug && VEHICLE_RENTAL_SUBCATS.includes(subcategorySlug)
  const licensedVehicle = vehicleHire && LICENSED_VEHICLE_HIRE.includes(subcategorySlug!)
  // A job's strip: the Jobs category, or a job listing wherever it is filed (`job`), for all three job lines below.
  const isJobStrip = categorySlug === 'jobs' || job
  // The line for a listing that does not link out, from the ONE selector the listing page's bottom note is judged against
  // (src/lib/pdp-safety-note.ts, batch 62): the page drops its note only where this line already says it.
  const ownLine = stripLineKind(categorySlug, subcategorySlug, job)
  /**
   * ⛔ ONE LINE ON A GOODS LISTING (owner, 2026-12-21, hub question 48: "yes"): "Never pay a deposit through a link." with the
   * guide as its own link ("How buying safely works", /safety, which covers reports and disputes too), then Report / Block. The
   * reports-and-disputes row and the separate guide link go. It replaces, here only, the goods line's "eno.vn never asks for
   * one. Meet in a public place, inspect, then pay." and the "Reports & disputes" row of the 2026-08-11 merge (note below).
   * Only the goods line of a listing that does not link out, IN A GOODS CATEGORY (src/lib/goods-surface.ts): the vehicle,
   * housing and job lines carry facts this sentence does not (papers against the chassis, the owner's papers, the
   * fee-to-get-hired scam), and a service (the e-Visa and legal aisles among them) keeps its long line and the disputes row.
   */
  const oneLine = safetyOneLine(categorySlug, subcategorySlug, job, !!variant)
  const deskShort = homeRental && !variant && ownLine === 'housing'

  // ⚠️ "partner tickets" IS WRONG ON A PHONE. The affiliate line was written for VinWonders and
  // then inherited by an imported electronics catalogue, where it told a reader buying a laptop
  // that we take no deposit "for partner tickets". Same split as the CTA: you book a park, you buy
  // a laptop.
  // ⛔ NO EM DASH IN THE GOODS PAGE'S COUNSEL (owner-approved 2026-11-14, cook r06 "item": the redesign's slop ban, "em dashes
  // in UI copy"): the purchase, ticket, vehicle, licence and goods lines join their clauses with '; ' — punctuation only, every
  // English word as it was. The purchase line's Vietnamese is the curated vi-overrides text it had (with its "không bao giờ",
  // "never", which matches the English), not the shorter one first written here. The job and housing lines are their own
  // pages' to change.
  // A JOB is applied for on the original posting. The loss mode there is the "pay a fee to get the
  // job" scam (training fees, uniform deposits), so that is what this line warns about.
  const line = variant === 'affiliate-job'
    ? tr(
        "Apply only on the original posting — eno.vn doesn't handle applications and never charges a fee. Never pay money to get a job.",
        'Chỉ ứng tuyển trên tin tuyển dụng gốc — eno.vn không xử lý hồ sơ và không bao giờ thu phí. Đừng bao giờ trả tiền để có việc làm.',
      )
    // AN IMPORTED RENTAL (a reference to an ad on another listing site) is neither a purchase nor a
    // ticket: "Buy only on the shop's own website" told a tenant they were buying the flat.
    // ⛔ NOT "THE PARTNER'S OWN WEBSITE", AND NOT "RENT THROUGH" IT (SEO wave B, P3; copy sheet CS-2
    // P3-1, owner-approved 2026-09-30). The portals are not partners — no code or contract records one
    // (import-sellers.ts: reference listings) — and a tenant rents from a landlord, not through a
    // classifieds site. The advice that stops a loss is to see the place and meet the person first.
    // "eno", not "eno.vn": this strip renders on both editions, and "eno.vn" on eno.forum named the
    // other site. True as written: eno holds no money for any listing (Terms, "we hold no escrow").
    // ⚠️ AN IMPORTED VEHICLE-HIRE ROW (Mioto, BonbonCar, the bike shops — scripts/import-vehicle-rentals.ts) IS
    // ALSO `affiliate-rental` (listingType 'rent' + an outbound link), and the housing line below told a
    // driver to "meet the landlord or agent". Same promise about money, vehicle-shaped advice. "eno", not
    // "eno.vn", and no "partner", for the same reasons as the rental line.
    // ⛔ NOT "BOOK ONLY ON THE RENTAL WEBSITE … BEFORE YOU PAY" (2026-10-01). Both halves were false for some
    // source: Mioto and BonbonCar are booked AND PAID on the platform ("book and pay on Mioto" / "on
    // bonboncar.vn" — vehicle-rental-listing.ts, the description each import writes), so "check before you pay"
    // did not match how they work; and the bike shops are booked with the shop itself ("book with the shop"),
    // not necessarily on a website. What holds for every source: book through the platform or
    // the shop, and check the vehicle and its papers when it is handed over.
    : variant === 'affiliate-rental' && vehicleHire
    ? tr(
        'Book through the rental platform or the shop itself, and check the vehicle and its papers at handover. eno never takes payment or a deposit for these listings and cannot refund one.',
        'Đặt thuê qua nền tảng cho thuê hoặc trực tiếp với cửa hàng, và kiểm tra xe cùng giấy tờ xe khi nhận xe. eno không bao giờ nhận thanh toán hay tiền cọc cho các tin này và không thể hoàn tiền.',
      )
    : variant === 'affiliate-rental'
    ? tr(
        'See the place and meet the landlord or agent before you pay anything. eno never takes rent or a deposit for these listings and cannot refund one.',
        'Hãy đến xem nhà và gặp chủ nhà hoặc môi giới trước khi trả bất kỳ khoản tiền nào. eno không bao giờ nhận tiền thuê hay tiền cọc cho các tin này và không thể hoàn tiền.',
      )
    : variant === 'affiliate-purchase'
    ? tr(
        "Buy only on the shop's own website; eno.vn never takes payment for these items, and cannot refund or return one.",
        'Chỉ mua trên website chính thức của cửa hàng; eno.vn không bao giờ nhận thanh toán cho các sản phẩm này, và không thể hoàn tiền hay đổi trả.',
      )
    // ⛔ NOT "THE PARTNER'S OWN WEBSITE" / "PARTNER TICKETS" (2026-10-01). Since that day "partner" means a
    // company with a signed agreement (partner-badge.tsx), and the ticket sellers behind these rows hold none —
    // VinWonders lost the badge (scripts/seed-vinwonders.ts). Each row's CTA says "Book on <seller>"; this line
    // names the operator generically. "eno", not "eno.vn", for the same both-editions reason as the rental line.
    : variant === 'affiliate'
    ? tr(
        "Book only on the operator's own website; eno never takes payment or a deposit for these tickets, and cannot refund one.",
        'Chỉ đặt vé trên website chính thức của nhà cung cấp; eno không bao giờ nhận thanh toán hay tiền cọc cho các vé này, và không thể hoàn tiền.',
      )
    :
    // ⛔ AN EMPLOYER'S OWN JOB POST IS NOT A SALE (owner, 2026-10-01: "tailored to post for job hiring").
    // "Meet, inspect, then pay" told a candidate to pay; the loss mode on a job ad is the fee-to-get-hired
    // scam, and the check that protects a candidate is the workplace itself — the same advice the linked
    // job's line gives, said for a post whose employer is on eno. "eno", not "eno.vn": this strip renders
    // on both editions (see the rental line above).
    isJobStrip
      ? tr(
          'Never pay a fee or a deposit to get a job — eno never asks for one. Meet the employer at the workplace before you start.',
          'Đừng bao giờ trả phí hay đặt cọc để được nhận việc — eno không bao giờ yêu cầu. Hãy gặp nhà tuyển dụng tại nơi làm việc trước khi bắt đầu.',
        )
      // A seller's OWN vehicle-hire listing gets the vehicles line, not the "hold a place" housing one.
      // ⚠️ NOT Vehicles › Parts (pdp-08): a helmet or a tyre has no papers or chassis number to check —
      // it is goods, and gets the goods line below ("Meet, inspect, then pay").
      // "See the vehicle … eno never asks for one" (batch 62, 2026-11-11): a vehicle hire's listing page had a bottom note saying
      // to visit in person and that eno never asks for a deposit through a link; the note is gone where this line stands, so
      // both facts live here (and a vehicle for sale gains the impersonation rebuttal too).
      : ownLine === 'vehicle'
      ? tr(
          'See the vehicle and check its papers match the chassis before paying. Never pay a deposit through a link; eno never asks for one.',
          'Xem xe tận nơi và kiểm tra giấy tờ trùng số khung, số máy trước khi trả tiền. Đừng bao giờ đặt cọc qua đường link; eno không bao giờ yêu cầu điều đó.',
        )
      // "and check the owner's papers" (batch 62, 2026-11-11): the listing page's bottom note said it a screen below this
      // line, which it otherwise repeated; the note is gone on a rental and the one fact it added lives here.
      // "through a link … eno never asks for one" too: the anti-impersonation half of that note ("eno.vn never asks for a deposit
      // via a link"), in the strip's both-editions voice.
      : ownLine === 'housing'
        ? tr(
            "Visit in person and check the owner's papers before paying any deposit. Never pay it through a link or wire money to hold a place — eno never asks for one.",
            'Đến xem tận nơi và kiểm tra giấy tờ của chủ sở hữu trước khi đặt cọc. Đừng bao giờ đặt cọc qua đường link hay chuyển khoản để giữ chỗ — eno không bao giờ yêu cầu điều đó.',
          )
        // A goods category (`oneLine`, hub question 48, owner 2026-12-21): the deposit warning alone; the guide link follows it
        // (below). It replaced, there, the long line under it — batch 62 (2026-11-11) had moved "in a public place" into that
        // line from the listing page's bottom note; /safety says it now, one tap away.
        : oneLine
        ? tr('Never pay a deposit through a link.', 'Đừng bao giờ đặt cọc qua đường link.')
        // Every other listing on this line (a service): "in a public place" (batch 62, 2026-11-11) — the listing page's bottom
        // note said it under this line, which it otherwise repeated.
        : tr(
            'Never send a deposit through a link; eno.vn never asks for one. Meet in a public place, inspect, then pay.',
            'Đừng bao giờ chuyển tiền cọc qua đường link; eno.vn không bao giờ yêu cầu đặt cọc. Gặp ở nơi công cộng, kiểm tra hàng rồi mới trả tiền.',
          )

  return (
    // ⚠️ THE INK IS THE POINT — this strip carries the one sentence that can stop a buyer losing
    // money on a marketplace where deposit-link fraud is THE loss mode, and it once rendered as
    // decoration: at `bg-warning/10` with neutral `text-foreground` it read as a tinted note, and
    // on the PDP it sat directly beneath the protections panel (now the reports-and-disputes row) —
    // same rounded shape, same padding, near-identical value — so the informational box and the scam
    // warning formed one grey blob. A design review flagged it as carrying less visual weight than the price.
    //
    // ⚠️ IT USED TO ANSWER THAT WITH A LEFT RULE, AND THE RULE IS NOW GONE (owner, 2026-08-13:
    // "remove accent line on left, look all across the app if any section have it remove").
    // What holds the hierarchy without it: the `bg-warning/10` tint, the amber shield glyph, and the first
    // line's own `font-semibold text-warning` ink. The warning still speaks in the warning's voice,
    // it just no longer wears a bar. If this ever reads as a grey note again, the fix is ink and
    // weight — do not put the rule back.
    // ⚠️ `--warning` is amber-800 (#92400e) in light and amber-400 in dark, both chosen for
    // contrast as TEXT (see the token note in globals.css) — so this is safe as ink, which is
    // exactly why the token exists rather than a raw amber.
    // ⛔ FLAT SINCE 2026-11-05 (UI climb; canon §3b, lines not boxes). The tint made a pink box beside the CTA, the one off-palette
    // block in the buy box. The hierarchy this note asks for stays in the glyph and in the first line's weight.
    // ⛔ NEUTRAL INK SINCE 2026-11-06 (audit): orange is for prices and the Post button only (owner), and amber-800 read as the
    // price's own orange one block below it. The warning keeps its shield, its first-line place and its `font-semibold`, in ink;
    // the red Report beside it is unchanged. If it ever reads as a grey note again, the fix is weight and order, not amber.
    // ⛔ …EXCEPT ON THE RENTAL SHEET BELOW md (`quiet`, owner-approved 2026-11-14, cook r05 "rental-c"): there the warning is
    // regular body ink and Report is not red — the well's first place and every word carry it (the prop's note).
    // 14px FROM lg, WITH A STEP MORE AIR (2026-11-06 audit). In the desktop buy box the strip's 12px read as fine print under a
    // 24px title, for the lines that decide a payment or an application. The phone keeps 12px: its fold is the budget there.
    // The row it carries follows (protections-row.tsx inline, and the PDP's Report and Block get `lg:text-sm`).
    // `flow` (the goods sheet below md): no line over it and no padding — the page's section gap is its space — and 8px from the
    // shield to the text, which the link rows' 28px hang (below) is measured from.
    <div className={cn('flex items-start gap-2.5 border-t border-border pt-3 text-xs leading-relaxed lg:pt-4 lg:text-sm', quiet && 'max-md:gap-3 max-md:text-sm max-md:leading-5', flow && 'max-md:gap-2 max-md:border-t-0 max-md:pt-0', className)}>
      {/* ⚠️ SOLAR, NOT THE HAND-DRAWN SEAL (owner, 2026-08-13: "old icon make sure all icons are
          solar"). This mount used to re-draw the eno seal inline — SEAL_CHIEF + SEAL_OUTLINE +
          SEAL_CHECK stroked by hand — purely so the chief could take the strip's amber ink instead
          of <EnoSeal>'s fixed fill-brand-100. That is three hand-maintained paths, a strokeLinejoin
          that had already shipped mitered here while every other seal was round, and a glyph that
          drifts from the icon set the rest of the app draws from.
          `shield-check` is the same idea in the shared vocabulary: it takes `currentColor`, so the
          amber comes for free, and it gains the outline/bold weights every other icon has. */}
      <ShieldCheck aria-hidden className={cn('mt-0.5 h-5 w-5 shrink-0 text-body', quiet && 'max-md:mt-0', flow && 'max-md:text-foreground')} />
      {/* ⚠️ THE RHYTHM CARRIES THE HIERARCHY. At `space-y-0.5` the three lines — warning,
          protections, actions — sat at the same distance from each other as the words within
          them, so the block read as a pile of links rather than one statement with a footnote.
          `space-y-1.5` separates them enough to be read in order, which is the whole reason
          they are stacked in this order in the first place. */}
      {/* `flow` (the goods sheet, below md): 8px between the statements, and the link rows flush with each other (below). */}
      <div className={cn('min-w-0 flex-1 space-y-1.5 lg:space-y-2', quiet && 'max-md:space-y-1', flow && 'max-md:space-y-2')}>
        {/* Ink and weight, not amber (2026-11-06; see the note on the container): `font-semibold` in the darkest ink, over
            the quiet lines below it, is what makes it the warning. */}
        {/* `quiet` (the rental sheet, below md): regular, body ink — still first, still the whole sentence. */}
        {deskShort && (
          <p className="font-semibold text-foreground max-md:hidden">
            {tr("Visit in person and check the owner's papers. Never pay a deposit through a link.", 'Hãy đến xem tận nơi và kiểm tra giấy tờ của chủ sở hữu. Đừng bao giờ đặt cọc qua đường link.')}{' '}
            <Link href="/safety" className="relative tap-44 inline-flex items-center font-semibold text-accent-foreground hover:underline active:opacity-60">
              {tr('How renting safely works', 'Cách thuê nhà an toàn')}
              <ChevronRight aria-hidden className="size-4 shrink-0" />
            </Link>
          </p>
        )}
        <p className={cn('font-semibold text-foreground', quiet && 'max-md:font-normal max-md:text-body max-md:text-pretty', deskShort && 'md:hidden')}>
          {line}
          {/* `oneLine`: the guide, as the sentence's own link — the one accent on the line. `relative tap-44`: the 44px hit area
              the separate guide link had (`tap-44` needs its host positioned, globals.css). */}
          {oneLine && (
            <>
              {' '}
              <Link href="/safety" className="relative tap-44 inline-flex items-center font-semibold text-accent-foreground hover:underline active:opacity-60">
                {tr('How buying safely works', 'Cách mua bán an toàn')}
                <ChevronRight aria-hidden className="size-4 shrink-0" />
              </Link>
            </>
          )}
        </p>
        {/* ⚠️ THE DRIVING-LICENCE LINE — cars and motorbikes only (2026-10-01). Quiet second line: the money
            warning above stays the loudest thing in the strip.
            ⛔ SELF-DRIVE, NOT "RENTING". `car-rental` also holds hire WITH a driver (taxonomy.ts: its keywords
            include 'with driver' and 'thuê xe có tài'), where the hirer needs no licence at all — "renting a
            car needs a licence" was false on those listings. The claim is about the person who DRIVES. */}
        {licensedVehicle && (
          <p data-vehicle-licence-line="" className="text-body">
            {tr(
              'Driving a hired car or motorbike yourself needs a valid licence for it; an owner may not hand a vehicle to someone without one.',
              'Tự lái ô tô hoặc xe máy thuê cần có giấy phép lái xe hợp lệ, đúng hạng xe; chủ xe không được giao xe cho người không có giấy phép lái xe.',
            )}
          </p>
        )}
        {/* THE ID-DOCUMENTS LINE — every job, an employer's own and a linked one (2026-11-06 audit). It carries what the PDP's
            bottom note said that this strip did not; that note is gone (its fee and deposit repeated the money line above, a
            screen further down), so the advice is read here, beside Apply. Quiet, like the licence line. The Vietnamese is the
            note's curated override, with "khi chưa" for its stiff "trước khi đã".
            ⚠️ THE TRAINING FEE RIDES HERE TOO (2026-11-06 review): neither money line above names it — they say a fee, a deposit,
            money — and "pay for your training first" is how the fee-to-get-hired scam usually asks (the job-text screen refuses
            "training fee" in a post for the same reason, job-listing.ts). It was half of why the 2026-10-04 review kept the note. */}
        {isJobStrip && (
          <p data-job-id-line="" className="text-body">
            {tr(
              "Don't send copies of your ID documents before you have checked the employer, and never pay for training.",
              'Đừng gửi bản sao giấy tờ tùy thân khi chưa xác minh nhà tuyển dụng, và đừng bao giờ trả phí đào tạo.',
            )}
          </p>
        )}
        {/* ⚠️ The reports-and-disputes row MOVED IN HERE, and the ORDER is the whole design (owner,
            2026-08-11: combine these two). They were two adjacent blocks — a neutral
            protections panel at order-7 and this warning at order-9 — saying related things
            in two boxes. Merging them is right, but the direction matters: this strip carries
            the one sentence that can stop someone losing money, and a design review already
            found it reading as LESS weighty than the panel above it. So the warning keeps the
            container, the ink and the top line; protections becomes the quiet second line
            inside it, still tappable, still opening the same dialog.
            It also drops a duplicate seal — one mark per block, and this block already has it.
            The result is one thing that says "here is the risk, and here is what we do about
            it", which is the sentence the two boxes were circling separately. */}
        {/* `flow`: the row hangs out to the 12px edge under the shield (its 20px + the 8px gap), flush on the actions row. */}
        {/* `oneLine`: no reports-and-disputes row (the guide link above covers it). */}
        {oneLine ? null : flow && protections ? <div className="max-md:-ml-7 max-md:mb-0">{protections}</div> : deskShort && protections ? <div className="md:hidden">{protections}</div> : protections}
        {/* Guide link left, Report right (user-picked 2026-07-14) — the old
            standalone tips|report footer was a duplicate of this same link. */}
        {/* Guide left, Report right (user-picked 2026-07-14). `-mb-1` pulls the row back into
            the block: Report is a `tap-44` control, so its 44px hit area otherwise pushed a
            visible gap below the strip that looked like stray padding.
            ⚠️ `mt-0.5`, NOT THE `-mt-1` HALF OF THE OLD `-my-1`. Both controls on this row carry a
            44px hit area on a 20px line — 12px of overhang each way — and with the top pulled in,
            that overhang covered the bottom ~5px of the reports-and-disputes row above (measured with
            an elementFromPoint grid: its bottom band hit-tested to Guide and Report). 6px more room
            clears it, so each of the three controls owns its full 44px. */}
        {/* `quiet`: its own 44px line over a hairline in the line-strong grey; it wraps (Report and Block go to a second 44px line
            at 320 in Vietnamese) rather than cut a word. */}
        {/* `flow`: the same 44px line from the 12px edge, with no hairline over it. */}
        <div className={cn('-mb-1 mt-0.5 flex items-center justify-between gap-3', quiet && 'max-md:m-0 max-md:min-h-11 max-md:flex-wrap max-md:gap-x-2 max-md:gap-y-0 max-md:border-t max-md:border-line-strong', flow && 'max-md:-ml-7 max-md:border-t-0')}>
          {/* `oneLine`: the guide is the warning's own link (above), so this row is Report / Block alone. */}
          {!oneLine && (
          <Link href="/safety" className={cn('relative tap-44 font-semibold text-accent-foreground hover:underline active:opacity-60', deskShort && 'md:hidden', quiet && 'max-md:inline-flex max-md:min-h-11 max-md:items-center max-md:whitespace-nowrap max-md:font-bold')}>
            {/* Nothing is TRADED on a job post, so its link is the safety page by a plain name — on a linked job too
                (2026-11-06 audit: the `affiliate-job` strip still read "Safe trading guide"). "Safety tips", not "Safety guide":
                a teach guide's text links "safety guide" to is-ho-chi-minh-city-safe (Seobility crawl 5: one anchor, two pages). */}
            {isJobStrip ? tr('Safety tips', 'Cẩm nang an toàn') : tr('Safe trading guide', 'Cẩm nang giao dịch an toàn')}
          </Link>
          )}
          {action}
        </div>
      </div>
    </div>
  )
}

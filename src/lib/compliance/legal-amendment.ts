// ── The amendments of the published legal texts — their dates, typed ONCE ────────────────────────
//
// ⚠️ THREE RECORDS SINCE 2026-10-14, because the amendments that stand did not change the same texts:
//   · LEGAL_AMENDMENT — the Terms' newest amendment: since 2026-11-29 the Terms' VERSION 5 (the `related` section — the
//     paragraph naming eno.forum as a related site — withdrawn), which also dates the /privacy text that changed with it.
//     /terms ("Last updated", the "not yet in force" line, its change note), /md/terms, /privacy, the /terms/v4 banner
//     (through legal-archive.ts TERMS_V4_SUPERSEDED_BY), the strip and the bell notice read it, and it is
//     the Terms' runtime switch (below).
//     ⚠️ IT WAS THE TERMS' VERSION 4 FROM 2026-11-25 (the renters' free availability check withdrawn; published and in
//     force 25/11/2026, immediate). Re-using the record for version 5 moved those dates out of it: they are LITERALS now,
//     in legal-archive.ts (TERMS_V3_SUPERSEDED_BY), which version 4's change note on /terms, the /terms/v3 banner and the
//     /terms/v4 archive's header read.
//     ⚠️ IT WAS THE TERMS' VERSION 3 FROM 2026-10-07 (App Store Guideline 1.2 — decision D8; published and in force
//     07/10/2026, immediate). Re-using the record for version 4 moved those dates out of it: they are LITERALS now, in
//     legal-archive.ts (TERMS_V2_SUPERSEDED_BY), which version 3's change note on /terms, the /terms/v2 banner and the
//     /terms/v3 archive's header read.
//     ⚠️ IT USED TO BE THE OCTOBER 2026 AMENDMENT (Terms version 2, /returns, /prohibited, /privacy and the
//     Quy chế's version 2 with them — published and in force 01/10/2026, immediate). Re-using the record
//     for version 3 moved those dates out of it: they are LITERALS now, in legal-archive.ts
//     (V1_SUPERSEDED_BY), and every text version 3 did not change reads them there — /returns,
//     /prohibited, the Quy chế's FIRST Article 17 entry, the version-1 and version-2 archives and the
//     version-2 note in /terms' change log. A text that read LEGAL_AMENDMENT for a date version 3 did not
//     give it would now print 7 October for an October-1 change. (/prohibited read them too until its own
//     amendment, 2026-10-14 — PROHIBITED_AMENDMENT below.)
//   · REGULATIONS_AMENDMENT — the Quy chế's OWN newest amendment: since 2026-12-08 version 14 (Articles 6 and 7 — who may review
//     a seller, and when: the buyer's "I bought this" and the "Chatted with this seller" review; a Quy chế-only amendment, the
//     Terms stay at version 5). /regulations (META + Article 17's newest entry) and the /regulations/v13 archive ("replaced from
//     …", through legal-archive.ts V13_SUPERSEDED_BY) read it; /legal/ranking's "Last updated" read it for versions 8 to 11 and
//     13 and is a literal since (ranking-disclosure.ts RANKING_DISCLOSURE_UPDATED: version 14 does not change that page). It
//     switches nothing at runtime: Profile.tosVersion stamps the TERMS version.
//     ⚠️ Versions 4 (29/10/2026), 5 (03/11/2026), 6 (25/11/2026), 7 (29/11/2026), 8, 9, 10 and 11 (all 30/11/2026), 12
//     (02/12/2026) and 13 (03/12/2026) used this record before; their dates are LITERALS in legal-archive.ts (V3_SUPERSEDED_BY
//     to V12_SUPERSEDED_BY).
//     ⚠️ IT USED TO BE VERSION 3 (Article 14 — UX program 2's ranking; published and in force 05/10/2026,
//     immediate). Re-using the record for version 4 moved those dates out of it: they are LITERALS now, in
//     legal-archive.ts (V2_SUPERSEDED_BY), which the /regulations/v2 archive and version 3's Article 17 entry read.
//   · PROHIBITED_AMENDMENT — /prohibited's OWN amendment (owner, 2026-10-14: the e-Visa rules join eno.vn's
//     list): /prohibited ("Last updated", eno.vn's dated line in its e-Visa section), eno.vn's Article 17
//     entry for it, the strip and the bell read it. It switches nothing at runtime either.
//   An amendment that changes both kinds of text (as October's did) sets BOTH records to its dates; a
//   Terms-only one moves LEGAL_AMENDMENT alone, a Quy chế-only one REGULATIONS_AMENDMENT alone, a
//   /prohibited-only one PROHIBITED_AMENDMENT alone. The deploy gate (infra/vn-node/legal-amendment-gate.sh)
//   holds EACH record to the same rules, independently.
//
// ⛔ `published` MUST BE THE DAY THE AMENDMENT IS ACTUALLY DEPLOYED, NOT THE DAY IT WAS WRITTEN.
// Deploys happen only on the owner's word (CLAUDE.md), so both dates are set on the deploy day, here
// and nowhere else. A page that typed its own date drifted from the others the first time one was
// corrected.
// ⚠️ /legal/ranking DOES NOT READ LEGAL_AMENDMENT (2026-10-04): the ranking disclosure follows the CODE and
// changes between amendments, so it prints its own date — RANKING_DISCLOSURE_UPDATED in
// ranking-disclosure.ts. Never move LEGAL_AMENDMENT's dates to re-date that page.
//
// ⛔ LEGAL_AMENDMENT's `inForce` IS ALSO A RUNTIME SWITCH, NOT ONLY A PRINTED DATE. src/lib/site-legal.ts derives
// TOS_EFFECTIVE_AT from it (midnight Vietnam time), and that instant decides which Terms version
// onboarding stamps on Profile.tosVersion (tosVersionInForce), what /terms and /md/terms headline as
// "in force", and whether a notice window exists at all (tosInNoticeWindow — the site-wide strip,
// tos-change-notice.tsx, and the bell notice, legal-amendment-notice.ts). Moving it moves all of those
// at once — which is the point, and also why it must never be edited casually.
// ⚠️ THE STRIP AND THE BELL NOTICE KNOW LEGAL_AMENDMENT AND PROHIBITED_AMENDMENT — NOT REGULATIONS_AMENDMENT.
// A Quy chế-only amendment WITH a notice window would be announced by nothing, breaking the very promise
// Article 15 makes — so until they learn REGULATIONS_AMENDMENT, that record is immediate or carries
// LEGAL_AMENDMENT's own dates (legal-amendment.test.ts fails otherwise).
//
// ⚠️ THE DEFAULT: inForce ≥ published + 6 CALENDAR DAYS. The texts promise at least 5 days' notice, and
// under the Civil Code 2015 Art 147–148 the day of publication is not counted: published 01/10 → notice
// runs 02/10–06/10 → in force 07/10. amendmentDatesProblem() below refuses a shorter gap, and so does the
// deploy gate (infra/vn-node/legal-amendment-gate.sh).
//
// ⛔ THE ONE EXCEPTION IS `immediate: true` — AN OWNER'S DECISION, NEVER A CONVENIENCE. It means "in force
// on the day it is published, no notice window, no announcement": inForce MUST equal published, nothing
// is announced (no strip, no bell notice), and the deploy gate wants LEGAL_AMENDMENT_IMMEDIATE=<published>
// on top of the publication-day rule. The October 2026 amendment was one, and so were the Quy chế's version 3
// and — owner, 2026-10-07 — the Terms' version 3 (below), and — owner, 2026-10-15 — /prohibited's own amendment
// (PROHIBITED_AMENDMENT, made immediate the day it went live with a window), and — owner, 2026-10-28 — the Quy chế's
// version 4, and — owner, 2026-11-03 — the Quy chế's version 5, and — owner, 2026-11-25: "update legal pages no need to warn
// users" — the Terms' version 4 and the Quy chế's version 6, and — owner, 2026-11-29, asked: "Immediately (Recommended)" —
// the Terms' version 5 and the Quy chế's version 7, and — owner, 2026-11-29, asked: "Immediate, same as today
// (Recommended)" — the Quy chế's version 8, and — owner, 2026-11-30: "no need to ask just serve everyone" — the Quy chế's
// version 9, and — owner, 2026-11-30: "ios and android apps next they should show ads too", legal "Immediate" — the Quy
// chế's version 10, and — owner, 2026-11-30: "… no more than 1 ad per 10 products scrolled" — the Quy chế's version 11,
// and — owner, 2026-12-02, asked: "same day" — the Quy chế's version 12, and — owner, 2026-12-03, asked whether it may
// start that day without notice: "1 yes" — the Quy chế's version 13, and — owner, 2026-12-09, asked "immediately, or after
// the 5 days' notice": "a" (immediately) — the Quy chế's version 14 (below). The next amendment drops the flag and gets its
// 6 days again unless the owner decides otherwise for THAT amendment. Quy chế Article 15's 5-day promise stays
// in the text for every amendment after these.
//
// ⚠️ TYPED, NEVER READ FROM THE CLOCK: these pages prerender, and a build-time date moves with every
// rebuild.

export type LegalAmendment = {
  /** ISO date (Vietnam) the amended texts went live. */
  readonly published: string
  /** ISO date (Vietnam) they bind from — midnight Vietnam time. */
  readonly inForce: string
  /** Owner-decided: in force on publication, no notice window. Requires inForce === published. */
  readonly immediate?: true
}

/**
 * THE TERMS' VERSION 5 — the affiliation paragraph withdrawn (owner, 2026-11-29: "remove eno.forum mentions from eno.vn
 * everywhere no more eno.forum it hosts our internal tool reach app"): /terms' `related` section, whose one paragraph was
 * AFFILIATION (site-legal.ts — eno.vn and eno.forum as related websites in the same brand family), is gone (the edit is
 * listed in its `changes` note, V5_NOTE). It also dates /privacy, whose text changed in the same deploy: the same paragraph
 * leaves "Who is responsible for your data". The Quy chế's Article 2 lost it in the same deploy — its OWN record,
 * REGULATIONS_AMENDMENT (version 7), carries the same dates. /returns and /prohibited did not change.
 *
 * ⛔ IMMEDIATE — THE OWNER'S DECISION (2026-11-29, asked when it should take effect: "Immediately (Recommended)"): published
 * AND in force 29/11/2026, from midnight Vietnam time, with no notice window and no announcement — the 2026-10-01,
 * 2026-10-07 and 2026-11-25 precedents. From that instant version 5 is the version in force (tosVersionInForce —
 * onboarding stamps '5', /terms and /md/terms headline version 5, and /terms' "not yet in force" line never renders);
 * /terms' change note and the /terms/v4 banner print their one-date variants on their own; <TosChangeNotice /> stays
 * unmounted in providers.tsx (legal-amendment.test.ts holds the mount to the flag); and scripts/notify-legal-amendment.ts
 * refuses to send a bell notice. Nothing forces a re-acceptance: an account stamped '4' keeps it, and is re-stamped only
 * if it onboards again (tosAcceptanceStamp).
 * ⛔ 2026-11-29 IS THE DAY IT IS MEANT TO SHIP, NOT YET A FACT: `published` must be the day it actually deploys
 * (Vietnam time). If that is another day, the deployer re-dates BOTH — to the same day, because it is immediate — here
 * AND in REGULATIONS_AMENDMENT (the same deploy), and PRIVACY_TEXT_PUBLISHED (privacy-updated.ts) with them, in the
 * commit that ships it, and runs the deploy with LEGAL_AMENDMENT_IMMEDIATE=<that day>; the deploy gate
 * (legal-amendment-gate.sh) refuses any other day and any deploy without that ack.
 * ⚠️ SINCE THE QUY CHẾ'S VERSION 8 (2026-11-30) REGULATIONS_AMENDMENT NO LONGER CARRIES THESE DATES: it moved on alone (the
 * Terms did not change — the version 8 note below). If this record has not shipped by the day version 8 deploys, they ship
 * together: re-date this record to that day too — and the Quy chế's version 7, which shipped with it, in legal-archive.ts
 * V6_SUPERSEDED_BY (a literal 29/11/2026 now, printed by Article 17 and the /regulations/v7 archive) — and one
 * LEGAL_AMENDMENT_IMMEDIATE=<that day> covers both records.
 * (Version 4 — the availability check withdrawn — held this record from 2026-11-25, and version 3 — App Store Guideline
 * 1.2, D8 — from 2026-10-07; their dates are literals in legal-archive.ts, TERMS_V3_SUPERSEDED_BY and
 * TERMS_V2_SUPERSEDED_BY, since the re-uses.)
 */
export const LEGAL_AMENDMENT: LegalAmendment = {
  published: '2026-11-29',
  inForce: '2026-11-29',
  // ⛔ OWNER, 2026-11-29 (asked when the removal of the eno.forum paragraph should take effect): "Immediately (Recommended)"
  // — in force on the deploy day, no notice window, no announcement; the 2026-10-01, 2026-10-07 and 2026-11-25 precedents.
  // The deploy runs with LEGAL_AMENDMENT_IMMEDIATE=2026-11-29. Scoped to THIS amendment — do not copy it forward.
  immediate: true,
}

/**
 * THE QUY CHẾ'S NEWEST AMENDMENT — VERSION 14 SINCE 2026-12-08 (the last ⛔ below). The record was first written for
 * THE QUY CHẾ'S VERSION 4 — a Quy chế-only amendment of Article 14: the home page shows only listings dealt on the
 * platform. Its default feed, its Outstanding businesses and per-category rails, and the For You rail wherever it
 * appears leave out listings whose button takes the user to another website (Article 3's linked listings and partner bookings) (src/lib/in-app-listing.ts —
 * owner, 2026-10-28: "rearrange the home page of eno.vn so no product with link shows there"); the change list is
 * Article 17's newest entry. The Terms stay at their version 3 and LEGAL_AMENDMENT keeps its dates: nothing else was
 * amended. Version 3 (05/10/2026) is archived at /regulations/v3; its dates are literals in legal-archive.ts
 * (V2_SUPERSEDED_BY) since this record was re-used.
 *
 * /legal/ranking's "Last updated" (RANKING_DISCLOSURE_UPDATED) was tied to `published` here for version 4 — the page changed
 * in the same deploy (its #home section). It was a literal (2026-10-29) from version 5, which did not change that page, and
 * versions 6 and 7 did not either. ⛔ It is tied here AGAIN for version 8, whose deploy changes that page ("Ads and
 * commission", the opening line), for version 9, which corrects the same section the same day, and for version 10, which
 * corrects it again the same day (Google's ads in the apps), and for version 11, which corrects it once more (the feeds'
 * native ad placements): one date to set. A literal (2026-11-30) while version 12, which did not change that page, held this
 * record. ⛔ It is tied here ONCE MORE for version 13, whose deploy changes "Ads and commission"; legal-copy.test.tsx holds the
 * tie only while REGULATIONS_VERSION is '13'. A literal (2026-12-03) since version 14, which does not change that page, holds
 * this record.
 *
 * ⛔ IMMEDIATE — THE OWNER'S DECISION (2026-10-28, AskUserQuestion: "The marketplace rules (Quy chế, Article 14)
 * currently say no home-page listing is hidden … When should it take effect?" → "Immediately (Recommended)" — in force
 * the day it is deployed, no notice banner, the 5 Oct and 15 Oct precedents). In force the day it is published, no
 * notice window, no strip, no bell notice. Scoped to THIS amendment — do not copy the flag forward.
 * ⛔ FROM 2026-11-03 THIS RECORD WAS VERSION 5 (partner services and their fees, eno.vn only; immediate, owner, 2026-11-03: "all
 * take effect once we deploy no warning"). Version 4's real dates, 29/10/2026, are literals in legal-archive.ts (V3_SUPERSEDED_BY),
 * and version 5's, 03/11/2026, too (V4_SUPERSEDED_BY) since the re-use below.
 * ⛔ FROM 2026-11-25 THIS RECORD WAS VERSION 6 — Article 7 lost the free availability check (a signed-in user could ask the
 * operator to check whether up to 5 rentals were still available; the feature was removed in b6750b930), on BOTH editions —
 * its Article 17 entry (CHANGES_V6) says so; version 5 is archived at /regulations/v5. Immediate, owner, 2026-11-25: "update
 * legal pages no need to warn users". Version 6's real dates, 25/11/2026, are literals in legal-archive.ts (V5_SUPERSEDED_BY)
 * since the re-use below.
 * ⛔ FROM 2026-11-29 THIS RECORD WAS VERSION 7 — Article 2 loses its last paragraph, AFFILIATION (site-legal.ts: eno.vn and
 * eno.forum as related websites in the same brand family, each answering only for its own domain, a licensed partner as the
 * provider of record), on BOTH editions — its Article 17 entry (CHANGES_V7) says so, naming no domain; version 6 is archived
 * at /regulations/v6. Owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our
 * internal tool reach app". It ships in the same deploy as the Terms' version 5, so it carries LEGAL_AMENDMENT's own dates.
 * Immediate, owner, 2026-11-29, asked: "Immediately (Recommended)". Version 7's real dates, 29/11/2026, are literals in
 * legal-archive.ts (V6_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-11-30 THIS RECORD IS VERSION 8 — a Quy chế-only amendment of Article 14, on BOTH editions: Google AdSense
 * display ads (owner, 2026-11-29: "best integrated into product feed like our ads", "also in most clicked pages inline ad
 * not annoying one", "you can put in all pages actually to future proof") — paid display advertising run through Google
 * AdSense, separate from the ranking of listings: one labelled row after every 12 cards of the home, category and search
 * grids, one inline slot of public content pages, never on the legal pages, account pages or
 * storefronts, web only; not listings, never ranked among them, no effect on their order; eno blocks categories and
 * advertisers, reviews ads, and removes or blocks one within 24 hours of a valid report (the amended Advertising Law, Art.
 * 23 — legal-basis.ts ADVERTISING_LAW). ⛔ CONSENT ONLY — the owner's decision, asked: "Only with Advertising consent
 * (Recommended)": Google's code loads only for Advertising switched on under the notice that names AdSense
 * (src/lib/adsense.ts ADSENSE_COPY_VERSION); everyone else gets eno's own panel and no request to Google. The same
 * paragraph's old sentence "no display position is currently sold" is corrected to what eno's own ads are (sold, labelled,
 * at /advertising-policy, no effect on any listing's score). Its Article 17 entry (CHANGES_V8) lists both edits; version 7 is
 * archived at /regulations/v7. The Terms do not change: LEGAL_AMENDMENT keeps 29/11/2026. /privacy (Google AdSense under
 * Advertising) moves with it on its own date, PRIVACY_TEXT_PUBLISHED; /legal/ranking on this record's (above).
 * Immediate, owner, 2026-11-29, asked: "Immediate, same as today (Recommended)". Version 8 shipped and took effect on
 * 30/11/2026 (f328801a1); those dates are literals in legal-archive.ts (V7_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-11-30 — THE SAME DAY — THIS RECORD IS VERSION 9, a Quy chế-only amendment of Article 14 again, on BOTH
 * editions: Google's ads are shown to EVERY visitor of the website (owner, 2026-11-30: "no need to ask just serve
 * everyone"), in the same fixed, labelled places; Advertising switched on under the notice that names them lets Google
 * personalise them, and everyone else gets non-personalised ads (src/lib/adsense.ts, src/lib/consent.ts). Its Article 17
 * entry (CHANGES_V9) says so; version 8 is archived at /regulations/v8. The Terms do not change. /privacy (its text,
 * re-fingerprinted under the same PRIVACY_TEXT_PUBLISHED) and /legal/ranking move with it.
 * ⛔ IMMEDIATE, LIKE VERSION 8 (the owner's decision applies to this correction of it: "no need to ask just serve
 * everyone" — serve now). Version 9 shipped and took effect on 30/11/2026; those dates are literals in legal-archive.ts
 * (V8_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-11-30 — THE SAME DAY AGAIN — THIS RECORD IS VERSION 10, a Quy chế-only amendment of Article 14, on BOTH
 * editions: from iOS app version 1.4 and Android app version 1.0.6 the eno apps show Google's ads too, in the same fixed,
 * labelled places as the website, through Google's Mobile Ads SDK built into the app (Google's WebView API for Ads —
 * src/lib/adsense.ts appShowsAds, the native shells), ALWAYS non-personalised (the apps force Advertising off —
 * src/lib/consent.ts isNativeContext — and the iPhone app never shows Apple's tracking prompt); Article 14 says what Google
 * receives there, device identifiers included. Its Article 17 entry (CHANGES_V10) says so; version 9 is archived at
 * /regulations/v9. The Terms do not change. /privacy (re-fingerprinted under the same PRIVACY_TEXT_PUBLISHED),
 * /legal/ranking and /advertising-policy move with it.
 * ⛔ IMMEDIATE — THE OWNER'S DECISION (2026-11-30, asked when the legal texts take effect: "Immediate"; then "submit both and
 * release upon approval"): it must be live BEFORE either store approves the new app versions, so it ships now, worded by
 * app version — true before those versions are released (no app shows Google's ads) and after. Version 10 took effect on
 * 30/11/2026; those dates are literals in legal-archive.ts (V9_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-11-30 — THE SAME DAY ONCE MORE — THIS RECORD IS VERSION 11, a Quy chế-only amendment of Article 14's places
 * paragraph, on BOTH editions (owner, 2026-11-30: "adsense study it well for maximum profitability and least annoyingness …
 * in feed ad where user scrolls ads look like normal product in grid view adapt ads for each view type and no more than 1 ad
 * per 10 products scrolled" → "a 2-card-wide native ad card"): the feeds carry Google's in-feed (native) units —
 * src/lib/adsense.ts feedNativeLayout / listAdAfter, listings-explorer.tsx: in the grid the full-width row after page one,
 * then from page three an ad card two listing cards wide (the whole row on a phone) opening each block of ten listings, so
 * at least ten listings separate two ads; in the list a row after every ten; none in the map or video views; Google may fill
 * a native place with a native or a display ad. Its Article 17 entry (CHANGES_V11) says so; version 10 is archived at
 * /regulations/v10. The Terms do not change; /privacy (re-fingerprinted under the same PRIVACY_TEXT_PUBLISHED: the ad request
 * now waits for the ad's place to come near the screen), /legal/ranking and /advertising-policy move with it.
 * ⛔ IMMEDIATE, LIKE VERSIONS 8 TO 10 — so instructed for this ad round (2026-11-30); no separate owner answer on THIS
 * amendment's timing is quoted here — confirm it before the deploy. Scoped to version 11 — do not copy the flag forward.
 * ⛔ A SAME-DAY SUCCESSOR IS INVISIBLE TO THE DEPLOY GATE. The gate compares this record's dates and flag with the deployed
 * commit's; versions 8 to 10 already carried exactly these ('2026-11-30', immediate), so the gate reports version 11 "already
 * live" and passes on ANY day, with no ack — and so does PRIVACY_TEXT_PUBLISHED. If version 11 ships on any day but
 * 30/11/2026 (Vietnam), the deployer must re-date this record (both dates) and PRIVACY_TEXT_PUBLISHED to that day BY HAND,
 * in the commit that ships it, and run the deploy with LEGAL_AMENDMENT_IMMEDIATE=<that day> — nothing else will catch it.
 * Version 11 took effect on 30/11/2026; those dates are literals in legal-archive.ts (V10_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-12-02 THIS RECORD IS VERSION 12, a Quy chế-only amendment of Articles 4 and 13, on BOTH editions (owner,
 * 2026-12-02: "make it a year only info no photos"): removed listings' information is kept one year, as text; photos and
 * videos go by then; transaction and other records at least three years; open cases until settled. CHANGES_V12 says so;
 * version 11 is archived at /regulations/v11. The Terms and /legal/ranking do not change (RANKING_DISCLOSURE_UPDATED is a
 * literal now); /privacy ("How long we keep your data") moves with it, under PRIVACY_TEXT_PUBLISHED.
 * ⛔ IMMEDIATE — THE OWNER'S DECISION (2026-12-02, asked "5 days' notice, or the same day?": "3 same day", and "ok" to the
 * wording). Scoped to version 12 — do not copy the flag forward. Version 12 took effect on 02/12/2026; those dates are literals in
 * legal-archive.ts (V11_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-12-03 THIS RECORD IS VERSION 13, a Quy chế-only amendment of Article 14, on BOTH editions (owner, 2026-12-03: "also
 * double the frequency of adds and make the remove ads button that will pop out nicely primary goal is to make users to add us to
 * google preference", "look for more creative places to place ads", "both on mobile and desktop apps also if user clicks button
 * and goes back without signing in to google to prefer or is not in the list put ads back on for that user"): in the grid an ad
 * card after each block of six listings from page two (a whole row on phones and tablets, two cards wide on a wide screen), in
 * the list a row after every six, and more places on the public content pages (src/lib/adsense.ts feedNativeLayout /
 * listAdAfter, seo-article.tsx and the pages the paragraph lists); and the “Remove ads” button, which turns Google's ads off
 * only when Google confirms the site is in the reader's Google favorites (src/lib/preferred-source.ts). CHANGES_V13 says so;
 * version 12 is archived at /regulations/v12. The Terms do not change; /privacy (under PRIVACY_TEXT_PUBLISHED, the same day),
 * /legal/ranking (dated by this record again) and /advertising-policy move with it.
 * ⛔ IMMEDIATE, LIKE VERSIONS 8 TO 12 (owner, 2026-12-03, asked whether it may start that day without the 5 days' notice: "1 yes").
 * Scoped to version 13 — do not copy the flag forward. Version 13 took effect on 03/12/2026; those dates are literals in
 * legal-archive.ts (V12_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2026-12-08 THIS RECORD IS VERSION 14, a Quy chế-only amendment of Articles 6 and 7, on BOTH editions (owner,
 * 2026-12-08: "both go now"): who may review a seller, and when. In the chat the buyer may ask the seller to confirm that a
 * purchase, rental, lesson or service took place, and once the seller confirms the buyer may review them; a purchase's review
 * reads "Verified buyer" and counts toward the trust score, a rental's, lesson's or service's reads "Confirmed …" and does not
 * (src/lib/service-deal.ts DEAL_KINDS 'purchase', POST /api/conversations/[id]/deal {action:'request'}). Where no transaction
 * is recorded, the buyer may rate how the seller dealt with them in a conversation — the seller's first reply there at least 3
 * days old, the buyer's account at least 7 days old or phone-verified, no sale to them, accepted offer, request or
 * confirmation in that conversation, and no "No" from them — a review labelled "Chatted with this seller" that counts in the
 * shown rating and count, never toward the trust score, and is the conversation's one review (src/lib/chat-review.ts
 * mayReviewChat). CHANGES_V14 says so; version 13 is archived at /regulations/v13. The Terms, /privacy and /legal/ranking do
 * not change (RANKING_DISCLOSURE_UPDATED is a literal again).
 * ⛔ IMMEDIATE, LIKE VERSIONS 8 TO 13 — THE OWNER'S DECISION (2026-12-09, asked "immediately, or after the 5 days' notice our
 * rules promise?": "a", immediately). Scoped to version 14 — do not copy the flag forward. The gate sees this one: it ships
 * on 2026-12-09 ICT with LEGAL_AMENDMENT_IMMEDIATE=2026-12-09, or it is re-dated (both dates here, and CHAT_REVIEW.IN_FORCE)
 * to the day it ships.
 * Version 14 took effect on 09/12/2026; those dates are literals in legal-archive.ts (V13_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2027-01-01 THIS RECORD IS VERSION 15, a Quy chế-only amendment of Article 14, on BOTH editions (owner, 2027-01-01: "now
 * double the amount of ads everywhere so we can promote add to google favorites button"): in the grid a full-width ad row after
 * each block of four listings from page two, in the list a row after every four, and about twice the places on the content pages.
 * CHANGES_V15 says so; version 14 is archived at /regulations/v14. The Terms and /privacy do not change; /legal/ranking and
 * /advertising-policy move with it.
 * It was IMMEDIATE by the owner's decision (2027-01-01, asked whether it takes effect the same day without the 5 days' notice: "yes");
 * its dates, 01/01/2027, are literals in legal-archive.ts (V14_SUPERSEDED_BY) since the re-use below.
 * ⛔ SINCE 2027-01-01, THE SAME DAY, THIS RECORD IS VERSION 16, a Quy chế-only amendment of Article 14, on BOTH editions (owner,
 * 2027-01-01, a screenshot of two ads one paragraph apart: "why ads are not placed nicely why 1 after another … not too annoying but best
 * practices as many as possible"): in the grid an ad row after six listings on a phone and after twelve on a wider screen, in the list
 * after eight, and two at most on a listing and a price page. CHANGES_V16 says so; version 15 is archived at /regulations/v15. The Terms
 * and /privacy do not change; /legal/ranking and /advertising-policy move with it.
 * ⛔ IMMEDIATE, like versions 8 to 15 — THE OWNER'S DECISION (2027-01-01, asked about releasing version 16 the same day without the 5 days'
 * notice: "now no need for notice"). Scoped to version 16 — do not
 * copy the flag forward. It ships on 2027-01-01 ICT with LEGAL_AMENDMENT_IMMEDIATE=2027-01-01, or both dates here and
 * RANKING_DISCLOSURE_UPDATED are re-dated to the day it ships, with what repeats the day: rust compliance_legal_amendment.rs, the
 * contract (scripts/contract/export.ts), the four Rust fixtures that print it, and the tests of this record and its gate.
 */
export const REGULATIONS_AMENDMENT: LegalAmendment = {
  published: '2027-01-01',
  inForce: '2027-01-01',
  // ⛔ VERSION 16 (owner, 2027-01-01: "why ads are not placed nicely why 1 after another"): no notice window, no announcement. Scoped to THIS
  // amendment — do not copy it forward.
  immediate: true,
}

/**
 * /prohibited's OWN AMENDMENT (owner, 2026-10-14: "eno.vn's /prohibited gets the same visa rules (dated amendment,
 * 5-day notice)"): the six visa & immigration listing rules join eno.vn's /prohibited, in curated Vietnamese on both
 * editions, and eno.forum's note about eno.vn is corrected. /prohibited is an inseparable part of the Quy chế
 * (Articles 9 and 16), so this is a Quy chế amendment in Article 15's sense: it is LOGGED in Article 17 with these
 * dates (eno.vn's /regulations — codex + opus, plan review), but it is NOT a new Quy chế version (Articles 1–16 are
 * unchanged, REGULATIONS_VERSION stays). It moves neither LEGAL_AMENDMENT (the Terms' runtime switch) nor
 * REGULATIONS_AMENDMENT.
 * Read by /prohibited ("Last updated" on both editions; eno.vn's dated line in #visa-services), eno.vn's Article 17
 * entry for it on /regulations (Article 15 dates every amendment there — codex + opus, plan review), the strip
 * (tos-change-notice.tsx, eno.vn only) and the bell (legal-amendment-notice.ts PROHIBITED_NOTICE*,
 * scripts/notify-legal-amendment.ts --record=prohibited). Held by infra/vn-node/legal-amendment-gate.sh.
 *
 * ⛔ IMMEDIATE — THE OWNER'S DECISION (2026-10-15, the day it went live with a window to 21/10: "also remove this warning
 * … apply from now no need for warning"): in force on its publication day — no notice window, no strip, no bell; the
 * 2026-10-01 and 2026-10-07 precedents. Scoped to THIS amendment. The deploy that ships it runs with
 * LEGAL_AMENDMENT_IMMEDIATE=2026-10-15 (infra/vn-node/legal-amendment-gate.sh); a deploy on a later day must re-date
 * BOTH dates to its own day first, as the gate says. (It first shipped windowed: published 15/10, in force 21/10.)
 * ⛔ BEFORE THIS RECORD IS RE-USED for a later /prohibited amendment, type its two dates into
 * src/app/[lang]/prohibited/page.tsx and the Article 17 entry in src/app/[lang]/regulations/page.tsx as literals,
 * or both print the next amendment's dates for this one's rules.
 * ⛔ AND VIETKITE'S LICENCE GRANDFATHER ENDS ON THIS `inForce` (owner, 2026-10-14): LICENCE_GRANDFATHER.until in
 * src/lib/licence-stamp.ts is the same date, and the daily licence sweep pulls VietKite's unapproved e-Visa listings at
 * 00:00 ICT that day. licence-stamp.test.ts holds the two equal only until that date passes (then it skips), so a
 * re-date on the deploy day must move BOTH, in the same commit. (Moot since LICENCE_WHITELIST exempts VietKite's e-Visa
 * rows — 2026-10-15; the immediate re-date ended the grandfather the day it was published.)
 */
export const PROHIBITED_AMENDMENT: LegalAmendment = {
  published: '2026-10-15',
  inForce: '2026-10-15',
  immediate: true,
}

/** The advance notice the texts promise (Quy chế Art 15, Terms "Changes"). */
export const MIN_NOTICE_DAYS = 5

const MONTHS_EN = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']

function parts(iso: string): [number, number, number] {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso)
  if (!m) throw new Error(`legal-amendment: not an ISO date: ${iso}`)
  return [Number(m[1]), Number(m[2]), Number(m[3])]
}

/** 2026-10-07 → "07/10/2026" — the Vietnamese legal form. */
export function dateVi(iso: string): string {
  const [y, mo, d] = parts(iso)
  return `${String(d).padStart(2, '0')}/${String(mo).padStart(2, '0')}/${y}`
}

/** 2026-10-07 → "7 October 2026". */
export function dateEn(iso: string): string {
  const [y, mo, d] = parts(iso)
  return `${d} ${MONTHS_EN[mo - 1]} ${y}`
}

/** Both dates of an amendment in both printed forms. */
export function amendedDates(a: LegalAmendment) {
  return {
    publishedVi: dateVi(a.published),
    publishedEn: dateEn(a.published),
    inForceVi: dateVi(a.inForce),
    inForceEn: dateEn(a.inForce),
  } as const
}

export const AMENDED = amendedDates(LEGAL_AMENDMENT)

/** REGULATIONS_AMENDMENT's dates in both printed forms — what /regulations' META and newest Article 17 entry print. */
export const REGULATIONS_AMENDED = amendedDates(REGULATIONS_AMENDMENT)

/** PROHIBITED_AMENDMENT's dates in both printed forms — what /prohibited, the strip and the bell print. */
export const PROHIBITED_AMENDED = amendedDates(PROHIBITED_AMENDMENT)

/** Days from one ISO date to another (UTC calendar arithmetic — both are plain dates). */
export const daysBetween = (from: string, to: string) => {
  const [y1, m1, d1] = parts(from)
  const [y2, m2, d2] = parts(to)
  return (Date.UTC(y2, m2 - 1, d2) - Date.UTC(y1, m1 - 1, d1)) / 86_400_000
}

/**
 * Why an amendment's dates are not acceptable, or null. The rule legal-amendment.test.ts and the deploy
 * gate (legal-amendment-gate.sh) both hold: by default at least MIN_NOTICE_DAYS clear days between
 * publication and the in-force date (publication day not counted → inForce ≥ published + 6); with
 * `immediate`, the two dates must be EQUAL — equal dates are allowed only then.
 */
export function amendmentDatesProblem(a: LegalAmendment): string | null {
  const gap = daysBetween(a.published, a.inForce)
  if (a.immediate) {
    return gap === 0 ? null : `an immediate amendment is in force on its publication day: inForce ${a.inForce} must equal published ${a.published}`
  }
  return gap >= MIN_NOTICE_DAYS + 1
    ? null
    : `in force ${a.inForce} is only ${gap} day(s) after publication ${a.published}; at least ${MIN_NOTICE_DAYS + 1} are needed for ${MIN_NOTICE_DAYS} clear days' notice (or an owner-decided immediate: true with equal dates)`
}

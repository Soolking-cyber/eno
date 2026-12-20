// The person under every guide a person approved (owner, 2026-11-26: "under each blog content write author — English version Shanazar
// Babakulyyev COO and image for authority, and Lap Nguyen CEO for the Vietnamese version, with images from the partner page"),
// then, told partner.eno.vn names Lập's role "Marketing Executive": "use marketing executive then".
//
// ⛔ A REVIEWER, NEVER THE AUTHOR (owner, 2026-12-21, Google guidelines audit). The guides are drafted with AI; a person approves the
// text in eno Reach — Shanazar the English guides, Lập the Vietnamese ones (the owner confirmed Lập reviews them). Google: "avoid using deceptive authorship information", and an AI-drafted text under
// "Written by <person>" is that. So the page says "Reviewed and approved by", the Article's JSON-LD `author` is the eno.vn
// Organization and this person is the WebPage's `reviewedBy` (seo-article.tsx). ⛔ Never AI (or Claude) as an author either.
// ⛔ AND ONLY WHERE A CURRENT APPROVAL OF THAT VERSION IS ON RECORD (seo-article.tsx `approved`): a guide nobody approved (the phone
// guides' ledger records no review — src/lib/phone-guide-reviews.ts), one changed since, and every machine translation name no one.
//
// ⛔ CHOSEN BY THE ARTICLE'S LANGUAGE (`ArticleContent.lang`), NEVER THE VISITOR'S — like the rest of the article's chrome
// (seo-article.tsx DATE_LINE): an English guide is approved by Shanazar for every reader, a Vietnamese one by Lập.
// The photos are the team cards of partner.eno.vn (eno's own partner page), cropped square to 256 px; the titles are that page's, in
// the article's language: "COO" (the owner's word for its "Chief Operating Officer"), "Chuyên viên Marketing" (its Vietnamese for
// "Marketing Executive"). The Vietnamese byline writes his name the Vietnamese way, as eno's legal pages do ("Nguyễn Quốc Lập").
// ⚠️ [en, vi] keys are LISTING-STYLE article text, not interface copy: plain constants, never tr() (the article's language). A folder
// copy (a machine translation) never shows a reviewer.

export type ArticleReviewer = {
  name: string
  /** schema.org Person.jobTitle, and the line under the name — in the article's language. */
  jobTitle: string
  /** Public path of the square photo. */
  image: string
  /** The small label above the name, in the article's language. */
  label: string
  /**
   * The reviewer's public LinkedIn profile (owner, 2026-11-27: "attach linkedin profiles to content author"): the byline's name
   * links to it, and the JSON-LD Person carries it as `url` and `sameAs`, so a search engine can tie the byline to a real person.
   */
  profile: string
}

export const ARTICLE_REVIEWERS: Readonly<Record<'en' | 'vi', ArticleReviewer>> = {
  en: { name: 'Shanazar Babakulyyev', jobTitle: 'COO', image: '/team/shanazar-babakulyyev.webp', label: 'Reviewed and approved by', profile: 'https://www.linkedin.com/in/babakulyyev-shanazar-8068b1188/' },
  vi: { name: 'Nguyễn Quốc Lập', jobTitle: 'Chuyên viên Marketing', image: '/team/nguyen-quoc-lap.webp', label: 'Kiểm tra và duyệt bài', profile: 'https://www.linkedin.com/in/lap-nguyen-233219265/' },
}

/**
 * ⛔ A PERSON IS NAMED ONLY WHERE THAT PERSON'S APPROVAL IS ON RECORD (gate 2026-12-21). eno Reach records who pressed Approve, and
 * every approval so far, English and Vietnamese alike, was made from the owner's account (Shanazar). The owner wants Lập to review
 * the Vietnamese guides, but until Reach records Lập's own approvals and the carry brings that name here, a Vietnamese guide names
 * the eno.vn team (the JSON-LD `reviewedBy` is the Organization), never Lập. Turn this on only together with that record.
 */
export const VI_REVIEWER_RECORDED = false

/** The person who approved a guide's text in `lang`, or null when no person's approval of it is on record. */
export function reviewerFor(lang: 'en' | 'vi'): ArticleReviewer | null {
  if (lang === 'vi' && !VI_REVIEWER_RECORDED) return null
  return ARTICLE_REVIEWERS[lang]
}

/**
 * "How we make guides" (src/app/[lang]/how-we-make-guides): the page every guide's "Drafted with AI" line links, in the article's
 * language (a folder copy: the English) — the
 * plain path negotiates and `/vi` + it is the Vietnamese twin (src/lib/lang-pinned.ts VI_TWIN_FAMILIES), as /hcmc-rent-index.
 */
export const HOW_WE_MAKE_GUIDES = { en: '/how-we-make-guides', vi: '/vi/how-we-make-guides' } as const

/** The JSON-LD reviewer: a Person who works for the site's Organization node (by `@id` on the marketplace). */
export function reviewerPersonLd(a: ArticleReviewer, origin: string, siteName: string, orgRef: { '@id'?: string }) {
  return {
    '@type': 'Person',
    name: a.name,
    jobTitle: a.jobTitle,
    image: `${origin}${a.image}`,
    url: a.profile,
    sameAs: [a.profile],
    worksFor: { '@type': 'Organization', ...orgRef, name: siteName, url: origin },
  }
}

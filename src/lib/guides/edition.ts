/**
 * ⛔ THE EDITION RULE, AT BUILD TIME. eno.vn is a licensed marketplace and may not mention entry or stay documents. For the Teach library a test enforces it; these guides are written by a
 * machine and carried over in bulk, so a broken one must not reach a build at all: content.ts refuses it. This is src/test/edition-words.ts EDITION_BANNED (which pulls in TypeScript and cannot be
 * imported at run time); guides.test.ts fails if the two differ.
 *
 * Exactly that rule, and no wider: one hit fails every deploy, so a word list that can catch "hành vi sa thải" does not belong here. The wider, fuzzier list is where a false match only costs a
 * rewrite: the writer's own check in eno Reach (app/api/_content.ts checkGuide). After that a person reads every guide before it is approved.
 *
 * "Temporary residence" and "tạm trú" may be said since 2026-12-25 (owner): registering a tenant with the police is a tenancy matter. The card ("residence card", TRC, "thẻ tạm trú"), a permit and an
 * extension ("gia hạn tạm trú"; renewing the registration is "gia hạn đăng ký tạm trú") are not.
 */
export const GUIDE_BANNED = /\bvisas?\b|\be-?visas?\b|evisa|thị\s+thực|itinerar|paypal|residence\s+card|residence\s+permit|\bTRCs?\b|immigration|nhập\s+cảnh|(?:thẻ|giấy\s+phép|gia\s+hạn)\s+tạm\s+trú|overstay|border\s+run|entry\s+permit|exit\s+permit|extend\s+your\s+stay|extend(?:ing)?\s+(?:your\s+|a\s+|the\s+)?temporary\s+residence|temporary\s+residence\s+extension|sponsorship\s+letter/i

/** What a reader sees: bold markers and a link's address vanish on the page, so **vi**sa and Pay[Pal](/x) both print the word. So do characters nobody sees. */
const visible = (s: string) => s.replace(/\p{Cf}/gu, '').replace(/\*\*/g, '').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')

/**
 * ⛔ ONE GUIDE'S EXCEPTION, AND ONLY THESE PHRASES (owner, 2026-12-09: "exception for it", choosing "Name + TRC", told that the rule above exists because eno.vn is a licensed
 * marketplace and may not mention entry or stay documents). A partner's guide may name the partner and its shop address, and the temporary residence card the guide is about:
 * these phrases are blanked before GUIDE_BANNED reads the text, in every form bannedWordIn reads, and nothing else is. Everything else stays banned inside the guide too: visa,
 * e-visa and "evisa" alone (evisa.gov.vn), thị thực, immigration, nhập cảnh, residence permit,
 * PayPal and the rest. Keyed by the guide's English slug: the guide, its address, its language-folder translations (article-text.test.ts) and a Vietnamese twin paired with it
 * (content.ts editionSlug). The same table as eno Reach's. Every other guide, page and tool reads GUIDE_BANNED unchanged.
 */
export const GUIDE_EXCEPTIONS: ReadonlyMap<string, readonly RegExp[]> = new Map([
  [
    'evisa-saigon-work-permit-and-trc-ho-chi-minh-city',
    [
      // ⛔ NO LOOKBEHIND in these (the marketplace build's chunk-lookbehind-guard: Safari 16.0–16.3 cannot parse one). What a phrase needs before it is its group 1,
      // which blankException keeps; only the rest is blanked.
      // The partner's name as two words, said in a sentence: on one line, between the start, a space, an opening mark or a letter of a script written without spaces (a translation's
      // 「Evisa Saigon」は) and the end, a space, closing marks or dashes, 's, its own shop link or such a letter. Anything else around it (a dot, @, :, -, /, an invisible
      // character, or a dot after a space) is an address or a handle, and the text as written keeps "evisa" and is refused. A list of what may stand there, not of what may not (review, 2026-12-09).
      /(^|[\s[(*_~`"'“‘«»„‚¿¡「『【\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}\p{sc=Thai}\p{sc=Lao}\p{sc=Khmer}\p{sc=Myanmar}])evisa[ \t]+saigon(?=(?:['’]s)?(?:\]\(\/evisasaigon\/?\))?(?:[)\]*_`"'”’“»«‹›,;:!?…—–」』】、。.]*(?:\s|$|[—–])|[)\]*_`"'”’“»«‹›,;:!?…—–」』】、。]*[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}\p{sc=Thai}\p{sc=Lao}\p{sc=Khmer}\p{sc=Myanmar}](?![\p{L}\p{N}\p{M}\p{DI}_-]{0,12}(?:[.@:/]|\[\.\])[\s\p{DI}]*[\p{L}\p{N}])))(?![)\]*_`"'”’“»«‹›,;:!?…—–」』】、。.]*[\s\p{DI}]+[.@。])/gimu,
      /^([a-z0-9-]*?)evisa-saigon(?=[a-z0-9-]*$)/gimu, // a line that is nothing but a slug (lowercase, digits, hyphens): its own, or a Vietnamese twin's
      /(\])\(\/evisasaigon\/?\)/giu, // its shop on eno.vn, only as a link's own target: [Evisa Saigon](/evisasaigon)
      /\bTRCs?\b/giu,
      /\btemporary\s+residence\s+cards?\b/giu,
      /(permanent\s+residence\s+cards?)|\bresidence\s+cards?\b/giu, // a temporary one only: "permanent residence card" is kept whole, so it is refused
      /thẻ\s+tạm\s+trú/giu, // Vietnamese for a TRC; the text is NFC by then
    ],
  ],
])

/** This text with the phrases its guide's exception allows blanked (a space each, so no two words join into a new one); any other slug's text comes back as it was. */
export function blankException(text: string, slug?: string): string {
  const allowed = slug === undefined ? undefined : GUIDE_EXCEPTIONS.get(slug)
  // Group 1, where a phrase has one, is kept: what stands before it, or a match that must stay refused (see GUIDE_EXCEPTIONS).
  // replace() hands a pattern with no group the match's offset next, a number: only a string there is a kept group.
  if (!allowed) return text
  // Read with compatibility forms folded (．＠ → .@), for the guide with an exception alone. A bidi override can draw text in another order than it is stored,
  // so a text that holds one gets no exception: every word is read as written. Invisible characters stay, and the name's own rule sees through them.
  const seen = text.normalize('NFKC')
  return /[\u202A-\u202E\u2066-\u2069]/u.test(seen) ? seen : allowed.reduce((t, re) => t.replace(re, (...a: unknown[]) => `${typeof a[1] === 'string' ? a[1] : ''} `), seen)
}

/**
 * The first banned word anywhere in this value, one string at a time (serialised JSON turns a newline into "\\n", which hides the word after it): as printed and as written, which holds the
 * addresses, each with its hyphens read as the spaces they stand for. `slug` is the guide the value belongs to, whose exception (GUIDE_EXCEPTIONS) is blanked from each of those forms first.
 */
export function bannedWordIn(value: unknown, slug?: string): string | null {
  if (typeof value === 'string') {
    const raw = value.normalize('NFC')
    for (const text of [visible(raw), raw]) {
      for (const form of [text, text.replace(/[-_]+/g, ' ')]) {
        const hit = blankException(form, slug).match(GUIDE_BANNED)
        if (hit) return hit[0]
      }
    }
    return null
  }
  if (Array.isArray(value)) {
    for (const v of value) {
      const word = bannedWordIn(v, slug)
      if (word) return word
    }
    return null
  }
  return value && typeof value === 'object' ? bannedWordIn(Object.values(value), slug) : null
}

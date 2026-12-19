/**
 * `<link rel="alternate" type="text/markdown" href="/<page>.md">` for a page with a markdown copy (src/app/md/twin/route.ts),
 * spread into its metadata's `alternates` — so an assistant that looks for a lighter version of the page finds it.
 * ⛔ GUIDES AND DATA PAGES ONLY (owner, 2026-12-20, ~/eno-plans/ai-crawler-markdown-2026-12-19.md step 3). Listings and shops
 * have copies too, but are announced only after the crawler log shows what the first two weeks did.
 * ⛔ ONLY ON THE PAGE AT THE PLAIN ADDRESS: a `/vi/…` or language-folder render has no copy of its own (its `.md` answers 404).
 */
export const markdownCopy = (path: string) => ({ types: { 'text/markdown': `${path}.md` } })

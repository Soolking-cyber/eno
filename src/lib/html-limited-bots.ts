/**
 * CRAWLERS THAT GET THE TITLE, DESCRIPTION AND CANONICAL INSIDE <head>, ALWAYS (audit A22, 2026-12-15).
 *
 * On a page rendered per request (help answers, the rent tools, shop pages) Next sends the page before `generateMetadata` is ready and
 * puts the tags in the BODY, where a browser's script moves them up. A crawler that runs no script finds no title and no canonical. Next
 * waits only for the crawlers it knows, and that list has Bing but no AI crawler. It is a race with the database: live, 1 of 30 reads
 * (ClaudeBot, /fr/help/…); locally with a slowed database, 1 of 11 (GPTBot); Bingbot never.
 * ⚠️ `htmlLimitedBots` REPLACES Next's list, so NEXT_DEFAULT below is a copy of it; html-limited-bots.test.ts fails when Next's changes.
 * (Next 16.5 dropped the `+` after `[\w-]` in its two Google patterns: unanchored, they match the same user agents, 2026-12-20.)
 * People are not in it: their page still starts at once. Googlebot runs scripts, and is here so its first read does not need them.
 */
const NEXT_DEFAULT = '[\\w-]-Google|Google-[\\w-]|Chrome-Lighthouse|Slurp|DuckDuckBot|baiduspider|yandex|sogou|bitlybot|tumblr|vkShare|quora link preview|redditbot|ia_archiver|Bingbot|BingPreview|applebot|facebookexternalhit|facebookcatalog|Twitterbot|LinkedInBot|Slackbot|Discordbot|WhatsApp|SkypeUriPreview|Yeti|googleweblight'
const OURS = ['Googlebot', 'GPTBot', 'OAI-SearchBot', 'ChatGPT-User', 'ClaudeBot', 'Claude-SearchBot', 'Claude-User', 'PerplexityBot', 'Perplexity-User', 'meta-externalagent', 'meta-externalfetcher', 'MistralAI-User', 'DuckAssistBot', 'Amazonbot', 'Bytespider', 'CCBot', 'ExaSearchBot', 'YouBot', 'PetalBot', 'coccocbot', 'SeznamBot']

export const HTML_LIMITED_BOTS = new RegExp([NEXT_DEFAULT, ...OURS].join('|'), 'i')

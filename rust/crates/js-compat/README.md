# js-compat

The answers the TypeScript server gives today, in Rust, so a route can move without its output changing.

The reference is the live image's own Bun (1.5.0, ICU 79.1, Unicode 18, UTC), read by digest from the Dockerfile. A Mac's Bun is not a reference: it
links Apple's ICU and prints two of the 55 functions differently ("5 Sep" for "5 Sept", "ngày 9 tháng 9, 2001" for "9 tháng 9 2001").

| Command | What it does |
|---|---|
| `cargo test -p js-compat` | the committed sample, `fixtures/*.jsonl` |
| `scripts/fixtures/js-compat/record.sh` | writes that sample again (needs Docker) |
| `scripts/fixtures/js-compat/record.sh --check` | fails if the runtime no longer answers as the sample says: run it on every Bun change |
| `scripts/fixtures/js-compat/record.sh --full` | 100,000 generated inputs per function into `rust/target/js-compat-full` |
| `JS_COMPAT_FIXTURES=$PWD/target/js-compat-full cargo test --release -p js-compat -- --nocapture` | the crate against those |

## Use

- Prices and every other `Float`: `json::stringify`, never `serde_json::to_string` (12000000 stays 12000000).
- An object whose keys are data (ids, years): `json::as_javascript` first. JavaScript lists whole-number keys first.
- A field that is `undefined` in TypeScript is left out (`skip_serializing_if`); one that is `null` is written.
- Length limits and cuts: `text::utf16_len`, `text::utf16_truncate`.
- `sort()` is `sort_by(compare_utf16)`; `localeCompare` is `order::LocaleOrder`; always the stable sort.
- `toFixed` and `Intl.NumberFormat` round differently: `number::to_fixed(1.005, 2)` is 1.00, `intl::format_number` gives 1.01.

## Deliberate differences

| JavaScript | Here |
|---|---|
| `slice` through an emoji keeps half of it; `JSON.stringify` then writes `\ud83d` | the half is U+FFFD, as it already is once sent or stored as UTF-8 |
| `JSON.parse` takes a lone surrogate escape | `json::parse` reads U+FFFD |
| `JSON.parse` takes a number beyond a double's range, any depth | an error (depth limit 128), which `json::only_javascript_reads` tells apart |
| `Date.parse` guesses at loose text (`"12"` is December 2001) | `Err(UnknownDateFormat)`; ISO 8601, Postgres text and HTTP dates are read, and NaN is given where JavaScript gives it |
| `localeCompare` puts Chinese characters in radical and stroke order | in code point order, so two Chinese names can swap; nothing else differed |
| `parseInt` beyond 2^53 in a radix other than 10, and `Number('0x…')` beyond 2^53 | rounded step by step, not to the nearest double |
| `toFixed` and `toPrecision` throw outside their digit range | the digits are clamped |
| `Asia/Ho_Chi_Minh` before 13 June 1975 was not UTC+7 | UTC+7 throughout |

## Intl formats of the server

Done, English and Vietnamese: grouped numbers with 0 to 6 decimals, US dollars, and the day formats in `intl`.

Deferred, with where they are used:

| Format | Used in |
|---|---|
| Numbers and dates in the nine other languages | `calendar-day.ts`, `dates.ts`, `i18n/folder-dates.ts`, `teachers/profile-view.ts`, `types.ts`, `itinerary-docx.ts` |
| Compact numbers ("950亿") | `vnd.ts` for the nine other languages; English and Vietnamese are hand-written there |
| Units ("5 km", "2 hr") | `travel.ts`, `offers.ts` |
| Currencies other than US dollars | `currencies.ts` |
| Relative time | `types.ts` for the nine other languages |
| Language and region names | `llms-txt.ts`, `teachers/countries.ts` |
| Month and year, short weekday, weekday with date, clock time | `i18n/folder-dates.ts`, `teachers/cover.ts`, `itinerary-docx.ts`, `dates.ts` |
| Word and grapheme segmentation | `concierge/brain.ts`, `teachers/search-floor.ts` |

`new URL()`, `structuredClone` and regular expressions are not part of this crate.

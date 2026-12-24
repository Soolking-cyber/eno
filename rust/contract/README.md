# HTTP contract

What a server answering for eno.vn must do, taken from the TypeScript app. Both servers are tested against these files.

| File | Holds | Made by |
|---|---|---|
| `http.json` | security and other headers per path pattern (the last matching rule wins), redirects, rewrites, the Markdown `Accept` pattern; with each rule the expression Next compiles it to (`regex`, `params`) | export |
| `guard.json` | write origins, app CORS, edge-secret exemptions, iOS gates, host labels, the site's own files, the proxy's matcher | export |
| `guard-cases.json` | request in, decision out, from the real proxy; client address and limiter key cases | export |
| `languages.json` | languages, folders, `/vi` rules | export |
| `content-lists.json` | what grows with new guides and pages: reserved handles, pinned guide languages, guide redirects, the page lists taken out of patterns (`<page list N>`) | export |
| `errors.json` | error codes; the exact answers of the shared `route()` wrapper | export |
| `rate-limits.json` | every limiter call: bucket, key expression, limit, window, strict | export |
| `cases/`, `upstream/`, `fixtures/` | runner cases, recorded outside answers, table rows | by hand |

    bun scripts/contract/export.ts             # write; run it when the check below fails, then review the diff
    bun scripts/contract/export.ts --check     # exit 1 when a rule and the code differ; CI runs this (.github/workflows/rust.yml)
    bun scripts/contract/export.ts --check --strict   # exit 1 for content and unused limits too
    bun test ./scripts/contract/contract.test.ts
    bun scripts/contract/local.ts              # every case, TypeScript against TypeScript, nothing live behind it
    bun scripts/contract/local.ts --guard      # guard-cases.json against a running server
    bun scripts/contract/local.ts --serve      # keep one TypeScript server up and print what a second server needs
    bun scripts/contract/run.ts <A> <B> rust/contract/cases/geo-fx.json --upstream-a=<url> --upstream-b=<url>

A plain `--check` names, but passes, a change in `content-lists.json` and in a limit whose bucket no Rust source writes as a string. Once a
route with a limit is ported, that limit is a rule. The crate `eno-guard` compiles `guard.json`, `http.json`, `errors.json` and
`content-lists.json` in, so export again when you build for a release.

`local.ts` runs one Next server at a time. It needs `initdb` and `pg_ctl`, makes its own database per side, and at the end stops both and removes the
database (Next's build folders stay). `fetch()` reaches only the recorded answers. It covers `/api` and `/.well-known`, not pages. It refuses to start beside a `.env`.

To test another server: `--serve`, start it with B's database and `<B's upstream>/<fx|nominatim|google|photon>` as the base
address of each outside service, then `run.ts` with A's address and its own. Restart both for every run: the cases build on each other.
Settings used: edge secret `contract-edge-secret`, Google key `contract-google-key`, `APPLE_TEAM_ID=CONTRACT00`.

## Case files

A file has `cases` and, for all of them, `host`, `headers`, `allow`, `ignoreHeaders`, `bytes`. A case has `name`, `path`, `status`
(what A must answer) and may have `method`, `headers`, `body`, `repeat`, `pauseMs`, `upstream`, `calls`, `allow`.

- Compared: status, all headers but the transport ones (`lib/compare.ts` TRANSPORT), Set-Cookie, body, and the calls made to outside services.
- JSON is compared by value and by key order; with `"bytes": true` also byte by byte. Anything else by bytes.
- A difference is accepted only through `allow`: `{"at": "$.rows[*].at", "as": "iso-time", "why": "…"}`. Also `header:<name>`, `cookie:<name>`,
  and `{"at": "text", "pattern": "…"}`. Shapes: `iso-time`, `http-date`, `unix-seconds`, `uuid`, `integer`; both sides must have the shape.
- `ignoreHeaders` needs a `why` for each name.

A live server (anything but this machine; the box's ports 3001, 3003 and 3013 count as live) gets only GET and HEAD, no cookies or keys, and of
`/api` only the paths in `lib/safety.ts` LIVE_API. One refused case stops the run before its first request.

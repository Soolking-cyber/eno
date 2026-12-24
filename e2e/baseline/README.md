# Page baseline

Proves that pages read and look the same after a change behind them. The tools are in `scripts/baseline/`, captures stay outside the repo
(`~/eno-rust-private/baseline-2026-12-25/`, or `BASELINE_DIR`).

- `pages.json`: one page per template, with the reason.
- `allow.json`: everything the comparers may overlook. Keep it short; `--strict` drops the text rules.

```sh
bun scripts/baseline/capture.mjs --base http://localhost:3000 --name new   # raw HTML, headers, redirects; one page at a time
bun scripts/baseline/seo-diff.mjs a new                                    # what Google, Reach and a reader without JavaScript get
bun scripts/baseline/shoot.mjs new                                         # pictures, drawn from the saved HTML
bun scripts/baseline/pixel-diff.mjs a/shots new/shots                      # pixel by pixel; draws a page again before it calls it different
bun test ./scripts/baseline/baseline.test.mjs                              # planted faults are caught
```

- Both comparers are needed. `seo-diff` does not see colours; a picture does not show a wrong word in the HTML, because React repairs it from the
  page's data (`pixel-diff` reports that repair as page error #418).
- Compare two servers on the same database and at the same time. Against an older capture the listings have moved on, and that shows.
- Pictures hold what the HTML carries. `/api`, ads, analytics, video and map tiles are never called, so shelves the browser loads later stay
  placeholders: the contract runner covers those.
- On a busy machine Chromium sometimes draws photos coarse. `pixel-diff` then draws both sides again, one page at a time, and names every page
  it cleared that way. A fault that comes and goes could be cleared too; `--once` shows the first answer.
- After a release, retake the pages it touches (`capture.mjs --again --only …`). `seo-diff` prints the build id and time of both sides.
- Take both sets of pictures on the same machine with the same Chromium. A capture can be drawn again at any time, without the site.
- `https://eno.vn` is capped at 300 page loads in the ledger (`requests.jsonl`).

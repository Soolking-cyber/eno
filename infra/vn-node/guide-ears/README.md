# eno · the voice guide's own ears

TinyASR (github.com/dkaraush/tinyasr, one pinned commit) on the VN box, in place of Soniox, for the voice guide (owner,
2026-12-29: "open it for the admin account only", then "enable it for everyone").

- **How a page gets here:** `POST /api/concierge/stt-token` gives a session's first key this address
  (`src/lib/concierge/own-ears.ts`); a second key is always Soniox's. The page's code (`live-stt.ts`) does not know the difference:
  this server speaks the part of Soniox's protocol it uses.
- **Ten languages, nine packages** (`packs.ts`). An utterance starts in the last language heard; a language detector may move
  it to the app's language, English or Vietnamese.
- **A turn ends** about 0.8 s after a finished sentence, 1.4 s after one it is unsure of (`HOLD_S`, `UNSURE_S`, plus the voice check's own
  0.3-0.5 s). Lower cuts people off.
- ⛔ **TinyASR is GPL-3.0.** Running it on our server asks nothing of us. Putting it, or a package, in the apps or in the page would
  oblige us to publish that program's source. Never push this image to a registry either.
- **Two people at once** (`MAX_PEOPLE`), each with a reader on a thread of its own (`reader.ts`). A third is on Soniox. In December 2026 the guide had 1-5 talks
  a day, never more than 2 in an hour.
- **A visitor without an account** (the mascot's "Say it", owner 2026-12-31): `POST /api/concierge/guest-ears` gives a key for one
  answer. Its nonce starts with `g`, under the signature: heard 12 s at most, and only while a second place is free, so the last is always
  a member's, and 700 messages (`GUEST_MESSAGES`): before that cap one guest's 190,000 tiny messages kept a reader busy past `LET_GO_MS`, which
  ends the server. ⛔ Never Soniox. **Guests are heard only once this image is
  built and started again:** `/health` says how many it takes (`guests`), and the site gives no key where it says nothing.
- Nothing is stored; the log holds seconds and counts, never a word.
- `/privacy`, the voice question and Settings name both listeners: this server, and Soniox when it is busy or down.

Measured on the box, 2026-12-29, 3 CPUs: 18–56 % of real time, the answer 0.8–1.6 s after the speech, 481 MB with every package
loaded. On one shared thread two Vietnamese speakers at once
waited 2.6–3 s, the page's own limit; with a reader each, as long as alone. Weak: place names said in English ("Binh Thanh" → "Binton"), strong accents. Again: `docker run --rm -v DIR:/bench:ro
eno-guide-ears:local bun /app/bench.ts /bench`, with `<lang>.pcm` files (16 kHz mono PCM16) in DIR.

## Build and run

```bash
cd /opt/eno/app/infra/vn-node/guide-ears && nice -n 15 docker build -t eno-guide-ears:local .   # never during a deploy
[ -s /opt/eno/secrets/guide-ears-key ] || openssl rand -hex 32 | tr -d '\n' | install -m 644 /dev/stdin /opt/eno/secrets/guide-ears-key
docker run -d --name eno-guide-ears --restart always --network supabase_default -p 127.0.0.1:8095:8095 \
  --cpus 6 --cpu-shares 512 -m 2g --memory-swap 2g --oom-score-adj 1000 --pids-limit 128 --log-opt max-size=5m --log-opt max-file=2 \
  --read-only --tmpfs /tmp:size=16m --cap-drop ALL --security-opt no-new-privileges \
  -v /opt/eno/secrets/guide-ears-key:/run/ears-key:ro eno-guide-ears:local
```

The site: `GUIDE_EARS_URL=http://eno-guide-ears:8095` and `GUIDE_EARS_KEY=<that key>` in `eno-vn.env`, then a deploy. nginx:
`location = /api/guide-ears` in `nginx/eno.conf`.

**Off:** `docker stop eno-guide-ears`. The next session is on Soniox; an open one moves there by itself.

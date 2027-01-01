# The photo process

`eno-photo` opens the photos that strangers send. The service (`crates/eno-photos`) starts one for each step, writes a job and the photo to it,
reads a picture back, and the process ends. `crates/eno-photo-job` is what the two say to each other.

**Why libvips, and not decoders in Rust.** It is the library behind sharp, and the image takes the very file of sharp's npm package, so every
step gives the same bytes as the TypeScript: stored hashes, inks and what a model sees do not move. No Rust crates cover JPEG with CMYK and
profiles, PNG, WebP, GIF, TIFF, AVIF and SVG with that result, and their resizing is another one. What speaks against it is C code
that reads untrusted bytes, so it never runs in the service. Our own code has no `unsafe`: the calls go through the crate `libvips`.

**What holds it** (`src/sandbox.rs`, set before a byte of the photo is read): 1 GB of address space, 40 s of processor time, 128 threads (counted by the kernel over
all processes of the user, the service too), no core file, no file of any size; a seccomp list of 36 calls, so no file, connection, program or signal to another process; first to go when the container
is out of memory. The service gives it no setting of its own, waits 20 s (8 s for a guest) and runs two at once. A JPEG with more than 100 scans
never gets here, and a WebP that comes back is stored only if it is one, whole, and of the size named. On a Mac there is no sandbox.

It needs nothing from the server: no capability, no writable folder, no variable. `ENO_PHOTO_HELPER` names another program for a test.

**Memory.** The most that one step held, Linux, the library's 19 MB included:

| Photo | One step |
|---|---|
| 12 MP JPEG | 15 to 60 MB, 95 for a document |
| 48 MP JPEG | 31 to 185 MB |
| 48 MP progressive JPEG 4:4:4 | up to 480 MB |
| 48 MP PNG, 16 bits with alpha, interlaced | up to 480 MB |

Two such photos at once are 1 GB, so the container needs 2 GB before a route with photos is switched on. With 1 GB the kernel
ends one of the two processes, never the service, and that step is `Unavailable`.

**No place, out of time, ended.** Two steps run at once, whoever asks. A step waits 30 s for a place, 120 s for a timer, and has 20 s. When it gets
none, or its process fails or may have run out of memory (by the most it ever held, not by what a decoder says), the answer is `PhotoError::Unavailable`, never `Refused`: callers treat it as TypeScript treats a service that is down.
Nothing is called a bad photo, no verdict is kept, no listing is released or held for it. An upload of several photos leaves that one out and keeps the others. Work that nobody waits for takes
`Photos::for_timers()`: so does the upload of a guest (`Photos::for_guests()`, with 8 s a
step). Together they and the logos hold one place at most, so a signed-in person's upload always finds one that none of them has.
Photos that take long (more than 25 megapixels, or fewer with many scans, 16 bits or interlacing: `takes_long` in `src/bytes.rs`) hold one place at most, whoever sent them, so an ordinary photo waits only for ordinary ones.

## Limits, as in `src/`

| Method of `Photos` | Most pixels | `failOn` | Picture |
|---|---|---|---|
| `probe`, `entropy` | 50,000,000 | warning | |
| `grey_9_by_8`, `thumbnail_64` | 50,000,000 | warning | stretched to 9 × 8 grey, 64 × 64 without alpha (black where nothing is), raw |
| `listing` | 50,000,000 | warning | `on_white`, and of it `grey_9_by_8`, all pixels in grey and `webp`, by one process: the same bytes without a PNG between them |
| `on_white` | 50,000,000 | warning | turned, inside the size, never larger, on white, PNG |
| `small_webp` | 50,000,000 | warning | turned, inside, alpha kept, WebP |
| `small_jpeg` | 50,000,000 | warning | turned, inside 512 or 640, black where nothing is, JPEG 80 |
| `for_check` | 40,000,000 | error | turned, inside 768, on white, JPEG 82 |
| `cut_to` | 40,000,000 | error | turned, on white, exactly 1080 × 1920, cut where libvips finds the least to look at, enlarged if small, PNG. Refused where it would be over 40,000,000 pixels before the cut (longer than about 11 to 1), which sharp makes |
| `for_import` | 25,000,000 | error | turned, inside 2000, on white, JPEG 85 |
| `probe_document`, `document` | 40,000,000 | error | turned, on white, inside 2400 or framed 800 × 1200, JPEG 4:4:4 by mozjpeg |
| `document_again`, `grey`, `webp`, `webp_within`, `jpeg_within` | sharp's own | warning | of a picture made here a moment ago |
| `logo` | sharp's own | warning | SVG at 384 dpi, framed, PNG |

A logo with `<text>` in it: neither side has a font. The image of the site installs none, and the process here can open none. Both then draw the same
empty shapes, byte for byte (29 December 2026, three kinds of text, sharp in the base image of the site). ⚠️ On a computer with fonts sharp draws the text.

⚠️ An upload is a step for each photo, one after the other, and one more for each that a model reads. A route with photos puts its work into `for_one_request`, which ends all steps together after 75 s,
below the 100 s of the proxy in front; every route here does, and one that is ported later must. It holds for its own task: one that is started
inside needs the call again.

Every picture is sRGB with 8 bits. Nothing the file said of itself is kept: no EXIF, place, profile or comment. Only the first frame of a film is
read. ⚠️ The process reads whatever sharp reads, SVG and TIFF too: a route that takes photos from the public asks
`sniff_image_type` first, as in TypeScript.

The site's mark is not drawn into a photo. `grey` measures the place at the bottom right (`watermark_mark`) and the name of the file says
which ink to use.

## Building and comparing

    export ENO_LIBVIPS=$(ls "$PWD"/node_modules/@img/sharp-libvips-*/lib/libvips-cpp.*)      # in the repository, after bun install
    cd rust/photo-helper && cargo build --release && cp "$ENO_LIBVIPS" target/release/
    bun compare/record.mjs /tmp/photos [more pictures…]                                       # what sharp makes of them
    cd .. && ENO_PHOTO_HELPER=$PWD/photo-helper/target/release/eno-photo ENO_PHOTO_CASES=/tmp/photos cargo test -p eno-photos -- --nocapture

The `photo` job of `rust.yml` does this on Linux. With an update of sharp: take the new version and checksum of
`@img/sharp-libvips-linux-x64` into `rust/Dockerfile` (the job refuses another one), and read `src/draw.rs` beside sharp's `pipeline.cc`.

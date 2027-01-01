//! Everything the service does with the pixels of a photo.
//!
//! ⛔ No byte of a photo is decoded in this process. [`Photos`] starts `eno-photo` (`rust/photo-helper`) for each step, with limits of its own
//! and no way out, and gets a picture or an error back. A photo that breaks a decoder costs that photo and nothing else.
//!
//! Each step is one chain of calls on sharp, named beside it, and gives the same bytes: the process draws with the same build of libvips. The
//! crates that need photos implement their own trait for [`Photos`], in a few lines each.

mod bytes;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use eno_photo_job::{
    Answer, Cut, Draw, FailOn, Fit, Format, Job, Listing, Resize, Task, head, parse,
};
pub use eno_photo_job::{Drawn, Probe};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{AcquireError, Semaphore, SemaphorePermit};
use tokio::time::{Instant, timeout};

/// Processes at once, whoever asks. ⚠️ The container's memory is counted by it: see `rust/photo-helper/README.md`.
const AT_ONCE: usize = 2;
static PLACES: Semaphore = Semaphore::const_new(AT_ONCE);
/// Of these, how many the timers, the logos and whoever is not signed in may have together: the upload of a signed-in person always finds a
/// place that none of them holds. A logo is drawn for anybody who asks, in any size and colour.
static BEHIND: Semaphore = Semaphore::const_new(AT_ONCE - 1);
/// And of these, how many a photo that takes long may have, whoever sent it: beside a few of them an ordinary one still goes through.
static LONG: Semaphore = Semaphore::const_new(AT_ONCE - 1);
/// For a free place. After it the answer is [`PhotoError::Unavailable`].
const PATIENCE: Duration = Duration::from_secs(30);
/// Nobody waits for a timer.
const PATIENCE_OF_TIMERS: Duration = Duration::from_secs(120);
/// For one step, from the start of the process to its end. The slowest step of an honest photo that was measured, on a busy machine, took 17:
/// 49 million pixels as a PNG of 16 bits.
const ONE_STEP: Duration = Duration::from_secs(20);
/// The same for whoever is not signed in. A 12 MP photo of a phone takes a second.
const ONE_STEP_OF_GUESTS: Duration = Duration::from_secs(8);
/// For all steps of one request together, and their waits. The proxy in front gives up after 100 s; what is left is for the files and the
/// database.
pub const ONE_REQUEST: Duration = Duration::from_secs(75);
tokio::task_local! {
    static ENDS: Instant;
}
type Place = SemaphorePermit<'static>;
/// The longest answer: a PNG of the largest stored size is a third of it.
const MOST_OUT: u64 = 48 * 1024 * 1024;
/// 9 by 8 pixels.
const SMALL: usize = 72;

/// A photo somebody sent. sharp's `failOn` is `warning` unless a call says otherwise.
const LISTING: (u64, FailOn) = (50_000_000, FailOn::Warning);
/// An identity document, a photo for a check by a model.
const CHECKED: (u64, FailOn) = (40_000_000, FailOn::Error);
const IMPORTED_FILE: (u64, FailOn) = (25_000_000, FailOn::Error);
/// Made here a moment ago: sharp's own limit.
const OWN: (u64, FailOn) = (0x3fff * 0x3fff, FailOn::Warning);

/// Every step within `work` ends at `at`, or is not begun: [`PhotoError::Unavailable`]. ⚠️ `work` is this task alone: a task it starts needs the
/// call again.
pub async fn until<F: Future>(at: Instant, work: F) -> F::Output {
    ENDS.scope(at, work).await
}

/// [`until`] for a request that begins now.
pub async fn for_one_request<F: Future>(work: F) -> F::Output {
    until(Instant::now() + ONE_REQUEST, work).await
}

/// `most`, or what the request has left.
fn left_of(most: Duration) -> Duration {
    ENDS.try_with(|at| most.min(at.saturating_duration_since(Instant::now())))
        .unwrap_or(most)
}

/// A picture, and the size it came out in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
}

/// What is kept of the photo of a listing: see [`Photos::listing`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub width: u32,
    pub height: u32,
    /// 9 by 8 pixels, one byte each.
    pub small: Vec<u8>,
    /// All pixels, one byte each, row after row.
    pub grey: Vec<u8>,
    pub webp: Vec<u8>,
}

impl Listed {
    /// `extract({ left, top, width, height })` of the grey pixels. `None` for a region that leaves the picture or has no pixel.
    #[must_use]
    pub fn cut(&self, (left, top): (u32, u32), (width, height): (u32, u32)) -> Option<Vec<u8>> {
        let whole = |length: u32| usize::try_from(length).ok();
        let (from, to) = (whole(left)?, whole(left.checked_add(width)?)?);
        let rows = self.grey.chunks_exact(whole(self.width)?.max(1));
        let rows = rows.skip(whole(top)?).take(whole(height)?);
        let cut: Vec<&[u8]> = rows.map(|row| row.get(from..to)).collect::<Option<_>>()?;
        let is_whole = width > 0 && height > 0 && cut.len() == whole(height)?;
        is_whole.then(|| cut.concat())
    }
}

/// ⛔ The two are never the same answer to anybody: after [`PhotoError::Unavailable`] nothing is known about the photo, so it is neither refused
/// as a bad one nor passed as a good one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhotoError {
    /// The library read the photo and cannot use it, in its own words.
    Refused(String),
    /// No free place, out of time, or the process failed.
    Unavailable(String),
}

impl PhotoError {
    pub fn refused(why: impl Into<String>) -> Self {
        Self::Refused(why.into())
    }

    /// `Ok(None)` for a photo that is refused; the error is what the service could not do.
    ///
    /// # Errors
    /// [`PhotoError::Unavailable`] alone.
    pub fn or_refused<T>(result: Result<T, Self>) -> Result<Option<T>, Self> {
        match result {
            Ok(made) => Ok(Some(made)),
            Err(Self::Refused(_)) => Ok(None),
            Err(fault) => Err(fault),
        }
    }
}

impl std::fmt::Display for PhotoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(text) => f.write_str(text),
            Self::Unavailable(fault) => write!(f, "the photo process: {fault}"),
        }
    }
}

impl std::error::Error for PhotoError {}

/// The photo process.
#[derive(Clone, Debug)]
pub struct Photos {
    program: Arc<Path>,
    /// Takes one of [`BEHIND`] first.
    behind: bool,
    patience: Duration,
    one_step: Duration,
}

impl Photos {
    #[must_use]
    pub fn at(program: PathBuf) -> Self {
        Self {
            program: program.into(),
            behind: false,
            patience: PATIENCE,
            one_step: ONE_STEP,
        }
    }

    /// The same process for work nobody waits for: a timer, a queue, a check after the answer. It never takes the last free place.
    #[must_use]
    pub fn for_timers(self) -> Self {
        Self {
            behind: true,
            patience: PATIENCE_OF_TIMERS,
            ..self
        }
    }

    /// The same process for whoever is not signed in: never the last free place, and little time for each step.
    #[must_use]
    pub fn for_guests(self) -> Self {
        Self {
            behind: true,
            one_step: ONE_STEP_OF_GUESTS,
            ..self
        }
    }

    /// The program beside this one, as in the image; `ENO_PHOTO_HELPER` names another, for a test. `None` where there is none.
    #[must_use]
    pub fn installed() -> Option<Self> {
        static FOUND: OnceLock<Option<Photos>> = OnceLock::new();
        let find = || {
            let named = std::env::var_os("ENO_PHOTO_HELPER").map(PathBuf::from);
            let beside = || Some(std::env::current_exe().ok()?.with_file_name("eno-photo"));
            let program = named.or_else(beside)?;
            program.is_file().then(|| Self::at(program))
        };
        FOUND.get_or_init(find).clone()
    }

    /// `metadata()` of a listing photo.
    pub async fn probe(&self, photo: &[u8]) -> Result<Probe, PhotoError> {
        self.header(LISTING, photo).await
    }

    /// `metadata()` of an identity document.
    pub async fn probe_document(&self, photo: &[u8]) -> Result<Probe, PhotoError> {
        self.header(CHECKED, photo).await
    }

    /// `stats().entropy`
    pub async fn entropy(&self, photo: &[u8]) -> Result<f64, PhotoError> {
        match self.ask(LISTING, Task::Entropy, photo).await? {
            (Answer::Entropy(bits), _) => Ok(f64::from_bits(bits)),
            other => Err(unasked(&other.0)),
        }
    }

    /// `greyscale().resize(9, 8, { fit: 'fill' }).raw()`, one byte a pixel.
    pub async fn grey_9_by_8(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            grey: true,
            resize: resize(9, 8, Fit::Stretch),
            ..Draw::to(Format::Raw)
        };
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `resize(64, 64, { fit: 'fill' }).removeAlpha().raw()`
    pub async fn thumbnail_64(&self, photo: &[u8]) -> Result<Picture, PhotoError> {
        let how = Draw {
            drop_alpha: true,
            resize: resize(64, 64, Fit::Stretch),
            ..Draw::to(Format::Raw)
        };
        self.draw(LISTING, how, photo).await
    }

    /// `rotate().resize({ width, height, fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).png()`
    pub async fn on_white(
        &self,
        photo: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Picture, PhotoError> {
        let how = Draw {
            on_white: true,
            ..upright(width, height, Format::Png)
        };
        self.draw(LISTING, how, photo).await
    }

    /// [`Photos::on_white`] within `edge`, and of that picture [`Photos::grey_9_by_8`], [`Photos::grey`] and [`Photos::webp`]: the same bytes, by
    /// one process with one place.
    pub async fn listing(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Listed, PhotoError> {
        let how = Task::Listing(Listing { edge, quality });
        let (made, bytes) = match self.ask(LISTING, how, photo).await? {
            (Answer::Listed(made), bytes) => (made, bytes),
            other => return Err(unasked(&other.0)),
        };
        let what = || PhotoError::Unavailable("what came back is no listing photo".to_owned());
        let (width, height) = (made.width, made.height);
        let pixels = usize::try_from(u64::from(width) * u64::from(height)).ok();
        let grey_ends = pixels.and_then(|pixels| pixels.checked_add(SMALL));
        let (small, rest) = bytes.split_at_checked(SMALL).ok_or_else(what)?;
        let (grey, webp) = grey_ends
            .and_then(|end| rest.split_at_checked(end - SMALL))
            .ok_or_else(what)?;
        // ⛔ As in [`Photos::draw`].
        if !bytes::is_our_webp(webp, width, height) {
            return Err(what());
        }
        Ok(Listed {
            width,
            height,
            small: small.to_vec(),
            grey: grey.to_vec(),
            webp: webp.to_vec(),
        })
    }

    /// `extract({ left, top, width, height }).greyscale().raw()` of a picture made by [`Photos::on_white`], one byte a pixel.
    pub async fn grey(
        &self,
        png: &[u8],
        (left, top): (u32, u32),
        (width, height): (u32, u32),
    ) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            cut: Some(Cut {
                left,
                top,
                width,
                height,
            }),
            grey: true,
            ..Draw::to(Format::Raw)
        };
        Ok(self.draw(OWN, how, png).await?.bytes)
    }

    /// `webp({ quality })` of a picture made by [`Photos::on_white`].
    pub async fn webp(&self, png: &[u8], quality: u8) -> Result<Vec<u8>, PhotoError> {
        let how = Draw::to(Format::Webp(quality));
        Ok(self.draw(OWN, how, png).await?.bytes)
    }

    /// `rotate().resize(..inside `edge`, never enlarged..).webp({ quality })`: what is transparent stays so.
    pub async fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        let how = upright(edge, edge, Format::Webp(quality));
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `rotate().resize(..inside `edge`, never enlarged..).jpeg({ quality: 80 })`: for a model that reads a listing.
    pub async fn small_jpeg(&self, photo: &[u8], edge: u32) -> Result<Vec<u8>, PhotoError> {
        let how = upright(edge, edge, Format::Jpeg(80));
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `photoForCheck`: at most 768 pixels a side, on white, JPEG 82.
    pub async fn for_check(&self, photo: &[u8]) -> Result<Picture, PhotoError> {
        let how = Draw {
            on_white: true,
            ..upright(768, 768, Format::Jpeg(82))
        };
        self.draw(CHECKED, how, photo).await
    }

    /// `rotate().resize(width, height, { fit: 'cover', position: 'attention' }).flatten({ background: '#ffffff' }).png()`: the room behind a
    /// tutor, cut to a screen around what there is to see. A small photo is enlarged.
    pub async fn cut_to(
        &self,
        photo: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            turn: true,
            on_white: true,
            resize: resize(width, height, Fit::Fill),
            ..Draw::to(Format::Png)
        };
        Ok(self.draw(CHECKED, how, photo).await?.bytes)
    }

    /// `resize(..inside `width` by `height`, never enlarged..).webp({ quality })` of a picture made by [`Photos::cut_to`].
    pub async fn webp_within(
        &self,
        png: &[u8],
        (width, height): (u32, u32),
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            resize: resize(width, height, Fit::Within),
            ..Draw::to(Format::Webp(quality))
        };
        Ok(self.draw(OWN, how, png).await?.bytes)
    }

    /// The same as `jpeg({ quality })`.
    pub async fn jpeg_within(
        &self,
        png: &[u8],
        (width, height): (u32, u32),
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            resize: resize(width, height, Fit::Within),
            ..Draw::to(Format::Jpeg(quality))
        };
        Ok(self.draw(OWN, how, png).await?.bytes)
    }

    /// The photo of a CV: at most 2000 pixels a side, on white, JPEG 85.
    pub async fn for_import(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            on_white: true,
            ..upright(2000, 2000, Format::Jpeg(85))
        };
        Ok(self.draw(IMPORTED_FILE, how, photo).await?.bytes)
    }

    /// A document as it is stored: on white, `jpeg({ quality, mozjpeg: true, chromaSubsampling: '4:4:4' })`, within `width` by `height` or,
    /// `framed`, exactly that size with white around it.
    pub async fn document(
        &self,
        photo: &[u8],
        (width, height): (u32, u32),
        framed: bool,
        quality: u8,
    ) -> Result<Picture, PhotoError> {
        let fit = if framed { Fit::FrameWhite } else { Fit::Within };
        let how = Draw {
            turn: true,
            on_white: true,
            resize: resize(width, height, fit),
            ..Draw::to(Format::FineJpeg(quality))
        };
        self.draw(CHECKED, how, photo).await
    }

    /// The JPEG of [`Photos::document`] once more, with no edge longer than `within`.
    pub async fn document_again(
        &self,
        jpeg: &[u8],
        within: Option<u32>,
        quality: u8,
    ) -> Result<Picture, PhotoError> {
        let how = Draw {
            resize: within.and_then(|edge| resize(edge, edge, Fit::Within)),
            ..Draw::to(Format::FineJpeg(quality))
        };
        self.draw(OWN, how, jpeg).await
    }

    /// `sharp(svg, { density: 384 }).resize(side, side, { fit: 'contain', background: transparent }).png()`. The process can open no file
    /// and no connection, whatever the drawing asks for.
    pub async fn logo(&self, svg: &str, side: u32) -> Result<Vec<u8>, PhotoError> {
        let how = Draw {
            density: 384,
            resize: resize(side, side, Fit::FrameClear),
            ..Draw::to(Format::Png)
        };
        let behind = Self {
            behind: true,
            ..self.clone()
        };
        Ok(behind.draw(OWN, how, svg.as_bytes()).await?.bytes)
    }

    async fn header(&self, limits: (u64, FailOn), photo: &[u8]) -> Result<Probe, PhotoError> {
        match self.ask(limits, Task::Probe, photo).await? {
            (Answer::Probe(probe), _) => Ok(probe),
            other => Err(unasked(&other.0)),
        }
    }

    async fn draw(
        &self,
        limits: (u64, FailOn),
        how: Draw,
        photo: &[u8],
    ) -> Result<Picture, PhotoError> {
        let made = match self.ask(limits, Task::Draw(how), photo).await? {
            (Answer::Drawn(drawn), bytes) => Picture {
                bytes,
                width: drawn.width,
                height: drawn.height,
                channels: drawn.channels,
            },
            other => return Err(unasked(&other.0)),
        };
        // ⛔ A WebP is stored and shown to everybody, and the process has read a stranger's bytes: its word is not enough.
        if matches!(how.to, Format::Webp(_))
            && !bytes::is_our_webp(&made.bytes, made.width, made.height)
        {
            let what = "what came back is no WebP of the size it names";
            return Err(PhotoError::Unavailable(what.to_owned()));
        }
        Ok(made)
    }

    async fn ask(
        &self,
        (most_pixels, fail_on): (u64, FailOn),
        task: Task,
        photo: &[u8],
    ) -> Result<(Answer, Vec<u8>), PhotoError> {
        if photo.is_empty() {
            return Err(PhotoError::Refused("Input Buffer is empty".to_owned()));
        }
        if bytes::has_too_many_scans(photo) {
            return Err(PhotoError::Refused("a JPEG with too many scans".to_owned()));
        }
        let job = Job {
            most_pixels,
            fail_on,
            task,
        };
        match self.run(&job, photo).await {
            Ok((Answer::Refused(text), _)) => Err(PhotoError::Refused(text)),
            Ok((Answer::Broken(fault), _)) | Err(fault) => {
                // A photo made to break a decoder ends here too, so this is no proof that the program is unwell.
                tracing::error!(%fault, bytes = photo.len(), "the photo process failed");
                Err(PhotoError::Unavailable(fault))
            }
            Ok(answer) => Ok(answer),
        }
    }

    async fn run(&self, job: &Job, photo: &[u8]) -> Result<(Answer, Vec<u8>), String> {
        let place = self.place(bytes::takes_long(photo));
        let place = timeout(left_of(self.patience), place).await;
        let _place = place
            .map_err(|_| "no free place for a photo")?
            .map_err(|error| error.to_string())?;
        // `timeout` polls once even with no time left, which would start a process only to end it.
        if left_of(self.one_step).is_zero() {
            return Err("no time left for a photo".to_owned());
        }
        let done = timeout(left_of(self.one_step), self.step(job, photo)).await;
        done.map_err(|_| "a photo took too long")?
    }

    /// ⚠️ [`BEHIND`], then [`LONG`], then the place: whoever waits for one of the first two does not stand in the queue of the uploads, and
    /// one timer or guest at most stands in that of the long photos.
    async fn place(&self, long: bool) -> Result<[Option<Place>; 3], AcquireError> {
        let behind = if self.behind {
            Some(BEHIND.acquire().await?)
        } else {
            None
        };
        let long = if long {
            Some(LONG.acquire().await?)
        } else {
            None
        };
        Ok([behind, long, Some(PLACES.acquire().await?)])
    }

    async fn step(&self, job: &Job, photo: &[u8]) -> Result<(Answer, Vec<u8>), String> {
        let head = head(job)?;
        let mut child = Command::new(&*self.program)
            // ⛔ None of the service's settings.
            .env_clear()
            // A photo is laid out in memory, never in a file: the process may write none.
            .env("VIPS_DISC_THRESHOLD", "4g")
            // glibc sets aside 64 MB of addresses for each thread, and the process has a limit.
            .env("MALLOC_ARENA_MAX", "1")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // A step that is given up ends its process.
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("start: {error}"))?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(mut to), Some(from), Some(mut complaints)) = pipes else {
            return Err("no pipes".to_owned());
        };
        // A process that ends early closes the pipe; its answer or its end says why.
        let give = async move {
            if to.write_all(&head).await.is_ok() {
                let _ = to.write_all(photo).await;
            }
            Ok(())
        };
        let mut from = from.take(MOST_OUT + 1);
        let hear = async {
            let mut answer = Vec::new();
            let read = from.read_to_end(&mut answer).await;
            read.map_err(|error| format!("read: {error}"))?;
            let fits = answer.len() as u64 <= MOST_OUT;
            // Ends the step at once: a process that says more than that may never stop.
            fits.then_some(answer)
                .ok_or_else(|| "a longer answer than any picture".to_owned())
        };
        let listen = async {
            let mut said = Vec::new();
            let _ = (&mut complaints).take(500).read_to_end(&mut said).await;
            let _ = tokio::io::copy(&mut complaints, &mut tokio::io::sink()).await;
            Ok(said)
        };
        let ((), answer, said) = tokio::try_join!(give, hear, listen)?;
        let end = child.wait().await.map_err(|error| error.to_string())?;
        if !end.success() {
            let said = String::from_utf8_lossy(&said);
            return Err(format!("{end}: {}", said.trim()));
        }
        let (kind, body) = parse(&answer)?;
        Ok((kind, body.to_vec()))
    }
}

const fn resize(width: u32, height: u32, fit: Fit) -> Option<Resize> {
    Some(Resize { width, height, fit })
}

const fn upright(width: u32, height: u32, to: Format) -> Draw {
    Draw {
        turn: true,
        resize: resize(width, height, Fit::Within),
        ..Draw::to(to)
    }
}

fn unasked(answer: &Answer) -> PhotoError {
    PhotoError::Unavailable(format!("an answer to another question: {answer:?}"))
}

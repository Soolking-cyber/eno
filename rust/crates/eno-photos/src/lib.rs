//! Everything the service does with the pixels of a photo.
//!
//! ⛔ No byte of a photo is decoded in this process. [`Photos`] starts `eno-photo` (`rust/photo-helper`) for each step, with limits of its own
//! and no way out, and gets a picture or an error back. A photo that breaks a decoder costs that photo and nothing else.
//!
//! Each step is one chain of calls on sharp, named beside it, and gives the same bytes: the process draws with the same build of libvips. The
//! crates that need photos implement their own trait for [`Photos`], in a few lines each.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use eno_photo_job::{Answer, Cut, Draw, FailOn, Fit, Format, Job, Resize, Task, head, parse};
pub use eno_photo_job::{Drawn, Probe};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::Semaphore;
use tokio::time::timeout;

/// Processes at once, whoever asks. ⚠️ The container's memory is counted by it: see `rust/photo-helper/README.md`.
const AT_ONCE: usize = 2;
static PLACES: Semaphore = Semaphore::const_new(AT_ONCE);
/// For a free place. ⚠️ sharp waits without end. After this a caller hears an error, and most callers cannot tell it from a bad photo.
const PATIENCE: Duration = Duration::from_secs(120);
/// For one step, from the start of the process to its end. It has 40 s of processor time; the slowest step
/// measured, on a busy machine, took 17.
const ONE_STEP: Duration = Duration::from_secs(60);
/// The longest answer: a PNG of the largest stored size is a third of it.
const MOST_OUT: u64 = 48 * 1024 * 1024;

/// A photo somebody sent. sharp's `failOn` is `warning` unless a call says otherwise.
const LISTING: (u64, FailOn) = (50_000_000, FailOn::Warning);
/// An identity document, a photo for a check by a model.
const CHECKED: (u64, FailOn) = (40_000_000, FailOn::Error);
const IMPORTED_FILE: (u64, FailOn) = (25_000_000, FailOn::Error);
/// Made here a moment ago: sharp's own limit.
const OWN: (u64, FailOn) = (0x3fff * 0x3fff, FailOn::Warning);

/// A picture, and the size it came out in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
}

/// The photo process. Its errors are the text of the library; where the process failed and not the photo, a log line says so.
#[derive(Clone, Debug)]
pub struct Photos {
    program: Arc<Path>,
}

impl Photos {
    #[must_use]
    pub fn at(program: PathBuf) -> Self {
        Self {
            program: program.into(),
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
    pub async fn probe(&self, photo: &[u8]) -> Result<Probe, String> {
        self.header(LISTING, photo).await
    }

    /// `metadata()` of an identity document.
    pub async fn probe_document(&self, photo: &[u8]) -> Result<Probe, String> {
        self.header(CHECKED, photo).await
    }

    /// `stats().entropy`
    pub async fn entropy(&self, photo: &[u8]) -> Result<f64, String> {
        match self.ask(LISTING, Task::Entropy, photo).await? {
            (Answer::Entropy(bits), _) => Ok(f64::from_bits(bits)),
            other => Err(unasked(&other.0)),
        }
    }

    /// `greyscale().resize(9, 8, { fit: 'fill' }).raw()`, one byte a pixel.
    pub async fn grey_9_by_8(&self, photo: &[u8]) -> Result<Vec<u8>, String> {
        let how = Draw {
            grey: true,
            resize: resize(9, 8, Fit::Stretch),
            ..Draw::to(Format::Raw)
        };
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `resize(64, 64, { fit: 'fill' }).removeAlpha().raw()`
    pub async fn thumbnail_64(&self, photo: &[u8]) -> Result<Picture, String> {
        let how = Draw {
            drop_alpha: true,
            resize: resize(64, 64, Fit::Stretch),
            ..Draw::to(Format::Raw)
        };
        self.draw(LISTING, how, photo).await
    }

    /// `rotate().resize({ width, height, fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).png()`
    pub async fn on_white(&self, photo: &[u8], width: u32, height: u32) -> Result<Picture, String> {
        let how = Draw {
            on_white: true,
            ..upright(width, height, Format::Png)
        };
        self.draw(LISTING, how, photo).await
    }

    /// `extract({ left, top, width, height }).greyscale().raw()` of a picture made by [`Photos::on_white`], one byte a pixel.
    pub async fn grey(
        &self,
        png: &[u8],
        (left, top): (u32, u32),
        (width, height): (u32, u32),
    ) -> Result<Vec<u8>, String> {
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
    pub async fn webp(&self, png: &[u8], quality: u8) -> Result<Vec<u8>, String> {
        let how = Draw::to(Format::Webp(quality));
        Ok(self.draw(OWN, how, png).await?.bytes)
    }

    /// `rotate().resize(..inside `edge`, never enlarged..).webp({ quality })`: what is transparent stays so.
    pub async fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Vec<u8>, String> {
        let how = upright(edge, edge, Format::Webp(quality));
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `rotate().resize(..inside `edge`, never enlarged..).jpeg({ quality: 80 })`: for a model that reads a listing.
    pub async fn small_jpeg(&self, photo: &[u8], edge: u32) -> Result<Vec<u8>, String> {
        let how = upright(edge, edge, Format::Jpeg(80));
        Ok(self.draw(LISTING, how, photo).await?.bytes)
    }

    /// `photoForCheck`: at most 768 pixels a side, on white, JPEG 82.
    pub async fn for_check(&self, photo: &[u8]) -> Result<Picture, String> {
        let how = Draw {
            on_white: true,
            ..upright(768, 768, Format::Jpeg(82))
        };
        self.draw(CHECKED, how, photo).await
    }

    /// The photo of a CV: at most 2000 pixels a side, on white, JPEG 85.
    pub async fn for_import(&self, photo: &[u8]) -> Result<Vec<u8>, String> {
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
    ) -> Result<Picture, String> {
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
    ) -> Result<Picture, String> {
        let how = Draw {
            resize: within.and_then(|edge| resize(edge, edge, Fit::Within)),
            ..Draw::to(Format::FineJpeg(quality))
        };
        self.draw(OWN, how, jpeg).await
    }

    /// `sharp(svg, { density: 384 }).resize(side, side, { fit: 'contain', background: transparent }).png()`. The process can open no file
    /// and no connection, whatever the drawing asks for.
    pub async fn logo(&self, svg: &str, side: u32) -> Result<Vec<u8>, String> {
        let how = Draw {
            density: 384,
            resize: resize(side, side, Fit::FrameClear),
            ..Draw::to(Format::Png)
        };
        Ok(self.draw(OWN, how, svg.as_bytes()).await?.bytes)
    }

    async fn header(&self, limits: (u64, FailOn), photo: &[u8]) -> Result<Probe, String> {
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
    ) -> Result<Picture, String> {
        match self.ask(limits, Task::Draw(how), photo).await? {
            (Answer::Drawn(drawn), bytes) => Ok(Picture {
                bytes,
                width: drawn.width,
                height: drawn.height,
                channels: drawn.channels,
            }),
            other => Err(unasked(&other.0)),
        }
    }

    async fn ask(
        &self,
        (most_pixels, fail_on): (u64, FailOn),
        task: Task,
        photo: &[u8],
    ) -> Result<(Answer, Vec<u8>), String> {
        if photo.is_empty() {
            return Err("Input Buffer is empty".to_owned());
        }
        let job = Job {
            most_pixels,
            fail_on,
            task,
        };
        match self.run(&job, photo).await {
            Ok((Answer::Refused(text), _)) => Err(text),
            Ok((Answer::Broken(fault), _)) | Err(fault) => {
                // A photo made to break a decoder ends here too, so this is no proof that the program is unwell.
                tracing::error!(%fault, bytes = photo.len(), "the photo process failed");
                Err(fault)
            }
            Ok(answer) => Ok(answer),
        }
    }

    async fn run(&self, job: &Job, photo: &[u8]) -> Result<(Answer, Vec<u8>), String> {
        let place = timeout(PATIENCE, PLACES.acquire()).await;
        let _place = place
            .map_err(|_| "no free place for a photo")?
            .map_err(|error| error.to_string())?;
        let done = timeout(ONE_STEP, self.step(job, photo)).await;
        done.map_err(|_| "a photo took too long")?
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

fn unasked(answer: &Answer) -> String {
    format!("the photo process answered another question: {answer:?}")
}

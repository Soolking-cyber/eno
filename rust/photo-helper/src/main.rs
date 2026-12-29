//! The photo process. The service starts one for each step on a photo, writes the job and the photo into it, and reads the result. It has no
//! secret, and once the sandbox stands it can open no file and no connection and start no program. A photo that breaks it costs that photo.

mod draw;
mod sandbox;

use std::io::{Read, Write};
use std::sync::OnceLock;

use eno_photo_job::{Answer, Job, Task, head, parse};
use libvips::VipsApp;

/// The most a caller may send: the largest upload is far below it.
const MOST_IN: u64 = 64 * 1024 * 1024;

/// ⚠️ As long as the process: libvips reads the photo while it draws, and its bindings do not say so to the compiler.
static MESSAGE: OnceLock<Vec<u8>> = OnceLock::new();
static VIPS: OnceLock<VipsApp> = OnceLock::new();

fn main() {
    let (answer, bytes) = run().unwrap_or_else(|fault| (Answer::Broken(fault), Vec::new()));
    let mut out = std::io::stdout().lock();
    let said = head(&answer).is_ok_and(|head| {
        out.write_all(&head).is_ok() && out.write_all(&bytes).is_ok() && out.flush().is_ok()
    });
    // Not back through main: libvips would take its time to put everything away.
    std::process::exit(i32::from(!said));
}

fn run() -> Result<(Answer, Vec<u8>), String> {
    sandbox::limit()?;
    let app = VipsApp::new("eno-photo", false).map_err(|error| format!("libvips: {error}"))?;
    let app = VIPS.get_or_init(|| app);
    // As sharp on the server: more threads cost memory and give the same pixels.
    app.concurrency_set(1);
    app.cache_set_max(0);
    let memory = sandbox::Memory::open()?;
    // ⛔ Before a byte of the photo is read.
    sandbox::close()?;

    let mut message = Vec::new();
    let read = std::io::stdin()
        .lock()
        .take(MOST_IN + 1)
        .read_to_end(&mut message);
    read.map_err(|error| format!("stdin: {error}"))?;
    if message.len() as u64 > MOST_IN {
        return Err("a longer photo than any caller may send".to_owned());
    }
    let message = MESSAGE.get_or_init(|| message);
    let (job, photo): (Job, _) = parse(message)?;
    let done = match job.task {
        Task::Probe => {
            draw::probe(app, &job, photo).map(|probe| (Answer::Probe(probe), Vec::new()))
        }
        Task::Entropy => draw::entropy(app, &job, photo)
            .map(|entropy| (Answer::Entropy(entropy.to_bits()), Vec::new())),
        Task::Draw(how) => {
            draw::draw(app, &job, how, photo).map(|(drawn, bytes)| (Answer::Drawn(drawn), bytes))
        }
        Task::Listing(how) => draw::listing(app, &job, how, photo)
            .map(|(drawn, bytes)| (Answer::Listed(drawn), bytes)),
    };
    Ok(done.unwrap_or_else(|text| {
        // The head of an answer has a limit of its own.
        let short = text.chars().take(1000).collect();
        let answer = if ours(&text) || memory.may_have_run_out() {
            Answer::Broken(short)
        } else {
            Answer::Refused(short)
        };
        (answer, Vec::new())
    }))
}

/// Whether the library says itself that it ran into the limits of this process: that says nothing about the photo. Not every decoder says so,
/// which is why [`sandbox::Memory`] is asked too. ⚠️ A limit of the library's own, for a photo that claims too much, is the photo's fault, and
/// sharp says the same.
fn ours(text: &str) -> bool {
    const LIMITS: [&str; 7] = [
        "out of memory",
        "insufficient memory",
        "cannot allocate memory",
        "memory allocation error",
        "operation not permitted",
        "unable to create thread",
        "error creating thread",
    ];
    let text = text.to_ascii_lowercase();
    !text.contains("security limit") && LIMITS.iter().any(|limit| text.contains(limit))
}

#[cfg(test)]
mod tests {
    use super::ours;

    #[test]
    fn a_limit_of_the_process_is_not_the_photo_s_fault() {
        for text in [
            "vips_tracked: out of memory -- size == 144MB",
            "VipsJpeg: Insufficient memory (case 4)",
            "open: Operation not permitted",
            "vips: Error creating thread: Resource temporarily unavailable",
        ] {
            assert!(ours(text), "{text}");
        }
        for text in [
            "Input image exceeds pixel limit",
            "VipsJpeg: premature end of JPEG image",
            "heif: Memory allocation error: Security limit exceeded: Allocating 9 bytes",
        ] {
            assert!(!ours(text), "{text}");
        }
    }
}

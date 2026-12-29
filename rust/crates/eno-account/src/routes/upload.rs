//! `src/app/api/upload/route.ts`; unit `area:upload#1`, note `area-upload-1.md`.
//!
//! Photos from a browser, a guest's too. Each is made anew by the photo process and stored under a name of its own; the answer is the
//! addresses, and why a photo was left out. With `check=listing` a photo that two models take for a flyer or a contact card is not stored.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::{BoxFuture, sqlx};
use eno_guard::{
    ClientIp, Json, Limit, RateLimiter, error_text, exports, rate_key_for_ip, read_bytes,
};
use eno_photos::ONE_REQUEST;
use eno_trust::{
    ai_guard::PhotoCheckLane,
    image_owner::record_image_owner,
    listing_photo_check::flyer_rule_for,
    listing_photo_refusal::{owns_storefront, photo_check_exempt_for},
    listing_photo_verdict::{
        Confirm, Source, Verdict, VerdictOptions, listing_photo_verdict, remember_photo_key,
    },
    media::{
        IMG_MAX_BYTES, Pixels, PreparedListingImage, PutOptions, img_allowed,
        prepare_listing_image, put_listing_image, sniff_image_type,
    },
};
use futures_util::{StreamExt, stream};
use memchr::{memchr, memmem};
use serde::Serialize;
use serde_json::json;
use tokio::{
    sync::{AcquireError, OwnedSemaphorePermit, Semaphore},
    task::spawn_blocking,
    time::{Instant, timeout_at},
};
use uuid::Uuid;

use super::upload_video_sign::{Door, finished, profile_id};

const PATH: &str = "/api/upload";
/// A person is known: they may go on when the counter fails.
const PER_PERSON: Limit = Limit {
    bucket: "upload-user",
    max: 120,
    window_sec: 3600,
    strict: false,
};
const PER_GUEST: Limit = Limit {
    bucket: "upload-ip",
    max: 30,
    window_sec: 3600,
    strict: true,
};
/// ⛔ Fewer for a guest.
const FILES_OF_PERSON: usize = 8;
const FILES_OF_GUEST: usize = 3;
const MIB: usize = 1024 * 1024;
/// How many MiB of forms are in work at a time; the next one waits, and nginx holds it. A form is there twice
/// while it is put together. One person takes half of it at most.
const ROOM: usize = 34;
/// A form of more MiB than this is in work one at a time, beside that room: it never stands in the queue of the others.
const LARGE: usize = ROOM / 2;
/// The largest form nginx lets through (`client_max_body_size`).
const LARGEST: usize = 64;
/// The same for whoever is not signed in, beside the other: a full one keeps no signed-in person waiting.
const ROOM_OF_GUESTS: usize = 38;
/// How many requests of one address; its next one waits.
const OF_ONE_ADDRESS: usize = 2;
/// And of one person, who then has one of the two photo processes at most. The site's own pages send one after the other.
const OF_ONE_PERSON: usize = 1;
/// For the whole request. Later nobody would hear the answer: the proxy in front gives up after 100 s.
const ANSWER_WITHIN: Duration = Duration::from_secs(95);
const CHECK_DEADLINE: Duration = Duration::from_secs(8);
const AT_ONCE: usize = 4;

/// The most the route promises that many files, and a frame around them, if nginx lets it through. (Next cuts a form at 10 MB.)
const fn max_body(files: usize) -> usize {
    let promised = files * IMG_MAX_BYTES + MIB;
    if promised < LARGEST * MIB {
        promised
    } else {
        LARGEST * MIB
    }
}

/// `pixels`: the photo process, `eno_photos::Photos`, and the same as whoever is not signed in gets it.
pub fn routes<P: Pixels + Send + 'static>(pixels: P, for_guests: P) -> Router<Cx> {
    let door = Arc::new(Door::default());
    let (pixels, for_guests) = (Arc::new(pixels), Arc::new(for_guests));
    let hall = Arc::new(Hall::new());
    let post = async move |State(cx): State<Cx>,
                           Extension(ClientIp(ip)): Extension<ClientIp>,
                           request: Request| {
        let began = Instant::now();
        let caller = door.caller(&cx, &request);
        let answer = async {
            let me = profile_id(caller.as_ref()).await;
            let pixels = if me.is_some() { pixels } else { for_guests };
            take(cx, pixels, &hall, me, &rate_key_for_ip(&ip), request, began).await
        };
        let answer = in_time(began, answer).await.unwrap_or_else(|error| {
            tracing::error!(%error, "[POST /api/upload]");
            error_text(StatusCode::INTERNAL_SERVER_ERROR, "Upload failed")
        });
        finished(caller.as_ref(), answer)
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn in_time<T>(
    began: Instant,
    answer: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    let late = |_| Err(Error::Other("no answer in time".to_owned()));
    let answer = timeout_at(began + ANSWER_WITHIN, answer).await;
    answer.unwrap_or_else(late)
}

/// Who is in work, and with how much.
struct Hall {
    room: Arc<Semaphore>,
    large: Arc<Semaphore>,
    of_guests: Arc<Semaphore>,
    turns: Mutex<HashMap<String, Weak<Semaphore>>>,
}

type Permit = OwnedSemaphorePermit;
/// A turn, and the room or the place of a large form.
type Entered = (Permit, Permit);

impl Hall {
    fn new() -> Self {
        Self {
            room: Arc::new(Semaphore::new(ROOM)),
            large: Arc::new(Semaphore::new(1)),
            of_guests: Arc::new(Semaphore::new(ROOM_OF_GUESTS)),
            turns: Mutex::default(),
        }
    }

    /// Of one person or address first: whoever waits for a turn takes no room from the others.
    async fn enter(&self, who: &str, guest: bool, mib: u32) -> Result<Entered, AcquireError> {
        let turn = self.turns_of(who, guest).acquire_owned().await?;
        let (room, takes) = if guest {
            (&self.of_guests, mib)
        } else if mib as usize > LARGE {
            (&self.large, 1)
        } else {
            (&self.room, mib)
        };
        Ok((turn, room.clone().acquire_many_owned(takes).await?))
    }

    fn turns_of(&self, who: &str, guest: bool) -> Arc<Semaphore> {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = turns.get(who).and_then(Weak::upgrade) {
            return own;
        }
        turns.retain(|_, own| own.strong_count() > 0);
        let turns_at_once = if guest { OF_ONE_ADDRESS } else { OF_ONE_PERSON };
        let own = Arc::new(Semaphore::new(turns_at_once));
        turns.insert(who.to_owned(), Arc::downgrade(&own));
        own
    }
}

async fn take(
    cx: Cx,
    pixels: Arc<impl Pixels + Send + 'static>,
    hall: &Hall,
    me: Option<String>,
    // The key of an address: a visitor holds a whole /64.
    ip: &str,
    request: Request,
    began: Instant,
) -> Result<Response, Error> {
    let allowed = match &me {
        Some(me) => cx.db.check(&PER_PERSON, me).await.allowed,
        None => cx.db.check(&PER_GUEST, ip).await.allowed,
    };
    if !allowed {
        let refused = json!({ "error": "rate_limited", "urls": [], "failed": 0 });
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(refused)).into_response());
    }
    let nothing = json!({ "urls": [], "failed": 0 });
    let boundary = match Shape::of(request.headers()) {
        Some(Shape::Parts(boundary)) => boundary,
        no_files => {
            // Nothing of this body is kept, but nginx sends all of it before it reads an answer.
            let mut body = request.into_body().into_data_stream();
            while let Some(Ok(_)) = body.next().await {}
            let fields = no_files.ok_or_else(|| Error::Other("a body that is no form".to_owned()));
            return fields.map(|_| Json(nothing).into_response());
        }
    };
    let most = match &me {
        Some(_) => FILES_OF_PERSON,
        None => FILES_OF_GUEST,
    };
    let who = me.as_deref().unwrap_or(ip);
    let taken = hall
        .enter(who, me.is_none(), weight(request.headers(), max_body(most)))
        .await
        .map_err(|error| Error::Other(error.to_string()))?;
    let body = read_bytes(request, max_body(most)).await;
    let body = body.map_err(|fault| Error::Other(format!("a form not read: {fault:?}")))?;
    // A large one takes a while, and other requests share this thread.
    let read = spawn_blocking(move || (Form::read(&boundary, &body, most), taken)).await;
    let (form, taken) = read.map_err(|error| Error::Other(error.to_string()))?;
    let form = form.ok_or_else(|| Error::Other("a body that is no form".to_owned()))?;
    if form.sent == 0 {
        return Ok(Json(nothing).into_response());
    }
    // It outlives the visitor, but not for long: it stops before the next photo, and what nobody was told of stays noted for deletion.
    let (db, there) = (cx.db.clone(), Arc::new(()));
    let visitor = Arc::downgrade(&there);
    let done = db.run_to_end(async move {
        let _taken = taken;
        let batch = Batch {
            cx,
            me,
            form,
            visitor,
            unnoted: AtomicBool::new(false),
        };
        let answer = eno_photos::until(began + ONE_REQUEST, batch.store(&*pixels)).await?;
        batch.still_there()?;
        batch.keep(&answer.urls).await?;
        Ok::<_, Error>(answer)
    });
    let answer = done.await;
    drop(there);
    Ok(Json(answer?).into_response())
}

/// The MiB of its room a form takes: what it says of its size, else the most it may have.
fn weight(headers: &HeaderMap, limit: usize) -> u32 {
    let said = headers.get(header::CONTENT_LENGTH);
    let said = said.and_then(|size| size.to_str().ok()?.parse().ok());
    let size = said.map_or(limit, |size: usize| size.min(limit));
    u32::try_from(size.div_ceil(MIB)).unwrap_or(u32::MAX)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct Answer {
    urls: Vec<String>,
    failed: usize,
    /// Why, for each photo left out; those over the limit together.
    reasons: Vec<String>,
    /// With `check=listing`: each file in the order sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    results: Option<Vec<Outcome>>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    Url(String),
    Reason(&'static str),
}

/// Why a photo was left out that the photo process could not finish: nothing is known about it. The pages of the site then say
/// "please try again", as for every reason they have no words for.
const UNAVAILABLE: &str = "unavailable";

struct Batch {
    cx: Cx,
    me: Option<String>,
    form: Form,
    /// Gone when nobody waits for the answer any more.
    visitor: Weak<()>,
    /// A photo could not be noted, so it was not stored: our fault, and not the photo's.
    unnoted: AtomicBool,
}

impl Batch {
    /// ⚠️ An error after some photos were stored takes them along: their notes stay, see [`Batch::noted`].
    fn still_there(&self) -> Result<(), Error> {
        if self.unnoted.load(Relaxed) {
            return Err(Error::Other("a photo without a note".to_owned()));
        }
        let left = || Error::Other("the visitor has left".to_owned());
        self.visitor.upgrade().map(drop).ok_or_else(left)
    }

    /// ⛔ One failure stays, whatever goes well beside it or after it.
    fn remember(&self, noted: &Result<(), Error>) {
        self.unnoted.fetch_or(noted.is_err(), Relaxed);
    }

    /// ⛔ Each name is on the list of files to delete before a byte is stored, so that no file is ever without a note, whatever ends the
    /// request: an error, a visitor who leaves, a service that is stopped. After an hour the sweep looks whether anything shows the file.
    fn noted(&self) -> PutOptions<'_> {
        let before = move |name| -> BoxFuture<'_, Result<(), Error>> {
            Box::pin(async move {
                self.still_there()?;
                let noted = self
                    .change("SELECT public.note_untold_photos($1)", vec![name])
                    .await;
                self.remember(&noted);
                noted
            })
        };
        PutOptions {
            before_upload: Some(Box::new(before)),
            ..PutOptions::default()
        }
    }

    /// Takes the photos the visitor is told of off the list again. ⛔ Before the answer: one that stayed there would be deleted while its
    /// address lies in a form nobody has sent yet.
    async fn keep(&self, urls: &[String]) -> Result<(), Error> {
        let name = |url: &String| url.rsplit('/').next().unwrap_or_default().to_owned();
        let names: Vec<_> = urls.iter().map(name).collect();
        if names.is_empty() {
            return Ok(());
        }
        self.change("SELECT public.keep_told_photos($1)", names)
            .await
    }

    /// The two functions know the names of this route by their form, and say how many they changed.
    async fn change(&self, sql: &'static str, names: Vec<String>) -> Result<(), Error> {
        let count = names.len();
        let changed: i64 = sqlx::query_scalar(sql)
            .bind(names)
            .fetch_one(&self.cx.db)
            .await
            .map_err(eno_db::DbError::from)?;
        if usize::try_from(changed) == Ok(count) {
            return Ok(());
        }
        Err(Error::Other(format!("{changed} of {count} notes: {sql}")))
    }

    async fn store(&self, pixels: &impl Pixels) -> Result<Answer, Error> {
        let form = &self.form;
        // A headshot or a logo is stored without the facts a mark would need.
        let watermark = form.text("kind") != "avatar";
        let most = form.files.len();
        let over = form.sent - most;
        let mut reasons = Vec::new();
        if over > 0 {
            reasons.push(format!("over_cap:{over}"));
            let signed_in = self.me.is_some();
            tracing::warn!(over, most, signed_in, "[POST /api/upload] over the cap");
        }
        let category = form.text("category");
        let answer = if watermark && form.text("check") == "listing" && !self.exempt(category).await
        {
            let flyer_rule = flyer_rule_for(category);
            self.checked(pixels, reasons, flyer_rule).await?
        } else {
            self.plain(pixels, reasons, over, watermark).await?
        };
        if answer.failed > 0 {
            let (failed, of) = (answer.failed, form.sent);
            let (checked, reasons) = (answer.results.is_some(), answer.reasons.join(","));
            tracing::warn!(failed, of, checked, reasons, "[POST /api/upload] rejected");
        }
        Ok(answer)
    }

    /// Where the pass after Publish never looks, nothing is checked here. ⛔ The shop is the browser's word, so it counts only for its owner.
    async fn exempt(&self, category: &str) -> bool {
        let shop = self.form.text("seller");
        let me = self.me.as_deref().and_then(|me| Uuid::parse_str(me).ok());
        let own = owns_storefront(&self.cx.db, me, shop).await;
        let shop = if own { shop } else { "" };
        let subcategory = Some(self.form.text("subcategory")).filter(|text| !text.is_empty());
        photo_check_exempt_for(&self.cx, category, subcategory, shop).await
    }

    /// The photo made anew, or why it is left out. A photo that takes too long or breaks its process costs that photo and not the others.
    async fn made(
        &self,
        pixels: &impl Pixels,
        file: &File,
        watermark: bool,
    ) -> Result<PreparedListingImage, &'static str> {
        match prepare_listing_image(pixels, file.photo()?, watermark).await {
            Ok(made) => made.ok_or("decode"),
            Err(error) => {
                tracing::error!(%error, "[POST /api/upload] a photo left out");
                Err(UNAVAILABLE)
            }
        }
    }

    /// ⛔ When the photo process did none of them the fault is ours, and the answer says so.
    fn some_were_made(made: usize, left_out: &[&str]) -> Result<(), Error> {
        if made == 0 && left_out.contains(&UNAVAILABLE) {
            return Err(Error::Other("no photo could be made".to_owned()));
        }
        Ok(())
    }

    async fn plain(
        &self,
        pixels: &impl Pixels,
        mut reasons: Vec<String>,
        mut failed: usize,
        watermark: bool,
    ) -> Result<Answer, Error> {
        let (mut urls, mut left_out) = (Vec::new(), Vec::new());
        for file in &self.form.files {
            self.still_there()?;
            let stored = match self.made(pixels, file, watermark).await {
                Ok(photo) => self.put(&photo).await?,
                Err(reason) => Outcome::Reason(reason),
            };
            match stored {
                Outcome::Url(url) => {
                    // The check of a teacher's photo is only for whoever uploaded it.
                    if let Some(me) = self.me.as_deref().filter(|_| !watermark) {
                        record_image_owner(&self.cx, &url, me).await;
                    }
                    urls.push(url);
                }
                Outcome::Reason(reason) => {
                    failed += 1;
                    left_out.push(reason);
                }
            }
        }
        Self::some_were_made(urls.len(), &left_out)?;
        reasons.extend(left_out.into_iter().map(str::to_owned));
        Ok(Answer {
            urls,
            failed,
            reasons,
            results: None,
        })
    }

    /// Only two reads that agree refuse a photo. Whatever else happens it is stored, and the pass after Publish decides.
    async fn checked(
        &self,
        pixels: &impl Pixels,
        mut reasons: Vec<String>,
        flyer_rule: bool,
    ) -> Result<Answer, Error> {
        let mut results = vec![Outcome::Reason("over_cap"); self.form.sent];
        let mut prepared: Vec<(usize, PreparedListingImage)> = Vec::new();
        let mut left_out = Vec::new();
        for (i, file) in self.form.files.iter().enumerate() {
            self.still_there()?;
            let photo = self.made(pixels, file, true).await;
            match photo {
                Ok(photo) => prepared.push((i, photo)),
                Err(reason) => {
                    left_out.push(reason);
                    results[i] = Outcome::Reason(reason);
                }
            }
        }
        Self::some_were_made(prepared.len(), &left_out)?;
        let mut options = VerdictOptions::new(PhotoCheckLane::Upload, flyer_rule);
        options.confirm = Some(Confirm::Parallel);
        options.deadline = Some(CHECK_DEADLINE);
        // ⛔ A guest never causes a paid read.
        options.cache_only = self.me.is_none();
        options.charge_account.clone_from(&self.me);
        let ask = |photo: &PreparedListingImage| {
            let source = Source {
                sha: Some(photo.sha256.clone()),
                key: None,
                bytes: Some(photo.out.clone()),
            };
            listing_photo_verdict(&self.cx, source, options.clone())
        };
        let asked: Vec<_> = prepared.iter().map(|(_, photo)| ask(photo)).collect();
        let verdicts: Vec<Verdict> = stream::iter(asked).buffered(AT_ONCE).collect().await;
        // Each is stored after its own verdict alone, but they need not wait for one another.
        let store = |photo, verdict| async move {
            match verdict {
                Verdict::Refused {
                    rule,
                    confirmed: true,
                    ..
                } => Ok(Outcome::Reason(refused(rule))),
                _ => self.put(photo).await,
            }
        };
        let photos = prepared.iter().zip(verdicts);
        let stored: Vec<_> = photos.map(|((_, photo), v)| store(photo, v)).collect();
        // All of them end before an error is told: none is broken off half way.
        let stored: Vec<Result<Outcome, Error>> =
            stream::iter(stored).buffered(AT_ONCE).collect().await;
        for ((i, _), outcome) in prepared.iter().zip(stored) {
            results[*i] = outcome?;
        }
        let mut urls = Vec::new();
        for result in &results {
            match result {
                Outcome::Url(url) => urls.push(url.clone()),
                Outcome::Reason("over_cap") => {}
                Outcome::Reason(reason) => reasons.push((*reason).to_owned()),
            }
        }
        Ok(Answer {
            failed: self.form.sent - urls.len(),
            urls,
            reasons,
            results: Some(results),
        })
    }

    async fn put(&self, photo: &PreparedListingImage) -> Result<Outcome, Error> {
        self.still_there()?;
        let storage = self.cx.storage.as_ref();
        let Some(stored) = put_listing_image(storage, photo, self.noted()).await? else {
            return Ok(Outcome::Reason("decode"));
        };
        // What is known of these bytes is found by the new name, too.
        remember_photo_key(&self.cx.db, &stored.key, &photo.sha256).await;
        Ok(Outcome::Url(stored.url))
    }
}

const fn refused(rule: eno_trust::listing_photo_verdict::Rule) -> &'static str {
    use eno_trust::listing_photo_verdict::Rule;
    match rule {
        Rule::Flyer => "photo_flyer",
        Rule::Contact => "photo_contact",
    }
}

// ── The form ──

/// A file of a form.
#[derive(Clone, Debug, PartialEq, Eq)]
struct File {
    /// What the form calls it, in small letters; empty when nobody can say.
    kind: String,
    bytes: Bytes,
}

impl File {
    /// The photo, or why it is none. ⛔ Its bytes are looked at before the photo process sees one: that also reads SVG, GIF, TIFF and AVIF.
    fn photo(&self) -> Result<&[u8], &'static str> {
        let size = self.bytes.len();
        let reason = if !img_allowed(&self.kind) {
            "type"
        } else if size == 0 {
            "empty"
        } else if size > IMG_MAX_BYTES {
            "size"
        } else if sniff_image_type(&self.bytes).is_none() {
            "type"
        } else {
            return Ok(&self.bytes);
        };
        // The name of a file can say who took it: it stays out of the log.
        let head = self.bytes.iter().take(8).map(|b| format!("{b:02x}"));
        let head: String = head.collect();
        tracing::warn!(
            reason,
            kind = self.kind,
            size,
            head,
            "[POST /api/upload] rejected file"
        );
        Err(reason)
    }
}

/// How `await req.formData()` finds the fields of a body, as Bun does it.
enum Shape {
    /// `application/x-www-form-urlencoded`: any text is one, and none has a file.
    Texts,
    /// `multipart/form-data`, with the boundary.
    Parts(Vec<u8>),
}

impl Shape {
    /// None where Bun throws.
    fn of(headers: &HeaderMap) -> Option<Self> {
        let kind = headers.get(header::CONTENT_TYPE)?.as_bytes();
        let small = kind.to_ascii_lowercase();
        let says = |what: &[u8]| memmem::find(&small, what).is_some();
        if says(b"application/x-www-form-urlencoded") {
            return Some(Self::Texts);
        }
        if !says(b"multipart/form-data") {
            return None;
        }
        boundary(kind).map(|boundary| Self::Parts(boundary.to_vec()))
    }
}

/// The texts the route asks for.
const TEXTS: [&str; 5] = ["kind", "check", "category", "subcategory", "seller"];
/// Bytes of a text that are kept. What is longer is a value nobody knows, and its beginning is one too: the answer is the same.
const LONGEST_TEXT: usize = 1024;

/// What the route asks of a form. ⛔ Never a list of all its fields.
#[derive(Debug, Default)]
struct Form {
    /// The first of `form.getAll('files')`, as many as the caller may send.
    files: Vec<File>,
    /// How many there were.
    sent: usize,
    texts: Vec<(&'static str, String)>,
}

impl Form {
    /// None where Bun throws.
    fn read(boundary: &[u8], body: &Bytes, most: usize) -> Option<Self> {
        let mut form = Self::default();
        multipart(boundary, body, |name, field| match field {
            Field::File { kind, bytes } if name == b"files" => {
                form.sent += 1;
                if form.files.len() < most {
                    let bytes = body.slice_ref(bytes);
                    form.files.push(File { kind, bytes });
                }
            }
            field => form.keep(name, &field),
        })?;
        Some(form)
    }

    /// The first of a name counts.
    fn keep(&mut self, name: &[u8], field: &Field<'_>) {
        let asked = TEXTS.into_iter().find(|asked| asked.as_bytes() == name);
        let known = |asked: &&str| self.texts.iter().any(|(known, _)| known == asked);
        if let Some(name) = asked.filter(|asked| !known(asked)) {
            let text = match field {
                Field::Text(text) => {
                    let kept = &text[..text.len().min(LONGEST_TEXT)];
                    String::from_utf8_lossy(kept).into_owned()
                }
                // It is no text, but it is something.
                Field::File { .. } => "[object File]".to_owned(),
            };
            self.texts.push((name, text));
        }
    }

    /// `String(form.get(name) || '')`
    fn text(&self, name: &str) -> &str {
        let text = self.texts.iter().find(|(known, _)| *known == name);
        text.map_or("", |(_, text)| text)
    }
}

/// The value of the parameter, which may be empty; None if the header ends at its `=`. Quotes count until it is found, and in it a `;`
/// ends it all the same.
fn boundary(kind: &[u8]) -> Option<&[u8]> {
    let (mut quoted, mut escaped) = (false, false);
    let mut parameters = kind.split(|byte| {
        if escaped {
            escaped = false;
        } else if quoted && *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            quoted = !quoted;
        }
        *byte == b';' && !quoted
    });
    parameters.next();
    let value = parameters.find_map(|parameter| {
        let (name, value) = parameter
            .trim_ascii_start()
            .split_at_checked(b"boundary=".len())?;
        name.eq_ignore_ascii_case(b"boundary=").then_some(value)
    })?;
    if value.is_empty() {
        parameters.next()?;
    }
    let value = value.split(|byte| *byte == b';').next()?;
    let bare = match value.strip_prefix(b"\"") {
        Some(rest) => rest.strip_suffix(b"\"")?,
        None => value,
    };
    (bare.len() <= 72).then_some(bare)
}

enum Field<'a> {
    Text(&'a [u8]),
    File { kind: String, bytes: &'a [u8] },
}

/// Each field of the body in its order. None where Bun throws, and then those before count for nothing.
fn multipart<'a>(
    boundary: &[u8],
    body: &'a [u8],
    mut each: impl FnMut(&'a [u8], Field<'a>),
) -> Option<()> {
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(memmem::find(part, b"\r\n\r\n")?);
        let mut said = Head::default();
        for line in pieces(head, b"\r\n") {
            let (name, value) = line.split_at(memchr(b':', line)?);
            if name.eq_ignore_ascii_case(b"content-disposition") {
                said.disposition(&value[1..]);
            } else if name.eq_ignore_ascii_case(b"content-type") && said.kind.is_none() {
                said.kind = media_type(&value[1..]);
            }
        }
        if said.name.is_empty() {
            continue;
        }
        let value = &value[4..];
        let value = value.strip_suffix(b"\r\n").unwrap_or(value);
        let field = match said.file {
            None => Field::Text(value),
            Some(name) => Field::File {
                kind: file_type(said.kind, name, value),
                bytes: value,
            },
        };
        each(said.name, field);
    }
    Some(())
}

/// None for one that names nothing or has a character no media type has.
fn media_type(value: &[u8]) -> Option<String> {
    let value = trim(value, b" ;\t");
    let plain = value.iter().all(|b| (0x20..=0x7e).contains(b));
    let text = std::str::from_utf8(value).ok()?;
    (plain && !text.is_empty()).then(|| text.to_ascii_lowercase())
}

/// Bun keeps a string of up to eight bytes in place, where a NUL ends it. A longer one, and one of eight whose last byte is not ASCII, stays
/// whole.
fn kept(value: &[u8]) -> &[u8] {
    let in_place = value.len() < 8 || (value.len() == 8 && value[7].is_ascii());
    let end = memchr(0, value).filter(|_| in_place);
    &value[..end.unwrap_or(value.len())]
}

/// What the form says, else the ending of the name, else the first bytes. ⚠️ Bun knows a thousand endings; of a file without a type only
/// those of a photo are known here, and the rest are judged by their bytes.
fn file_type(said: Option<String>, name: &[u8], bytes: &[u8]) -> String {
    use eno_trust::media::ImageType;
    if let Some(said) = said.filter(|said| !said.starts_with("application/octet-stream")) {
        return said;
    }
    let name = name.rsplit(|b| *b == b'/').next().unwrap_or_default();
    // A dot in front makes no ending.
    let dot = name.iter().rposition(|b| *b == b'.').filter(|at| *at > 0);
    let ending = dot.map_or(&[][..], |at| &name[at + 1..]);
    let by_name = match &*ending.to_ascii_lowercase() {
        b"jpg" | b"jpeg" | b"jpe" => Some(ImageType::Jpeg),
        b"png" => Some(ImageType::Png),
        b"webp" => Some(ImageType::Webp),
        _ => None,
    };
    // By its bytes Bun knows no WebP.
    let by_bytes = || sniff_image_type(bytes).filter(|kind| *kind != ImageType::Webp);
    let kind = by_name.or_else(by_bytes);
    kind.map(ImageType::mime).unwrap_or_default().to_owned()
}

/// `text.split(mark)`
fn pieces<'a>(text: &'a [u8], mark: &[u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = memmem::find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Head<'a> {
    name: &'a [u8],
    file: Option<&'a [u8]>,
    kind: Option<String>,
}

impl<'a> Head<'a> {
    fn disposition(&mut self, line: &'a [u8]) {
        let mut rest = trim(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = trim(parameters, b" \t");
        }
        while let Some(at) = memchr(b'=', rest) {
            let key = trim(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            let value = kept(&rest[..end]);
            if key.eq_ignore_ascii_case(b"name") {
                self.name = value;
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = Some(value);
            }
            if self.file.is_some() && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = memchr(b';', rest) else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

fn trim<'a>(text: &'a [u8], what: &[u8]) -> &'a [u8] {
    let kept = |byte: &u8| !what.contains(byte);
    let start = text.iter().position(kept).unwrap_or(text.len());
    let end = text.iter().rposition(kept).map_or(start, |last| last + 1);
    &text[start..end]
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;

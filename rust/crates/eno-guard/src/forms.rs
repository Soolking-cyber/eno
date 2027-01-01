//! Large forms with photos: how many are in memory at a time, and how many of one visitor.
//!
//! ⛔ The memory of the container is counted by it, so every route that takes a form of more than a few megabytes enters the one [`Hall`] of the
//! process, [`Hall::of_all`]: `/api/upload`, the two uploads of a seller (`/api/seller/identity/documents`,
//! `/api/seller/verification/documents`) and the photos that a model reads (`/api/ai/classify`, `/api/ai/visual-search`). Outside it
//! stand the photo of a partner's key (`/api/v1/media`) and that of a teacher's room (`/api/classroom/backgrounds`): each is read only for somebody
//! the route knows. `layer.rs` says what the guard lets through.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, LazyLock, Mutex, PoisonError, Weak},
    time::Duration,
};

use axum::http::{HeaderMap, header};
use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

pub const MIB: usize = 1024 * 1024;
/// How many MiB of forms are in work at a time; the next one waits, and nginx holds it. A form is there twice
/// while it is put together. One person takes half of it at most.
const ROOM: usize = 34;
/// A form of more MiB than this is in work one at a time, beside that room: it never stands in the queue of the others.
const LARGE: usize = ROOM / 2;
/// The largest form nginx lets through (`client_max_body_size`), in bytes.
pub const LARGEST_FORM: usize = 64 * MIB;
/// The same as the room for whoever is not signed in, beside the other: a full one keeps no signed-in person waiting.
pub const ROOM_OF_GUESTS: usize = 38;
/// How many requests of one address; its next one waits.
const OF_ONE_ADDRESS: usize = 2;
/// And of one person, who then has one of the two photo processes at most. The site's own pages send one after the other.
const OF_ONE_PERSON: usize = 1;
/// For the whole request. Later nobody would hear the answer: the proxy in front gives up after 100 s.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(95);

/// Who is in work, and with how much.
pub struct Hall {
    room: Arc<Semaphore>,
    large: Arc<Semaphore>,
    of_guests: Arc<Semaphore>,
    turns: Mutex<HashMap<String, Weak<Semaphore>>>,
}

/// A turn, and the room or the place of a large form. ⛔ Kept for as long as anything of the form is in memory.
#[derive(Debug)]
pub struct Entered {
    _turn: OwnedSemaphorePermit,
    _room: OwnedSemaphorePermit,
}

impl fmt::Debug for Hall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hall")
    }
}

impl Hall {
    /// The one of the process.
    #[must_use]
    pub fn of_all() -> &'static Self {
        static ALL: LazyLock<Hall> = LazyLock::new(Hall::new);
        &ALL
    }

    fn new() -> Self {
        Self {
            room: Arc::new(Semaphore::new(ROOM)),
            large: Arc::new(Semaphore::new(1)),
            of_guests: Arc::new(Semaphore::new(ROOM_OF_GUESTS)),
            turns: Mutex::default(),
        }
    }

    /// Of one person or address first: whoever waits for a turn takes no room from the others. `who`: the id of the profile, the same for every
    /// route, or the key of an address. `mib`: [`weight`].
    ///
    /// # Errors
    /// Never: no semaphore here is closed.
    pub async fn enter(&self, who: &str, guest: bool, mib: u32) -> Result<Entered, AcquireError> {
        let turn = self.turns_of(who, guest).acquire_owned().await?;
        let (room, takes) = if guest {
            (&self.of_guests, mib)
        } else if mib as usize > LARGE {
            (&self.large, 1)
        } else {
            (&self.room, mib)
        };
        Ok(Entered {
            _turn: turn,
            _room: room.clone().acquire_many_owned(takes).await?,
        })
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

/// The MiB of its room a form takes: what it says of its size, else the most it may have, `limit` in bytes.
#[must_use]
pub fn weight(headers: &HeaderMap, limit: usize) -> u32 {
    let said = headers.get(header::CONTENT_LENGTH);
    let said = said.and_then(|size| size.to_str().ok()?.parse().ok());
    let size = said.map_or(limit, |size: usize| size.min(limit));
    u32::try_from(size.div_ceil(MIB)).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use tokio::time::timeout;

    use super::*;

    const SOON: Duration = Duration::from_millis(50);
    const LARGEST: u32 = 64;

    /// The third request of one address waits, holds no room, and keeps nobody else out.
    #[tokio::test]
    async fn two_uploads_of_one_visitor_at_a_time() {
        let hall = Hall::new();
        let first = hall.enter("a", true, 20).await.unwrap();
        let second = hall.enter("a", true, 1).await.unwrap();
        assert!(timeout(SOON, hall.enter("a", true, 1)).await.is_err());
        assert_eq!(hall.of_guests.available_permits(), ROOM_OF_GUESTS - 21);
        drop(hall.enter("b", true, 10).await.unwrap());
        drop(first);
        drop(hall.enter("a", true, 1).await.unwrap());
        drop(second);
        drop(hall.enter("c", true, 1).await.unwrap());
        assert_eq!(hall.turns.lock().unwrap().len(), 1);
    }

    /// Somebody signed in sends the largest forms there are, and a second person does too: everybody else goes on.
    #[tokio::test]
    async fn large_forms_keep_nobody_else_waiting() {
        let hall = Hall::new();
        let _first = hall.enter("a", false, LARGEST).await.unwrap();
        let mut next = Box::pin(hall.enter("a", false, 1));
        let mut second = Box::pin(hall.enter("b", false, LARGEST));
        assert!(timeout(SOON, &mut next).await.is_err());
        assert!(timeout(SOON, &mut second).await.is_err());
        // Beside them there is room for two more, whoever came first.
        let small = u32::try_from(LARGE).unwrap();
        let c = timeout(SOON, hall.enter("c", false, small)).await;
        let d = timeout(SOON, hall.enter("d", false, small)).await;
        assert!(c.unwrap().is_ok() && d.unwrap().is_ok());
    }

    /// Two guests with the largest form: the second waits, and a person's form of any size does not.
    #[tokio::test]
    async fn guests_have_a_room_of_their_own() {
        let hall = Hall::new();
        let _first = hall.enter("a", true, 37).await.unwrap();
        assert!(timeout(SOON, hall.enter("b", true, 37)).await.is_err());
        let person = timeout(SOON, hall.enter("c", false, LARGEST)).await;
        drop(person.unwrap().unwrap());
    }
}

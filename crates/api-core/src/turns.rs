//! Who is busy with which row, where the database cannot see to it.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use tokio::{
    sync::{Mutex as Queue, OwnedMutexGuard},
    time::timeout,
};
use uuid::Uuid;

/// How long somebody waits for their turn. A request may take longer than this, so there is time left
/// to say that it did not come.
const PATIENCE: Duration = Duration::from_secs(20);

/// Every row that somebody is busy with, and the queue for it.
///
/// The whole program shares it, and it knows nothing of another one. An installation has one that serves
/// the API. Whoever starts a second has to keep this in the database first.
static BUSY: Mutex<BTreeMap<Uuid, Weak<Queue<()>>>> = Mutex::new(BTreeMap::new());

/// Somebody's turn with a row. It is over when this is dropped.
pub(crate) struct Turn {
    _place: OwnedMutexGuard<()>,
    /// Somebody else was busy with the row when this one asked for it.
    pub after_somebody: bool,
}

/// Waits for a turn with a row. There is none when somebody else is busy with it for too long.
pub(crate) async fn turn(row: Uuid) -> Option<Turn> {
    let queue = {
        let mut busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        // A queue is there for as long as somebody is busy with the row or waits for it.
        busy.retain(|_, queue| queue.strong_count() > 0);
        let queue = busy.get(&row).and_then(Weak::upgrade).unwrap_or_default();
        busy.insert(row, Arc::downgrade(&queue));
        queue
    };
    let free = Arc::clone(&queue).try_lock_owned().ok();
    let after_somebody = free.is_none();
    let place = match free {
        Some(place) => place,
        None => timeout(PATIENCE, queue.lock_owned()).await.ok()?,
    };
    Some(Turn {
        _place: place,
        after_somebody,
    })
}

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tokio::sync::Notify;

/// Longer than any healthy tick: a stuck one must not leave the players without packets.
const LONGEST_WAIT: Duration = Duration::from_millis(100);

/// Lets a connection's writer sleep while the tick is still queuing packets for it.
///
/// Nothing is flushed to the player before the tick ends, so waking the writer for each packet
/// only costs thread switches. With this it wakes up once and finds them all.
#[derive(Default)]
pub struct TickHold {
    held: AtomicBool,
    hurry: AtomicBool,
    released: Notify,
}

impl TickHold {
    /// The tick starts.
    pub fn hold(&self) {
        self.held.store(true, Ordering::Release);
    }

    /// The tick is over.
    pub fn release(&self) {
        self.held.store(false, Ordering::Release);
        self.released.notify_one();
    }

    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }

    /// Somebody is waiting for what it has just queued, so the writer goes on without the tick.
    pub fn hurry(&self) {
        self.hurry.store(true, Ordering::Release);
        self.released.notify_one();
    }

    /// Returns when the tick ends or somebody is in a hurry; at once if there is no tick running.
    pub async fn wait(&self) {
        let released = async {
            // A permit may be left from a tick nobody waited for.
            while self.is_held() && !self.hurry.swap(false, Ordering::AcqRel) {
                self.released.notified().await;
            }
        };
        let _ = tokio::time::timeout(LONGEST_WAIT, released).await;
    }
}

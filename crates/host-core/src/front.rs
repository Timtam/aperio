//! Whether somebody has the app in front of them. A desktop's app is there for as long as
//! it runs, also hidden; a phone's comes and goes, and while it is away the system decides
//! when it may run at all.

use chrono::{DateTime, Utc};
use tokio::sync::watch;

/// The time somebody has it in front, or the one after it.
#[derive(Clone, Copy)]
struct Stay {
    in_front: bool,
    /// When it came, or went.
    since: DateTime<Utc>,
    /// Counts them: whoever was busy meanwhile sees by it that the app was away.
    number: u64,
}

/// Says it.
pub struct Front(watch::Sender<Stay>);

/// Hears it. Each part of the host that does something by itself has one of its own.
pub struct FrontWatch {
    stays: watch::Receiver<Stay>,
    /// The stay this one knows of.
    seen: u64,
}

impl Front {
    pub fn new(in_front: bool) -> Self {
        Self(watch::Sender::new(Stay {
            in_front,
            since: Utc::now(),
            number: 0,
        }))
    }

    /// When the app came to the front it is in. Now, where it is not there yet: whoever asks
    /// is about to bring it.
    pub fn since(&self) -> DateTime<Utc> {
        let stay = *self.0.borrow();
        match stay.in_front {
            true => stay.since,
            false => Utc::now(),
        }
    }

    pub fn is(&self) -> bool {
        self.0.borrow().in_front
    }

    pub fn set(&self, in_front: bool) {
        self.0.send_if_modified(|stay| {
            let is_another = stay.in_front != in_front;
            stay.number += u64::from(is_another && in_front);
            if is_another {
                stay.since = Utc::now();
            }
            stay.in_front = in_front;
            is_another
        });
    }

    pub fn watch(&self) -> FrontWatch {
        let stays = self.0.subscribe();
        let seen = stays.borrow().number;
        FrontWatch { stays, seen }
    }
}

impl FrontWatch {
    /// Whether it is there, and was since [`Self::until`] saw it come.
    pub fn is(&self) -> bool {
        let stay = *self.stays.borrow();
        stay.in_front && stay.number == self.seen
    }

    /// Until it is in front, or is not. At once where it stands like that already, and
    /// where it went away unseen: then it is back in another stay.
    pub async fn until(&mut self, in_front: bool) {
        let seen = self.seen;
        let is_there = |stay: &Stay| stay.in_front && (in_front || stay.number == seen);
        let stay = self.stays.wait_for(|stay| is_there(stay) == in_front).await;
        match stay.map(|stay| *stay) {
            Ok(stay) if in_front => self.seen = stay.number,
            Ok(_) => {}
            // Nobody is left who would say otherwise.
            Err(_) => std::future::pending().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    async fn at_once(watch: &mut FrontWatch, in_front: bool) -> bool {
        tokio::time::timeout(Duration::from_millis(20), watch.until(in_front))
            .await
            .is_ok()
    }

    #[tokio::test]
    async fn it_is_waited_for_from_where_it_stands() {
        let front = Front::new(false);
        let mut watch = front.watch();
        assert!(!watch.is());
        assert!(at_once(&mut watch, false).await);
        assert!(!at_once(&mut watch, true).await);
        front.set(true);
        assert!(front.is() && !watch.is(), "nobody waited for it to come");
        assert!(at_once(&mut watch, true).await);
        assert!(watch.is());
        assert!(!at_once(&mut watch, false).await);
        // Whoever said it is gone, and it stays as it is.
        drop(front);
        assert!(at_once(&mut watch, true).await);
        assert!(!at_once(&mut watch, false).await);
    }

    #[test]
    fn it_is_known_since_when() {
        let front = Front::new(true);
        let first = front.since();
        front.set(true);
        assert_eq!(front.since(), first);
        front.set(false);
        assert!(front.since() >= first, "nobody has it in front");
        let away = Utc::now();
        front.set(true);
        assert!(front.since() >= away);
        assert_eq!(front.since(), front.since());
    }

    #[tokio::test]
    async fn an_absence_nobody_saw_ended_the_stay() {
        let front = Front::new(true);
        let mut watch = front.watch();
        front.set(true);
        assert!(watch.is(), "said twice, it is one stay");
        front.set(false);
        front.set(true);
        assert!(!watch.is());
        assert!(at_once(&mut watch, false).await);
        assert!(at_once(&mut watch, true).await);
        assert!(watch.is());
        assert!(!at_once(&mut watch, false).await);
    }
}

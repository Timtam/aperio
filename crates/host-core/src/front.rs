//! Whether somebody has the app in front of them. A desktop's app is there for as long as
//! it runs, also hidden; a phone's comes and goes, and while it is away the system decides
//! when it may run at all.

use tokio::sync::watch;

/// Says it.
pub struct Front(watch::Sender<bool>);

/// Hears it. Each part of the host that does something by itself has one of its own.
pub struct FrontWatch(watch::Receiver<bool>);

impl Front {
    pub fn new(in_front: bool) -> Self {
        Self(watch::Sender::new(in_front))
    }

    pub fn is(&self) -> bool {
        *self.0.borrow()
    }

    pub fn set(&self, in_front: bool) {
        self.0.send_replace(in_front);
    }

    pub fn watch(&self) -> FrontWatch {
        FrontWatch(self.0.subscribe())
    }
}

impl FrontWatch {
    pub fn is(&self) -> bool {
        *self.0.borrow()
    }

    /// Until it is in front, or is not: at once where it stands like that already.
    pub async fn until(&mut self, in_front: bool) {
        if self.0.wait_for(|now| *now == in_front).await.is_err() {
            // Nobody is left who would say otherwise.
            std::future::pending::<()>().await;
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
        assert!(front.is() && watch.is());
        assert!(at_once(&mut watch, true).await);
        assert!(!at_once(&mut watch, false).await);
        // Whoever said it is gone, and it stays as it is.
        drop(front);
        assert!(at_once(&mut watch, true).await);
        assert!(!at_once(&mut watch, false).await);
    }
}

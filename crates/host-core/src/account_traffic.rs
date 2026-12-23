//! Who of an account's callers asks its provider next, and when (E2, E3, Toni
//! 2026-12-19; stage 4-4, `DESIGN-write-operations.md` §9.4.5). It is kept per
//! account in memory, for every handle on one database ([`DbHandle::traffic`]).
//!
//! **The pace.** Every provider call at the registry takes its turn here first
//! ([`crate::gate_observer`]): no two begin closer together than the gap the
//! adapter declares in its manifest, and what nobody waits for keeps the longer
//! one a busy answer leaves behind ([`cal_core::pace`]). Your own calls go before
//! those of the queue, and these before a refresh ([`Rank`]).
//!
//! **The lane.** While the queue sends the changes of an account, a refresh does
//! not read it, and the other way round. A read beside a change would be dropped,
//! as it may be from before it. A read takes the lane only as it begins, and shares
//! it with the others of its pass: a change waits for no more than those on their
//! way. What you do yourself takes no lane, nor does what a view reads anew.
//!
//! [`DbHandle::traffic`]: crate::db::DbHandle::traffic

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cal_core::pace::Pace;
use tokio::sync::{Notify, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use tokio::time::Instant;

/// Who asks, the first to go first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rank {
    /// You changed something, and wait for the answer.
    Save,
    /// Something you opened is read, and you wait for it.
    Look,
    /// The queue sends a change that waited.
    Queue,
    /// What is shown already is read anew.
    Refresh,
}

impl Rank {
    /// Whether nobody waits for the answer: such a call keeps the longer gap after
    /// a busy answer.
    fn has_time(self) -> bool {
        matches!(self, Self::Queue | Self::Refresh)
    }
}

/// For whom the calls of a task are made.
#[derive(Debug, Clone, Copy)]
struct Asking {
    rank: Rank,
    /// You asked for it: a wait the provider named does not hold it (E10, G5, G13).
    by_hand: bool,
    /// Not while the changes of the account are being sent.
    in_lane: bool,
}

tokio::task_local! {
    static ASKING: Asking;
}

/// The provider calls of `calls` are the queue's.
pub(crate) async fn for_the_queue<T>(by_hand: bool, calls: impl Future<Output = T>) -> T {
    ask_as(Rank::Queue, by_hand, false, calls).await
}

/// The provider calls of `calls` are those of a refresh of the account.
pub(crate) async fn for_a_refresh<T>(by_hand: bool, calls: impl Future<Output = T>) -> T {
    ask_as(Rank::Refresh, by_hand, true, calls).await
}

/// The provider calls of `calls` read anew what a view shows already.
pub(crate) async fn for_a_view<T>(calls: impl Future<Output = T>) -> T {
    ask_as(Rank::Refresh, false, false, calls).await
}

/// The provider calls of `calls` are waited for, though nobody pressed anything:
/// they go like what you open, and a wait the provider named holds them (G1).
pub(crate) async fn for_something_waited_for<T>(calls: impl Future<Output = T>) -> T {
    ask_as(Rank::Look, false, false, calls).await
}

async fn ask_as<T>(rank: Rank, by_hand: bool, in_lane: bool, calls: impl Future<Output = T>) -> T {
    let asking = Asking {
        rank,
        by_hand,
        in_lane,
    };
    ASKING.scope(asking, calls).await
}

/// Whether a call made here heeds a wait the provider names while it waits for its
/// turn.
#[cfg(test)]
pub(crate) fn heeds_a_wait() -> bool {
    ASKING.try_with(|asking| !asking.by_hand).unwrap_or(false)
}

/// The traffic of every account on one database.
#[derive(Default)]
pub struct Traffic {
    accounts: Mutex<HashMap<String, Arc<AccountTraffic>>>,
}

impl Traffic {
    pub(crate) fn of(&self, account: &str) -> Arc<AccountTraffic> {
        let mut accounts = self.accounts.lock().unwrap_or_else(|e| e.into_inner());
        accounts.entry(account.to_owned()).or_default().clone()
    }
}

/// The traffic of one account.
pub(crate) struct AccountTraffic {
    lane: Arc<RwLock<()>>,
    since: Instant,
    queue: Mutex<Waiting>,
    /// Somebody went, or gave up waiting.
    moved: Notify,
}

impl Default for AccountTraffic {
    fn default() -> Self {
        Self {
            lane: Arc::default(),
            since: Instant::now(),
            queue: Mutex::new(Waiting {
                pace: Pace::new(0),
                began_ms: None,
                places: BTreeSet::new(),
                came: 0,
            }),
            moved: Notify::new(),
        }
    }
}

struct Waiting {
    pace: Pace,
    /// When the last call began.
    began_ms: Option<u64>,
    /// Who waits for a turn: by rank, then in the order they came.
    places: BTreeSet<(Rank, u64)>,
    came: u64,
}

/// A call that may begin. It is kept until the answer is there.
#[derive(Debug)]
pub(crate) struct Turn {
    /// When it begins, on the account's own clock.
    pub(crate) began_ms: u64,
    /// Whether the provider may have named a wait since the caller looked, and
    /// the call is one that heeds it.
    pub(crate) look_at_the_gate: bool,
    /// The lane, where the call is one that takes it.
    _lane: Option<Reads>,
}

type Reads = OwnedRwLockReadGuard<()>;

enum Next {
    Goes(u64, Option<Reads>),
    After(Duration),
    Behind,
    /// Its turn has come, but the changes of the account are being sent, or are
    /// about to be.
    NotInLane,
}

impl AccountTraffic {
    /// Its adapter was registered, and declares `gap_ms`. What was known of the
    /// provider was about the one before.
    pub(crate) fn declare(&self, gap_ms: u32) {
        self.waiting().pace = Pace::new(gap_ms);
    }

    #[cfg(test)]
    pub(crate) fn declared_ms(&self) -> u32 {
        self.waiting().pace.declared_ms()
    }

    /// The lane, for the changes that waited.
    pub(crate) async fn to_send(&self) -> OwnedRwLockWriteGuard<()> {
        Arc::clone(&self.lane).write_owned().await
    }

    /// The lane, for one read of a refresh. Whoever wants to send goes before the
    /// next one.
    pub(crate) async fn to_read(&self) -> OwnedRwLockReadGuard<()> {
        Arc::clone(&self.lane).read_owned().await
    }

    /// Wait until a call may begin. Its rank is `own`, unless it is made for the
    /// queue or a refresh.
    pub(crate) async fn turn(&self, own: Rank) -> Turn {
        let asking = ASKING.try_with(|asking| *asking).unwrap_or(Asking {
            rank: own,
            by_hand: true,
            in_lane: false,
        });
        let mut place = self.queue_up(asking.rank);
        let mut waited = false;
        loop {
            let moved = self.moved.notified();
            tokio::pin!(moved);
            // Whoever goes between the look below and the wait is heard, too.
            moved.as_mut().enable();
            match self.next(place.at, asking.in_lane) {
                Next::Goes(began_ms, lane) => {
                    return Turn {
                        began_ms,
                        look_at_the_gate: waited && !asking.by_hand,
                        _lane: lane,
                    }
                }
                Next::After(wait) => tokio::time::sleep(wait).await,
                Next::Behind => moved.await,
                Next::NotInLane => {
                    // Its place is another's until then.
                    drop(place);
                    drop(self.to_read().await);
                    place = self.queue_up(asking.rank);
                }
            }
            waited = true;
        }
    }

    /// The provider was busy for a call that began at `began_ms`; `None` for one
    /// that began just now.
    pub(crate) fn turned_away(&self, began_ms: Option<u64>) {
        let now = self.now_ms();
        let mut waiting = self.waiting();
        waiting.pace.turned_away(began_ms.unwrap_or(now), now);
    }

    /// The provider answered a call that began at `began_ms`.
    pub(crate) fn answered(&self, began_ms: u64) {
        self.waiting().pace.answered(began_ms);
    }

    fn queue_up(&self, rank: Rank) -> Place<'_> {
        let mut waiting = self.waiting();
        waiting.came += 1;
        let at = (rank, waiting.came);
        waiting.places.insert(at);
        Place { traffic: self, at }
    }

    /// Whether the one at `place` goes now, and `in_lane` where it takes that. Then
    /// the next one waits for the gap.
    fn next(&self, place: (Rank, u64), in_lane: bool) -> Next {
        let now = self.now_ms();
        let mut waiting = self.waiting();
        if waiting.places.first() != Some(&place) {
            return Next::Behind;
        }
        let gap = if place.0.has_time() {
            waiting.pace.gap_ms()
        } else {
            waiting.pace.declared_ms()
        };
        let from = waiting.began_ms.map_or(0, |began| began + u64::from(gap));
        if now < from {
            return Next::After(Duration::from_millis(from - now));
        }
        let lane = match in_lane.then(|| Arc::clone(&self.lane).try_read_owned()) {
            Some(Err(_)) => return Next::NotInLane,
            Some(Ok(lane)) => Some(lane),
            None => None,
        };
        waiting.began_ms = Some(now);
        Next::Goes(now, lane)
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A place among those that wait, until it is dropped.
struct Place<'a> {
    traffic: &'a AccountTraffic,
    at: (Rank, u64),
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.traffic.waiting().places.remove(&self.at);
        self.traffic.moved.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: u32 = 100;

    fn traffic() -> Arc<AccountTraffic> {
        let traffic = AccountTraffic::default();
        traffic.declare(GAP);
        Arc::new(traffic)
    }

    /// Calls of `rank` that wait beside one another, and when each began.
    fn calls(
        traffic: &Arc<AccountTraffic>,
        rank: Rank,
        count: usize,
    ) -> tokio::task::JoinSet<(Rank, u64)> {
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..count {
            let traffic = Arc::clone(traffic);
            set.spawn(async move { (rank, turn_as(&traffic, rank).await.began_ms) });
        }
        set
    }

    async fn turn_as(traffic: &AccountTraffic, rank: Rank) -> Turn {
        match rank {
            Rank::Queue => for_the_queue(false, traffic.turn(Rank::Save)).await,
            Rank::Refresh => for_a_refresh(false, traffic.turn(Rank::Look)).await,
            own => traffic.turn(own).await,
        }
    }

    async fn began(mut set: tokio::task::JoinSet<(Rank, u64)>) -> Vec<(Rank, u64)> {
        let mut began = Vec::new();
        while let Some(call) = set.join_next().await {
            began.push(call.expect("a call"));
        }
        began.sort_by_key(|(_, at)| *at);
        began
    }

    #[tokio::test(start_paused = true)]
    async fn no_two_calls_begin_closer_than_the_gap() {
        let traffic = traffic();
        let began = began(calls(&traffic, Rank::Look, 4)).await;
        let at: Vec<u64> = began.iter().map(|(_, at)| *at).collect();
        assert_eq!(at, [0, 100, 200, 300]);
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_while_a_call_goes_at_once() {
        let traffic = traffic();
        traffic.turn(Rank::Look).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = traffic.now_ms();
        let turn = traffic.turn(Rank::Look).await;
        assert_eq!(turn.began_ms, before);
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_goes_first_then_a_look_the_queue_and_a_refresh() {
        let traffic = traffic();
        traffic.turn(Rank::Look).await;
        let mut all = calls(&traffic, Rank::Refresh, 2);
        // The refresh waits already as the others come.
        tokio::time::sleep(Duration::from_millis(10)).await;
        for rank in [Rank::Queue, Rank::Look, Rank::Save] {
            let traffic = Arc::clone(&traffic);
            all.spawn(async move { (rank, turn_as(&traffic, rank).await.began_ms) });
        }
        let went: Vec<Rank> = began(all).await.into_iter().map(|(rank, _)| rank).collect();
        assert_eq!(
            went,
            [
                Rank::Save,
                Rank::Look,
                Rank::Queue,
                Rank::Refresh,
                Rank::Refresh
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn only_what_has_time_keeps_the_longer_gap() {
        let traffic = traffic();
        let began = traffic.turn(Rank::Look).await.began_ms;
        traffic.turned_away(Some(began));
        let save = traffic.turn(Rank::Save).await.began_ms;
        assert_eq!(save, 100);
        let queue = turn_as(&traffic, Rank::Queue).await.began_ms;
        assert_eq!(queue, 1_100);
        let refresh = turn_as(&traffic, Rank::Refresh).await.began_ms;
        assert_eq!(refresh, 2_100);
        traffic.answered(refresh);
        let next = turn_as(&traffic, Rank::Refresh).await.began_ms;
        assert_eq!(next, 2_975);
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_gives_up_lets_the_next_go() {
        let traffic = traffic();
        traffic.turn(Rank::Look).await;
        let waits = calls(&traffic, Rank::Save, 1);
        let next = calls(&traffic, Rank::Refresh, 1);
        tokio::time::sleep(Duration::from_millis(10)).await;
        drop(waits);
        assert_eq!(began(next).await, [(Rank::Refresh, 100)]);
    }

    #[tokio::test(start_paused = true)]
    async fn another_adapter_starts_with_the_gap_it_declares() {
        let traffic = traffic();
        traffic.turned_away(None);
        traffic.declare(200);
        turn_as(&traffic, Rank::Refresh).await;
        let next = turn_as(&traffic, Rank::Refresh).await;
        assert_eq!(next.began_ms, 200);
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_call_that_waited_by_itself_looks_at_the_gate_again() {
        let traffic = traffic();
        assert!(!turn_as(&traffic, Rank::Refresh).await.look_at_the_gate);
        assert!(turn_as(&traffic, Rank::Refresh).await.look_at_the_gate);
        let by_hand = for_a_refresh(true, traffic.turn(Rank::Look)).await;
        assert!(!by_hand.look_at_the_gate);
        let queue_by_hand = for_the_queue(true, traffic.turn(Rank::Save)).await;
        assert!(!queue_by_hand.look_at_the_gate);
        assert!(!traffic.turn(Rank::Save).await.look_at_the_gate);
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_sends_goes_before_the_next_read() {
        let traffic = traffic();
        let reading = turn_as(&traffic, Rank::Refresh).await;
        let sends = tokio::spawn({
            let traffic = Arc::clone(&traffic);
            async move { traffic.to_send().await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!sends.is_finished(), "a read is on its way");
        let mut next = calls(&traffic, Rank::Refresh, 1);
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(reading);
        let lane = sends.await.expect("the lane");
        // What the queue sends keeps the gap, and so do the reads of a view.
        assert_eq!(turn_as(&traffic, Rank::Queue).await.began_ms, 510);
        assert_eq!(for_a_view(traffic.turn(Rank::Look)).await.began_ms, 610);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(next.try_join_next().is_none(), "the changes are being sent");
        drop(lane);
        assert_eq!(began(next).await, [(Rank::Refresh, 1_110)]);
    }

    /// A read of a refresh that has not begun yet leaves the lane to whoever wants
    /// to send.
    #[tokio::test(start_paused = true)]
    async fn a_read_that_waits_for_its_turn_holds_nobody_up() {
        let traffic = traffic();
        traffic.turned_away(None);
        turn_as(&traffic, Rank::Queue).await;
        let reads = calls(&traffic, Rank::Refresh, 3);
        tokio::time::sleep(Duration::from_millis(10)).await;
        let lane = traffic.to_send().await;
        assert_eq!(traffic.now_ms(), 10, "at once");
        assert_eq!(turn_as(&traffic, Rank::Queue).await.began_ms, 1_000);
        drop(lane);
        let began: Vec<u64> = began(reads).await.into_iter().map(|(_, at)| at).collect();
        assert_eq!(began, [2_000, 3_000, 4_000]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_you_wait_for_goes_before_what_is_shown_already() {
        let traffic = traffic();
        traffic.turned_away(None);
        turn_as(&traffic, Rank::Queue).await;
        let shown = tokio::spawn({
            let traffic = Arc::clone(&traffic);
            async move { for_a_view(traffic.turn(Rank::Look)).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        let missing = for_something_waited_for(traffic.turn(Rank::Look)).await;
        assert_eq!((missing.began_ms, missing.look_at_the_gate), (100, true));
        assert_eq!(shown.await.expect("a call").began_ms, 1_100);
    }
}

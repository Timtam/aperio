//! What goes out before Aperio may stop, and what is left then.

use std::time::Duration;

use super::*;

impl Fixture {
    /// The ids of the changes in the journal, the oldest first.
    fn ids(&self) -> Vec<String> {
        self.journal().into_iter().map(|op| op.id).collect()
    }

    /// Send what can go in a few seconds, and how long that took.
    async fn leaves(&self) -> (Left, Duration) {
        let began = std::time::Instant::now();
        let left = self.operations.send_within(Duration::from_secs(10)).await;
        (left.unwrap(), began.elapsed())
    }
}

/// Whatever takes as long as this waited for something that does not come.
const AT_ONCE: Duration = Duration::from_secs(5);

/// The connection may be back as you leave: what stood back for it is tried once
/// more, and the wait ends as soon as it arrived.
#[tokio::test]
async fn what_stood_back_for_a_connection_goes_as_you_leave() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    tokio::time::sleep(Duration::from_millis(50)).await;
    f.board.asked();
    let (left, took) = f.leaves().await;
    assert_eq!(left, Left::default());
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert!(took < AT_ONCE, "{took:?}");

    // Without one it stands back as long as before, and nobody waits for that.
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t2", "Two").await.unwrap();
    f.board
        .reads
        .lock()
        .unwrap()
        .push_back(Error::unreached("no route"));
    let (left, took) = f.leaves().await;
    runner.abort();
    assert_eq!(left.waiting, f.ids()[1..]);
    assert!(left.next_in.unwrap() > AT_ONCE, "{left:?}");
    assert_eq!(f.lane().failures, 1);
    assert!(took < AT_ONCE, "{took:?}");
}

/// The time a provider named is kept, and it says when the next change goes.
#[tokio::test]
async fn the_time_a_provider_named_is_kept_as_you_leave() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    let (left, took) = f.leaves().await;
    runner.abort();
    assert_eq!(left.waiting, f.ids());
    let minutes = left.next_in.unwrap().as_secs_f64() / 60.0;
    assert!((9.0..=10.0).contains(&minutes), "{minutes}");
    assert_eq!(f.board.asked(), [""; 0]);
    assert!(took < AT_ONCE, "{took:?}");
}

/// A provider that takes too long is not waited for beyond the time there is.
/// Its request goes on.
#[tokio::test]
async fn the_time_to_leave_is_kept() {
    let f = Fixture::new().await;
    f.waits_elsewhere("Slow");
    let slow = f.board.slow.lock().await;
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    let within = Duration::from_millis(300);
    let left = f.operations.send_within(within).await.unwrap();
    assert_eq!(left.waiting, f.ids());
    assert_eq!(left.next_in, Some(Duration::ZERO));
    drop(slow);
    f.stands(OperationState::Landed).await;
    runner.abort();
}

/// A save by hand that is on its way as you leave is waited for: it may have to
/// wait then. One behind it goes right after it.
#[tokio::test]
async fn a_save_by_hand_is_waited_for_as_you_leave() {
    let f = Fixture::new().await;
    let task = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&task);
    // It is not in the list, and what becomes of it is not told where it arrives,
    // but whoever leaves has something to wait for.
    let on_its_way = Left {
        next_in: Some(Duration::ZERO),
        ..Left::default()
    };
    assert_eq!(f.operations.left().unwrap(), on_its_way);
    let fails = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let behind = f.save("t1", "Again").await.unwrap();
        assert!(behind.pending.is_some());
        let left = f.operations.left().unwrap();
        assert_eq!(left.waiting.len(), 1);
        assert_eq!((left.next_in, left.goes_now), (Some(Duration::ZERO), true));
        f.operations.failed(sent, &busy()).unwrap();
    };
    let ((left, took), ()) = tokio::join!(f.leaves(), fails);
    assert_eq!(left.waiting, f.ids());
    assert!(!left.waiting.is_empty());
    assert!(took < AT_ONCE, "{took:?}");
}

/// Aperio was ended while a save was on its way: whoever sends in its place looks
/// it up once nobody can wait for the answer any more, and says when that is.
#[tokio::test]
async fn a_save_nobody_waits_for_is_due_later() {
    for shown in [false, true] {
        let f = Fixture::new().await;
        let task = f.edited("t1", |t| t.title = "Mine".into());
        let _sent = f.kept(&task);
        if shown {
            f.sql("UPDATE write_operations SET queued = 1");
        }
        let another = f.another();
        let left = another.left().unwrap();
        assert_eq!(left.waiting.len(), usize::from(shown));
        let seconds = left.next_in.unwrap().as_secs();
        assert!((80..=90).contains(&seconds), "{seconds}");
        assert!(!left.goes_now);
        f.sql("UPDATE write_operations SET changed_at_ms = changed_at_ms - 90000");
        let left = another.left().unwrap();
        assert_eq!((left.next_in, left.goes_now), (Some(Duration::ZERO), shown));
    }
}

/// A try after a pause has run out is one of its own: where it fails, the next
/// pause is longer.
#[tokio::test]
async fn a_job_at_the_end_of_a_pause_makes_the_next_one_longer() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    f.later();
    let nowhere = Error::unreached("no route");
    f.board.reads.lock().unwrap().push_back(nowhere);
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    let (left, _) = f.leaves().await;
    runner.abort();
    assert_eq!(left.waiting, f.ids());
    assert_eq!(f.lane().failures, 2);
}

/// What needs you, or will not arrive, is named until you were told.
#[tokio::test]
async fn what_you_were_not_told_is_named() {
    let f = Fixture::new().await;
    let untold = || {
        let left = f.operations.left().unwrap();
        (left.questions, left.failed)
    };
    let question = f.clash().await;
    let failed = f.refused("t2", "Two").await;
    assert_eq!(untold(), (vec![question], vec![failed]));
    assert_eq!(f.news().len(), 2);
    assert_eq!(untold(), (Vec::new(), Vec::new()));
    // What arrived is news, but nothing you are called for.
    f.hold();
    f.save("t2", "Three").await.unwrap();
    f.let_go();
    f.run().await;
    assert_eq!(untold(), (Vec::new(), Vec::new()));
    assert_eq!(f.news(), [OperationState::Landed]);
    // Its account goes.
    f.sql("UPDATE write_operations SET state = 'given_up', announced = 0");
    assert_eq!(untold().1, f.ids());
}

/// Quitting asks about what goes out by itself: neither about what needs you, nor
/// about an account you stopped, one to sign in to again, or one no plugin serves.
#[tokio::test]
async fn only_what_goes_out_by_itself_is_under_way() {
    let f = Fixture::new().await;
    let under_way = || f.operations.left().unwrap().waiting.len();
    assert_eq!(under_way(), 0);
    f.clash().await;
    assert_eq!(under_way(), 0, "it needs you");
    f.hold();
    f.save("t2", "Two").await.unwrap();
    assert_eq!(under_way(), 1);
    f.operations.pause(ACC, true).unwrap();
    assert_eq!(under_way(), 0);
    f.operations.pause(ACC, false).unwrap();
    // One that waits behind the question goes nowhere before you decide.
    let [asks, mut behind] = <[Operation; 2]>::try_from(f.journal()).unwrap();
    behind.after = Some(asks.id);
    f.db.with_conn(|c| journal::put(c, &behind)).unwrap();
    assert_eq!(under_way(), 0);

    let f = Fixture::new().await;
    let under_way = || f.operations.left().unwrap().waiting.len();
    f.board
        .answers(Answer::Fails(Error::authentication("expired")));
    f.save("t1", "One").await.unwrap();
    assert_eq!(under_way(), 0, "it waits for the sign-in");
    let signs_in = || f.operations.left().unwrap().sign_in;
    assert_eq!(signs_in(), f.ids(), "and that is said");
    f.operations.pause(ACC, true).unwrap();
    assert_eq!(signs_in(), [""; 0], "of an account you stopped you know it");
    f.operations.pause(ACC, false).unwrap();
    f.later();
    assert_eq!(under_way(), 0, "it still does once the pause has run out");
    crate::operations::reached(&f.db, ACC, now_ms()).unwrap();
    assert_eq!(under_way(), 1, "it goes out now");
    f.operations.registry.unregister(ACC);
    assert_eq!(under_way(), 0, "nothing sends it");
}

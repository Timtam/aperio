//! Sending while Aperio may stop at any moment: a phone app that was just left,
//! or that the system woke for a short while (F14 and E15 in
//! `DESIGN-write-operations.md`). What is left then is said to you, or sent by a
//! later wake-up.

use std::collections::HashMap;
use std::time::Duration;

use cal_core::operation::{Hold, OperationState, Subject};
use serde::Serialize;
use tokio::time::Instant;

use super::journal::{self, AnyOperation, Lane};
use super::runner::{is_put_off, put_off_by};
use super::{replaced, Operations};
use crate::account_gate::now_ms;
use crate::db::DbResult;

/// How often [`Operations::send_within`] looks whether everything arrived.
const LOOK: Duration = Duration::from_millis(100);

/// What is left of the changes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, rename = "PendingLeft")
)]
pub struct Left {
    /// The changes that go out by themselves as long as Aperio runs: neither
    /// those that need you, or wait behind one that does, nor those of an
    /// account that does: one you stopped, one to sign in to again, one whose
    /// plugin is switched off.
    pub waiting: Vec<String>,
    /// How long until there is something to do; `None` where there is not. Nothing
    /// while a request is on its way, also that of a save by hand, which may have
    /// to wait once it is through. One of an Aperio that was ended is looked up
    /// later ([`journal::lost_in`]).
    #[serde(skip)]
    pub next_in: Option<Duration>,
    /// Whether one of the changes in the list goes right now: what becomes of it
    /// is told ([`crate::cache::CacheObserver::pending_changed`]). A save by hand
    /// that arrives is not.
    pub goes_now: bool,
    /// The changes that go once you signed in again.
    pub sign_in: Vec<String>,
    /// The changes that wait for your decision, of which you were not told yet
    /// ([`Operations::news`]).
    pub questions: Vec<String>,
    /// The same for those that failed: turned away, or given up with their account.
    pub failed: Vec<String>,
}

impl Left {
    /// There is something to do in `next`.
    fn due_in(&mut self, next: Duration) {
        self.next_in = Some(self.next_in.map_or(next, |soonest| soonest.min(next)));
    }
}

/// When the changes of an account go, as far as the account is concerned.
#[derive(Debug, Clone, Copy)]
enum Goes {
    /// After this time.
    In(Duration),
    /// Once you signed in again.
    SignedIn,
    /// You stopped it, or nothing serves it.
    NotByItself,
}

impl Operations {
    /// Send what can go within `within`. What stood back for want of a connection
    /// is tried once more; a time the provider named is kept, and so is a pause
    /// after a failure of its own. Returns once nothing more can go in that time,
    /// with what is left. A request still on its way goes on.
    ///
    /// [`Operations::keep_running`] does the sending, so it has to run.
    pub async fn send_within(&self, within: Duration) -> DbResult<Left> {
        let end = Instant::now() + within;
        self.try_connection()?;
        self.look_again();
        loop {
            let left = self.left()?;
            let rest = end.saturating_duration_since(Instant::now());
            if !left.next_in.is_some_and(|next| next < rest) {
                return Ok(left);
            }
            tokio::time::sleep(LOOK.min(rest)).await;
        }
    }

    /// What is left of the changes now.
    pub fn left(&self) -> DbResult<Left> {
        let now = now_ms();
        let read = self.db.with_read_conn(|c| -> DbResult<_> {
            // One view of all: a save by hand that fails between two reads would be
            // in neither.
            let tx = c.unchecked_transaction()?;
            let ops = replaced::without_moved_turns(&tx, journal::every(&tx)?)?;
            let hidden = (journal::by_hand(&tx)?, journal::dropped(&tx)?);
            Ok((journal::lanes(&tx)?, ops, hidden, self.untold(&tx)?))
        });
        let (lanes, ops, (by_hand, dropped), untold) = read?;
        // Asked outside of the reader: it takes one itself.
        let mut goes_in: HashMap<(&str, Subject), Goes> = HashMap::new();
        for op in &ops {
            let (account, subject) = (op.account.as_str(), op.kind.subject());
            goes_in
                .entry((account, subject))
                .or_insert_with(|| self.goes_in(account, subject, lanes.get(account), now));
        }

        let mut left = Left::default();
        for op in untold {
            match op.state {
                OperationState::Question => left.questions.push(op.id),
                OperationState::Refused | OperationState::GivenUp => left.failed.push(op.id),
                OperationState::Landed | OperationState::Waiting | OperationState::Sending => {}
            }
        }
        let before = |op: &AnyOperation| {
            let mut all = ops.iter().chain(&by_hand).chain(&dropped);
            all.find(|one| Some(&one.id) == op.after.as_ref())
                .or_else(|| put_off_by(&ops, op))
        };
        let answered_in = |op: &AnyOperation| match op.is_sent_by(&self.holder) {
            true => Duration::ZERO,
            false => journal::lost_in(op, now),
        };
        let needs_you =
            |op: &AnyOperation| op.state == OperationState::Question || op.wants_sign_in();
        for op in &ops {
            if !matches!(op.state, OperationState::Waiting | OperationState::Sending)
                // It may not be to come at all.
                || (op.kind.is_of_a_turn() && is_put_off(&ops, op))
            {
                continue;
            }
            let mut first = op;
            // Each step goes to another change, so there are no more than those.
            for _ in 0..=ops.len() {
                let Some(earlier) = before(first).filter(|_| !needs_you(first)) else {
                    break;
                };
                first = earlier;
            }
            // What it is a part of was turned away.
            let needs_another = before(first).is_none() && is_put_off(&ops, first);
            let account = match goes_in[&(op.account.as_str(), op.kind.subject())] {
                // Or what it is made to: that is to be created first.
                _ if !matches!(
                    first.state,
                    OperationState::Waiting | OperationState::Sending
                ) || needs_another =>
                {
                    continue
                }
                Goes::NotByItself => continue,
                Goes::In(account) if !first.wants_sign_in() => account,
                Goes::In(_) | Goes::SignedIn => {
                    left.sign_in.push(op.id.clone());
                    continue;
                }
            };
            let own = first.pause.and_then(|pause| pause.at(now).left(now));
            let next = match first.state {
                OperationState::Sending => answered_in(first),
                _ => account.max(own.unwrap_or_default()),
            };
            left.due_in(next);
            left.goes_now |= next.is_zero();
            left.waiting.push(op.id.clone());
        }
        for op in &by_hand {
            left.due_in(answered_in(op));
        }
        Ok(left)
    }

    /// When a change of `account` made to `subject` goes, for all that holds the
    /// account.
    fn goes_in(&self, account: &str, subject: Subject, lane: Option<&Lane>, now: i64) -> Goes {
        if lane.is_some_and(|lane| lane.paused) || !self.adapters(account).serve(subject) {
            return Goes::NotByItself;
        }
        if lane.is_some_and(Lane::wants_sign_in) {
            return Goes::SignedIn;
        }
        let own = lane.and_then(|lane| lane.pause?.at(now).left(now));
        let named = self.told_to_wait(account, subject, now);
        Goes::In(own.max(named).unwrap_or_default())
    }

    /// The accounts that stand back for want of a connection do not any longer. The
    /// try stands for the last one that failed: where it fails too, the pause is as
    /// long as that one's, however often you leave. Once a pause is over the next
    /// try is one of its own.
    fn try_connection(&self) -> DbResult<()> {
        let now = now_ms();
        self.db.with_immediate_tx(|tx| {
            for (account, mut lane) in journal::lanes(tx)? {
                let stands_back = lane.pause.is_some_and(|pause| pause.at(now).holds(now));
                if lane.hold() == Some(Hold::Offline) && stands_back {
                    lane.pause = None;
                    lane.failures = lane.failures.saturating_sub(1);
                    journal::put_lane(tx, &account, &lane)?;
                }
            }
            Ok(())
        })
    }
}

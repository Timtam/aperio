//! The pace of an account's calls (E3, Toni 2026-12-19; stage 4-4,
//! `DESIGN-write-operations.md` §9.4.5): the gap between the beginnings of two
//! calls. The account's adapter declares the least one in its manifest. A busy
//! answer makes it longer, and every answer since makes it a little shorter again,
//! down to the declared one. Nothing here reads a clock: a time is a number of
//! milliseconds on whichever one the caller goes by.

/// The longest gap, declared or grown. Waiting longer is what a pause is for: the
/// one the provider names ([`crate::account_gate`]), or the queue's own
/// ([`crate::operation::pause_after`]).
pub const LONGEST_GAP_MS: u32 = 5_000;

/// The gap after a first busy answer, where the declared one is shorter still.
const FIRST_GROWN_GAP_MS: u32 = 1_000;

/// An answer takes this part of a grown gap away.
const SHRINKS_BY: u32 = 8;

/// The gap an account's calls keep now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    declared_ms: u32,
    gap_ms: u32,
    /// When a busy answer last made the gap longer.
    grown_at_ms: Option<u64>,
}

impl Pace {
    /// The pace of an account whose adapter declares `declared_ms`; `0` for calls
    /// that need no gap until the provider is busy.
    pub fn new(declared_ms: u32) -> Self {
        let declared_ms = declared_ms.min(LONGEST_GAP_MS);
        Self {
            declared_ms,
            gap_ms: declared_ms,
            grown_at_ms: None,
        }
    }

    /// The least gap, whatever the provider answered.
    pub fn declared_ms(&self) -> u32 {
        self.declared_ms
    }

    /// The gap as the provider's answers left it.
    pub fn gap_ms(&self) -> u32 {
        self.gap_ms
    }

    /// The provider was busy for a call that began at `began_ms`; it is `now_ms`.
    /// Calls on their way together are turned away together: only one that began
    /// since the gap last grew makes it longer once more.
    pub fn turned_away(&mut self, began_ms: u64, now_ms: u64) {
        if self.is_from_before(began_ms) {
            return;
        }
        let doubled = self.gap_ms.saturating_mul(2).max(FIRST_GROWN_GAP_MS);
        self.gap_ms = doubled.min(LONGEST_GAP_MS);
        self.grown_at_ms = Some(now_ms);
    }

    /// The provider answered a call that began at `began_ms`. One from before the
    /// gap last grew says nothing about the provider since.
    pub fn answered(&mut self, began_ms: u64) {
        if self.gap_ms == self.declared_ms || self.is_from_before(began_ms) {
            return;
        }
        let less = (self.gap_ms / SHRINKS_BY).max(1);
        self.gap_ms = self.gap_ms.saturating_sub(less).max(self.declared_ms);
    }

    fn is_from_before(&self, began_ms: u64) -> bool {
        self.grown_at_ms.is_some_and(|grown| began_ms < grown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_answer_makes_the_gap_longer_up_to_the_longest() {
        let mut pace = Pace::new(100);
        assert_eq!(pace.gap_ms(), 100);
        let mut gaps = Vec::new();
        for at in 1..=5 {
            pace.turned_away(at * 10_000, at * 10_000 + 200);
            gaps.push(pace.gap_ms());
        }
        assert_eq!(gaps, [1_000, 2_000, 4_000, 5_000, 5_000]);
        assert_eq!(pace.declared_ms(), 100);
    }

    #[test]
    fn calls_turned_away_together_make_it_longer_once() {
        let mut pace = Pace::new(100);
        pace.turned_away(1_000, 1_300);
        // Both were on their way as the first answer came.
        pace.turned_away(1_100, 1_310);
        pace.turned_away(1_299, 1_500);
        assert_eq!(pace.gap_ms(), 1_000);
        pace.turned_away(1_300, 1_600);
        assert_eq!(pace.gap_ms(), 2_000);
    }

    #[test]
    fn answers_shorten_a_grown_gap_slowly_down_to_the_declared_one() {
        let mut pace = Pace::new(100);
        pace.turned_away(0, 0);
        pace.answered(10);
        assert_eq!(pace.gap_ms(), 875);
        let mut answers = 1;
        while pace.gap_ms() > 100 {
            pace.answered(10);
            answers += 1;
        }
        assert!((10..40).contains(&answers), "{answers}");
        pace.answered(10);
        assert_eq!(pace.gap_ms(), 100);
    }

    #[test]
    fn an_answer_to_a_call_from_before_shortens_nothing() {
        let mut pace = Pace::new(100);
        pace.turned_away(1_000, 1_300);
        pace.answered(1_200);
        assert_eq!(pace.gap_ms(), 1_000);
    }

    #[test]
    fn an_account_without_a_gap_gets_one_only_while_its_provider_is_busy() {
        let mut pace = Pace::new(0);
        pace.answered(5);
        assert_eq!(pace.gap_ms(), 0);
        pace.turned_away(10, 20);
        assert_eq!(pace.gap_ms(), 1_000);
        for _ in 0..100 {
            pace.answered(20);
        }
        assert_eq!(pace.gap_ms(), 0);
    }

    #[test]
    fn a_declared_gap_is_cut_to_the_longest() {
        assert_eq!(Pace::new(60_000).gap_ms(), LONGEST_GAP_MS);
    }
}

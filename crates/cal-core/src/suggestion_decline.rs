//! "These two are NOT the same appointment."
//!
//! Aperio recognises a copy — same name, same start, another calendar — and
//! offers it. This is the record of the answer NO, so the offer is made once
//! rather than every morning. See `DESIGN-event-groups.md` and migration 0037.

use serde::{Deserialize, Serialize};

use crate::operation::is_own_name;

/// A pair the user has said is not one appointment.
///
/// Stored and compared in a CANONICAL order — the smaller `(calendar, event)`
/// first as text — so "A and B" and "B and A" are one decision. Without that
/// the same pair could be declined from one side and offered again from the
/// other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SuggestionDecline {
    pub calendar_a: String,
    pub event_a: String,
    pub calendar_b: String,
    pub event_b: String,
    pub declined_at: String,
    /// When the pair was last grouped BY HAND, if ever.
    ///
    /// A refusal that cannot lose is a trap: automatic grouping consults these
    /// marks, so one arriving from a device that was offline for three weeks
    /// would tear apart a group made deliberately yesterday. Grouping two
    /// events by hand is the opposite statement, and it stamps this.
    ///
    /// The pair counts as refused iff `declined_at` is the later of the two.
    /// Neither ever moves backwards, so two devices still merge by taking the
    /// later of each and the answer does not depend on arrival order — the
    /// union rule migration 0037 relies on, kept intact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_at: Option<String>,
}

impl SuggestionDecline {
    /// Build one in canonical order, whichever way round the caller names it.
    pub fn new(first: (&str, &str), second: (&str, &str), declined_at: impl Into<String>) -> Self {
        let (a, b) = if (first.0, first.1) <= (second.0, second.1) {
            (first, second)
        } else {
            (second, first)
        };
        Self {
            calendar_a: a.0.to_string(),
            event_a: a.1.to_string(),
            calendar_b: b.0.to_string(),
            event_b: b.1.to_string(),
            declined_at: declined_at.into(),
            cleared_at: None,
        }
    }

    /// What names the pair among the devices: it has no id of its own.
    pub fn sync_id(&self) -> String {
        let pair = [
            &self.calendar_a,
            &self.event_a,
            &self.calendar_b,
            &self.event_b,
        ];
        pair.map(String::as_str).join(" ")
    }

    /// Whether one of the two is not created yet. Its name means nothing on another
    /// device, so none may hear of the pair until it is.
    pub fn names_a_new_event(&self) -> bool {
        is_own_name(&self.event_a) || is_own_name(&self.event_b)
    }

    /// Whether this row currently refuses the pair.
    ///
    /// The later statement wins, and a TIE goes to the refusal.
    ///
    /// Neither side clamps its stamp: a clamp on one would have to be mirrored
    /// on the other, and both mirrors need the equal case to go their own way.
    /// So the tie is given to the more cautious reading — a pair Aperio is
    /// unsure about is one it does not offer to group by itself.
    pub fn is_declined(&self) -> bool {
        match &self.cleared_at {
            None => true,
            Some(cleared) => self.declined_at >= *cleared,
        }
    }

    /// Merge two views of the same pair: the later of each statement.
    ///
    /// Order-independent by construction, which is what lets the set stay
    /// synchronisable without a last-writer rule (migration 0037/0038).
    pub fn merge(&mut self, other: &Self) {
        if other.declined_at > self.declined_at {
            self.declined_at = other.declined_at.clone();
        }
        match (&self.cleared_at, &other.cleared_at) {
            (_, None) => {}
            (None, Some(theirs)) => self.cleared_at = Some(theirs.clone()),
            (Some(mine), Some(theirs)) if theirs > mine => {
                self.cleared_at = Some(theirs.clone());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::own_name;

    /// Whichever of the two it is: the pair is kept in one order.
    #[test]
    fn a_pair_names_a_new_event_on_either_side() {
        let new = own_name("one");
        let of_a_new_series = crate::override_id(&new, chrono::DateTime::UNIX_EPOCH);
        let with = |event: &str| {
            let pair = SuggestionDecline::new(("cal", "b"), ("cal", event), "2026-08-09T12:00:00Z");
            pair.names_a_new_event()
        };
        assert!(with(&new) && with(&of_a_new_series));
        assert!(!with("a") && !with("z"));
        let ahead = SuggestionDecline::new(("a", &new), ("b", "event"), "2026-08-09T12:00:00Z");
        assert!(ahead.names_a_new_event());
    }
}

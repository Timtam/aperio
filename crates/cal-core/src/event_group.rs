//! Which events mean the same appointment.
//!
//! A group is Aperio's statement ABOUT foreign data: these events, in
//! different calendars and belonging to different providers, are one
//! commitment. No provider knows the concept; see `DESIGN-event-groups.md`.
//!
//! The types live here rather than in the host because they cross crates: the
//! host writes them, the sync applier reads them off the wire, and the local
//! adapter stores what arrives. One shape in one place, the same arrangement
//! [`crate::ColorLabel`] already has.

use serde::{Deserialize, Serialize};

use crate::operation::is_own_name;

/// Two titles that a person would call the same one.
///
/// Case, padding and the WIDTH of the gaps between words are all noise: a title
/// is typed by people and re-flowed by providers, and "Wochen  planung" with two
/// spaces is not a different appointment from "Wochen planung" with one.
///
/// # Why this is here and not five times over
///
/// It was written five times: three times in `shared/` — byte for byte
/// identical, in `groupSuggestions.ts`, `suggestGroupMate.ts` and
/// `healEventGroups.ts` — and twice in `host-core`, in
/// `event_anchor::plan_repairs` and in the reminder scheduler's own anchor
/// repair. The two languages spelled it differently: TypeScript collapsed inner
/// runs of whitespace, Rust only trimmed the ends.
///
/// Each copy was self-consistent — every one compares two titles that both went
/// through it — so no single comparison ever got two answers. What the
/// difference bought was a CHAIN across the two: TypeScript offers to group two
/// events because it reads their titles as the same, and if the title's inner
/// spacing later changes, Rust's repair no longer re-finds the member and it
/// drops out of the group in silence. Grouped by one reading of "same",
/// lost by another.
///
/// The generous reading wins, and deliberately: it errs towards keeping a member
/// in a group rather than towards losing one without a word.
///
/// # The two halves are spelled out, because the built-ins disagree
///
/// Neither "whitespace" nor "lowercase" is one answer across languages, and
/// taking whatever each one hands out is how the copies drifted. A TypeScript
/// twin kept to this until the cleanup round of December 2026; the rule is
/// spelled out here so that a frontend asking it again agrees:
///
/// - A GAP is Unicode `White_Space`, which is what [`char::is_whitespace`]
///   means. JavaScript's `\s` is a different set — it counts U+FEFF and not
///   U+0085 — so the TypeScript twin stated the set rather than using `\s`.
/// - LOWERCASE is applied to the whole collapsed string, not character by
///   character, because a final Greek sigma depends on what follows it:
///   `"ΤΕΛΟΣ".to_lowercase()` is `"τελος"` with ς, while lowercasing each
///   `char` on its own gives σ. `String.prototype.toLowerCase` makes the same
///   distinction, so whole-string was what the twin and the core agreed on.
pub fn normalized_title(title: &str) -> String {
    let mut collapsed = String::with_capacity(title.len());
    let mut in_gap = false;
    for ch in title.trim().chars() {
        if ch.is_whitespace() {
            in_gap = true;
            continue;
        }
        if in_gap {
            collapsed.push(' ');
            in_gap = false;
        }
        collapsed.push(ch);
    }
    collapsed.to_lowercase()
}

/// One event's membership in a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventGroupMember {
    pub calendar_id: String,
    /// Series master id — a recurring appointment is grouped as a series.
    pub event_id: String,
    /// The title it had when it joined. Half of the SIGNATURE, and never
    /// shown: what a user reads comes from the event itself, which may since
    /// have been renamed.
    pub title: String,
    /// The start it had when it joined. The other half.
    pub starts_at: String,
    pub added_at: String,
}

/// A set of events that mean one appointment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventGroup {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    /// The whole membership, always. A group is small and only meaningful
    /// entire, so it travels and is stored as one value rather than as a
    /// stream of additions and removals that could interleave.
    pub members: Vec<EventGroupMember>,
}

impl EventGroup {
    /// The group as other devices may hear of it: without the events that are not created
    /// yet, whose names mean nothing there. `None` where no group is left then.
    pub fn for_other_devices(self) -> Option<Self> {
        let all = self.members.len();
        let known = self.without_new_events();
        (known.members.len() == all || known.members.len() > 1).then_some(known)
    }

    /// The group with only those of its events that are created already.
    pub fn without_new_events(mut self) -> Self {
        self.members.retain(|member| !is_own_name(&member.event_id));
        self
    }
}

/// The title rule, as a table.
///
/// It once kept a TypeScript twin (`shared/eventTitle.ts`) in step with this
/// one; the twin went when its last callers moved into the core. Each row
/// still names a decision, and the ones about whitespace and case are the
/// rows a single language would never have produced.
#[cfg(test)]
mod contract {
    use super::*;
    use serde_json::Value;

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/normalizedTitle.json"
    ));

    #[test]
    fn every_case_in_the_contract_holds() {
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let cases = doc["cases"].as_array().expect("cases is an array");

        // Anti-silence: the file must carry the row the whole rule turns on.
        // Named rather than counted — a floor would be the number of rows there
        // are today, and adding one is the change it should survive.
        assert!(
            cases.iter().any(|c| c["title"] == "Wochen  planung"),
            "the contract lost the doubled-inner-space row, which is the one \
             case the two spellings disagreed on",
        );

        for case in cases {
            let title = case["title"].as_str().expect("every case has a title");
            let want = case["normalized"]
                .as_str()
                .expect("every case has an answer");
            assert_eq!(
                normalized_title(title),
                want,
                "{:?}: {}",
                title,
                case["note"].as_str().unwrap_or(""),
            );
        }
    }

    #[test]
    fn it_is_idempotent() {
        // Normalising an already-normalised title must not change it again.
        // Both anchor-repair sites compare a STORED signature against a live
        // title, and a rule that moved on a second pass would make that
        // comparison depend on how many times each side had been through it.
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        for case in doc["cases"].as_array().expect("cases is an array") {
            let once = normalized_title(case["title"].as_str().unwrap_or(""));
            assert_eq!(normalized_title(&once), once, "not idempotent: {once:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::own_name;

    fn told(events: &[&str]) -> Option<Vec<String>> {
        let member = |event: &&str| EventGroupMember {
            calendar_id: "cal".into(),
            event_id: (*event).into(),
            title: "Lunch".into(),
            starts_at: "2026-08-12T12:00:00Z".into(),
            added_at: "2026-08-09T12:00:00Z".into(),
        };
        let group = EventGroup {
            id: "group".into(),
            created_at: "2026-08-09T12:00:00Z".into(),
            updated_at: "2026-08-09T12:00:00Z".into(),
            members: events.iter().map(member).collect(),
        };
        let told = group.for_other_devices()?.members.into_iter();
        Some(told.map(|member| member.event_id).collect())
    }

    /// A member under a name of Aperio's own means nothing to another device, and one
    /// that is left alone is no group. What is told as it is stays as it is.
    #[test]
    fn other_devices_hear_of_no_event_that_is_not_created_yet() {
        let new = own_name("one");
        let named = |ids: &[&str]| Some(ids.iter().map(|id| (*id).to_owned()).collect());
        assert_eq!(told(&["a", &new, "b"]), named(&["a", "b"]));
        assert_eq!(told(&["a", &new]), None);
        assert_eq!(told(&["a", "b"]), named(&["a", "b"]));
        assert_eq!(told(&["a"]), named(&["a"]));
    }
}

//! The rules themselves, in ordinary Rust.
//!
//! Nothing here knows that JavaScript exists. That is the point: these are
//! testable on the host, where the `#[wasm_bindgen]` shell in `lib.rs` is not
//! — `JsValue` compiles off the wasm target and then ABORTS when called, so a
//! host test touching an error path kills the whole test binary rather than
//! failing.
//!
//! What lives here is translation and nothing else. The decisions themselves
//! belong to `cal-core`; this module reads the wire spelling of an enum, asks
//! `cal-core`, and hands the answer back in the same spelling.

use std::fmt;

use core::cmp::Ordering;

use cal_core::{compare_names, compare_titles, CollationLanguage, PriorityScale, TaskPriority};

/// A value that crossed the boundary and is not one this app writes.
///
/// An error rather than a default, on purpose. Data arriving from JavaScript
/// is unvalidated by construction, and a silent fallback would answer
/// confidently for a value nobody wrote — the kind of wrongness that shows up
/// days later as "why is this task sorted there".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// Not `"low"`, `"medium"` or `"high"`.
    UnknownPriority(String),
    /// Not `"three"` or `"two"`.
    UnknownScale(String),
    /// The JSON a binding built could not be read. A bug in the binding, not a
    /// fact about the event — which is why it is an error and not an absent
    /// answer.
    BadJson(String),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::UnknownPriority(value) => write!(
                f,
                "unknown priority {value:?} — expected \"low\", \"medium\" or \"high\""
            ),
            WireError::UnknownScale(value) => write!(
                f,
                "unknown priority scale {value:?} — expected \"three\" or \"two\""
            ),
            WireError::BadJson(detail) => {
                write!(f, "the input was not readable JSON: {detail}")
            }
        }
    }
}

impl std::error::Error for WireError {}

/// Parse the wire spelling of a priority — the same lowercase form
/// `#[serde(rename_all = "lowercase")]` produces.
fn priority_from_wire(value: &str) -> Result<TaskPriority, WireError> {
    match value {
        "low" => Ok(TaskPriority::Low),
        "medium" => Ok(TaskPriority::Medium),
        "high" => Ok(TaskPriority::High),
        other => Err(WireError::UnknownPriority(other.to_string())),
    }
}

/// The wire spelling of a priority.
fn priority_to_wire(priority: TaskPriority) -> &'static str {
    match priority {
        TaskPriority::Low => "low",
        TaskPriority::Medium => "medium",
        TaskPriority::High => "high",
    }
}

/// The wire spelling of a scale.
///
/// Parsed here rather than in the core for the same reason the priority is: an
/// unknown value must be an ERROR the caller sees, not a default that answers
/// confidently for a value nobody wrote.
fn scale_from_wire(value: &str) -> Result<PriorityScale, WireError> {
    match value {
        "two" => Ok(PriorityScale::Two),
        "three" => Ok(PriorityScale::Three),
        other => Err(WireError::UnknownScale(other.to_string())),
    }
}

/// See [`crate::is_important_priority`].
pub fn is_important_priority(priority: &str) -> Result<bool, WireError> {
    Ok(priority_from_wire(priority)?.is_important())
}

/// See [`crate::priority_rank`].
pub fn priority_rank(priority: &str, scale: &str) -> Result<u32, WireError> {
    Ok(cal_core::priority_rank(
        priority_from_wire(priority)?,
        scale_from_wire(scale)?,
    ))
}

/// See [`crate::normal_priority`].
pub fn normal_priority(previous: Option<&str>) -> Result<String, WireError> {
    let kept = match previous {
        None | Some("") => None,
        Some(value) => Some(priority_from_wire(value)?),
    };
    Ok(priority_to_wire(cal_core::normal_priority(kept)).to_string())
}

/// A comparison as JavaScript wants it: negative, zero, positive.
///
/// `Array.prototype.sort` only reads the sign, so the exact numbers do not
/// matter — but returning them rather than an `Ordering` keeps the boundary
/// free of a type JavaScript has no notion of.
fn to_js_ordering(ordering: Ordering) -> i32 {
    match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// See [`crate::compare_names`].
pub fn names(a: &str, b: &str, language_tag: &str) -> i32 {
    to_js_ordering(compare_names(
        a,
        b,
        CollationLanguage::from_tag(language_tag),
    ))
}

/// See [`crate::compare_titles`].
pub fn titles(a: &str, b: &str, language_tag: &str) -> i32 {
    to_js_ordering(compare_titles(
        a,
        b,
        CollationLanguage::from_tag(language_tag),
    ))
}

/// See [`crate::detect_conference`].
///
/// The first rule to cross this boundary as anything but a bare string, and it
/// crosses as JSON — which is still a string, so the crate's own rule holds. The
/// marshalling itself is `cal_core::conferencing::detect_conference_json`, not
/// a copy here: both doors call one function, because two copies of a
/// marshalling step is exactly how the detection rule came to exist twice.
pub fn detect_conference(sources_json: &str) -> Result<String, WireError> {
    cal_core::conferencing::detect_conference_json(sources_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`findGroupSuggestions`](crate::find_group_suggestions).
pub fn find_group_suggestions(input_json: &str) -> Result<String, WireError> {
    cal_core::find_group_suggestions_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`suggestGroupMate`](crate::suggest_group_mate).
pub fn suggest_group_mate(input_json: &str) -> Result<String, WireError> {
    cal_core::suggest_group_mate_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`withoutDuplicateMeetings`](crate::without_duplicate_meetings).
pub fn without_duplicate_meetings(events_json: &str) -> Result<String, WireError> {
    cal_core::without_duplicate_meetings_json(events_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`findMeetingLinkPairs`](crate::find_meeting_link_pairs).
pub fn find_meeting_link_pairs(input_json: &str) -> Result<String, WireError> {
    cal_core::find_meeting_link_pairs_json(input_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`normalizeJoinUrl`](crate::normalize_join_url). Infallible — an unparseable string comes
/// back trimmed rather than mangled.
pub fn normalize_join_url(url: &str) -> String {
    cal_core::normalize_join_url(url)
}

/// See [`seriesClockZone`](crate::series_clock_zone). Infallible; `""` means UTC, both ways.
pub fn series_clock_zone(tzid: &str) -> String {
    cal_core::series_clock_zone(Some(tzid))
        .unwrap_or("")
        .to_string()
}

/// See [`canonicalZone`](crate::canonical_zone). Infallible; `""` for a name tzdata does not know.
pub fn canonical_zone(name: &str) -> String {
    cal_core::canonical_zone(name).unwrap_or("").to_string()
}

/// See [`expansionClock`](crate::expansion_clock). Infallible; `""` for the tzid means none.
pub fn expansion_clock(all_day: bool, tzid: &str) -> String {
    let tzid = if tzid.is_empty() { None } else { Some(tzid) };
    cal_core::expansion_clock(all_day, tzid)
        .as_token()
        .to_string()
}

/// See [`zoneLabels`](crate::zone_labels).
pub fn zone_labels() -> Result<String, WireError> {
    cal_core::zone_labels_json().map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`zoneSearch`](crate::zone_search).
pub fn zone_search(input_json: &str) -> Result<String, WireError> {
    cal_core::zone_search_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`zoneChoice`](crate::zone_choice).
pub fn zone_choice(input_json: &str) -> Result<String, WireError> {
    cal_core::zone_choice_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`zoneOffsets`](crate::zone_offsets).
pub fn zone_offsets(input_json: &str) -> Result<String, WireError> {
    cal_core::zone_offsets_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`zoneGroups`](crate::zone_groups).
pub fn zone_groups(input_json: &str) -> Result<String, WireError> {
    cal_core::zone_groups_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`collapseEventGroups`](crate::collapse_event_groups).
pub fn collapse_event_groups(input_json: &str) -> Result<String, WireError> {
    cal_core::collapse_event_groups_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`planCarry`](crate::plan_carry).
pub fn plan_carry(input_json: &str) -> Result<String, WireError> {
    cal_core::plan_carry_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`occurrenceCarryFields`](crate::occurrence_carry_fields).
pub fn occurrence_carry_fields(input_json: &str) -> Result<String, WireError> {
    cal_core::occurrence_carry_fields_json(input_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`futureCarryFields`](crate::future_carry_fields).
pub fn future_carry_fields(input_json: &str) -> Result<String, WireError> {
    cal_core::future_carry_fields_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`carryOntoFields`](crate::carry_onto).
pub fn carry_onto(input_json: &str) -> Result<String, WireError> {
    cal_core::carry_onto_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`groupTasks`](crate::group_tasks).
pub fn group_tasks(input_json: &str) -> Result<String, WireError> {
    cal_core::group_tasks_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`tasksOnDays`](crate::tasks_on_days).
pub fn tasks_on_days(input_json: &str) -> Result<String, WireError> {
    cal_core::tasks_on_days_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}
/// See [`backlogWeeks`](crate::backlog_weeks).
pub fn backlog_weeks(input_json: &str) -> Result<String, WireError> {
    cal_core::backlog_weeks_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}
/// See [`splitDeadlinesByWeek`](crate::split_deadlines_by_week).
pub fn split_deadlines_by_week(input_json: &str) -> Result<String, WireError> {
    cal_core::split_deadlines_by_week_json(input_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`taskI18nKeys`](crate::task_i18n_keys).
pub fn task_i18n_keys() -> String {
    cal_core::task_i18n_keys_json()
}

/// See [`subtaskProgress`](crate::subtask_progress).
pub fn subtask_progress(input_json: &str) -> Result<String, WireError> {
    cal_core::subtask_progress_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`planStatusCascade`](crate::plan_status_cascade).
pub fn plan_status_cascade(input_json: &str) -> Result<String, WireError> {
    cal_core::plan_status_cascade_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`planAncestorRecompute`](crate::plan_ancestor_recompute).
pub fn plan_ancestor_recompute(input_json: &str) -> Result<String, WireError> {
    cal_core::plan_ancestor_recompute_json(input_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`autoDateOnStart`](crate::auto_date_on_start).
pub fn auto_date_on_start(input_json: &str) -> Result<String, WireError> {
    cal_core::auto_date_on_start_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`expandTaskOccurrences`](crate::expand_task_occurrences).
pub fn expand_task_occurrences(input_json: &str) -> Result<String, WireError> {
    cal_core::expand_task_occurrences_json(input_json)
        .map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`nextTaskOccurrence`](crate::next_task_occurrence).
pub fn next_task_occurrence(input_json: &str) -> Result<String, WireError> {
    cal_core::next_task_occurrence_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`occurrenceMoveTarget`](crate::occurrence_move_target).
pub fn occurrence_move_target(input_json: &str) -> Result<String, WireError> {
    cal_core::occurrence_move_target_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`selfAssignOnStatusChange`](crate::self_assign_on_status_change).
pub fn self_assign_on_status_change(input_json: &str) -> Result<String, WireError> {
    cal_core::self_assign_on_status_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`taskAssignmentMode`](crate::task_assignment_mode).
pub fn task_assignment_mode(input_json: &str) -> Result<String, WireError> {
    cal_core::task_assignment_mode_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`clampAssignees`](crate::clamp_assignees).
pub fn clamp_assignees(input_json: &str) -> Result<String, WireError> {
    cal_core::clamp_assignees_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`signatureIn`](crate::signature_in).
pub fn signature_in(input_json: &str) -> Result<String, WireError> {
    cal_core::signature_in_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`stripSignature`](crate::strip_signature).
pub fn strip_signature(input_json: &str) -> Result<String, WireError> {
    cal_core::strip_signature_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`applySignature`](crate::apply_signature).
pub fn apply_signature(input_json: &str) -> Result<String, WireError> {
    cal_core::apply_signature_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`dayStart`](crate::day_start).
pub fn day_start(input_json: &str) -> Result<String, WireError> {
    cal_core::day_start_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`taskSettings`](crate::task_settings).
pub fn task_settings(input_json: &str) -> Result<String, WireError> {
    cal_core::task_settings_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`seriesShift`](crate::series_shift).
pub fn series_shift(input_json: &str) -> Result<String, WireError> {
    cal_core::series_shift_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`tailExceptions`](crate::tail_exceptions).
pub fn tail_exceptions(input_json: &str) -> Result<String, WireError> {
    cal_core::tail_exceptions_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`recurrenceSummary`](crate::recurrence_summary).
pub fn recurrence_summary(input_json: &str) -> Result<String, WireError> {
    cal_core::recurrence_summary_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`dayParts`](crate::day_parts).
/// JSON `null` for a key that names no day.
pub fn day_parts(day_key: &str) -> String {
    cal_core::day_parts_json(day_key)
}

/// See [`wallClock`](crate::wall_clock).
pub fn wall_clock(question_json: &str) -> Result<String, WireError> {
    cal_core::wall_clock_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`seriesClockChange`](crate::series_clock_change).
pub fn series_clock_change(question_json: &str) -> Result<String, WireError> {
    cal_core::series_clock_change_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`movedSlots`](crate::moved_slots).
pub fn moved_slots(question_json: &str) -> Result<String, WireError> {
    cal_core::moved_slots_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`eventZoneForm`](crate::event_zone_form).
pub fn event_zone_form(question_json: &str) -> Result<String, WireError> {
    cal_core::event_zone_form_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`shellErrorRead`](crate::shell_error_read).
pub fn shell_error_read(handed_json: &str) -> Result<String, WireError> {
    cal_core::shell_error_json(handed_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`shellAfterLanded`](crate::shell_after_landed).
pub fn shell_after_landed(question_json: &str) -> Result<String, WireError> {
    cal_core::after_landed_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`zoneCarry`](crate::zone_carry).
pub fn zone_carry(question_json: &str) -> Result<String, WireError> {
    cal_core::zone_carry_json(question_json).map_err(|e| WireError::BadJson(e.to_string()))
}

/// See [`calendarWeeks`](crate::calendar_weeks).
pub fn calendar_weeks(input_json: &str) -> Result<String, WireError> {
    cal_core::calendar_weeks_json(input_json).map_err(|e| WireError::BadJson(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // These run on the HOST, and can, because nothing here touches `JsValue`.
    // What they cannot check is the JavaScript side of the boundary — that is
    // the desktop tests, which run the real module (`src/test-setup.ts`
    // installs it; `src/intl/taskPriority.test.ts` goes through every input
    // there is).

    #[test]
    fn the_rank_matches_what_typescript_answers_today() {
        assert_eq!(priority_rank("high", "three").unwrap(), 0);
        assert_eq!(priority_rank("medium", "three").unwrap(), 1);
        assert_eq!(priority_rank("low", "three").unwrap(), 2);
        // Two-level collapses everything below the top into one bucket.
        assert_eq!(priority_rank("high", "two").unwrap(), 0);
        assert_eq!(priority_rank("medium", "two").unwrap(), 1);
        assert_eq!(priority_rank("low", "two").unwrap(), 1);
    }

    #[test]
    fn clearing_important_keeps_a_low_task_low() {
        // The whole point of the rule: it must not quietly promote `low`.
        assert_eq!(normal_priority(Some("low")).unwrap(), "low");
        assert_eq!(normal_priority(Some("medium")).unwrap(), "medium");
        assert_eq!(normal_priority(Some("high")).unwrap(), "medium");
        assert_eq!(normal_priority(None).unwrap(), "medium");
        // The frontend sends an empty string where a task carried nothing.
        assert_eq!(normal_priority(Some("")).unwrap(), "medium");
    }

    #[test]
    fn importance_is_the_top_level_and_only_that() {
        assert!(is_important_priority("high").unwrap());
        assert!(!is_important_priority("medium").unwrap());
        assert!(!is_important_priority("low").unwrap());
    }

    #[test]
    fn an_unknown_value_is_refused_rather_than_guessed() {
        assert_eq!(
            priority_rank("urgent", "three"),
            Err(WireError::UnknownPriority("urgent".into()))
        );
        assert_eq!(
            priority_rank("high", "four"),
            Err(WireError::UnknownScale("four".into()))
        );
        assert!(is_important_priority("").is_err());
        assert!(normal_priority(Some("urgent")).is_err());
    }

    #[test]
    fn the_message_names_the_value_and_what_was_expected() {
        // It reaches the user's console through the shell, so it has to say
        // enough to act on.
        let message = WireError::UnknownPriority("urgent".into()).to_string();
        assert!(message.contains("urgent"), "{message}");
        assert!(message.contains("high"), "{message}");
    }

    #[test]
    fn the_collation_functions_answer_a_sign_and_read_the_tag() {
        // What this layer owns is the translation: an `Ordering` becomes the
        // negative/zero/positive `Array.prototype.sort` reads, and the language
        // tag becomes a `CollationLanguage`. The ordering rules themselves are
        // `cal_core::collation`'s and are tested there.
        assert!(names("arbeit", "Zebra", "de") < 0);
        assert_eq!(names("Arbeit", "arbeit", "de"), 0);
        assert!(titles("Kapitel 2", "Kapitel 10", "de") < 0);
        assert!(titles("Kapitel 10", "Kapitel 2", "de") > 0);
        // An unreadable tag falls back rather than failing — a comparator has
        // nowhere to report to.
        assert!(titles("Kapitel 2", "Kapitel 10", "") < 0);
    }
}

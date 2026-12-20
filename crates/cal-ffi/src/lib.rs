//! UniFFI surface for Aperio's mobile clients.
//!
//! This crate is the *engine-reuse* boundary. The Rust domain logic in
//! [`cal_core`] stays the single source of truth; this thin wrapper re-exports
//! selected pieces of it across an FFI boundary so a Swift (iOS) or Kotlin
//! (Android) UI can call them. The UI is rebuilt per platform — the engine is
//! not. The same generated bindings serve React Native or Flutter, so this is
//! decoupled from the eventual UI choice.
//!
//! cal-core is kept free of any UniFFI dependency. Types that cross the
//! boundary are *mirrored* here as UniFFI records/enums, with `From` /
//! `TryFrom` conversions to and from the core types. Where a core type carries
//! a `chrono::NaiveDate` (which UniFFI has no built-in mapping for), the mirror
//! represents it as an ISO `YYYY-MM-DD` string and parses it back in the
//! conversion — surfacing a [`StoreError::InvalidField`] to the foreign side on bad
//! input rather than panicking.

uniffi::setup_scaffolding!();

/// The full on-device engine handle (accounts + adapter registry over the
/// statically-embedded plugins). Its `#[uniffi::export]` items register
/// themselves with the scaffolding regardless of module visibility.
mod host;

/// Process-global rolling-file log sink + level control (the mobile twin of the
/// desktop's Tauri-managed `LogState`). Installed once from `Host::open`.
mod logging;

// ───────────────────────────── Attendee parsing ─────────────────────────────

/// A parsed attendee entry: an optional display name plus the email address.
///
/// Mirrors the `(Option<String>, String)` tuple [`cal_core::attendee::parse`]
/// returns — UniFFI needs a named record rather than a bare tuple.
#[derive(uniffi::Record, Debug, Clone, PartialEq, Eq)]
pub struct ParsedAttendee {
    /// Display name, if the entry carried one (`"Jane Doe <jane@host>"`).
    pub name: Option<String>,
    /// The email address (authoritative; taken verbatim from the entry).
    pub email: String,
}

/// Parse a calendar attendee entry into its display name and email.
///
/// Accepts `"Display Name <email@host>"` or a bare `"email@host"`, delegating
/// the split to [`cal_core::attendee::parse`] so the mobile UI and every
/// desktop adapter share one parser.
#[uniffi::export]
pub fn parse_attendee(entry: String) -> ParsedAttendee {
    let (name, email) = cal_core::attendee::parse(&entry);
    ParsedAttendee { name, email }
}

// ───────────────────────────── Text ordering ────────────────────────────────
//
// The two rules every list on this app ends up in for its tiebreaker, from
// `cal_core::collation`. They cross as SYNCHRONOUS bridge functions (Expo
// `Function`, not `AsyncFunction`) because their callers are `Array.prototype
// .sort` comparators, which cannot await — the same reason the desktop reaches
// them through WebAssembly. See DESIGN §4.4.
//
// They answer -1/0/1 rather than an enum: a comparator is what consumes them,
// and every extra shape on this boundary is one more thing the Swift and
// Kotlin halves can spell differently.

/// Compare two NAMES — an account, a container, a contact, a day marker.
/// Case- and accent-insensitive. See `cal_core::compare_names`.
#[uniffi::export]
pub fn compare_names(a: String, b: String, language_tag: String) -> i32 {
    ordering_to_i32(cal_core::compare_names(
        &a,
        &b,
        cal_core::CollationLanguage::from_tag(&language_tag),
    ))
}

/// Compare two TITLES — task titles, section names, anything the user typed.
/// Digit runs order by value; case separates. See `cal_core::compare_titles`.
#[uniffi::export]
pub fn compare_titles(a: String, b: String, language_tag: String) -> i32 {
    ordering_to_i32(cal_core::compare_titles(
        &a,
        &b,
        cal_core::CollationLanguage::from_tag(&language_tag),
    ))
}

fn ordering_to_i32(ordering: std::cmp::Ordering) -> i32 {
    match ordering {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

// ──────────────────────────── Task priority ─────────────────────────────────
//
// The ranking every task list sorts by, from `cal_core::task_priority`. It
// crosses SYNCHRONOUSLY (Expo `Function`, not `AsyncFunction`) because its
// callers are `Array.prototype.sort` comparators, which cannot await — the
// same reason the desktop reaches it through WebAssembly.
//
// Until this existed the rule was reachable from the desktop ONLY: it lived in
// `crates/cal-core-wasm`, the desktop's own binding, so mobile went on running
// the TypeScript copy. Two devices showing one task list have to put the same
// task first.
//
// The scale and the priority cross as the lowercase strings serde already
// writes for them everywhere else in this app. An unknown value is an ERROR
// rather than a default: answering confidently for a value nobody wrote is how
// a list quietly sorts wrong.

/// The sort rank of a priority under a scale; 0 sorts first.
///
/// `scale` is `"three"` or `"two"`; `priority` is `"low"`, `"medium"` or
/// `"high"`. See `cal_core::priority_rank`.
#[uniffi::export]
pub fn priority_rank(priority: String, scale: String) -> Result<u32, StoreError> {
    Ok(cal_core::priority_rank(
        parse_priority(&priority)?,
        parse_scale(&scale)?,
    ))
}

/// Whether a priority is the TOP one — "important" in the two-level system.
/// See `cal_core::TaskPriority::is_important`.
#[uniffi::export]
pub fn is_important_priority(priority: String) -> Result<bool, StoreError> {
    Ok(parse_priority(&priority)?.is_important())
}

/// The priority a task gets when "important" is cleared: what it already had,
/// unless that was the top one. An empty string means "nothing before".
/// See `cal_core::normal_priority`.
#[uniffi::export]
pub fn normal_priority(previous: String) -> Result<String, StoreError> {
    let kept = if previous.is_empty() {
        None
    } else {
        Some(parse_priority(&previous)?)
    };
    Ok(priority_to_wire(cal_core::normal_priority(kept)).to_string())
}

fn parse_priority(value: &str) -> Result<cal_core::TaskPriority, StoreError> {
    match value {
        "low" => Ok(cal_core::TaskPriority::Low),
        "medium" => Ok(cal_core::TaskPriority::Medium),
        "high" => Ok(cal_core::TaskPriority::High),
        other => Err(StoreError::InvalidField {
            field: "priority".into(),
            detail: format!("unknown priority {other:?}; expected low, medium or high"),
        }),
    }
}

fn parse_scale(value: &str) -> Result<cal_core::PriorityScale, StoreError> {
    match value {
        "two" => Ok(cal_core::PriorityScale::Two),
        "three" => Ok(cal_core::PriorityScale::Three),
        other => Err(StoreError::InvalidField {
            field: "scale".into(),
            detail: format!("unknown priority scale {other:?}; expected two or three"),
        }),
    }
}

fn priority_to_wire(priority: cal_core::TaskPriority) -> &'static str {
    match priority {
        cal_core::TaskPriority::Low => "low",
        cal_core::TaskPriority::Medium => "medium",
        cal_core::TaskPriority::High => "high",
    }
}

// ────────────────────────── Conference detection ────────────────────────────
//
// Finding the online meeting in an event, from `cal_core::conferencing`. It
// crosses as JSON in both directions — the same shape the desktop's WebAssembly
// door uses, and the same shape the task domain already crosses here.
//
// The marshalling is `detect_conference_json` in the core, not a copy on each
// side. Two copies of a marshalling step is precisely how the detection RULE
// came to exist twice — once here and once in `shared/conferencing.ts` — with
// nothing pinning them together and six places where they had drifted apart.

/// Find the online meeting in an event, or answer `"null"`.
///
/// `sources_json` is `{providerField?, icalendarConference[],
/// vendorProperties[], location?, description?}`. The answer is a
/// `ConferenceLink` as JSON, or `"null"` when there is none.
#[uniffi::export]
pub fn detect_conference(sources_json: String) -> Result<String, StoreError> {
    cal_core::conferencing::detect_conference_json(&sources_json).map_err(|e| {
        StoreError::InvalidField {
            field: "conference sources".into(),
            detail: e.to_string(),
        }
    })
}

// ────────────────────────── Recognising a copy ──────────────────────────────
//
// Same arrangement, same reason: the marshalling is in the core and both doors
// call it. These two answer with POSITIONS in the input rather than the rows
// themselves — the caller is holding the events already, and echoing them back
// would double the payload to say nothing new.

/// Copies worth offering among one day's rows, as JSON.
///
/// `input_json` is `{events[], groups[], declines[]}`, where each event is
/// `{calendar_id, series_id, title, start, all_day}` — the same casing the
/// group and decline rows already travel in. The answer is a
/// `[{first, second}]` array of positions in `events`.
#[uniffi::export]
pub fn find_group_suggestions(input_json: String) -> Result<String, StoreError> {
    cal_core::find_group_suggestions_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "group suggestion input".into(),
        detail: e.to_string(),
    })
}

/// The row that most looks like a copy of an anchor, as JSON.
///
/// `input_json` is `{anchor, candidates[]}`. The answer is the position in
/// `candidates`, or `"null"` when nothing there is a copy.
#[uniffi::export]
pub fn suggest_group_mate(input_json: String) -> Result<String, StoreError> {
    cal_core::suggest_group_mate_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "group mate input".into(),
        detail: e.to_string(),
    })
}

/// Which rows of a window survive the meeting-duplicate filter, as JSON.
///
/// `events_json` is a `[{calendar_id, location?, description?, grouped}]`
/// array; the answer is the positions that stay. The whole window crosses at
/// once — the rule this replaces asked per row.
/// The (meeting, appointment) pairs that should become groups, as JSON.
///
/// `input_json` is `{events[], groups[], declines[]}`; the answer is
/// `[{meeting, event, join_url}]` with POSITIONS in `events`.
/// Fold a join URL to what two spellings of the same link agree on.
#[uniffi::export]
pub fn normalize_join_url(url: String) -> String {
    cal_core::normalize_join_url(&url)
}

/// The zone a series repeats on: the stored name when it is a zone, "" when the
/// series repeats on UTC. See cal_core::series_clock_zone.
#[uniffi::export]
pub fn series_clock_zone(tzid: String) -> String {
    cal_core::series_clock_zone(Some(&tzid))
        .unwrap_or("")
        .to_string()
}

/// tzdata's spelling of the zone a name resolves to; "" for a name tzdata does
/// not know. See cal_core::canonical_zone.
#[uniffi::export]
pub fn canonical_zone(name: String) -> String {
    cal_core::canonical_zone(&name).unwrap_or("").to_string()
}

/// Which clock a series is read on: "device-days" for an all-day series, "zone"
/// for the wall clock of the zone it stores, "utc" otherwise. "" for the tzid
/// means none. The device's own zone stays with the caller, because the core
/// reads no clock. See cal_core::expansion_clock.
#[uniffi::export]
pub fn expansion_clock(all_day: bool, tzid: String) -> String {
    let tzid = if tzid.is_empty() {
        None
    } else {
        Some(tzid.as_str())
    };
    cal_core::expansion_clock(all_day, tzid)
        .as_token()
        .to_string()
}

/// The world zone list's names by position, as JSON. See cal_core::zone_list.
#[uniffi::export]
pub fn zone_labels() -> Result<String, StoreError> {
    cal_core::zone_labels_json().map_err(|e| StoreError::InvalidField {
        field: "zone labels".into(),
        detail: e.to_string(),
    })
}

/// A search over the world zone list, as JSON. See cal_core::zone_search.
#[uniffi::export]
pub fn zone_search(input_json: String) -> Result<String, StoreError> {
    cal_core::zone_search_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "zone search question".into(),
        detail: e.to_string(),
    })
}

/// Where a stored zone and the device's zone stand in the list, as JSON. See
/// cal_core::zone_choice.
#[uniffi::export]
pub fn zone_choice(input_json: String) -> Result<String, StoreError> {
    cal_core::zone_choice_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "zone choice question".into(),
        detail: e.to_string(),
    })
}

/// Every listed zone's offsets and the order of the list, as JSON. See
/// cal_core::zone_offsets.
#[uniffi::export]
pub fn zone_offsets(input_json: String) -> Result<String, StoreError> {
    cal_core::zone_offsets_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "zone offsets question".into(),
        detail: e.to_string(),
    })
}

/// The world zone list as groups of zones with the same rules from today on
/// (decision 118a), the rows above it and every zone's marks, as JSON. See
/// cal_core::zone_groups.
#[uniffi::export]
pub fn zone_groups(input_json: String) -> Result<String, StoreError> {
    cal_core::zone_groups_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "zone groups question".into(),
        detail: e.to_string(),
    })
}

/// Fold each group's members into a single row, as JSON.
///
/// `input_json` is `{events[], groups[]}`; the answer is one row per surviving
/// slot, each naming the POSITION of the event to draw.
/// What carrying an edit to a group's other copies would do, as JSON.
#[uniffi::export]
pub fn plan_carry(input_json: String) -> Result<String, StoreError> {
    cal_core::plan_carry_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "carry plan input".into(),
        detail: e.to_string(),
    })
}

/// The fields of the standalone row a carried OCCURRENCE edit creates, or
/// `"null"` when the instant cannot be read.
#[uniffi::export]
pub fn occurrence_carry_fields(input_json: String) -> Result<String, StoreError> {
    cal_core::occurrence_carry_fields_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "carry row input".into(),
        detail: e.to_string(),
    })
}

/// The fields of the row a carried "this and all following" edit creates, or
/// `"null"` when the cut point cannot be read.
#[uniffi::export]
pub fn future_carry_fields(input_json: String) -> Result<String, StoreError> {
    cal_core::future_carry_fields_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "carry row input".into(),
        detail: e.to_string(),
    })
}

/// The carried fields laid over a member's own current values.
#[uniffi::export]
pub fn carry_onto_fields(input_json: String) -> Result<String, StoreError> {
    cal_core::carry_onto_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "carry row input".into(),
        detail: e.to_string(),
    })
}

/// The task view's rows: which group each task lands in, in which order,
/// under which header, at what depth. Asked while rendering, so synchronous.
#[uniffi::export]
pub fn group_tasks(input_json: String) -> Result<String, StoreError> {
    cal_core::group_tasks_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "grouping input".into(),
        detail: e.to_string(),
    })
}

/// The tasks a calendar day shows, with what each chip carries. Asked inside `useMemo`, so synchronous.
#[uniffi::export]
pub fn tasks_on_days(input_json: String) -> Result<String, StoreError> {
    cal_core::tasks_on_days_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "task day input".into(),
        detail: e.to_string(),
    })
}
/// The two calendar weeks the backlog rail splits its deadlines into.
#[uniffi::export]
pub fn backlog_weeks(input_json: String) -> Result<String, StoreError> {
    cal_core::backlog_weeks_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "task day input".into(),
        detail: e.to_string(),
    })
}
/// Deadline-carrying items by week, as positions.
#[uniffi::export]
pub fn split_deadlines_by_week(input_json: String) -> Result<String, StoreError> {
    cal_core::split_deadlines_by_week_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "task day input".into(),
        detail: e.to_string(),
    })
}

/// Every i18n key of the task vocabulary, as one table: read once at
/// install, never asked per chip.
#[uniffi::export]
pub fn task_i18n_keys() -> String {
    cal_core::task_i18n_keys_json()
}

/// How far every parent's subtasks are, for a whole task list at once.
#[uniffi::export]
pub fn subtask_progress(input_json: String) -> Result<String, StoreError> {
    cal_core::subtask_progress_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "subtask progress input".into(),
        detail: e.to_string(),
    })
}

/// The writes a task's status change plans: the root, its descendants, its
/// ancestors — in application order.
#[uniffi::export]
pub fn plan_status_cascade(input_json: String) -> Result<String, StoreError> {
    cal_core::plan_status_cascade_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "status cascade input".into(),
        detail: e.to_string(),
    })
}

/// The ancestors re-derived after a subtask was created or deleted.
#[uniffi::export]
pub fn plan_ancestor_recompute(input_json: String) -> Result<String, StoreError> {
    cal_core::plan_ancestor_recompute_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "ancestor recompute input".into(),
        detail: e.to_string(),
    })
}

/// The "started → pin to today" companion date, or null.
#[uniffi::export]
pub fn auto_date_on_start(input_json: String) -> Result<String, StoreError> {
    cal_core::auto_date_on_start_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "auto-date input".into(),
        detail: e.to_string(),
    })
}

/// The occurrences of recurring scheduled tasks inside a window: which
/// input task, on which day, real or projected.
#[uniffi::export]
pub fn expand_task_occurrences(input_json: String) -> Result<String, StoreError> {
    cal_core::expand_task_occurrences_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "task occurrences input".into(),
        detail: e.to_string(),
    })
}

/// The next occurrence of a repeating task after a day, or null.
#[uniffi::export]
pub fn next_task_occurrence(input_json: String) -> Result<String, StoreError> {
    cal_core::next_task_occurrence_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "next occurrence input".into(),
        detail: e.to_string(),
    })
}

/// What "move to this day" can be on a source that owns the date.
#[uniffi::export]
pub fn occurrence_move_target(input_json: String) -> Result<String, StoreError> {
    cal_core::occurrence_move_target_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "occurrence move input".into(),
        detail: e.to_string(),
    })
}

/// Who holds a task after a status change: positions of the assignees that
/// stay, or "take me", or nothing.
#[uniffi::export]
pub fn self_assign_on_status_change(input_json: String) -> Result<String, StoreError> {
    cal_core::self_assign_on_status_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "self-assign input".into(),
        detail: e.to_string(),
    })
}

/// How many people a list can hold on one task.
#[uniffi::export]
pub fn task_assignment_mode(input_json: String) -> Result<String, StoreError> {
    cal_core::task_assignment_mode_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "assignment mode input".into(),
        detail: e.to_string(),
    })
}

/// Which of the given assignees a list can hold: positions.
#[uniffi::export]
pub fn clamp_assignees(input_json: String) -> Result<String, StoreError> {
    cal_core::clamp_assignees_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "clamp assignees input".into(),
        detail: e.to_string(),
    })
}

/// What a description's signature block says, or null.
#[uniffi::export]
pub fn signature_in(input_json: String) -> Result<String, StoreError> {
    cal_core::signature_in_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "signature input".into(),
        detail: e.to_string(),
    })
}

/// The description without its signature block.
#[uniffi::export]
pub fn strip_signature(input_json: String) -> Result<String, StoreError> {
    cal_core::strip_signature_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "signature input".into(),
        detail: e.to_string(),
    })
}

/// The description with a body as its signature block — replacing, never
/// stacking.
#[uniffi::export]
pub fn apply_signature(input_json: String) -> Result<String, StoreError> {
    cal_core::apply_signature_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "apply signature input".into(),
        detail: e.to_string(),
    })
}

/// One question to the day-start rules, and its answer.
#[uniffi::export]
pub fn day_start(input_json: String) -> Result<String, StoreError> {
    cal_core::day_start_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "day start question".into(),
        detail: e.to_string(),
    })
}

/// One question to the task-settings rules, and its answer.
#[uniffi::export]
pub fn task_settings(input_json: String) -> Result<String, StoreError> {
    cal_core::task_settings_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "task settings question".into(),
        detail: e.to_string(),
    })
}

/// Shifting a recurring series by whole days: the rule a whole-series move
/// writes, or why it cannot move. The desktop reaches the same rule through
/// WebAssembly; the series time zone choice needs it on the phone too.
#[uniffi::export]
pub fn series_shift(input_json: String) -> Result<String, StoreError> {
    cal_core::series_shift_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "series shift question".into(),
        detail: e.to_string(),
    })
}

/// The deleted occurrences a series keeps when "this and all following" writes
/// it from the cut on: by their place or by their day (decisions 152, 188).
/// The desktop asks the same rule through WebAssembly.
#[uniffi::export]
pub fn tail_exceptions(input_json: String) -> Result<String, StoreError> {
    cal_core::tail_exceptions_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "tail exceptions question".into(),
        detail: e.to_string(),
    })
}

/// A repeat rule in words (decision 84a): the desktop asks the same rule
/// through WebAssembly, and a locked invitation shows its answer as a field.
#[uniffi::export]
pub fn recurrence_summary(input_json: String) -> Result<String, StoreError> {
    cal_core::recurrence_summary_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "recurrence summary question".into(),
        detail: e.to_string(),
    })
}

/// A question about a series' clock as JSON, its answer as JSON, `null` for
/// text that names no instant, date or time (cal_core::wall_clock): the
/// desktop asks the same rule through WebAssembly.
#[uniffi::export]
pub fn wall_clock(question_json: String) -> Result<String, StoreError> {
    cal_core::wall_clock_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "wall clock question".into(),
        detail: e.to_string(),
    })
}

/// Changing the clock a series repeats on, as JSON, `null` for a start that
/// names no instant (cal_core::series_clock_change): the desktop asks the
/// same rule through WebAssembly.
#[uniffi::export]
pub fn series_clock_change(question_json: String) -> Result<String, StoreError> {
    cal_core::series_clock_change_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "series clock change question".into(),
        detail: e.to_string(),
    })
}

/// Where the changed occurrences (`RECURRENCE-ID`s) of a series moved onto a
/// new clock now stand, as JSON, `null` for a start that names no instant
/// (cal_core::moved_slots): the desktop asks the same rule through
/// WebAssembly.
#[uniffi::export]
pub fn moved_slots(question_json: String) -> Result<String, StoreError> {
    cal_core::moved_slots_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "moved slots question".into(),
        detail: e.to_string(),
    })
}

/// What one copy of a series gets when the series' zone change is carried to
/// it, as JSON: unchanged, the copy as written on its new clock, or refused
/// with a reason (cal_core::zone_carry): the desktop asks the same rule
/// through WebAssembly.
#[uniffi::export]
pub fn zone_carry(question_json: String) -> Result<String, StoreError> {
    cal_core::zone_carry_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "zone carry question".into(),
        detail: e.to_string(),
    })
}

/// The zone part of an event's form, as JSON: how its edges open, what it
/// shows, what a save writes and still asks, the device's default, a pick, a
/// switch, keeping the series' zone, a row going into a calendar and the
/// zones onto a copy; `null` where an instant is not RFC 3339 or a pick does
/// not go through (cal_core::event_zone_form): the desktop asks the same rules
/// through WebAssembly.
#[uniffi::export]
pub fn event_zone_form(question_json: String) -> Result<String, StoreError> {
    cal_core::event_zone_form_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "event zone form question".into(),
        detail: e.to_string(),
    })
}

/// What a shell reads from an error a host handed it, as JSON: a
/// `cal_core::HandedError` in (its code, where Expo kept it, and its message
/// behind Expo's words), a `cal_core::ShellError` out — its code, its object,
/// whether it landed (cal_core::shell_error, stage 2-3d). The desktop asks
/// the same rules through WebAssembly.
#[uniffi::export]
pub fn shell_error_read(handed_json: String) -> Result<String, StoreError> {
    cal_core::shell_error_json(&handed_json).map_err(|e| StoreError::InvalidField {
        field: "handed error".into(),
        detail: e.to_string(),
    })
}

/// What the error a later call of a save met becomes when an earlier call of
/// it landed, as JSON: a `cal_core::AfterLandedQuestion` in, the
/// `cal_core::HandedError` a host would hand on out
/// (cal_core::shell_error::after_landed). The desktop asks the same rule
/// through WebAssembly.
#[uniffi::export]
pub fn shell_after_landed(question_json: String) -> Result<String, StoreError> {
    cal_core::after_landed_json(&question_json).map_err(|e| StoreError::InvalidField {
        field: "after landed question".into(),
        detail: e.to_string(),
    })
}

/// The parts a repeat rule takes from the day a series starts on, as JSON,
/// and JSON `null` for a key that names no day (cal_core::day_parts): the
/// desktop asks the same rule through WebAssembly.
#[uniffi::export]
pub fn day_parts(day_key: String) -> String {
    cal_core::day_parts_json(&day_key)
}

/// The calendar week each day is shown in, with its ISO number (DESIGN §5.2):
/// the desktop asks the same rule through WebAssembly.
#[uniffi::export]
pub fn calendar_weeks(input_json: String) -> Result<String, StoreError> {
    cal_core::calendar_weeks_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "calendar weeks question".into(),
        detail: e.to_string(),
    })
}

#[uniffi::export]
pub fn collapse_event_groups(input_json: String) -> Result<String, StoreError> {
    cal_core::collapse_event_groups_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "fold input".into(),
        detail: e.to_string(),
    })
}

#[uniffi::export]
pub fn find_meeting_link_pairs(input_json: String) -> Result<String, StoreError> {
    cal_core::find_meeting_link_pairs_json(&input_json).map_err(|e| StoreError::InvalidField {
        field: "meeting link input".into(),
        detail: e.to_string(),
    })
}

#[uniffi::export]
pub fn without_duplicate_meetings(events_json: String) -> Result<String, StoreError> {
    cal_core::without_duplicate_meetings_json(&events_json).map_err(|e| StoreError::InvalidField {
        field: "meeting filter input".into(),
        detail: e.to_string(),
    })
}

/// Errors surfaced from the on-device store to the foreign side.
///
/// A core error crosses whole as [`StoreError::Core`], under the code and
/// with the message the desktop's `CommandError` gives it — its object as
/// JSON (`Error::shell_message`; the `From<cal_core::Error>` mapping in
/// `src-tauri/src/commands/mod.rs`) —, so both shells read one error alike. The other variants are the phone host's own
/// errors, under the desktop's codes too, so the mobile UI can branch on the
/// same distinctions — re-auth on `Auth`, an optimistic-concurrency retry on
/// `Conflict`, a transient banner on `Network`, etc. — instead of getting one
/// opaque storage error.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum StoreError {
    /// Opening or migrating the database file failed.
    #[error("could not open the local database: {detail}")]
    Open { detail: String },
    /// A read or write against the local database (or an unclassified adapter
    /// failure) failed.
    #[error("storage error: {detail}")]
    Storage { detail: String },
    /// The requested row does not exist.
    #[error("not found")]
    NotFound,
    /// A value coming from the foreign side could not be parsed into the
    /// core model (a malformed date, time, datetime, recurrence rule, …) or
    /// was otherwise rejected as invalid input.
    #[error("invalid value for {field}: {detail}")]
    InvalidField { field: String, detail: String },
    /// The adapter rejected the credentials (expired / wrong token) — the UI
    /// surfaces the re-connect flow.
    #[error("authentication failed: {detail}")]
    Auth { detail: String },
    /// The account is authenticated but not allowed to perform the operation.
    #[error("access denied: {detail}")]
    Forbidden { detail: String },
    /// An ETag / precondition-failed clash (the row changed underneath us) —
    /// the UI re-reads and retries.
    #[error("conflict: {detail}")]
    Conflict { detail: String },
    /// A transient network failure reaching the provider.
    #[error("network error: {detail}")]
    Network { detail: String },
    /// The provider answered with something the adapter couldn't parse.
    #[error("protocol error: {detail}")]
    Protocol { detail: String },
    /// The adapter doesn't support this operation.
    #[error("operation not supported: {detail}")]
    Unsupported { detail: String },
    /// A synchronisation failure, carrying the engine's own stable code.
    ///
    /// Everything sync used to arrive as `Storage`, so the phone showed the
    /// engine's English `Display` text while the desktop, branching on the same
    /// code, showed a translated sentence. The code travels now, and the mobile
    /// side maps it the way the desktop's `useSyncErrorMessage` does.
    ///
    /// `code` is one of `SyncError::code()`'s values: `io`, `network`, `auth`,
    /// `protocol`, `encryption_required`, `decryption_failed`, `not_found`,
    /// `schema_too_old`, `stale_device`, `internal`.
    #[error("{detail}")]
    Sync { code: String, detail: String },
    /// A core error, whole: its code ([`cal_core::Error::code`]) and its
    /// object as JSON ([`cal_core::Error::shell_message`], G10), as the
    /// desktop's `CommandError` carries them; the shell reads it with the
    /// core's rules (`shellErrorRead`). `detail`, not `message`,
    /// so the Kotlin binding does not clash with `Throwable.message`.
    #[error("{code}: {detail}")]
    Core { code: String, detail: String },
}

/// A core error as the shell gets it: [`StoreError::Core`], under the code
/// the desktop's `CommandError` gives it and with the same message, its
/// object (G10): an OS refusal is `forbidden` with its refusal (decision
/// 273), a request never sent `network` until stage 4 (G9). One rule on both
/// shells; `hostCoded` hands it to JavaScript as it is, and on iOS, where
/// Expo drops the code, the object still says its kind.
fn map_store_err(e: cal_core::Error) -> StoreError {
    StoreError::Core {
        code: e.code().to_string(),
        detail: e.shell_message(),
    }
}

// ── JSON boundary ───────────────────────────────────────────────────────────
//
// Values cross as the `cal_core` serde shape — the same payloads the desktop
// hands its UI, so the two backends never drift apart.

/// Serialize a value to the JSON the bridge hands to JS — the `cal_core` serde
/// shape, identical to the desktop's Tauri payloads.
fn to_json<T: serde::Serialize>(value: &T) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(|e| StoreError::Storage {
        detail: format!("serialize: {e}"),
    })
}

/// Parse JSON from the foreign side into a `cal_core` value.
fn from_json<T: serde::de::DeserializeOwned>(field: &str, json: &str) -> Result<T, StoreError> {
    serde_json::from_str(json).map_err(|e| StoreError::InvalidField {
        field: field.to_string(),
        detail: format!("invalid JSON: {e}"),
    })
}

#[cfg(test)]
mod tests {
    /// What `after_meeting_landed` says, the one rule the meeting commands
    /// apply once their meeting stands: a save that stands in part, its
    /// cause as the core reads it, a busy one without its wait; the log text
    /// names its code and text behind the step, busy alone none, and nothing
    /// of a store error's own wording. Mirrors the desktop
    /// (`a_core_error_after_a_landed_event_keeps_its_cause`). No test drives
    /// the commands themselves: none can register a meeting adapter.
    #[test]
    fn a_core_error_after_a_landed_event_reads_as_the_desktop_reads_it() {
        use cal_core::Error;
        use serde_json::json;
        for (err, cause, log) in [
            (
                Error::provider_busy_waiting(
                    cal_core::BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                    Some(std::time::Duration::from_secs(30)),
                ),
                json!({
                    "class": "forbidden",
                    "refusal": "provider-busy",
                    "busy": { "detail": "http-429", "reach": "account" },
                }),
                "partly-saved: event",
            ),
            (
                Error::Network("reset".into()),
                json!({"class": "network", "detail": "reset"}),
                "partly-saved: event network: reset",
            ),
            (
                Error::NotFound("gone".into()),
                json!({"class": "not_found", "detail": "gone"}),
                "partly-saved: event not_found: gone",
            ),
            (
                Error::InvalidInput("bad".into()),
                json!({"class": "invalid_input", "detail": "bad"}),
                "partly-saved: event invalid_input: bad",
            ),
            (
                Error::Internal("oops".into()),
                json!({"class": "internal", "detail": "oops"}),
                "partly-saved: event internal: oops",
            ),
            (
                Error::AccessNotGranted("calendar".into()),
                json!({"class": "forbidden", "refusal": "access-not-granted", "detail": "calendar"}),
                "partly-saved: event forbidden: access-not-granted: calendar",
            ),
        ] {
            let was = format!("{err:?}");
            let after = crate::host::after_meeting_landed(err);
            let super::StoreError::Core { code, detail } = &after else {
                panic!("{was}: {after:?}");
            };
            assert_eq!(code, "network", "{was}");
            let object: serde_json::Value = serde_json::from_str(detail).expect("an object");
            assert_eq!(
                object,
                json!({
                    "class": "network",
                    "leftover": "partly-saved",
                    "step": "event",
                    "cause": cause,
                }),
                "{was}"
            );
            let facts: cal_core::WriteError = serde_json::from_str(detail).expect("an object");
            assert_eq!(facts.text(), log, "{was}");
        }
    }

    /// Every core error reaches the shell whole, as the desktop's
    /// `CommandError` carries it: its code and its object (G10), whose log
    /// text says an OS refusal with its token in front, a request never sent
    /// as `network` until stage 4 (G9), a not-found or invalid input with
    /// what the core says of it, and one with no text with none.
    #[test]
    fn a_core_error_reaches_the_shell_whole() {
        use cal_core::Error;
        for (err, code, detail) in [
            (Error::Authentication("a".into()), "auth", "a"),
            (Error::Forbidden("b".into()), "forbidden", "b"),
            (Error::NotFound("c".into()), "not_found", "c"),
            (Error::Conflict("d".into()), "conflict", "d"),
            (Error::Network("e".into()), "network", "e"),
            (Error::unreached("e"), "network", "e"),
            (Error::Protocol("f".into()), "protocol", "f"),
            (Error::InvalidInput("g".into()), "invalid_input", "g"),
            (Error::Unsupported("h".into()), "unsupported", "h"),
            (Error::Internal("i".into()), "internal", "i"),
            // A provider that answered with nothing to say: no text, as on
            // the desktop; the readers say the kind (`errorMessage`).
            (Error::NotFound(String::new()), "not_found", ""),
            (
                Error::AccessNotGranted("calendar".into()),
                "forbidden",
                "access-not-granted: calendar",
            ),
            (
                Error::provider_busy(
                    cal_core::BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                ),
                "forbidden",
                "provider-busy: http-429",
            ),
        ] {
            let was = format!("{err:?}");
            assert_eq!(code, err.code(), "{was}");
            let message = err.shell_message();
            let object: cal_core::WriteError = serde_json::from_str(&message).unwrap();
            assert_eq!(
                (object.text(), object),
                (detail.to_owned(), err.to_write_error()),
                "{was}"
            );
            let mapped = super::map_store_err(err);
            assert!(
                matches!(&mapped, super::StoreError::Core { code: c, detail: d } if c == code && *d == message),
                "{was}: {mapped:?}"
            );
        }
    }

    use super::*;

    #[test]
    fn parse_attendee_wraps_core_parser_for_named_entry() {
        assert_eq!(
            parse_attendee("Alice Smith <alice@example.com>".to_string()),
            ParsedAttendee {
                name: Some("Alice Smith".to_string()),
                email: "alice@example.com".to_string(),
            }
        );
    }

    #[test]
    fn parse_attendee_bare_email_has_no_name() {
        assert_eq!(
            parse_attendee("bob@example.com".to_string()),
            ParsedAttendee {
                name: None,
                email: "bob@example.com".to_string(),
            }
        );
    }

    #[test]
    fn series_shift_door_answers_like_the_core() {
        assert_eq!(
            series_shift(
                r#"{"rrule":"FREQ=WEEKLY;BYDAY=MO","start":"2026-05-04","days":1}"#.to_string()
            )
            .expect("a readable question"),
            r#"{"outcome":"shifted","rrule":"FREQ=WEEKLY;BYDAY=TU"}"#
        );
        assert_eq!(
            series_shift(
                r#"{"rrule":"FREQ=MONTHLY;BYDAY=2SU","start":"2026-05-10","days":1}"#.to_string()
            )
            .expect("a readable question"),
            r#"{"outcome":"refused","reason":"ordinal_weekday"}"#
        );
    }

    #[test]
    fn series_shift_door_names_a_question_it_cannot_read() {
        match series_shift("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "series shift question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's tail-exceptions table, through the phone's own
    /// door. A free function crosses UniFFI unwatched by the bridge check, so
    /// the rows are what proves the door is wired to the rule at all.
    #[test]
    fn tail_exceptions_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/tailExceptions.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(rows.len() >= 37, "the contract covers the shapes");
        for row in rows {
            let name = row["name"].as_str().expect("a name");
            let answered =
                tail_exceptions(row["question"].to_string()).expect("a readable question");
            let answered: serde_json::Value =
                serde_json::from_str(&answered).expect("the answer parses");
            assert_eq!(answered, row["expected"], "{name}");
        }
        match tail_exceptions("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "tail exceptions question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's repeat-summary table, through the phone's own
    /// door. A free function crosses UniFFI unwatched by the bridge check, so
    /// the rows are what proves it is wired to the rule at all.
    #[test]
    fn recurrence_summary_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/recurrenceSummary.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(rows.len() >= 40, "the contract covers the shapes");
        for row in rows {
            let name = row["name"].as_str().expect("a name");
            let mut question = serde_json::json!({
                "rrule": row["rrule"],
                "start": row["start"],
            });
            if let Some(last_day) = row["last_day"].as_str() {
                question["last_day"] = serde_json::Value::String(last_day.to_string());
            }
            let answered = recurrence_summary(question.to_string()).expect("a readable question");
            let answered: serde_json::Value =
                serde_json::from_str(&answered).expect("the answer parses");
            assert_eq!(answered, row["expected"], "{name}");
        }
    }

    #[test]
    fn recurrence_summary_door_names_a_question_it_cannot_read() {
        match recurrence_summary("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "recurrence summary question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's wall-clock table through the phone's door; JSON
    /// that is no question at all is the field error the bridge throws.
    #[test]
    fn wall_clock_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/wallClock.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(rows.len() > 20, "the contract lost rows");
        for row in rows {
            let answer: serde_json::Value =
                serde_json::from_str(&wall_clock(row["question"].to_string()).expect("a question"))
                    .expect("json");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
        match wall_clock("{\"op\":\"teleport\"}".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => assert_eq!(field, "wall clock question"),
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's clock-change table through the phone's door;
    /// JSON that is no question at all is the field error the bridge throws.
    #[test]
    fn series_clock_change_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/seriesClockChange.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(rows.len() > 10, "the contract lost rows");
        for row in rows {
            let answer: serde_json::Value = serde_json::from_str(
                &series_clock_change(row["question"].to_string()).expect("a question"),
            )
            .expect("json");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
        match series_clock_change("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "series clock change question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's moved-slots table through the phone's door;
    /// JSON that is no question at all is the field error the bridge throws.
    #[test]
    fn moved_slots_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/movedSlots.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(
            rows.iter()
                .any(|r| r["name"] == "lost-berlin-zone-monday-rule-as-the-rule-says"),
            "the contract lost its rows"
        );
        for row in rows {
            let answer: serde_json::Value = serde_json::from_str(
                &moved_slots(row["question"].to_string()).expect("a question"),
            )
            .expect("json");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
        match moved_slots("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "moved slots question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's zone-carry table through the phone's door;
    /// JSON that is no question at all is the field error the bridge throws.
    #[test]
    fn zone_carry_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/groupZoneCarry.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        for needed in [
            "a-true-copy-as-the-rule-says",
            "copy-in-june-anchor-in-january-as-they-fall-now",
            "a-copy-an-hour-later-keeps-its-distance",
            "a-copy-in-vienna-keeps-vienna",
            "troll-on-a-calendar-that-cannot-store-it",
            "from-a-cut-a-copy-an-hour-later-keeps-its-distance",
        ] {
            assert!(
                rows.iter().any(|r| r["name"] == needed),
                "the contract lost {needed}"
            );
        }
        for row in rows {
            let answer: serde_json::Value =
                serde_json::from_str(&zone_carry(row["question"].to_string()).expect("a question"))
                    .expect("json");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
        match zone_carry("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "zone carry question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// Every row of the core's event-zone-form table through the phone's
    /// door; JSON that is no question at all is the field error the bridge
    /// throws.
    #[test]
    fn event_zone_form_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/eventZoneForm.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        for needed in [
            "view-a-series-on-a-zone-the-device-refuses-stands-on-utc-at-both-edges",
            "save-a-moved-tail-the-calendar-cannot-keep-is-refused",
            "choose-at-the-tail-asks-from-the-series-zone",
            "choose-at-the-end-of-a-linked-stored-series-asks",
            "switch-the-whole-series-after-an-occurrence-pick-goes-through",
            "save-after-a-switch-asks-the-series-clock-change",
            "keep-rule-zone-puts-the-start-back-untouched",
            "an-instant-that-is-not-rfc-3339-answers-null",
            "into-calendar-a-zone-the-list-lacks-is-refused",
            "onto-copy-a-single-takes-both-zones",
            "onto-copy-an-occurrence-carved-out-is-refused-k9",
            "onto-copy-a-single-turning-timed-takes-a-new-events-zone-k12",
            "onto-copy-an-occurrence-carrying-its-series-rule-is-a-single",
            "onto-copy-a-single-turning-timed-with-a-series-takes-a-new-events-zone-k4-k12",
        ] {
            assert!(
                rows.iter().any(|r| r["name"] == needed),
                "the contract lost {needed}"
            );
        }
        for row in rows {
            let answer: serde_json::Value = serde_json::from_str(
                &event_zone_form(row["question"].to_string()).expect("a question"),
            )
            .expect("json");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
        match event_zone_form("not json".to_string()) {
            Err(StoreError::InvalidField { field, .. }) => {
                assert_eq!(field, "event zone form question")
            }
            other => panic!("expected an invalid-field error, got {other:?}"),
        }
    }

    /// The shared error rows through the phone's doors: a core error's wire
    /// reads as its object under its code, with or without the code Expo
    /// may drop, a host's own error by its code, and a later call's error as
    /// the rows say; JSON that is no question is the field error the bridge
    /// throws.
    #[test]
    fn shell_error_doors_answer_the_shared_rows() {
        const ROWS: &str = include_str!("../../cal-core/tests/fixtures/writeOutcome.json");
        let doc: serde_json::Value = serde_json::from_str(ROWS).expect("the rows parse");
        let read = |code: &serde_json::Value, message: &serde_json::Value| -> serde_json::Value {
            let handed = serde_json::json!({ "code": code, "message": message });
            serde_json::from_str(&shell_error_read(handed.to_string()).expect("read")).unwrap()
        };
        for row in doc["rows"].as_array().unwrap() {
            let wire: serde_json::Value =
                serde_json::from_str(row["wire"].as_str().unwrap()).unwrap();
            for code in [row["code"].clone(), serde_json::Value::Null] {
                let got = read(&code, &row["wire"]);
                assert_eq!(got["code"], row["code"], "{}", row["log"]);
                assert_eq!(got["error"], wire, "{}", row["log"]);
            }
        }
        for row in doc["landed"].as_array().unwrap() {
            assert_eq!(read(&row["code"], &row["wire"])["landed"], row["landed"]);
        }
        for row in doc["host_errors"].as_array().unwrap() {
            let got = read(&row["code"], &row["message"]);
            assert_eq!(
                (&got["code"], &got["error"], &got["landed"]),
                (&row["code"], &serde_json::Value::Null, &row["landed"])
            );
        }
        for row in doc["after_landed"].as_array().unwrap() {
            let question = serde_json::json!({
                "code": row["code"],
                "message": row["wire"],
                "step": row["step"],
                "others": row["others"],
            });
            let after: serde_json::Value =
                serde_json::from_str(&shell_after_landed(question.to_string()).expect("after"))
                    .unwrap();
            assert_eq!(after["code"], "network", "{}", row["log"]);
            assert_eq!(
                read(&after["code"], &after["message"])["error"],
                row["after_error"],
                "{}",
                row["log"]
            );
        }
        for (answer, field) in [
            (shell_error_read("not json".into()), "handed error"),
            (shell_after_landed("{}".into()), "after landed question"),
        ] {
            match answer {
                Err(StoreError::InvalidField { field: got, .. }) => assert_eq!(got, field),
                other => panic!("expected an invalid-field error, got {other:?}"),
            }
        }
    }

    /// Every row of the core's day-parts table through the phone's door, and
    /// a key that names no day as JSON null, never an error.
    #[test]
    fn day_parts_door_answers_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/dayParts.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let rows = doc["rows"].as_array().expect("rows");
        assert!(!rows.is_empty(), "the contract lost its rows");
        for row in rows {
            let key = row["day"].as_str().expect("a day");
            let answer: serde_json::Value =
                serde_json::from_str(&day_parts(key.to_string())).expect("json");
            assert_eq!(answer, row["expect"], "{key}");
        }
        for key in doc["refused"].as_array().expect("refused") {
            let key = key.as_str().expect("a string");
            assert_eq!(day_parts(key.to_string()), "null", "{key:?}");
        }
    }

    /// Every row of the core's series-clock table, through the phone's doors,
    /// which write "none" as "" and could get that wrong where the core cannot.
    #[test]
    fn series_clock_doors_answer_every_contract_row() {
        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/seriesClock.json");
        let doc: serde_json::Value = serde_json::from_str(CONTRACT).expect("the contract parses");

        let rows = doc["seriesClockZone"]
            .as_array()
            .expect("seriesClockZone rows");
        // The rows that reach the door's "" encoding, and the rows the rule turns on.
        assert!(
            rows.iter().any(|r| r["tzid"].is_null()),
            "the contract lost the row without a zone",
        );
        for tzid in ["", "Etc/UTC", "europe/berlin", "+05:30"] {
            assert!(
                rows.iter().any(|r| r["tzid"].as_str() == Some(tzid)),
                "the contract lost the {tzid:?} row",
            );
        }
        for row in rows {
            let tzid = row["tzid"].as_str().unwrap_or("").to_string();
            let want = row["zone"].as_str().unwrap_or("");
            assert_eq!(series_clock_zone(tzid.clone()), want, "{tzid:?}");
        }

        let canonical = doc["canonicalZone"].as_array().expect("canonicalZone rows");
        for name in ["", "asia/calcutta", "Europe/Oslo", "UTC"] {
            assert!(
                canonical.iter().any(|r| r["name"].as_str() == Some(name)),
                "the contract lost the {name:?} canonical row",
            );
        }
        for row in canonical {
            let name = row["name"]
                .as_str()
                .expect("every row names a zone")
                .to_string();
            let want = row["canonical"].as_str().unwrap_or("");
            assert_eq!(canonical_zone(name.clone()), want, "{name:?}");
        }

        let clocks = doc["expansionClock"]
            .as_array()
            .expect("expansionClock rows");
        assert!(
            clocks
                .iter()
                .any(|r| r["allDay"] == true && r["clock"].as_str() == Some("device-days")),
            "the contract lost the all-day row",
        );
        for row in clocks {
            let all_day = row["allDay"].as_bool().expect("every row says all-day");
            let tzid = row["tzid"].as_str().unwrap_or("").to_string();
            let want = row["clock"].as_str().expect("every row names a clock");
            assert_eq!(
                expansion_clock(all_day, tzid.clone()),
                want,
                "all_day={all_day} {tzid:?}",
            );
        }
    }

    /// The zone list's groups (decision 118a) through the phone's doors: every
    /// group, search and head row, as the JSON the doors read and write.
    #[test]
    fn zone_groups_door_answers_every_group_row() {
        use serde_json::{json, Value};

        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/timeZoneFilter.json");
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let labels: Vec<Value> =
            serde_json::from_str(&zone_labels().expect("the labels")).expect("a list");
        let name = |position: &Value| -> String {
            labels[position.as_u64().expect("a position") as usize]["zone"]
                .as_str()
                .expect("a zone")
                .to_string()
        };
        let question = |row: &Value| -> Value {
            let calendar = match row.get("calendar") {
                None => json!("all"),
                Some(Value::Object(written)) => {
                    let except = written["except"].as_array().expect("except");
                    Value::Array(
                        labels
                            .iter()
                            .map(|label| label["zone"].clone())
                            .filter(|zone| !except.contains(zone))
                            .collect(),
                    )
                }
                Some(word) => word.clone(),
            };
            json!({
                "today": row.get("today").cloned().unwrap_or(json!("2026-11-22T12:00:00Z")),
                "stored": row.get("stored").cloned().unwrap_or(Value::Null),
                "device": row.get("device").cloned().unwrap_or(Value::Null),
                "calendar_zones": calendar,
                "unusable": row.get("unusable").cloned().unwrap_or(json!([])),
            })
        };
        let groups_for = |row: &Value| -> Value {
            serde_json::from_str(&zone_groups(question(row).to_string()).expect("the groups"))
                .expect("groups JSON")
        };
        let main_of = |groups: &Value, entry: &Value| -> String {
            match entry["kind"].as_str() {
                Some("group") => format!(
                    "group:{}",
                    name(
                        &groups["groups"][entry["group"].as_u64().expect("a group") as usize]
                            ["members"][0]
                    )
                ),
                Some("zone") => name(&entry["position"]),
                _ => "utc".to_string(),
            }
        };

        let group_rows = doc["groups"].as_array().expect("group rows");
        // Anti-silence: the rows the rules turn on, by name.
        for note in [
            "120a",
            "Exchange cannot store Troll",
            "This device refuses America/Nuuk",
        ] {
            assert!(
                group_rows
                    .iter()
                    .any(|row| row["note"].as_str().is_some_and(|n| n.contains(note))),
                "the contract lost the {note:?} group row"
            );
        }
        for row in group_rows {
            let note = row["note"].as_str().unwrap_or("");
            let groups = groups_for(row);
            let of = row["of"].as_str().expect("of");
            let group = groups["groups"]
                .as_array()
                .expect("groups")
                .iter()
                .find(|group| {
                    group["members"]
                        .as_array()
                        .expect("members")
                        .iter()
                        .any(|m| name(m) == of)
                })
                .unwrap_or_else(|| panic!("{of} is in no group"));
            if let Some(main) = row.get("main") {
                assert_eq!(name(&group["members"][0]), *main, "{of} ({note}): main");
            }
            if let Some(named) = row.get("named") {
                let got: Vec<String> = group["named"]
                    .as_array()
                    .expect("named")
                    .iter()
                    .map(name)
                    .collect();
                assert_eq!(json!(got), *named, "{of} ({note}): named");
            }
            if let Some(more) = row.get("more") {
                assert_eq!(group["more"], *more, "{of} ({note}): more");
            }
            if let Some(pick) = row.get("pick") {
                let got = match &group["pick"] {
                    Value::Null => Value::Null,
                    pick => json!({ "zone": name(&pick["position"]), "source": pick["source"] }),
                };
                assert_eq!(got, *pick, "{of} ({note}): pick");
            }
            if let Some(refusal) = row.get("refusal") {
                assert_eq!(group["refusal"], *refusal, "{of} ({note}): refusal");
            }
            if let Some(standard) = row.get("standard") {
                assert_eq!(
                    group["standard"]["seconds"], *standard,
                    "{of} ({note}): standard"
                );
            }
        }

        for row in doc["groupMains"].as_array().expect("main rows") {
            let groups = groups_for(row);
            let mains: Vec<String> = groups["groups"]
                .as_array()
                .expect("groups")
                .iter()
                .filter(|group| group["members"].as_array().expect("members").len() > 1)
                .map(|group| name(&group["members"][0]))
                .collect();
            assert_eq!(json!(mains), row["mains"]);
        }

        let regions: Vec<Value> = doc["regions"]["en"]
            .as_object()
            .expect("region names")
            .iter()
            .map(|(region, name)| json!({ "region": region, "name": name }))
            .collect();
        let search_rows = doc["groupSearch"].as_array().expect("group search rows");
        for query in ["+2", "+0", "-4", "   ", "Vienna"] {
            assert!(
                search_rows.iter().any(|row| row["query"] == query),
                "the contract lost the {query:?} group search row"
            );
        }
        for row in search_rows {
            let query = row["query"].as_str().expect("a query");
            let groups = groups_for(row);
            let offsets = match row.get("offsets") {
                Some(asked) => serde_json::from_str::<Value>(
                    &zone_offsets(asked.to_string()).expect("the offsets"),
                )
                .expect("offsets JSON"),
                None => Value::Null,
            };
            let asked = json!({
                "query": query, "region_names": regions, "offsets": offsets, "groups": groups
            });
            let answer: Value =
                serde_json::from_str(&zone_search(asked.to_string()).expect("a search"))
                    .expect("an answer");
            assert_eq!(answer["kind"], row["kind"], "{query:?}: kind");
            let hits = answer["hits"].as_array().expect("hits");
            if let Some(want) = row.get("hits") {
                let got: Vec<Value> = hits
                    .iter()
                    .map(|hit| json!(main_of(&groups, &hit["entry"])))
                    .collect();
                let want: Vec<Value> = want
                    .as_array()
                    .expect("hits")
                    .iter()
                    .map(|want| match want {
                        Value::String(_) => want.clone(),
                        _ => want["zone"].clone(),
                    })
                    .collect();
                assert_eq!(hits.len(), want.len(), "{query:?}: {hits:?}");
                assert_eq!(got, want, "{query:?}");
            }
            if let Some(count) = row.get("count") {
                assert_eq!(json!(hits.len()), *count, "{query:?}: count");
            }
        }

        for row in doc["head"].as_array().expect("head rows") {
            let groups = groups_for(row);
            let got: Vec<Value> = groups["head"]
                .as_array()
                .expect("head")
                .iter()
                .map(|entry| entry["kind"].clone())
                .collect();
            let want: Vec<Value> = row["expect"]
                .as_array()
                .expect("expect")
                .iter()
                .map(|entry| entry["kind"].clone())
                .collect();
            assert_eq!(got, want, "{}", row["note"]);
        }
    }

    /// The core's zone list table through the phone's doors, every section but
    /// the fold, which no door hands out: the JSON each door reads and writes,
    /// which the core's own test never crosses.
    #[test]
    fn zone_list_doors_answer_every_contract_row() {
        use serde_json::{json, Value};

        const CONTRACT: &str = include_str!("../../cal-core/tests/fixtures/timeZoneFilter.json");
        let doc: Value = serde_json::from_str(CONTRACT).expect("the contract parses");
        let labels: Vec<Value> =
            serde_json::from_str(&zone_labels().expect("the labels")).expect("a list");
        let zone_of = |entry: &Value| -> String {
            match entry["position"].as_u64() {
                Some(position) => labels[position as usize]["zone"]
                    .as_str()
                    .expect("a zone")
                    .to_string(),
                None => "utc".to_string(),
            }
        };

        // Anti-silence, here and below: the rows the rules turn on, by name, the
        // same the core names.
        let label_rows = doc["labels"].as_array().expect("label rows");
        for zone in ["Europe/Berlin", "America/Indiana/Indianapolis"] {
            assert!(
                label_rows.iter().any(|row| row["zone"] == zone),
                "the contract lost the {zone} label row"
            );
        }
        for row in label_rows {
            assert!(labels.contains(row), "{row}");
        }
        let not_listed = doc["notListed"].as_array().expect("notListed");
        for name in ["EST5EDT", "Europe/Oslo"] {
            assert!(
                not_listed.iter().any(|listed| listed == name),
                "the contract lost {name} from notListed"
            );
        }
        for name in not_listed {
            assert!(
                labels.iter().all(|label| label["zone"] != *name),
                "{name} is listed"
            );
        }

        let rows = doc["search"].as_array().expect("search rows");
        // Anti-silence: the same rows the core names, since this door runs
        // every one of them, offsets included.
        for query in [
            "kiev",
            "Oslo",
            "Montreal",
            "Zuerich",
            "Wien",
            "Europa",
            "GMT",
            "   ",
            "5:30",
            "−3:30",
            "+5",
            "berlin europa",
            "enix",
            "Europe/Kiev",
            "+0",
            "+00:09",
        ] {
            assert!(
                rows.iter().any(|row| row["query"] == query),
                "the contract lost the {query:?} row"
            );
        }
        for row in rows {
            let query = row["query"].as_str().expect("a query");
            let regions: Vec<Value> = doc["regions"][row["regions"].as_str().expect("a set")]
                .as_object()
                .expect("region names")
                .iter()
                .map(|(region, name)| json!({ "region": region, "name": name }))
                .collect();
            let offsets = match row.get("offsets") {
                Some(asked) => serde_json::from_str::<Value>(
                    &zone_offsets(asked.to_string()).expect("the offsets"),
                )
                .expect("offsets JSON"),
                None => Value::Null,
            };
            let question = json!({ "query": query, "region_names": regions, "offsets": offsets });
            let answer: Value =
                serde_json::from_str(&zone_search(question.to_string()).expect("a search"))
                    .expect("an answer");
            let hits = answer["hits"].as_array().expect("hits");
            let hit_is = |hit: &Value, want: &Value| {
                zone_of(&hit["entry"]) == want["zone"].as_str().unwrap_or_default()
                    && hit["via"] == want["via"]
                    && match want.get("also") {
                        None => hit["also"].is_null(),
                        Some(also) => {
                            hit["also"]["label"] == also["label"]
                                && also
                                    .get("name")
                                    .is_none_or(|name| hit["also"]["name"] == *name)
                                && also
                                    .get("kind")
                                    .is_none_or(|kind| hit["also"]["kind"] == *kind)
                        }
                    }
            };
            if let Some(want) = row["hits"].as_array() {
                assert_eq!(hits.len(), want.len(), "{query:?}");
                for (hit, want) in hits.iter().zip(want) {
                    assert!(hit_is(hit, want), "{query:?}: got {hit}, want {want}");
                }
            }
            if let Some(count) = row["count"].as_u64() {
                assert_eq!(hits.len() as u64, count, "{query:?}");
            }
            for want in row["includes"].as_array().into_iter().flatten() {
                assert!(
                    hits.iter().any(|hit| hit_is(hit, want)),
                    "{query:?}: missing {want}"
                );
            }
            for zone in row["excludes"].as_array().into_iter().flatten() {
                let zone = zone.as_str().unwrap_or_default();
                assert!(
                    hits.iter().all(|hit| zone_of(&hit["entry"]) != zone),
                    "{query:?}: {zone} must not be a hit"
                );
            }
        }

        // A question the core refuses comes back as an error, not a panic.
        let short: Vec<Value> = doc["regions"]["de"]
            .as_object()
            .expect("region names")
            .iter()
            .skip(1)
            .map(|(region, name)| json!({ "region": region, "name": name }))
            .collect();
        let refused = zone_search(json!({ "query": "berlin", "region_names": short }).to_string());
        assert!(
            matches!(refused, Err(StoreError::InvalidField { .. })),
            "{refused:?}"
        );

        let plain = |choice: &Value| -> Value {
            let mut choice = choice.clone();
            if let Some(object) = choice.as_object_mut() {
                if let Some(position) = object.remove("position") {
                    let position = position.as_u64().expect("a position") as usize;
                    object.insert("zone".to_string(), labels[position]["zone"].clone());
                }
            }
            choice
        };
        let choices = doc["choice"].as_array().expect("choice rows");
        assert!(
            choices.iter().any(|row| row["stored"] == "Europe/Kiev"),
            "the contract lost the stored Europe/Kiev row"
        );
        assert!(
            choices.iter().any(|row| row["device"] == "Asia/Calcutta"),
            "the contract lost the device Asia/Calcutta row"
        );
        for row in choices {
            let question = json!({
                "stored": row["stored"],
                "device": row.get("device").cloned().unwrap_or(Value::Null),
            });
            let answer: Value =
                serde_json::from_str(&zone_choice(question.to_string()).expect("a choice"))
                    .expect("an answer");
            assert_eq!(
                plain(&answer["stored"]),
                row["expect"]["stored"],
                "{question}"
            );
            assert_eq!(
                plain(&answer["device"]),
                row["expect"].get("device").cloned().unwrap_or(Value::Null),
                "{question}"
            );
        }

        let offset_rows = doc["offsets"].as_array().expect("offset rows");
        for zone in [
            "Europe/Dublin",
            "Australia/Lord_Howe",
            "Europe/Paris",
            "Asia/Almaty",
        ] {
            assert!(
                offset_rows.iter().any(|row| row["zone"] == zone),
                "the contract lost the {zone} rows"
            );
        }
        for row in offset_rows {
            let asked = json!({ "at": row["at"], "today": row["today"] });
            let answer: Value =
                serde_json::from_str(&zone_offsets(asked.to_string()).expect("the offsets"))
                    .expect("offsets JSON");
            let position = labels
                .iter()
                .position(|label| label["zone"] == row["zone"])
                .expect("a listed zone");
            let listed = &answer["zones"][position];
            assert_eq!(listed["offset"]["seconds"], row["seconds"], "{row}");
            for field in ["sign", "hh", "mm"] {
                if let Some(want) = row.get(field) {
                    assert_eq!(listed["offset"][field], *want, "{field} of {row}");
                }
            }
            if let Some(standard) = row.get("standard") {
                assert_eq!(
                    listed["standard"]["seconds"], *standard,
                    "standard of {row}"
                );
            }
        }

        let order_rows = doc["order"].as_array().expect("order rows");
        assert!(
            order_rows
                .iter()
                .any(|row| row["utcBefore"] == "Africa/Abidjan"),
            "the contract lost the order row"
        );
        for row in order_rows {
            let asked = json!({ "at": row["at"], "today": row["today"] });
            let answer: Value =
                serde_json::from_str(&zone_offsets(asked.to_string()).expect("the offsets"))
                    .expect("offsets JSON");
            let names: Vec<String> = answer["order"]
                .as_array()
                .expect("the order")
                .iter()
                .map(&zone_of)
                .collect();
            let zones = |key: &str| -> Vec<String> {
                row[key]
                    .as_array()
                    .expect("zones")
                    .iter()
                    .map(|zone| zone.as_str().expect("a zone").to_string())
                    .collect()
            };
            let head = zones("head");
            let tail = zones("tail");
            assert_eq!(names[..head.len()], head[..], "the head of the list");
            assert_eq!(
                names[names.len() - tail.len()..],
                tail[..],
                "the tail of the list"
            );
            let utc = names
                .iter()
                .position(|name| name == "utc")
                .expect("the UTC entry");
            assert_eq!(
                names[utc + 1],
                row["utcBefore"].as_str().unwrap_or_default()
            );
        }
    }
}

//! A synchronous door from the desktop frontend into `cal-core`.
//!
//! # The problem this exists to answer
//!
//! Mobile can already call Rust synchronously: `Function("parseAttendee")` in
//! the Expo module (as opposed to `AsyncFunction`) is a direct call that
//! returns a value, not a promise, and it ships today. A future native
//! frontend — the reMarkable port — gets the same for free, because native code
//! links Rust and calls it.
//!
//! The desktop is the one surface that cannot. Its UI runs in a webview, and
//! the only road from a webview to the Tauri process is `invoke`, which is IPC
//! and therefore always asynchronous. That matters because a React render
//! function must return finished UI in one turn: `await` inside it is not slow,
//! it is impossible. A rule needed DURING render — and `priorityRank` is needed
//! inside `Array.prototype.sort` comparators, which cannot await at all — can
//! only move into the core if the core can be called synchronously.
//!
//! WebAssembly is that road: the same Rust, compiled into the webview instead
//! of living in another process. Instantiating the module is asynchronous, but
//! that happens ONCE at app start; afterwards every call is an ordinary
//! synchronous function call.
//!
//! # Two layers, and why the split is not cosmetic
//!
//! [`rules`] is ordinary Rust: it answers with [`WireError`], knows nothing
//! about JavaScript, and is tested on the host like anything else. The
//! `#[wasm_bindgen]` functions below are the shell — they translate, and that
//! is all they do.
//!
//! The split is load-bearing, and it cost a full test run to learn why:
//! `JsValue` is NOT inert off the wasm target. `JsValue::from_str` compiles
//! everywhere and then **aborts** when called on the host —
//! `STATUS_STACK_BUFFER_OVERRUN`, a non-unwinding panic that takes the whole
//! test binary with it, not a failure the harness can report. A host test that
//! exercised an error path therefore killed the run. With the rules answering
//! in plain Rust, they can be tested on the host, and the shell's translation
//! is exercised where it actually lives, in wasm: by the desktop tests, which
//! `src/test-setup.ts` runs against the real module
//! (`src/intl/taskPriority.test.ts`, `src/intl/collation.test.ts`, the
//! `src/intl/*.contract.test.ts`).
//!
//! # Where this crate ends up
//!
//! In the DESKTOP repository, once the UIs move out. It is the desktop's
//! binding to the core, and the desktop repo builds it as part of its own
//! build — a Tauri app is a Rust binary (`src-tauri`), so that repo carries a
//! Rust toolchain either way. The core repository stays what it is: domain
//! logic and the plugin system, shipping no artifacts of its own.
//!
//! That is why "pure marshalling" is a rule here and not a preference. When
//! this crate moves, **no rule may move with it**. Anything more than a
//! translation and a piece of the domain would leave the core, which is the
//! failure the whole split exists to prevent.
//!
//! `cal-ffi` is the contrast, and the reason to be strict: it is nominally the
//! mobile binding, but it holds the mobile `Host` — orchestration over
//! `host-core`, the registry, the cache and sync. That is logic, so `cal-ffi`
//! will have to be SPLIT rather than moved. This crate is designed so the same
//! question never arises for it.
//!
//! # Why this wraps so little
//!
//! It deliberately carries only rules with no policy attached — no i18n keys,
//! no glyphs. Both of those are open questions (does the core return keys or
//! prose? is `★` domain or typography?), and answering them by accident would
//! be deciding them.
//!
//! # The boundary is strings
//!
//! `TaskPriority` cannot carry `#[wasm_bindgen]`: it lives in `cal-core`, which
//! twelve adapter repositories compile against, and none of them should grow a
//! WebAssembly dependency. So the enum crosses as the same lowercase string
//! serde already writes on every wire in this app, and is parsed here. An
//! unknown value is an ERROR rather than a default: a silent fallback would
//! answer confidently for a value nobody wrote.

use wasm_bindgen::prelude::*;

pub mod rules;

use rules::WireError;

fn to_js(err: WireError) -> JsValue {
    JsValue::from_str(&err.to_string())
}

/// Does this task carry the TOP priority — the one level that survives in the
/// two-level system, where it is called "important" rather than "high"?
#[wasm_bindgen(js_name = isImportantPriority)]
pub fn is_important_priority(priority: &str) -> Result<bool, JsValue> {
    rules::is_important_priority(priority).map_err(to_js)
}

/// Sort rank for a priority: 0 sorts first.
///
/// The interesting one. Its callers are `Array.prototype.sort` comparators
/// (`src/components/BacklogRail.tsx`), which are synchronous by construction —
/// an async comparator returns promises, and every promise compares equal, so
/// the list would come out in arbitrary order. This is the call that decides
/// whether a rule can live in the core at all.
///
/// `scale` is the user's priority lens: `"three"` (low/medium/high) or `"two"`
/// (important / normal), from the synced `tasks.twoLevelPriority` setting.
#[wasm_bindgen(js_name = priorityRank)]
pub fn priority_rank(priority: &str, scale: &str) -> Result<u32, JsValue> {
    rules::priority_rank(priority, scale).map_err(to_js)
}

/// The priority a task gets when the user clears "important" in the two-level
/// system: whatever it already had, as long as that is not the top one.
///
/// Unchecking must not rewrite `low` into `medium`. Both read as "normal" and
/// look identical on every surface, so the write would change nothing the user
/// can see while changing what other clients — and the three-level system, if
/// they switch back — display. `undefined`/`null` means the task carried
/// nothing before; `medium` is the neutral answer.
#[wasm_bindgen(js_name = normalPriority)]
pub fn normal_priority(previous: Option<String>) -> Result<String, JsValue> {
    rules::normal_priority(previous.as_deref()).map_err(to_js)
}

/// Compare two NAMES — an account, a container, a contact, a day marker.
///
/// Case- and accent-insensitive: "Arbeit" and "arbeit" are one name to a
/// person, and a list mixing them must not split into two blocks. Replaces
/// `localeCompare(…, { sensitivity: 'base' })`.
///
/// `languageTag` is the language the USER chose in Aperio, not the one the
/// operating system reports. Every call this replaces passed `undefined` and
/// therefore followed the runtime — so someone reading Aperio in German on an
/// English system got English ordering.
#[wasm_bindgen(js_name = compareNames)]
pub fn compare_names(a: &str, b: &str, language_tag: &str) -> i32 {
    rules::names(a, b, language_tag)
}

/// Compare two TITLES — task titles, section names, anything the user typed.
///
/// Digit runs order by value ("Kapitel 2" before "Kapitel 10"), and case
/// separates, unlike [`compare_names`]. Replaces the bare `localeCompare` and
/// the `{ numeric: true }` one.
#[wasm_bindgen(js_name = compareTitles)]
pub fn compare_titles(a: &str, b: &str, language_tag: &str) -> i32 {
    rules::titles(a, b, language_tag)
}

/// Find the online meeting in an event, or answer `"null"`.
///
/// `sourcesJson` is `{providerField?, icalendarConference[], vendorProperties[],
/// location?, description?}` — the fields a detector looks at, in the order it
/// prefers them. The answer is a `ConferenceLink` as JSON, or the string
/// `"null"` when there is no meeting, which is what an ordinary appointment
/// gets and therefore the commonest answer of all.
///
/// The first thing to cross this boundary that is not a bare value. It still
/// crosses as a string: `serde_json` is already in this module's graph — the
/// core needs it for the extras codec — so JSON costs nothing here and gives
/// both doors one shape, which is what keeps them from drifting in what they
/// accept.
#[wasm_bindgen(js_name = detectConference)]
pub fn detect_conference(sources_json: &str) -> Result<String, JsValue> {
    rules::detect_conference(sources_json).map_err(to_js)
}

/// Copies worth offering among one day's rows.
///
/// `input_json` is `{events[], groups[], declines[]}`; the answer is a
/// `[{first, second}]` array of POSITIONS in `events`, because the caller is
/// already holding the rows and echoing them back would say nothing new.
#[wasm_bindgen(js_name = findGroupSuggestions)]
pub fn find_group_suggestions(input_json: &str) -> Result<String, JsValue> {
    rules::find_group_suggestions(input_json).map_err(to_js)
}

/// The row that most looks like a copy of an anchor.
///
/// `input_json` is `{anchor, candidates[]}`; the answer is the position in
/// `candidates`, or `"null"`.
#[wasm_bindgen(js_name = suggestGroupMate)]
pub fn suggest_group_mate(input_json: &str) -> Result<String, JsValue> {
    rules::suggest_group_mate(input_json).map_err(to_js)
}

/// Which rows of a window survive the meeting-duplicate filter.
///
/// The whole window crosses at once, and the answer is the POSITIONS that
/// stay. The rule this replaces reached the detection once per row — twice, in
/// fact — so a day view crossed this boundary forty times to answer one
/// question about forty rows.
#[wasm_bindgen(js_name = withoutDuplicateMeetings)]
pub fn without_duplicate_meetings(events_json: &str) -> Result<String, JsValue> {
    rules::without_duplicate_meetings(events_json).map_err(to_js)
}

/// The (meeting, appointment) pairs that should become groups.
///
/// `{events[], groups[], declines[]}` in, `[{meeting, event, joinUrl}]` out,
/// where `meeting` and `event` are POSITIONS in `events`. The join URL is
/// folded here, by a real URL parser — see `cal_core::normalize_join_url` for
/// what a hand-rolled fold would get wrong.
#[wasm_bindgen(js_name = findMeetingLinkPairs)]
pub fn find_meeting_link_pairs(input_json: &str) -> Result<String, JsValue> {
    rules::find_meeting_link_pairs(input_json).map_err(to_js)
}

/// Fold a join URL to what two spellings of the same link agree on.
///
/// Exported on its own because the pairing above is not the only thing that
/// may ever need the identity, and because a rule with no caller of its own is
/// hard to test through a door.
#[wasm_bindgen(js_name = normalizeJoinUrl)]
pub fn normalize_join_url(url: &str) -> String {
    rules::normalize_join_url(url)
}

/// The zone a series repeats on: the stored name when it is a zone, `""` when
/// the series repeats on UTC — no zone, a UTC name, or a name tzdata does not
/// know. A plain string door, not JSON: every expansion of a series asks.
#[wasm_bindgen(js_name = seriesClockZone)]
pub fn series_clock_zone(tzid: &str) -> String {
    rules::series_clock_zone(tzid)
}

/// tzdata's spelling of the zone a name resolves to (`Asia/Calcutta` is
/// `Asia/Kolkata`), `""` for a name tzdata does not know.
#[wasm_bindgen(js_name = canonicalZone)]
pub fn canonical_zone(name: &str) -> String {
    rules::canonical_zone(name)
}

/// Which clock a series is read on: `device-days` for an all-day series,
/// `zone` for the wall clock of the zone it stores, `utc` otherwise. `""` for
/// the tzid means the series stores none. The zone of the device itself stays
/// with the caller — the core reads no clock.
#[wasm_bindgen(js_name = expansionClock)]
pub fn expansion_clock(all_day: bool, tzid: &str) -> String {
    rules::expansion_clock(all_day, tzid)
}

/// A question about a series' clock as JSON (`wallOf`, `instantOf`,
/// `untilOn`), its answer as JSON, `null` for text that names no instant,
/// date or time. See `cal_core::wall_clock`.
#[wasm_bindgen(js_name = wallClock)]
pub fn wall_clock(question_json: &str) -> Result<String, JsValue> {
    rules::wall_clock(question_json).map_err(to_js)
}

/// Changing the clock a series repeats on, as JSON: whether the editors ask
/// which days to keep, and the two answers; `null` for a start that names no
/// instant. See `cal_core::series_clock_change`.
#[wasm_bindgen(js_name = seriesClockChange)]
pub fn series_clock_change(question_json: &str) -> Result<String, JsValue> {
    rules::series_clock_change(question_json).map_err(to_js)
}

/// Where the changed occurrences (`RECURRENCE-ID`s) of a series moved onto a
/// new clock now stand, as JSON: the slots that move, from and to; `null` for
/// a start that names no instant. See `cal_core::moved_slots`.
#[wasm_bindgen(js_name = movedSlots)]
pub fn moved_slots(question_json: &str) -> Result<String, JsValue> {
    rules::moved_slots(question_json).map_err(to_js)
}

/// The zone part of an event's form, as JSON: how its edges open, what it
/// shows, what a save writes and still asks, the device's default, a pick, a
/// switch, keeping the series' zone, a row going into a calendar and the
/// zones onto a copy; `null` where an instant is not RFC 3339 or a pick does
/// not go through. See `cal_core::event_zone_form`.
#[wasm_bindgen(js_name = eventZoneForm)]
pub fn event_zone_form(question_json: &str) -> Result<String, JsValue> {
    rules::event_zone_form(question_json).map_err(to_js)
}

/// What a shell reads from an error a host handed it, as JSON: a
/// `HandedError` in (its code and its message), a `ShellError` out — its
/// code, its object, whether it landed. See `cal_core::shell_error`.
#[wasm_bindgen(js_name = shellErrorRead)]
pub fn shell_error_read(handed_json: &str) -> Result<String, JsValue> {
    rules::shell_error_read(handed_json).map_err(to_js)
}

/// What the error a later call of a save met becomes when an earlier call of
/// it landed, as JSON: an `AfterLandedQuestion` in, the `HandedError` a host
/// would hand on out. See `cal_core::shell_error::after_landed`.
#[wasm_bindgen(js_name = shellAfterLanded)]
pub fn shell_after_landed(question_json: &str) -> Result<String, JsValue> {
    rules::shell_after_landed(question_json).map_err(to_js)
}

/// What one copy of a series gets when the series' zone change is carried to
/// it, as JSON: unchanged, the copy as written on its new clock, or refused
/// with a reason. See `cal_core::zone_carry`.
#[wasm_bindgen(js_name = zoneCarry)]
pub fn zone_carry(question_json: &str) -> Result<String, JsValue> {
    rules::zone_carry(question_json).map_err(to_js)
}

/// The IANA tzdata release this module's zones were built from, which the
/// desktop compares with its host's at startup (decision 104a).
#[wasm_bindgen(js_name = tzdataVersion)]
pub fn tzdata_version() -> String {
    cal_core::tzdata_version().to_string()
}

/// The world zone list's names: every listed zone's id, city, area and region,
/// by position. See `cal_core::zone_list`.
#[wasm_bindgen(js_name = zoneLabels)]
pub fn zone_labels() -> Result<String, JsValue> {
    rules::zone_labels().map_err(to_js)
}

/// A search over the world zone list: `{query, region_names, offsets, groups}`
/// in, the hits out — in list order when offsets are given, else the UTC entry
/// first and then by position; groups for a query of offsets alone when groups
/// are given (decision 121a).
#[wasm_bindgen(js_name = zoneSearch)]
pub fn zone_search(input_json: &str) -> Result<String, JsValue> {
    rules::zone_search(input_json).map_err(to_js)
}

/// Where a stored zone and the device's zone stand in the list.
#[wasm_bindgen(js_name = zoneChoice)]
pub fn zone_choice(input_json: &str) -> Result<String, JsValue> {
    rules::zone_choice(input_json).map_err(to_js)
}

/// Every listed zone's offset at `at` and standard offset as of `today`, and
/// the list's order: `{at, today}` in. See `cal_core::zone_offsets`.
#[wasm_bindgen(js_name = zoneOffsets)]
pub fn zone_offsets(input_json: &str) -> Result<String, JsValue> {
    rules::zone_offsets(input_json).map_err(to_js)
}

/// The list as groups of zones with the same rules from today on (decision
/// 118a), the rows above it and every zone's marks: `{today, stored, device,
/// calendar_zones, unusable}` in. See `cal_core::zone_groups`.
#[wasm_bindgen(js_name = zoneGroups)]
pub fn zone_groups(input_json: &str) -> Result<String, JsValue> {
    rules::zone_groups(input_json).map_err(to_js)
}

/// Fold each group's members into a single row, keeping the input order.
///
/// `{events[], groups[]}` in, one row per surviving slot out — each naming the
/// POSITION of the event to draw, which is not always the slot's own.
#[wasm_bindgen(js_name = collapseEventGroups)]
pub fn collapse_event_groups(input_json: &str) -> Result<String, JsValue> {
    rules::collapse_event_groups(input_json).map_err(to_js)
}

/// What carrying an edit to a group's other copies would do.
#[wasm_bindgen(js_name = planCarry)]
pub fn plan_carry(input_json: &str) -> Result<String, JsValue> {
    rules::plan_carry(input_json).map_err(to_js)
}

/// The fields of the standalone row a carried OCCURRENCE edit creates, or
/// `"null"` when the instant cannot be read.
#[wasm_bindgen(js_name = occurrenceCarryFields)]
pub fn occurrence_carry_fields(input_json: &str) -> Result<String, JsValue> {
    rules::occurrence_carry_fields(input_json).map_err(to_js)
}

/// The fields of the row a carried "this and all following" edit creates, or
/// `"null"` when the cut point cannot be read.
#[wasm_bindgen(js_name = futureCarryFields)]
pub fn future_carry_fields(input_json: &str) -> Result<String, JsValue> {
    rules::future_carry_fields(input_json).map_err(to_js)
}

/// The carried fields laid over a member's own current values.
#[wasm_bindgen(js_name = carryOntoFields)]
pub fn carry_onto(input_json: &str) -> Result<String, JsValue> {
    rules::carry_onto(input_json).map_err(to_js)
}

/// The task view's rows: which group each task lands in, in which order,
/// under which header, at what depth. Asked inside `useMemo`, so synchronous.
#[wasm_bindgen(js_name = groupTasks)]
pub fn group_tasks(input_json: &str) -> Result<String, JsValue> {
    rules::group_tasks(input_json).map_err(to_js)
}

/// The tasks a calendar day shows, with what each chip carries. Asked inside `useMemo`, so synchronous.
#[wasm_bindgen(js_name = tasksOnDays)]
pub fn tasks_on_days(input_json: &str) -> Result<String, JsValue> {
    rules::tasks_on_days(input_json).map_err(to_js)
}
/// The two calendar weeks the backlog rail splits its deadlines into.
#[wasm_bindgen(js_name = backlogWeeks)]
pub fn backlog_weeks(input_json: &str) -> Result<String, JsValue> {
    rules::backlog_weeks(input_json).map_err(to_js)
}
/// Deadline-carrying items by week, as positions.
#[wasm_bindgen(js_name = splitDeadlinesByWeek)]
pub fn split_deadlines_by_week(input_json: &str) -> Result<String, JsValue> {
    rules::split_deadlines_by_week(input_json).map_err(to_js)
}

/// Every i18n key of the task vocabulary, as one table: read once at
/// install, never asked per chip.
#[wasm_bindgen(js_name = taskI18nKeys)]
pub fn task_i18n_keys() -> String {
    rules::task_i18n_keys()
}

/// How far every parent's subtasks are, for a whole task list at once.
#[wasm_bindgen(js_name = subtaskProgress)]
pub fn subtask_progress(input_json: &str) -> Result<String, JsValue> {
    rules::subtask_progress(input_json).map_err(to_js)
}

/// The writes a task's status change plans: the root, its descendants, its
/// ancestors — in application order.
#[wasm_bindgen(js_name = planStatusCascade)]
pub fn plan_status_cascade(input_json: &str) -> Result<String, JsValue> {
    rules::plan_status_cascade(input_json).map_err(to_js)
}

/// The ancestors re-derived after a subtask was created or deleted.
#[wasm_bindgen(js_name = planAncestorRecompute)]
pub fn plan_ancestor_recompute(input_json: &str) -> Result<String, JsValue> {
    rules::plan_ancestor_recompute(input_json).map_err(to_js)
}

/// The "started → pin to today" companion date, or null.
#[wasm_bindgen(js_name = autoDateOnStart)]
pub fn auto_date_on_start(input_json: &str) -> Result<String, JsValue> {
    rules::auto_date_on_start(input_json).map_err(to_js)
}

/// The occurrences of recurring scheduled tasks inside a window: which
/// input task, on which day, real or projected.
#[wasm_bindgen(js_name = expandTaskOccurrences)]
pub fn expand_task_occurrences(input_json: &str) -> Result<String, JsValue> {
    rules::expand_task_occurrences(input_json).map_err(to_js)
}

/// The next occurrence of a repeating task after a day, or null.
#[wasm_bindgen(js_name = nextTaskOccurrence)]
pub fn next_task_occurrence(input_json: &str) -> Result<String, JsValue> {
    rules::next_task_occurrence(input_json).map_err(to_js)
}

/// What "move to this day" can be on a source that owns the date.
#[wasm_bindgen(js_name = occurrenceMoveTarget)]
pub fn occurrence_move_target(input_json: &str) -> Result<String, JsValue> {
    rules::occurrence_move_target(input_json).map_err(to_js)
}

/// Who holds a task after a status change: positions of the assignees that
/// stay, or "take me", or nothing.
#[wasm_bindgen(js_name = selfAssignOnStatusChange)]
pub fn self_assign_on_status_change(input_json: &str) -> Result<String, JsValue> {
    rules::self_assign_on_status_change(input_json).map_err(to_js)
}

/// How many people a list can hold on one task.
#[wasm_bindgen(js_name = taskAssignmentMode)]
pub fn task_assignment_mode(input_json: &str) -> Result<String, JsValue> {
    rules::task_assignment_mode(input_json).map_err(to_js)
}

/// Which of the given assignees a list can hold: positions.
#[wasm_bindgen(js_name = clampAssignees)]
pub fn clamp_assignees(input_json: &str) -> Result<String, JsValue> {
    rules::clamp_assignees(input_json).map_err(to_js)
}

/// What a description's signature block says, or null.
#[wasm_bindgen(js_name = signatureIn)]
pub fn signature_in(input_json: &str) -> Result<String, JsValue> {
    rules::signature_in(input_json).map_err(to_js)
}

/// The description without its signature block.
#[wasm_bindgen(js_name = stripSignature)]
pub fn strip_signature(input_json: &str) -> Result<String, JsValue> {
    rules::strip_signature(input_json).map_err(to_js)
}

/// The description with a body as its signature block — replacing, never
/// stacking.
#[wasm_bindgen(js_name = applySignature)]
pub fn apply_signature(input_json: &str) -> Result<String, JsValue> {
    rules::apply_signature(input_json).map_err(to_js)
}

/// One question to the day-start rules — overdue, slipped, pinned, reminded,
/// days to a deadline, "move to today", the fire gate — and its answer.
#[wasm_bindgen(js_name = dayStart)]
pub fn day_start(input_json: &str) -> Result<String, JsValue> {
    rules::day_start(input_json).map_err(to_js)
}

/// One question to the task-settings rules — reading the stored settings, a
/// list's effective settings, what a change stores — and its answer.
#[wasm_bindgen(js_name = taskSettings)]
pub fn task_settings(input_json: &str) -> Result<String, JsValue> {
    rules::task_settings(input_json).map_err(to_js)
}

/// Shifting a recurring series by whole days: the rule a drag of the whole
/// series onto another day writes, or why it cannot move.
#[wasm_bindgen(js_name = seriesShift)]
pub fn series_shift(input_json: &str) -> Result<String, JsValue> {
    rules::series_shift(input_json).map_err(to_js)
}

/// The deleted occurrences a series keeps when "this and all following" writes
/// it from the cut on: by their place, or by their day (decisions 152, 188).
#[wasm_bindgen(js_name = tailExceptions)]
pub fn tail_exceptions(input_json: &str) -> Result<String, JsValue> {
    rules::tail_exceptions(input_json).map_err(to_js)
}

/// A repeat rule in words: the keys and values a sentence is built from, or
/// why the rule has no sentence (decision 84a).
#[wasm_bindgen(js_name = recurrenceSummary)]
pub fn recurrence_summary(input_json: &str) -> Result<String, JsValue> {
    rules::recurrence_summary(input_json).map_err(to_js)
}

/// The parts a repeat rule takes from the day a series starts on: weekday,
/// day of the month, nth weekday, last week, month (cal_core::day_parts).
#[wasm_bindgen(js_name = dayParts)]
pub fn day_parts(day_key: &str) -> String {
    rules::day_parts(day_key)
}

/// The calendar week each day is shown in, with its ISO number (DESIGN §5.2).
#[wasm_bindgen(js_name = calendarWeeks)]
pub fn calendar_weeks(input_json: &str) -> Result<String, JsValue> {
    rules::calendar_weeks(input_json).map_err(to_js)
}

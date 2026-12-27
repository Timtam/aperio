//! The recurring-task projection: which occurrences a recurring scheduled
//! task shows inside a window, one step of the same walk, and what "move to
//! this day" can be on a source that owns the date.
//!
//! Was `shared/expandTaskOccurrences.ts`, run on both calendar surfaces and
//! by the widget snapshot while rendering. A recurring dated task shows on
//! EVERY planned day of the window, like a recurring event, not only on its
//! single current `scheduled_date`; the days it shows on have to be the same
//! on the phone and on the desktop, and they have to match the instances the
//! backend spawner ([`crate::spawn`]) will actually create — so the walk lives
//! here, once, on the spawner's own stepping, and each surface asks it through
//! its door.
//!
//! # Positions and days, never rows
//!
//! The answer is a list of [`OccurrenceRow`]s: which input task, on which
//! day, real or projected. The occurrence on the task's own `scheduled_date`
//! is the REAL, interactive task; every other one is a read-only projection.
//! The shell builds the projected copy and its id (`<id> occ <day>`) and
//! decodes it back — the encoding is the surface's (DESIGN §4.5 a), the core
//! never echoes a row.
//!
//! # What can be projected
//!
//! Only a DETERMINISTIC, DATED, SCHEDULE-placement rule on a non-terminal
//! task: anchor `from_date` (a `from_completion` rule's future dates depend on
//! when each turn is checked off), placement `schedule` (a backlog rule's next
//! turn is undated), a `scheduled_date` as the base (or the day the turn had before
//! it was moved, [`crate::Task::moved_from`]), and a status that is not
//! completed or cancelled (a terminal instance's future days belong to the
//! next open instance the backend spawns). Everything else passes through
//! unchanged, in place, with its own day.
//!
//! # One reading of a rule
//!
//! The spawner and the projector step the same way ([`crate::spawn::advance`],
//! `crate::spawn::next_trigger`) and read a rule the same way: a fixed date
//! that names no calendar day (day 0 or 32, month 13) is dropped and, with none
//! left, the frequency walks; a day of month outside 1..=31 is no day of month.
//! That was the projector's reading from the start — the TypeScript sanitised
//! the rule before it looked — and the spawner clamped instead until it was
//! brought in line (`spawn.rs`, "One reading of a rule"), so the days the
//! calendar shows are the days a completion creates. Pinned row by row in
//! `tests/fixtures/taskOccurrences.json`, measured from the TypeScript this
//! replaces; the `contract` module below reads it, and so does the TypeScript
//! contract test on the other side of the boundary. One quirk was not carried
//! over: JavaScript's `Date.UTC` mapped the years 0 to 99 onto 1900 to 1999,
//! so a base in such a year walked into the twentieth century; chrono stays in
//! the year, as the spawner always has.
//!
//! # Bounds
//!
//! `max_per_task` (default 400) caps the RENDERED occurrences of one task; a
//! separate step cap of 100 000 bounds the walk itself, so a base far before
//! the window still arrives (an old, never-completed daily task keeps its
//! original date — only completion advances it) and a base absurdly far back
//! still terminates. A count end (`after N`) counts from the task's own day, as
//! the spawner does, which leaves the next turn with one less.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::spawn::{moved_turn, next_trigger, recurrence_ended, turns_left};
use crate::types::{MovedFrom, RecurrenceAnchor, RecurrencePlacement, TaskRecurrence, TaskStatus};

/// What the projector reads of a task — by the same field names as `Task`,
/// so a full task's JSON deserializes into it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceTask {
    pub status: TaskStatus,
    #[serde(default)]
    pub scheduled_date: Option<NaiveDate>,
    #[serde(default)]
    pub deadline_date: Option<NaiveDate>,
    #[serde(default)]
    pub moved_from: MovedFrom,
    #[serde(default)]
    pub recurrence: Option<TaskRecurrence>,
}

/// The question [`expand_task_occurrences`] answers, over the wire.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceInput {
    pub tasks: Vec<OccurrenceTask>,
    /// The window, both ends inclusive.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Cap on the rendered occurrences of one task; absent = 400.
    #[serde(default)]
    pub max_per_task: Option<usize>,
}

/// One occurrence: which input task, on which day, real or projected. A
/// pass-through row carries the task's own day, which may be none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceRow {
    pub task: usize,
    pub day: Option<NaiveDate>,
    pub projection: bool,
}

/// The question [`next_task_occurrence`] answers, over the wire.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NextOccurrenceInput {
    pub scheduled: NaiveDate,
    #[serde(default)]
    pub rule: Option<TaskRecurrence>,
}

/// The question [`occurrence_move_target`] answers, over the wire.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MoveTargetInput {
    #[serde(default)]
    pub scheduled_date: Option<NaiveDate>,
    #[serde(default)]
    pub recurrence: Option<TaskRecurrence>,
    /// The day asked for; none = clearing the date.
    #[serde(default)]
    pub date: Option<NaiveDate>,
    /// Whether the task's source can store an arbitrary day on a repeating
    /// task (most can; iOS Reminders cannot — there the date is the series
    /// anchor).
    pub can_reschedule_occurrence: bool,
}

/// What the move can be: the day to write, and whether it is the series
/// advanced by one step rather than the day that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MoveTarget {
    pub date: Option<NaiveDate>,
    pub advanced: bool,
}

/// Rendered occurrences per task when the caller names no cap.
pub const DEFAULT_MAX_PER_TASK: usize = 400;

/// Hard cap on the walk of one task (advance steps), independent of how many
/// occurrences are emitted — termination even for a base very far from the
/// window. 100k daily steps ≈ 270 years, far beyond any real gap.
const MAX_STEPS: usize = 100_000;

/// The rule IF this task can be projected (module doc: deterministic, dated,
/// scheduled, not terminal).
fn expandable(task: &OccurrenceTask) -> Option<TaskRecurrence> {
    if matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled) {
        return None;
    }
    let rule = task.recurrence.as_ref()?;
    if rule.anchor != RecurrenceAnchor::FromDate || rule.placement != RecurrencePlacement::Schedule
    {
        return None;
    }
    Some(rule.clone())
}

/// The occurrences of every task inside `[from, to]`, in emission order: for
/// each expandable task its occurrences in the window, the base day as the
/// real task; every other task passes through in place. A base after the
/// window is absent (the walk only goes forward).
pub fn expand_task_occurrences(
    tasks: &[OccurrenceTask],
    from: NaiveDate,
    to: NaiveDate,
    max_per_task: Option<usize>,
) -> Vec<OccurrenceRow> {
    let cap = max_per_task.unwrap_or(DEFAULT_MAX_PER_TASK);
    let mut out = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let (Some(rule), Some(base)) = (expandable(task), task.scheduled_date) else {
            out.push(OccurrenceRow {
                task: index,
                day: task.scheduled_date,
                projection: false,
            });
            continue;
        };
        // The task itself is where it is planned, whatever its rule says.
        let mut emitted = 0usize;
        if (from..=to).contains(&base) && cap > 0 {
            out.push(OccurrenceRow {
                task: index,
                day: Some(base),
                projection: false,
            });
            emitted += 1;
        }
        // Its later turns come after the one it stands for, wherever it was moved.
        let now = (task.scheduled_date, task.deadline_date);
        let (mut date, rule) = match moved_turn(now, task.moved_from, &rule) {
            // Only its deadline comes again.
            Some(turn) if !turn.is_planned => continue,
            Some(turn) => (turn.day, turn.rule),
            None => (base, rule),
        };
        // `emitted` bounds the RENDERED occurrences; `steps` bounds the walk. The turn it is
        // on is one of those left.
        let turns = turns_left(&rule).map_or(MAX_STEPS, |turns| turns as usize);
        let max_steps = turns.min(MAX_STEPS);
        for _ in 1..max_steps {
            let next = next_trigger(date, &rule);
            // Not one that does not advance, nor one past the window or the end.
            let Some(next) = next.filter(|next| *next > date && *next <= to) else {
                break;
            };
            if emitted >= cap || recurrence_ended(&rule, next) {
                break;
            }
            date = next;
            if date >= from {
                out.push(OccurrenceRow {
                    task: index,
                    day: Some(date),
                    projection: true,
                });
                emitted += 1;
            }
        }
    }
    out
}

/// [`expand_task_occurrences`] over the wire.
pub fn expand_task_occurrences_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: OccurrenceInput = serde_json::from_str(input_json)?;
    serde_json::to_string(&expand_task_occurrences(
        &input.tasks,
        input.from,
        input.to,
        input.max_per_task,
    ))
}

/// The next occurrence strictly after `scheduled` for a repeating task, or
/// none when there is no rule, the rule has no next step, or that was the last
/// turn of the series. One step of the same walk the projector uses.
pub fn next_task_occurrence(
    scheduled: NaiveDate,
    rule: Option<&TaskRecurrence>,
) -> Option<NaiveDate> {
    let rule = rule?;
    let next = next_trigger(scheduled, rule)?;
    if next == scheduled {
        return None; // non-advancing rule guard
    }
    if recurrence_ended(rule, next) || turns_left(rule).is_some_and(|turns| turns < 2) {
        return None;
    }
    Some(next)
}

/// [`next_task_occurrence`] over the wire; the answer is the day or `null`.
pub fn next_task_occurrence_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: NextOccurrenceInput = serde_json::from_str(input_json)?;
    serde_json::to_string(&next_task_occurrence(input.scheduled, input.rule.as_ref()))
}

/// What "move this task to `date`" can actually be, given what its source
/// supports. Most backends store the due date on the task, so the answer is
/// the day asked for. Where the source owns the date of a repeating task (iOS
/// Reminders: the date is the series anchor, and an arbitrary day does not
/// survive the round trip), the honest equivalent is the series advanced by
/// one step — the move "skip this occurrence" already makes — and `advanced`
/// says so, so the caller can tell the user. Clearing the date, a task that
/// does not repeat, an undated one, or a series with no later turn: the
/// requested day, unchanged — failing to move is better than moving somewhere
/// invented.
pub fn occurrence_move_target(
    scheduled_date: Option<NaiveDate>,
    recurrence: Option<&TaskRecurrence>,
    date: Option<NaiveDate>,
    can_reschedule_occurrence: bool,
) -> MoveTarget {
    let as_asked = MoveTarget {
        date,
        advanced: false,
    };
    if date.is_none() || can_reschedule_occurrence {
        return as_asked;
    }
    let (Some(scheduled), Some(rule)) = (scheduled_date, recurrence) else {
        return as_asked;
    };
    match next_task_occurrence(scheduled, Some(rule)) {
        Some(next) => MoveTarget {
            date: Some(next),
            advanced: true,
        },
        None => as_asked,
    }
}

/// [`occurrence_move_target`] over the wire.
pub fn occurrence_move_target_json(input_json: &str) -> Result<String, serde_json::Error> {
    let input: MoveTargetInput = serde_json::from_str(input_json)?;
    serde_json::to_string(&occurrence_move_target(
        input.scheduled_date,
        input.recurrence.as_ref(),
        input.date,
        input.can_reschedule_occurrence,
    ))
}

/// The contract with the TypeScript this replaced.
///
/// Its other half is `src/intl/expandTaskOccurrences.contract.test.ts`,
/// reading this same file through the doors. The fixture was written by
/// running the TypeScript BEFORE the port, so the port is measured against
/// what was. The shell reads an empty `scheduled_date` as no date before it
/// crosses; this test does the same to the fixture's rows, so both sides see
/// the same question.
#[cfg(test)]
mod contract {
    use super::*;
    use chrono::Datelike;
    use serde_json::{json, Value};

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/taskOccurrences.json"
    ));

    fn doc() -> Value {
        serde_json::from_str(CONTRACT).expect("the contract parses")
    }

    /// A task row over the base task, with the shell's one normalisation.
    fn task(over: &Value, base: &Value) -> Value {
        let mut row = base.clone();
        for (k, v) in over.as_object().expect("an override object") {
            row[k] = v.clone();
        }
        if row["scheduled_date"] == "" {
            row["scheduled_date"] = Value::Null;
        }
        row
    }

    fn date(v: &Value) -> NaiveDate {
        serde_json::from_value(v.clone()).expect("a YYYY-MM-DD day")
    }

    fn has_row(cases: &[Value], name: &str) {
        assert!(
            cases.iter().any(|c| c["name"] == name),
            "the contract lost `{name}`"
        );
    }

    #[test]
    fn every_expansion_holds() {
        let doc = doc();
        let base = &doc["baseTask"];
        let cases = doc["expand"].as_array().expect("expand is an array");
        for needed in [
            "daily-projects-every-day-in-the-window",
            "the-real-task-is-the-one-on-its-own-day",
            "weekly-by-day-projects-only-the-listed-weekdays",
            "interval-with-named-weekdays-is-not-dropped",
            "monthly-day-of-month-clamps-to-short-months",
            "far-past-daily-base-reaches-the-window",
            "stops-at-the-until-bound",
            "completed-passes-through",
            "from-completion-passes-through",
            "a-fixed-date-with-day-32-is-dropped",
            "a-base-beyond-the-step-cap-emits-nothing",
            "an-empty-scheduled-date-is-undated",
        ] {
            has_row(cases, needed);
        }
        for case in cases {
            let tasks: Vec<OccurrenceTask> = case["input"]["tasks"]
                .as_array()
                .expect("tasks is an array")
                .iter()
                .map(|over| {
                    serde_json::from_value(task(over, base)).expect("a task row deserializes")
                })
                .collect();
            let got = expand_task_occurrences(
                &tasks,
                date(&case["input"]["from"]),
                date(&case["input"]["to"]),
                case["input"]["maxPerTask"].as_u64().map(|n| n as usize),
            );
            assert_eq!(
                json!(got),
                case["expect"],
                "{}: {}",
                case["name"],
                case["note"].as_str().unwrap_or("")
            );
        }
    }

    #[test]
    fn every_step_holds() {
        let doc = doc();
        let cases = doc["next"].as_array().expect("next is an array");
        has_row(cases, "past-an-until-end-is-null");
        has_row(cases, "all-invalid-fixed-dates-fall-back-to-the-frequency");
        for case in cases {
            let rule: Option<TaskRecurrence> =
                serde_json::from_value(case["input"]["rule"].clone()).expect("a rule or null");
            let got = next_task_occurrence(date(&case["input"]["scheduled"]), rule.as_ref());
            assert_eq!(json!(got), case["expect"], "{}", case["name"]);
        }
    }

    #[test]
    fn every_move_holds() {
        let doc = doc();
        let base = &doc["baseTask"];
        let cases = doc["move"].as_array().expect("move is an array");
        has_row(cases, "advances-the-series-where-the-source-owns-the-date");
        has_row(cases, "an-ended-series-keeps-the-requested-day");
        for case in cases {
            let row = task(&case["input"]["task"], base);
            let t: OccurrenceTask = serde_json::from_value(row).expect("a task row deserializes");
            let asked: Option<NaiveDate> =
                serde_json::from_value(case["input"]["dateKey"].clone()).expect("a day or null");
            let got = occurrence_move_target(
                t.scheduled_date,
                t.recurrence.as_ref(),
                asked,
                case["input"]["canRescheduleOccurrence"]
                    .as_bool()
                    .expect("a bool"),
            );
            assert_eq!(json!(got), case["expect"], "{}", case["name"]);
        }
    }

    /// The task itself is where it is planned, and what comes after it is where its rule
    /// has it.
    #[test]
    fn a_task_that_was_moved_shows_its_later_turns_where_they_come() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        let days = |planned: u32, own: u32, from: u32, end: Value| {
            let moved = json!({"scheduled": {"from": day(own), "to": day(planned)}});
            let task: OccurrenceTask = serde_json::from_value(json!({
                "status": "open", "scheduled_date": day(planned),
                "moved_from": if own == planned { json!({}) } else { moved },
                "recurrence": {"frequency": "weekly", "interval": 1, "day_of_week": null,
                               "day_of_month": null, "end": end},
            }))
            .unwrap();
            let rows = expand_task_occurrences(&[task], day(from), day(31), None);
            let shown = |row: &OccurrenceRow| (row.day.unwrap().day(), row.projection);
            rows.iter().map(shown).collect::<Vec<_>>()
        };
        let never = || json!({"type": "never"});
        // Carried over from the 7th, dragged ahead of the 14th, and moved past a turn.
        let later = [(14, true), (21, true), (28, true)];
        let shown = |planned, own| days(planned, own, 1, never());
        assert_eq!(shown(10, 7), [&[(10, false)], &later[..]].concat());
        assert_eq!(shown(12, 14), [(12, false), (21, true), (28, true)]);
        assert_eq!(shown(16, 7), [(16, false), (21, true), (28, true)]);
        assert_eq!(shown(14, 7), [(14, false), (21, true), (28, true)]);
        assert_eq!(
            shown(10, 10),
            [(10, false), (17, true), (24, true), (31, true)]
        );
        assert_eq!(days(10, 7, 11, never()), later);
        // The one it moved past is one of those its rule has.
        let three = json!({"type": "after", "occurrences": 3});
        assert_eq!(days(16, 7, 1, three), [(16, false), (21, true)]);
        // The last one is still to be done, on whatever day.
        let over = json!({"type": "on_date", "date": day(9)});
        assert_eq!(days(14, 7, 1, over), [(14, false)]);
    }

    /// Of a task that has only a deadline, a day you plan it for is one of this turn.
    #[test]
    fn a_day_planned_for_a_deadline_does_not_come_again() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        let task: OccurrenceTask = serde_json::from_value(json!({
            "status": "open", "scheduled_date": day(13), "deadline_date": day(14),
            "moved_from": {"scheduled": {"from": null, "to": day(13)}},
            "recurrence": {"frequency": "weekly", "interval": 1, "day_of_week": null,
                           "day_of_month": null, "end": {"type": "never"}},
        }))
        .unwrap();
        let rows = expand_task_occurrences(&[task], day(1), day(31), None);
        let shown: Vec<_> = rows.iter().map(|row| (row.day, row.projection)).collect();
        assert_eq!(shown, [(Some(day(13)), false)]);
    }

    #[test]
    fn the_wire_accepts_a_full_task_and_defaults_the_cap() {
        let input = r#"{"tasks": [
            {"id": "t", "list_id": "L", "title": "T", "status": "open", "priority": "medium",
             "effort": "medium", "scheduled_date": "2026-05-01", "scheduled_time": "09:00",
             "recurrence": {"frequency": "daily", "interval": 1, "day_of_week": null,
                            "day_of_month": null, "end": {"type": "never"}},
             "assignees": [], "reminders": []}
        ], "from": "2026-05-01", "to": "2026-05-03"}"#;
        let rows: Vec<OccurrenceRow> =
            serde_json::from_str(&expand_task_occurrences_json(input).expect("valid"))
                .expect("the answer round-trips");
        assert_eq!(rows.len(), 3);
        assert!(!rows[0].projection && rows[1].projection);
        assert_eq!(
            next_task_occurrence_json(r#"{"scheduled": "2026-05-01"}"#).expect("valid"),
            "null"
        );
        assert_eq!(
            occurrence_move_target_json(
                r#"{"scheduled_date": null, "recurrence": null, "date": "2026-05-02",
                    "can_reschedule_occurrence": false}"#
            )
            .expect("valid"),
            r#"{"date":"2026-05-02","advanced":false}"#
        );
    }
}

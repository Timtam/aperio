//! On-demand / backlog recurrence spawning (DESIGN.md §9.12).
//!
//! Pure computation: given a completed recurring task, work out what its next
//! instance should look like — dated (`Schedule`) or undated-with-resurface
//! (`Backlog`), advanced by frequency/interval or by the next `fixed_dates`
//! trigger. No IO, no idempotency: the caller decides whether to actually
//! create the result (local adapter via SQL, the host orchestration via the
//! owning external adapter — DESIGN §9.12 "runs for external lists too").
//!
//! # One reading of a rule
//!
//! The projector (`task_occurrences`) walks on this module's stepping, so
//! the days the calendar shows are the days a completion will create. That
//! holds only if both read a rule the same way, and for two fields they did
//! not: a fixed date that names no calendar day (day 0 or 32, month 13) was
//! CLAMPED here and DROPPED there, and a `day_of_month` outside 1..=31 was
//! clamped here (and found no date at all for 0, so nothing was spawned) and
//! ignored there. No editor writes such values; a sync-transferred or
//! externally written row could. Now both drop: a trigger nobody could have
//! meant produces no date rather than a guessed one, and with no valid
//! trigger left the frequency walks. A VALID day past a month's length still
//! clamps (Feb 30 → Feb 28), on both sides.

use chrono::{Datelike, Days, Months, NaiveDate, NaiveTime, TimeDelta};

use crate::task_diff::{same_but_for_the_end, TaskField};
use crate::{
    recurrence_needs_extras, MonthDay, MovedDay, MovedFrom, NewTask, RecurrenceAnchor,
    RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement, Task, TaskRecurrence, TaskStatus,
    UnreadRepeat, Weekday,
};

/// The next instance to spawn when `template` (a recurring task) is completed,
/// or `None` when nothing should be created — no recurrence, no anchor to
/// advance from, an exhausted `fixed_dates` rule, or a rule past its end date.
///
/// `completion_date` is the LOCAL calendar date the task was completed on — the
/// caller converts the UTC `completed_at` to the user's timezone. This matters:
/// a "+1 day backlog" rule completed at 00:30 LOCAL (still the previous day in
/// UTC) must resurface TOMORROW, not today; deriving the date from UTC here made
/// it land on today, so the task never left the active backlog.
///
/// This is the placement-aware core of the spawner; the caller adds
/// idempotency (don't spawn a second open instance of a series) and the actual
/// create.
pub fn next_recurrence_instance(template: &Task, completion_date: NaiveDate) -> Option<NewTask> {
    let rule = template.recurrence.as_ref()?;
    match rule.placement {
        RecurrencePlacement::Schedule => next_scheduled_instance(template, rule, completion_date),
        RecurrencePlacement::Backlog => next_backlog_instance(template, rule, completion_date),
    }
}

/// Build the COMPLETED snapshot ("completion record") to leave behind when a
/// recurring task is checked off on a provider whose NATIVE recurrence keeps no
/// completion history (Vikunja just advances the dates of the same task). The
/// provider advances the live task to its next occurrence; this record keeps
/// the just-completed turn visible under "Done".
///
/// It's a terminal, non-recurring copy: same content + date(s) + assignees,
/// status `Completed`, with `recurrence`/`series_id`/`resurface_date` cleared so
/// the provider can't repeat it and Aperio can't try to spawn from it. No
/// section (let the provider file it in its done state) and no reminders (a
/// finished task fires nothing).
fn completion_record_for(completed: &Task) -> NewTask {
    NewTask {
        keep_what_landed: false,
        title: completed.title.clone(),
        description: completed.description.clone(),
        status: TaskStatus::Completed,
        priority: completed.priority,
        effort: completed.effort,
        scheduled_date: completed.scheduled_date,
        scheduled_time: completed.scheduled_time,
        scheduled_end_time: completed.scheduled_end_time,
        deadline_date: completed.deadline_date,
        deadline_time: completed.deadline_time,
        deadline_reminder_days: completed.deadline_reminder_days,
        recurrence: None,
        resurface_date: None,
        moved_from: MovedFrom::default(),
        series_id: None,
        parent_id: None,
        section_id: None,
        color_label: completed.color_label.clone(),
        reminders: Vec::new(),
        sound: None,
        assignees: completed.assignees.clone(),
        key: None,
    }
}

/// What is to be created at the provider of `completed`, a task that was just
/// checked off there. `None` for one that does not repeat, or whose rule ended.
///
/// - The next turn, where the provider cannot hold the rule
///   ([`recurrence_needs_extras`]): the task itself stays done.
/// - A record of the turn, where the provider moves the task on to its next one
///   and keeps no history ([`completion_record_for`]). Where the task stays done
///   after its last turn, it is that record itself ([`stands_already`]). One that says
///   how the task repeats in words of its own ([`UnreadRepeat::Said`]), or not at all,
///   keeps those turns itself.
///
/// `completion_date` is the day it was completed on where the user is.
pub fn follows_completion(completed: &Task, completion_date: NaiveDate) -> Option<NewTask> {
    let is_moved_on = matches!(completed.unread_repeat, Some(UnreadRepeat::Rule { .. }));
    match completed.recurrence.as_ref() {
        Some(rule) if recurrence_needs_extras(rule) => {
            next_recurrence_instance(completed, completion_date)
        }
        Some(_) => Some(completion_record_for(completed)),
        None => is_moved_on.then(|| completion_record_for(completed)),
    }
}

/// `completed`, a task that was just checked off, on its next turn: open again, on
/// its later days, with what is left of its rule. For an adapter whose provider
/// holds the rule ([`recurrence_needs_extras`]) and leaves it to its clients to
/// move the task on. `None` where nothing moves on: it does not repeat, Aperio
/// holds the rule, no day to count from, or that was the last turn.
///
/// `completion_date` is the day it was completed on where the user is. `days` are
/// those of the rule where the provider's own text of it says more than Aperio reads
/// ([`crate::rule_beyond`]).
pub fn moved_on(
    completed: &Task,
    completion_date: NaiveDate,
    days: Option<&RuleDays<'_>>,
) -> Option<Task> {
    let rule = completed.recurrence.as_ref()?;
    if recurrence_needs_extras(rule) {
        return None;
    }
    let next = match days {
        Some(days) => next_turn(completed, rule, completion_date, days),
        None => next_turn_by(completed, rule, completion_date),
    }?;
    Some(Task {
        status: TaskStatus::Open,
        completed_at: None,
        scheduled_date: next.scheduled_date,
        deadline_date: next.deadline_date,
        recurrence: Some(next.rule),
        moved_from: MovedFrom::default(),
        ..completed.clone()
    })
}

/// How far a provider's clock may be behind, and what it cuts off a time.
const CLOCKS_APART: TimeDelta = TimeDelta::minutes(1);

/// Whether `created`, what [`follows_completion`] asks for after `completed`, stands among
/// `rows`, the tasks of its list: another device was first, or the answer to its creation
/// got lost. A series has one open turn at most, whatever became of that one
/// since. A record is told by its title and its days with their times, and one
/// without a day by when it was completed: older ones are of the turns before. The
/// task itself is one where it stays done.
pub fn stands_already<'a>(
    completed: &Task,
    created: &Task,
    rows: impl IntoIterator<Item = &'a Task>,
) -> bool {
    // Not every provider keeps a time, and one that is missing tells nothing. By a rule nobody
    // here can read there may be several turns on a day: then it is the one at midnight, which
    // reads as none.
    let often = completed.unread_repeat.is_some();
    let fits = |row: Option<NaiveTime>, created: Option<NaiveTime>| match row.zip(created) {
        Some((row, created)) => row == created,
        None => !often || row.unwrap_or_default() == created.unwrap_or_default(),
    };
    let is_same = |row: &Task| {
        row.title == created.title
            && row.scheduled_date == created.scheduled_date
            && row.deadline_date == created.deadline_date
            && fits(row.scheduled_time, created.scheduled_time)
            && fits(row.deadline_time, created.deadline_time)
    };
    let is_open = |row: &Task| matches!(row.status, TaskStatus::Open | TaskStatus::InProgress);
    let is_record = created.status == TaskStatus::Completed;
    let dated = created.scheduled_date.is_some() || created.deadline_date.is_some();
    let of_this_turn = |row: &Task| {
        let both = row.completed_at.zip(created.completed_at);
        dated || both.is_none_or(|(row, turn)| row >= turn - CLOCKS_APART)
    };
    rows.into_iter().any(|row| match &created.series_id {
        _ if is_record => row.status == TaskStatus::Completed && is_same(row) && of_this_turn(row),
        Some(_) => is_open(row) && row.series_id == created.series_id,
        None => is_open(row) && is_same(row),
    })
}

/// True when a date-ended rule (`OnDate`) has run past its boundary. A rule that
/// ends after a number of turns is counted down ([`turns_left`]).
pub(crate) fn recurrence_ended(rule: &TaskRecurrence, date: NaiveDate) -> bool {
    matches!(&rule.end, Some(RecurrenceEnd::OnDate { date: end }) if date > *end)
}

/// How many turns `rule` has, the one the task stands on among them; `None` for one
/// that does not end by their number.
pub(crate) fn turns_left(rule: &TaskRecurrence) -> Option<u32> {
    match rule.end {
        Some(RecurrenceEnd::After { occurrences }) => Some(occurrences),
        _ => None,
    }
}

/// Whether `now` is the rule `before` some turns later: the same, with fewer left.
pub(crate) fn is_counted_down(now: &TaskRecurrence, before: &TaskRecurrence) -> bool {
    let left = turns_left(now).zip(turns_left(before));
    left.is_some_and(|(now, before)| now < before) && same_but_for_the_end(now, before)
}

/// `rule` once `turns` more of it are over; `None` where that was the last one. No
/// task carries a counter, so the number in its rule is what is left of it, as
/// other CalDAV clients keep it too.
fn after_turns(rule: &TaskRecurrence, turns: u32) -> Option<TaskRecurrence> {
    let mut rule = rule.clone();
    if let Some(left) = turns_left(&rule) {
        let occurrences = left.checked_sub(turns).filter(|left| *left > 0)?;
        rule.end = Some(RecurrenceEnd::After { occurrences });
    }
    Some(rule)
}

/// Next trigger date for a `Schedule`-placement rule: the next `fixed_dates`
/// entry when set, otherwise `advance` by frequency × interval.
pub(crate) fn next_trigger(base: NaiveDate, rule: &TaskRecurrence) -> Option<NaiveDate> {
    match rule
        .fixed_dates
        .as_ref()
        .filter(|d| d.iter().any(is_valid_month_day))
    {
        Some(dates) => next_fixed_date_after(base, dates),
        None => advance(base, rule),
    }
}

/// The earliest `MonthDay` strictly after `from`, scanning the current year
/// then the next so wrap-around (e.g. completing in November with an April
/// trigger) lands on next April. A trigger that names no calendar day is
/// dropped ([`is_valid_month_day`]); a valid day past the month's length is
/// clamped (Feb 30 → Feb 28/29).
fn next_fixed_date_after(from: NaiveDate, dates: &[MonthDay]) -> Option<NaiveDate> {
    let mut best: Option<NaiveDate> = None;
    for year in [from.year(), from.year() + 1] {
        for md in dates {
            if !is_valid_month_day(md) {
                continue;
            }
            let Some(cand) = clamp_to_month(year, u32::from(md.month), u32::from(md.day)) else {
                continue;
            };
            if cand > from && best.is_none_or(|b| cand < b) {
                best = Some(cand);
            }
        }
    }
    best
}

/// Where the days of a rule are, for a task that moves from one to the next.
pub struct RuleDays<'a> {
    /// The day after another one.
    pub after: &'a dyn Fn(NaiveDate) -> Option<NaiveDate>,
    /// The days near another one, the last before and the first after it among them,
    /// as if the rule left out none (`INTERVAL=1`). None where it names no days and
    /// goes by the task's own.
    pub around: &'a dyn Fn(NaiveDate) -> Vec<NaiveDate>,
}

/// [`RuleDays::around`] by what Aperio reads of `rule`.
fn named_days(day: NaiveDate, rule: &TaskRecurrence) -> Vec<NaiveDate> {
    let fixed = rule.fixed_dates.iter().flatten();
    let fixed: Vec<_> = fixed.filter(|date| is_valid_month_day(date)).collect();
    let listed = rule.day_of_week.iter().flatten();
    let listed: Vec<u32> = listed.map(|day| weekday_to_iso(*day)).collect();
    let of_month = rule.day_of_month.filter(|day| (1..=31).contains(day));
    match (rule.frequency, of_month) {
        _ if !fixed.is_empty() => {
            let years = day.year() - 1..=day.year() + 1;
            let dates = |year| {
                let date = move |on: &&MonthDay| {
                    clamp_to_month(year, u32::from(on.month), u32::from(on.day))
                };
                fixed.iter().filter_map(date).collect::<Vec<_>>()
            };
            years.flat_map(dates).collect()
        }
        (RecurrenceFrequency::Weekly, _) => {
            let days = (-6..=6).filter_map(|by| day.checked_add_signed(TimeDelta::days(by)));
            let named = |day: &NaiveDate| listed.contains(&day.weekday().number_from_monday());
            days.filter(named).collect()
        }
        (RecurrenceFrequency::Monthly, Some(of_month)) => {
            let one = Months::new(1);
            let months = [
                day.checked_sub_months(one),
                Some(day),
                day.checked_add_months(one),
            ];
            let date =
                |month: NaiveDate| clamp_to_month(month.year(), month.month(), of_month.into());
            months.into_iter().flatten().filter_map(date).collect()
        }
        _ => Vec::new(),
    }
}

/// The day of its rule a task on `day` and due on `due` stands for, among those
/// `around` it. A task is carried over to today, or planned for the day it is due, and
/// is still on the turn before. Dragged ahead of its day it is on the one after: that
/// is the nearer one then, and not after the deadline. A rule that names no days goes
/// by the task's own.
fn day_of_its_turn(day: NaiveDate, due: NaiveDate, around: &[NaiveDate]) -> NaiveDate {
    let before = around.iter().copied().filter(|at| *at <= day).max();
    let after = around.iter().copied().filter(|at| *at > day).min();
    match (before, after.filter(|after| *after <= due)) {
        (Some(before), Some(after)) if after - day < day - before => after,
        (before, _) => before.unwrap_or(day),
    }
}

/// How many missed turns a single catch-up may skip over. 10 000 daily steps is
/// roughly 27 years — far past any real gap, and a hard stop for a rule whose
/// steps are pathologically small.
const MAX_CATCHUP_STEPS: u32 = 10_000;

/// The LATEST turn that is not after `not_before`, walking the rule forward
/// from `first` — or `first` itself when every turn is still ahead. Beside it, how
/// many turns it went over.
///
/// A daily task forgotten for five days used to hand back a task dated the day
/// AFTER the one that was forgotten — itself already in the past. Completing
/// that spawned the next missed day, and so on: one tick for every day gone by,
/// each new task born overdue, and to the user an endless queue of the same
/// chore on the same screen. A series carries at most one open turn (the
/// idempotency gate in the spawner's callers), so the days in between are not
/// turns waiting to be done.
///
/// Where it stops is the careful part. Running on to the first turn AFTER the
/// tick would be simpler and is right for the daily case — but it throws away
/// the turn of the period the user is standing in, and for a coarse rule that
/// period is the whole point: rent due on the 1st, paid late on the 2nd of the
/// next month, would skip a month's rent entirely and never mention it. So the
/// walk stops on the last turn that has not passed the tick. A daily rule lands
/// on the tick day itself, unchanged; a monthly one lands on this month's turn,
/// overdue by a day and visible. At worst that costs ONE more tick — never one
/// per period gone by, which is the loop this exists to close.
///
/// Returns `first` unchanged when it is not in the past. When the rule stops
/// advancing, or the walk runs out of budget, it returns the furthest point it
/// DID reach — still short of `not_before`, but never earlier than what the rule
/// produced on its own, so no input comes out worse than it went in.
fn catch_up(first: NaiveDate, days: &RuleDays<'_>, not_before: NaiveDate) -> (NaiveDate, u32) {
    let mut date = first;
    let mut steps = 0;
    while date < not_before && steps < MAX_CATCHUP_STEPS {
        let Some(further) = (days.after)(date) else {
            break;
        };
        // A rule that fails to move forward would loop here forever.
        if further <= date {
            break;
        }
        // The next turn is in the future: the one in hand is the last that was
        // due, and that is the one still owed.
        if further > not_before {
            break;
        }
        date = further;
        steps += 1;
    }
    (date, steps)
}

/// Whether the turns of `rule` are days of its own, wherever a task stands and whenever it is
/// done.
fn has_days(rule: &TaskRecurrence) -> bool {
    rule.anchor == RecurrenceAnchor::FromDate && rule.placement == RecurrencePlacement::Schedule
}

/// The day a turn had that stands on `now`.
fn own_day(now: Option<NaiveDate>, moved: Option<MovedDay>) -> Option<NaiveDate> {
    let moved = moved.filter(|moved| moved.to == now);
    moved.map_or(now, |moved| moved.from)
}

/// The planned day and the deadline of a task.
type TaskDays = (Option<NaiveDate>, Option<NaiveDate>);

fn days_of(task: &Task) -> TaskDays {
    (task.scheduled_date, task.deadline_date)
}

/// The days the turn has that a task is on, which is on the days `now` and was `moved` there.
fn own_days((scheduled, deadline): TaskDays, moved: MovedFrom) -> TaskDays {
    let due = own_day(deadline, moved.deadline);
    let is_its = |day: &MovedDay| day.to.is_some() || deadline.is_none() || day.due == due;
    (own_day(scheduled, moved.scheduled.filter(is_its)), due)
}

/// That a turn which has the days `own` is on the days `now`.
fn noted(own: TaskDays, now: TaskDays) -> MovedFrom {
    let moved = |from: Option<NaiveDate>, to: Option<NaiveDate>, due| {
        (from != to).then_some(MovedDay { from, to, due })
    };
    MovedFrom {
        scheduled: moved(own.0, now.0, own.1.filter(|_| now.0.is_none())),
        deadline: moved(own.1, now.1, None),
    }
}

/// [`noted`], where the turn may have none of `own` any more: it begins on the days `now` then.
/// A deadline that is taken away is no move.
fn noted_of_a_turn((planned, due): TaskDays, now: TaskDays) -> MovedFrom {
    let due = due.filter(|_| now.1.is_some());
    let is_first = planned.or(due).is_none();
    noted((if is_first { now.0 } else { planned }, due), now)
}

/// Note in `task`, which is saved over `before`, which days its turn had ([`MovedFrom`]):
/// put on another one, it is still that turn, and the ones after it come when they would
/// have. A first day, a deadline that is set or taken away, and another rule are no moves.
pub fn note_moves(task: &mut Task, before: &Task) {
    task.moved_from = MovedFrom::default();
    let goes_on = TaskField::Recurrence.same(task, before);
    if !goes_on || !task.recurrence.as_ref().is_some_and(has_days) {
        return;
    }
    let (planned, due) = own_days(days_of(before), before.moved_from);
    let now = days_of(task);
    let due = due.filter(|_| now.1.is_some());
    let is_first = planned.or(due).is_none();
    let planned = if is_first { now.0 } else { planned };
    task.moved_from = noted((planned, due.or(now.1)), now);
}

/// `task` is `before` with another deadline, and with what is noted of that. What is noted of
/// its planned day goes on with it.
pub(crate) fn is_due_otherwise(task: &mut Task, before: &Task) {
    let (planned, _) = own_days(days_of(before), before.moved_from);
    let now = days_of(task);
    let due = own_day(now.1, task.moved_from.deadline);
    task.moved_from = noted_of_a_turn((planned, due), now);
}

/// Note in `task`, which is `before` with its day `field` as another device has it, which days
/// its turn has: that one as that device noted it (`moved`; `None` where it chose the day), the
/// other as before.
pub fn note_other_side(task: &mut Task, before: &Task, field: TaskField, moved: Option<MovedDay>) {
    note_moves(task, before);
    if !task.recurrence.as_ref().is_some_and(has_days) {
        return;
    }
    let now = days_of(task);
    let mut own = own_days(days_of(before), before.moved_from);
    match field {
        TaskField::ScheduledDate => own.0 = own_day(now.0, moved),
        TaskField::DeadlineDate => own.1 = own_day(now.1, moved),
        _ => return,
    }
    task.moved_from = noted_of_a_turn(own, now);
}

/// The days `edited` has otherwise than `before` were chosen for this turn and those after
/// it: `before` had been moved away from them ([`note_moves`]).
pub fn choose_days(before: &mut Task, edited: &Task) {
    let (now, chosen) = (days_of(before), days_of(edited));
    let own = own_days(now, before.moved_from);
    let day = |now, own, chosen| if chosen == now { own } else { chosen };
    before.moved_from = noted(
        (day(now.0, own.0, chosen.0), day(now.1, own.1, chosen.1)),
        now,
    );
}

/// The turn a task is on.
struct OnTurn {
    /// The days it has.
    own: TaskDays,
    /// The day of its rule the next one comes after.
    day: NaiveDate,
    /// How many turns were passed on the way there.
    passed: u32,
}

/// The turn a task by `rule` is on, which is on the days `now` and was `moved` there. Put on a
/// later day, it takes up the turns the rule has until then: it goes on from the last of them.
/// One it was planned ahead of is its own, and none that was passed. `None` where it has no
/// day.
fn on_turn(
    now: TaskDays,
    moved: MovedFrom,
    rule: &TaskRecurrence,
    days: &RuleDays<'_>,
) -> Option<OnTurn> {
    let own = Some(own_days(now, moved)).filter(|own| has_days(rule) && own.0.or(own.1).is_some());
    let own = own.unwrap_or(now);
    let (first, at) = match own {
        (Some(planned), _) => (planned, now.0),
        (None, due) => (due?, now.1),
    };
    let its = match own {
        (Some(planned), Some(due)) => named_turn(planned, due, days),
        _ => first,
    };
    let (mut day, mut passed) = (first, 0);
    // The last one is not passed.
    let most = turns_left(rule).map_or(MAX_CATCHUP_STEPS, |left| left.saturating_sub(1));
    while passed < most.min(MAX_CATCHUP_STEPS) {
        let next = (days.after)(day).filter(|next| *next > day && Some(*next) <= at);
        let Some(next) = next.filter(|next| !recurrence_ended(rule, *next)) else {
            break;
        };
        day = next;
        passed += u32::from(next > its);
    }
    Some(OnTurn { own, day, passed })
}

/// The day of its rule a turn planned for `planned` and due on `due` stands for.
fn named_turn(planned: NaiveDate, due: NaiveDate, days: &RuleDays<'_>) -> NaiveDate {
    let day = planned.min(due);
    day_of_its_turn(day, due, &(days.around)(day))
}

/// Where the later turns of a task come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedTurn {
    /// The turn of its rule the task stands for.
    pub day: NaiveDate,
    /// Whether that is a planned day, or a deadline.
    pub is_planned: bool,
    /// What is left of its rule, that turn included.
    pub rule: TaskRecurrence,
}

/// The turn a task by `rule` stands for, which is on `scheduled` and due on `deadline`, where
/// it was moved away from that ([`MovedFrom`]).
pub fn moved_turn(
    (scheduled, deadline): (Option<NaiveDate>, Option<NaiveDate>),
    moved: MovedFrom,
    rule: &TaskRecurrence,
) -> Option<MovedTurn> {
    if !has_days(rule) {
        return None;
    }
    let days = RuleDays {
        after: &|day| next_trigger(day, rule),
        around: &|day| named_days(day, rule),
    };
    let turn = on_turn((scheduled, deadline), moved, rule, &days)?;
    let is_planned = turn.own.0.is_some();
    let now = if is_planned { scheduled } else { deadline };
    let goes_by_now =
        turn.passed == 0 && now == Some(turn.day) && is_planned == scheduled.is_some();
    (!goes_by_now).then(|| MovedTurn {
        day: turn.day,
        is_planned,
        // One turn of it is left at least.
        rule: after_turns(rule, turn.passed).unwrap_or_else(|| rule.clone()),
    })
}

/// The day of its rule a task is on.
pub(crate) fn turn_day(task: &Task) -> Option<NaiveDate> {
    let now = days_of(task);
    let rule = task.recurrence.as_ref();
    let moved = rule.and_then(|rule| moved_turn(now, task.moved_from, rule));
    moved.map(|turn| turn.day).or(now.0).or(now.1)
}

/// The turn after the one a task stands on.
struct NextTurn {
    scheduled_date: Option<NaiveDate>,
    deadline_date: Option<NaiveDate>,
    /// The rule with what is left of it.
    rule: TaskRecurrence,
}

/// [`next_turn`] by the days Aperio reads of `rule`.
fn next_turn_by(
    task: &Task,
    rule: &TaskRecurrence,
    completion_date: NaiveDate,
) -> Option<NextTurn> {
    let days = RuleDays {
        after: &|day| next_trigger(day, rule),
        around: &|day| named_days(day, rule),
    };
    next_turn(task, rule, completion_date, &days)
}

/// The next turn of `task`, which repeats by `rule` on `days`. The planned day, or the
/// deadline of a task without one, goes to the one after it, as the turn had them and not
/// where it was moved ([`MovedFrom`]). A deadline beside a planned day stays as far from
/// the turn as it was, wherever in it the task was planned by the end
/// ([`day_of_its_turn`]), and however long after its deadline. It goes to the turn after
/// this one in any case: done ahead of its day, a task is planned for that very day next,
/// and would be due again when it just was. Not where the rule counts from the day it was
/// done: that says how soon it is due again. `None` when there's no anchor to advance from
/// or the rule has ended.
fn next_turn(
    task: &Task,
    rule: &TaskRecurrence,
    completion_date: NaiveDate,
    days: &RuleDays<'_>,
) -> Option<NextTurn> {
    let now = days_of(task);
    let (own, base, passed) = match rule.anchor {
        RecurrenceAnchor::FromDate => {
            let turn = on_turn(now, task.moved_from, rule, days)?;
            (turn.own, turn.day, turn.passed)
        }
        RecurrenceAnchor::FromCompletion => (now, completion_date, 0),
    };
    // Skip the turns that were missed while the task sat unchecked. A
    // `FromCompletion` rule already starts counting at the completion day, so
    // its first trigger is never in the past and this is a no-op there.
    let (next, missed) = catch_up((days.after)(base)?, days, completion_date);
    if recurrence_ended(rule, next) {
        return None;
    }
    let rule = after_turns(rule, passed + missed + 1)?;
    let (scheduled_date, deadline_date) = match own {
        (Some(planned), Some(due)) => {
            let turn = named_turn(planned, due, days);
            let again = rule.anchor == RecurrenceAnchor::FromDate && next <= turn;
            let further = (days.after)(turn).filter(|_| again).unwrap_or(next);
            (Some(next), further.checked_add_signed(due - turn))
        }
        (None, Some(_)) => (None, Some(next)),
        // A `FromCompletion` rule on an otherwise-undated task still needs a
        // date to land on; default it to the scheduled slot.
        (_, None) => (Some(next), None),
    };
    Some(NextTurn {
        scheduled_date,
        deadline_date,
        rule,
    })
}

/// Build the next `Schedule`-placement instance: a dated copy of the
/// template on its [`next_turn`].
fn next_scheduled_instance(
    template: &Task,
    rule: &TaskRecurrence,
    completion_date: NaiveDate,
) -> Option<NewTask> {
    let next = next_turn_by(template, rule, completion_date)?;
    Some(instance_skeleton(
        template,
        next.rule,
        next.scheduled_date,
        next.deadline_date,
        None,
    ))
}

/// Build the next `Backlog`-placement instance: an undated copy whose
/// `resurface_date` decides when it re-enters the active backlog. `None`
/// when a `fixed_dates` rule has no valid trigger or the rule has ended.
fn next_backlog_instance(
    template: &Task,
    rule: &TaskRecurrence,
    completion_date: NaiveDate,
) -> Option<NewTask> {
    let from = completion_date;
    let resurface: Option<NaiveDate> = match rule
        .fixed_dates
        .as_ref()
        .filter(|d| d.iter().any(is_valid_month_day))
    {
        Some(dates) => Some(next_fixed_date_after(from, dates)?),
        // No interval ⇒ surface immediately (the dishwasher case):
        // `None` resurface_date means "visible now".
        None if rule.interval == 0 => None,
        None => Some(advance(from, rule)?),
    };
    if let Some(d) = resurface {
        if recurrence_ended(rule, d) {
            return None;
        }
    }
    let rule = after_turns(rule, 1)?;
    Some(instance_skeleton(template, rule, None, None, resurface))
}

/// Shared constructor for a spawned instance: inherits the template's
/// content (title, description, priority, effort, deadline-reminder override,
/// section, color, reminders, sound and `series_id`), resets
/// completion state, and takes the caller's rule and date placement. Times survive
/// only alongside their date.
fn instance_skeleton(
    template: &Task,
    rule: TaskRecurrence,
    scheduled_date: Option<NaiveDate>,
    deadline_date: Option<NaiveDate>,
    resurface_date: Option<NaiveDate>,
) -> NewTask {
    NewTask {
        keep_what_landed: false,
        assignees: Vec::new(),
        title: template.title.clone(),
        description: template.description.clone(),
        status: TaskStatus::Open,
        priority: template.priority,
        effort: template.effort,
        scheduled_date,
        scheduled_time: scheduled_date.and(template.scheduled_time),
        // The block's length is part of the plan and repeats with it — but an
        // end with no start is not a block, so it travels only where the start
        // does.
        scheduled_end_time: scheduled_date
            .and(template.scheduled_time)
            .and(template.scheduled_end_time),
        deadline_date,
        deadline_time: deadline_date.and(template.deadline_time),
        deadline_reminder_days: deadline_date.and(template.deadline_reminder_days),
        recurrence: Some(rule),
        resurface_date,
        moved_from: MovedFrom::default(),
        // The next instance stays in the same series for idempotent spawning.
        series_id: template.series_id.clone(),
        parent_id: None,
        // Keep the next occurrence in the same section as its template.
        section_id: template.section_id.clone(),
        color_label: template.color_label.clone(),
        reminders: template.reminders.clone(),
        sound: template.sound.clone(),
        key: None,
    }
}

/// Compute the next occurrence date for a recurring task.
///
/// Honours `interval` (every N days/weeks/months/years) and, for
/// weekly rules with `day_of_week` set, snaps forward to the next
/// listed weekday relative to the anchor. `day_of_month` for monthly
/// rules is respected verbatim, clamped to the target month's length
/// (e.g. the 31st in February becomes the last day of February).
/// One step forward by frequency × interval — or, for a monthly rule with a
/// day of month, onto that day of the target month (clamped to its length).
/// A day of month outside 1..=31 names no day and is ignored (module doc,
/// "One reading of a rule").
pub fn advance(anchor: NaiveDate, rule: &TaskRecurrence) -> Option<NaiveDate> {
    let interval = rule.interval.max(1) as i64;
    match rule.frequency {
        RecurrenceFrequency::Daily => anchor.checked_add_days(Days::new(interval as u64)),
        RecurrenceFrequency::Weekly => {
            if let Some(days) = rule.day_of_week.as_ref().filter(|d| !d.is_empty()) {
                next_weekday_after(anchor, days, interval as u64)
            } else {
                anchor.checked_add_days(Days::new(7 * interval as u64))
            }
        }
        RecurrenceFrequency::Monthly => {
            let next = anchor.checked_add_months(Months::new(interval as u32))?;
            if let Some(d) = rule.day_of_month.filter(|d| (1..=31).contains(d)) {
                clamp_to_month(next.year(), next.month(), d.into())
            } else {
                Some(next)
            }
        }
        RecurrenceFrequency::Yearly => anchor.checked_add_months(Months::new(12 * interval as u32)),
    }
}

/// The next listed weekday after `anchor`: within the anchor's own week if one
/// is left there, otherwise the first listed day of the week `interval_weeks`
/// later.
///
/// The interval is why this counts WEEKS rather than days. Scanning the next
/// seven days for a listed weekday looks equivalent and is, for every-week
/// rules — but it can never return anything further out than seven days, so
/// "every 2 weeks on Monday" advanced by one week, every time, and the interval
/// was silently dropped for any rule that names its weekdays. The line meant to
/// catch that sat after a loop that always returned first, so it never ran.
///
/// Weeks start on MONDAY here, which is RFC 5545's default `WKST` and therefore
/// what the providers we round-trip RRULEs with assume. It is not the user's
/// `weekStartsOn` display setting: that one decides which column a calendar
/// starts on, and the core has no business reading it.
fn next_weekday_after(
    anchor: NaiveDate,
    days: &[Weekday],
    interval_weeks: u64,
) -> Option<NaiveDate> {
    let allowed: Vec<u32> = days.iter().map(|w| weekday_to_iso(*w)).collect();
    let first_listed = allowed.iter().min().copied()?;
    let week_start = anchor.checked_sub_days(Days::new(u64::from(
        anchor.weekday().number_from_monday() - 1,
    )))?;
    // A listed day still to come in this week wins, whatever the interval:
    // Mon+Thu every two weeks means BOTH days of every second week.
    let rest_of_week = allowed
        .iter()
        .filter_map(|iso| week_start.checked_add_days(Days::new(u64::from(iso - 1))))
        .filter(|cand| *cand > anchor)
        .min();
    if rest_of_week.is_some() {
        return rest_of_week;
    }
    let next_block = week_start.checked_add_days(Days::new(7 * interval_weeks.max(1)))?;
    next_block.checked_add_days(Days::new(u64::from(first_listed - 1)))
}

fn weekday_to_iso(w: Weekday) -> u32 {
    match w {
        Weekday::Monday => 1,
        Weekday::Tuesday => 2,
        Weekday::Wednesday => 3,
        Weekday::Thursday => 4,
        Weekday::Friday => 5,
        Weekday::Saturday => 6,
        Weekday::Sunday => 7,
    }
}

/// Whether a fixed date names a calendar day at all: month 1..=12, day
/// 1..=31. Anything else is dropped by every reader of the rule (module doc,
/// "One reading of a rule"); an editor never writes such a value.
pub(crate) fn is_valid_month_day(md: &MonthDay) -> bool {
    (1..=12).contains(&md.month) && (1..=31).contains(&md.day)
}

fn clamp_to_month(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    let last = last_day_of_month(year, month);
    NaiveDate::from_ymd_opt(year, month, day.min(last))
}

fn last_day_of_month(year: i32, month: u32) -> u32 {
    // First day of the next month minus one.
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    first_next.pred_opt().unwrap().day()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task_diff::with_task_fields;
    use crate::{TaskEffort, TaskPriority};
    use chrono::{TimeZone, Utc};

    /// Spawn the next instance anchoring on the template's recorded completion
    /// date (the fixed-time test stamp makes the UTC date deterministic here —
    /// production injects the LOCAL date instead).
    fn spawn(t: &Task) -> Option<NewTask> {
        next_recurrence_instance(t, t.completed_at.unwrap().date_naive())
    }

    fn template(recurrence: TaskRecurrence, completed: NaiveDate) -> Task {
        Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: Vec::new(),
            id: "t".into(),
            list_id: "L".into(),
            title: "Chore".into(),
            description: None,
            status: TaskStatus::Completed,
            priority: TaskPriority::Medium,
            effort: TaskEffort::Medium,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            deadline_reminder_days: None,
            recurrence: Some(recurrence),
            unread_repeat: None,
            resurface_date: None,
            moved_from: MovedFrom::default(),
            series_id: Some("series-1".into()),
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            created_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            updated_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            completed_at: Some(completed.and_hms_opt(9, 0, 0).unwrap().and_utc()),
            etag: None,
        }
    }

    fn rule(
        frequency: RecurrenceFrequency,
        interval: u32,
        anchor: RecurrenceAnchor,
        placement: RecurrencePlacement,
        fixed_dates: Option<Vec<MonthDay>>,
    ) -> TaskRecurrence {
        TaskRecurrence {
            frequency,
            interval,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor,
            placement,
            fixed_dates,
        }
    }

    #[test]
    fn no_recurrence_spawns_nothing() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        t.recurrence = None;
        assert!(spawn(&t).is_none());
    }

    #[test]
    fn completion_record_is_a_terminal_done_copy() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        t.title = "Take pills".into();
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 5, 10).unwrap());
        let rec = completion_record_for(&t);
        // Same content + date as the completed turn …
        assert_eq!(rec.title, "Take pills");
        assert_eq!(rec.status, TaskStatus::Completed);
        assert_eq!(
            rec.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 10).unwrap())
        );
        // … but a TERMINAL snapshot: no recurrence/series/resurface, so the
        // provider can't repeat it and Aperio can't try to spawn from it.
        assert!(rec.recurrence.is_none());
        assert!(rec.series_id.is_none());
        assert!(rec.resurface_date.is_none());
        assert!(rec.reminders.is_empty());
    }

    #[test]
    fn backlog_immediate_is_undated_and_visible_now() {
        let t = template(
            rule(
                RecurrenceFrequency::Daily,
                0,
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Backlog,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        let next = spawn(&t).unwrap();
        assert_eq!(next.scheduled_date, None);
        assert_eq!(next.resurface_date, None);
        assert_eq!(next.series_id.as_deref(), Some("series-1"));
    }

    #[test]
    fn backlog_fixed_dates_resurfaces_on_next_season() {
        let t = template(
            rule(
                RecurrenceFrequency::Yearly,
                1,
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Backlog,
                Some(vec![
                    MonthDay { month: 4, day: 1 },
                    MonthDay { month: 10, day: 1 },
                ]),
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        let next = spawn(&t).unwrap();
        assert_eq!(
            next.resurface_date,
            Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()),
        );
    }

    #[test]
    fn backlog_interval_resurfaces_one_interval_after_completion() {
        // The user's case: a "recurring in backlog, in 1 day" task. The next
        // instance must resurface the day AFTER the LOCAL completion day, so it
        // leaves the active backlog — anchored on the injected date, NOT the UTC
        // date of completed_at (which at 00:30 local is still yesterday → +1
        // would land on today → never deferred).
        let t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Backlog,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(),
        );
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 6, 21).unwrap()).unwrap();
        assert_eq!(
            next.resurface_date,
            Some(NaiveDate::from_ymd_opt(2026, 6, 22).unwrap()),
        );
        assert_eq!(next.scheduled_date, None);
    }

    /// The reported case: a daily task forgotten for days. Ticking it off must
    /// leave TODAY'S turn — not the next of the days already gone, which would
    /// arrive overdue and demand another tick, and another.
    #[test]
    fn missed_days_collapse_into_todays_turn() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 12).unwrap(),
        );
        t.title = "Take pills".into();
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 7).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
        );
    }

    /// One day forgotten: yesterday's dose ticked today still leaves today's.
    /// The catch-up must not skip PAST the completion day.
    #[test]
    fn one_missed_day_still_leaves_the_completion_days_turn() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 12).unwrap(),
        );
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 11).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
        );
    }

    /// Nothing was missed, so nothing is skipped — and a task finished EARLY
    /// still advances from its own day, not from the day it happened to be done.
    #[test]
    fn on_time_and_early_completions_are_untouched() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Daily,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 12).unwrap(),
        );
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        let on_time =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            on_time.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 13).unwrap()),
        );

        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 20).unwrap());
        let early =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            early.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 21).unwrap()),
        );
    }

    /// A weekly rule keeps the turn of the week the user is standing in: the
    /// Monday two days ago was missed and is still owed, so that is what the
    /// tick leaves behind — not next Monday, which would drop a week silently.
    #[test]
    fn weekly_catch_up_keeps_the_current_periods_turn() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Weekly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 12).unwrap(),
        );
        // Monday 3 August, ticked off on Wednesday 12 August. The 10th was the
        // last Monday due; the 17th has not come round yet.
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 3).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 10).unwrap()),
        );
    }

    /// The case the rule is written for: rent on the 1st, July's paid on the
    /// 2nd of August. August's rent is a day overdue and must be what comes
    /// next — stepping on to September would drop a month's rent in silence.
    #[test]
    fn monthly_catch_up_does_not_skip_the_month_just_started() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Monthly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 2).unwrap(),
        );
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 2).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 1).unwrap()),
        );
    }

    /// And ticking THAT one settles the series: one extra tick, not one per
    /// period gone by. This is the bound the whole rule rests on.
    #[test]
    fn the_catch_up_costs_at_most_one_further_tick() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Monthly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 8, 2).unwrap(),
        );
        // Seven months behind: the first tick brings it to the current month …
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        let first =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 2).unwrap()).unwrap();
        assert_eq!(
            first.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 1).unwrap()),
        );
        // … and the second is already in the future.
        t.scheduled_date = first.scheduled_date;
        let second =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 2).unwrap()).unwrap();
        assert_eq!(
            second.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()),
        );
    }

    /// The walk goes through the WEEKDAY branch, not just the +7×interval one:
    /// a Monday/Thursday rule steps by named day, and the catch-up has to land
    /// on a listed weekday rather than a multiple of a week.
    #[test]
    fn catch_up_walks_named_weekdays() {
        let mut r = rule(
            RecurrenceFrequency::Weekly,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.day_of_week = Some(vec![Weekday::Monday, Weekday::Thursday]);
        let mut t = template(r, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        // Monday 3 August, ticked off on Wednesday 12 August. Thursday the 6th
        // and Monday the 10th were both due; the 10th is the later of them, and
        // Thursday the 13th has not come round yet.
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 3).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 10).unwrap()),
        );
    }

    /// And through the FIXED-DATES branch: a seasonal trigger skips whole years
    /// at a time, so the walk must step by trigger rather than by interval.
    #[test]
    fn catch_up_walks_fixed_dates() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Yearly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                Some(vec![MonthDay { month: 4, day: 1 }]),
            ),
            NaiveDate::from_ymd_opt(2026, 8, 12).unwrap(),
        );
        // Last done for the season of 2024; ticked off in August 2026, so April
        // 2025 is long gone but April 2026 is the season still owed.
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2024, 4, 1).unwrap());
        let next =
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).unwrap();
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()),
        );
    }

    /// "Every 2 weeks on Monday" used to advance ONE week: naming the weekdays
    /// dropped the interval entirely, because the day-by-day scan always found
    /// a match before the line that applies it.
    #[test]
    fn weekly_interval_survives_naming_the_weekdays() {
        let mut r = rule(
            RecurrenceFrequency::Weekly,
            2,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.day_of_week = Some(vec![Weekday::Monday]);
        // Monday 3 August + 2 weeks = Monday 17 August, not the 10th.
        assert_eq!(
            advance(NaiveDate::from_ymd_opt(2026, 8, 3).unwrap(), &r),
            NaiveDate::from_ymd_opt(2026, 8, 17),
        );
    }

    /// Several named days belong to the SAME week, so an every-two-weeks Mon+Thu
    /// rule runs Mon, Thu, then skips a week — not Mon, Thu, Mon, Thu weekly.
    #[test]
    fn weekly_interval_keeps_every_listed_day_of_its_own_week() {
        let mut r = rule(
            RecurrenceFrequency::Weekly,
            2,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.day_of_week = Some(vec![Weekday::Monday, Weekday::Thursday]);
        let mon = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
        let thu = advance(mon, &r).unwrap();
        assert_eq!(thu, NaiveDate::from_ymd_opt(2026, 8, 6).unwrap());
        // Nothing listed is left that week, so the next block starts on the
        // 17th and its first listed day is the Monday.
        assert_eq!(advance(thu, &r), NaiveDate::from_ymd_opt(2026, 8, 17),);
    }

    /// Every-week rules keep exactly the dates they always had — the fix must
    /// not move the common case by a day.
    #[test]
    fn weekly_interval_one_is_unchanged() {
        let mut r = rule(
            RecurrenceFrequency::Weekly,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.day_of_week = Some(vec![Weekday::Monday, Weekday::Thursday]);
        // Mon → Thu of the same week …
        let mon = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
        assert_eq!(advance(mon, &r), NaiveDate::from_ymd_opt(2026, 8, 6));
        // … Thu → the Monday after, crossing the week boundary.
        let thu = NaiveDate::from_ymd_opt(2026, 8, 6).unwrap();
        assert_eq!(advance(thu, &r), NaiveDate::from_ymd_opt(2026, 8, 10));
        // A Sunday anchor is the week's LAST day, so it always crosses.
        let sun = NaiveDate::from_ymd_opt(2026, 8, 9).unwrap();
        assert_eq!(advance(sun, &r), NaiveDate::from_ymd_opt(2026, 8, 10));
    }

    /// A rule whose end lies inside the skipped stretch spawns nothing at all —
    /// the catch-up must not carry a series past its own last day.
    #[test]
    fn catch_up_stops_at_the_rules_end() {
        let mut r = rule(
            RecurrenceFrequency::Daily,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.end = Some(RecurrenceEnd::OnDate {
            date: NaiveDate::from_ymd_opt(2026, 8, 9).unwrap(),
        });
        let mut t = template(r, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 7).unwrap());
        assert!(
            next_recurrence_instance(&t, NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()).is_none()
        );
    }

    fn after(occurrences: u32) -> Option<RecurrenceEnd> {
        Some(RecurrenceEnd::After { occurrences })
    }

    /// The number in the rule is what is left of it: every next turn has one less,
    /// a missed one counts, and there is none after the last.
    #[test]
    fn a_rule_that_ends_after_a_number_counts_down() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        for (anchor, placement) in [
            (RecurrenceAnchor::FromDate, RecurrencePlacement::Schedule),
            (
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Schedule,
            ),
            (
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Backlog,
            ),
        ] {
            let mut r = rule(RecurrenceFrequency::Daily, 1, anchor, placement, None);
            r.end = after(2);
            let mut t = template(r, day(7));
            t.scheduled_date = Some(day(7));
            let next = next_recurrence_instance(&t, day(7)).unwrap();
            let left = next.recurrence.unwrap();
            assert_eq!(left.end, after(1), "{placement:?}");
            t.recurrence = Some(left);
            assert!(
                next_recurrence_instance(&t, day(8)).is_none(),
                "{placement:?}"
            );
        }

        let mut r = rule(
            RecurrenceFrequency::Daily,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        r.end = after(5);
        let mut t = template(r, day(10));
        t.scheduled_date = Some(day(7));
        let next = next_recurrence_instance(&t, day(10)).unwrap();
        assert_eq!(next.scheduled_date, Some(day(10)));
        assert_eq!(next.recurrence.unwrap().end, after(2));
        assert!(next_recurrence_instance(&t, day(12)).is_none());
    }

    /// A task planned for one day and due on another keeps the time between them.
    #[test]
    fn a_deadline_stays_as_far_from_the_planned_day() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        for anchor in [RecurrenceAnchor::FromDate, RecurrenceAnchor::FromCompletion] {
            let weekly = rule(
                RecurrenceFrequency::Weekly,
                1,
                anchor,
                RecurrencePlacement::Schedule,
                None,
            );
            let mut t = template(weekly, day(3));
            t.scheduled_date = Some(day(3));
            t.deadline_date = Some(day(7));
            let next = next_recurrence_instance(&t, day(3)).unwrap();
            assert_eq!(
                (next.scheduled_date, next.deadline_date),
                (Some(day(10)), Some(day(14)))
            );
        }
    }

    /// Pinned to its deadline, carried over to the day after or dragged to another
    /// one, a task is on the same turn: how far the deadline is counts from the day
    /// of the rule where that names one, and never from a day after the deadline.
    #[test]
    fn a_deadline_keeps_its_distance_wherever_the_task_was_planned() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        let mondays = |rule: &mut TaskRecurrence| rule.day_of_week = Some(vec![Weekday::Monday]);
        let third = |rule: &mut TaskRecurrence| {
            rule.frequency = RecurrenceFrequency::Monthly;
            rule.day_of_month = Some(3);
        };
        let dates = |rule: &mut TaskRecurrence| {
            let dates = [(8, 3), (8, 20), (13, 5)];
            let on = |(month, day)| MonthDay { month, day };
            rule.fixed_dates = Some(dates.map(on).to_vec());
        };
        let daily = |rule: &mut TaskRecurrence| rule.frequency = RecurrenceFrequency::Daily;
        let plain = |_: &mut TaskRecurrence| {};
        let late = |rule: &mut TaskRecurrence| {
            rule.frequency = RecurrenceFrequency::Monthly;
            rule.day_of_month = Some(28);
        };
        let fridays = |rule: &mut TaskRecurrence| rule.day_of_week = Some(vec![Weekday::Friday]);
        let twice = |rule: &mut TaskRecurrence| {
            rule.day_of_week = Some(vec![Weekday::Monday, Weekday::Wednesday]);
        };
        let yearly = |rule: &mut TaskRecurrence| {
            let (month, day) = (12, 20);
            rule.fixed_dates = Some(vec![MonthDay { month, day }]);
        };
        type Set = fn(&mut TaskRecurrence);
        let on = |year, month, d| NaiveDate::from_ymd_opt(year, month, d).unwrap();
        let september = |d| on(2026, 9, d);
        let rows: [(Set, _, _, _); 21] = [
            (mondays, (day(3), day(7)), day(7), (day(10), day(14))),
            (mondays, (day(3), day(7)), day(4), (day(10), day(14))),
            // Done late, and the plan went past the deadline.
            (mondays, (day(3), day(7)), day(11), (day(17), day(21))),
            (
                third,
                (day(3), day(7)),
                day(7),
                (september(3), september(7)),
            ),
            (dates, (day(3), day(7)), day(7), (day(20), day(24))),
            // Over the end of the month, which leaves September out (TODO.md), and of
            // the year.
            (
                late,
                (day(28), september(5)),
                september(1),
                (on(2026, 10, 28), on(2026, 11, 5)),
            ),
            (
                yearly,
                (on(2025, 12, 20), on(2026, 1, 5)),
                on(2026, 1, 2),
                (on(2026, 12, 20), on(2027, 1, 5)),
            ),
            // As near to the day it had as to the next one.
            (twice, (day(3), day(7)), day(4), (day(5), day(9))),
            // Dragged ahead of its day it is on the turn to come, and is planned for that
            // day once more (TODO.md). Its deadline goes on.
            (mondays, (day(10), day(14)), day(9), (day(10), day(21))),
            (mondays, (day(10), day(10)), day(9), (day(10), day(17))),
            (fridays, (day(7), day(7)), day(5), (day(7), day(14))),
            // Carried over towards the next one, with a deadline on that day or after it.
            (mondays, (day(3), day(10)), day(7), (day(10), day(17))),
            (mondays, (day(3), day(14)), day(7), (day(10), day(21))),
            (
                third,
                (september(3), september(7)),
                day(31),
                (september(3), on(2026, 10, 7)),
            ),
            (
                late,
                (day(28), day(28)),
                day(20),
                (september(28), september(28)),
            ),
            (
                late,
                (day(28), september(5)),
                day(27),
                (september(28), on(2026, 10, 6)),
            ),
            (
                dates,
                (day(20), day(24)),
                day(19),
                (day(20), on(2027, 8, 7)),
            ),
            (
                yearly,
                (on(2026, 12, 20), on(2027, 1, 5)),
                on(2026, 12, 1),
                (on(2026, 12, 20), on(2028, 1, 5)),
            ),
            (daily, (day(3), day(3)), day(4), (day(5), day(5))),
            // Without a day of its own the rule goes by the planned one.
            (plain, (day(3), day(7)), day(4), (day(11), day(14))),
            (plain, (day(3), day(3)), day(5), (day(12), day(12))),
        ];
        for (set, (first, due), planned, next) in rows {
            let mut rule = rule(
                RecurrenceFrequency::Weekly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                None,
            );
            set(&mut rule);
            let mut t = template(rule, planned);
            t.scheduled_date = Some(planned);
            t.deadline_date = Some(due);
            let turn = next_recurrence_instance(&t, planned).unwrap();
            let days = (turn.scheduled_date, turn.deadline_date);
            let next = (Some(next.0), Some(next.1));
            assert_eq!(days, next, "from {first} to {planned}, due {due}");
        }

        // Counted from the day it was done, ahead of its own.
        let monthly = |rule: &mut TaskRecurrence| rule.frequency = RecurrenceFrequency::Monthly;
        let rows: [(Set, _, _, _); 4] = [
            (plain, (day(17), day(17)), day(8), (day(15), day(15))),
            (plain, (day(17), day(19)), day(8), (day(15), day(17))),
            (mondays, (day(17), day(21)), day(8), (day(10), day(14))),
            (
                monthly,
                (september(30), september(30)),
                day(20),
                (september(20), september(20)),
            ),
        ];
        for (set, (planned, due), done, next) in rows {
            let mut rule = crate::task_diff::tests::weekly();
            rule.anchor = RecurrenceAnchor::FromCompletion;
            set(&mut rule);
            let mut t = template(rule, done);
            t.scheduled_date = Some(planned);
            t.deadline_date = Some(due);
            let turn = next_recurrence_instance(&t, done).unwrap();
            let days = (turn.scheduled_date, turn.deadline_date);
            assert_eq!(days, (Some(next.0), Some(next.1)), "due {due}, done {done}");
        }

        // The deadline alone goes to the next day of the rule.
        let mut t = template(crate::task_diff::tests::weekly(), day(4));
        t.deadline_date = Some(day(3));
        let turn = next_recurrence_instance(&t, day(4)).unwrap();
        assert_eq!(
            (turn.scheduled_date, turn.deadline_date),
            (None, Some(day(10)))
        );
    }

    /// Where the provider's rule says more than Aperio reads, its days count, a
    /// missed one too.
    #[test]
    fn a_task_moves_on_by_the_days_it_is_told() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        let mut monthly = rule(
            RecurrenceFrequency::Monthly,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        monthly.end = after(5);
        let mut over = template(monthly, day(16));
        over.scheduled_date = Some(day(1));
        over.deadline_date = Some(day(2));
        let after_a_week = |from: NaiveDate| from.checked_add_days(Days::new(7));
        let told = |named: Vec<NaiveDate>| {
            let days = RuleDays {
                after: &after_a_week,
                around: &|_| named.clone(),
            };
            let next = moved_on(&over, day(16), Some(&days)).unwrap();
            assert_eq!(next.recurrence.unwrap().end, after(3));
            (next.scheduled_date, next.deadline_date)
        };
        assert_eq!(told(vec![]), (Some(day(15)), Some(day(16))));
        let july = NaiveDate::from_ymd_opt(2026, 7, 30).unwrap();
        assert_eq!(told(vec![july]), (Some(day(15)), Some(day(18))));
        let never = RuleDays {
            after: &|_| None,
            around: &|_| vec![],
        };
        assert_eq!(moved_on(&over, day(16), Some(&never)), None);
    }

    /// A task that repeats by `rule`, on its turn of `turn`, moved to `to` and done there.
    fn moved(rule: TaskRecurrence, turn: NaiveDate, to: NaiveDate) -> Task {
        let mut before = template(rule, to);
        before.scheduled_date = Some(turn);
        put_on(&before, Some(to))
    }

    /// `before`, saved with another planned day.
    fn put_on(before: &Task, day: Option<NaiveDate>) -> Task {
        let mut task = before.clone();
        task.scheduled_date = day;
        note_moves(&mut task, before);
        task
    }

    fn by(frequency: RecurrenceFrequency, interval: u32) -> TaskRecurrence {
        let (anchor, placement) = (RecurrenceAnchor::FromDate, RecurrencePlacement::Schedule);
        rule(frequency, interval, anchor, placement, None)
    }

    /// Done on another day than its own, a task comes back as its rule says, and the calendar
    /// shows it there before.
    #[test]
    fn a_task_that_was_moved_repeats_from_its_own_day() {
        let on = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let fortnightly = by(RecurrenceFrequency::Weekly, 2);
        let mut monthly = by(RecurrenceFrequency::Monthly, 1);
        monthly.day_of_month = Some(28);
        let weekly = by(RecurrenceFrequency::Weekly, 1);
        let daily = by(RecurrenceFrequency::Daily, 1);
        for (rule, turn, to, next) in [
            // Carried over from Friday to Monday.
            (&fortnightly, on(8, 7), on(8, 10), on(8, 21)),
            // Into the month after.
            (&monthly, on(8, 28), on(9, 1), on(9, 28)),
            // Dragged ahead, from Monday to the Sunday before.
            (&weekly, on(8, 10), on(8, 9), on(8, 17)),
            // To a day that is a later turn itself, or past one: it is on that one.
            (&daily, on(8, 7), on(8, 10), on(8, 11)),
            (&weekly, on(8, 10), on(8, 17), on(8, 24)),
            (&weekly, on(8, 7), on(8, 17), on(8, 21)),
        ] {
            let mut task = moved(rule.clone(), turn, to);
            assert_eq!(spawn(&task).unwrap().scheduled_date, Some(next));
            let there = moved_on(&task, to, None).unwrap();
            assert_eq!(there.scheduled_date, Some(next));
            assert_eq!(there.moved_from, MovedFrom::default());
            let shown = crate::task_occurrences::OccurrenceTask {
                status: TaskStatus::Open,
                scheduled_date: task.scheduled_date,
                deadline_date: None,
                moved_from: task.moved_from,
                recurrence: task.recurrence.clone(),
            };
            let until = to.checked_add_days(Days::new(60)).unwrap();
            let rows = crate::expand_task_occurrences(&[shown], to, until, None);
            assert_eq!(rows[1].day, Some(next));

            // A deadline stays as far from its turn as it was.
            task.deadline_date = turn.checked_add_signed(TimeDelta::days(3));
            let due = next.checked_add_signed(TimeDelta::days(3));
            assert_eq!(spawn(&task).unwrap().deadline_date, due);
        }
    }

    /// Put on another day and back, it is on the turn it was, whether its rule comes to that
    /// other day or not. That is what an undo does.
    #[test]
    fn a_task_that_is_put_back_is_on_its_turn_again() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day).unwrap();
        for frequency in [RecurrenceFrequency::Daily, RecurrenceFrequency::Weekly] {
            for to in [9, 17] {
                let task = moved(by(frequency, 1), on(10), on(to));
                let back = put_on(&task, Some(on(10)));
                assert_eq!(back.moved_from, MovedFrom::default());
            }
            // One that was moved before is where it was then.
            let once = moved(by(frequency, 1), on(3), on(5));
            let back = put_on(&put_on(&once, Some(on(10))), Some(on(5)));
            assert_eq!(back.moved_from, once.moved_from);
        }
    }

    #[test]
    fn the_days_a_task_was_moved_from_are_noted() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day).unwrap();
        let weekly = by(RecurrenceFrequency::Weekly, 1);
        let monday = moved(weekly.clone(), on(7), on(10));
        let from = |task: &Task| task.moved_from.scheduled.map(|moved| moved.from);
        assert_eq!(from(&monday), Some(Some(on(7))));
        let then = |change: &dyn Fn(&mut Task)| {
            let mut task = monday.clone();
            change(&mut task);
            note_moves(&mut task, &monday);
            from(&task)
        };
        // Moved once more, not moved, taken off its day.
        let friday = Some(Some(on(7)));
        assert_eq!(then(&|task| task.scheduled_date = Some(on(12))), friday);
        assert_eq!(then(&|task| task.title = "Shop".into()), friday);
        assert_eq!(then(&|task| task.scheduled_date = None), friday);
        let daily = |task: &mut Task| {
            task.recurrence.as_mut().unwrap().frequency = RecurrenceFrequency::Daily;
        };
        assert_eq!(then(&daily), None);
        assert_eq!(then(&|task| task.recurrence = None), None);
        // One that counts from the day it was done has no day of its own.
        let mut from_done = weekly.clone();
        from_done.anchor = RecurrenceAnchor::FromCompletion;
        let from_done = moved(from_done, on(7), on(10));
        assert_eq!(from_done.moved_from, MovedFrom::default());
        // Nor has one that had none at all.
        let mut undated = template(weekly, on(10));
        undated.scheduled_date = None;
        let planned = put_on(&undated, Some(on(10)));
        assert_eq!(planned.moved_from, MovedFrom::default());
    }

    /// Another day that is chosen is the one its repeat goes by, and so is none.
    #[test]
    fn a_chosen_day_is_where_a_task_repeats_from() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day);
        let weekly = by(RecurrenceFrequency::Weekly, 1);
        let mut friday = template(weekly.clone(), on(10).unwrap());
        (friday.scheduled_date, friday.deadline_date) = (on(7), on(10));
        for before in [&friday, &put_on(&friday, on(8))] {
            for (day, due, next) in [
                (on(12), on(13), (on(19), on(20))),
                (None, on(10), (None, on(17))),
                (on(12), None, (on(19), None)),
            ] {
                let mut edited = before.clone();
                (edited.scheduled_date, edited.deadline_date) = (day, due);
                let mut before = before.clone();
                choose_days(&mut before, &edited);
                note_moves(&mut edited, &before);
                assert_eq!(edited.moved_from, MovedFrom::default());
                let then = spawn(&edited).unwrap();
                assert_eq!((then.scheduled_date, then.deadline_date), next);

                // Started at once, it is moved to today from there.
                let mut started = edited.clone();
                started.scheduled_date = on(10);
                note_moves(&mut started, &before);
                let then = spawn(&started).unwrap();
                assert_eq!((then.scheduled_date, then.deadline_date), next);
            }
        }
    }

    /// Planned ahead of the day its rule names and moved from there, it goes on as it would have
    /// from where it was: that day is its own turn, and none it was moved past.
    #[test]
    fn a_task_planned_ahead_of_its_turn_is_moved_within_it() {
        let on = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let mut fridays = by(RecurrenceFrequency::Weekly, 1);
        fridays.day_of_week = Some(vec![Weekday::Friday]);
        fridays.end = after(3);
        let mut firsts = by(RecurrenceFrequency::Monthly, 1);
        firsts.day_of_month = Some(1);
        for (rule, planned, due, to, next) in [
            (
                &fridays,
                on(8, 5),
                on(8, 7),
                on(8, 5),
                (on(8, 7), on(8, 14)),
            ),
            (
                &fridays,
                on(8, 5),
                on(8, 7),
                on(8, 6),
                (on(8, 7), on(8, 14)),
            ),
            (
                &fridays,
                on(8, 5),
                on(8, 7),
                on(8, 7),
                (on(8, 14), on(8, 14)),
            ),
            (
                &firsts,
                on(8, 29),
                on(9, 1),
                on(8, 30),
                (on(9, 1), on(10, 1)),
            ),
        ] {
            let mut task = template(rule.clone(), planned);
            (task.scheduled_date, task.deadline_date) = (Some(planned), Some(due));
            task = put_on(&task, Some(to));
            let then = spawn(&task).unwrap();
            let days = (then.scheduled_date, then.deadline_date);
            assert_eq!(days, (Some(next.0), Some(next.1)), "{to}");
            let left = rule.end.as_ref().and(after(2));
            assert_eq!(then.recurrence.unwrap().end, left);
        }
    }

    /// Taken off its day it is on no later turn, whenever it is due. Only its deadline tells
    /// that it is still that one.
    #[test]
    fn a_task_taken_off_its_day_keeps_its_turn() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day);
        let weekly = by(RecurrenceFrequency::Weekly, 1);
        let done = |task: &Task, day| moved_on(task, on(day).unwrap(), None).map(|it| days_of(&it));
        let mut task = template(weekly, on(3).unwrap());
        (task.scheduled_date, task.deadline_date) = (on(3), on(10));
        let off = put_on(&task, None);
        assert_eq!(done(&off, 5), Some((on(10), on(17))));

        // Its deadline is put off as well.
        task.deadline_date = on(7);
        let off = put_on(&task, None);
        let mut put_off = off.clone();
        put_off.deadline_date = on(10);
        note_moves(&mut put_off, &off);
        assert_eq!(done(&put_off, 10), Some((on(10), on(14))));
        assert_eq!(done(&put_on(&put_off, on(3)), 3), Some((on(10), on(14))));

        // Somebody else completed it since.
        let mut later = off.clone();
        later.deadline_date = on(14);
        assert_eq!(done(&later, 14), Some((None, on(21))));

        // Another deadline is chosen for it.
        let (mut before, mut edited) = (off.clone(), off);
        edited.deadline_date = on(8);
        choose_days(&mut before, &edited);
        note_moves(&mut edited, &before);
        assert_eq!(done(&edited, 5), Some((on(10), on(15))));

        // So it is where only the deadline goes out, laid over the task as it stands.
        let mut before = put_on(&task, None);
        let there = before.clone();
        let mut edited = there.clone();
        edited.deadline_date = on(8);
        choose_days(&mut before, &edited);
        note_moves(&mut edited, &before);
        let laid = with_task_fields(&there, &edited, &[TaskField::DeadlineDate]);
        assert_eq!(laid.moved_from, edited.moved_from);
        assert_eq!(done(&laid, 5), Some((on(10), on(15))));

        // Without one, it is found on its turn all the same.
        task.deadline_date = None;
        let off = put_on(&task, None);
        assert_eq!((turn_day(&off), days_of(&off)), (on(3), (None, None)));
        assert_eq!(done(&off, 5), Some((on(10), None)));
    }

    /// Where nothing is left of the days its turn had, it goes by those it is on.
    #[test]
    fn a_task_that_lost_its_own_day_goes_by_the_one_it_has() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day);
        let mut task = template(by(RecurrenceFrequency::Weekly, 1), on(14).unwrap());
        (task.scheduled_date, task.deadline_date) = (None, on(14));
        let mut planned = put_on(&task, on(12));
        planned.deadline_date = None;
        assert_eq!(spawn(&planned).unwrap().scheduled_date, on(19));
        assert_eq!(turn_day(&planned), on(12));
    }

    /// Of a task with only a deadline, that is its turn: a day it is planned for, or the
    /// deadline is put off to, is one of this turn alone.
    #[test]
    fn a_task_with_only_a_deadline_goes_by_that() {
        let on = |month, day| NaiveDate::from_ymd_opt(2026, month, day);
        let monthly = by(RecurrenceFrequency::Monthly, 1);
        let mut due = template(monthly, on(9, 1).unwrap());
        (due.scheduled_date, due.deadline_date) = (None, on(8, 28));
        let planned = put_on(&due, on(9, 1));
        let mut put_off = due.clone();
        put_off.deadline_date = on(9, 1);
        note_moves(&mut put_off, &due);
        for task in [planned, put_off] {
            let next = spawn(&task).unwrap();
            assert_eq!((next.scheduled_date, next.deadline_date), (None, on(9, 28)));
        }
        // Ahead of it, too.
        due.recurrence = Some(by(RecurrenceFrequency::Weekly, 1));
        due.deadline_date = on(9, 4);
        let next = spawn(&put_on(&due, on(9, 3))).unwrap();
        assert_eq!((next.scheduled_date, next.deadline_date), (None, on(9, 11)));
    }

    /// Whoever moved it on since knew nothing of the day it had here.
    #[test]
    fn a_task_somebody_else_moved_on_counts_from_there() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 8, day).unwrap();
        let mut monday = moved(by(RecurrenceFrequency::Weekly, 1), on(7), on(10));
        monday.scheduled_date = Some(on(17));
        assert_eq!(turn_day(&monday), Some(on(17)));
        assert_eq!(spawn(&monday).unwrap().scheduled_date, Some(on(24)));
        let saved = put_on(&monday, Some(on(17)));
        assert_eq!(saved.moved_from, MovedFrom::default());
    }

    /// Turns a task was moved past are turns of its rule, and none comes after the last one.
    /// Where a provider's rule says more than Aperio reads, that says which they are.
    #[test]
    fn a_task_is_moved_past_turns_its_rule_has() {
        let on = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let mut daily = by(RecurrenceFrequency::Daily, 1);
        daily.end = Some(RecurrenceEnd::After { occurrences: 5 });
        let next = spawn(&moved(daily.clone(), on(8, 7), on(8, 10))).unwrap();
        assert_eq!(next.scheduled_date, Some(on(8, 11)));
        let left = Some(RecurrenceEnd::After { occurrences: 1 });
        assert_eq!(next.recurrence.unwrap().end, left);
        assert_eq!(spawn(&moved(daily.clone(), on(8, 7), on(8, 20))), None);
        // No more of them are shown than come.
        let task = moved(daily.clone(), on(8, 7), on(8, 10));
        let shown = crate::task_occurrences::OccurrenceTask {
            status: TaskStatus::Open,
            scheduled_date: task.scheduled_date,
            deadline_date: None,
            moved_from: task.moved_from,
            recurrence: task.recurrence,
        };
        let rows = crate::expand_task_occurrences(&[shown], on(8, 1), on(8, 31), None);
        let days: Vec<_> = rows.iter().map(|row| row.day).collect();
        assert_eq!(days, [Some(on(8, 10)), Some(on(8, 11))]);
        daily.end = Some(RecurrenceEnd::OnDate { date: on(8, 31) });
        assert_eq!(spawn(&moved(daily, on(8, 31), on(9, 1))), None);

        let second_mondays = [on(8, 10), on(9, 14), on(10, 12)];
        let after = |day| second_mondays.into_iter().find(|at| *at > day);
        let days = RuleDays {
            after: &after,
            around: &|_| vec![],
        };
        let later = moved(by(RecurrenceFrequency::Monthly, 1), on(8, 10), on(9, 14));
        let next = moved_on(&later, on(9, 14), Some(&days)).unwrap();
        assert_eq!(next.scheduled_date, Some(on(10, 12)));
    }

    #[test]
    fn a_task_moves_on_to_its_next_turn() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 8, d).unwrap();
        let mut weekly = rule(
            RecurrenceFrequency::Weekly,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        weekly.end = after(2);
        let mut over = template(weekly.clone(), day(5));
        over.scheduled_date = Some(day(3));
        over.scheduled_time = NaiveTime::from_hms_opt(9, 0, 0);
        over.deadline_date = Some(day(4));
        let next = moved_on(&over, day(5), None).unwrap();
        let mut left = weekly;
        left.end = after(1);
        let expected = Task {
            status: TaskStatus::Open,
            completed_at: None,
            scheduled_date: Some(day(10)),
            deadline_date: Some(day(11)),
            recurrence: Some(left),
            ..over.clone()
        };
        assert_eq!(next, expected);

        // The last turn, a rule Aperio holds, a day to count from missing, and none.
        let last = Task {
            recurrence: next.recurrence.clone(),
            ..over.clone()
        };
        assert_eq!(moved_on(&last, day(5), None), None);
        let mut held = over.clone();
        held.recurrence.as_mut().unwrap().anchor = RecurrenceAnchor::FromCompletion;
        assert_eq!(moved_on(&held, day(5), None), None);
        let undated = Task {
            scheduled_date: None,
            deadline_date: None,
            ..over.clone()
        };
        assert_eq!(moved_on(&undated, day(5), None), None);
        over.recurrence = None;
        assert_eq!(moved_on(&over, day(5), None), None);
    }

    #[test]
    fn scheduled_from_completion_advances_by_interval() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Weekly,
                1,
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Schedule,
                None,
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 5, 1).unwrap());
        let next = spawn(&t).unwrap();
        // Completed 10 May + 1 week → 17 May, landing in the scheduled slot.
        assert_eq!(
            next.scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 17).unwrap()),
        );
        assert_eq!(next.resurface_date, None);
    }

    // ── One reading of a rule (module doc) ────────────────────────────────

    fn scheduled_on(t: &mut Task, y: i32, m: u32, d: u32) {
        t.scheduled_date = Some(NaiveDate::from_ymd_opt(y, m, d).unwrap());
    }

    fn day(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
        Some(NaiveDate::from_ymd_opt(y, m, d).unwrap())
    }

    /// Day 32, month 13, day 0: none of these names a calendar day. They used
    /// to be clamped here (Feb 32 → Feb 28, day 0 → the 1st) while the
    /// projector dropped them — the calendar showed the 15th of every month
    /// and the completion spawned the 28th. With no valid trigger left, the
    /// frequency walks, on both sides.
    #[test]
    fn invalid_fixed_dates_are_dropped_not_clamped() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Monthly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                Some(vec![
                    MonthDay { month: 2, day: 32 },
                    MonthDay { month: 13, day: 1 },
                    MonthDay { month: 4, day: 0 },
                ]),
            ),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 15);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 2, 15));
    }

    #[test]
    fn an_invalid_trigger_beside_a_valid_one_is_ignored() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Yearly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                Some(vec![
                    MonthDay { month: 13, day: 1 },
                    MonthDay { month: 4, day: 1 },
                ]),
            ),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 15);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 4, 1));
    }

    /// A VALID day past the month's length is a different thing: February 30
    /// means "the end of February", and still clamps.
    #[test]
    fn a_valid_fixed_day_past_the_months_length_still_clamps() {
        let mut t = template(
            rule(
                RecurrenceFrequency::Yearly,
                1,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Schedule,
                Some(vec![MonthDay { month: 2, day: 30 }]),
            ),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 15);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 2, 28));
    }

    /// A backlog rule reads its fixed dates the same way: only invalid ones
    /// left means none, and the interval decides the resurface day.
    #[test]
    fn a_backlog_rule_with_only_invalid_fixed_dates_uses_its_interval() {
        let t = template(
            rule(
                RecurrenceFrequency::Daily,
                3,
                RecurrenceAnchor::FromCompletion,
                RecurrencePlacement::Backlog,
                Some(vec![MonthDay { month: 0, day: 1 }]),
            ),
            NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
        );
        assert_eq!(spawn(&t).unwrap().resurface_date, day(2026, 5, 13));
    }

    /// `day_of_month: 0` used to reach `clamp_to_month(y, m, 0)`, which is no
    /// date — nothing was spawned, while the calendar projected the 15th of
    /// every month. It names no day; the rule steps by whole months.
    #[test]
    fn day_of_month_zero_names_no_day_and_steps_by_whole_months() {
        let mut t = template(
            TaskRecurrence {
                day_of_month: Some(0),
                ..rule(
                    RecurrenceFrequency::Monthly,
                    1,
                    RecurrenceAnchor::FromDate,
                    RecurrencePlacement::Schedule,
                    None,
                )
            },
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 15);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 2, 15));
    }

    /// Day 40 used to clamp to the month's end (Feb 28); it names no day.
    #[test]
    fn day_of_month_past_31_names_no_day() {
        let mut t = template(
            TaskRecurrence {
                day_of_month: Some(40),
                ..rule(
                    RecurrenceFrequency::Monthly,
                    1,
                    RecurrenceAnchor::FromDate,
                    RecurrencePlacement::Schedule,
                    None,
                )
            },
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 15);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 2, 15));
    }

    /// A valid day of month past a short month's length still clamps, and
    /// comes back to the day the rule names the month after.
    #[test]
    fn a_valid_day_of_month_still_clamps_to_short_months() {
        let mut t = template(
            TaskRecurrence {
                day_of_month: Some(31),
                ..rule(
                    RecurrenceFrequency::Monthly,
                    1,
                    RecurrenceAnchor::FromDate,
                    RecurrencePlacement::Schedule,
                    None,
                )
            },
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        );
        scheduled_on(&mut t, 2026, 1, 31);
        assert_eq!(spawn(&t).unwrap().scheduled_date, day(2026, 2, 28));
    }

    /// The provider keeps a plain rule itself and moves the task on: what is
    /// missing is a record of the turn. Any other rule is Aperio's, and the next
    /// turn is missing. Nothing is once the rule ended, or where there is none.
    #[test]
    fn what_follows_depends_on_who_keeps_the_rule() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 10).unwrap();
        let plain = rule(
            RecurrenceFrequency::Weekly,
            1,
            RecurrenceAnchor::FromDate,
            RecurrencePlacement::Schedule,
            None,
        );
        let mut over = template(plain, day);
        over.scheduled_date = Some(day);
        let record = follows_completion(&over, day).unwrap();
        assert_eq!(record.status, TaskStatus::Completed);
        assert_eq!(
            (record.scheduled_date, record.recurrence),
            (Some(day), None)
        );

        over.recurrence.as_mut().unwrap().anchor = RecurrenceAnchor::FromCompletion;
        let next = follows_completion(&over, day).unwrap();
        assert_eq!(next.status, TaskStatus::Open);
        assert_eq!(next.scheduled_date, day.checked_add_days(Days::new(7)));

        let ends = RecurrenceEnd::OnDate { date: day };
        over.recurrence.as_mut().unwrap().end = Some(ends);
        assert!(follows_completion(&over, day).is_none());
        over.recurrence = None;
        assert!(follows_completion(&over, day).is_none());
        // By a rule nobody here can read its provider has it on the next turn as well.
        let rrule = "FREQ=HOURLY".into();
        over.unread_repeat = Some(UnreadRepeat::Rule { rrule });
        let record = follows_completion(&over, day).unwrap();
        assert_eq!(record.status, TaskStatus::Completed);
        over.unread_repeat = Some(UnreadRepeat::Unsaid);
        assert!(follows_completion(&over, day).is_none());
    }

    /// A next turn stands as soon as the series has an open one, on whatever day
    /// and under whatever title. A record is told by both.
    #[test]
    fn what_follows_stands_already() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 10).unwrap();
        let on_demand = rule(
            RecurrenceFrequency::Weekly,
            1,
            RecurrenceAnchor::FromCompletion,
            RecurrencePlacement::Schedule,
            None,
        );
        let mut over = template(on_demand, day);
        over.scheduled_date = Some(day);
        let now = over.updated_at;
        let task = |new: NewTask| new.not_yet_created("L", now);
        let next = task(next_recurrence_instance(&over, day).unwrap());
        let record = task(completion_record_for(&over));
        assert_eq!(record.completed_at, Some(now));

        // The turn that is over is no next one, but a record of itself.
        assert!(!stands_already(&over, &next, [&over]));
        assert!(stands_already(&over, &next, [&over, &next]));
        assert!(stands_already(&over, &record, [&over]));
        assert!(stands_already(&over, &record, [&record]));
        let mut moved = next.clone();
        moved.title = "Another".into();
        moved.scheduled_date = None;
        moved.status = TaskStatus::InProgress;
        assert!(stands_already(&over, &next, [&moved]));
        moved.status = TaskStatus::Cancelled;
        assert!(!stands_already(&over, &next, [&moved]));
        moved.status = TaskStatus::Open;
        moved.series_id = Some("series-2".into());
        assert!(!stands_already(&over, &next, [&moved]));

        // Without a series there is only what it says.
        let mut alone = next.clone();
        alone.series_id = None;
        assert!(stands_already(&over, &alone, [&next]));
        assert!(!stands_already(&over, &alone, [&moved]));

        for change in [
            |t: &mut Task| t.title = "Another".into(),
            |t: &mut Task| t.scheduled_date = None,
            |t: &mut Task| t.deadline_date = t.scheduled_date,
            |t: &mut Task| t.status = TaskStatus::Open,
        ] {
            let mut other = record.clone();
            change(&mut other);
            assert!(!stands_already(&over, &record, [&other]), "{other:?}");
        }

        // Two tasks of one name on one day differ in their times, where both are
        // known.
        for at in [
            |t: &mut Task, hour| t.scheduled_time = NaiveTime::from_hms_opt(hour, 0, 0),
            |t: &mut Task, hour| t.deadline_time = NaiveTime::from_hms_opt(hour, 0, 0),
        ] {
            let (mut morning, mut evening) = (record.clone(), record.clone());
            at(&mut morning, 8);
            at(&mut evening, 20);
            assert!(!stands_already(&over, &evening, [&morning]));
            assert!(stands_already(&over, &evening, [&record, &evening]));
            assert!(stands_already(&over, &evening, [&record]));
            assert!(stands_already(&over, &record, [&evening]));
            // At midnight, by a rule that comes again within the day.
            let mut often = over.clone();
            often.recurrence = None;
            often.unread_repeat = Some(UnreadRepeat::Rule {
                rrule: "FREQ=HOURLY".into(),
            });
            assert!(!stands_already(&often, &evening, [&record]));
            assert!(!stands_already(&often, &record, [&evening]));
            at(&mut morning, 0);
            assert!(stands_already(&often, &morning, [&evening, &record]));
        }

        // With a day, whenever it was completed. Without one that alone says
        // which turn it was, give or take a clock.
        let mut before = record.clone();
        before.completed_at = Some(now - TimeDelta::days(1));
        assert!(stands_already(&over, &record, [&before]));
        let undated = |mut task: Task| {
            task.scheduled_date = None;
            task
        };
        let record = undated(record);
        assert!(!stands_already(&over, &record, [&undated(before.clone())]));
        for since in [
            Some(now - TimeDelta::seconds(1)),
            Some(now + TimeDelta::days(1)),
            None,
        ] {
            before.completed_at = since;
            assert!(
                stands_already(&over, &record, [&undated(before.clone())]),
                "{since:?}"
            );
        }
    }

    /// The copy of a task says all that the task does.
    #[test]
    fn a_copy_and_its_task_say_the_same() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 10).unwrap();
        let mut full: Task = template(
            rule(
                RecurrenceFrequency::Monthly,
                2,
                RecurrenceAnchor::FromDate,
                RecurrencePlacement::Backlog,
                None,
            ),
            day,
        );
        full.description = Some("Behind the house".into());
        full.section_id = Some("s".into());
        full.parent_id = Some("p".into());
        full.resurface_date = Some(day);
        full.deadline_reminder_days = Some(3);
        let copy = NewTask::copy_of(&full);
        assert!(copy.keep_what_landed);
        let task = copy.not_yet_created("L", full.created_at);
        let there = Task {
            id: String::new(),
            updated_at: full.created_at,
            completed_at: Some(full.created_at),
            ..full
        };
        assert_eq!(task, there);
    }
}

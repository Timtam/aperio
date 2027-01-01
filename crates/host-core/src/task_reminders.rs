//! Reminders of tasks that their list does not store: Aperio keeps them itself (migration
//! 0079), rings by them, and tells the user's other devices, as it does with those of an
//! event ([`crate::event_reminders`]).
//!
//! Whoever reads tasks that are shown gets them with the task ([`Kept`]). Whoever saves one
//! has them taken off again first ([`TaskReminders::taken_off`]): neither its provider nor a
//! change that waits for it knows of them.

use std::collections::HashMap;

use cal_core::operation::{is_leaving, is_own_name, own_name};
use cal_core::{apart, Reminder, ReminderCapabilities, Task, TaskLocalReminders};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use sync_core::{EventPayload, SyncEvent};

use crate::cache::{native_id, task_rows};
use crate::db::{DbError, DbHandle, DbResult};
use crate::event_log::EventLogWriter;
use crate::operations::links::{what_became_of_a_task, Became};
use crate::operations::{stands_as, WaitingChanges};

/// What Aperio keeps of the tasks of one list.
pub(crate) struct Kept(Vec<TaskLocalReminders>);

impl Kept {
    pub fn of(c: &Connection, list: &str) -> DbResult<Self> {
        let mut stmt = c.prepare_cached(
            "SELECT list_id, task_id, reminders, updated_at FROM task_local_reminders
              WHERE list_id = ?1",
        )?;
        let rows = stmt.query_map([list], |r| {
            let encoded: String = r.get(2)?;
            Ok(TaskLocalReminders {
                list_id: r.get(0)?,
                task_id: r.get(1)?,
                // One that cannot be read asks for nothing.
                reminders: serde_json::from_str(&encoded).unwrap_or_default(),
                updated_at: r.get(3)?,
            })
        })?;
        Ok(Self(rows.collect::<Result<_, _>>()?))
    }

    /// The row of `task`, that of its series or the one it has alone. Two devices can have
    /// named it by another id each: what was decided last counts.
    fn row_of(&self, task: &Task) -> Option<&TaskLocalReminders> {
        let of_series = |row: &TaskLocalReminders| Some(&row.task_id) == task.series_id.as_ref();
        let is_its =
            |row: &&TaskLocalReminders| of_series(row) || stands_as(&task.id, &row.task_id);
        // Of two of the same moment that of the series.
        let when = |row: &&TaskLocalReminders| (written_at(row), of_series(row));
        self.0.iter().filter(is_its).max_by_key(when)
    }

    /// The reminders of `task` that only Aperio has.
    pub fn reminders_of(&self, task: &Task) -> &[Reminder] {
        self.row_of(task).map_or(&[], |row| &row.reminders)
    }

    /// `task` with them.
    pub fn laid_over(&self, mut task: Task) -> Task {
        for reminder in self.reminders_of(&task) {
            if !task.reminders.contains(reminder) {
                task.reminders.push(reminder.clone());
            }
        }
        task
    }
}

/// When `row` was written; before all others where that cannot be read.
fn written_at(row: &TaskLocalReminders) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(&row.updated_at).ok()?;
    Some(at.to_utc())
}

/// `tasks`, of any lists, with the reminders only Aperio has of them.
pub(crate) fn laid_over_all(c: &Connection, tasks: Vec<Task>) -> DbResult<Vec<Task>> {
    let mut lists = HashMap::new();
    let with_them = |task: Task| {
        if !lists.contains_key(&task.list_id) {
            lists.insert(task.list_id.clone(), Kept::of(c, &task.list_id)?);
        }
        Ok(lists[&task.list_id].laid_over(task))
    };
    tasks.into_iter().map(with_them).collect()
}

/// What is kept of each list with a task Aperio has a reminder of.
pub(crate) fn kept_by_list(c: &Connection) -> DbResult<HashMap<String, Kept>> {
    let sql = "SELECT DISTINCT list_id FROM task_local_reminders WHERE reminders <> '[]'";
    let mut stmt = c.prepare_cached(sql)?;
    let lists = stmt.query_map([], |r| r.get(0))?;
    let lists = lists.collect::<Result<Vec<String>, _>>()?.into_iter();
    lists
        .map(|list| Ok((list.clone(), Kept::of(c, &list)?)))
        .collect()
}

/// The tasks of accounts that Aperio has a reminder of, with those alone, as far as they are
/// read here. One that is being deleted is none of them.
pub(crate) fn tasks_with_some(c: &Connection) -> DbResult<Vec<Task>> {
    let mut found = Vec::new();
    for (list, kept) in kept_by_list(c)? {
        let sql = "SELECT DISTINCT account_id FROM cache_tasks WHERE list_id = ?1";
        let mut stmt = c.prepare_cached(sql)?;
        let accounts = stmt.query_map([&list], |r| r.get(0))?;
        for account in accounts.collect::<Result<Vec<String>, _>>()? {
            let rows = task_rows(c, &account, &list)?;
            let shown = WaitingChanges::of(c, &account, &list)?.laid_over(rows);
            found.extend(shown.into_iter().filter_map(|mut task| {
                task.reminders = kept.reminders_of(&task).to_vec();
                (!task.reminders.is_empty() && !is_leaving(task.pending)).then_some(task)
            }));
        }
    }
    Ok(found)
}

/// A list is gone, and its tasks with it.
pub(crate) fn forget_list(c: &Connection, list: &str) -> DbResult<()> {
    c.execute(
        "DELETE FROM task_local_reminders WHERE list_id = ?1",
        [list],
    )?;
    Ok(())
}

/// What a save takes off a task before it goes out.
#[derive(Debug)]
pub(crate) struct TakenOff {
    /// What Aperio is to keep of the task.
    now: Vec<Reminder>,
    /// What the surface showed of that, when the edit began.
    before: Vec<Reminder>,
    /// The list and the name the task had then.
    from: (String, String),
    /// Whether nothing was left to do of it then.
    was_over: bool,
}

impl TakenOff {
    /// Whether the save changes what Aperio keeps.
    pub fn is_news(&self) -> bool {
        let has = |all: &[Reminder], one: &Reminder| all.contains(one);
        self.now.iter().any(|one| !has(&self.before, one))
            || self.before.iter().any(|one| !has(&self.now, one))
    }

    /// What is kept once the change is made to `kept`, which another device may have written
    /// since.
    fn over(&self, kept: &[Reminder]) -> Vec<Reminder> {
        let dropped = |one: &Reminder| self.before.contains(one) && !self.now.contains(one);
        let mut kept: Vec<_> = kept.iter().filter(|one| !dropped(one)).cloned().collect();
        for one in &self.now {
            if !self.before.contains(one) && !kept.contains(one) {
                kept.push(one.clone());
            }
        }
        kept
    }
}

/// Reads and writes what Aperio keeps, and tells the other devices.
pub(crate) struct TaskReminders<'a> {
    pub db: &'a DbHandle,
    pub event_log: &'a EventLogWriter,
}

impl TaskReminders<'_> {
    /// What Aperio keeps of the tasks of `list`; nothing where that cannot be read.
    fn kept(&self, list: &str) -> Kept {
        let kept = self.db.with_read_conn(|c| Kept::of(c, list));
        kept.unwrap_or_else(|err| {
            tracing::warn!(%err, "the reminders of a list that only Aperio has are unread");
            Kept(Vec::new())
        })
    }

    /// `task` with the reminders only Aperio has of it.
    pub fn with_kept(&self, task: Task) -> Task {
        self.kept(&task.list_id).laid_over(task)
    }

    /// Take off a new task's `reminders` what a list that keeps `keeps` does not store.
    pub fn taken_off_new(
        &self,
        reminders: &mut Vec<Reminder>,
        keeps: ReminderCapabilities,
    ) -> TakenOff {
        let (goes, now) = apart(reminders, &[], keeps);
        *reminders = goes;
        TakenOff {
            now,
            before: Vec::new(),
            from: Default::default(),
            was_over: false,
        }
    }

    /// Take off `task`, and off the task `before` a surface made it of, what the list `task`
    /// goes to does not store, and what Aperio had already. Where it goes to another list, what
    /// another device added since goes along.
    pub fn taken_off(
        &self,
        (task, before): (&mut Task, &mut Task),
        keeps: ReminderCapabilities,
    ) -> TakenOff {
        let kept = self.kept(&before.list_id);
        let kept = kept.reminders_of(before).to_vec();
        let is_kept = |one: &Reminder| kept.contains(one);
        let all = std::mem::take(&mut before.reminders);
        let stays = task.list_id == before.list_id;
        if !stays {
            let is_news = |one: &&Reminder| !all.contains(one) && !task.reminders.contains(one);
            let came: Vec<_> = kept.iter().filter(is_news).cloned().collect();
            task.reminders.extend(came);
        }
        let (had, held): (Vec<_>, Vec<_>) = all.into_iter().partition(is_kept);
        let (goes, now) = if stays {
            // What only Aperio has stays so, whatever became room for it in the list: where the
            // save is turned away in the end, the list still has the others.
            let (mut now, others): (Vec<_>, Vec<_>) =
                task.reminders.iter().cloned().partition(is_kept);
            let (goes, off) = apart(&others, &held, keeps);
            now.extend(off);
            (goes, now)
        } else {
            apart(&task.reminders, &[], keeps)
        };
        before.reminders = held;
        task.reminders = goes;
        TakenOff {
            now,
            before: had,
            from: (before.list_id.clone(), before.id.clone()),
            was_over: before.status.is_over(),
        }
    }

    /// Keep what was taken off the task that is `saved` by now. Whether there was something to
    /// write.
    pub fn keep(&self, off: &TakenOff, saved: &Task) -> bool {
        let kept = self.kept(&saved.list_id);
        let row = kept.row_of(saved);
        let key = match (&saved.series_id, row) {
            (Some(series), _) => series.clone(),
            (None, Some(row)) => row.task_id.clone(),
            (None, None) if is_own_name(&saved.id) => saved.id.clone(),
            (None, None) => native_id(&saved.id).to_owned(),
        };
        let has = row.map(|row| row.reminders.as_slice());
        let (from, name) = &off.from;
        let wanted = match *from == saved.list_id {
            true => off.over(has.unwrap_or_default()),
            // A row of that name is from before the task went away from there.
            false => off.now.clone(),
        };
        let is_new_key = row.is_some_and(|row| row.task_id != key);
        // What is kept of a series there is that of the turn still to do, not of one that was
        // over before it was moved.
        let is_past = off.was_over && *from != saved.list_id && saved.series_id.is_some();
        let is_same = is_past || has.unwrap_or_default() == wanted && !is_new_key;
        if !is_same {
            self.write(&saved.list_id, &key, &wanted);
        }
        if *from != saved.list_id && is_own_name(name) {
            // No list ever has it by that.
            self.drop(from, name);
        }
        if is_own_name(&saved.id) {
            // It may stand since.
            self.follow();
        }
        !is_same
    }

    fn write(&self, list: &str, key: &str, reminders: &[Reminder]) {
        let row = TaskLocalReminders {
            list_id: list.to_owned(),
            task_id: key.to_owned(),
            reminders: reminders.to_vec(),
            updated_at: Utc::now().to_rfc3339(),
        };
        let written = self.db.with_conn(|c| put(c, &row));
        match written {
            Ok(()) => self.tell(&row),
            Err(err) => tracing::warn!(%err, "a reminder of a task could not be kept"),
        }
    }

    /// The task `id` of `list` is gone, and what is kept of it alone. What is kept of a series
    /// stays: its other turns ring by it. An empty row is what another device hears of it by.
    pub fn forget(&self, list: &str, id: &str) {
        let kept = self.kept(list);
        let its_own =
            |row: &&TaskLocalReminders| !row.reminders.is_empty() && stands_as(id, &row.task_id);
        for row in kept.0.iter().filter(its_own) {
            self.write(list, &row.task_id, &[]);
        }
    }

    fn drop(&self, list: &str, key: &str) {
        let sql = "DELETE FROM task_local_reminders WHERE list_id = ?1 AND task_id = ?2";
        if let Err(err) = self
            .db
            .with_conn(|c| DbResult::Ok(c.execute(sql, [list, key])?))
        {
            tracing::warn!(%err, "a reminder of a task that is not to come stays");
        }
    }

    /// Nobody else knows a task by a name of Aperio's own.
    fn tell(&self, row: &TaskLocalReminders) {
        if is_own_name(&row.task_id) {
            return;
        }
        if let Ok(fields) = serde_json::to_value(row) {
            let told = EventPayload {
                id: row.sync_id(),
                fields,
            };
            self.event_log
                .append(SyncEvent::TaskLocalRemindersSet(told));
        }
    }

    /// What is kept of a task under the name Aperio gave it goes along to the id it has at its
    /// provider, and goes with one that is not to come any more.
    pub fn follow(&self) {
        let named = self.db.with_read_conn(|c| {
            let sql = "SELECT list_id, task_id FROM task_local_reminders WHERE task_id GLOB ?1";
            let mut stmt = c.prepare_cached(sql)?;
            let all = [own_name("*")];
            let rows = stmt.query_map(all, |r| Ok((r.get(0)?, r.get(1)?)))?;
            let rows = rows.collect::<Result<Vec<(String, String)>, _>>()?;
            let became = rows.into_iter().map(|(list, name)| {
                let became = what_became_of_a_task(c, &name)?;
                Ok((list, name, became))
            });
            became.collect::<DbResult<Vec<_>>>()
        });
        let named = named.unwrap_or_else(|err| {
            tracing::warn!(%err, "what is kept of a new task could not be read");
            Vec::new()
        });
        for (from, name, became) in named {
            match became {
                Became::ToCome => {}
                Became::Nothing => self.drop(&from, &name),
                Became::Stands {
                    container: list,
                    id,
                } => {
                    let kept = self.kept(&from);
                    let row = kept.0.iter().find(|row| row.task_id == name);
                    let there = self.kept(&list);
                    let has_one = there.0.iter().any(|row| row.task_id == id);
                    if let Some(row) = row.filter(|_| !has_one) {
                        self.write(&list, &id, &row.reminders);
                    }
                    self.drop(&from, &name);
                }
            }
        }
    }
}

pub(crate) fn put(c: &Connection, row: &TaskLocalReminders) -> DbResult<()> {
    let reminders = serde_json::to_string(&row.reminders);
    let reminders = reminders.map_err(|err| DbError::Invariant(err.to_string()))?;
    c.execute(
        "INSERT INTO task_local_reminders (list_id, task_id, reminders, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(list_id, task_id) DO UPDATE SET
             reminders = excluded.reminders, updated_at = excluded.updated_at",
        params![row.list_id, row.task_id, reminders, row.updated_at],
    )?;
    Ok(())
}

//! Which events mean the same appointment.
//!
//! The same commitment routinely exists several times over — in the work
//! calendar so colleagues see it, copied into a private calendar because that
//! is the one a voice assistant reads out, and again in each colleague's
//! calendar Aperio also reads. To every provider those are unrelated events.
//! A group is Aperio's statement that they are not. See
//! `DESIGN-event-groups.md`.
//!
//! Nothing here reaches a provider, and nothing here is a calendar operation:
//! grouping two events changes neither of them. The group is a fact kept beside
//! them, and removing it leaves both exactly as they were.
//!
//! Ids are the SERIES MASTER's, matching `event_meetings` and
//! `event_color_overrides`: a recurring appointment is grouped as a series.
//! Grouping single occurrences is a different feature and deliberately not this
//! one.

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;

use cal_core::{EventGroup, EventGroupMember, SuggestionDecline};

use crate::cache::item_key;
use crate::db::SharedConn;

/// What a caller hands over to put an event in a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMember {
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    pub starts_at: String,
}

/// What taking an event out of its group did.
///
/// The caller needs to tell the two apart because they sync differently: a
/// group that still stands travels as its new membership, a dissolved one as
/// its id. Collapsing both into `Option<EventGroup>` loses exactly the id the
/// dissolve event needs.
///
/// Both carry the refusals the removal wrote (see [`Removal`]), because those
/// have to travel too: a device that hears only "the group is gone" will form
/// it again the moment it sees the same join URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ungrouped {
    /// The group stands, with the members left in it.
    Remains {
        group: EventGroup,
        declines: Vec<SuggestionDecline>,
    },
    /// Fewer than two were left, so the group is gone.
    Dissolved {
        group_id: String,
        declines: Vec<SuggestionDecline>,
    },
}

/// A group as it stands, plus the refusals that grouping took back.
///
/// The caller has to pass BOTH on: a clearing that never leaves the device it
/// happened on is a mark the other devices still hold, and they would use it
/// to break this very group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouped {
    pub group: EventGroup,
    pub cleared: Vec<SuggestionDecline>,
}

/// The group of an event after that moved, where it is in one, plus the refusals that
/// moved with the event.
///
/// The marks have to reach the other devices: they are TOLD the new member id
/// rather than working it out, so nothing there would rewrite a mark of its
/// own — see `carry_declines`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relocated {
    pub group: Option<EventGroup>,
    pub carried: Vec<SuggestionDecline>,
}

/// Why a member is leaving its group — and so whether it means anything.
///
/// Only [`Removal::ByUser`] is a statement. Someone taking an event out is
/// saying "this is not the same appointment as those", and Aperio writes that
/// down: automatic grouping (`DESIGN-event-groups.md`, Stufe 4) reads exactly
/// those marks, and without them a group formed from a meeting link would come
/// back on the next render, every day.
///
/// Everything else is bookkeeping and says nothing about anything. A deleted
/// event's membership no longer points at a row; a copy taken out mid-way
/// through a series split is on its way straight back into a new group. Neither
/// may leave a refusal behind — one that would outlive the reason for it and
/// quietly bind a pair the user never ruled on, on every device, forever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// The user took this event out.
    ByUser,
    /// Aperio is tidying up its own records — a deleted event's membership, or
    /// a copy being moved from one group to another.
    Bookkeeping,
}

#[derive(Debug, thiserror::Error)]
pub enum EventGroupsError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Fewer than two events cannot mean "the same appointment" as each other.
    #[error("a group needs at least two events")]
    TooFewMembers,
    /// The events named already belong to different groups. Merging them is a
    /// decision with consequences the caller has to make deliberately, not
    /// something to infer from an ambiguous request.
    #[error("those events are already in different groups")]
    ConflictingGroups,
    /// A group that was written moments ago in the same transaction could not
    /// be read back. Not reachable as far as anyone knows — it exists so the
    /// code can say so instead of panicking, which would poison the database
    /// mutex and take the whole process's storage with it.
    #[error("the group vanished while it was being written")]
    Vanished,
}

/// Remember that this device dissolved a group, and when.
///
/// The mark has to outlive the row: another device may still be holding an
/// UPDATE it wrote before it heard about the dissolve, and when that arrives
/// to an empty table there is nothing left to compare it against — so it
/// re-creates the group. See migration 0036.
fn mark_dissolved(
    conn: &rusqlite::Connection,
    group_id: &str,
    dissolved_at: &str,
) -> Result<(), EventGroupsError> {
    conn.execute(
        "INSERT INTO event_group_tombstones (group_id, dissolved_at)
         VALUES (?, ?)
         ON CONFLICT(group_id) DO UPDATE SET dissolved_at = excluded.dissolved_at",
        params![group_id, dissolved_at],
    )?;
    Ok(())
}

/// Insert a decline, idempotently. A set that only ever grows: two devices
/// declining different pairs converge by union, and there is nothing for a
/// last-writer rule to decide.
fn write_decline(
    conn: &rusqlite::Connection,
    decline: &SuggestionDecline,
) -> Result<(), EventGroupsError> {
    conn.execute(
        "INSERT INTO event_group_suggestion_declines
             (calendar_a, event_a, calendar_b, event_b, declined_at, cleared_at)
         VALUES (?, ?, ?, ?, ?, NULL)
         ON CONFLICT(calendar_a, event_a, calendar_b, event_b)
         DO UPDATE SET declined_at = MAX(declined_at, excluded.declined_at)",
        params![
            decline.calendar_a,
            decline.event_a,
            decline.calendar_b,
            decline.event_b,
            decline.declined_at
        ],
    )?;
    Ok(())
}

/// Take a refusal back, because the user just said the opposite.
///
/// Grouping two events BY HAND is the statement that they ARE one appointment,
/// and it has to be able to win — an arriving mark is now allowed to break a
/// group that contradicts it, so without this a refusal from a device that was
/// offline for three weeks would tear apart a group made deliberately
/// yesterday.
///
/// It stamps rather than deletes. Deleting would break the union rule the
/// whole table rests on: one device's delete and another's surviving row merge
/// back to "refused" and the clearing is lost. Two timestamps that only move
/// forward merge to the same answer whatever order they arrive in.
///
/// Writes nothing when there is no row: a pair nobody ever refused needs no
/// record saying so.
fn clear_decline(
    conn: &rusqlite::Connection,
    first: (&str, &str),
    second: (&str, &str),
    now: &str,
) -> Result<Option<SuggestionDecline>, EventGroupsError> {
    let key = SuggestionDecline::new(first, second, now.to_string());
    // Plain wall clock, and no clamping in either direction.
    //
    // A clamp here would have to be mirrored in `write_decline`, or a clearing
    // carrying a fast device's stamp swallows every later refusal — and the two
    // clamps cannot both work, because each needs the EQUAL case to go its own
    // way. Two statements at the same instant is one tie, and it can only
    // belong to one of them.
    //
    // So neither clamps, the later statement wins, and a tie goes to the
    // refusal (`SuggestionDecline::is_declined`). What a badly-set clock can
    // still cost is small now: a clearing that loses leaves the pair silenced
    // for the suggestion row and the automatic grouping — for a pair the user
    // has just grouped by hand, which is where neither would speak anyway.
    let changed = conn.execute(
        "UPDATE event_group_suggestion_declines
            SET cleared_at = MAX(COALESCE(cleared_at, ''), ?)
          WHERE calendar_a = ? AND event_a = ? AND calendar_b = ? AND event_b = ?",
        params![
            now,
            key.calendar_a,
            key.event_a,
            key.calendar_b,
            key.event_b
        ],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    read_decline(conn, &key)
}

/// One pair's row, whatever it currently says.
fn read_decline(
    conn: &rusqlite::Connection,
    key: &SuggestionDecline,
) -> Result<Option<SuggestionDecline>, EventGroupsError> {
    let row = conn
        .query_row(
            "SELECT declined_at, cleared_at FROM event_group_suggestion_declines
              WHERE calendar_a = ? AND event_a = ? AND calendar_b = ? AND event_b = ?",
            params![key.calendar_a, key.event_a, key.calendar_b, key.event_b],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    Ok(row.map(|(declined_at, cleared_at)| SuggestionDecline {
        declined_at,
        cleared_at,
        ..key.clone()
    }))
}

fn read_declines(conn: &rusqlite::Connection) -> Result<Vec<SuggestionDecline>, EventGroupsError> {
    // Only the pairs currently refused. A row whose clearing is the newer of
    // the two statements is a pair the user has since grouped by hand, and it
    // stays on disk only so the clearing can travel and merge.
    let mut stmt = conn.prepare(
        "SELECT calendar_a, event_a, calendar_b, event_b, declined_at, cleared_at
           FROM event_group_suggestion_declines
          WHERE cleared_at IS NULL OR declined_at >= cleared_at",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SuggestionDecline {
                cleared_at: row.get(5)?,
                calendar_a: row.get(0)?,
                event_a: row.get(1)?,
                calendar_b: row.get(2)?,
                event_b: row.get(3)?,
                declined_at: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Read one group and its members.
///
/// Takes a plain `&Connection` so a transaction can use it too: a caller that
/// has just written the group reads it back before letting go of the lock,
/// rather than committing and hoping it is still there.
fn read_group(
    conn: &rusqlite::Connection,
    group_id: &str,
) -> Result<Option<EventGroup>, EventGroupsError> {
    let head: Option<(String, String)> = conn
        .query_row(
            "SELECT created_at, updated_at FROM event_groups WHERE id = ?",
            params![group_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((created_at, updated_at)) = head else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT calendar_id, event_id, title, starts_at, added_at
           FROM event_group_members WHERE group_id = ?
          ORDER BY added_at, event_id",
    )?;
    let members = stmt
        .query_map(params![group_id], |row| {
            Ok(EventGroupMember {
                calendar_id: row.get(0)?,
                event_id: row.get(1)?,
                title: row.get(2)?,
                starts_at: row.get(3)?,
                added_at: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // Fewer than two members is not a group, and is not shown.
    //
    // Not deleted, though — the sync applier keeps a group that lost members
    // to a newer claim, precisely so it does not forget what it had won.
    // Deleting it made the outcome depend on the order claims arrived in (see
    // `upsert_event_group_from_sync`). So the rule lives on the READ side: the
    // row stays as the record of a claim that lost, and nobody is told about a
    // group of one.
    if members.len() < 2 {
        return Ok(None);
    }
    Ok(Some(EventGroup {
        id: group_id.to_string(),
        created_at,
        updated_at,
        members,
    }))
}

/// The event at `old` (calendar and id) goes by `new` now: its place in its group, which is
/// returned, and what it was said not to belong to. Nothing is told, and the group
/// counts as unchanged.
pub(crate) fn goes_to(
    conn: &rusqlite::Connection,
    old: (&str, &str),
    new: (&str, &str),
) -> Result<(Option<String>, Vec<SuggestionDecline>), EventGroupsError> {
    let carried = carry_declines(conn, old, new)?;
    let member: Option<(String, String, String)> = conn
        .query_row(
            "SELECT group_id, title, starts_at FROM event_group_members
              WHERE calendar_id = ? AND event_id = ?",
            params![old.0, old.1],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    // Its OWN signature: that is how the member is found again.
    let Some((group_id, title, starts_at)) = member else {
        return Ok((None, carried));
    };
    // The target may already be in a group (the user moved an event onto
    // one it was grouped with). Its own membership wins; ours goes.
    conn.execute(
        "DELETE FROM event_group_members WHERE calendar_id = ? AND event_id = ?",
        params![old.0, old.1],
    )?;
    conn.execute(
        "INSERT INTO event_group_members
             (group_id, calendar_id, event_id, title, starts_at, added_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(calendar_id, event_id) DO NOTHING",
        params![
            group_id,
            new.0,
            new.1,
            title,
            starts_at,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok((Some(group_id), carried))
}

/// Point every refusal naming `old` at `new`.
///
/// Group members are repaired when a provider re-mints an id and followed when
/// an event moves calendars, because the design accepts that ids change. The
/// refusals were keyed by the same ids and were touched by neither — so months
/// after saying no, an id change would silently un-say it and the pair would be
/// grouped again with nothing to explain why.
///
/// The pair is stored in a canonical order, so a rewrite can change which side
/// a row belongs on: the row is rebuilt through `SuggestionDecline::new` rather
/// than updated in place, and merged into whatever is already there — the same
/// later-of-each rule the sync path uses, for the same reason.
///
/// Local and silent, exactly like the repairs it follows: every device holds
/// the same marks and sees the same id change, so each fixes its own.
fn carry_declines(
    conn: &rusqlite::Connection,
    old: (&str, &str),
    new: (&str, &str),
) -> Result<Vec<SuggestionDecline>, EventGroupsError> {
    if old == new {
        return Ok(Vec::new());
    }
    let affected: Vec<SuggestionDecline> = {
        let mut stmt = conn.prepare(
            "SELECT calendar_a, event_a, calendar_b, event_b, declined_at, cleared_at
               FROM event_group_suggestion_declines
              WHERE (calendar_a = ?1 AND event_a = ?2) OR (calendar_b = ?1 AND event_b = ?2)",
        )?;
        let rows = stmt.query_map(params![old.0, old.1], |row| {
            Ok(SuggestionDecline {
                calendar_a: row.get(0)?,
                event_a: row.get(1)?,
                calendar_b: row.get(2)?,
                event_b: row.get(3)?,
                declined_at: row.get(4)?,
                cleared_at: row.get(5)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let mut carried = Vec::new();
    for row in affected {
        let other = if (row.calendar_a.as_str(), row.event_a.as_str()) == old {
            (row.calendar_b.clone(), row.event_b.clone())
        } else {
            (row.calendar_a.clone(), row.event_a.clone())
        };
        // A pair cannot refuse itself: an event moved onto the very id it was
        // already refused against leaves nothing to say.
        if (other.0.as_str(), other.1.as_str()) == new {
            continue;
        }
        let mut moved = SuggestionDecline::new(
            new,
            (other.0.as_str(), other.1.as_str()),
            row.declined_at.clone(),
        );
        moved.cleared_at = row.cleared_at.clone();
        if let Some(existing) = read_decline(conn, &moved)? {
            moved.merge(&existing);
        }
        conn.execute(
            "INSERT INTO event_group_suggestion_declines
                 (calendar_a, event_a, calendar_b, event_b, declined_at, cleared_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(calendar_a, event_a, calendar_b, event_b) DO UPDATE SET
                 declined_at = excluded.declined_at,
                 cleared_at  = excluded.cleared_at",
            params![
                moved.calendar_a,
                moved.event_a,
                moved.calendar_b,
                moved.event_b,
                moved.declined_at,
                moved.cleared_at,
            ],
        )?;
        conn.execute(
            "DELETE FROM event_group_suggestion_declines
              WHERE calendar_a = ? AND event_a = ? AND calendar_b = ? AND event_b = ?",
            params![row.calendar_a, row.event_a, row.calendar_b, row.event_b],
        )?;
        carried.push(moved);
    }
    Ok(carried)
}

/// Read/write access to event groups.
pub struct EventGroupsRepo<'a> {
    db: &'a SharedConn,
}

impl<'a> EventGroupsRepo<'a> {
    pub fn new(db: &'a SharedConn) -> Self {
        Self { db }
    }

    /// Put these events in one group, and return it.
    ///
    /// Joins an existing group when exactly one of the members is already in
    /// one — the natural "and this one too" — and refuses when two of them are
    /// in DIFFERENT groups, because merging two claims about what an
    /// appointment is cannot be inferred from a request that did not ask for
    /// it.
    ///
    /// Idempotent for members already in the group it lands on: grouping the
    /// same pair twice is not an error, it is a no-op with the same answer.
    pub fn group(&self, members: &[NewMember]) -> Result<Grouped, EventGroupsError> {
        if members.len() < 2 {
            return Err(EventGroupsError::TooFewMembers);
        }
        let now = Utc::now().to_rfc3339();
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;

        // Which groups the named events already belong to.
        let mut existing: Vec<String> = Vec::new();
        for m in members {
            let found: Option<String> = tx
                .query_row(
                    "SELECT group_id FROM event_group_members
                      WHERE calendar_id = ? AND event_id = ?",
                    params![m.calendar_id, m.event_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = found {
                if !existing.contains(&id) {
                    existing.push(id);
                }
            }
        }
        if existing.len() > 1 {
            return Err(EventGroupsError::ConflictingGroups);
        }

        let group_id = match existing.first() {
            Some(id) => {
                tx.execute(
                    "UPDATE event_groups SET updated_at = ? WHERE id = ?",
                    params![now, id],
                )?;
                id.clone()
            }
            None => {
                // A fresh id every time, so a group the user re-creates after
                // dissolving one is a new group and its predecessor's
                // tombstone (migration 0036) has nothing to say about it.
                let id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO event_groups (id, created_at, updated_at) VALUES (?, ?, ?)",
                    params![id, now, now],
                )?;
                id
            }
        };

        for m in members {
            // The signature is refreshed on re-add rather than kept from the
            // first time: the point of it is to find the event again, and the
            // most recent title and start are the best chance of that.
            tx.execute(
                "INSERT INTO event_group_members
                     (group_id, calendar_id, event_id, title, starts_at, added_at)
                 VALUES (?, ?, ?, ?, ?, ?)
                 ON CONFLICT(calendar_id, event_id) DO UPDATE SET
                     group_id  = excluded.group_id,
                     title     = excluded.title,
                     starts_at = excluded.starts_at",
                params![
                    group_id,
                    m.calendar_id,
                    m.event_id,
                    m.title,
                    m.starts_at,
                    now
                ],
            )?;
        }
        // Saying "these ARE one appointment" takes back every refusal among
        // them — and this has to happen BEFORE the answer is read back.
        //
        // Reading first would ask `read_group`, which drops a member a refusal
        // contradicts; the loop would then walk the SURVIVORS and never reach
        // the pair whose mark is the reason one of them is missing. Grouping a
        // refused pair by hand would have cleared nothing, quietly done
        // nothing, and — for a pair — read back as a group of one, which is no
        // group at all.
        //
        // Over the pairs THIS CALL named, and no others.
        //
        // Clearing across the whole stored membership was too broad: adding a
        // third event to a group would have taken back a refusal between two
        // members the user never mentioned in that gesture — a person's
        // statement revoked by a different person's different statement, and
        // broadcast to every device.
        let named: Vec<(String, String)> = members
            .iter()
            .map(|m| (m.calendar_id.clone(), m.event_id.clone()))
            .collect();
        let mut cleared = Vec::new();
        for (i, first) in named.iter().enumerate() {
            for second in named.iter().skip(i + 1) {
                if let Some(row) = clear_decline(
                    &tx,
                    (first.0.as_str(), first.1.as_str()),
                    (second.0.as_str(), second.1.as_str()),
                    &now,
                )? {
                    cleared.push(row);
                }
            }
        }
        // Read the answer back INSIDE the transaction. Committing first and
        // re-reading afterwards means letting go of the write lock in between,
        // where another thread's dissolve can land — and the `expect` that
        // followed would then panic, poisoning the mutex and taking every
        // later database call in the process down with it. A row we just wrote
        // and have not yet released cannot be missing.
        let group = read_group(&tx, &group_id)?.ok_or(EventGroupsError::Vanished)?;
        tx.commit()?;
        Ok(Grouped { group, cleared })
    }

    /// One group with its members, or `None` when the id is unknown.
    pub fn get(&self, group_id: &str) -> Result<Option<EventGroup>, EventGroupsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        read_group(&conn, group_id)
    }

    /// The group each of these events belongs to, keyed by `(calendar_id,
    /// event_id)`. Events in no group are simply absent.
    ///
    /// The lookup a calendar view makes once per rendered range, rather than
    /// once per event: a day with twenty events should cost one query.
    pub fn for_events(
        &self,
        events: &[(String, String)],
    ) -> Result<HashMap<(String, String), String>, EventGroupsError> {
        let mut out = HashMap::new();
        if events.is_empty() {
            return Ok(out);
        }
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT group_id FROM event_group_members WHERE calendar_id = ? AND event_id = ?",
        )?;
        for (calendar_id, event_id) in events {
            let found: Option<String> = stmt
                .query_row(params![calendar_id, event_id], |row| row.get(0))
                .optional()?;
            if let Some(group_id) = found {
                out.insert((calendar_id.clone(), event_id.clone()), group_id);
            }
        }
        drop(stmt);
        // Same rule as `get`: a row may still name a group that lost its other
        // members to a newer claim, and that is not a group anyone should be
        // told about.
        let mut sizes =
            conn.prepare("SELECT COUNT(*) FROM event_group_members WHERE group_id = ?")?;
        let mut lonely: Vec<(String, String)> = Vec::new();
        for (key, group_id) in &out {
            let count: i64 = sizes.query_row(params![group_id], |row| row.get(0))?;
            if count < 2 {
                lonely.push(key.clone());
            }
        }
        for key in lonely {
            out.remove(&key);
        }
        Ok(out)
    }

    /// The group that holds this event, and the id it holds it by. That is an older one
    /// where the event got another since, and nothing has read its day yet.
    pub fn holding(
        &self,
        calendar_id: &str,
        event_id: &str,
    ) -> Result<Option<(EventGroup, String)>, EventGroupsError> {
        let mut held = self.members_of_calendar(calendar_id)?;
        let asked = item_key(event_id);
        held.retain(|(_, member)| item_key(&member.event_id) == asked);
        held.sort_by_key(|(_, member)| member.event_id != event_id);
        for (group_id, member) in held {
            if let Some(group) = self.get(&group_id)? {
                return Ok(Some((group, member.event_id)));
            }
        }
        Ok(None)
    }

    /// Every group any of these events belongs to, each once.
    ///
    /// What a calendar view asks for: it holds a rendered range of events and
    /// needs the groups behind them, including the members that fall outside
    /// the range — a group is only readable as a whole ("this and three
    /// others"), so returning the touched groups entire is the answer, not the
    /// membership rows that happen to be on screen.
    pub fn groups_for_events(
        &self,
        events: &[(String, String)],
    ) -> Result<Vec<EventGroup>, EventGroupsError> {
        let mut ids: Vec<String> = Vec::new();
        for group_id in self.for_events(events)?.into_values() {
            if !ids.contains(&group_id) {
                ids.push(group_id);
            }
        }
        let mut out = Vec::new();
        for id in ids {
            if let Some(group) = self.get(&id)? {
                out.push(group);
            }
        }
        Ok(out)
    }

    /// Follow an event that moved to another calendar (or was re-created
    /// there under a new id).
    ///
    /// Moving a copy between calendars does not stop it meaning the same
    /// appointment — that is the whole point of the group. But membership is
    /// keyed by (calendar, event), and a cross-adapter move re-creates the
    /// event with a new id, so without this the row is left pointing at
    /// something that no longer exists and the group quietly shrinks.
    ///
    /// The refusals name the event by the same key, so they go along, whether it is
    /// grouped or not. Returns the group afterwards and those refusals, so the
    /// caller can tell the other devices.
    pub fn relocate(
        &self,
        old_calendar_id: &str,
        old_event_id: &str,
        new_calendar_id: &str,
        new_event_id: &str,
    ) -> Result<Relocated, EventGroupsError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        // Unlike the healing, these have to TRAVEL: the other devices are told the
        // new id, they do not derive the move from evidence of their own, so
        // nothing there would ever rewrite the marks. Left behind they would name
        // an id that exists nowhere, and the pair would be groupable again as if
        // nothing had been said.
        let (group_id, carried) = goes_to(
            &tx,
            (old_calendar_id, old_event_id),
            (new_calendar_id, new_event_id),
        )?;
        let Some(group_id) = group_id else {
            tx.commit()?;
            return Ok(Relocated {
                group: None,
                carried,
            });
        };
        tx.execute(
            "UPDATE event_groups SET updated_at = ? WHERE id = ?",
            params![now, group_id],
        )?;
        let group = read_group(&tx, &group_id)?;
        tx.commit()?;
        // The carried marks are already written and the old-keyed rows already
        // deleted, so they travel whether or not the group still reads as one.
        Ok(Relocated { group, carried })
    }

    /// Drop the refusals that name an event which never came to be. No other
    /// device knows of them.
    pub fn forget_declines(
        &self,
        calendar_id: &str,
        event_id: &str,
    ) -> Result<(), EventGroupsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM event_group_suggestion_declines
              WHERE (calendar_a = ?1 AND event_a = ?2) OR (calendar_b = ?1 AND event_b = ?2)",
            params![calendar_id, event_id],
        )?;
        Ok(())
    }

    /// Follow an event whose save in place gave it a new id.
    ///
    /// Exchange folds an item's ChangeKey into the id Aperio sees, so every
    /// save of an Exchange series or single mints a new one. Membership is
    /// keyed by (calendar, event), so the member stood on the old id until a
    /// view read the calendar again and the signature healed it; a group
    /// dialog left open meanwhile offered a copy that could not be found, and
    /// then said the event was in no group (Toni's manual round, 2026-11-28).
    /// This points the member at the new id at once.
    ///
    /// A repair like [`Self::heal_member`], and silent for the same reasons:
    /// `updated_at` does not move and nothing is emitted. Every device sees
    /// the saved event under its new id once it reads the calendar again, and
    /// heals its own copy; a follow stamped "now" and broadcast would outrank
    /// a dissolve or an ungroup another device had just made. The signature is
    /// the saved event's, so the healing keeps matching after a save that
    /// renamed or moved it.
    ///
    /// Both ids are read as their series: a member is always a series or a
    /// single event, never one of its occurrences. An occurrence that came
    /// back as an event of its own (Exchange detaches an exception it will not
    /// move past a neighbour, `ErrorOccurrenceCrossingBoundary`) is a new
    /// appointment, not the series under a new name, and the series keeps its
    /// membership. `false` where nothing moved: the series kept its id, was
    /// not grouped, or its new id is already a member (see `heal_member`).
    ///
    /// `held_event_id` is the id of the row the cache held when the write
    /// began (`EventWriteTicket::held_id`): an editor opened before a refresh
    /// re-minted the id still sends the old one, while the views have already
    /// healed the member onto the newer. The member is looked for under the
    /// sent id first, then under that one.
    pub fn follow_saved_event(
        &self,
        calendar_id: &str,
        sent_event_id: &str,
        held_event_id: Option<&str>,
        saved: &cal_core::Event,
    ) -> Result<bool, EventGroupsError> {
        let marker = cal_core::OVERRIDE_ID_MARKER;
        let saved_is_series = !saved.id.contains(marker);
        if sent_event_id.contains(marker) && saved_is_series {
            return Ok(false);
        }
        let landed = series_id_of(&saved.id);
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        let mut held_ids = vec![series_id_of(sent_event_id)];
        if let Some(held) = held_event_id.map(series_id_of) {
            if !held_ids.contains(&held) {
                held_ids.push(held);
            }
        }
        let mut sent = None;
        for candidate in held_ids {
            if candidate == landed {
                // The member already stands on the id the save came back
                // with: nothing to follow.
                tx.commit()?;
                return Ok(false);
            }
            let member: bool = tx.query_row(
                "SELECT EXISTS(
                     SELECT 1 FROM event_group_members
                      WHERE calendar_id = ? AND event_id = ?
                 )",
                params![calendar_id, candidate],
                |row| row.get(0),
            )?;
            if member {
                sent = Some(candidate);
                break;
            }
        }
        let Some(sent) = sent else {
            tx.commit()?;
            return Ok(false);
        };
        let taken: bool = tx.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM event_group_members
                  WHERE calendar_id = ? AND event_id = ?
             )",
            params![calendar_id, landed],
            |row| row.get(0),
        )?;
        if taken {
            tx.commit()?;
            return Ok(false);
        }
        let changed = if saved_is_series {
            tx.execute(
                "UPDATE event_group_members
                    SET event_id = ?, title = ?, starts_at = ?
                  WHERE calendar_id = ? AND event_id = ?",
                params![
                    landed,
                    saved.title,
                    saved.start.to_rfc3339(),
                    calendar_id,
                    sent
                ],
            )?
        } else {
            // One occurrence came back: its title and start are not the
            // series', so the signature stays.
            tx.execute(
                "UPDATE event_group_members
                    SET event_id = ?
                  WHERE calendar_id = ? AND event_id = ?",
                params![landed, calendar_id, sent],
            )?
        };
        if changed == 0 {
            tx.commit()?;
            return Ok(false);
        }
        // The refusals name the same id the membership did — see
        // `carry_declines`. Local, like the healing's.
        carry_declines(&tx, (calendar_id, sent), (calendar_id, landed))?;
        tx.commit()?;
        Ok(true)
    }

    /// Take every event of a calendar out of its groups.
    ///
    /// A deleted calendar takes its events with it, and a membership row that
    /// names one of them is a group counting a row that cannot be shown. The
    /// groups left standing are returned so the caller can tell the other
    /// devices; a group that falls under two members stops being shown by
    /// itself (see `get`), so nothing has to be deleted here.
    pub fn forget_calendar(&self, calendar_id: &str) -> Result<Vec<EventGroup>, EventGroupsError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        let mut stmt =
            tx.prepare("SELECT DISTINCT group_id FROM event_group_members WHERE calendar_id = ?")?;
        let touched = stmt
            .query_map(params![calendar_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        if touched.is_empty() {
            tx.commit()?;
            return Ok(Vec::new());
        }
        tx.execute(
            "DELETE FROM event_group_members WHERE calendar_id = ?",
            params![calendar_id],
        )?;
        let mut out = Vec::new();
        for id in touched {
            tx.execute(
                "UPDATE event_groups SET updated_at = ? WHERE id = ?",
                params![now, id],
            )?;
            if let Some(group) = read_group(&tx, &id)? {
                out.push(group);
            }
        }
        tx.commit()?;
        Ok(out)
    }

    /// Write down what a member's event looks like NOW.
    ///
    /// The signature is how a member is found again once the provider remints
    /// its id — so it has to describe the event as it currently is. Written
    /// once at joining, it went stale the first time the appointment moved,
    /// and the healing that depends on it could never match again. Carrying an
    /// edit to the copies makes that the ordinary case rather than the rare
    /// one: moving the appointment is what the carry is for.
    ///
    /// Local only and silent, for the same reason as `heal_member`: every
    /// device sees the same events and refreshes its own copy.
    pub fn refresh_signature(
        &self,
        calendar_id: &str,
        event_id: &str,
        title: &str,
        starts_at: &str,
    ) -> Result<(), EventGroupsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE event_group_members
                SET title = ?, starts_at = ?
              WHERE calendar_id = ? AND event_id = ?",
            params![title, starts_at, calendar_id, event_id],
        )?;
        Ok(())
    }

    /// Point a member at the id its event carries now.
    ///
    /// Ids belong to the provider and change underneath us — a re-bootstrap
    /// remints them, moving an event between calendars remints it, Exchange
    /// does it unprompted. The SIGNATURE stored with each member exists so the
    /// event can be found again; this writes down what was found.
    ///
    /// A repair of Aperio's own bookkeeping, not a change to the group: the
    /// same events mean the same appointment before and after.
    ///
    /// `updated_at` deliberately does NOT move, and nothing is emitted. A heal
    /// is derived from evidence every device has — its own view of the events
    /// — so each repairs itself when it next renders the range, and none of
    /// them has to be told. Broadcasting it was worse than useless twice over:
    /// a silent repair stamped "now" would outrank a DISSOLVE another device
    /// had just made, resurrecting a group the user got rid of; and two
    /// devices whose caches disagree about an id would heal each other back
    /// and forth without end.
    ///
    /// Returns the group afterwards, or `None` when nothing moved — the old
    /// member was already gone (two views healing the same thing at once is
    /// not an error), or the id it would move to is already taken.
    ///
    /// THE TAKEN CASE IS NOT AN ERROR EITHER, and refusing it here is the
    /// point. `event_group_members` carries a UNIQUE index on
    /// `(calendar_id, event_id)` because an event belongs to at most one
    /// group, so an `UPDATE` onto an id another member already holds does not
    /// write a wrong row — it raises a constraint error. That error would then
    /// travel up to a caller that can do nothing with it, and the next render
    /// would try the same doomed write again, for as long as the app is open.
    ///
    /// The case is ordinary rather than exotic: a group can hold both a stale
    /// id and the one it was already healed to, and then the stale row's
    /// signature points at an event the group has under its new name. Leaving
    /// it is right — a member that cannot be resolved is visible and fixable,
    /// which is the same choice ambiguity gets.
    pub fn heal_member(
        &self,
        group_id: &str,
        calendar_id: &str,
        old_event_id: &str,
        new_event_id: &str,
    ) -> Result<Option<EventGroup>, EventGroupsError> {
        if old_event_id == new_event_id {
            return Ok(None);
        }
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        // Any group, not just this one: the index is global, so a member of
        // another group holding that id collides just as hard.
        let taken: bool = tx.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM event_group_members
                  WHERE calendar_id = ? AND event_id = ?
             )",
            params![calendar_id, new_event_id],
            |row| row.get(0),
        )?;
        if taken {
            tx.commit()?;
            return Ok(None);
        }
        let changed = tx.execute(
            "UPDATE event_group_members
                SET event_id = ?
              WHERE group_id = ? AND calendar_id = ? AND event_id = ?",
            params![new_event_id, group_id, calendar_id, old_event_id],
        )?;
        if changed == 0 {
            tx.commit()?;
            return Ok(None);
        }
        // The refusals name the same id the membership did — see
        // `carry_declines`.
        carry_declines(
            &tx,
            (calendar_id, old_event_id),
            (calendar_id, new_event_id),
        )?;
        let group = read_group(&tx, group_id)?;
        tx.commit()?;
        Ok(group)
    }

    /// Take one event out of its group.
    ///
    /// A group of one is not a group, so removing the second-to-last member
    /// dissolves it rather than leaving a single event claiming to be grouped
    /// with nothing. `None` means the event was not grouped in the first place
    /// — nothing happened, and nothing needs to be told to the other devices.
    ///
    /// `removal` decides whether this leaves a refusal behind; see [`Removal`].
    pub fn ungroup(
        &self,
        calendar_id: &str,
        event_id: &str,
        removal: Removal,
    ) -> Result<Option<Ungrouped>, EventGroupsError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        let group_id: Option<String> = tx
            .query_row(
                "SELECT group_id FROM event_group_members
                  WHERE calendar_id = ? AND event_id = ?",
                params![calendar_id, event_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(group_id) = group_id else {
            tx.commit()?;
            return Ok(None);
        };
        // Who it is leaving. Read BEFORE the delete, and — when the user is the
        // one taking it out — written down as what that means: this event and
        // those are not one appointment.
        //
        // It binds the suggestion line too, and that is right rather than a
        // side effect: "I took this out" is the same statement as "no, not the
        // same thing". An explicit Group action is never blocked by it.
        let mut declines = Vec::new();
        if removal == Removal::ByUser {
            let others: Vec<(String, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT calendar_id, event_id FROM event_group_members
                      WHERE group_id = ? AND NOT (calendar_id = ? AND event_id = ?)",
                )?;
                let rows = stmt.query_map(params![group_id, calendar_id, event_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            for (other_cal, other_id) in &others {
                let decline = SuggestionDecline::new(
                    (calendar_id, event_id),
                    (other_cal.as_str(), other_id.as_str()),
                    now.clone(),
                );
                write_decline(&tx, &decline)?;
                declines.push(decline);
            }
        }
        tx.execute(
            "DELETE FROM event_group_members WHERE calendar_id = ? AND event_id = ?",
            params![calendar_id, event_id],
        )?;
        let remaining: i64 = tx.query_row(
            "SELECT COUNT(*) FROM event_group_members WHERE group_id = ?",
            params![group_id],
            |row| row.get(0),
        )?;
        if remaining < 2 {
            tx.execute("DELETE FROM event_groups WHERE id = ?", params![group_id])?;
            mark_dissolved(&tx, &group_id, &now)?;
            tx.commit()?;
            return Ok(Some(Ungrouped::Dissolved { group_id, declines }));
        }
        tx.execute(
            "UPDATE event_groups SET updated_at = ? WHERE id = ?",
            params![now, group_id],
        )?;
        let group = read_group(&tx, &group_id)?.ok_or(EventGroupsError::Vanished)?;
        tx.commit()?;
        Ok(Some(Ungrouped::Remains { group, declines }))
    }

    /// Record that these two events are NOT the same appointment.
    ///
    /// Silences the OFFER, nothing else — grouping them by hand still works
    /// and never consults this. Idempotent: declining twice is one decision,
    /// and the pair is canonicalised so declining "B and A" answers "A and B".
    pub fn decline_suggestion(
        &self,
        first: (&str, &str),
        second: (&str, &str),
    ) -> Result<SuggestionDecline, EventGroupsError> {
        let asked = SuggestionDecline::new(first, second, Utc::now().to_rfc3339());
        let conn = self.db.lock().expect("db mutex poisoned");
        write_decline(&conn, &asked)?;
        // What the ROW says, not what was asked for. The two differ when a
        // clearing was clamped past this device's clock: the merge in
        // `write_decline` cannot lift `declined_at` above it, so the pair stays
        // cleared — and returning the request would have told the caller, and
        // every other device, a refusal that is not in force.
        Ok(read_decline(&conn, &asked)?.unwrap_or(asked))
    }

    /// Every pair the user has said is not one appointment.
    ///
    /// Read whole rather than asked per pair: the set is small (it grows only
    /// when someone says no) and a view checks every candidate pair it has, so
    /// one read beats one query per row.
    pub fn declined_suggestions(&self) -> Result<Vec<SuggestionDecline>, EventGroupsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        read_declines(&conn)
    }

    /// Dissolve a whole group. The events themselves are untouched.
    ///
    /// Every pair in it is written down as declined, for the same reason
    /// [`Self::ungroup`] does it: "these are not one appointment" is what
    /// taking the group apart says, and Stage 4's automatic grouping has to
    /// hear it — otherwise a group built from meeting links comes back on the
    /// next render, every day.
    ///
    /// `None` means there was no such group and nothing happened; `Some` gives
    /// the refusals written, which the caller has to pass on.
    pub fn dissolve(
        &self,
        group_id: &str,
    ) -> Result<Option<Vec<SuggestionDecline>>, EventGroupsError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        // Read before the delete: the members go with the group (ON DELETE
        // CASCADE), so afterwards there is nothing left to say no about.
        let members: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT calendar_id, event_id FROM event_group_members WHERE group_id = ?",
            )?;
            let rows = stmt.query_map(params![group_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let removed = tx.execute("DELETE FROM event_groups WHERE id = ?", params![group_id])?;
        if removed == 0 {
            tx.commit()?;
            return Ok(None);
        }
        let mut declines = Vec::new();
        for (i, (cal_a, id_a)) in members.iter().enumerate() {
            for (cal_b, id_b) in members.iter().skip(i + 1) {
                let decline = SuggestionDecline::new(
                    (cal_a.as_str(), id_a.as_str()),
                    (cal_b.as_str(), id_b.as_str()),
                    now.clone(),
                );
                write_decline(&tx, &decline)?;
                declines.push(decline);
            }
        }
        mark_dissolved(&tx, group_id, &now)?;
        tx.commit()?;
        Ok(Some(declines))
    }

    /// Every membership stored against one calendar, with the group it is in.
    ///
    /// The shape the anchor repair needs, and nothing more:
    /// [`cal_core::plan_repairs`] decides per row, and the group id is carried
    /// alongside because [`Self::heal_member`] is keyed by it.
    fn members_of_calendar(
        &self,
        calendar_id: &str,
    ) -> Result<Vec<(String, cal_core::Anchored)>, EventGroupsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT group_id, event_id, title, starts_at
               FROM event_group_members
              WHERE calendar_id = ?",
        )?;
        let rows = stmt.query_map(params![calendar_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                cal_core::Anchored {
                    event_id: row.get::<_, String>(1)?,
                    calendar_id: calendar_id.to_string(),
                    title: row.get::<_, String>(2)?,
                    starts_at: row.get::<_, String>(3)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

/// Keep the group memberships of one calendar's events anchored, while the
/// events that prove it are in hand.
///
/// The fourth table of this kind, and the last to be repaired here.
/// `event_anchor`'s module doc has named `event_groups` (migration 0035) among
/// them all along, but its repair lived in the frontend — recomputed on every
/// render, in TypeScript, and applied one host round trip per finding. The
/// decision was therefore written twice, and the two spellings had drifted
/// apart.
///
/// Losing a member is the quietest failure of the four: the group still looks
/// authoritative while being one limb short, so the copy that was going to be
/// collapsed away shows up again as a separate appointment, or the carry stops
/// reaching it. `DESIGN-event-groups.md` calls that the worst of the available
/// failures, which is why membership stores a signature at all.
///
/// Silent and local, like the other three. Every device sees the same events
/// and repairs its own copy; broadcasting a repair stamped "now" would outrank
/// a dissolve another device had just made.
pub fn heal_event_group_anchors(
    repo: &EventGroupsRepo<'_>,
    calendar_id: &str,
    events: &[cal_core::Event],
    range: (DateTime<Utc>, DateTime<Utc>),
) {
    let Ok(members) = repo.members_of_calendar(calendar_id) else {
        return;
    };
    if members.is_empty() {
        return;
    }
    // The group id per membership, so a repair can be applied to the row it
    // came from. `(calendar_id, event_id)` is unique across the table, so one
    // entry per event id is enough.
    let group_of: std::collections::HashMap<&str, &str> = members
        .iter()
        .map(|(group_id, row)| (row.event_id.as_str(), group_id.as_str()))
        .collect();
    let anchored: Vec<cal_core::Anchored> = members.iter().map(|(_, row)| row.clone()).collect();

    for repair in cal_core::plan_repairs_with(
        &anchored,
        calendar_id,
        events,
        range,
        &crate::cache::item_key,
    ) {
        match repair {
            // Only the signature. `Repair` also offers to re-anchor a row into
            // the calendar being rendered, and a membership cannot take that:
            // `refresh_signature` writes title and start WHERE the calendar and
            // event already match. Moving a member between calendars is not a
            // repair anyway — it is a different membership, and the UNIQUE
            // index would have to be argued with first.
            cal_core::Repair::Refresh {
                event_id,
                title,
                starts_at,
                ..
            } => {
                if let Err(err) = repo.refresh_signature(calendar_id, &event_id, &title, &starts_at)
                {
                    tracing::warn!(?err, "couldn't refresh an event group's signature");
                }
            }
            cal_core::Repair::Repoint { event_id, to } => {
                let Some(group_id) = group_of.get(event_id.as_str()) else {
                    continue;
                };
                if let Err(err) = repo.heal_member(group_id, calendar_id, &event_id, &to) {
                    tracing::warn!(
                        calendar_id = %calendar_id,
                        ?err,
                        "couldn't repoint an event group member; it stays where it is",
                    );
                }
            }
        }
    }
}

/// The series an event id belongs to: the id itself, or, for an occurrence a
/// provider keeps apart, everything before the override marker.
fn series_id_of(event_id: &str) -> &str {
    event_id
        .split(cal_core::OVERRIDE_ID_MARKER)
        .next()
        .unwrap_or(event_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;

    /// The row a save came back as.
    fn saved_row(id: &str, title: &str, start: &str) -> cal_core::Event {
        live_event(id, "work", title, start.parse().unwrap())
    }

    /// The member the group holds for `event_id` in `work`, with its
    /// signature, and the group's own stamp.
    fn member_row(repo: &EventGroupsRepo<'_>, event_id: &str) -> Option<(String, String, String)> {
        let conn = repo.db.lock().unwrap();
        conn.query_row(
            "SELECT m.title, m.starts_at, g.updated_at
               FROM event_group_members m JOIN event_groups g ON g.id = m.group_id
              WHERE m.calendar_id = 'work' AND m.event_id = ?",
            params![event_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .unwrap()
    }

    /// A save in place that minted a new id (Exchange's ChangeKey) points the
    /// member at it at once, with the saved event's signature (Toni's manual
    /// round, 2026-11-28). A repair, not a change to the group: its stamp
    /// stays, so it cannot outrank another device's dissolve.
    #[test]
    fn a_save_that_mints_a_new_id_keeps_the_member() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "ews:A|ck1"), member("private", "ev-b")])
            .unwrap()
            .group;
        let (_, _, stamp) = member_row(&repo, "ews:A|ck1").unwrap();

        let saved = saved_row("ews:A|ck2", "Renamed", "2026-08-18T09:00:00Z");
        assert!(repo
            .follow_saved_event("work", "ews:A|ck1", None, &saved)
            .unwrap());
        let found = repo
            .for_events(&[("work".into(), "ews:A|ck2".into())])
            .unwrap();
        assert_eq!(found[&("work".into(), "ews:A|ck2".into())], group.id);
        assert!(member_row(&repo, "ews:A|ck1").is_none());
        let (title, starts_at, after) = member_row(&repo, "ews:A|ck2").unwrap();
        assert_eq!(title, "Renamed");
        assert_eq!(
            starts_at.parse::<DateTime<Utc>>().unwrap(),
            saved.start,
            "the signature is the saved event's"
        );
        assert_eq!(after, stamp, "a follow does not stamp the group");
    }

    /// A save of one occurrence that came back under the series' new id moves
    /// the series' member, and keeps its signature: the occurrence's title and
    /// start are not the series'.
    #[test]
    fn an_occurrence_saved_under_a_new_series_id_moves_the_series() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "ews:A|ck1"), member("private", "ev-b")])
            .unwrap();
        let (title, starts_at, _) = member_row(&repo, "ews:A|ck1").unwrap();
        let marker = cal_core::OVERRIDE_ID_MARKER;
        let saved = saved_row(
            &format!("ews:A|ck2{marker}2026-08-17T08:00:00+00:00"),
            "Just this one",
            "2026-08-17T10:00:00Z",
        );
        assert!(repo
            .follow_saved_event(
                "work",
                &format!("ews:A|ck1{marker}2026-08-17T08:00:00+00:00"),
                None,
                &saved,
            )
            .unwrap());
        assert_eq!(member_row(&repo, "ews:A|ck2").unwrap().0, title);
        assert_eq!(member_row(&repo, "ews:A|ck2").unwrap().1, starts_at);
    }

    /// An occurrence Exchange detached into an event of its own is a new
    /// appointment: the series keeps its membership.
    #[test]
    fn a_detached_occurrence_leaves_the_series_in_its_group() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "M:A|ck1"), member("private", "ev-b")])
            .unwrap();
        let marker = cal_core::OVERRIDE_ID_MARKER;
        let detached = saved_row("S:B|ck1", "Moved one", "2026-08-18T09:00:00Z");
        assert!(!repo
            .follow_saved_event(
                "work",
                &format!("M:A|ck1{marker}2026-08-17T08:00:00+00:00"),
                None,
                &detached,
            )
            .unwrap());
        assert!(member_row(&repo, "M:A|ck1").is_some());
        assert!(member_row(&repo, "S:B|ck1").is_none());
    }

    /// A save that kept its id, of an event in no group, or onto an id that is
    /// already a member, changes nothing.
    #[test]
    fn a_save_that_keeps_its_id_changes_nothing() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap();
        repo.group(&[member("work", "ev-c|ck2"), member("private", "ev-d")])
            .unwrap();
        let start = "2026-08-18T09:00:00Z";
        assert!(!repo
            .follow_saved_event("work", "ev-a", None, &saved_row("ev-a", "A", start))
            .unwrap());
        assert!(!repo
            .follow_saved_event(
                "work",
                "ungrouped|ck1",
                None,
                &saved_row("ungrouped|ck2", "U", start)
            )
            .unwrap());
        assert!(!repo
            .follow_saved_event("work", "ev-a", None, &saved_row("ev-c|ck2", "C", start))
            .unwrap());
        assert!(member_row(&repo, "ev-a").is_some());
    }

    /// An editor opened before a refresh re-minted the id sends the old one;
    /// the member stands on the id the cache held, and follows from there.
    #[test]
    fn a_member_on_the_id_the_cache_held_follows_too() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "M:A|ck1b"), member("private", "ev-b")])
            .unwrap();
        let saved = saved_row("M:A|ck2", "Weekly", "2026-08-18T09:00:00Z");
        assert!(repo
            .follow_saved_event("work", "M:A|ck1", Some("M:A|ck1b"), &saved)
            .unwrap());
        assert!(member_row(&repo, "M:A|ck1b").is_none());
        assert!(member_row(&repo, "M:A|ck2").is_some());
    }

    fn fresh() -> (tempfile::TempDir, DbHandle) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = DbHandle::open(dir.path().join("test.sqlite")).expect("open");
        (dir, db)
    }

    fn member(calendar: &str, event: &str) -> NewMember {
        NewMember {
            calendar_id: calendar.into(),
            event_id: event.into(),
            title: "Wochenplanung".into(),
            starts_at: "2026-08-10T08:00:00Z".into(),
        }
    }

    /// The instant every `member` above records, as the type the events carry.
    fn signature_start() -> DateTime<Utc> {
        "2026-08-10T08:00:00Z".parse().expect("a fixed instant")
    }

    fn live_event(
        id: &str,
        calendar_id: &str,
        title: &str,
        start: DateTime<Utc>,
    ) -> cal_core::Event {
        cal_core::Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: id.into(),
            calendar_id: calendar_id.into(),
            title: title.into(),
            description: None,
            location: None,
            start,
            end: start + chrono::Duration::hours(1),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: start,
            updated_at: start,
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    fn day_around(start: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
        (
            start - chrono::Duration::hours(12),
            start + chrono::Duration::hours(12),
        )
    }

    #[test]
    fn two_events_become_one_group() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);

        let group = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap()
            .group;
        assert_eq!(group.members.len(), 2);

        let found = repo
            .for_events(&[
                ("work".into(), "ev-a".into()),
                ("private".into(), "ev-b".into()),
                ("work".into(), "unrelated".into()),
            ])
            .unwrap();
        assert_eq!(found.len(), 2, "the ungrouped event must not appear");
        assert_eq!(found[&("work".into(), "ev-a".into())], group.id);
    }

    #[test]
    fn a_third_event_joins_the_group_the_others_are_in() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let first = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap()
            .group;

        // "and this one too" — named alongside a member already in the group.
        let joined = repo
            .group(&[member("work", "ev-a"), member("colleague", "ev-c")])
            .unwrap()
            .group;
        assert_eq!(joined.id, first.id, "a second group would split the truth");
        assert_eq!(joined.members.len(), 3);
    }

    #[test]
    fn a_view_gets_whole_groups_including_members_it_cannot_see() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[
            member("work", "ev-a"),
            member("private", "ev-b"),
            member("colleague", "ev-c"),
        ])
        .unwrap();
        repo.group(&[member("work", "ev-x"), member("private", "ev-y")])
            .unwrap();

        // The view holds one event of each group and nothing else.
        let groups = repo
            .groups_for_events(&[
                ("work".into(), "ev-a".into()),
                ("private".into(), "ev-y".into()),
                ("work".into(), "ungrouped".into()),
            ])
            .unwrap();
        assert_eq!(groups.len(), 2, "each group once, the loner not at all");
        let three = groups.iter().find(|g| g.members.len() == 3).unwrap();
        assert!(
            three.members.iter().any(|m| m.event_id == "ev-c"),
            "a member outside the range still belongs to the group",
        );
    }

    #[test]
    fn merging_two_existing_groups_is_refused_rather_than_guessed() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap();
        repo.group(&[member("colleague", "ev-c"), member("other", "ev-d")])
            .unwrap();

        let err = repo
            .group(&[member("work", "ev-a"), member("colleague", "ev-c")])
            .unwrap_err();
        assert!(matches!(err, EventGroupsError::ConflictingGroups));
    }

    #[test]
    fn a_member_can_be_pointed_at_the_id_its_event_carries_now() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "old-a"), member("private", "ev-b")])
            .unwrap()
            .group;

        let healed = repo
            .heal_member(&group.id, "work", "old-a", "new-a")
            .unwrap()
            .expect("the group stands");
        assert!(healed.members.iter().any(|m| m.event_id == "new-a"));
        assert!(!healed.members.iter().any(|m| m.event_id == "old-a"));
        assert_eq!(
            healed.members.len(),
            2,
            "healing is not a membership change"
        );

        // Two views healing the same thing at once is not an error.
        assert_eq!(
            repo.heal_member(&group.id, "work", "old-a", "new-a")
                .unwrap(),
            None,
        );
    }

    /// A member whose Exchange item came back under a new id AND a new name
    /// follows its item, which its signature alone could not: another device
    /// saved it renamed, or Outlook did (TODO A9, 2026-11-28).
    #[test]
    fn a_member_follows_its_item_when_the_same_change_renamed_it() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "M:A|ck1"), member("private", "ev-b")])
            .unwrap()
            .group;
        let moved = signature_start() + chrono::Duration::days(2);
        heal_event_group_anchors(
            &repo,
            "work",
            &[live_event("M:A|ck2", "work", "Renamed elsewhere", moved)],
            day_around(moved),
        );
        let after = repo.get(&group.id).unwrap().expect("the group stands");
        assert!(after.members.iter().any(|m| m.event_id == "M:A|ck2"));
        assert!(!after.members.iter().any(|m| m.event_id == "M:A|ck1"));
    }

    /// The whole repair, as the host runs it: a member whose id the provider
    /// reminted is found again by its signature, while the events that prove
    /// it are in hand.
    ///
    /// This is what used to be recomputed in the frontend on every render.
    #[test]
    fn a_member_whose_id_was_reminted_is_repaired_where_the_events_are() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "old-a"), member("private", "ev-b")])
            .unwrap()
            .group;

        let start = signature_start();
        // The work calendar's copy answers to a new id now; the private one is
        // untouched and is not even in this batch.
        heal_event_group_anchors(
            &repo,
            "work",
            &[live_event("new-a", "work", "  wochenplanung ", start)],
            day_around(start),
        );

        let after = repo.get(&group.id).unwrap().expect("the group stands");
        assert!(
            after.members.iter().any(|m| m.event_id == "new-a"),
            "the member follows its event's new id",
        );
        assert!(!after.members.iter().any(|m| m.event_id == "old-a"));
        assert!(
            after.members.iter().any(|m| m.event_id == "ev-b"),
            "a member of another calendar is not in this batch and is not touched",
        );
        assert_eq!(
            after.members.len(),
            2,
            "a repair is not a membership change"
        );
    }

    /// Ambiguity repairs nothing here either. Two events of one name at one
    /// time leave the member where it is — unresolved is visible and fixable,
    /// attached to the wrong appointment is neither.
    #[test]
    fn two_events_of_one_name_leave_the_member_alone() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "old-a"), member("private", "ev-b")])
            .unwrap()
            .group;

        let start = signature_start();
        heal_event_group_anchors(
            &repo,
            "work",
            &[
                live_event("candidate-1", "work", "Wochenplanung", start),
                live_event("candidate-2", "work", "Wochenplanung", start),
            ],
            day_around(start),
        );

        let after = repo.get(&group.id).unwrap().unwrap();
        assert!(after.members.iter().any(|m| m.event_id == "old-a"));
    }

    /// An id another member already holds is refused, not attempted.
    ///
    /// `event_group_members` has a UNIQUE index on `(calendar_id, event_id)`,
    /// so the `UPDATE` would raise a constraint error rather than write a
    /// wrong row — and the caller can do nothing with that error, so the next
    /// render would try the same doomed write again. Leaving the member alone
    /// is the same choice ambiguity gets: unresolved is visible and fixable,
    /// wrong is neither.
    #[test]
    fn healing_onto_an_id_that_is_taken_changes_nothing() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        // The group holds a stale id AND the one it would be healed to.
        let group = repo
            .group(&[member("work", "stale"), member("work", "current")])
            .unwrap()
            .group;

        assert_eq!(
            repo.heal_member(&group.id, "work", "stale", "current")
                .unwrap(),
            None,
            "the id is taken; nothing moves",
        );
        let after = repo.get(&group.id).unwrap().expect("the group stands");
        assert_eq!(after.members.len(), 2);
        assert!(after.members.iter().any(|m| m.event_id == "stale"));

        // Taken by ANOTHER group counts too — the index is table-wide.
        let other = repo
            .group(&[member("work", "far-a"), member("private", "far-b")])
            .unwrap()
            .group;
        assert_eq!(
            repo.heal_member(&group.id, "work", "stale", "far-a")
                .unwrap(),
            None,
            "another group holds it; still nothing moves",
        );
        assert_eq!(repo.get(&other.id).unwrap().unwrap().members.len(), 2);
    }

    #[test]
    fn a_group_of_one_dissolves_itself() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap()
            .group;

        // Removing one of two leaves a single event that would otherwise claim
        // to be grouped with nothing.
        let Some(Ungrouped::Dissolved { group_id, declines }) =
            repo.ungroup("work", "ev-a", Removal::ByUser).unwrap()
        else {
            panic!("one member left, so the group goes");
        };
        assert_eq!(group_id, group.id);
        assert_eq!(declines.len(), 1, "the pair it was in is now refused");
        assert_eq!(repo.get(&group.id).unwrap(), None);
        assert!(repo
            .for_events(&[("private".into(), "ev-b".into())])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn removing_one_of_three_keeps_the_rest() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[
            member("work", "ev-a"),
            member("private", "ev-b"),
            member("colleague", "ev-c"),
        ])
        .unwrap();

        let Some(Ungrouped::Remains {
            group: left,
            declines,
        }) = repo.ungroup("colleague", "ev-c", Removal::ByUser).unwrap()
        else {
            panic!("two members left, so the group stands");
        };
        assert_eq!(left.members.len(), 2);
        // One refusal per member it left, and none between the two that stay.
        assert_eq!(declines.len(), 2);
    }

    #[test]
    fn taking_a_group_apart_says_these_are_not_the_same_appointment() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let group = repo
            .group(&[
                member("work", "ev-a"),
                member("private", "ev-b"),
                member("colleague", "ev-c"),
            ])
            .unwrap()
            .group;

        let declines = repo.dissolve(&group.id).unwrap().expect("it was there");
        // Every pair, not just the ones somebody looked at: after this the
        // group is gone, and each of the three could otherwise be offered
        // against each of the others again.
        assert_eq!(declines.len(), 3);
        assert_eq!(repo.declined_suggestions().unwrap().len(), 3);

        // And a second dissolve of the same id is not an event.
        assert_eq!(repo.dissolve(&group.id).unwrap(), None);
    }

    /// The series carry takes a copy out of the head group and puts it straight
    /// back into the new one. Recorded as a refusal, that would bind a pair
    /// nobody ruled on — and the very next step groups them, so the database
    /// would claim both things at once.
    #[test]
    fn regrouping_a_copy_is_not_a_refusal() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[
            member("work", "series"),
            member("private", "copy"),
            member("colleague", "other"),
        ])
        .unwrap();

        let Some(Ungrouped::Remains { declines, .. }) = repo
            .ungroup("private", "copy", Removal::Bookkeeping)
            .unwrap()
        else {
            panic!("two members left, so the group stands");
        };
        assert!(declines.is_empty());
        assert!(repo.declined_suggestions().unwrap().is_empty());

        // …and the copy can be grouped again straight away, which is what the
        // carry does two steps later.
        repo.group(&[member("private", "copy"), member("work", "series")])
            .expect("regrouping is not blocked");
    }

    #[test]
    fn a_deleted_event_has_not_refused_anything() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[
            member("work", "ev-a"),
            member("private", "ev-b"),
            member("colleague", "ev-c"),
        ])
        .unwrap();

        // The event is gone; its membership is bookkeeping, not a statement.
        // A refusal here would outlive the event and quietly bind an id the
        // provider may hand out again.
        let Some(Ungrouped::Remains { declines, .. }) = repo
            .ungroup("colleague", "ev-c", Removal::Bookkeeping)
            .unwrap()
        else {
            panic!("two members left, so the group stands");
        };
        assert!(declines.is_empty());
        assert!(repo.declined_suggestions().unwrap().is_empty());
    }

    #[test]
    fn grouping_by_hand_takes_the_refusal_back() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.decline_suggestion(("work", "ev-a"), ("private", "ev-b"))
            .unwrap();
        assert_eq!(repo.declined_suggestions().unwrap().len(), 1);

        // The opposite statement, and the newer one.
        let grouped = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap();
        assert_eq!(grouped.cleared.len(), 1, "the caller has to pass it on");
        assert!(
            repo.declined_suggestions().unwrap().is_empty(),
            "a pair that is grouped is not a pair that is refused",
        );

        // And refusing again wins again — the later statement, either way.
        repo.ungroup("private", "ev-b", Removal::ByUser).unwrap();
        assert_eq!(repo.declined_suggestions().unwrap().len(), 1);
    }

    #[test]
    fn a_refusal_follows_an_id_the_provider_reminted() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        // The pair is refused, and SEPARATELY there is a group holding the
        // event under its old id — which is what gives `heal_member` something
        // to repair.
        repo.decline_suggestion(("private", "old-b"), ("acc::meetings", "vc::1"))
            .unwrap();
        let group = repo
            .group(&[member("private", "old-b"), member("work", "ev-a")])
            .unwrap()
            .group;

        repo.heal_member(&group.id, "private", "old-b", "new-b")
            .unwrap()
            .expect("healed");

        let declines = repo.declined_suggestions().unwrap();
        assert_eq!(declines.len(), 1, "still exactly one refusal");
        let d = &declines[0];
        let names = [
            (d.calendar_a.as_str(), d.event_a.as_str()),
            (d.calendar_b.as_str(), d.event_b.as_str()),
        ];
        assert!(
            names.contains(&("private", "new-b")),
            "the refusal moved with the event: {names:?}",
        );
        assert!(names.contains(&("acc::meetings", "vc::1")));
    }

    #[test]
    fn grouping_clears_only_the_pairs_it_names() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap();
        repo.ungroup("private", "ev-b", Removal::ByUser).unwrap();
        assert_eq!(repo.declined_suggestions().unwrap().len(), 1);

        // A different gesture entirely: "and this one too", naming the other
        // two. The refusal between a and b was nobody's subject here.
        repo.group(&[member("work", "ev-a"), member("colleague", "ev-c")])
            .unwrap();
        assert_eq!(
            repo.declined_suggestions().unwrap().len(),
            1,
            "a refusal is only taken back by a statement about that pair",
        );
    }

    /// The later statement wins, and saying no again works.
    #[test]
    fn a_refusal_after_a_clearing_counts_again() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        repo.decline_suggestion(("work", "ev-a"), ("private", "ev-b"))
            .unwrap();
        repo.group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap();
        assert!(repo.declined_suggestions().unwrap().is_empty());

        repo.ungroup("private", "ev-b", Removal::ByUser).unwrap();
        let said = repo.declined_suggestions().unwrap();
        assert_eq!(said.len(), 1, "the refusal is in force again");
        assert!(said[0].is_declined());
    }

    #[test]
    fn one_event_is_not_a_group() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let err = repo.group(&[member("work", "ev-a")]).unwrap_err();
        assert!(matches!(err, EventGroupsError::TooFewMembers));
    }

    #[test]
    fn grouping_the_same_pair_twice_changes_nothing() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = EventGroupsRepo::new(&shared);
        let first = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap()
            .group;
        let again = repo
            .group(&[member("work", "ev-a"), member("private", "ev-b")])
            .unwrap()
            .group;
        assert_eq!(again.id, first.id);
        assert_eq!(again.members.len(), 2);
    }
}

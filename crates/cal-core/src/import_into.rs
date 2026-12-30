//! Events from a file on their way into a calendar (DESIGN-file-import.md, I3-I6): what each
//! becomes there, what is asked before, and what is said of it.

use std::borrow::Borrow;
use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::attendee::normalize_address;
use crate::event_zone_form::{zones_into_calendar, EventZoneOpened, SavedZones, ZoneSaveRefusal};
use crate::failure_words::{or_later, write_failure_reason, Failure};
use crate::file_import::{named, ImportedEvent};
use crate::message::{key, Message, Sentence, Slot};
use crate::new_event::nothing_yet;
use crate::question::{Agree, Ahead, Question};
use crate::save_question::{Held, ImportedAs};
use crate::written_anew::{reminder_reasons, reminders_lost, Target};
use crate::zone_list::zone_city;
use crate::{Event, InvitationImport, NewEvent};

/// An event from a file, as it goes into the calendar chosen for it.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FromFile {
    pub event: ImportedEvent,
    pub into: ImportedAs,
    pub held: Held,
}

/// What an event from a file becomes in a calendar.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GoesInto {
    pub into: ImportedAs,
    pub held: Held,
    /// What there is to know of it beside its name.
    pub notes: Vec<Message>,
    /// The same while it is chosen.
    pub notes_chosen: Vec<Message>,
    /// Why the calendar cannot take it, so that it cannot be chosen.
    pub refused: Option<Message>,
    /// Somebody else's invitation, which the calendar keeps as theirs.
    pub kept: Option<Message>,
}

/// What the events of a file become in a calendar.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FileIntoCalendar {
    /// One for each of the events.
    pub rows: Vec<GoesInto>,
    /// What stands beside the calendar, one below the other.
    pub notes: Vec<Message>,
    /// What there is to say once the calendar is chosen.
    pub said: Message,
}

/// A calendar the events of a file go into.
#[derive(Clone, Copy, Debug)]
pub struct IntoWhich<'a> {
    pub target: &'a Target,
    pub invitations: InvitationImport,
    /// The address of its account, where it has one.
    pub own: Option<&'a str>,
}

/// What a calendar has already.
#[derive(Clone, Copy, Debug)]
pub enum Holds<'a> {
    /// It keeps no UID of a file, so nobody can tell.
    Unknowable,
    /// It could not be asked: these it has, as far as anybody knows.
    AtLeast(&'a [Event]),
    These(&'a [Event]),
}

/// The time to ask a calendar for, to find what it has of `events`. A minute wider on either
/// side, so that one that takes no time is found.
pub fn time_of(events: &[ImportedEvent]) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let first = events.iter().map(|event| event.start).min()?;
    let last = events.iter().map(|event| event.end).max()?;
    let wider = Duration::minutes(1);
    Some((
        first.checked_sub_signed(wider).unwrap_or(first),
        last.checked_add_signed(wider).unwrap_or(last),
    ))
}

/// What tells whether a calendar has `event` already.
pub fn uid_of(event: &ImportedEvent) -> Option<&str> {
    let uid = event.uid.as_deref()?.trim();
    (!uid.is_empty()).then_some(uid)
}

/// Who organizes `event`, where the file names somebody.
pub fn organizer_of(event: &ImportedEvent) -> Option<&str> {
    let organizer = event.organizer.as_deref()?.trim();
    (!organizer.is_empty()).then_some(organizer)
}

impl IntoWhich<'_> {
    /// Nobody else's, or how the calendar takes the meeting of somebody else (I6). An alias
    /// nobody knows of reads as somebody else; the adapter looks again as it writes.
    fn takes(&self, event: &ImportedEvent) -> ImportedAs {
        let own = self.own.map(normalize_address);
        let is_theirs = organizer_of(event)
            .is_some_and(|it| own.is_none_or(|own| own != normalize_address(it)));
        match (is_theirs, self.invitations) {
            (false, _) => ImportedAs::New,
            (true, InvitationImport::NotKept) => ImportedAs::SetAside,
            (true, _) => ImportedAs::Invitation,
        }
    }

    fn goes(&self, event: &ImportedEvent, held: Held) -> GoesInto {
        let calendar = self.target.name.as_str();
        let into = self.takes(event);
        let refusal = zones_there(event, self.target).err();
        let notes = |there: &str| -> Vec<Message> {
            let there = (held == Held::Yes).then(|| of(there).with("calendar", calendar));
            let sentences = there.into_iter().chain(refusal.as_ref().map(why_short));
            sentences.map(Message::from).collect()
        };
        // One it cannot take is no copy either.
        let chosen = match refusal {
            Some(_) => "held.row",
            None => "held.rowCopy",
        };
        let (notes, notes_chosen) = (notes("held.row"), notes(chosen));
        let kept = (into == ImportedAs::Invitation).then(|| {
            let kept = of(match self.invitations {
                InvitationImport::KeptTentative => "invitation.keptTentative",
                _ => "invitation.kept",
            });
            let organizer = organizer_of(event).unwrap_or_default();
            kept.with("organizer", organizer).into()
        });
        let refused = refusal
            .as_ref()
            .map(|refusal| zones_words("zone.some", calendar, &[(named(event), refusal)]).into());
        GoesInto {
            into,
            held,
            notes,
            notes_chosen,
            refused,
            kept,
        }
    }
}

/// What `events` become in `calendar`, and what there is to say of that.
pub fn look_into(
    events: &[ImportedEvent],
    calendar: &IntoWhich<'_>,
    holds: Holds<'_>,
) -> FileIntoCalendar {
    let there: HashSet<&str> = match holds {
        Holds::These(rows) | Holds::AtLeast(rows) => rows
            .iter()
            .filter_map(|row| row.ical_uid.as_deref())
            .map(str::trim)
            .collect(),
        Holds::Unknowable => HashSet::new(),
    };
    // One without a UID nobody finds again: nothing says that it is the same.
    let held = |event: &ImportedEvent| match (uid_of(event), holds) {
        (None, _) => Held::No,
        (Some(uid), _) if there.contains(uid) => Held::Yes,
        (_, Holds::Unknowable) => Held::Unknowable,
        (_, Holds::AtLeast(_)) => Held::Failed,
        (_, Holds::These(_)) => Held::No,
    };
    let rows: Vec<_> = events
        .iter()
        .map(|event| calendar.goes(event, held(event)))
        .collect();
    let name = calendar.target.name.as_str();
    let zones = {
        let refused = refused_of(events, calendar.target);
        (!refused.is_empty()).then(|| zones_words("zone.some", name, &refused).into())
    };
    let has_uid = events.iter().any(|event| uid_of(event).is_some());
    let there = has_uid.then(|| held_words(events, &rows, name));
    let is_there = there.is_some() && rows.iter().any(|row| row.held != Held::No);
    let invited = rows.iter().any(|row| row.into == ImportedAs::Invitation);
    let invited: Option<Message> = invited.then(|| {
        let kept = of(match calendar.invitations {
            InvitationImport::KeptTentative => "invitation.listKeptTentative",
            _ => "invitation.listKept",
        });
        kept.with("calendar", name).into()
    });
    let told = [
        zones.clone(),
        there.clone().filter(|_| is_there),
        invited.clone(),
    ];
    FileIntoCalendar {
        rows,
        notes: [there, zones, invited].into_iter().flatten().collect(),
        said: told
            .into_iter()
            .flatten()
            .fold(Message::default(), Message::then),
    }
}

/// What the calendar has already, each by its title. One it cannot take is no copy either.
fn held_words(events: &[ImportedEvent], rows: &[GoesInto], calendar: &str) -> Message {
    let is = |held| rows.iter().any(|row| row.held == held);
    let there = |word: &str| of(word).with("calendar", calendar);
    if is(Held::Unknowable) {
        return there("held.unknowable").into();
    }
    let titles = |is_refused: bool| {
        let rows = events.iter().zip(rows);
        let some = rows.filter(|(_, row)| row.held == Held::Yes);
        let some = some.filter(|(_, row)| row.refused.is_some() == is_refused);
        some.map(|(event, _)| named(event)).collect::<Vec<_>>()
    };
    let (free, stuck) = (titles(false), titles(true));
    let said: Message = match (free.is_empty(), stuck.is_empty()) {
        (true, true) => {
            let is_all = !is(Held::Failed);
            return there(if is_all {
                "held.none"
            } else {
                "held.checkFailed"
            })
            .into();
        }
        (true, false) => there("held.someRefused").with("titles", all(stuck)).into(),
        (false, true) => there("held.some").with("titles", all(free)).into(),
        (false, false) => {
            let said: Message = there("held.some").with("titles", all(free)).into();
            said.then(of("held.alsoRefused").with("titles", all(stuck)))
        }
    };
    match is(Held::Failed) {
        true => said.then(of("held.restUnchecked")),
        false => said,
    }
}

fn of(word: &str) -> Sentence {
    key(format!("fileImport.{word}"))
}

/// Each by its title, never a count.
fn all(titles: Vec<Slot>) -> Slot {
    titles
        .into_iter()
        .map(|title| of("list.quoted").with("title", title).into())
        .collect::<Vec<Slot>>()
        .into()
}

fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The zones of the start and the end that `event` has in `calendar`, or why that cannot take
/// them (K3).
fn zones_there(event: &ImportedEvent, calendar: &Target) -> Result<Zones, ZoneSaveRefusal> {
    let row = EventZoneOpened::from(event);
    match zones_into_calendar(&row, Some(&calendar.zones)) {
        Some(SavedZones {
            refusal: Some(refusal),
            ..
        }) => Err(refusal),
        Some(SavedZones { tzid, end_tzid, .. }) => Ok((tzid, end_tzid)),
        None => Ok((row.tzid, row.end_tzid)),
    }
}

type Zones = (Option<String>, Option<String>);

fn refused_of<'a>(
    events: impl IntoIterator<Item = &'a ImportedEvent>,
    calendar: &Target,
) -> Vec<(Slot, ZoneSaveRefusal)> {
    let events = events.into_iter();
    events
        .filter_map(|event| {
            let refusal = zones_there(event, calendar).err()?;
            Some((named(event), refusal))
        })
        .collect()
}

/// Beside the event itself. Nobody edited its zones, so it is only ever one of these two.
fn why_short(refusal: &ZoneSaveRefusal) -> Sentence {
    let into = |word: &str| key(format!("dialogs.zoneIntoCalendar.import.{word}"));
    match refusal {
        ZoneSaveRefusal::NotStorable { zone, .. } | ZoneSaveRefusal::Unusable { zone } => {
            into("notStorable").with("clock", zone_city(zone))
        }
        ZoneSaveRefusal::EndZone | ZoneSaveRefusal::KeepsZone { .. } => into("endZone"),
    }
}

/// Which of them `calendar` cannot take, why, and what helps.
fn zones_words<R: Borrow<ZoneSaveRefusal>>(
    word: &str,
    calendar: &str,
    refused: &[(Slot, R)],
) -> Sentence {
    let titles = refused.iter().map(|(title, refusal)| {
        let said = match refusal.borrow() {
            ZoneSaveRefusal::NotStorable { zone, .. } | ZoneSaveRefusal::Unusable { zone } => {
                of("zone.rowNotStorable").with("clock", zone_city(zone))
            }
            _ => of("zone.rowEndZone"),
        };
        Slot::from(said.with("title", title.clone()))
    });
    of(word)
        .with("count", counted(refused.len()))
        .with("calendar", calendar)
        .with("titles", titles.collect::<Vec<_>>())
}

impl FromFile {
    /// It as a new event of `calendar`, or why that cannot take it.
    pub fn as_new(&self, calendar: &Target) -> Result<NewEvent, ZoneSaveRefusal> {
        let from = &self.event;
        let (tzid, end_tzid) = zones_there(from, calendar)?;
        let mut event = NewEvent {
            title: from.title.clone(),
            description: from.description.clone(),
            location: from.location.clone(),
            end: from.end,
            all_day: from.all_day,
            recurrence: from.recurrence.clone(),
            tzid,
            end_tzid,
            reminders: from.reminders.clone(),
            attendees: from.attendees.clone(),
            ..nothing_yet(from.start)
        };
        if self.into == ImportedAs::SetAside {
            event.attendees.clear();
        }
        self.settle(&mut event);
        Ok(event)
    }

    /// Give `event`, made of it, the people and the UID it has there.
    pub fn settle(&self, event: &mut NewEvent) {
        let from = &self.event;
        if self.is_theirs() {
            event.attendees.clone_from(&from.attendees);
            event.organized_elsewhere = true;
            event.keeps_invitation = true;
        }
        // Your own meeting names you, so that you are none of its guests (72a).
        if self.into != ImportedAs::SetAside {
            event.organizer.clone_from(&from.organizer);
        }
        // One the calendar has already is a copy, under a UID of its own (I4).
        if self.held != Held::Yes {
            event.uid_to_keep.clone_from(&from.uid);
        }
    }

    pub fn is_theirs(&self) -> bool {
        self.into == ImportedAs::Invitation
    }
}

/// The one question before `events` go into `calendar`, with all its reasons; `None` where
/// nobody would be surprised (Toni, 2026-11-30).
pub fn ask_import(events: &[&FromFile], calendar: &Target, then: Ahead) -> Option<Question> {
    let name = calendar.name.as_str();
    let mut reasons = Vec::new();
    let mut name_those = |word: &str, is: &dyn Fn(&FromFile) -> bool| {
        let some = events.iter().filter(|it| is(it));
        let titles: Vec<_> = some.map(|it| named(&it.event)).collect();
        if !titles.is_empty() {
            let said = of(word).with("count", counted(titles.len()));
            reasons.push(said.with("titles", all(titles)).with("calendar", name));
        }
    };
    name_those("confirm.setAside", &|it| it.into == ImportedAs::SetAside);
    name_those("confirm.copies", &|it| it.held == Held::Yes);
    // Somebody else's meeting keeps its UID, so its calendar refuses a second one itself.
    let may_be_there = |held| events.iter().any(|it| it.held == held && !it.is_theirs());
    if may_be_there(Held::Unknowable) {
        reasons.push(of("held.unknowable").with("calendar", name));
        reasons.push(of("confirm.doubled"));
    }
    if may_be_there(Held::Failed) {
        // Some are known to be there: that is said of the others alone.
        reasons.push(match events.iter().any(|it| it.held == Held::Yes) {
            true => of("held.restUnchecked"),
            false => of("held.checkFailed").with("calendar", name),
        });
        reasons.push(of("confirm.mayDouble"));
    }
    let reminders = events.iter().map(|it| it.event.reminders.as_slice());
    reasons.extend(reminder_reasons(
        reminders_lost(reminders, calendar.reminders),
        name,
    ));
    if reasons.is_empty() {
        return None;
    }
    let title = of("confirm.titleList").with("count", counted(events.len()));
    let yes = Agree {
        label: of("confirm.yesList"),
        destructive: false,
    };
    let text = Message(reasons).then(of("confirm.askList"));
    Some(Question::to_agree(IMPORT, title, text, yes, then))
}

/// The name of the question.
pub const IMPORT: &str = "import";

/// What became of an event that was to go into a calendar.
#[derive(Clone, Debug, PartialEq)]
pub enum Arrived {
    Whole,
    /// It may stand there, but not as it should (277).
    InPart(Failure),
    Not(Failure),
    /// The calendar cannot take it.
    Refused(ZoneSaveRefusal),
}

/// What became of the events of a file that were to go into `calendar`, each by its title.
pub fn arrived_words(calendar: &str, came: &[(Slot, Arrived)]) -> Message {
    let with_reason = |pick: &dyn Fn(&Arrived) -> Option<&Failure>| {
        let some = came.iter().filter_map(|(title, it)| {
            let reason = write_failure_reason(pick(it)?);
            let said = of("list.failedTitle").with("title", title.clone());
            Some(Slot::from(said.with("reason", reason)))
        });
        some.collect::<Vec<_>>()
    };
    let failed = with_reason(&|it| match it {
        Arrived::Not(failure) => Some(failure),
        _ => None,
    });
    let in_part = with_reason(&|it| match it {
        Arrived::InPart(failure) => Some(failure),
        _ => None,
    });
    let refused = came.iter().filter_map(|(title, it)| match it {
        Arrived::Refused(refusal) => Some((title.clone(), refusal)),
        _ => None,
    });
    let refused: Vec<_> = refused.collect();
    let count = counted(came.len() - refused.len());
    let done = came.iter().filter(|(_, it)| *it == Arrived::Whole).count();
    let into = |word: &str| of(word).with("calendar", calendar);
    let counts = |word: &str| into(word).with("done", counted(done)).with("count", count);
    let mut said: Message = match (failed.is_empty(), in_part.is_empty()) {
        (true, true) => into("list.done").with("count", counted(done)).into(),
        (true, false) => counts("list.whole").into(),
        (false, _) => counts("list.partly").with("titles", failed).into(),
    };
    if !in_part.is_empty() {
        let standing = of("list.standing").with("count", counted(in_part.len()));
        said = said.then(standing.with("titles", in_part));
    }
    // Where one of them met a busy provider.
    let mut later = came.iter().filter_map(|(_, it)| match it {
        Arrived::Not(failure) => Some(or_later(said.clone(), failure)),
        _ => None,
    });
    if let Some(later) = later.find(|later| *later != said) {
        said = later;
    }
    if !refused.is_empty() {
        said = said.then(zones_words("zone.notImported", calendar, &refused));
    }
    said
}

/// Nothing was chosen that `calendar` can take. `events` are those that were chosen all the
/// same.
pub fn none_chosen_words<'a>(
    events: impl IntoIterator<Item = &'a ImportedEvent>,
    calendar: &Target,
) -> Message {
    let refused = refused_of(events, calendar);
    let said: Message = of("list.noneChosen").into();
    match refused.is_empty() {
        true => said,
        false => said.then(zones_words("zone.some", &calendar.name, &refused)),
    }
}

#[cfg(test)]
#[path = "import_into_tests.rs"]
mod tests;

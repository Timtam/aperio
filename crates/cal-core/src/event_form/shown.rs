//! What a form shows beside the values it holds.

use super::repeats::ShownRepeat;
use super::words::{end_zone_refused, not_storable, title, zone_text};
use super::zones::view_of;
use super::*;
use crate::attendee_notice::invitation_locked;
use crate::event_edit::is_override;
use crate::event_repeat::EventRepeatShown;
use crate::event_zone_form::{EdgeClock, EdgePlacement, EventZoneView, ReadOnlyReason};
use crate::expansion::Series;
use crate::message::Sentence;
use crate::row_offers::sends_by_file;
use crate::series_master_id;
use crate::series_times::EventTimes;
use crate::zone_list::zone_city;
use crate::zone_picker::ZonesAsked;

/// What an editor shows of its form.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventFormShown {
    /// What the editor is called.
    pub title: Sentence,
    /// Why the fields can only be read.
    pub hint: Option<Sentence>,
    /// What the event says can only be read.
    pub is_to_read: bool,
    /// It cannot go to another calendar either.
    pub is_calendar_to_read: bool,
    /// Its calendar takes no change at all: the event cannot be deleted or answered, and a
    /// reminder that is added is Aperio's own.
    pub is_view_only: bool,
    pub calendars: Vec<CalendarOffered>,
    pub start: EdgeShown,
    pub end: EdgeShown,
    /// What is to say of both times: how they read on this device, and what their zones run
    /// into.
    pub times_notes: Vec<LabelledNote>,
    /// Its calendar cannot store the zone of this device. Another one can be chosen for the
    /// start.
    pub is_zone_refused: bool,
    /// Who can invite the guests, where that is a choice.
    pub ways: Vec<WayOffered>,
    /// Whether the guests are told is a choice.
    pub asks_to_notify: bool,
    /// Who tells the guests, where it is not.
    pub notice: Option<Message>,
    /// Its invitation goes out as a file.
    pub sends_invitation: bool,
    /// Its guests can be asked for their free time.
    pub checks_availability: bool,
    /// The address of who organizes it, where that is known. Nobody has to invite them.
    pub organizer: Option<String>,
    /// When it takes place, as a save would have it. None while a time cannot be read.
    pub takes_place: Option<EventTimes>,
    /// Its colour can be chosen.
    pub has_color: bool,
    pub repeat: RepeatFieldShown,
    /// How much of its series is meant.
    pub scope: ScopeShown,
    /// Why an invitation cannot be answered for what is meant.
    pub answer_note: Option<Sentence>,
    /// Whose sound is chosen here. None for what nobody created yet.
    pub sound_of: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CalendarOffered {
    pub id: String,
    pub name: String,
}

/// A text of its own beside the fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LabelledNote {
    pub label: Sentence,
    pub text: Message,
}

/// The start or the end.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EdgeShown {
    /// The names of its fields, with their clock where that is not the one of this device.
    pub date_label: Sentence,
    pub time_label: Sentence,
    /// Its clock skips the time.
    pub gap: Option<Message>,
    /// None where it has no zone to show.
    pub zone: Option<EdgeZoneShown>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EdgeZoneShown {
    pub label: Sentence,
    /// The zone alone, for a field of that label.
    pub zone: Sentence,
    /// Both, for a button.
    pub button: Sentence,
    /// The list it is chosen from. None where it is only read.
    pub list: Option<ZonesAsked>,
    /// Why it cannot be chosen yet.
    pub waits: Option<Sentence>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct WayOffered {
    pub way: InvitationWay,
    pub label: Sentence,
    pub is_chosen: bool,
}

/// How it repeats.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "is", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum RepeatFieldShown {
    /// Nothing is known of it.
    Unsaid,
    ToRead {
        text: Message,
    },
    Fields {
        /// All of it in words, for a frontend that has the fields elsewhere.
        text: Message,
        /// The same with a name, where the fields cannot hold it: they show another rule.
        beyond: Option<LabelledNote>,
        /// Why it does not move with its start.
        note: Option<Sentence>,
        /// It as a save writes it.
        repeat: EventRepeat,
        fields: EventRepeatShown,
        until_label: Sentence,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ScopeShown {
    /// It was asked before.
    pub chosen: Option<Sentence>,
    pub offered: Vec<ScopeOffered>,
    pub note: Option<Sentence>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ScopeOffered {
    pub scope: EditScope,
    pub label: Sentence,
    pub is_chosen: bool,
}

#[must_use]
pub fn event_form_shown(form: &EventForm, given: &EventFormGiven) -> EventFormShown {
    Form { held: form, given }.shown()
}

fn scope_word(scope: EditScope) -> &'static str {
    match scope {
        EditScope::Occurrence => "occurrence",
        EditScope::ThisAndFuture => "thisAndFuture",
        EditScope::Series => "series",
    }
}

fn scope_label(scope: EditScope) -> Sentence {
    event_text(&format!("scope.{}", scope_word(scope)))
}

impl Form<'_> {
    /// Somebody else's meeting, whose organizer alone can change it.
    fn is_invitation(&self) -> bool {
        let calendar = self.given.from().map(FormCalendar::notice);
        let event = self.given.shown().map(NoticeEvent::from);
        event.is_some_and(|event| invitation_locked(calendar.as_ref(), &event))
    }

    fn is_view_only(&self) -> bool {
        let is_read_only = self.given.from().is_some_and(|calendar| calendar.read_only);
        is_read_only && !self.is_invitation()
    }

    /// It is shown as its calendar has it.
    pub(super) fn is_as_received(&self) -> bool {
        self.is_invitation() || self.is_view_only()
    }

    /// Nothing the event says can be changed. A file's one is such an event where its calendar
    /// keeps it as somebody else's meeting, and until that is known.
    pub(super) fn is_content_locked(&self) -> bool {
        let is_new = self
            .held
            .becomes
            .is_some_and(|to| to != ImportedAs::Invitation);
        self.is_as_received() || (self.given.file().is_some() && !is_new)
    }

    fn is_scope_asked(&self) -> bool {
        matches!(
            self.given.on,
            EventFormOn::Stored {
                is_scope_asked: true,
                ..
            }
        )
    }

    fn shown(&self) -> EventFormShown {
        let view = self.zone_view();
        let calendar = self.calendar();
        let is_to_read = self.is_content_locked();
        let guests = &self.held.attendees;
        EventFormShown {
            title: self.title(),
            hint: self.hint(),
            is_to_read,
            is_calendar_to_read: self.is_as_received(),
            is_view_only: self.is_view_only(),
            calendars: self.offered(),
            start: self.edge_shown(ZoneEdge::Start, view.as_ref()),
            end: self.edge_shown(ZoneEdge::End, view.as_ref()),
            times_notes: self.times_notes(view.as_ref()),
            is_zone_refused: view
                .as_ref()
                .is_some_and(|view| view.calendar_refuses.is_some() && view.start.wait.is_none()),
            ways: self.ways(),
            asks_to_notify: self.notice() == AttendeeNotice::Offer,
            notice: self.notice_words(),
            sends_invitation: !is_to_read && self.sends_invitation(),
            checks_availability: !guests.is_empty()
                && calendar.is_some_and(|calendar| calendar.supports_scheduling),
            organizer: self.organizer(),
            takes_place: self.takes_place(),
            // It is Aperio's own, but for where the provider stores it: there a guest may
            // not write one.
            has_color: !self.is_as_received()
                || self
                    .given
                    .from()
                    .is_none_or(|from| !from.supports_event_color),
            repeat: self.repeat_shown(view.as_ref()),
            scope: self.scope_shown(),
            // No provider takes one answer for a part of a series. An answer goes by the
            // occurrence that was opened, also where its series has lost its rule.
            answer_note: (matches!(self.given.on, EventFormOn::Stored { slot: Some(_), .. })
                && self.held.scope == EditScope::ThisAndFuture)
                .then(|| event_text("rsvp.followingNotAnswerable")),
            sound_of: self.sound_of(),
        }
    }

    /// In another calendar it is organized by whoever organizes what is made there.
    fn organizer(&self) -> Option<String> {
        let stored = match &self.given.on {
            EventFormOn::Stored { shown, .. } if shown.calendar_id == self.held.calendar_id => {
                shown.organizer.clone()
            }
            _ => None,
        };
        stored.or_else(|| self.calendar()?.organizer.clone())
    }

    fn takes_place(&self) -> Option<EventTimes> {
        let device = self.given.device();
        let [start, end] = self.held.times.moments(self.held.all_day, device);
        Some(EventTimes {
            start: start?,
            end: end?,
        })
    }

    fn title(&self) -> Sentence {
        match &self.given.on {
            EventFormOn::New => event_text("newTitle"),
            EventFormOn::File { .. } => key("fileImport.editorTitle"),
            EventFormOn::Stored { .. } if self.is_scope_asked() => {
                event_text(&format!("editTitleScope.{}", scope_word(self.held.scope)))
            }
            EventFormOn::Stored { .. } => event_text("editTitle"),
        }
    }

    fn hint(&self) -> Option<Sentence> {
        if self.is_invitation() {
            return Some(event_text("invitation.hint"));
        }
        // Aperio reminds of nothing in the calendars of the phone itself.
        let is_on_device = self.given.from().is_some_and(|from| from.is_on_device);
        self.is_view_only().then(|| match is_on_device {
            true => event_text("readOnlyCalendar.hintDevice"),
            false => event_text("readOnlyCalendar.hint"),
        })
    }

    fn offered(&self) -> Vec<CalendarOffered> {
        let calendars = self.given.calendars.iter();
        let offered = calendars.filter(|one| one.is_offered || one.id == self.held.calendar_id);
        offered
            .map(|one| CalendarOffered {
                id: one.id.clone(),
                name: one.name.clone(),
            })
            .collect()
    }

    fn sends_invitation(&self) -> bool {
        let from = self.given.from().map(FormCalendar::notice);
        let event = self.given.shown().map(NoticeEvent::from);
        event.is_some_and(|event| sends_by_file(&event, from.as_ref()))
    }

    fn ways(&self) -> Vec<WayOffered> {
        let calendar = self.calendar().map(FormCalendar::notice);
        self.inviting(|it| {
            if !it.is_asked(&self.held.attendees) {
                return Vec::new();
            }
            let taken = it.way();
            let ways = it.offered().into_iter();
            ways.map(|way| WayOffered {
                way,
                label: way.label(calendar.as_ref()),
                is_chosen: taken == Some(way),
            })
            .collect()
        })
    }

    /// Something that is only here yet has no id that lasts.
    fn sound_of(&self) -> Option<String> {
        let shown = self.given.shown()?;
        let is_created = shown.was.as_deref() != Some(shown.id.as_str());
        is_created.then(|| series_master_id(&shown.id).to_owned())
    }

    /// `label`, or as it names its clock where that is not the one of this device.
    fn on_clock(&self, label: &str, clock: Option<String>) -> Sentence {
        match clock {
            Some(clock) => event_text(&format!("{label}WithClock")).with("clock", clock),
            None => event_text(label),
        }
    }

    fn edge_shown(&self, edge: ZoneEdge, view: Option<&EventZoneView>) -> EdgeShown {
        let of = match edge {
            ZoneEdge::Start => "fields.start",
            ZoneEdge::End => "fields.end",
        };
        let clock = self.other_clock(edge).filter(|_| !self.held.all_day);
        EdgeShown {
            date_label: self.on_clock(&format!("{of}Date"), clock.clone()),
            time_label: self.on_clock(&format!("{of}Time"), clock),
            gap: self.gap(edge),
            zone: view.and_then(|view| self.edge_zone(edge, view)),
        }
    }

    fn edge_zone(&self, edge: ZoneEdge, view: &EventZoneView) -> Option<EdgeZoneShown> {
        let shown = view_of(view, edge);
        if self.held.all_day || shown.placement == EdgePlacement::None {
            return None;
        }
        let entry = self.zone_entry(edge)?;
        let button = match edge {
            ZoneEdge::Start => zone_text("startButton"),
            ZoneEdge::End => zone_text("endButton"),
        };
        let button = button.with("entry", entry.clone());
        let is_picker = shown.placement == EdgePlacement::Picker;
        let at = self.held.times.read(edge, self.given.device()).at();
        let today = self.some_time_today();
        Some(EdgeZoneShown {
            label: title(edge),
            zone: match view.read_only {
                Some(ReadOnlyReason::Occurrence) if !is_picker => {
                    zone_text("occurrence").with("clock", entry)
                }
                _ => entry,
            },
            button,
            list: is_picker.then(|| ZonesAsked {
                kind: view.kind,
                at: at.unwrap_or(today),
                today,
                stored: shown.zone.clone(),
                device: self.given.device.clone(),
                calendar_zones: self
                    .calendar()
                    .map(|calendar| calendar.time_zones.clone())
                    .unwrap_or_default(),
                keeps_zone: shown.keeps_zone,
            }),
            waits: shown.wait.map(|wait| words::waits(edge, wait)),
        })
    }

    fn times_notes(&self, view: Option<&EventZoneView>) -> Vec<LabelledNote> {
        if self.held.all_day {
            return Vec::new();
        }
        let mut notes: Vec<_> = self.on_this_device().into_iter().collect();
        let Some(view) = view else {
            return notes;
        };
        let is_to_read = view.read_only.is_some();
        let refused = |label, zone: &str| LabelledNote {
            label,
            text: not_storable(zone, is_to_read).into(),
        };
        match (&view.start.not_storable, &view.end.not_storable) {
            (Some(start), Some(end)) if start == end => {
                notes.push(refused(zone_text("bothTitle"), start));
            }
            (start, end) => {
                notes.extend(
                    start
                        .iter()
                        .map(|zone| refused(title(ZoneEdge::Start), zone)),
                );
                notes.extend(end.iter().map(|zone| refused(title(ZoneEdge::End), zone)));
            }
        }
        if view.end_zone_refused {
            notes.push(LabelledNote {
                label: title(ZoneEdge::End),
                text: end_zone_refused(is_to_read).into(),
            });
        }
        notes
    }

    /// The times as this device shows them, where the fields are on another clock.
    fn on_this_device(&self) -> Option<LabelledNote> {
        let times = &self.held.times;
        let edges = [ZoneEdge::Start, ZoneEdge::End];
        if !edges
            .iter()
            .any(|edge| self.is_other_clock(times.clock(*edge)))
        {
            return None;
        }
        let device = self.given.device();
        let [start, end] = times.moments(false, device);
        let label = match self.given.device.is_some() {
            true => zone_text("deviceHintLabel").with("clock", zone_city(device.name())),
            false => zone_text("deviceHintLabelPlain"),
        };
        Some(LabelledNote {
            label,
            text: words::range(device.wall(start?), device.wall(end?)).into(),
        })
    }

    fn repeat_shown(&self, view: Option<&EventZoneView>) -> RepeatFieldShown {
        let to_read = |text: Option<Message>| match text {
            Some(text) => RepeatFieldShown::ToRead { text },
            None => RepeatFieldShown::Unsaid,
        };
        if let Some(item) = self.given.file().filter(|_| self.is_content_locked()) {
            let Some(stored) = &item.recurrence else {
                return to_read(Some(event_text("recurrence.none").into()));
            };
            let words = self.rule_words(&Series {
                start: item.start,
                rrule: &stored.rrule,
                exceptions: &stored.exceptions,
                all_day: item.all_day,
                tzid: item.tzid.as_deref(),
            });
            return to_read(Some(words).filter(|words| !words.0.is_empty()));
        }
        if self.is_content_locked() {
            return to_read(self.stored_repeat().map(|(words, _)| words));
        }
        if self.is_one_occurrence() {
            // Where it can be changed (H19).
            return to_read(self.stored_repeat().map(|(words, repeats)| match repeats {
                true => {
                    let rule = event_text("recurrence.ruleEnds").with("rule", words);
                    event_text("recurrence.onlyOccurrence")
                        .with("rule", rule)
                        .into()
                }
                false => words,
            }));
        }
        let shown = self.shown_repeat();
        let text = self.repeat_in_words(&shown);
        RepeatFieldShown::Fields {
            beyond: self.beyond_fields(&shown, text.as_ref()),
            text: text.unwrap_or_else(|| event_text("recurrence.none").into()),
            note: shown.refused.map(|why| {
                let said = match self.given.slot().is_some() {
                    true => event_text("recurrence.cannotMove"),
                    false => event_text("recurrence.cannotMoveSeries"),
                };
                said.with("reason", why.reason())
            }),
            fields: shown.repeat.shown(&self.repeat_given()),
            until_label: self.until_label(view),
            repeat: shown.repeat,
        }
    }

    /// How the stored series repeats, and whether it does. An occurrence that was changed on
    /// its own says nothing of that (H18).
    fn stored_repeat(&self) -> Option<(Message, bool)> {
        let row = self.stored_row()?;
        let words = self.stored_words(self.repeating_row().unwrap_or(row));
        if !words.0.is_empty() && !(is_override(row) && self.is_one_occurrence()) {
            return Some((words, true));
        }
        let none = || (event_text("recurrence.none").into(), false);
        (!is_override(row)).then(none)
    }

    fn beyond_fields(&self, shown: &ShownRepeat, text: Option<&Message>) -> Option<LabelledNote> {
        let text = text.filter(|_| !shown.repeat.is_whole())?;
        let is_moved = shown.repeat.rrule != self.held.repeat.rrule || self.held.answered.is_some();
        let label = match self.repeating_row() {
            None => "recurrence.exactLabel",
            Some(_) if is_moved => "recurrence.movedLabel",
            Some(_) => "recurrence.storedLabel",
        };
        Some(LabelledNote {
            label: event_text(label),
            text: text.clone(),
        })
    }

    /// The end of a series is a day on its own clock.
    fn until_label(&self, view: Option<&EventZoneView>) -> Sentence {
        let clock = view
            .filter(|_| !self.held.all_day)
            .map(|view| EdgeClock::Zone {
                tzid: view.rule_zone.clone(),
            });
        let clock = clock.filter(|clock| self.is_other_clock(clock));
        let repeats = self.held.repeat.rrule.is_some();
        let name = clock
            .filter(|_| repeats)
            .map(|clock| words::clock_name(&clock));
        self.on_clock("recurrence.untilLabel", name)
    }

    fn scope_shown(&self) -> ScopeShown {
        let Some(shown) = self.given.shown() else {
            return ScopeShown::default();
        };
        let scope = self.held.scope;
        if self.is_scope_asked() {
            return ScopeShown {
                chosen: Some(scope_label(scope)),
                ..ScopeShown::default()
            };
        }
        if self.given.slot().is_none() {
            let repeats = rule_of(shown).is_some();
            return ScopeShown {
                note: repeats.then(|| event_text("recurrence.editsSeries")),
                ..ScopeShown::default()
            };
        }
        if self.is_as_received() {
            return ScopeShown::default();
        }
        if self.given.series().is_none() {
            return ScopeShown {
                note: Some(event_text("seriesLoadFailedOpen")),
                ..ScopeShown::default()
            };
        }
        let all = [
            EditScope::Occurrence,
            EditScope::ThisAndFuture,
            EditScope::Series,
        ];
        ScopeShown {
            offered: all
                .map(|one| ScopeOffered {
                    scope: one,
                    label: scope_label(one),
                    is_chosen: one == scope,
                })
                .into(),
            ..ScopeShown::default()
        }
    }
}

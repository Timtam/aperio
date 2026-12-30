//! The editor of an event: what it opens with, and the save of its form.

use std::collections::BTreeMap;

use cal_core::event_form::{
    event_form_filled, event_form_to_save, EventForm, EventFormGiven, EventFormOn, FormCalendar,
    NewEventIn,
};
use cal_core::event_opening::{ask_scope, RowOpens, RowToOpen};
use cal_core::event_zone_form::EditScope;
use cal_core::file_import::ImportedEvent;
use cal_core::home::{home_for_new, homes_offered, Home};
use cal_core::import_into::FromFile;
use cal_core::invitation_way::InvitationWay;
use cal_core::message::{key, Message};
use cal_core::outcome::Stands;
use cal_core::question::{Choices, Halt, Question, Said, Step};
use cal_core::save_question::{Held, ImportedAs};
use cal_core::visibility::{LastUsed, SourceKind};
use cal_core::{device_zone, parse_day_key, series_master_id, Event, Reminder};
use chrono::{DateTime, NaiveTime, Utc};
use host_core::birthdays::is_birthday_calendar_id;
use host_core::calendar_settings::{signatures, CalendarSetting, CalendarSettings};
use host_core::event_actions::refused;
use host_core::event_edit::{EventSaved, EventToSave, OpenedEvent};
use host_core::event_reminders::EventRemindersRepo;
use host_core::reads::ReadHost;
use host_core::user_prefs::settings;
use host_core::wire::CalendarRow;
use serde::{Deserialize, Serialize};

use super::visibility::{kept, LAST_USED};
use crate::call::host_calls;
use crate::{Host, HostError};

host_calls! { EditorCalls, host;
    /// Open the editor of an event, a new one or one that is there: what comes back is the
    /// question how much of a series is meant, or the form filled out.
    Read open_event(open: EventToOpen, said: Said, device: Option<String>, language: String)
        -> Step<EventEditor> =
        Ok::<_, HostError>(host.open_event(open, &said, device, &language).await.into());
    /// Save the form of an editor, a new event or a change of one: what comes back is the
    /// question before it, or what became of it.
    Send save_event(save: EventInEditor, said: Said, language: String) -> Step<EventSaved> =
        Ok::<_, HostError>(host.save_event(save, &said, language).await.into());
}

/// What an editor is to open.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
#[serde(tag = "opens", rename_all = "snake_case")]
pub enum EventToOpen {
    New(NewToOpen),
    /// An event read from a file.
    File {
        item: Box<ImportedEvent>,
        /// The calendar you chose for what is in the file.
        #[serde(default)]
        calendar_id: Option<String>,
    },
    Row(RowOfCalendar),
}

/// Something new, with what is known of it. A day or a time that is only half typed counts
/// for nothing.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
#[serde(default)]
pub struct NewToOpen {
    /// The calendar you chose for it.
    pub calendar_id: Option<String>,
    /// `YYYY-MM-DD`
    pub day: Option<String>,
    /// `HH:MM`
    pub time: Option<String>,
    pub title: Option<String>,
    /// The one of the same name it is filled from.
    pub earlier: Option<Box<Event>>,
    /// It stays in the calendar you chose, wherever that one is.
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub stays: bool,
}

/// A row, by its ids: what is stored may have changed since it was drawn.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct RowOfCalendar {
    /// An event, a series, or an occurrence with a row of its own.
    pub id: String,
    pub calendar_id: String,
    /// When the occurrence takes place that is meant of a series, or the birthday.
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
    /// How much of the series is meant, where that was said before.
    #[serde(default)]
    pub scope: Option<EditScope>,
    /// It opens without a question first, as after a tap on a reminder: the form asks.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub is_to_look_at: bool,
}

/// What an editor opens with.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "is", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum EventEditor {
    Form {
        form: EventForm,
        given: EventFormGiven,
        /// Why something new does not go to the calendar of the earlier one.
        note: Option<Message>,
    },
    /// Nobody keeps an event for it: it is only shown.
    Birthday { event: Event },
}

/// The form of an editor, and what it was opened with.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct EventInEditor {
    pub form: EventForm,
    pub on: EventFormOn,
    #[serde(default)]
    pub device: Option<String>,
    /// What its calendar was found to have of the file's event already.
    #[serde(default)]
    pub held: Option<Held>,
    /// How its calendar invited last, as the form showed it. One that another device chose
    /// meanwhile is not what was read there.
    #[serde(default)]
    pub invited_last: Option<InvitationWay>,
}

/// The calendars a form can go to, and which one something new does.
struct FormCalendars {
    rows: Vec<CalendarRow>,
    listed: Vec<FormCalendar>,
    homes: Vec<Home>,
    hidden_too: bool,
}

impl FormCalendars {
    fn row(&self, id: &str) -> Option<&CalendarRow> {
        self.rows.iter().find(|row| row.inner.id == id)
    }

    fn for_new(&self, asked: Option<&str>, last_used: Option<&str>) -> String {
        let id = home_for_new(&self.homes, self.hidden_too, asked, last_used);
        id.unwrap_or_default()
    }
}

fn form_calendar(row: &CalendarRow) -> FormCalendar {
    let CalendarRow {
        inner: calendar,
        account_id,
        ..
    } = row;
    FormCalendar {
        id: calendar.id.clone(),
        name: calendar.name.clone(),
        account_id: account_id.clone(),
        read_only: calendar.read_only,
        is_on_device: row.is_on_device,
        is_offered: false,
        supports_scheduling: calendar.supports_scheduling,
        always_notifies_attendees: calendar.always_notifies_attendees,
        invitations_reply_only: calendar.invitations_reply_only,
        notifier_name: calendar.notifier_name.clone(),
        invites_by_file: calendar.invites_by_file,
        time_zones: calendar.time_zones.clone(),
        end_zone: calendar.end_zone,
        occurrence_zone: calendar.occurrence_zone,
        clears_zone: calendar.clears_zone,
        stores_occurrence_exceptions: calendar.stores_occurrence_exceptions,
        recurrence: (&row.recurrence_capabilities).into(),
        ends_by_date: row.recurrence_capabilities.ends_by_date,
        reminder_capabilities: (&row.reminder_capabilities).into(),
        supports_event_color: calendar.supports_event_color,
        default_reminders: Vec::new(),
        signature: None,
        invitation_way: None,
        organizer: None,
    }
}

fn gone() -> Halt {
    Halt::Refused(key("dialogs.event.gone").into())
}

impl Host {
    async fn form_calendars(
        &self,
        language: &str,
        your_address: fn(&ReadHost<'_>, &str) -> Option<String>,
    ) -> Result<FormCalendars, Halt> {
        let rows = self.reads().calendars(&self.plugin_manager, language).await;
        let rows = rows.map_err(refused)?;
        let stored = self.stored().unwrap_or_else(|err| {
            tracing::warn!(%err, "a form does without what its calendars are set to");
            Default::default()
        });
        let visibility = self.visibility().unwrap_or_else(|err| {
            tracing::warn!(%err, "a form offers every calendar");
            Default::default()
        });
        let homes: Vec<_> = rows
            .iter()
            .map(|CalendarRow { inner, .. }| Home {
                id: inner.id.clone(),
                read_only: inner.read_only,
                shown: visibility.shows(SourceKind::Calendars, &inner.id, inner.read_only),
            })
            .collect();
        let hidden_too = settings(&self.db.shared()).show_hidden_calendar_targets;
        let offered = homes_offered(&homes, hidden_too, None);
        let signatures = signatures(&stored);
        let mut addresses = BTreeMap::new();
        let listed = rows.iter().map(|row| {
            let set = CalendarSettings::read(&stored, &row.inner.id);
            let own = signatures
                .iter()
                .find(|one| Some(&one.id) == set.signature.as_ref());
            let organizer = row.inner.organized_by_account.then(|| {
                let account = &row.account_id;
                let known = addresses
                    .entry(account)
                    .or_insert_with(|| your_address(&self.reads(), account));
                known.clone()
            });
            FormCalendar {
                is_offered: offered.contains(&row.inner.id),
                organizer: organizer.flatten(),
                default_reminders: set.default_reminders,
                signature: own.map(|one| one.body.clone()),
                invitation_way: set.invitation_way,
                ..form_calendar(row)
            }
        });
        Ok(FormCalendars {
            listed: listed.collect(),
            rows,
            homes,
            hidden_too,
        })
    }

    async fn open_event(
        &self,
        open: EventToOpen,
        said: &Said,
        device: Option<String>,
        language: &str,
    ) -> Result<EventEditor, Halt> {
        let calendars = self
            .form_calendars(language, |reads, account| reads.address_so_far(account))
            .await?;
        let now = Utc::now();
        let today = device_zone(device.as_deref()).wall(now).date();
        let given = |on, listed| EventFormGiven {
            on,
            calendars: listed,
            device: device.clone(),
            today,
        };
        let (new, item) = match open {
            EventToOpen::New(new) => (new, None),
            EventToOpen::File { item, calendar_id } => {
                let new = NewToOpen {
                    calendar_id,
                    ..NewToOpen::default()
                };
                (new, Some(item))
            }
            EventToOpen::Row(row) => return self.open_row(row, calendars, said, given).await,
        };
        let last_used: LastUsed = kept(&self.db.shared(), LAST_USED).unwrap_or_default();
        let last_used = last_used.0.get(&SourceKind::Calendars).map(String::as_str);
        let calendar = calendars.for_new(new.calendar_id.as_deref(), last_used);
        if let Some(item) = item {
            let given = given(EventFormOn::File { item: *item }, calendars.listed);
            return Ok(EventEditor::Form {
                form: EventForm::opened(&given, &calendar, EditScope::Series, &[]),
                given,
                note: None,
            });
        }
        let given = given(EventFormOn::New, calendars.listed);
        let time = |text: &str| NaiveTime::parse_from_str(text, "%H:%M").ok();
        let form = EventForm::of_new(
            &NewEventIn {
                calendar_id: &calendar,
                title: new.title.as_deref().unwrap_or_default(),
                day: new.day.as_deref().and_then(|day| parse_day_key(day).ok()),
                time: new.time.as_deref().and_then(time),
                now,
            },
            &given,
        );
        let Some(earlier) = &new.earlier else {
            return Ok(EventEditor::Form {
                form,
                given,
                note: None,
            });
        };
        let filled = event_form_filled(&form, earlier, new.stays, &given);
        Ok(EventEditor::Form {
            form: filled.form,
            given,
            note: filled.note,
        })
    }

    async fn save_event(
        &self,
        save: EventInEditor,
        said: &Said,
        language: String,
    ) -> Result<EventSaved, Halt> {
        let EventInEditor {
            form,
            on,
            device,
            held,
            invited_last,
        } = save;
        // Who does not know it by now does not learn it for this save.
        let known = self.form_calendars(&language, |reads, account| reads.known_address(account));
        let mut calendars = known.await?.listed;
        for calendar in &mut calendars {
            if calendar.id == form.calendar_id {
                calendar.invitation_way = invited_last;
            }
        }
        let today = device_zone(device.as_deref()).wall(Utc::now()).date();
        let given = EventFormGiven {
            on,
            calendars,
            device,
            today,
        };
        let to_save = event_form_to_save(&form, &given, said)?;
        let form = to_save.form;
        let (opened, from_file) = match given.on {
            EventFormOn::New => (None, None),
            EventFormOn::File { item } => {
                let into = form.becomes.unwrap_or(ImportedAs::New);
                let held = held.unwrap_or(Held::Failed);
                let event = item;
                (None, Some(FromFile { event, into, held }))
            }
            EventFormOn::Stored {
                shown,
                slot,
                series,
                ..
            } => {
                let opened = OpenedEvent {
                    shown: to_save.shown.unwrap_or(shown),
                    occurrence: slot,
                    series: series.filter(|_| form.scope != EditScope::Occurrence),
                    scope: form.scope,
                };
                (Some(opened), None)
            }
        };
        let save = EventToSave {
            opened,
            edited: to_save.edited,
            use_calendar_defaults: to_save.use_calendar_defaults,
            private_reminders: to_save.private_reminders,
            on_utc: to_save.on_utc,
            from_file,
            device: given.device,
            language,
        };
        let saved = self.event_moves().save(&save, said).await.or_halt()?;
        let way = to_save
            .way
            .filter(|_| saved.outcome.stands != Stands::Nothing);
        if let Some(way) = way {
            let way = CalendarSetting::InvitationWay(way);
            if let Err(err) = self.set_calendar_setting(&form.calendar_id, &way) {
                tracing::warn!(%err, "how a calendar invites cannot be remembered");
            }
        }
        Ok(saved)
    }

    async fn open_row(
        &self,
        row: RowOfCalendar,
        calendars: FormCalendars,
        said: &Said,
        given: impl Fn(EventFormOn, Vec<FormCalendar>) -> EventFormGiven,
    ) -> Result<EventEditor, Halt> {
        if is_birthday_calendar_id(&row.calendar_id) {
            let at = row.at.ok_or_else(gone)?;
            let event = self.birthday(&row.id, &row.calendar_id, at).await;
            let event = event.map_err(refused)?.ok_or_else(gone)?;
            return Ok(EventEditor::Birthday { event });
        }
        let read = |id: &str| {
            self.reads()
                .event(id, Some(&row.calendar_id))
                .map_err(refused)
        };
        let event = read(&row.id)?.ok_or_else(gone)?;
        // The one it stands in by now.
        let calendar = calendars.row(&event.calendar_id);
        let device = given(EventFormOn::New, Vec::new()).device;
        let to_open = RowToOpen {
            event: &event,
            at: row.at,
            calendar: calendar.map(|row| &row.inner),
            device: device_zone(device.as_deref()),
        };
        let (scope, on) = match to_open.opens() {
            RowOpens::Gone => return Err(gone()),
            RowOpens::AsItIs => (
                EditScope::Series,
                EventFormOn::Stored {
                    shown: event.clone(),
                    slot: None,
                    series: None,
                    is_scope_asked: false,
                    knows_private: true,
                },
            ),
            RowOpens::Read { slot } => {
                let scope = to_open.read_scope();
                (scope, to_open.opened(scope, slot, None, true))
            }
            RowOpens::Scoped { slot } => {
                let is_asked = !row.is_to_look_at || row.scope.is_some();
                let scope = row.scope.or_else(|| EditScope::answered(&said.answers));
                let scope = match scope {
                    Some(scope) => scope,
                    None if is_asked => return Err(Halt::Ask(ask_scope(&event.title))),
                    None => EditScope::Occurrence,
                };
                let series = match to_open.series_to_read(scope) {
                    Some(id) => Some(read(id)?.ok_or_else(|| {
                        let title = event.title.as_str();
                        let failed = key("dialogs.editScope.seriesLoadFailed").with("title", title);
                        // Whoever chose it here can choose again.
                        match EditScope::answered(&said.answers) {
                            Some(_) => Halt::Ask(Question {
                                text: failed.into(),
                                ..ask_scope(title)
                            }),
                            None => Halt::Refused(failed.into()),
                        }
                    })?),
                    None => None,
                };
                let is_asked = is_asked || to_open.is_changed();
                (
                    scope,
                    to_open.opened(scope, slot, series.as_ref(), is_asked),
                )
            }
        };
        let (private, on) = self.private_reminders(on);
        let given = given(on, calendars.listed);
        Ok(EventEditor::Form {
            form: EventForm::opened(&given, &event.calendar_id, scope, &private),
            given,
            note: None,
        })
    }

    /// The reminders Aperio keeps for the event, and whether they could be read.
    fn private_reminders(&self, on: EventFormOn) -> (Vec<Reminder>, EventFormOn) {
        let EventFormOn::Stored {
            shown,
            slot,
            series,
            is_scope_asked,
            ..
        } = on
        else {
            return (Vec::new(), on);
        };
        let shared = self.db.shared();
        let read =
            EventRemindersRepo::new(&shared).get(&shown.calendar_id, series_master_id(&shown.id));
        if let Err(err) = &read {
            tracing::warn!(%err, "the private reminders of an event cannot be read");
        }
        let knows_private = read.is_ok();
        let private = read.ok().flatten().map(|row| row.reminders);
        let on = EventFormOn::Stored {
            shown,
            slot,
            series,
            is_scope_asked,
            knows_private,
        };
        (private.unwrap_or_default(), on)
    }
}

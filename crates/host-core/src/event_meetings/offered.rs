//! The meeting of an event as its editor offers it, to make one, to take one over or to
//! remove it, and what becomes of that in words (DESIGN-core-frontends.md §3.45).

use std::collections::BTreeMap;

use cal_core::change::is_own_name;
use cal_core::event_zone_form::EditScope;
use cal_core::failure_words::{write_failed_in, Failure, Frame};
use cal_core::message::{key, Message, Sentence};
use cal_core::outcome::Outcome;
use cal_core::question::{Choices, Halt, Said, Step, Sure};
use plugin_core::Capability;

use super::*;
use crate::builtin_adapters::kind_name_for;
use crate::calendar_facts::keeps_changed_dates;
use crate::waiting_words::{SavedItem, WaitingFacts};

/// What an editor is open on, as it asks about the meeting of that.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingAsked {
    pub event_id: String,
    pub calendar_id: String,
    /// The place of an occurrence in its series.
    pub slot: Option<DateTime<Utc>>,
    /// How much of the series is meant.
    pub scope: EditScope,
}

/// What is known of the meeting without asking anyone.
#[derive(Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingOffered {
    /// None where no account makes meetings.
    pub shown: Option<MeetingShown>,
    /// The accounts know more ([`EventMeetings::looked`]).
    pub looks: bool,
}

/// What an editor shows of the meeting.
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum MeetingShown {
    /// None can be made for it yet.
    NotYet {
        why: Sentence,
    },
    ToMake(MeetingToMake),
    There(Box<MeetingThere>),
}

/// The event has none, and one can be made for it.
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingToMake {
    /// For how much of its series it would be.
    pub note: Option<Sentence>,
    /// Why not right now: a second one would stand beside one that is there already.
    pub waits: Option<Sentence>,
    pub accounts: Vec<MeetingAccount>,
    /// Those the lines in the event can be written in.
    pub languages: Vec<MeetingLanguage>,
    /// The one of them to begin with.
    pub language: String,
}

/// An account that makes meetings.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingAccount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingLanguage {
    pub code: String,
    pub name: Sentence,
}

/// The event has one.
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingThere {
    /// Whose it is, and in a series for how much of that.
    pub note: Sentence,
    pub invited: Option<MeetingInvited>,
    /// What can be done with it.
    pub act: MeetingAct,
    pub label: Sentence,
}

/// Who its provider says is invited. That is apart from the guests of the event: one that
/// came from an invitation often names only who got the mail and the service that sent it.
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingInvited {
    pub label: Sentence,
    pub lines: Vec<Sentence>,
}

/// What you do with the meeting of an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "does", rename_all = "snake_case")]
pub enum MeetingAct {
    Make {
        account_id: String,
        /// Your own room there, which is always the same.
        room: bool,
        /// That of the lines written into the event ([`AttachMeetingRequest`]).
        language: String,
    },
    /// One that is on the event already becomes its own.
    TakeOver {
        account_id: String,
        meeting: Box<Meeting>,
    },
    Remove,
}

/// What became of it.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingChanged {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The event as it was saved, or its series.
    pub event: Option<Event>,
    /// The id it had before that.
    pub was: String,
    /// The meeting was that of the whole series.
    pub of_series: bool,
    /// What the editor shows from now on. None where that stays.
    pub shown: Option<MeetingShown>,
}

/// The event a meeting belongs to while an editor is open.
struct Place {
    at: MeetingEvent,
    whose: Whose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// An event by itself, or a series that is meant as a whole.
    Event,
    /// The series of the date that is open.
    Series,
    /// One date of a series.
    Date,
    /// That date too, but its calendar keeps no changed one inside a series. A save makes it
    /// an event of its own, and only that can have a meeting of its own.
    DateToBe,
}

impl Place {
    fn changed(
        &self,
        outcome: Outcome,
        event: Option<Event>,
        shown: Option<MeetingShown>,
    ) -> MeetingChanged {
        MeetingChanged {
            outcome,
            event,
            was: self.at.event_id.clone(),
            of_series: self.whose.is_series(),
            shown,
        }
    }
}

/// Those the app has texts in, as its plugins have them for the lines of a meeting.
const LANGUAGES: [&str; 2] = ["de", "en"];

fn said(word: &str) -> Sentence {
    key(format!("conferencing.{word}"))
}

/// `read`, or that there is nothing. Why it cannot be read is only logged: the editor stays
/// usable without it.
fn or_nothing<T>(read: cal_core::Result<Option<T>>) -> Option<T> {
    read.unwrap_or_else(|err| {
        tracing::warn!(%err, "what is stored of an event's meeting cannot be read");
        None
    })
}

fn failed(err: &Error) -> Outcome {
    let facts = err.to_write_error();
    let frame = Frame {
        key: "conferencing.meetingFailed".into(),
        reason: "message".into(),
        slots: BTreeMap::new(),
    };
    Outcome {
        said: write_failed_in(frame, &Failure::from(&facts)),
        ..Outcome::of_failure(&facts)
    }
}

fn invited(meeting: &Meeting) -> Option<MeetingInvited> {
    let lines = meeting.invitees.iter().map(|it| {
        let word = if it.co_host {
            "inviteeCoHost"
        } else {
            "invitee"
        };
        said(word)
            .with("name", it.display_name.as_deref().unwrap_or(&it.email))
            .with("email", it.email.as_str())
    });
    let lines: Vec<_> = lines.collect();
    (!lines.is_empty()).then(|| MeetingInvited {
        label: said("meetingInvitees"),
        lines,
    })
}

impl Whose {
    /// A meeting found there is that of a whole series, though one of its dates is open.
    fn is_series(self) -> bool {
        matches!(self, Self::Series | Self::DateToBe)
    }
}

impl EventMeetings<'_> {
    /// What an editor offers at once. `on` is none for an event that is not saved yet.
    pub fn offered(&self, on: Option<&MeetingAsked>, language: &str) -> MeetingOffered {
        if self.accounts().is_empty() {
            return MeetingOffered::default();
        }
        let at_once = |shown| MeetingOffered {
            shown: Some(shown),
            looks: false,
        };
        let not_yet = |word| at_once(MeetingShown::NotYet { why: said(word) });
        let Some(on) = on else {
            return not_yet("saveEventFirst");
        };
        let place = self.place_of(on);
        let (id, calendar) = (&place.at.event_id, &place.at.calendar_id);
        let event = or_nothing(self.reads.event_or_date(id, calendar));
        // The meeting would stand, and its guests hear of it, before the event does.
        let by_now = event.as_ref().map_or(id, |event| &event.id);
        if is_own_name(series_master_id(by_now)) {
            return not_yet("eventNotThereYet");
        }
        let looking = || MeetingOffered {
            shown: Some(match place.whose {
                Whose::DateToBe => MeetingShown::NotYet {
                    why: said("lookingForMeeting"),
                },
                whose => self.to_make(whose, Some(said("lookingForMeeting")), language),
            }),
            looks: true,
        };
        // One is just being made or removed.
        if self.writes.operations.meetings.try_lock().is_err() {
            return looking();
        }
        let known = self.known_at(&place);
        if let Some(own) = &known.binding {
            return MeetingOffered {
                // Who its provider has invited.
                looks: self.reads.registry.vc_adapter(&own.account_id).is_some(),
                shown: Some(self.shown(&place, known, language)),
            };
        }
        match event.as_ref().and_then(conference_of) {
            Some(_) => looking(),
            None => at_once(self.shown(&place, known, language)),
        }
    }

    fn known_at(&self, place: &Place) -> EventMeetingInspection {
        or_nothing(self.known(&place.at).map(Some)).unwrap_or_default()
    }

    /// What the accounts know of the meeting. A failed look finds nothing.
    pub async fn looked(&self, on: &MeetingAsked, language: &str) -> Option<MeetingShown> {
        match self.accounts().is_empty() {
            true => None,
            false => Some(self.looked_at(&self.place_of(on), language).await),
        }
    }

    async fn looked_at(&self, place: &Place, language: &str) -> MeetingShown {
        let found = self.inspect(place.at.clone()).await.map(Some);
        self.shown(place, or_nothing(found).unwrap_or_default(), language)
    }

    /// Make a meeting, take one over or remove it. Only removing asks.
    pub async fn change(
        &self,
        on: &MeetingAsked,
        act: MeetingAct,
        said: &Said,
        language: &str,
    ) -> Step<MeetingChanged> {
        let place = self.place_of(on);
        match act {
            // Its place is the series, and that would get one for all of them.
            MeetingAct::Make { .. } if place.whose == Whose::DateToBe => {
                let shown = self.shown(&place, self.known_at(&place), language);
                let first = Outcome::refused(self::said("saveAsOwnEventFirst"));
                Step::Done(place.changed(first, None, Some(shown)))
            }
            MeetingAct::Make {
                account_id,
                room,
                language: of_lines,
            } => {
                let request = AttachMeetingRequest {
                    at: place.at.clone(),
                    account_id,
                    use_personal_room: room,
                    invitation_lang: Some(of_lines),
                };
                Step::Done(self.make(&place, request, language).await)
            }
            MeetingAct::TakeOver {
                account_id,
                meeting,
            } => Step::Done(self.take_over(&place, account_id, *meeting, language)),
            MeetingAct::Remove => self.agreed_and_removed(&place, said, language).await.into(),
        }
    }

    async fn make(
        &self,
        place: &Place,
        request: AttachMeetingRequest,
        language: &str,
    ) -> MeetingChanged {
        let account_id = Some(request.account_id.clone());
        let attached = match self.attach(request).await {
            Ok(attached) => attached,
            Err(err) => {
                let outcome = failed(&err);
                // Made in part it stands and is the event's own, so it can be removed.
                let shown = match err.to_write_error().leftover {
                    Some(_) => Some(self.looked_at(place, language).await),
                    None => None,
                };
                return place.changed(outcome, None, shown);
            }
        };
        let found = EventMeetingInspection {
            binding: or_nothing(self.own(&place.at)),
            of_series: false,
            meeting: Some(attached.meeting),
            account_id,
        };
        let shown = self.shown(place, found, language);
        let outcome = Outcome::whole(said("meetingCreated"));
        place.changed(outcome, Some(attached.event), Some(shown))
    }

    fn take_over(
        &self,
        place: &Place,
        account_id: String,
        meeting: Meeting,
        language: &str,
    ) -> MeetingChanged {
        let adopted = self.adopt(AdoptMeetingRequest {
            at: place.at.clone(),
            account_id: account_id.clone(),
            meeting_id: meeting.id.clone(),
            join_url: meeting.join_url.clone(),
        });
        let own = match adopted {
            Ok(own) => own,
            Err(err) => return place.changed(failed(&err), None, None),
        };
        let found = EventMeetingInspection {
            // Taken over from one date, it may be that of its series.
            of_series: place.whose == Whose::Date
                && series_master_id(&own.event_id) == own.event_id,
            binding: Some(own),
            meeting: Some(meeting),
            account_id: Some(account_id),
        };
        let shown = self.shown(place, found, language);
        place.changed(Outcome::whole(said("meetingAdopted")), None, Some(shown))
    }

    async fn agreed_and_removed(
        &self,
        place: &Place,
        answers: &Said,
        language: &str,
    ) -> Result<MeetingChanged, Halt> {
        let known = self.known_at(place);
        let own = known.binding;
        let of_series = own.is_some() && (place.whose.is_series() || known.of_series);
        answers.before_deletion(|| {
            let service = own.as_ref().and_then(|own| self.service(own, language));
            let which = match of_series {
                true => "removeSeriesMeetingQuestion",
                false => "removeMeetingQuestion",
            };
            let text = match service {
                Some(service) => said(&format!("{which}Named")).with("service", service),
                None => said(which),
            };
            Sure::ask(said("removeMeetingTitle"), text).or(Sure.taking(said("removeMeetingYes")))
        })?;
        let removed = self.detach(place.at.clone()).await;
        let (outcome, event) = match removed {
            Ok(rows) => {
                // The meeting is gone. The event, or a copy, may still wait to lose its link.
                let waiting = WaitingFacts::read(self.writes.operations, &self.writes.db.shared());
                let saved: Vec<_> = rows.iter().map(SavedItem::from).collect();
                let waits = waiting.of_saved(&saved, saved.len() > 1);
                let said = Message::from(said("meetingRemoved")).then(waits);
                (Outcome::whole(said), rows.into_iter().next())
            }
            Err(err) => {
                let outcome = failed(&err);
                if err.to_write_error().leftover.is_none() {
                    return Ok(place.changed(outcome, None, None));
                }
                // It is gone, though an event still has its link (decision 277). To remove it
                // again would say that it was removed and leave the link.
                let (id, calendar) = (&place.at.event_id, &place.at.calendar_id);
                (outcome, or_nothing(self.reads.event_or_date(id, calendar)))
            }
        };
        let shown = self.shown(place, EventMeetingInspection::default(), language);
        Ok(MeetingChanged {
            of_series,
            ..place.changed(outcome, event, Some(shown))
        })
    }

    /// What its service is called, "Webex".
    fn service(&self, own: &EventMeeting, language: &str) -> Option<String> {
        let shared = self.writes.db.shared();
        let account = AccountsRepo::new(&shared)
            .get(&own.account_id)
            .ok()
            .flatten()?;
        let kind = account.adapter_kind.as_str();
        Some(kind_name_for(self.writes.plugins, kind, language).1)
    }

    /// Those that make meetings. The adapter of one says so itself, so one that is added
    /// later is offered as well.
    fn accounts(&self) -> Vec<MeetingAccount> {
        let shared = self.writes.db.shared();
        let rows = AccountsRepo::new(&shared).list();
        let rows = rows.unwrap_or_else(|err| {
            tracing::warn!(%err, "the accounts that make meetings cannot be read");
            Vec::new()
        });
        let makes = |kind: &str| {
            let plugin = self.writes.plugins.plugin_for_adapter_kind(kind);
            plugin.is_some_and(|it| it.manifest.has_capability(&Capability::Videoconference))
        };
        rows.into_iter()
            .filter(|account| makes(account.adapter_kind.as_str()))
            .map(|account| MeetingAccount {
                id: account.id,
                name: account.display_name,
            })
            .collect()
    }

    fn place_of(&self, on: &MeetingAsked) -> Place {
        let changed = split_override_id(&on.event_id).ok().flatten();
        let changed = changed.map(|(_, slot)| slot);
        let series = series_master_id(&on.event_id);
        let (id, whose) = match (changed.or(on.slot), on.scope) {
            (None, _) => (on.event_id.clone(), Whose::Event),
            (Some(_), EditScope::Series) => (series.to_owned(), Whose::Event),
            (Some(_), EditScope::ThisAndFuture) => (series.to_owned(), Whose::Series),
            (Some(slot), EditScope::Occurrence) if self.keeps_date(on, changed.is_some()) => {
                (override_id(series, slot), Whose::Date)
            }
            (Some(_), EditScope::Occurrence) => (series.to_owned(), Whose::DateToBe),
        };
        Place {
            at: MeetingEvent {
                event_id: id,
                calendar_id: on.calendar_id.clone(),
            },
            whose,
        }
    }

    /// Whether the date can have a meeting of its own inside its series: its calendar keeps
    /// changed ones there, or its provider holds this one so already. One that only waits here
    /// is none its provider knows.
    fn keeps_date(&self, on: &MeetingAsked, is_changed: bool) -> bool {
        if keeps_changed_dates(self.reads.registry, self.reads.cache, &on.calendar_id) {
            return true;
        }
        let row = || or_nothing(self.reads.event(&on.event_id, Some(&on.calendar_id)));
        is_changed && row().is_some_and(|row| row.etag.is_some() || row.pending.is_none())
    }

    fn shown(&self, place: &Place, found: EventMeetingInspection, language: &str) -> MeetingShown {
        let invited = found.meeting.as_ref().and_then(invited);
        let there = |note, act, label| {
            MeetingShown::There(Box::new(MeetingThere {
                note: said(note),
                invited,
                act,
                label: said(label),
            }))
        };
        if found.binding.is_some() {
            let note = match place.whose {
                whose if found.of_series || whose.is_series() => "meetingOwnedBySeries",
                Whose::Date => "meetingOwnedByDate",
                _ => "meetingOwned",
            };
            return there(note, MeetingAct::Remove, "removeMeeting");
        }
        // Another one beside it would be the second.
        if let (Some(meeting), Some(account_id)) = (found.meeting, found.account_id) {
            let act = MeetingAct::TakeOver {
                account_id,
                meeting: Box::new(meeting),
            };
            return there("meetingNotOwned", act, "adoptMeeting");
        }
        match place.whose {
            Whose::DateToBe => MeetingShown::NotYet {
                why: said("saveAsOwnEventFirst"),
            },
            whose => self.to_make(whose, None, language),
        }
    }

    fn to_make(&self, whose: Whose, waits: Option<Sentence>, language: &str) -> MeetingShown {
        let of_app = language.split(['-', '_']).next().unwrap_or_default();
        let begins = LANGUAGES
            .iter()
            .find(|code| code.eq_ignore_ascii_case(of_app));
        MeetingShown::ToMake(MeetingToMake {
            note: match whose {
                Whose::Event => None,
                Whose::Date => Some(said("meetingForDate")),
                Whose::Series | Whose::DateToBe => Some(said("meetingForSeries")),
            },
            waits,
            accounts: self.accounts(),
            languages: LANGUAGES
                .iter()
                .map(|code| MeetingLanguage {
                    code: (*code).to_owned(),
                    name: said(&format!("language.{code}")),
                })
                .collect(),
            language: begins.copied().unwrap_or(FALLBACK_LANG).to_owned(),
        })
    }
}

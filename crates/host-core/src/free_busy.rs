//! Whether the guests of an appointment are free.

use cal_core::message::{key, Message};
use cal_core::{CalendarFeature, DateRange, Error};
use serde::Serialize;

use crate::meetings::attendee_addresses;

/// Whether the guests are free at a time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Availability {
    /// In a sentence of all of them, and one of those nobody could be asked about.
    pub said: Message,
    pub guests: Vec<GuestAvailability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GuestAvailability {
    pub email: String,
    pub state: GuestState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum GuestState {
    Free,
    Busy,
    /// Their provider does not say.
    Unknown,
}

/// Whether `attendees` are free at `range`, as the account behind `adapter` knows it. Of
/// whom it knows nothing, that is said: an unknown guest is neither free nor busy.
///
/// Whatever keeps it from being known is an error: an empty answer would be read as
/// "everybody is free" (decisions 270 and 273).
pub async fn availability(
    adapter: Option<&dyn CalendarFeature>,
    attendees: &[String],
    range: DateRange,
) -> cal_core::Result<Availability> {
    let addresses = attendee_addresses(attendees);
    let addresses: Vec<&str> = addresses.iter().map(String::as_str).collect();
    let nameless = |entry: &&String| attendee_addresses(std::slice::from_ref(entry)).is_empty();
    let not_asked: Vec<&str> = attendees
        .iter()
        .filter(nameless)
        .map(|entry| entry.trim())
        .collect();
    let not_asked = (!not_asked.is_empty())
        .then(|| key("dialogs.event.availability.notAsked").with("names", not_asked.join(", ")));
    if let (true, Some(said)) = (addresses.is_empty(), &not_asked) {
        return Ok(Availability {
            said: said.clone().into(),
            guests: Vec::new(),
        });
    }
    let Some(adapter) = adapter else {
        return Err(Error::Unsupported(
            "nobody's free time is known here".into(),
        ));
    };
    let answer = adapter.get_free_busy(&addresses, range).await?;
    let state = |email: &str| {
        let guest = answer
            .iter()
            .find(|it| it.email.eq_ignore_ascii_case(email));
        let Some(slots) = guest.and_then(|guest| guest.slots.as_ref()) else {
            return GuestState::Unknown;
        };
        let mut slots = slots.iter();
        match slots.any(|slot| slot.start < range.end && slot.end > range.start) {
            true => GuestState::Busy,
            false => GuestState::Free,
        }
    };
    let guests = addresses.iter().map(|email| GuestAvailability {
        email: (*email).to_owned(),
        state: state(email),
    });
    let guests: Vec<_> = guests.collect();
    let in_state = |state| {
        let guests = guests.iter().filter(move |guest| guest.state == state);
        guests.map(|guest| guest.email.as_str()).collect::<Vec<_>>()
    };
    let unknown = in_state(GuestState::Unknown);
    let summary = match in_state(GuestState::Busy).len() {
        0 if unknown.is_empty() && not_asked.is_none() => {
            Some(key("dialogs.event.availability.allFree"))
        }
        0 if unknown.len() == guests.len() => None,
        0 => Some(key("dialogs.event.availability.knownFree")),
        busy => Some(key("dialogs.event.availability.someBusy").with("count", busy as u32)),
    };
    let unknown = (!unknown.is_empty())
        .then(|| key("dialogs.event.availability.unknownOf").with("names", unknown.join(", ")));
    let said = [summary, unknown, not_asked].into_iter().flatten();
    let said = said.map(Message::from).reduce(|said, next| said.then(next));
    Ok(Availability {
        said: said.unwrap_or_default(),
        guests,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use cal_core::message::spoken::say;
    use cal_core::{Calendar, Event, FreeBusy, FreeBusySlot, NewEvent};
    use chrono::{TimeZone, Utc};

    /// A calendar adapter whose free/busy answers `answer`.
    struct Answers<F>(F);

    #[async_trait]
    impl<F> CalendarFeature for Answers<F>
    where
        F: Fn(&[&str]) -> cal_core::Result<Vec<FreeBusy>> + Send + Sync,
    {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            unreachable!()
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            unreachable!()
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(
            &self,
            emails: &[&str],
            _: DateRange,
        ) -> cal_core::Result<Vec<FreeBusy>> {
            (self.0)(emails)
        }
    }

    /// Of that hour and minute, for that many minutes.
    fn slot(hour: u32, minute: u32, minutes: i64) -> FreeBusySlot {
        let start = Utc.with_ymd_and_hms(2026, 11, 2, hour, minute, 0).unwrap();
        FreeBusySlot {
            start,
            end: start + chrono::Duration::minutes(minutes),
        }
    }

    /// Ada and Ben, for the hour from nine on.
    async fn ask(
        answer: fn(&[&str]) -> cal_core::Result<Vec<FreeBusy>>,
    ) -> cal_core::Result<Availability> {
        let hour = slot(9, 0, 60);
        let guests = ["Ada <ada@example.com>", "ben@example.com", "Room 3"].map(String::from);
        let range = DateRange::new(hour.start, hour.end);
        availability(Some(&Answers(answer)), &guests, range).await
    }

    /// Each of `emails`, Ada busy at `slots`.
    fn ada_at(emails: &[&str], slots: &[FreeBusySlot]) -> cal_core::Result<Vec<FreeBusy>> {
        let of = |email: &&str| FreeBusy {
            email: (*email).into(),
            slots: Some(match email.starts_with("ada") {
                true => slots.to_vec(),
                false => Vec::new(),
            }),
        };
        Ok(emails.iter().map(of).collect())
    }

    #[tokio::test]
    async fn a_guest_is_busy_who_has_something_at_that_time() {
        let around = |emails: &[&str]| ada_at(emails, &[slot(8, 0, 60), slot(10, 0, 30)]);
        let free = ask(around).await.unwrap();
        assert!(free
            .guests
            .iter()
            .all(|guest| guest.state == GuestState::Free));
        let within = |emails: &[&str]| ada_at(emails, &[slot(8, 0, 60), slot(9, 30, 15)]);
        let busy = ask(within).await.unwrap();
        assert_eq!(states(&busy), [GuestState::Busy, GuestState::Free]);
        assert_eq!(
            [&free, &busy].map(|it| say("de", &it.said)),
            [
                "Alle Teilnehmer, deren Zeiten bekannt sind, sind zu dieser Zeit frei. \
                 Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.",
                "1 Teilnehmer ist zu dieser Zeit beschäftigt. \
                 Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.",
            ]
        );
        let hour = slot(9, 0, 60);
        let range = DateRange::new(hour.start, hour.end);
        let calendar = Answers(|emails: &[&str]| ada_at(emails, &[]));
        let ada = ["ada@example.com".to_owned()];
        let free = availability(Some(&calendar), &ada, range).await.unwrap();
        let all = "Alle Teilnehmer sind zu dieser Zeit frei.";
        assert_eq!(say("de", &free.said), all);
    }

    fn states(answer: &Availability) -> Vec<GuestState> {
        answer.guests.iter().map(|guest| guest.state).collect()
    }

    /// Nobody is said to be free of whom nothing is known, however the adapter says so.
    #[tokio::test]
    async fn a_guest_nothing_is_known_of_is_neither_free_nor_busy() {
        use GuestState::{Busy, Free, Unknown};

        // Left out of the answer, or in it with the times or without.
        let given = |slots: [Option<Option<Vec<FreeBusySlot>>>; 2]| {
            let emails = ["Ada@Example.com", "ben@example.com"];
            let answer = emails.into_iter().zip(slots).filter_map(|(email, slots)| {
                let email = email.to_owned();
                slots.map(|slots| FreeBusy { email, slots })
            });
            answer.collect::<Vec<_>>()
        };
        let hour = slot(9, 0, 60);
        let (free, busy) = (Some(Some(Vec::new())), Some(Some(vec![hour])));
        let known = "Alle Teilnehmer, deren Zeiten bekannt sind, sind zu dieser Zeit frei.";
        let ben = "Ob frei oder beschäftigt, ist unbekannt: ben@example.com.";
        for (answer, expected, said) in [
            (
                given([free, Some(None)]),
                [Free, Unknown],
                format!("{known} {ben}"),
            ),
            (
                given([busy, None]),
                [Busy, Unknown],
                format!("1 Teilnehmer ist zu dieser Zeit beschäftigt. {ben}"),
            ),
            (
                given([None, None]),
                [Unknown, Unknown],
                "Ob frei oder beschäftigt, ist unbekannt: ada@example.com, ben@example.com."
                    .to_owned(),
            ),
        ] {
            let guests = ["ada@example.com", "ben@example.com"].map(String::from);
            let range = DateRange::new(hour.start, hour.end);
            let adapter = Answers(move |_: &[&str]| Ok(answer.clone()));
            let answer = availability(Some(&adapter), &guests, range).await.unwrap();
            assert_eq!(states(&answer), expected);
            assert_eq!(say("de", &answer.said), said);
        }
    }

    /// As an adapter built before that could be said, or a provider without the field.
    #[test]
    fn busy_times_that_are_not_given_are_unknown() {
        for (given, slots) in [
            (r#"{"email":"a@example.com"}"#, None),
            (r#"{"email":"a@example.com","slots":null}"#, None),
            (r#"{"email":"a@example.com","slots":[]}"#, Some(Vec::new())),
        ] {
            let read: FreeBusy = serde_json::from_str(given).unwrap();
            assert_eq!(read.slots, slots, "{given}");
        }
    }

    /// Never read as nobody being busy.
    #[tokio::test]
    async fn a_question_nobody_answered_is_an_error() {
        let busy = |_: &[&str]| {
            Err(Error::provider_busy(
                cal_core::BusyDetail::TooManyRequests,
                cal_core::BusyReach::Account,
            ))
        };
        assert!(ask(busy).await.unwrap_err().is_provider_busy());
        assert!(ask(|_| Err(Error::Network("down".into()))).await.is_err());
        let hour = slot(9, 0, 60);
        let range = DateRange::new(hour.start, hour.end);
        let ada = ["ada@example.com".to_owned()];
        assert!(availability(None, &ada, range).await.is_err());
        // Without an address, nobody was asked about, and nobody is said to be free.
        let calendar = Answers(|_: &[&str]| unreachable!());
        let room = ["Room 3".to_owned()];
        let answer = availability(Some(&calendar), &room, range).await.unwrap();
        assert!(answer.guests.is_empty());
        let said = "Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.";
        assert_eq!(say("de", &answer.said), said);
    }
}

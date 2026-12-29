//! Whether the guests of an appointment are free.

use cal_core::message::{key, Message};
use cal_core::{CalendarFeature, DateRange, Error, FreeBusy};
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
    /// Not for somebody whose calendar the provider cannot see, either: it does not say
    /// whether it can.
    pub busy: bool,
}

/// Whether `attendees` are free at `range`, as the account behind `adapter` knows it.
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
    let is_busy = |guest: &FreeBusy| {
        let mut slots = guest.slots.iter();
        slots.any(|slot| slot.start < range.end && slot.end > range.start)
    };
    let guests = answer.into_iter().map(|guest| GuestAvailability {
        busy: is_busy(&guest),
        email: guest.email,
    });
    let guests: Vec<_> = guests.collect();
    let said = match guests.iter().filter(|guest| guest.busy).count() {
        0 if not_asked.is_some() => key("dialogs.event.availability.askedFree"),
        0 => key("dialogs.event.availability.allFree"),
        busy => key("dialogs.event.availability.someBusy").with("count", busy as u32),
    };
    let said = Message::from(said);
    Ok(Availability {
        said: match not_asked {
            Some(not_asked) => said.then(not_asked),
            None => said,
        },
        guests,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use cal_core::message::spoken::say;
    use cal_core::{Calendar, Event, FreeBusySlot, NewEvent};
    use chrono::{TimeZone, Utc};

    /// A calendar adapter whose free/busy answers `answer`.
    struct Answers(fn(&[&str]) -> cal_core::Result<Vec<FreeBusy>>);

    #[async_trait]
    impl CalendarFeature for Answers {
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
            slots: match email.starts_with("ada") {
                true => slots.to_vec(),
                false => Vec::new(),
            },
        };
        Ok(emails.iter().map(of).collect())
    }

    #[tokio::test]
    async fn a_guest_is_busy_who_has_something_at_that_time() {
        let around = |emails: &[&str]| ada_at(emails, &[slot(8, 0, 60), slot(10, 0, 30)]);
        let free = ask(around).await.unwrap();
        assert!(free.guests.iter().all(|guest| !guest.busy));
        let within = |emails: &[&str]| ada_at(emails, &[slot(8, 0, 60), slot(9, 30, 15)]);
        let busy = ask(within).await.unwrap();
        let guests = busy.guests.iter().map(|it| (it.email.as_str(), it.busy));
        assert_eq!(
            guests.collect::<Vec<_>>(),
            [("ada@example.com", true), ("ben@example.com", false)]
        );
        assert_eq!(
            [&free, &busy].map(|it| say("de", &it.said)),
            [
                "Alle geprüften Teilnehmer sind zu dieser Zeit frei. \
                 Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.",
                "1 Teilnehmer ist zu dieser Zeit beschäftigt. \
                 Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.",
            ]
        );
        let hour = slot(9, 0, 60);
        let range = DateRange::new(hour.start, hour.end);
        let calendar = Answers(|emails| ada_at(emails, &[]));
        let ada = ["ada@example.com".to_owned()];
        let free = availability(Some(&calendar), &ada, range).await.unwrap();
        let all = "Alle Teilnehmer sind zu dieser Zeit frei.";
        assert_eq!(say("de", &free.said), all);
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
        let calendar = Answers(|_| unreachable!());
        let room = ["Room 3".to_owned()];
        let answer = availability(Some(&calendar), &room, range).await.unwrap();
        assert!(answer.guests.is_empty());
        let said = "Ohne E-Mail-Adresse und deshalb nicht geprüft: Room 3.";
        assert_eq!(say("de", &answer.said), said);
    }
}

//! The user's own answer to a meeting (RSVP), as it goes to the provider, which tells
//! the organizer. The surfaces give it through [`crate::event_save::answer_event`].

use cal_core::{AttendeeStatus, CalendarFeature, ItemRef};

/// Answer `event` with `status`. An id of the form `{series}::rid::{slot}`
/// ([`cal_core::split_override_id`]) names ONE occurrence of a series — the
/// surfaces send it when the editor was opened on "only this occurrence" —
/// and goes to [`CalendarFeature::respond_to_occurrence`]: an adapter that
/// cannot answer the occurrence refuses, and it is never widened to the
/// series. Answering the series' id answers every occurrence, and on Exchange
/// a decline takes the series out of the calendar (Toni, 2026-11-30). Any
/// other id is answered as it stands.
pub async fn respond(
    adapter: &dyn CalendarFeature,
    event: &ItemRef,
    status: AttendeeStatus,
) -> cal_core::Result<()> {
    match cal_core::split_override_id(&event.id)? {
        Some((series_id, slot)) => {
            adapter
                .respond_to_occurrence(&event.sibling(series_id), slot, status, true)
                .await
        }
        None => adapter.respond_to_event(event, status, true).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use cal_core::{Calendar, DateRange, Event, FreeBusy, NewEvent};
    use chrono::{DateTime, Utc};
    use std::sync::Mutex;

    /// Records the answers it is given; answers one occurrence only where
    /// `occurrences` says it can.
    #[derive(Default)]
    struct Answers {
        occurrences: bool,
        whole: Mutex<Vec<String>>,
        single: Mutex<Vec<(String, DateTime<Utc>)>>,
    }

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
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
        async fn respond_to_event(
            &self,
            event: &ItemRef,
            _: AttendeeStatus,
            _: bool,
        ) -> cal_core::Result<()> {
            self.whole.lock().unwrap().push(event.id.clone());
            Ok(())
        }
        async fn respond_to_occurrence(
            &self,
            series: &ItemRef,
            occurrence: DateTime<Utc>,
            _: AttendeeStatus,
            _: bool,
        ) -> cal_core::Result<()> {
            if !self.occurrences {
                return Err(cal_core::Error::Unsupported("not here".into()));
            }
            self.single
                .lock()
                .unwrap()
                .push((series.id.clone(), occurrence));
            Ok(())
        }
    }

    /// An occurrence id answers that occurrence alone; an adapter that cannot
    /// refuses, and the series is never answered instead (Toni, 2026-11-30).
    #[tokio::test]
    async fn an_occurrence_is_answered_alone_or_not_at_all() {
        let adapter = Answers {
            occurrences: true,
            ..Answers::default()
        };
        let series = ItemRef::new("cal", "M:series");
        let occurrence = series.sibling("M:series::rid::2026-12-07T09:00:00Z");
        respond(&adapter, &occurrence, AttendeeStatus::Declined)
            .await
            .unwrap();
        assert_eq!(
            *adapter.single.lock().unwrap(),
            [(
                "M:series".to_string(),
                "2026-12-07T09:00:00Z".parse::<DateTime<Utc>>().unwrap()
            )]
        );
        assert!(adapter.whole.lock().unwrap().is_empty());

        respond(&adapter, &series, AttendeeStatus::Accepted)
            .await
            .unwrap();
        assert_eq!(*adapter.whole.lock().unwrap(), ["M:series"]);

        let cannot = Answers::default();
        let err = respond(&cannot, &occurrence, AttendeeStatus::Declined)
            .await
            .unwrap_err();
        assert!(matches!(err, cal_core::Error::Unsupported(_)), "{err:?}");
        assert!(cannot.whole.lock().unwrap().is_empty(), "never the series");
    }
}

//! The colour an event has on this device, where its calendar stores none.

use super::*;

const MOVED: &str = "ev-1::rid::2026-08-10T08:00:00Z";
const PLAIN: &str = "ev-1::rid::2026-08-17T08:00:00Z";

/// Two calendars that store colours, or that do not, and the labels "Red" and "Green".
struct Painted {
    store: Store,
    provider: Arc<Provider>,
    red: ColorLabelId,
    green: ColorLabelId,
}

impl Painted {
    fn new(provider: Provider, stores: bool) -> Self {
        let (store, provider) = served_by(provider);
        let listed = ["cal-a", "cal-b"].map(|id| Calendar {
            supports_event_color: stores,
            ..calendar(id)
        });
        store.cache.replace_calendars(ACC, &listed).unwrap();
        let label = |name: &str, hex: &str| store.local.create_color_label(name, hex).unwrap().id;
        let (red, green) = (label("Red", "#ff0000"), label("Green", "#00ff00"));
        Self {
            store,
            provider,
            red,
            green,
        }
    }

    fn paint(&self, id: &str, label: &ColorLabelId) {
        OverridesRepo::new(&self.store.db.shared())
            .set_event_color_label(id, label.as_str())
            .unwrap();
    }

    /// The events with a colour of this device, and which one.
    fn kept(&self) -> Vec<(String, &'static str)> {
        let rows = OverridesRepo::new(&self.store.db.shared()).list_event_color_overrides();
        let name = |id: &str| match id == self.red.as_str() {
            true => "red",
            false => "green",
        };
        let kept = rows.unwrap().into_iter();
        let mut kept: Vec<_> = kept
            .map(|row| (row.event_id, name(&row.color_label_id)))
            .collect();
        kept.sort();
        kept
    }

    /// The occurrences of "ev-1" that were changed: one with a colour of its own.
    fn apart(&self) -> Vec<Event> {
        let own = Event {
            color_label: Some(self.green.clone()),
            ..event(MOVED, "cal-a")
        };
        vec![own, event(PLAIN, "cal-a")]
    }

    async fn saves(&self, save: EventSave) -> cal_core::Result<Event> {
        update_event(&host(&self.store), save).await
    }
}

fn weekly() -> Option<EventRecurrence> {
    Some(EventRecurrence {
        rrule: "FREQ=WEEKLY".into(),
        exceptions: Vec::new(),
    })
}

fn worn(id: &str, label: Option<&ColorLabelId>) -> Event {
    Event {
        color_label: label.cloned(),
        ..event(id, "cal-a")
    }
}

fn kept(rows: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    let rows = rows.iter().map(|(id, name)| (id.to_string(), *name));
    rows.collect()
}

/// A copy, a duplicate and an event written anew wear what they were given, and so do the
/// occurrences that come with them: on this device, or at the provider where that stores it.
#[tokio::test]
async fn a_new_event_wears_its_colour() {
    for stores in [false, true] {
        let painted = Painted::new(Provider::default(), stores);
        let new = NewEvent {
            recurrence: weekly(),
            color_label: Some(painted.red.clone()),
            changed_occurrences: painted.apart(),
            ..new_event("Copy")
        };
        create(&painted.store, "cal-a", new).await.unwrap();
        let made = painted.provider.made.lock().unwrap().pop().unwrap();
        let sent = [
            made.color_hex.as_deref(),
            made.changed_occurrences[0].color_hex.as_deref(),
            made.changed_occurrences[1].color_hex.as_deref(),
        ];
        if stores {
            assert_eq!(sent, [Some("#ff0000"), Some("#00ff00"), None]);
            assert_eq!(painted.kept(), []);
        } else {
            assert_eq!(sent, [None; 3]);
            let expected = [
                ("made", "red"),
                ("made::rid::2026-08-10T08:00:00Z", "green"),
            ];
            assert_eq!(painted.kept(), kept(&expected));
        }
    }
}

/// One that waits wears it at once, and under its lasting name once it stands.
#[tokio::test]
async fn a_new_event_that_waits_wears_its_colour() {
    let made = Event {
        title: "Copy".into(),
        ..event("made", "cal-a")
    };
    let provider = Provider {
        stands: Some(made),
        ..Provider::default()
    };
    let painted = Painted::new(provider, false);
    let store = &painted.store;
    caches(store, &[event("other", "cal-a")]);
    store.operations.pause(ACC, true).unwrap();
    let create = EventCreate {
        calendar_id: "cal-a".into(),
        event: NewEvent {
            color_label: Some(painted.red.clone()),
            ..new_event("Copy")
        },
        use_calendar_defaults: false,
        may_wait: true,
        asked: Asked::default(),
    };
    let shown = create_event(&host(store), create).await.unwrap();
    assert!(shown.pending.is_some());
    assert_eq!(painted.kept(), kept(&[(&shown.id, "red")]));
    store.operations.pause(ACC, false).unwrap();
    store.operations.run(Run::Due).await;
    assert_eq!(painted.kept(), kept(&[("made", "red")]));
}

/// What a save says of the colour counts, and one that leaves it as it was says nothing.
#[tokio::test]
async fn a_save_keeps_the_colour_it_names() {
    for (held, opened, saved, after) in [
        (None, None, Some("red"), Some("red")),
        (Some("green"), Some("green"), Some("red"), Some("red")),
        (Some("red"), Some("red"), None, None),
        // Another one was given meanwhile.
        (Some("green"), Some("red"), Some("red"), Some("green")),
        (Some("green"), None, None, Some("green")),
    ] {
        for (stores, waits) in [(false, false), (false, true), (true, false), (true, true)] {
            let painted = Painted::new(Provider::default(), stores);
            let label = |name: Option<&str>| match name {
                Some("red") => Some(painted.red.clone()),
                Some(_) => Some(painted.green.clone()),
                None => None,
            };
            if let Some(held) = label(held) {
                painted.paint("ev-1", &held);
            }
            caches(&painted.store, &[event("ev-1", "cal-a")]);
            painted.store.operations.pause(ACC, waits).unwrap();
            let save = EventSave {
                event: Event {
                    title: "Renamed".into(),
                    ..worn("ev-1", label(saved).as_ref())
                },
                previous_calendar_id: None,
                before: Some(worn("ev-1", label(opened).as_ref())),
                changed_occurrences: Vec::new(),
                may_wait: true,
                as_kept: false,
            };
            let row = painted.saves(save).await.unwrap();
            assert_eq!(row.pending.is_some(), waits);
            let after = after.filter(|_| !stores).map(|name| ("ev-1", name));
            let case = format!("{held:?} {opened:?} {saved:?}, {stores} {waits}");
            assert_eq!(painted.kept(), kept(after.as_slice()), "{case}");
        }
    }
}

/// An occurrence wears the colour of its series until it is changed. From then on that is
/// its own, or it would have none: no surface asks for the one of the series then.
#[tokio::test]
async fn an_occurrence_that_is_changed_keeps_the_colour_it_was_shown_in() {
    let painted = Painted::new(Provider::default(), false);
    painted.paint("ev-1", &painted.red);
    let save = EventSave {
        event: worn(MOVED, Some(&painted.red)),
        previous_calendar_id: None,
        before: Some(worn("ev-1", Some(&painted.red))),
        changed_occurrences: Vec::new(),
        may_wait: true,
        as_kept: false,
    };
    painted.saves(save).await.unwrap();
    assert_eq!(painted.kept(), kept(&[("ev-1", "red"), (MOVED, "red")]));
}

/// Exchange names an event anew with every save. What this device has of it goes along: its
/// colour, those of its occurrences, and the meeting made for it.
#[tokio::test]
async fn a_new_id_takes_the_colour_and_the_meeting_along() {
    for waits in [false, true] {
        let provider = Provider {
            mints: true,
            stands: Some(event("ev-1", "cal-a")),
            ..Provider::default()
        };
        let painted = Painted::new(provider, false);
        let store = &painted.store;
        painted.paint("ev-1", &painted.red);
        painted.paint(MOVED, &painted.green);
        let shared = store.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        meetings
            .bind("ev-1", "webex", "m-1", "https://meet")
            .unwrap();
        caches(store, &[event("ev-1", "cal-a")]);
        store.operations.pause(ACC, waits).unwrap();
        let save = EventSave {
            event: Event {
                title: "Renamed".into(),
                ..event("ev-1", "cal-a")
            },
            previous_calendar_id: None,
            before: Some(event("ev-1", "cal-a")),
            changed_occurrences: Vec::new(),
            may_wait: true,
            as_kept: false,
        };
        painted.saves(save).await.unwrap();
        store.operations.pause(ACC, false).unwrap();
        store.operations.run(Run::Due).await;
        let expected = [
            ("ev-1+", "red"),
            ("ev-1+::rid::2026-08-10T08:00:00Z", "green"),
        ];
        assert_eq!(painted.kept(), kept(&expected), "waits: {waits}");
        let bound = meetings.list().unwrap();
        let bound: Vec<_> = bound.iter().map(|row| row.event_id.as_str()).collect();
        assert_eq!(bound, ["ev-1+"], "waits: {waits}");
    }
}

/// A series that moves takes the colours of its occurrences along, and one that was taken
/// away in the same save is not given back.
#[tokio::test]
async fn a_series_moves_with_the_colours_of_its_occurrences() {
    for by_file in [false, true] {
        for taken_away in [false, true] {
            let provider = Provider {
                moves: true,
                mints: true,
                ..Provider::default()
            };
            let painted = Painted::new(provider, false);
            painted.paint("ev-1", &painted.red);
            painted.paint(MOVED, &painted.green);
            let label = (!taken_away).then_some(&painted.red);
            let save = EventSave {
                event: Event {
                    calendar_id: "cal-b".into(),
                    recurrence: weekly(),
                    invites_by_file: by_file,
                    ..worn("ev-1", label)
                },
                previous_calendar_id: Some("cal-a".into()),
                before: Some(Event {
                    recurrence: weekly(),
                    invites_by_file: by_file,
                    ..worn("ev-1", Some(&painted.red))
                }),
                changed_occurrences: match by_file {
                    true => Vec::new(),
                    false => painted.apart(),
                },
                may_wait: false,
                as_kept: false,
            };
            let moved = painted.saves(save).await.unwrap().id;
            let own = format!("{moved}::rid::2026-08-10T08:00:00Z");
            let mut expected = vec![(moved.as_str(), "red"), (own.as_str(), "green")];
            if taken_away {
                expected.remove(0);
            }
            let case = format!("by file: {by_file}, taken away: {taken_away}");
            assert_eq!(painted.kept(), kept(&expected), "{case}");
        }
    }
}

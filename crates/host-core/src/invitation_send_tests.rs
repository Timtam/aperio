//! What the guests of a meeting invited by file are offered to be sent, and what is asked and
//! said about it. The files are made in [`crate::invitation_mail`].

use cal_core::message::spoken::say;
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Answers, Halt};
use cal_core::{override_id, EventRecurrence};

use super::*;
use crate::event_edit::{EventWritten, WrittenPart};
use crate::invitation_mail::{MailOccurrence, MailRecipient};
use crate::write_fixture::event;

const ANA: &str = "Ana <ana@example.org>";
const BO: &str = "bo@example.org";
const BERLIN: &str = "Europe/Berlin";

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

/// Mondays at 8:00 with Ana and Bo, who had the file.
fn series() -> Event {
    Event {
        attendees: vec![ANA.into(), BO.into()],
        invites_by_file: true,
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
            exceptions: Vec::new(),
        }),
        tzid: Some(BERLIN.into()),
        end_tzid: Some(BERLIN.into()),
        ..event("ev-1", "cal-a")
    }
}

fn meeting() -> Event {
    Event {
        recurrence: None,
        ..series()
    }
}

fn slot() -> DateTime<Utc> {
    at("2026-08-17T08:00:00Z")
}

/// The one of the 17th, as a row of its own.
fn occurrence() -> Event {
    Event {
        id: override_id("ev-1", slot()),
        start: slot(),
        end: at("2026-08-17T09:00:00Z"),
        ..meeting()
    }
}

/// What it is, by whom it is for: all its guests where nobody is named.
type Offered<'a> = (&'a str, OfferedMail, &'a [&'a str]);

fn brief(mails: &[InvitationToSend]) -> Vec<(&str, OfferedMail, Vec<&str>)> {
    mails
        .iter()
        .map(|it| {
            let to = it.to.iter().map(String::as_str).collect();
            (it.event.id.as_str(), it.offer, to)
        })
        .collect()
}

fn is(mails: &[InvitationToSend], expected: &[Offered<'_>]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(id, offer, to)| (*id, *offer, to.to_vec()))
        .collect();
    assert_eq!(brief(mails), expected);
}

/// `saved`, where `stood` was.
fn whole(saved: Event, stood: Option<Event>) -> EventWritten {
    EventWritten {
        part: stood
            .as_ref()
            .map_or(WrittenPart::New, |_| WrittenPart::Whole),
        sent: saved.clone(),
        saved,
        stood,
        occurrence: None,
        head: None,
    }
}

/// What the guests of the whole of `stood` are offered once it is `saved`.
fn once(saved: Event, stood: &Event) -> Vec<InvitationToSend> {
    after_save(&whole(saved, Some(stood.clone())), Some(stood))
}

#[test]
fn guests_who_had_none_get_the_invitation() {
    is(
        &after_save(&whole(meeting(), None), None),
        &[("ev-1", OfferedMail::Invite, &[])],
    );
    let nobody = Event {
        attendees: vec!["Room 3".into()],
        ..meeting()
    };
    let provider = Event {
        invites_by_file: false,
        ..meeting()
    };
    // Its first guests, and those its provider invited so far.
    for before in [&nobody, &provider] {
        is(
            &once(meeting(), before),
            &[("ev-1", OfferedMail::Invite, &[])],
        );
    }
    let theirs = Event {
        organized_elsewhere: true,
        ..meeting()
    };
    for none in [nobody, provider, theirs] {
        is(&after_save(&whole(none, None), None), &[]);
    }
}

#[test]
fn they_get_an_update_of_what_they_see() {
    let of = |change: &dyn Fn(&mut Event)| {
        let mut saved = series();
        change(&mut saved);
        once(saved, &series())
    };
    let changes: [&dyn Fn(&mut Event); 8] = [
        &|it| it.title = "Planning".into(),
        &|it| it.start = at("2026-08-03T08:30:00Z"),
        &|it| it.location = Some("Room 2".into()),
        &|it| it.description = Some("Bring cake".into()),
        &|it| it.attendees.push("carl@example.org".into()),
        &|it| it.recurrence = None,
        &|it| it.tzid = Some("America/New_York".into()),
        &|it| it.end_tzid = None,
    ];
    for (n, change) in changes.iter().enumerate() {
        let mails = of(change);
        assert_eq!(
            brief(&mails),
            [("ev-1", OfferedMail::Update, vec![])],
            "{n}"
        );
    }
    let not_seen: [&dyn Fn(&mut Event); 3] =
        [&|_| {}, &|it| it.location = Some(String::new()), &|it| {
            it.color_label = Some(cal_core::ColorLabelId("red".into()))
        }];
    for change in not_seen {
        is(&of(change), &[]);
    }
}

/// Another name of the same zone is no news, nor is any zone of a whole day.
#[test]
fn a_zone_is_read_as_the_clock_it_is() {
    let on = |start: Option<&str>, end: Option<&str>, all_day| Event {
        tzid: start.map(Into::into),
        end_tzid: end.map(Into::into),
        all_day,
        ..meeting()
    };
    let same = [
        (
            on(Some("UTC"), Some("Asia/Calcutta"), false),
            on(None, Some("Asia/Kolkata"), false),
        ),
        (
            on(None, Some("America/New_York"), true),
            on(Some(BERLIN), None, true),
        ),
    ];
    for (saved, before) in same {
        is(&once(saved, &before), &[]);
    }
}

#[test]
fn whoever_was_taken_off_is_told_first() {
    let saved = Event {
        attendees: vec!["Ana B. <ANA@example.org>".into()],
        ..meeting()
    };
    is(
        &once(saved.clone(), &meeting()),
        &[
            ("ev-1", OfferedMail::Cancel, &[BO]),
            ("ev-1", OfferedMail::Update, &[]),
        ],
    );
    // Also where the provider invites from now on: it never invited them.
    let provider = Event {
        invites_by_file: false,
        ..saved.clone()
    };
    is(
        &once(provider.clone(), &meeting()),
        &[("ev-1", OfferedMail::Cancel, &[BO])],
    );
    let nobody = Event {
        attendees: Vec::new(),
        ..provider.clone()
    };
    is(
        &once(nobody, &meeting()),
        &[("ev-1", OfferedMail::Cancel, &[ANA, BO])],
    );
    // It is its provider that told them.
    let before = Event {
        invites_by_file: false,
        ..meeting()
    };
    is(&once(provider, &before), &[]);
}

/// `saved` in its series, where `stood` was; the editor sent `sent`.
fn in_its_series(saved: Event, stood: Event, sent: Event) -> Vec<InvitationToSend> {
    let written = EventWritten {
        part: WrittenPart::Occurrence,
        sent,
        saved,
        stood: Some(stood),
        occurrence: Some(slot()),
        head: None,
    };
    after_save(&written, Some(&occurrence()))
}

#[test]
fn an_occurrence_goes_out_with_its_series() {
    let id = occurrence().id;
    let update: &[Offered<'_>] = &[(&id, OfferedMail::Update, &[])];
    let of = |saved: Event| in_its_series(saved.clone(), occurrence(), saved);
    is(&of(occurrence()), &[]);
    let moved = Event {
        start: at("2026-08-17T10:00:00Z"),
        ..occurrence()
    };
    is(&of(moved.clone()), update);
    // What was read may name no zone; what the editor sent does.
    let bare = Event {
        tzid: None,
        end_tzid: None,
        ..occurrence()
    };
    is(
        &in_its_series(bare.clone(), occurrence(), occurrence()),
        &[],
    );
    let tokyo = Event {
        end_tzid: Some("Asia/Tokyo".into()),
        ..occurrence()
    };
    is(&in_its_series(bare, occurrence(), tokyo), update);
    // The provider invites, or it is a meeting of somebody else.
    for change in [
        Event {
            invites_by_file: false,
            ..occurrence()
        },
        Event {
            organized_elsewhere: true,
            ..occurrence()
        },
    ] {
        let saved = Event {
            title: "Kurz".into(),
            ..change.clone()
        };
        is(&in_its_series(saved.clone(), change, saved), &[]);
    }
}

#[test]
fn whoever_was_taken_off_an_occurrence_is_told_that_it_is_off() {
    let id = occurrence().id;
    let saved = Event {
        attendees: vec![ANA.into()],
        ..occurrence()
    };
    let mails = in_its_series(saved.clone(), occurrence(), saved);
    is(
        &mails,
        &[
            (&id, OfferedMail::Cancel, &[BO]),
            (&id, OfferedMail::Update, &[]),
        ],
    );
    let off = mails[0].occurrence.as_ref().unwrap();
    assert_eq!(
        (off.slot, &*off.row.attendees),
        (slot(), &[BO.to_owned()][..])
    );
    // Its last guests: the others still hear of it.
    let nobody = Event {
        attendees: Vec::new(),
        invites_by_file: false,
        ..occurrence()
    };
    is(
        &in_its_series(nobody.clone(), occurrence(), nobody),
        &[
            (&id, OfferedMail::Cancel, &[ANA, BO]),
            (&id, OfferedMail::Update, &[]),
        ],
    );
}

/// An occurrence that became an event of its own: first the gap in the series, once there is
/// one, then what stands for it.
#[test]
fn an_event_of_its_own_comes_after_the_gap() {
    let id = occurrence().id;
    let saved = Event {
        id: "ev-2".into(),
        ..meeting()
    };
    let of = |saved: Event| {
        let written = EventWritten {
            part: WrittenPart::OfItsOwn,
            occurrence: Some(slot()),
            ..whole(saved, Some(occurrence()))
        };
        after_save(&written, Some(&occurrence()))
    };
    let invite: Offered<'_> = ("ev-2", OfferedMail::Invite, &[]);
    is(
        &of(saved.clone()),
        &[(&id, OfferedMail::Update, &[]), invite],
    );
    let waits = Event {
        pending: Some(cal_core::operation::PendingMark::NotSent),
        ..saved
    };
    is(&of(waits), &[invite]);
}

#[test]
fn the_rest_of_a_series_offers_nothing() {
    let saved = Event {
        id: "ev-2".into(),
        ..series()
    };
    let written = EventWritten {
        part: WrittenPart::Rest,
        ..whole(saved, Some(series()))
    };
    is(&after_save(&written, Some(&series())), &[]);
}

fn german(message: &Message) -> String {
    say("de", message)
}

#[test]
fn the_question_says_what_goes_to_how_many() {
    let mail = |offer| InvitationToSend::new(&meeting(), offer);
    let asks = |mail: InvitationToSend, guests| german(&words::offered(mail, guests).question);
    let said = [
        (
            asks(mail(OfferedMail::Invite), 1),
            "Einladung zu „Standup“ jetzt an einen Teilnehmer verschicken?",
        ),
        (
            asks(mail(OfferedMail::Menu), 2),
            "Einladung zu „Standup“ jetzt an 2 Teilnehmer verschicken?",
        ),
        (
            asks(mail(OfferedMail::Menu), 0),
            "Einladung zu „Standup“ jetzt verschicken?",
        ),
        (
            asks(mail(OfferedMail::Update), 2),
            "Aktualisierung zu „Standup“ jetzt an 2 Teilnehmer verschicken?",
        ),
        (
            asks(mail(OfferedMail::Update), 0),
            "Aktualisierung zu „Standup“ jetzt verschicken?",
        ),
        (
            asks(mail(OfferedMail::Cancel), 2),
            "„Standup“ ist gelöscht. Den 2 Teilnehmern eine Absage verschicken?",
        ),
        (
            asks(
                InvitationToSend {
                    to: vec![BO.into()],
                    ..mail(OfferedMail::Cancel)
                },
                2,
            ),
            "Ein Teilnehmer ist nicht mehr zu „Standup“ eingeladen. Ihm eine Absage verschicken?",
        ),
    ];
    for (asked, expected) in said {
        assert_eq!(asked, expected);
    }
}

#[test]
fn an_occurrence_that_is_off_is_named_by_its_day() {
    let row = Event {
        all_day: true,
        start: at("2026-08-18T00:00:00Z"),
        ..occurrence()
    };
    let mail = |to: &[&str]| InvitationToSend {
        to: to.iter().map(|it| (*it).to_owned()).collect(),
        occurrence: Some(OccurrenceCalledOff {
            slot: slot(),
            row: Box::new(row.clone()),
        }),
        ..InvitationToSend::new(&series(), OfferedMail::Cancel)
    };
    let asks = |to| german(&words::offered(mail(to), 0).question);
    let (all, some) = (asks(&[]), asks(&[ANA, BO]));
    assert!(all.starts_with("„Standup“ am 18. August"), "{all}");
    assert!(
        all.ends_with("Den 2 Teilnehmern eine Absage verschicken?"),
        "{all}"
    );
    assert!(
        some.starts_with("2 Teilnehmer sind nicht mehr zu „Standup“ am 18."),
        "{some}"
    );
}

#[test]
fn its_buttons_say_what_they_do() {
    let words_of = |offer| {
        let offered = words::offered(InvitationToSend::new(&meeting(), offer), 2);
        let InvitationOffered {
            title, send, leave, ..
        } = &offered;
        [title, send, leave].map(german)
    };
    for (offer, expected) in [
        (
            OfferedMail::Invite,
            ["Einladung verschicken", "Verschicken", "Später"],
        ),
        (
            OfferedMail::Update,
            ["Aktualisierung verschicken", "Verschicken", "Später"],
        ),
        (
            OfferedMail::Cancel,
            [
                "Absage verschicken",
                "Absage verschicken",
                "Nicht verschicken",
            ],
        ),
        (
            OfferedMail::Menu,
            ["Einladung verschicken", "Verschicken", "Abbrechen"],
        ),
    ] {
        assert_eq!(words_of(offer), expected);
    }
}

fn plan(guests: &[(Option<&str>, &str)]) -> MailPlan {
    let recipients = guests.iter().map(|(name, address)| MailRecipient {
        name: name.map(Into::into),
        address: (*address).into(),
    });
    MailPlan {
        recipients: recipients.collect(),
        occurrences: Vec::new(),
        cancel: false,
        left_out: Vec::new(),
    }
}

fn on(day: u32) -> MailOccurrence {
    let slot = at(&format!("2026-08-{day}T00:00:00Z"));
    MailOccurrence {
        slot,
        start: slot,
        all_day: true,
    }
}

/// To Ana, for all of it.
fn to_ana() -> MailPlan {
    plan(&[(Some("Ana"), "ana@example.org")])
}

/// To Bo and Carl, for the 24th alone.
fn to_bo_and_carl() -> MailPlan {
    MailPlan {
        occurrences: vec![on(24)],
        ..plan(&[(None, BO), (Some("Carl"), "c@example.org")])
    }
}

/// To Lea, for all but the 17th.
fn to_lea() -> MailPlan {
    MailPlan {
        left_out: vec![on(17)],
        ..plan(&[(Some("Lea"), "lea@example.org")])
    }
}

fn own_mails(offer: OfferedMail, plan: &[MailPlan]) -> Option<String> {
    let mail = InvitationToSend::new(&series(), offer);
    match words::ask_own_mails(&mail, plan, &Answers::new()) {
        Ok(()) => None,
        Err(Halt::Ask(question)) => Some(german(&question.text)),
        Err(halt) => panic!("no question: {halt:?}"),
    }
}

#[test]
fn it_asks_where_somebody_gets_a_mail_of_their_own() {
    let one_by_one = "Die Mails öffnen sich nacheinander.";
    assert_eq!(own_mails(OfferedMail::Invite, &[to_ana()]), None);
    let cut = MailPlan {
        cancel: true,
        ..to_bo_and_carl()
    };
    for (offer, plan, expected) in [
        (
            OfferedMail::Invite,
            vec![to_ana(), to_bo_and_carl()],
            format!(
                "Dazu eine eigene Einladung an bo@example.org und Carl, nur für den Termin am \
                 24. August 2026. {one_by_one}"
            ),
        ),
        (
            OfferedMail::Update,
            vec![to_ana(), cut],
            format!(
                "Dazu eine eigene Absage an bo@example.org und Carl, nur für den Termin am \
                 24. August 2026. {one_by_one}"
            ),
        ),
        (
            OfferedMail::Update,
            vec![to_ana(), to_lea(), to_bo_and_carl()],
            format!(
                "Lea bekommt eine eigene Fassung der Serie, ohne den Termin am 17. August 2026. \
                 Dazu eine eigene Aktualisierung an bo@example.org und Carl, nur für den Termin \
                 am 24. August 2026. {one_by_one}"
            ),
        ),
        // Every guest of the series is off it: the one mail says so.
        (
            OfferedMail::Invite,
            vec![to_lea()],
            "Die Serie geht ohne den Termin am 17. August 2026 hinaus.".into(),
        ),
    ] {
        assert_eq!(own_mails(offer, &plan), Some(expected));
    }
}

/// Calling off one occurrence is the one mail that was asked about.
#[test]
fn an_occurrence_called_off_is_asked_about_once() {
    let off = OccurrenceCalledOff {
        slot: slot(),
        row: Box::new(occurrence()),
    };
    let mail = InvitationToSend {
        occurrence: Some(off),
        ..InvitationToSend::new(&series(), OfferedMail::Cancel)
    };
    let guests = series().attendees;
    let plan = invitation_plan(&series(), &guests, &[], mail.send());
    assert!(!plan[0].occurrences.is_empty(), "{plan:?}");
    assert!(words::ask_own_mails(&mail, &plan, &Answers::new()).is_ok());
}

/// Where every version of the series leaves something out, each is named.
#[test]
fn no_version_of_a_series_goes_without_a_word() {
    let ana = MailPlan {
        left_out: vec![on(17), on(24)],
        ..to_ana()
    };
    assert_eq!(
        own_mails(OfferedMail::Invite, &[to_lea(), ana]).unwrap(),
        "Lea bekommt eine eigene Fassung der Serie, ohne den Termin am 17. August 2026. Ana \
         bekommt eine eigene Fassung der Serie, ohne die Termine am 17. August 2026 und \
         24. August 2026. Die Mails öffnen sich nacheinander."
    );
}

/// Whoever agreed to one plan did not agree to another.
#[test]
fn another_plan_is_asked_about_again() {
    let mail = InvitationToSend::new(&series(), OfferedMail::Invite);
    let asked =
        |plan: &[MailPlan], answers: &Answers| match words::ask_own_mails(&mail, plan, answers) {
            Ok(()) => None,
            Err(Halt::Ask(question)) => Some(question),
            Err(halt) => panic!("no question: {halt:?}"),
        };
    let question = asked(&[to_ana(), to_lea()], &Answers::new()).unwrap();
    let agreed = Answers::from([(question.id.clone(), question.choices[0].id.clone())]);
    assert!(asked(&[to_ana(), to_lea()], &agreed).is_none());
    assert!(asked(&[to_ana(), to_bo_and_carl()], &agreed).is_some());
}

#[test]
fn each_mail_is_said_by_whom_it_goes_to() {
    let of = |mail: MailPlan, handed: Handed| MailHanded { mail, handed };
    let saved = Handed::Saved {
        path: "C:/invite.ics".into(),
    };
    let told = |mails: &[MailHanded]| {
        let Outcome { said, stands } = mails_handed(mails);
        (german(&said), stands)
    };
    // One alone says just itself.
    assert_eq!(
        told(&[of(to_bo_and_carl(), Handed::Taken)]),
        (
            "Die Einladung ist an dein Mailprogramm übergeben.".into(),
            Stands::Whole
        )
    );
    assert_eq!(
        told(&[
            of(to_ana(), Handed::Taken),
            of(to_bo_and_carl(), saved),
            of(to_lea(), Handed::Abandoned),
        ]),
        (
            "Die Einladung ist an dein Mailprogramm übergeben. An bo@example.org und Carl, für \
             den Termin am 24. August 2026: Kein Mailprogramm hat die Einladung angenommen. Die \
             Datei liegt unter C:/invite.ics. An Lea, ohne den Termin am 17. August 2026: Die \
             Mail wurde nicht verschickt."
                .into(),
            Stands::Whole
        )
    );
}

/// Only where one failed and none got anywhere it can be tried again as a whole.
#[test]
fn what_failed_can_be_sent_again() {
    let failed = || Handed::Failed {
        message: "disk full".into(),
    };
    let of = |handed: [Handed; 2]| {
        let [first, second] = handed;
        let mails = [(to_ana(), first), (to_lea(), second)];
        let mails = mails.map(|(mail, handed)| MailHanded { mail, handed });
        mails_handed(&mails).stands
    };
    assert_eq!(of([failed(), failed()]), Stands::Nothing);
    assert_eq!(of([failed(), Handed::Unsupported]), Stands::Nothing);
    assert_eq!(of([Handed::Abandoned, failed()]), Stands::Nothing);
    assert_eq!(of([Handed::Sent, failed()]), Stands::Partly);
    assert_eq!(of([Handed::Sent, Handed::Abandoned]), Stands::Whole);
    let alone = mails_handed(&[MailHanded {
        mail: to_ana(),
        handed: failed(),
    }]);
    let said = german(&alone.said);
    assert!(
        said.starts_with("Die Einladung konnte nicht verschickt werden: "),
        "{said}"
    );
    assert!(said.contains("disk full"), "{said}");
}

/// Which of several mails opens: a cancellation among them is called one.
#[test]
fn the_next_mail_says_what_it_is() {
    let of = |offer, mail: &MailPlan| {
        let send = InvitationToSend::new(&series(), offer);
        let NextMail { title, text } = words::next_mail(&send, mail, 2, 3);
        [title, text].map(|it| german(&it))
    };
    assert_eq!(
        of(OfferedMail::Update, &to_ana()),
        ["Aktualisierung verschicken", "Mail 2 von 3. An Ana."]
    );
    let cut = MailPlan {
        cancel: true,
        ..to_bo_and_carl()
    };
    let to = "An bo@example.org und Carl, für den Termin am 24. August 2026.";
    assert_eq!(
        of(OfferedMail::Update, &cut),
        [
            "Absage verschicken".to_owned(),
            format!("Mail 2 von 3, eine Absage. {to}")
        ]
    );
    assert_eq!(
        of(OfferedMail::Cancel, &cut),
        [
            "Absage verschicken".to_owned(),
            format!("Mail 2 von 3. {to}")
        ]
    );
}

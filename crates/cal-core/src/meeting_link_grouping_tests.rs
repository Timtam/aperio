//! Which meeting belongs to which appointment ([`find_meeting_link_pairs`]).

use super::*;
use crate::EventGroupMember;

/// A real-shaped Webex join link: `j.php?MTID=` is what the detector accepts, and it reads
/// the same in all 26 languages of the invitation template.
const LINK: &str = "https://example.webex.com/example/j.php?MTID=m1234abcd";

const MEETING: Id = ("acc::meetings", "m1");
const AT_WORK: Id = ("work", "e1");
const PRIVATE: Id = ("private", "e2");

/// A calendar and an event in it.
type Id = (&'static str, &'static str);

fn row((calendar, id): Id, url: Option<&str>) -> LinkableEvent {
    LinkableEvent {
        calendar_id: calendar.into(),
        series_id: id.into(),
        location: url.map(str::to_owned),
        description: None,
        recurs: false,
    }
}

/// Rows that all carry [`LINK`].
fn linked<const N: usize>(ids: [Id; N]) -> Vec<LinkableEvent> {
    ids.map(|id| row(id, Some(LINK))).into()
}

fn group<const N: usize>(name: &str, members: [Id; N]) -> EventGroup {
    let at = "2026-01-01T00:00:00Z";
    EventGroup {
        id: name.into(),
        created_at: at.into(),
        updated_at: at.into(),
        members: members
            .map(|(calendar, id)| EventGroupMember {
                calendar_id: calendar.into(),
                event_id: id.into(),
                title: id.into(),
                starts_at: "2026-01-01T09:00:00Z".into(),
                added_at: at.into(),
            })
            .into(),
    }
}

fn decline(a: Id, b: Id) -> SuggestionDecline {
    SuggestionDecline {
        calendar_a: a.0.into(),
        event_a: a.1.into(),
        calendar_b: b.0.into(),
        event_b: b.1.into(),
        declined_at: "2026-01-01T00:00:00Z".into(),
        cleared_at: None,
    }
}

/// The pairs, each as the ids of its two rows.
fn pairs(
    events: &[LinkableEvent],
    groups: &[EventGroup],
    declines: &[SuggestionDecline],
) -> Vec<(String, String)> {
    find_meeting_link_pairs(events, groups, declines)
        .into_iter()
        .map(|pair| {
            (
                events[pair.meeting].series_id.clone(),
                events[pair.event].series_id.clone(),
            )
        })
        .collect()
}

fn of(meeting: &str, event: &str) -> Vec<(String, String)> {
    vec![(meeting.into(), event.into())]
}

#[test]
fn a_meeting_belongs_to_the_appointment_with_its_link() {
    assert_eq!(pairs(&linked([MEETING, AT_WORK]), &[], &[]), of("m1", "e1"));
}

/// The very reason the meetings calendar exists: it stays visible on its own.
#[test]
fn a_meeting_without_an_appointment_is_left_alone() {
    assert_eq!(pairs(&linked([MEETING]), &[], &[]), []);
    let without_links = [row(AT_WORK, None), row(PRIVATE, None)];
    assert_eq!(pairs(&without_links, &[], &[]), []);
}

/// A standing room reused by two unrelated entries: the link is a resemblance then, no
/// identity.
#[test]
fn a_link_of_more_than_one_appointment_says_nothing() {
    let rows = linked([MEETING, AT_WORK, PRIVATE]);
    assert_eq!(pairs(&rows, &[], &[]), []);

    // Copies the reader declared one appointment are one: the meeting joins their group.
    let copies = [group("copies", [AT_WORK, PRIVATE])];
    assert_eq!(pairs(&rows, &copies, &[]), of("m1", "e1"));

    // Appointments are counted, the ones beyond the group not left out.
    let one_more = linked([MEETING, AT_WORK, PRIVATE, ("somebody-else", "e3")]);
    assert_eq!(pairs(&one_more, &copies, &[]), []);
}

#[test]
fn two_meetings_with_one_link_say_nothing() {
    let rows = linked([("a::meetings", "m1"), ("b::meetings", "m2"), AT_WORK]);
    assert_eq!(pairs(&rows, &[], &[]), []);
}

/// The appointment it is grouped with need not be in view: another one with its link would
/// be merged into the group, or not, by the calendars that happen to be switched on.
#[test]
fn a_meeting_that_has_its_appointment_gets_no_other() {
    let groups = [group("theirs", [MEETING, AT_WORK])];
    assert_eq!(pairs(&linked([MEETING, AT_WORK]), &groups, &[]), []);
    assert_eq!(pairs(&linked([MEETING, PRIVATE]), &groups, &[]), []);
}

#[test]
fn an_appointment_in_a_group_takes_its_meeting_along() {
    let groups = [group("copies", [AT_WORK, ("private", "e9")])];
    assert_eq!(
        pairs(&linked([MEETING, AT_WORK]), &groups, &[]),
        of("m1", "e1")
    );
}

/// `group_events` refuses that too: which of two claims holds cannot be told from here.
#[test]
fn two_groups_are_never_merged() {
    let groups = [
        group("one", [MEETING, ("other", "x")]),
        group("two", [AT_WORK, ("other", "y")]),
    ];
    assert_eq!(pairs(&linked([MEETING, AT_WORK]), &groups, &[]), []);
}

/// Webex lists a recurring meeting as one row per occurrence, each with an id of its own:
/// without this the group would grow by one member every morning.
#[test]
fn a_group_gets_one_meeting_of_an_account() {
    let rows = linked([("acc::meetings", "m-tuesday"), AT_WORK]);
    let groups = [group("theirs", [AT_WORK, ("acc::meetings", "m-monday")])];
    assert_eq!(pairs(&rows, &groups, &[]), []);
}

#[test]
fn a_refused_pair_is_not_made_again() {
    let rows = linked([MEETING, AT_WORK]);
    assert_eq!(pairs(&rows, &[], &[decline(MEETING, AT_WORK)]), []);
    assert_eq!(pairs(&rows, &[], &[decline(AT_WORK, MEETING)]), []);
}

/// Taking a meeting out of a group writes a refusal against every member it left, and a
/// copy added later has none of its own.
#[test]
fn a_refusal_covers_every_copy_of_the_appointment() {
    let copies = [group("copies", [AT_WORK, PRIVATE])];
    for refused in [AT_WORK, PRIVATE] {
        let declines = [decline(MEETING, refused)];
        let all = linked([MEETING, AT_WORK, PRIVATE]);
        assert_eq!(pairs(&all, &copies, &declines), [], "{refused:?}");
        // The copy the refusal names need not be in view.
        assert_eq!(pairs(&linked([MEETING, PRIVATE]), &copies, &declines), []);
    }
}

/// A refusal says something about two events, never about one of them alone.
#[test]
fn a_refusal_of_another_pair_blocks_nothing() {
    let rows = linked([MEETING, AT_WORK]);
    for other in [
        decline(MEETING, ("private", "someone-else")),
        decline(("acc::meetings", "m-other"), AT_WORK),
        SuggestionDecline {
            cleared_at: Some("2026-02-01T00:00:00Z".into()),
            ..decline(MEETING, AT_WORK)
        },
    ] {
        assert_eq!(pairs(&rows, &[], &[other]), of("m1", "e1"));
    }
}

/// A view of days has a row for each occurrence: one appointment all the same, in the week
/// as on the day.
#[test]
fn an_appointment_listed_several_times_is_one() {
    let rows = linked([MEETING, AT_WORK, MEETING, AT_WORK, MEETING, AT_WORK]);
    assert_eq!(pairs(&rows, &[], &[]), of("m1", "e1"));
}

/// A group's members are series, and a meeting row names none: on every day but one the
/// group would claim a copy that is not there.
#[test]
fn a_repeating_appointment_is_left_alone() {
    let weekly = LinkableEvent {
        recurs: true,
        ..row(AT_WORK, Some(LINK))
    };
    assert_eq!(pairs(&[row(MEETING, Some(LINK)), weekly], &[], &[]), []);
}

/// The host's case is noise, the query is not: the meeting's id and password stand there.
#[test]
fn a_link_is_the_same_in_another_spelling_of_its_host() {
    let with = |url: &str| {
        pairs(
            &[row(MEETING, Some(url)), row(AT_WORK, Some(LINK))],
            &[],
            &[],
        )
    };
    assert_eq!(
        with("https://Example.Webex.com/example/j.php?MTID=m1234abcd"),
        of("m1", "e1")
    );
    assert_eq!(
        with("https://example.webex.com/example/j.php?MTID=mZZZZ"),
        []
    );
}

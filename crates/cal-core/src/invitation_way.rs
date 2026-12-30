//! Who sends the invitations of an event: its calendar's provider, or you, as a file from
//! your own mail program (DESIGN-invitation-file.md, E1, E5, E6).

use serde::{Deserialize, Serialize};

use crate::attendee_notice::{by_service, NoticeCalendar, NoticeEvent};
use crate::message::{key, Sentence};
use crate::question::{Choices, Question, Sure};

/// Who sends a meeting's invitations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum InvitationWay {
    /// The calendar's provider.
    Provider,
    /// You, as a file from your own mail program.
    File,
}

/// What decides it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inviting<'a> {
    /// The calendar the event is saved in.
    pub calendar: Option<&'a NoticeCalendar>,
    /// The event as it was opened. None for a new one.
    pub original: Option<&'a NoticeEvent>,
    /// It stays in the calendar it was opened in.
    pub stays: bool,
    /// Only one occurrence of a series is saved.
    pub is_occurrence: bool,
    /// What was chosen here.
    pub picked: Option<InvitationWay>,
    /// What was chosen for this calendar last.
    pub last: Option<InvitationWay>,
}

impl Inviting<'_> {
    /// The ways there are. None for what somebody else organizes: those invitations are not
    /// yours to send.
    #[must_use]
    pub fn offered(&self) -> Vec<InvitationWay> {
        let is_theirs = self.original.is_some_and(|event| event.organized_elsewhere);
        let Some(calendar) = self.calendar.filter(|_| !is_theirs) else {
            return Vec::new();
        };
        let ways = [
            (InvitationWay::Provider, calendar.supports_scheduling),
            (InvitationWay::File, calendar.invites_by_file),
        ];
        let mut ways: Vec<_> = ways.iter().filter(|it| it.1).map(|it| it.0).collect();
        if self.is_occurrence {
            // The way belongs to its series. One that went another would read back as the
            // series', and mail its guests with the next save.
            let of_series = match self.original.is_some_and(|event| event.invites_by_file) {
                true => InvitationWay::File,
                false => InvitationWay::Provider,
            };
            match ways.contains(&of_series) {
                true => ways = vec![of_series],
                false => ways.truncate(1),
            }
        }
        ways
    }

    /// The way an event that was saved with guests went.
    fn settled(&self) -> Option<InvitationWay> {
        let original = self.original.filter(|event| !event.attendees.is_empty())?;
        Some(match original.invites_by_file {
            true => InvitationWay::File,
            false => InvitationWay::Provider,
        })
    }

    /// The way a save goes now. One saved with guests keeps its own in its calendar, even
    /// where that offers only the other.
    #[must_use]
    pub fn way(&self) -> Option<InvitationWay> {
        let settled = self.settled();
        if self.stays && self.picked.is_none() && settled.is_some() {
            return settled;
        }
        let ways = self.offered();
        let wanted = self.picked.or(settled).or(self.last);
        let wanted = wanted.filter(|way| ways.contains(way));
        wanted.or_else(|| ways.first().copied())
    }

    /// Whether you send them yourself. Also where this save takes the last guest away: the
    /// provider was told of none of them.
    #[must_use]
    pub fn is_by_file(&self, guests: &[String]) -> bool {
        let was = self.original.is_some_and(|event| event.invites_by_file);
        self.way() == Some(InvitationWay::File) && (was || !guests.is_empty())
    }

    /// Whether there is something to choose.
    #[must_use]
    pub fn is_asked(&self, guests: &[String]) -> bool {
        self.offered().len() > 1 && !guests.is_empty()
    }

    /// The way to remember for its calendar: one somebody chose, not the one a meeting kept.
    #[must_use]
    pub fn chosen(&self, guests: &[String]) -> Option<InvitationWay> {
        let is_yours = self.picked.is_some() || self.settled().is_none();
        self.way().filter(|_| is_yours && self.is_asked(guests))
    }
}

impl InvitationWay {
    /// What it is called where `calendar` offers it.
    pub(crate) fn label(self, calendar: Option<&NoticeCalendar>) -> Sentence {
        match self {
            Self::Provider => by_service("dialogs.event.invitationWay.byProvider", calendar),
            Self::File => key("dialogs.event.invitationWay.byFile"),
        }
    }
}

/// The question before `original` is no longer invited to by its provider. One that mails
/// every change cancels it for its guests then (rounds 3 and 4 of `icloud-invite`). `from` is
/// the calendar it is stored in, wherever it goes: the cancellation comes from there.
pub(crate) fn ask_own_way(
    from: Option<&NoticeCalendar>,
    original: Option<&NoticeEvent>,
) -> Option<Question> {
    let from = from.filter(|calendar| calendar.always_notifies_attendees)?;
    let original = original.filter(|event| !event.attendees.is_empty())?;
    if original.invites_by_file {
        return None;
    }
    let word = |name: &str| key(format!("dialogs.event.invitationWay.{name}"));
    let text = by_service("dialogs.event.invitationWay.confirmCancel", Some(from));
    let asks = Sure::ask(word("confirmTitle"), text);
    let asks = asks.or(Sure.taking(word("confirmYes")));
    Some(asks.or_leave(word("confirmNo")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;
    use InvitationWay::{File, Provider};

    fn guests(some: &[&str]) -> Vec<String> {
        some.iter().map(|one| (*one).to_owned()).collect()
    }

    fn calendar(provider: bool, file: bool) -> NoticeCalendar {
        NoticeCalendar {
            supports_scheduling: provider,
            invites_by_file: file,
            ..NoticeCalendar::default()
        }
    }

    fn meeting(by_file: bool) -> NoticeEvent {
        NoticeEvent {
            attendees: guests(&["ada@example.com"]),
            invites_by_file: by_file,
            ..NoticeEvent::default()
        }
    }

    #[test]
    fn a_calendar_offers_what_it_can() {
        let offered = |provider, file| {
            let calendar = calendar(provider, file);
            let inviting = Inviting {
                calendar: Some(&calendar),
                ..Inviting::default()
            };
            inviting.offered()
        };
        assert_eq!(offered(true, true), [Provider, File]);
        assert_eq!(offered(true, false), [Provider]);
        assert_eq!(offered(false, true), [File]);
        assert_eq!(offered(false, false), []);
        assert_eq!(Inviting::default().offered(), [], "not listed yet");
    }

    #[test]
    fn the_invitations_of_somebody_else_are_not_yours_to_send() {
        let calendar = calendar(true, true);
        let theirs = NoticeEvent {
            organized_elsewhere: true,
            ..meeting(false)
        };
        let inviting = Inviting {
            calendar: Some(&calendar),
            original: Some(&theirs),
            ..Inviting::default()
        };
        assert_eq!(inviting.offered(), []);
        assert!(!inviting.is_asked(&theirs.attendees));
    }

    #[test]
    fn a_new_one_goes_as_the_last_one_there() {
        let both = calendar(true, true);
        let mut inviting = Inviting {
            calendar: Some(&both),
            ..Inviting::default()
        };
        assert_eq!(inviting.way(), Some(Provider));
        inviting.last = Some(File);
        assert_eq!(inviting.way(), Some(File));
        let provider = calendar(true, false);
        inviting.calendar = Some(&provider);
        assert_eq!(inviting.way(), Some(Provider), "no file there");
        inviting.calendar = None;
        assert_eq!(inviting.way(), None);
    }

    #[test]
    fn a_saved_meeting_keeps_its_way_until_you_choose_or_move_it() {
        let file = calendar(false, true);
        let by_provider = meeting(false);
        let mut inviting = Inviting {
            calendar: Some(&file),
            original: Some(&by_provider),
            stays: true,
            last: Some(File),
            ..Inviting::default()
        };
        assert_eq!(inviting.way(), Some(Provider), "its calendar offers none");
        inviting.stays = false;
        assert_eq!(inviting.way(), Some(File));
        let both = calendar(true, true);
        inviting.calendar = Some(&both);
        assert_eq!(inviting.way(), Some(Provider));
        inviting.picked = Some(File);
        inviting.stays = true;
        assert_eq!(inviting.way(), Some(File));
    }

    #[test]
    fn an_occurrence_goes_the_way_of_its_series() {
        let both = calendar(true, true);
        let by_file = meeting(true);
        let mut inviting = Inviting {
            calendar: Some(&both),
            original: Some(&by_file),
            is_occurrence: true,
            picked: Some(Provider),
            ..Inviting::default()
        };
        assert_eq!(inviting.offered(), [File]);
        assert_eq!(inviting.way(), Some(File));
        let provider = calendar(true, false);
        inviting.calendar = Some(&provider);
        assert_eq!(inviting.offered(), [Provider]);
    }

    #[test]
    fn a_file_is_for_guests_there_are_or_were() {
        let both = calendar(true, true);
        let mut inviting = Inviting {
            calendar: Some(&both),
            picked: Some(File),
            ..Inviting::default()
        };
        let one = guests(&["ada@example.com"]);
        assert!(inviting.is_by_file(&one));
        assert!(!inviting.is_by_file(&[]));
        assert!(inviting.is_asked(&one) && !inviting.is_asked(&[]));
        let by_file = meeting(true);
        inviting.original = Some(&by_file);
        assert!(inviting.is_by_file(&[]), "the last guest is taken away");
    }

    #[test]
    fn only_a_way_somebody_chose_is_remembered() {
        let both = calendar(true, true);
        let one = guests(&["ada@example.com"]);
        let mut inviting = Inviting {
            calendar: Some(&both),
            ..Inviting::default()
        };
        assert_eq!(inviting.chosen(&one), Some(Provider));
        assert_eq!(inviting.chosen(&[]), None, "nobody was asked");
        let by_file = meeting(true);
        inviting.original = Some(&by_file);
        inviting.stays = true;
        assert_eq!(inviting.chosen(&one), None, "it kept its own");
        inviting.picked = Some(Provider);
        assert_eq!(inviting.chosen(&one), Some(Provider));
    }

    #[test]
    fn it_is_asked_where_the_provider_cancels() {
        let icloud = NoticeCalendar {
            always_notifies_attendees: true,
            notifier_name: Some("iCloud".into()),
            ..calendar(true, true)
        };
        let asked = ask_own_way(Some(&icloud), Some(&meeting(false))).unwrap();
        assert_eq!(
            say("de", &asked.text),
            "iCloud schickt den Gästen beim Umstellen eine Absage. Deine Einladung als Datei \
             lädt sie danach neu ein. Trotzdem umstellen?"
        );
        let quiet = calendar(true, true);
        let empty = NoticeEvent::default();
        assert_eq!(ask_own_way(Some(&icloud), Some(&meeting(true))), None);
        assert_eq!(ask_own_way(Some(&icloud), Some(&empty)), None);
        assert_eq!(ask_own_way(Some(&icloud), None), None);
        assert_eq!(ask_own_way(Some(&quiet), Some(&meeting(false))), None);
        assert_eq!(ask_own_way(None, Some(&meeting(false))), None);
    }

    #[test]
    fn the_provider_is_called_by_its_name() {
        let named = NoticeCalendar {
            notifier_name: Some(" iCloud ".into()),
            ..NoticeCalendar::default()
        };
        let said = |way: InvitationWay, calendar| say("de", &way.label(calendar).into());
        assert_eq!(said(Provider, Some(&named)), "Einladung durch iCloud");
        let unnamed = "Einladung durch den Kalenderserver";
        assert_eq!(said(Provider, None), unnamed);
        assert_eq!(said(File, Some(&named)), "Einladung selbst verschicken");
    }
}

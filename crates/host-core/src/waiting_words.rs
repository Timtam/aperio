//! What is said of a save or a deletion that waits (`DESIGN-write-operations.md`
//! §9.4.7): that it is kept, and what it waits for.

use std::collections::{BTreeMap, BTreeSet};

use cal_core::message::{key, Message, Sentence};
use cal_core::operation::{is_leaving, mail_before, Hold, OperationState, PendingMark};
use cal_core::{Contact, Event, Task, WriteLeftover};
use serde::Deserialize;

use crate::accounts::AccountsRepo;
use crate::db::SharedConn;
use crate::operations::{Operations, PendingChange, PendingChanges, SeriesSince};

/// Something you saved or deleted, as its write gave it back.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct SavedItem {
    pub id: String,
    /// The id it had until its provider named it.
    #[serde(default)]
    pub was: Option<String>,
    /// Its list, contact book or calendar.
    pub container_id: String,
    pub title: String,
    #[serde(default)]
    pub pending: Option<PendingMark>,
    /// It is one occurrence of a series, apart from it.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub is_occurrence: bool,
}

impl From<&Event> for SavedItem {
    fn from(event: &Event) -> Self {
        Self {
            id: event.id.clone(),
            was: event.was.clone(),
            container_id: event.calendar_id.clone(),
            title: event.title.clone(),
            pending: event.pending,
            is_occurrence: matches!(cal_core::split_override_id(&event.id), Ok(Some(_))),
        }
    }
}

impl From<&Task> for SavedItem {
    fn from(task: &Task) -> Self {
        Self {
            id: task.id.clone(),
            was: task.was.clone(),
            container_id: task.list_id.clone(),
            title: task.title.clone(),
            pending: task.pending,
            is_occurrence: false,
        }
    }
}

impl From<&Contact> for SavedItem {
    fn from(contact: &Contact) -> Self {
        Self {
            id: contact.id.clone(),
            was: contact.was.clone(),
            container_id: contact.list_id.clone(),
            title: contact.display_name.clone(),
            pending: contact.pending,
            is_occurrence: false,
        }
    }
}

impl SavedItem {
    /// Whether something of it is still to be sent. A change that failed is not, and
    /// says nothing of the save that just came through.
    pub fn waits(&self) -> bool {
        self.pending
            .is_some_and(|mark| mark != PendingMark::NotSaved)
    }

    /// Whether you are asked about it.
    fn asks(&self) -> bool {
        matches!(
            self.pending,
            Some(PendingMark::Question | PendingMark::DeletionQuestion)
        )
    }
}

/// What the sentences know of the changes that wait.
#[derive(Default)]
pub struct WaitingFacts {
    list: PendingChanges,
    /// The accounts' names, by their ids.
    names: BTreeMap<String, String>,
}

/// Why several changes wait.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    Question,
    Paused,
    SignIn,
    OldCalendar,
    Series,
    Answers,
}

impl WaitingFacts {
    /// What is known now. What cannot be read is left out: the save is kept either way,
    /// and the sentences only name less.
    pub fn read(operations: &Operations, db: &SharedConn) -> Self {
        let list = operations.list().unwrap_or_else(|err| {
            tracing::warn!(%err, "the pending changes could not be read to name what is waited for");
            PendingChanges::default()
        });
        let accounts = AccountsRepo::new(db).list().unwrap_or_else(|err| {
            tracing::warn!(%err, "the accounts could not be read to name what is waited for");
            Vec::new()
        });
        let names = accounts.into_iter().map(|a| (a.id, a.display_name));
        Self {
            list,
            names: names.collect(),
        }
    }

    /// The open changes of `item`.
    fn open_of(&self, item: &SavedItem) -> Vec<&PendingChange> {
        let is_its = |change: &&PendingChange| {
            change.item_id.as_deref() == Some(item.id.as_str())
                && change.list_id == item.container_id
                && matches!(
                    change.state,
                    OperationState::Waiting | OperationState::Sending | OperationState::Question
                )
        };
        self.list.changes.iter().filter(is_its).collect()
    }

    /// Those of its changes that wait for something themselves: one behind another change
    /// of its item waits for that one alone.
    fn first_of(&self, item: &SavedItem) -> Vec<&PendingChange> {
        let open = self.open_of(item);
        let own: Vec<_> = open.iter().filter(|c| !c.behind_another).copied().collect();
        match own.is_empty() {
            true => open,
            false => own,
        }
    }

    /// What a change waits for; what needs you comes before what does not.
    fn reason_of(&self, change: &PendingChange) -> Reason {
        let mut lanes = self.list.accounts.iter();
        let lane = lanes.find(|lane| lane.account_id == change.account_id);
        if lane.is_some_and(|lane| lane.paused) {
            return Reason::Paused;
        }
        if change.since == Some(SeriesSince::Unread) {
            return match change.of_split {
                true => Reason::Series,
                false => Reason::OldCalendar,
            };
        }
        let hold = lane.and_then(|lane| lane.hold);
        match [hold, change.hold].contains(&Some(Hold::SignIn)) {
            true => Reason::SignIn,
            false => Reason::Answers,
        }
    }

    /// What `items` wait for, as the end of a sentence ("as soon as Google answers"), and
    /// the account's name where it is one that is known.
    fn until(&self, items: &[&SavedItem]) -> (Option<&str>, Sentence) {
        let mut accounts = BTreeSet::new();
        let mut reasons = BTreeSet::new();
        for item in items {
            if item.asks() {
                reasons.insert(Reason::Question);
            }
            for change in self.first_of(item) {
                accounts.insert(change.account_id.as_str());
                if !item.asks() {
                    reasons.insert(self.reason_of(change));
                }
            }
        }
        let say = |why: &str| key(format!("pendingChanges.until.{why}"));
        let mut reasons = reasons.into_iter();
        let reason = reasons.next();
        // Several reasons, or one that several accounts have each by itself: no sentence
        // names one that holds for all.
        if reasons.next().is_some() {
            return (None, say("mixed"));
        }
        if reason == Some(Reason::Question) {
            return (None, say("question"));
        }
        if accounts.len() > 1 {
            let answers = reason == Some(Reason::Answers);
            return (None, say(if answers { "several" } else { "mixed" }));
        }
        let name = accounts.first().and_then(|id| self.names.get(*id));
        let Some(name) = name else {
            return (None, say("unknown"));
        };
        let named = |why: &str| say(why).with("account", name.as_str());
        let until = match reason {
            Some(Reason::Paused) => named("paused"),
            Some(Reason::SignIn) => named("signIn"),
            Some(Reason::OldCalendar) => say("oldCalendar"),
            Some(Reason::Series) => say("series"),
            Some(Reason::Question | Reason::Answers) | None => named("answers"),
        };
        (Some(name), until)
    }

    /// That Aperio asks before `items` go out, as somebody gets mail with one of them;
    /// `None` where it does not, asks already, or they are on their way.
    fn mail_note(&self, items: &[&SavedItem]) -> Option<Sentence> {
        let open = items.iter().flat_map(|item| self.open_of(item));
        let mut mails = open.filter(|c| c.mails.is_some() && c.state == OperationState::Waiting);
        let last = mails.next_back()?;
        match items.len() > 1 {
            true => Some(key("pendingChanges.mail.before.many")),
            false => mail_before(last.kind, last.mails),
        }
    }

    /// What is said beside a save where some of `saved` wait: nothing where every one
    /// arrived. An action on several (`many`) says how many of them do.
    pub fn of_saved(&self, saved: &[SavedItem], many: bool) -> Message {
        // One saved twice, moved and then given another status, is one that waits.
        let mut last: Vec<&SavedItem> = Vec::new();
        for item in saved {
            let name = |item: &SavedItem| item.was.clone().unwrap_or_else(|| item.id.clone());
            match last.iter_mut().find(|had| name(had) == name(item)) {
                Some(had) => *had = item,
                None => last.push(item),
            }
        }
        last.retain(|item| item.waits());
        if last.is_empty() {
            return Message::default();
        }
        let (account, until) = self.until(&last);
        let unconfirmed: Vec<_> = last
            .iter()
            .filter(|item| item.pending == Some(PendingMark::Unconfirmed))
            .collect();
        let partly = |change: &PendingChange| {
            let reason = change.reason.as_ref();
            reason.and_then(|reason| reason.leftover) == Some(WriteLeftover::PartlySaved)
        };
        let is_partly = || {
            unconfirmed
                .iter()
                .any(|item| self.open_of(item).into_iter().any(partly))
        };
        let said =
            |which: &str| key(format!("pendingChanges.saved.{which}")).with("until", until.clone());
        // Of one that went out without a clear answer, "saved on this device" alone would
        // not be true.
        let said = match (unconfirmed.is_empty(), many, account) {
            (true, true, _) => said("many").with("count", last.len() as u32),
            (false, true, _) => said("manyUnsure").with("count", last.len() as u32),
            (true, false, Some(account)) => said("oneTo").with("account", account),
            (true, false, None) => said("one"),
            (false, false, _) if is_partly() => said("partly"),
            (false, false, _) => said("unsure"),
        };
        followed(said.into(), self.mail_note(&last))
    }

    /// What a deletion says where its item stands still, as `shown`: until it arrived
    /// (F1), or for good, as you saved it again meanwhile.
    pub fn of_deletion(&self, shown: &SavedItem) -> Message {
        let said = |which: &str| {
            key(format!("pendingChanges.saved.{which}")).with("title", shown.title.as_str())
        };
        if !is_leaving(shown.pending) {
            return said("keptAfterAll").into();
        }
        let (_, until) = self.until(&[shown]);
        let which = match shown.is_occurrence {
            true => "occurrenceDeletion",
            false => "deletion",
        };
        let said = said(which).with("until", until);
        followed(said.into(), self.mail_note(&[shown]))
    }
}

fn followed(message: Message, next: Option<Sentence>) -> Message {
    match next {
        Some(next) => message.then(next),
        None => message,
    }
}

#[cfg(test)]
mod tests {
    use cal_core::attendee::MailTo;
    use cal_core::message::spoken::say;
    use cal_core::operation::OperationKind;

    use super::*;
    use crate::operations::PendingAccount;

    fn item(id: &str, pending: PendingMark) -> SavedItem {
        SavedItem {
            id: id.into(),
            was: None,
            container_id: "l1".into(),
            title: "Einkaufen".into(),
            pending: Some(pending),
            is_occurrence: false,
        }
    }

    fn change(item: &str, account: &str) -> PendingChange {
        PendingChange {
            id: format!("op-{item}-{account}"),
            account_id: account.into(),
            account_name: None,
            list_id: "l1".into(),
            item_id: Some(item.into()),
            kind: OperationKind::EditTask,
            of_a_move: false,
            origin: None,
            since: None,
            state: OperationState::Waiting,
            title: "Einkaufen".into(),
            occurrence: None,
            what: None,
            reason: None,
            unsure: false,
            in_part: false,
            taken_back: false,
            account_changed: false,
            mails: None,
            asks_for_mail: false,
            behind_another: false,
            of_split: false,
            old_series: None,
            hold: None,
            next_at_ms: None,
            changed_at_ms: 0,
        }
    }

    fn lane(paused: bool, hold: Option<Hold>) -> PendingAccount {
        PendingAccount {
            account_id: "google".into(),
            paused,
            hold,
            next_at_ms: None,
        }
    }

    fn facts(accounts: Vec<PendingAccount>, changes: Vec<PendingChange>) -> WaitingFacts {
        let names = [("google", "Google"), ("work", "Arbeit")];
        WaitingFacts {
            list: PendingChanges { accounts, changes },
            names: names.map(|(id, name)| (id.into(), name.into())).into(),
        }
    }

    fn mailing(item: &str, kind: OperationKind, to: MailTo) -> PendingChange {
        PendingChange {
            kind,
            mails: Some(to),
            ..change(item, "google")
        }
    }

    /// German, and English has the same slots.
    fn spoken(message: Message) -> String {
        say("en", &message);
        say("de", &message)
    }

    fn one(facts: &WaitingFacts) -> String {
        spoken(facts.of_saved(&[item("t1", PendingMark::NotSent)], false))
    }

    const KEPT: &str = "Auf diesem Gerät gespeichert. Aperio schickt es an Google, ";

    #[test]
    fn nothing_is_said_where_everything_arrived() {
        let facts = facts(vec![], vec![change("t1", "google")]);
        let mut arrived = item("t1", PendingMark::NotSent);
        arrived.pending = None;
        assert_eq!(facts.of_saved(&[arrived], false), Message::default());
        // One that failed before says nothing of this save.
        let failed = item("t1", PendingMark::NotSaved);
        assert_eq!(facts.of_saved(&[failed], false), Message::default());
    }

    #[test]
    fn a_save_names_the_account_and_what_it_waits_for() {
        let of = |paused, hold, change| one(&facts(vec![lane(paused, hold)], vec![change]));
        let plain = || change("t1", "google");
        for hold in [None, Some(Hold::Offline), Some(Hold::Busy)] {
            assert_eq!(
                of(false, hold, plain()),
                format!("{KEPT}sobald Google antwortet.")
            );
        }
        let sign_in = "sobald du dich bei Google neu angemeldet hast.";
        assert_eq!(
            of(false, Some(Hold::SignIn), plain()),
            format!("{KEPT}{sign_in}")
        );
        // Stopped by you goes first: signing in again would not send it.
        let paused = of(true, Some(Hold::SignIn), plain());
        assert_eq!(paused, format!("{KEPT}sobald du Google fortsetzt."));

        // It is another account's calendar that a moved series is read in first.
        let unread = |of_split| PendingChange {
            since: Some(SeriesSince::Unread),
            hold: Some(Hold::SignIn),
            of_split,
            ..plain()
        };
        assert!(of(false, None, unread(true)).ends_with("sobald sich die Serie lesen lässt."));
        let old = of(false, None, unread(false));
        assert!(old.ends_with("sobald sich die Serie im alten Kalender lesen lässt."));
    }

    #[test]
    fn it_does_without_a_name_where_the_account_is_not_known() {
        let plain = "Auf diesem Gerät gespeichert. Aperio schickt es weiter, \
                     sobald der Anbieter antwortet.";
        let over = PendingChange {
            state: OperationState::Refused,
            ..change("t1", "google")
        };
        let elsewhere = PendingChange {
            list_id: "l9".into(),
            ..change("t1", "google")
        };
        for changes in [vec![], vec![over, elsewhere], vec![change("t1", "gone")]] {
            assert_eq!(one(&facts(vec![], changes)), plain);
        }
    }

    #[test]
    fn an_action_on_several_counts_what_waits() {
        let saved = [
            item("t1", PendingMark::NotSent),
            item("t2", PendingMark::NotSent),
        ];
        let both = |other| facts(vec![], vec![change("t1", "google"), change("t2", other)]);
        assert_eq!(
            spoken(both("google").of_saved(&saved, true)),
            "2 Änderungen sind bisher nur auf diesem Gerät gespeichert. \
             Aperio schickt sie weiter, sobald Google antwortet."
        );
        let two = spoken(both("work").of_saved(&saved, true));
        assert!(two.ends_with("sobald die Anbieter antworten."), "{two}");

        // Moved, and then given another status there: one that waits.
        let twice = [saved[0].clone(), saved[0].clone()];
        let said = spoken(both("google").of_saved(&twice, true));
        assert!(said.starts_with("1 Änderung ist"), "{said}");
        // It stood by the second time.
        let stands = SavedItem {
            id: "7".into(),
            was: Some("t1".into()),
            pending: None,
            ..saved[0].clone()
        };
        let facts = both("google");
        let said = facts.of_saved(&[saved[0].clone(), stands], false);
        assert_eq!(said, Message::default());
    }

    #[test]
    fn several_that_wait_for_different_things_name_none() {
        let saved = [
            item("t1", PendingMark::NotSent),
            item("t2", PendingMark::NotSent),
        ];
        let changes = vec![change("t1", "google"), change("t2", "work")];
        let paused = facts(vec![lane(true, None)], changes.clone());
        let mixed = "sobald es geht. Worauf sie warten";
        assert!(spoken(paused.of_saved(&saved, true)).contains(mixed));
        let asks = [item("t1", PendingMark::Question), saved[1].clone()];
        let facts = facts(vec![], changes);
        assert!(spoken(facts.of_saved(&asks, true)).contains(mixed));
        assert!(spoken(facts.of_saved(&asks[..1], false))
            .contains("sobald du unter „Ausstehende Änderungen“ entschieden hast"));
    }

    /// "Saved on this device" would not be true of it.
    #[test]
    fn one_without_a_clear_answer_is_not_called_saved_here() {
        let unsure = [item("t1", PendingMark::Unconfirmed)];
        let of = |change: PendingChange, many| {
            spoken(facts(vec![], vec![change]).of_saved(&unsure, many))
        };
        let plain = || change("t1", "google");
        assert_eq!(
            of(plain(), false),
            "Ob es angekommen ist, ist noch unklar. Aperio sieht nach, sobald Google antwortet."
        );
        let mut partly = plain();
        partly.reason = serde_json::from_value(serde_json::json!({
            "class": "network", "leftover": "partly-saved", "step": "assignees"
        }))
        .ok();
        assert!(partly.reason.is_some());
        assert!(of(partly, false).starts_with("Bisher ist nur ein Teil gespeichert."));
        assert!(of(plain(), true).starts_with("1 Änderung ist noch nicht bestätigt."));
    }

    #[test]
    fn a_change_behind_another_waits_for_that_one() {
        let behind = PendingChange {
            behind_another: true,
            since: Some(SeriesSince::Unread),
            ..change("t1", "google")
        };
        let facts = facts(vec![], vec![behind, change("t1", "google")]);
        assert_eq!(one(&facts), format!("{KEPT}sobald Google antwortet."));
    }

    #[test]
    fn a_deletion_that_waits_says_so_of_what_still_stands() {
        let delete = mailing("t1", OperationKind::DeleteEvent, MailTo::Guests);
        let facts = facts(vec![], vec![delete]);
        let leaving = item("t1", PendingMark::Deleting);
        assert_eq!(
            spoken(facts.of_deletion(&leaving)),
            "„Einkaufen“ wird gelöscht, sobald Google antwortet. Bevor Aperio den Termin beim \
             Anbieter löscht, fragt es dich, denn die Teilnehmer bekommen dann eine Absage."
        );
        let date = SavedItem {
            is_occurrence: true,
            ..leaving
        };
        assert!(spoken(facts.of_deletion(&date))
            .starts_with("Dieser Einzeltermin von „Einkaufen“ wird gelöscht"));
        // You saved it again meanwhile.
        let again = item("t1", PendingMark::NotSent);
        assert!(spoken(facts.of_deletion(&again)).starts_with("Du hast „Einkaufen“ inzwischen"));
    }

    #[test]
    fn that_somebody_gets_mail_is_said_once() {
        let changes = ["t1", "t2"].map(|id| mailing(id, OperationKind::EditEvent, MailTo::Guests));
        let facts = facts(vec![], changes.into());
        let note = "Bevor Aperio die Änderung sendet, fragt es dich";
        assert!(one(&facts).contains(note));
        let saved = ["t1", "t2"].map(|id| item(id, PendingMark::NotSent));
        let said = spoken(facts.of_saved(&saved, true));
        assert!(said.ends_with("Wo Teilnehmer dazu Post bekommen, fragt Aperio dich vorher."));
        assert!(!said.contains(note));
    }
}

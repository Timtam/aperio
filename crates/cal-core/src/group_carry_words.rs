//! What is asked before a change goes to the other copies of an appointment, and what is said
//! after ([`crate::group_carry`]).
//!
//! The question names every copy that does not simply follow, with the reason, so that
//! nothing it said has to be repeated afterwards. Only what came otherwise is reported.

use chrono::{DateTime, Utc};

use crate::attendee_notice::{change_notice_words, AttendeeNotice, NoticeCalendar};
use crate::failure_words::{loss_words, LeavesSeries, LossAccepted, LossWords};
use crate::group_carry::{
    CarriedZone, CarryField, Carrying, CopyGets, Reach, Stays, Write, ZoneCarryRefusal,
    ZoneRefused, ZonesTaken,
};
use crate::message::{key, words, Message, Sentence, Slot};
use crate::question::{Agree, Ahead, Answers, Choice, Choices, Question};
use crate::zone_list::zone_city;
use crate::{named_clock, one_clock, SeriesLoss};

/// Another copy, and what can be done with it.
#[derive(Clone, Debug)]
pub struct Named {
    pub calendar: String,
    /// Who tells its guests.
    pub told_by: NoticeCalendar,
    pub other: Other,
}

#[derive(Clone, Debug)]
pub enum Other {
    /// Its calendar can only be read.
    ReadOnly,
    /// Somebody else organizes it.
    Theirs,
    Gets(Box<CopyGets>),
}

impl Named {
    /// Something is written for it.
    pub fn is_target(&self) -> bool {
        match &self.other {
            Other::Gets(gets) => !matches!(gets.write, Write::Nothing | Write::Stays(_)),
            Other::ReadOnly | Other::Theirs => false,
        }
    }

    fn notice(&self) -> AttendeeNotice {
        match &self.other {
            Other::Gets(gets) => gets.notice(&self.told_by),
            Other::ReadOnly | Other::Theirs => AttendeeNotice::None,
        }
    }
}

fn of(word: &str) -> Sentence {
    key(format!("dialogs.eventGroupCarry.{word}"))
}

fn copy_in(word: &str, calendar: &str) -> Sentence {
    of(word).with("calendar", calendar)
}

/// The calendars, each once.
fn calendars<'a>(names: impl Iterator<Item = &'a str>) -> Vec<Slot> {
    let mut once: Vec<&str> = Vec::new();
    for name in names {
        if !once.contains(&name) {
            once.push(name);
        }
    }
    once.into_iter().map(Slot::from).collect()
}

/// A zone by its city; "UTC" for none and for one nobody knows, as it is read as that.
fn city(zone: Option<&str>) -> String {
    named_clock(zone).map_or_else(|| "UTC".to_owned(), zone_city)
}

/// Whether the change goes to the other copies, too: what it changes for them, and what it
/// does not.
///
/// `None` where there is nothing to ask or to tell. Nobody is interrupted only to hear that
/// a copy cannot be written: that is told along with what can, or where a zone was changed,
/// as that copy takes place at another time then.
///
/// The guests of a copy count as where an event is dragged ([`tells_of_move`]): where its
/// provider tells them by itself, that is said, and where it can, it is a choice of its own
/// ([`tells_guests`]).
///
/// [`tells_of_move`]: crate::attendee_notice::tells_of_move
pub fn ask_carry(carrying: &Carrying<'_>, others: &[Named], then: Ahead) -> Option<Question> {
    if carrying.is_nothing() {
        return None;
    }
    let mut named = Vec::new();
    let mut is_told = carrying.has(CarryField::StartZone) || carrying.has(CarryField::EndZone);
    for copy in others {
        let said = carrying.words_of(copy);
        is_told |= !said.is_empty() && matches!(copy.other, Other::Gets(_));
        named.extend(said);
    }
    let title = of("title");
    let targets: Vec<&Named> = others.iter().filter(|copy| copy.is_target()).collect();
    if targets.is_empty() {
        let text = Message::from(of("nothingToCarry"));
        let text = named.iter().cloned().fold(text, Message::then);
        let is_worth_it = is_told && !named.is_empty();
        return is_worth_it.then(|| Question::to_read("carry", title, text));
    }
    let also = calendars(targets.iter().map(|copy| copy.calendar.as_str()));
    let also = of("alsoIn").with("calendars", also);
    let scope = match carrying.change.reach {
        Reach::Whole => None,
        Reach::Occurrence { .. } => Some(of("scopeOccurrence")),
        Reach::From { .. } => Some(of("scopeFuture")),
    };
    let asks = targets
        .iter()
        .filter(|it| it.notice() == AttendeeNotice::Offer);
    let asks = calendars(asks.map(|copy| copy.calendar.as_str()));
    let is_choice = !asks.is_empty();
    let guests = is_choice.then(|| of("guests").with("calendars", asks));
    let ask = of("message").with("fields", carrying.fields_by_name());
    let text = scope.into_iter().chain(named).chain(guests).chain([ask]);
    let text = text.fold(Message::from(also), Message::then);
    let yes = Agree {
        label: of(if is_choice { "carryTell" } else { "carry" }),
        destructive: false,
    };
    let question = Question::to_agree("carry", title, text, yes, then);
    let silently = is_choice.then(|| Choice {
        id: format!("silently {}", question.choices[0].id),
        label: of("carrySilently").into(),
        destructive: false,
    });
    let question = silently.into_iter().fold(question, Question::or);
    Some(question.or_leave(of("keep")))
}

/// Whether the guests that can be told are, as `question` of [`ask_carry`] was answered.
pub fn tells_guests(question: &Question, answers: &Answers) -> bool {
    match question.choices.as_slice() {
        [tell, _silently] => answers.get(&question.id) == Some(&tell.id),
        _ => false,
    }
}

impl Carrying<'_> {
    /// What does not simply follow in `copy`.
    fn words_of(&self, copy: &Named) -> Vec<Sentence> {
        let calendar = copy.calendar.as_str();
        let gets = match &copy.other {
            Other::ReadOnly => return vec![copy_in("skipped", calendar)],
            Other::Theirs => return vec![copy_in("skippedInvitation", calendar)],
            Other::Gets(gets) => gets,
        };
        let mut said = self.zone_words(calendar, &gets.zones);
        match &gets.write {
            Write::Stays(why) => said.push(self.stays_words(calendar, *why)),
            Write::Rest { lost, .. } if *lost > 0 => {
                said.push(copy_in("changedLost", calendar).with("count", *lost));
            }
            _ => {}
        }
        // Where that is a choice, it is asked for all of them at once.
        if let Some(who) = change_notice_words(Some(&copy.told_by), copy.notice()) {
            said.push(copy_in("inCalendar", calendar).with("said", who));
        }
        said
    }

    pub fn stays_words(&self, calendar: &str, why: Stays) -> Sentence {
        match why {
            Stays::NoOccurrence => {
                let from = matches!(self.change.reach, Reach::From { .. });
                copy_in(
                    if from {
                        "noOccurrenceFrom"
                    } else {
                        "noOccurrence"
                    },
                    calendar,
                )
            }
            Stays::RuleCannotMove(why) => {
                copy_in("shiftRefusedStays", calendar).with("reason", why.reason())
            }
            Stays::Unreadable => copy_in("unreadable", calendar),
        }
    }

    fn zone_words(&self, calendar: &str, zones: &ZonesTaken) -> Vec<Sentence> {
        match zones {
            ZonesTaken::AsItIs | ZonesTaken::Taken { days: 0 } => Vec::new(),
            ZonesTaken::Taken { days } => {
                let word = if *days < 0 {
                    "zoneDaysEarlier"
                } else {
                    "zoneDaysLater"
                };
                let count = u32::try_from(days.unsigned_abs()).unwrap_or(u32::MAX);
                let days = of("dayCount").with("count", count);
                vec![copy_in(word, calendar).with("days", days)]
            }
            ZonesTaken::Refused { why, times_stay } => {
                vec![self.refused_words(calendar, *why, *times_stay)]
            }
            ZonesTaken::OnDefault { zones, why } => {
                if self.is_its_clock(zones) {
                    return Vec::new();
                }
                let stands_on = match &zones.tzid {
                    Some(zone) => of("onDefaultZone").with("zone", city(Some(zone))),
                    None => of("onDefaultNone"),
                };
                vec![self.no_zone(calendar, *why, false), stands_on]
            }
        }
    }

    fn refused_words(&self, calendar: &str, why: ZoneRefused, times_stay: bool) -> Sentence {
        // One that got a time of day is told by the reason, as any other.
        let is_apart = !self.turns_timed();
        match why.reason {
            ZoneCarryRefusal::NotASeries if is_apart => {
                let keeps_times = times_stay && self.has_other_times();
                let word = if keeps_times {
                    "zoneNotASeriesTimes"
                } else {
                    "zoneNotASeries"
                };
                copy_in(word, calendar)
            }
            ZoneCarryRefusal::ASeries if is_apart => copy_in("zoneASeries", calendar),
            _ => self.no_zone(calendar, why, times_stay),
        }
    }

    fn no_zone(&self, calendar: &str, why: ZoneRefused, times_stay: bool) -> Sentence {
        let word = if times_stay {
            "zoneRefused"
        } else {
            "zoneRefusedOthers"
        };
        copy_in(word, calendar).with("reason", self.zone_reason(why))
    }

    fn zone_reason(&self, why: ZoneRefused) -> Sentence {
        let ZoneRefused { reason, rule } = why;
        let (tzid, end_tzid) = self.zone_names();
        let word = match reason {
            ZoneCarryRefusal::RuleCannotMove => {
                let rule = rule.map_or("unreadable", |rule| rule.word());
                let refused = key(format!("dialogs.moveScope.refusal.{rule}"));
                return refused.with("clock", city(tzid));
            }
            ZoneCarryRefusal::NotASeries => "not_a_series",
            ZoneCarryRefusal::ASeries => "a_series",
            ZoneCarryRefusal::AllDay => "all_day",
            ZoneCarryRefusal::ZonesReadOnly => "zones_read_only",
            ZoneCarryRefusal::CarvedOut => "carved_out",
            ZoneCarryRefusal::OccurrenceZone => "occurrence_zone",
            ZoneCarryRefusal::ZoneNotStorable => "zone_not_storable",
            ZoneCarryRefusal::EndZoneNotStorable => "end_zone_not_storable",
            ZoneCarryRefusal::EndZone => "end_zone",
            ZoneCarryRefusal::KeepsZone => "keeps_zone",
            ZoneCarryRefusal::OffPattern => "off_pattern",
        };
        let zone = match reason {
            ZoneCarryRefusal::EndZoneNotStorable => end_tzid,
            _ => tzid,
        };
        of(&format!("zoneRefusal.{word}")).with("zone", city(zone))
    }

    /// The zones the changed copy has now, at its start and at its end.
    fn zone_names(&self) -> (Option<&str>, Option<&str>) {
        let zones = self.zones.as_ref();
        (
            zones.and_then(|zones| zones.tzid.as_deref()),
            zones.and_then(|zones| zones.end_tzid.as_deref()),
        )
    }

    /// `zones` are named, and are the clock the changed copy stands on: nothing to tell.
    fn is_its_clock(&self, zones: &CarriedZone) -> bool {
        let (tzid, end_tzid) = self.zone_names();
        let is_named = |zone: Option<&str>| named_clock(zone).is_some();
        is_named(zones.tzid.as_deref())
            && is_named(zones.end_tzid.as_deref())
            && one_clock(zones.tzid.as_deref(), tzid)
            && one_clock(zones.end_tzid.as_deref(), end_tzid)
    }

    /// What is changed, by name; a zone by the one it has now (143a, E7, E12).
    ///
    /// A single event without one stands on the clock of whoever looks (E10), not on UTC.
    fn fields_by_name(&self) -> Vec<Slot> {
        let is_occurrence = matches!(self.change.reach, Reach::Occurrence { .. });
        let own_clock = is_occurrence || !self.change.repeats();
        let named = |zone: Option<&str>| match zone {
            None if own_clock => Message::from(of("zoneNone")),
            zone => Message::from(words(city(zone))),
        };
        let (tzid, end_tzid) = self.zone_names();
        let (start, end) = (named(tzid), named(end_tzid));
        let is_one =
            self.has(CarryField::StartZone) && self.has(CarryField::EndZone) && start == end;
        let word = |field: &CarryField| match field {
            CarryField::StartZone if is_one => Some(of("field.zone").with("zone", start.clone())),
            CarryField::StartZone => Some(of("field.start_zone").with("zone", start.clone())),
            CarryField::EndZone if is_one => None,
            CarryField::EndZone => Some(of("field.end_zone").with("zone", end.clone())),
            CarryField::Title => Some(of("field.title")),
            CarryField::Start => Some(of("field.start")),
            CarryField::End => Some(of("field.end")),
            CarryField::AllDay => Some(of("field.all_day")),
            CarryField::Location => Some(of("field.location")),
            CarryField::Description => Some(of("field.description")),
        };
        self.fields
            .iter()
            .filter_map(word)
            .map(Slot::from)
            .collect()
    }
}

/// The copies whose provider would lose occurrences by the change, asked about once and
/// after all the others are written (251). Nothing is written of these yet.
pub fn ask_losses(copies: &[(String, SeriesLoss)]) -> Question {
    let count = u32::try_from(copies.len()).unwrap_or(u32::MAX);
    let each = copies.iter().map(|(calendar, loss)| {
        let LossWords { what, lost } = loss_words(*loss);
        copy_in("lossOf", calendar)
            .with("what", what)
            .with("lost", lost)
    });
    let text = Message::from(of("lossMessage").with("count", count));
    let text = each.fold(text, Message::then).then(of("lossAsk"));
    LossAccepted::ask(of("title"), text).or(LossAccepted.taking(of("lossConfirm")))
}

/// The copies whose occurrence has to leave its series, as its provider does not hold it there
/// where it is to go ([`crate::failure_words::ask_leave`]). `tells`: the guests of one hear of
/// it. Nothing is written of these yet.
pub fn ask_leaves(copies: &[String], tells: bool) -> Question {
    let leaves = |word: &str| key(format!("dialogs.event.leavesSeries.{word}"));
    let each = copies.iter().map(|calendar| copy_in("leavesOf", calendar));
    let mut text = each.fold(Message::default(), Message::then);
    text = text.then(of("leavesAsk"));
    if tells {
        text = text.then(leaves("guests"));
    }
    LeavesSeries::ask(leaves("title"), text).or(LeavesSeries.choice(leaves("confirm")))
}

/// To try again what was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Again;

impl Choices for Again {
    const QUESTION: &'static str = "again";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

/// What became of the copies, to be read; and whether to try the rest again, where some is
/// left.
pub fn ask_again(said: Message, is_left: bool) -> Question {
    let report = Again::ask(of("title"), said).or_leave(of("dismiss"));
    match is_left {
        true => report.or(Again.choice(of("retry"))),
        false => report,
    }
}

/// So many copies were written; nothing where none was.
pub fn done_words(copies: u32) -> Message {
    match copies {
        0 => Message::default(),
        _ => of("done").with("count", copies).into(),
    }
}

/// What is said of one copy after its write, which nobody could know before.
#[derive(Clone, Debug, PartialEq)]
pub enum CopySaid {
    /// Nothing of it is written, and why.
    Failed(Message),
    /// Nothing of it is written: you did not want to lose its occurrences, or it is not
    /// there any more.
    Kept,
    /// Nothing of it is written, as more of its changed occurrences go than you were told.
    LosesMore(u32),
    /// Its rest stands, and the old series may go on beside it (144, 145).
    CutUnsure(DateTime<Utc>),
    /// Its rest could be neither finished nor deleted again (203, 210).
    RestMayStand(DateTime<Utc>),
    /// Nobody knows whether its rest was made.
    RestUnsure(DateTime<Utc>, Message),
    /// It could not be cut, nor its rest be deleted again.
    Twice(DateTime<Utc>),
    /// Nobody knows whether the event of its own was made.
    OwnUnsure(DateTime<Utc>, Message),
    /// What its provider did with it.
    Also(Sentence),
}

impl CopySaid {
    pub fn words(self, calendar: &str) -> Sentence {
        let on = |word: &str, at: DateTime<Utc>| copy_in(word, calendar).with("date", vec![at]);
        match self {
            Self::Failed(reason) => copy_in("notChangedReason", calendar).with("reason", reason),
            Self::Kept => copy_in("notChanged", calendar),
            Self::LosesMore(count) => copy_in("wouldLose", calendar).with("count", count),
            Self::CutUnsure(at) => on("unsureCut", at),
            Self::RestMayStand(at) => on("newPartMayStand", at),
            Self::RestUnsure(at, reason) => on("tailMayStand", at).with("reason", reason),
            Self::Twice(at) => on("maybeShownTwice", at),
            Self::OwnUnsure(at, reason) => on("standaloneMayStand", at).with("reason", reason),
            Self::Also(said) => copy_in("inCalendar", calendar).with("said", said),
        }
    }
}

/// What was made of the copies is one appointment now.
pub fn tied_words(title: &str) -> Sentence {
    key("dialogs.eventGroup.groupedAlike").with("title", title)
}

/// The copies are written, but what was made of them is not one appointment yet.
pub fn regroup_failed_words() -> Sentence {
    of("regroupFailed")
}

#[cfg(test)]
#[path = "group_carry_words_tests.rs"]
mod tests;

//! What is asked before an invitation goes out as a file, and said once it did.

use cal_core::failure_words::{write_failed_in, Failure, Frame};
use cal_core::message::{key, Message, Sentence, Slot};
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Agree, Ahead, Answers, Halt, Question};
use cal_core::Error;
use chrono::{DateTime, Utc};

use super::{Handed, InvitationOffered, InvitationToSend, MailHanded, NextMail, OfferedMail};
use crate::invitation_mail::{addressed, InvitationError, MailOccurrence, MailPlan, MailRecipient};

pub(super) fn said(word: &str) -> Sentence {
    key(format!("dialogs.sendInvitation.{word}"))
}

/// The word for what a mail is, and the same for a cancellation.
fn of_kind(word: &str, is_cancel: bool) -> Sentence {
    match is_cancel {
        true => said(&format!("{word}Cancel")),
        false => said(word),
    }
}

fn title(offer: OfferedMail) -> Sentence {
    said(match offer {
        OfferedMail::Cancel => "cancelTitle",
        OfferedMail::Update => "updateTitle",
        OfferedMail::Invite | OfferedMail::Menu => "title",
    })
}

/// `mail` with the question about it. `guests`: how many of the event it reaches, none where
/// nobody can tell or only single occurrences have some.
pub(super) fn offered(mail: InvitationToSend, guests: usize) -> InvitationOffered {
    let is_cancel = mail.offer == OfferedMail::Cancel;
    let is_some_off = !mail.to.is_empty();
    let (word, guests) = match (&mail.occurrence, mail.offer) {
        (Some(off), _) => {
            let word = match is_some_off {
                true => "askCancelRemovedOccurrence",
                false => "askCancelOccurrence",
            };
            (word, addressed(&off.row.attendees).len())
        }
        (None, OfferedMail::Cancel) if is_some_off => ("askCancelRemoved", mail.to.len()),
        (None, OfferedMail::Cancel) => ("askCancel", guests),
        (None, OfferedMail::Update) if guests == 0 => ("askUpdateAny", 0),
        (None, OfferedMail::Update) => ("askUpdate", guests),
        (None, _) if guests == 0 => ("askAny", 0),
        (None, _) => ("ask", guests),
    };
    let mut question = said(word).with("title", mail.event.title.as_str());
    if guests > 0 {
        question = question.with("count", count(guests));
    }
    if let Some(off) = &mail.occurrence {
        question = question.with("when", when(off.row.start, off.row.all_day));
    }
    InvitationOffered {
        title: title(mail.offer).into(),
        question: question.into(),
        how: of_kind("how", is_cancel).into(),
        send: of_kind("send", is_cancel).into(),
        leave: match mail.offer {
            OfferedMail::Menu => key("dialogs.confirm.cancel"),
            OfferedMail::Cancel => said("skip"),
            OfferedMail::Invite | OfferedMail::Update => said("later"),
        }
        .into(),
        mail,
    }
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

/// An occurrence by where it is now; one of whole days by its day alone.
fn when(start: DateTime<Utc>, all_day: bool) -> Slot {
    match all_day {
        true => Slot::Days { days: vec![start] },
        false => start.into(),
    }
}

fn all_when(occurrences: &[MailOccurrence]) -> Slot {
    let each = occurrences.iter().map(|it| when(it.start, it.all_day));
    Slot::List {
        list: each.collect(),
    }
}

fn guests(mail: &MailPlan) -> Slot {
    let name = |it: &MailRecipient| {
        let name = it.name.as_deref().map(str::trim);
        name.filter(|name| !name.is_empty())
            .unwrap_or(&it.address)
            .into()
    };
    Slot::List {
        list: mail.recipients.iter().map(name).collect(),
    }
}

fn without(mail: &MailPlan) -> Sentence {
    said("withoutAppointments")
        .with("count", count(mail.left_out.len()))
        .with("when", all_when(&mail.left_out))
}

/// The mail the question names: the first for the whole event whose series leaves nothing
/// out, else the only one for the whole event. `None` where several versions of the series
/// each leave something out, so that each is named.
fn main_mail<'a>(mails: impl Iterator<Item = &'a MailPlan>) -> Option<usize> {
    let wholes = mails
        .enumerate()
        .filter(|(_, it)| it.occurrences.is_empty());
    let wholes: Vec<_> = wholes.collect();
    let plain = wholes.iter().find(|(_, it)| it.left_out.is_empty());
    match (plain, wholes.as_slice()) {
        (Some((at, _)), _) | (None, [(at, _)]) => Some(*at),
        _ => None,
    }
}

/// Who gets a mail of their own beside the one the question named: a guest of single
/// occurrences, and one whose series leaves some out.
fn own_mails(plan: &[MailPlan], is_update: bool) -> Message {
    let main = main_mail(plan.iter());
    let own = |(at, mail): (usize, &MailPlan)| {
        if !mail.occurrences.is_empty() {
            let word = match (mail.cancel, is_update) {
                (true, _) => "ownMailCancel",
                (false, true) => "ownMailUpdate",
                (false, false) => "ownMail",
            };
            let when = all_when(&mail.occurrences);
            return Some(said(word).with("guests", guests(mail)).with("when", when));
        }
        if mail.left_out.is_empty() {
            return None;
        }
        Some(match main == Some(at) {
            true => said("seriesWithout").with("without", without(mail)),
            false => said("ownMailLeftOut")
                .with("count", count(mail.recipients.len()))
                .with("guests", guests(mail))
                .with("without", without(mail)),
        })
    };
    let own = plan.iter().enumerate().filter_map(own);
    own.fold(Message::default(), Message::then)
}

/// Asks once more where somebody gets a mail of their own beside the one the question named.
/// Calling off one occurrence is a single mail, and the question was about it.
pub(super) fn ask_own_mails(
    mail: &InvitationToSend,
    plan: &[MailPlan],
    answers: &Answers,
) -> Result<(), Halt> {
    let mut own = match mail.occurrence {
        Some(_) => Message::default(),
        None => own_mails(plan, mail.offer == OfferedMail::Update),
    };
    if own == Message::default() {
        return Ok(());
    }
    if plan.len() > 1 {
        own = own.then(said("oneByOne"));
    }
    let agree = Agree {
        label: of_kind("send", mail.offer == OfferedMail::Cancel),
        destructive: false,
    };
    let then = Ahead { in_steps: false };
    let question = Question::to_agree("own-mails", title(mail.offer), own, agree, then);
    match question.is_agreed(answers) {
        true => Ok(()),
        false => Err(Halt::Ask(question)),
    }
}

/// Who a mail goes to, and for which occurrence: a guest of two of them gets two mails, told
/// apart by this alone.
fn addressee(mail: &MailPlan) -> Sentence {
    match (mail.occurrences.is_empty(), mail.left_out.is_empty()) {
        (false, _) => said("toGuestsFor").with("when", all_when(&mail.occurrences)),
        (true, false) => said("toGuestsWithout").with("without", without(mail)),
        (true, true) => said("toGuests"),
    }
    .with("guests", guests(mail))
}

/// The `n`th of `total` mails of a send. A cancellation among the mails of an update is
/// called one.
pub(super) fn next_mail(
    send: &InvitationToSend,
    mail: &MailPlan,
    n: usize,
    total: usize,
) -> NextMail {
    let is_apart = mail.cancel && send.offer != OfferedMail::Cancel;
    let offer = match mail.cancel {
        true => OfferedMail::Cancel,
        false => send.offer,
    };
    let text = of_kind("nextMail", is_apart)
        .with("n", n.to_string())
        .with("total", total.to_string())
        .with("addressee", addressee(mail));
    NextMail {
        title: title(offer).into(),
        text: text.into(),
    }
}

/// What became of the mails of a send: the one the question named as it is, every other by
/// its guests and its occurrence. It is to be tried again only where one failed and none got
/// anywhere.
#[must_use]
pub fn mails_handed(mails: &[MailHanded]) -> Outcome {
    let main = main_mail(mails.iter().map(|it| &it.mail));
    let each = mails.iter().enumerate().map(|(at, one)| {
        let sentence = handed(&one.handed, one.mail.cancel);
        if mails.len() == 1 || main == Some(at) {
            return sentence;
        }
        said("toMail")
            .with("addressee", addressee(&one.mail))
            .with("sentence", sentence)
            .into()
    });
    let is_any = |of: fn(&Handed) -> bool| mails.iter().any(|it| of(&it.handed));
    Outcome {
        said: each.fold(Message::default(), Message::then),
        stands: match (is_any(Handed::is_failure), is_any(Handed::got_out)) {
            (false, _) => Stands::Whole,
            (true, true) => Stands::Partly,
            (true, false) => Stands::Nothing,
        },
    }
}

fn handed(handed: &Handed, is_cancel: bool) -> Message {
    match handed {
        Handed::Sent => of_kind("sent", is_cancel),
        Handed::Draft => said("draft"),
        Handed::Abandoned => said("abandoned"),
        Handed::Taken => of_kind("handed", is_cancel),
        Handed::Shared => of_kind("shared", is_cancel),
        Handed::Offered => of_kind("offered", is_cancel),
        Handed::Saved { path } => of_kind("saved", is_cancel).with("path", path.as_str()),
        Handed::Unsupported => said("noMail"),
        Handed::Failed { message } => {
            return failed(is_cancel, &Error::Internal(message.clone()));
        }
    }
    .into()
}

/// Added where changed occurrences could not be read before they went: their own guests hear
/// nothing.
pub(super) fn some_unread(mut offered: InvitationOffered) -> InvitationOffered {
    offered.question = offered.question.then(said("goneUnread"));
    offered
}

pub(super) fn failed(is_cancel: bool, err: &Error) -> Message {
    let word = if is_cancel { "failedCancel" } else { "failed" };
    let frame = Frame {
        key: format!("dialogs.sendInvitation.{word}"),
        reason: "message".into(),
        slots: Default::default(),
    };
    write_failed_in(frame, &Failure::from(err))
}

pub(super) fn no_file(is_cancel: bool, why: &InvitationError) -> Message {
    match why {
        InvitationError::NoUid => said("noUid").into(),
        InvitationError::NoAttendees => said("noAttendees").into(),
        InvitationError::NoOrganizer => failed(is_cancel, &Error::Internal(why.to_string())),
    }
}

//! What you set for one calendar, and what a calendar picks from: your
//! signatures, and the addresses answers have gone to.
//!
//! All of it is the same on all your devices. Which keys and texts it is stored
//! as is known only here; a frontend asks for a record and changes one part of
//! it at a time.

use cal_core::attendee::is_mail_address;
use cal_core::settings::Stored;
use cal_core::PlacedReminder;
use serde::{Deserialize, Serialize};

use crate::birthdays::is_birthday_calendar_id;
use crate::reminders::birthday_default_reminders;

const SIGNATURES: &str = "signatures.list";
const USED_ADDRESSES: &str = "invitations.replyAddresses";
/// How many of the addresses used before are kept.
const MOST_USED_ADDRESSES: usize = 10;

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

/// What is set for one calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CalendarSettings {
    /// What its appointments remind you of. For a birthday calendar you never set
    /// this for, what it does by itself.
    pub default_reminders: Vec<PlacedReminder>,
    /// The id of the signature a new appointment starts with. That signature may be
    /// deleted meanwhile: then it starts with none.
    pub signature: Option<String>,
    /// Where answers to its invitations go; `None` for the account's own address.
    pub reply_to: Option<String>,
    /// The way chosen last for a meeting.
    pub invitation_way: Option<InvitationWay>,
}

/// One of them set anew, beside what it reminds you of: that may have to be asked about.
/// The names are those of [`CalendarSettings`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "set", content = "to", rename_all = "snake_case")]
pub enum CalendarSetting {
    Signature(Option<String>),
    ReplyTo(Option<String>),
    InvitationWay(InvitationWay),
}

/// The key a calendar's default reminders are stored under.
pub fn default_reminders_key(calendar_id: &str) -> String {
    format!("calendar.{calendar_id}.defaultReminders")
}

/// A text that says something.
fn said(text: Option<&str>) -> Option<String> {
    let text = text?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

impl CalendarSettings {
    pub fn read(stored: &Stored, calendar_id: &str) -> Self {
        let text = |name: &str| {
            let key = format!("calendar.{calendar_id}.{name}");
            stored.get(&key).map(String::as_str)
        };
        let reminders = stored.get(&default_reminders_key(calendar_id));
        Self {
            default_reminders: match reminders {
                Some(raw) => serde_json::from_str(raw).unwrap_or_default(),
                None if is_birthday_calendar_id(calendar_id) => birthday_default_reminders(),
                None => Vec::new(),
            },
            signature: said(text("signature")),
            reply_to: said(text("replyTo")),
            invitation_way: match text("invitationWay") {
                Some("provider") => Some(InvitationWay::Provider),
                Some("file") => Some(InvitationWay::File),
                _ => None,
            },
        }
    }

    fn with(mut self, change: &CalendarSetting) -> Self {
        match change.clone() {
            CalendarSetting::Signature(to) => self.signature = said(to.as_deref()),
            CalendarSetting::ReplyTo(to) => self.reply_to = said(to.as_deref()),
            CalendarSetting::InvitationWay(to) => self.invitation_way = Some(to),
        }
        self
    }
}

/// What to store for what a calendar reminds you of, with its key; `None` where it is set
/// so already.
///
/// "None" is stored as an empty text and not deleted: a key that is gone says that
/// nobody was asked, and then a birthday calendar reminds you again.
pub fn default_reminders_write(
    stored: &Stored,
    calendar_id: &str,
    to: &[PlacedReminder],
) -> Option<(String, String)> {
    if CalendarSettings::read(stored, calendar_id).default_reminders == to {
        return None;
    }
    let text = match to {
        [] => String::new(),
        _ => serde_json::to_string(to).expect("reminders are JSON"),
    };
    Some((default_reminders_key(calendar_id), text))
}

/// What to store for `change`, with its key; `None` where it is set so already. Nothing is
/// an empty text here as well.
pub fn calendar_write(
    stored: &Stored,
    calendar_id: &str,
    change: &CalendarSetting,
) -> Option<(String, String)> {
    let now = CalendarSettings::read(stored, calendar_id);
    let then = now.clone().with(change);
    if then == now {
        return None;
    }
    let key = |name: &str| format!("calendar.{calendar_id}.{name}");
    Some(match change {
        CalendarSetting::Signature(_) => (key("signature"), then.signature.unwrap_or_default()),
        CalendarSetting::ReplyTo(_) => (key("replyTo"), then.reply_to.unwrap_or_default()),
        CalendarSetting::InvitationWay(to) => {
            let way = match to {
                InvitationWay::Provider => "provider",
                InvitationWay::File => "file",
            };
            (key("invitationWay"), way.to_owned())
        }
    })
}

/// A block of text to put at the end of a description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Signature {
    pub id: String,
    /// What you call it. Never sent.
    pub name: String,
    /// The text itself, sent as it is.
    pub body: String,
}

impl Signature {
    pub fn new(name: String, body: String) -> Self {
        Self {
            // Two devices may make one before they hear of each other.
            id: uuid::Uuid::new_v4().to_string(),
            name,
            body,
        }
    }
}

/// Your signatures, in the order you made them. One that cannot be read is left out.
pub fn signatures(stored: &Stored) -> Vec<Signature> {
    let listed = stored.get(SIGNATURES).map(String::as_str);
    let listed: Vec<serde_json::Value> = listed
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    let read = listed.into_iter().map(serde_json::from_value);
    read.filter_map(Result::ok).collect()
}

/// `kept` in the place of the one it is an edit of, or at the end where there is none:
/// what you just typed stays, also where another device deleted it meanwhile.
pub fn with_signature(mut listed: Vec<Signature>, kept: Signature) -> Vec<Signature> {
    match listed.iter_mut().find(|one| one.id == kept.id) {
        Some(one) => *one = kept,
        None => listed.push(kept),
    }
    listed
}

/// What to store for `listed`, with its key.
pub fn signatures_write(listed: &[Signature]) -> (String, String) {
    let text = serde_json::to_string(listed).expect("signatures are JSON");
    (SIGNATURES.to_owned(), text)
}

/// The addresses answers went to before, the last one first.
pub fn used_addresses(stored: &Stored) -> Vec<String> {
    let listed = stored.get(USED_ADDRESSES).map(String::as_str);
    let listed: Vec<serde_json::Value> = listed
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    each_once(listed.iter().filter_map(|one| one.as_str()))
}

/// What to store now that answers go to `address`, with its key; `None` where it is none,
/// or was the last one before, too.
pub fn used_address_write(stored: &Stored, address: &str) -> Option<(String, String)> {
    let used = used_addresses(stored);
    let before = used.iter().map(String::as_str);
    let mut then = each_once(std::iter::once(address).chain(before));
    then.truncate(MOST_USED_ADDRESSES);
    if then == used {
        return None;
    }
    let text = serde_json::to_string(&then).expect("addresses are JSON");
    Some((USED_ADDRESSES.to_owned(), text))
}

/// Those of `addresses` that are some, each once, however it is written.
pub fn each_once<'a>(addresses: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    addresses
        .map(str::trim)
        .filter(|address| is_mail_address(address) && seen.insert(address.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "calendar_settings_tests.rs"]
mod tests;

//! A contact while it is written in an editor: what its form holds, and what is saved of it
//! (DESIGN-core-frontends.md §3.36). The frontend keeps the form and sets a plain field
//! itself; whatever takes another field along is asked for here.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::attendee::is_mail_address;
use crate::contact_label::ContactLabel;
use crate::message::{key, Message};
use crate::{Contact, ContactAddress, ContactPhoto, ContactValue, GroupMember, NewContact};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContactForm {
    /// Empty where none is chosen yet.
    pub list_id: String,
    pub display_name: String,
    pub name_prefix: String,
    pub given_name: String,
    pub family_name: String,
    pub name_suffix: String,
    pub organization: String,
    pub job_title: String,
    pub department: String,
    pub emails: Vec<TypedChannel>,
    pub phone_numbers: Vec<TypedChannel>,
    pub urls: Vec<TypedChannel>,
    pub addresses: Vec<TypedAddress>,
    pub birthday: Option<NaiveDate>,
    pub anniversary: Option<NaiveDate>,
    pub notes: String,
    /// It has the name, the organization, the notes and the members alone.
    pub is_group: bool,
    /// One on each line, as `Name <address>` or as the address alone.
    pub members: String,
}

/// A phone number, a mail address or a website, and what it is for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TypedChannel {
    pub value: String,
    /// Empty where it has none.
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TypedAddress {
    /// Empty where it has none.
    pub label: String,
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub region: String,
    pub country: String,
}

/// What an editor opens on.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "opens", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ContactFormOn {
    Contact { contact: Contact },
    New { list_id: String },
}

/// A change that takes other fields along.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "set", rename_all = "snake_case")]
pub enum ContactFormChange {
    /// A part of the name. The name shown follows, until you write that yourself.
    Name { part: NamePart, to: String },
    /// One more row, still empty.
    Another { of: ContactRows },
}

/// What the name shown is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum NamePart {
    NamePrefix,
    GivenName,
    FamilyName,
    NameSuffix,
    /// Alone, where there is no name.
    Organization,
}

/// What a contact may have several of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ContactRows {
    Emails,
    PhoneNumbers,
    Urls,
    Addresses,
}

/// The form of a contact as it is, or of a new one.
pub fn contact_form(on: ContactFormOn) -> ContactForm {
    let contact = match on {
        ContactFormOn::Contact { contact } => contact,
        ContactFormOn::New { list_id } => {
            return ContactForm {
                list_id,
                ..ContactForm::default()
            }
        }
    };
    let text = Option::unwrap_or_default;
    let members = contact.members.as_deref();
    let lines = members.unwrap_or_default().iter().map(line_of);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    ContactForm {
        list_id: contact.list_id,
        display_name: contact.display_name,
        name_prefix: text(contact.name_prefix),
        given_name: text(contact.given_name),
        family_name: text(contact.family_name),
        name_suffix: text(contact.name_suffix),
        organization: text(contact.organization),
        job_title: text(contact.job_title),
        department: text(contact.department),
        emails: typed(contact.emails),
        phone_numbers: typed(contact.phone_numbers),
        urls: typed(contact.urls),
        addresses: contact.addresses.into_iter().map(Into::into).collect(),
        birthday: contact.birthday,
        anniversary: contact.anniversary,
        notes: text(contact.notes),
        is_group: contact.members.is_some(),
        members: lines.join("\n"),
    }
}

impl ContactForm {
    #[must_use]
    pub fn with(mut self, change: ContactFormChange) -> Self {
        match change {
            ContactFormChange::Name { part, to } => {
                let follows = self.display_name.trim().is_empty()
                    || self.display_name == self.name_of_parts();
                *self.part(part) = to;
                if follows && !self.is_group {
                    self.display_name = self.name_of_parts();
                }
            }
            ContactFormChange::Another { of } => self.add_row(of),
        }
        self
    }

    fn part(&mut self, part: NamePart) -> &mut String {
        match part {
            NamePart::NamePrefix => &mut self.name_prefix,
            NamePart::GivenName => &mut self.given_name,
            NamePart::FamilyName => &mut self.family_name,
            NamePart::NameSuffix => &mut self.name_suffix,
            NamePart::Organization => &mut self.organization,
        }
    }

    /// The name its parts make: "Prof. Dr. Max Mustermann jun.". Without any, the
    /// organization is called so.
    fn name_of_parts(&self) -> String {
        let parts = [
            &self.name_prefix,
            &self.given_name,
            &self.family_name,
            &self.name_suffix,
        ];
        let parts = parts.into_iter().map(|part| part.trim());
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        match parts.is_empty() {
            true => self.organization.trim().to_owned(),
            false => parts.join(" "),
        }
    }

    fn add_row(&mut self, of: ContactRows) {
        let channel = |label: ContactLabel| TypedChannel {
            label: label.word().to_owned(),
            ..TypedChannel::default()
        };
        match of {
            ContactRows::Emails => self.emails.push(channel(ContactLabel::Home)),
            ContactRows::PhoneNumbers => self.phone_numbers.push(channel(ContactLabel::Mobile)),
            ContactRows::Urls => self.urls.push(channel(ContactLabel::Home)),
            ContactRows::Addresses => self.addresses.push(TypedAddress {
                label: ContactLabel::Home.word().to_owned(),
                ..TypedAddress::default()
            }),
        }
    }

    /// Whether something that was typed would be lost with the form, which `opened` was.
    pub fn is_changed(&self, opened: &Self) -> bool {
        self.typed() != opened.typed()
    }

    /// The form without the rows nobody filled in.
    fn typed(&self) -> Self {
        let mut form = self.clone();
        for rows in [&mut form.emails, &mut form.phone_numbers, &mut form.urls] {
            rows.retain(|row| said(&row.value).is_some());
        }
        form.addresses.retain(|row| address(row).is_some());
        form
    }

    /// Why it cannot be saved yet, over `contact` or as a new one.
    pub fn refused(&self, contact: Option<&Contact>) -> Option<Message> {
        let why = if self.display_name.trim().is_empty() {
            key("dialogs.contact.displayNameRequired")
        } else if self.list_id.is_empty() {
            key("dialogs.contact.listRequired")
        } else {
            let line = self.members_over(contact).err().filter(|_| self.is_group)?;
            key("dialogs.contact.memberNoAddress").with("line", line)
        };
        Some(why.into())
    }

    /// `contact` as the form has it now. What a group does not show of itself stays as it was.
    pub fn over(&self, contact: &Contact) -> Contact {
        let was_group = contact.members.is_some();
        let new = self.as_new(Some(contact), None);
        let edited = Contact {
            list_id: self.list_id.clone(),
            display_name: new.display_name,
            organization: new.organization,
            notes: new.notes,
            members: new.members,
            ..contact.clone()
        };
        if self.is_group && was_group {
            return edited;
        }
        Contact {
            given_name: new.given_name,
            family_name: new.family_name,
            name_prefix: new.name_prefix,
            name_suffix: new.name_suffix,
            job_title: new.job_title,
            department: new.department,
            emails: new.emails,
            phone_numbers: new.phone_numbers,
            urls: new.urls,
            birthday: new.birthday,
            anniversary: new.anniversary,
            addresses: new.addresses,
            ..edited
        }
    }

    /// The contact it makes, `photo` with it; a group has none. The members `before` had
    /// already stay as they were.
    pub fn as_new(&self, before: Option<&Contact>, photo: Option<ContactPhoto>) -> NewContact {
        let common = NewContact {
            display_name: self.display_name.trim().to_owned(),
            given_name: None,
            family_name: None,
            name_prefix: None,
            name_suffix: None,
            organization: said(&self.organization),
            emails: Vec::new(),
            phone_numbers: Vec::new(),
            urls: Vec::new(),
            birthday: None,
            anniversary: None,
            job_title: None,
            department: None,
            notes: said(&self.notes),
            addresses: Vec::new(),
            members: None,
            photo: None,
            key: None,
        };
        if self.is_group {
            return NewContact {
                members: Some(self.members_over(before).unwrap_or_default()),
                ..common
            };
        }
        NewContact {
            given_name: said(&self.given_name),
            family_name: said(&self.family_name),
            name_prefix: said(&self.name_prefix),
            name_suffix: said(&self.name_suffix),
            emails: channels(&self.emails),
            phone_numbers: channels(&self.phone_numbers),
            urls: channels(&self.urls),
            birthday: self.birthday,
            anniversary: self.anniversary,
            job_title: said(&self.job_title),
            department: said(&self.department),
            addresses: self.addresses.iter().filter_map(address).collect(),
            photo,
            ..common
        }
    }

    /// Those its lines name, or the first line that names no address. One `before` had
    /// already is taken from there, whatever its provider knows of them. Those that stand on no
    /// line stay, as nobody can have taken them out.
    fn members_over(&self, before: Option<&Contact>) -> Result<Vec<GroupMember>, String> {
        let had = before.and_then(|contact| contact.members.as_deref());
        let had = had.unwrap_or_default();
        let lines = self.members.lines().map(str::trim);
        let lines = lines.filter(|line| !line.is_empty());
        // Two of them may be called the same: each line stands for one.
        let mut left: Vec<&GroupMember> = had.iter().collect();
        let member = |line: &str| {
            let known = left.iter().position(|member| line_of(member) == line);
            known
                .map(|at| left.remove(at).clone())
                .or_else(|| had.iter().find(|member| line_of(member) == line).cloned())
                .or_else(|| member_on(line))
                .ok_or_else(|| line.to_owned())
        };
        let mut members = lines.map(member).collect::<Result<Vec<_>, _>>()?;
        members.extend(
            left.into_iter()
                .filter(|it| line_of(it).is_empty())
                .cloned(),
        );
        Ok(members)
    }
}

/// `text` where it says something.
fn said(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn typed(values: Vec<ContactValue>) -> Vec<TypedChannel> {
    let said = values
        .into_iter()
        .filter(|channel| !channel.value.trim().is_empty());
    said.map(|channel| TypedChannel {
        value: channel.value,
        label: channel.label.unwrap_or_default(),
    })
    .collect()
}

/// The rows that say something; a label alone says nothing.
fn channels(rows: &[TypedChannel]) -> Vec<ContactValue> {
    let channel = |row: &TypedChannel| {
        Some(ContactValue {
            value: said(&row.value)?,
            label: said(&row.label),
        })
    };
    rows.iter().filter_map(channel).collect()
}

impl From<ContactAddress> for TypedAddress {
    fn from(address: ContactAddress) -> Self {
        let text = Option::unwrap_or_default;
        Self {
            label: text(address.label),
            street: text(address.street),
            postal_code: text(address.postal_code),
            city: text(address.city),
            region: text(address.region),
            country: text(address.country),
        }
    }
}

/// The address in `row`; `None` where only its label says something.
fn address(row: &TypedAddress) -> Option<ContactAddress> {
    let address = ContactAddress {
        label: None,
        street: said(&row.street),
        city: said(&row.city),
        region: said(&row.region),
        postal_code: said(&row.postal_code),
        country: said(&row.country),
    };
    (address != ContactAddress::default()).then(|| ContactAddress {
        label: said(&row.label),
        ..address
    })
}

/// The line `member` stands on. Nothing where nobody knows who it is.
fn line_of(member: &GroupMember) -> String {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = words(member.name.as_deref().unwrap_or_default());
    match (name, words(&member.email)) {
        (name, email) if email.is_empty() => name,
        (name, email) if name.is_empty() => email,
        (name, email) => format!("{name} <{email}>"),
    }
}

/// Whom `line` names, by an address.
fn member_on(line: &str) -> Option<GroupMember> {
    let (name, email) = crate::attendee::parse(line);
    is_mail_address(&email).then_some(GroupMember {
        name,
        email,
        reference: None,
    })
}

/// The biggest picture taken. Every CardDAV and Exchange server Aperio speaks to takes that
/// much; more tends to be refused without a word that helps.
const MOST_PHOTO_BYTES: u64 = 5 * 1024 * 1024;

/// Why a picture of `bytes` is not taken. HEIC is not: many programs cannot show it.
pub fn photo_refused(content_type: &str, bytes: u64) -> Option<Message> {
    let why = if !matches!(content_type, "image/jpeg" | "image/png" | "image/gif") {
        key("dialogs.contact.photoUnsupportedType")
    } else if bytes > MOST_PHOTO_BYTES {
        let limit = format!("{} MB", MOST_PHOTO_BYTES / (1024 * 1024));
        key("dialogs.contact.photoTooLarge").with("limit", limit)
    } else {
        return None;
    };
    Some(why.into())
}

#[cfg(test)]
#[path = "contact_form_tests.rs"]
mod tests;

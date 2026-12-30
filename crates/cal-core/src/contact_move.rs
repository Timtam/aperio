//! What is said of a contact that goes to another address book: before, what that one has no
//! place for, and after, what became of the original.

use chrono::NaiveDate;

use crate::contact_limits::{ContactLoss, ContactPart};
use crate::message::{key, Message, Sentence, Slot};
use crate::moved_words::{moved_words, ContainerNames, MovedRow};
use crate::question::{Agree, Ahead, Question};
use crate::{has_no_year, Contact, OriginalDeletion};

fn said(word: &str) -> Sentence {
    key(format!("dialogs.contact.move.{word}"))
}

/// Before `name` goes to `book`, which has no place for `losses`; `None` where it takes all.
pub fn ask_losses(name: &str, book: &str, losses: &[ContactLoss]) -> Option<Question> {
    if losses.is_empty() {
        return None;
    }
    let intro = said("message").with("name", name).with("book", book);
    let text = losses
        .iter()
        .fold(Message::from(intro), |text, loss| text.then(lost(loss)))
        .then(said("question"));
    let yes = Agree {
        label: said("confirm"),
        destructive: false,
    };
    let title = said("title");
    Some(Question::to_agree(
        "losses",
        title,
        text,
        yes,
        Ahead::default(),
    ))
}

fn lost(loss: &ContactLoss) -> Sentence {
    let Some(label) = label_of(loss.part) else {
        return said("lostPhoto");
    };
    let day = |value: &String| {
        let day = value.parse::<NaiveDate>().ok();
        day.filter(|_| loss.part == ContactPart::Anniversary)
    };
    let values = match loss.values.as_slice() {
        [value] => day(value).map(|day| match has_no_year(day) {
            true => Slot::Day { day },
            false => Slot::Date { date: day },
        }),
        _ => None,
    };
    let values = values.unwrap_or_else(|| loss.values.join("; ").into());
    said("lost")
        .with("part", key(format!("dialogs.contact.{label}")))
        .with("values", values)
}

/// What the editor calls it. A picture has a sentence of its own.
fn label_of(part: ContactPart) -> Option<&'static str> {
    Some(match part {
        ContactPart::DisplayName => "displayNameLabel",
        ContactPart::NamePrefix => "namePrefixLabel",
        ContactPart::NameSuffix => "nameSuffixLabel",
        ContactPart::Organization => "organizationLabel",
        ContactPart::Emails => "emailsLabel",
        ContactPart::PhoneNumbers => "phoneNumbersLabel",
        ContactPart::Urls => "urlsLabel",
        ContactPart::Addresses => "addressesLabel",
        ContactPart::Anniversary => "anniversaryLabel",
        ContactPart::Notes => "notesLabel",
        ContactPart::Members => "membersLabel",
        ContactPart::Photo => return None,
    })
}

/// What becomes of the original of `moved`; nothing where that is gone, or it was not moved.
pub fn original_words(moved: &Contact, books: &ContainerNames) -> Message {
    let kept = moved.original_left_in.as_ref();
    let Some(left) = kept.filter(|left| left.deletion == OriginalDeletion::Kept) else {
        return moved_words(&[MovedRow::from(moved)], books);
    };
    // Only the original has the picture, or all of its members.
    let word = match moved.members {
        None => "keptForPhoto",
        Some(_) => "keptForMembers",
    };
    let source = books.get(&left.container).unwrap_or(&left.container);
    let said = said(word).with("title", moved.display_name.as_str());
    said.with("source", source.as_str()).into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::message::spoken::say;
    use crate::OriginalLeft;

    fn loss(part: ContactPart, values: &[&str]) -> ContactLoss {
        ContactLoss {
            part,
            values: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    #[test]
    fn it_names_all_that_would_be_lost() {
        assert_eq!(ask_losses("Ada", "Arbeit", &[]), None);
        let losses = [
            loss(ContactPart::Emails, &["a@example.org", "b@example.org"]),
            loss(ContactPart::Anniversary, &["2010-05-04"]),
            loss(ContactPart::Photo, &[]),
        ];
        let question = ask_losses("Ada", "Arbeit", &losses).unwrap();
        assert_eq!(
            say("de", &question.text),
            "„Arbeit“ kann nicht alles von Ada behalten. \
             E-Mail-Adressen: a@example.org; b@example.org. \
             Jahrestag: 4. Mai 2010. \
             Foto: Im alten Kontaktbuch steht davon nur ein Link. \
             Das geht beim Verschieben verloren. Trotzdem verschieben?"
        );
        assert_eq!(say("de", &question.choices[0].label), "Verschieben");
    }

    #[test]
    fn an_anniversary_nobody_knows_the_year_of_is_named_without_one() {
        let losses = [loss(ContactPart::Anniversary, &["1604-05-04"])];
        let question = ask_losses("Ada", "Arbeit", &losses).unwrap();
        let text = say("de", &question.text);
        assert!(text.contains("Jahrestag: 4. Mai. Das"), "{text}");
    }

    fn moved(deletion: Option<OriginalDeletion>, members: Option<serde_json::Value>) -> String {
        let contact: Contact = serde_json::from_value(json!({
            "id": "c", "list_id": "new", "display_name": "Ada", "emails": [],
            "phone_numbers": [], "members": members,
            "created_at": "2026-08-01T00:00:00Z", "updated_at": "2026-08-01T00:00:00Z",
        }))
        .unwrap();
        let contact = Contact {
            original_left_in: deletion.map(|deletion| OriginalLeft {
                container: "old".into(),
                deletion,
            }),
            ..contact
        };
        let books = ContainerNames::from([("old".to_owned(), "Privat".to_owned())]);
        say("de", &original_words(&contact, &books))
    }

    #[test]
    fn an_original_that_stayed_is_told_of() {
        assert_eq!(moved(None, None), "");
        let kept = Some(OriginalDeletion::Kept);
        assert!(moved(kept, None).contains("ohne Foto"));
        assert!(moved(kept, Some(json!([]))).contains("nicht mit allen Mitgliedern"));
        let busy = moved(Some(OriginalDeletion::Busy), None);
        assert!(busy.starts_with("„Ada“ wurde verschoben, aber das Original in „Privat“"));
    }
}

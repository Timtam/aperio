//! What a phone number, a mail address or a postal address of a contact is for:
//! the few kinds the editors offer, however a provider writes them. Any other
//! label is the user's own and shown as it is.

use serde::{Deserialize, Serialize};

use crate::message::{key, words, Message};

/// A kind of label that has a word in every language of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ContactLabel {
    Home,
    Work,
    Mobile,
    Fax,
    Other,
}

impl ContactLabel {
    /// The kind `label` names.
    pub fn known(label: &str) -> Option<Self> {
        match label.trim().to_lowercase().as_str() {
            "home" | "privat" => Some(Self::Home),
            "work" | "business" | "dienstlich" => Some(Self::Work),
            "mobile" | "cell" => Some(Self::Mobile),
            "fax" | "homefax" | "workfax" | "businessfax" | "otherfax" => Some(Self::Fax),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Work => "work",
            Self::Mobile => "mobile",
            Self::Fax => "fax",
            Self::Other => "other",
        }
    }
}

/// `label` in words, the user's own as it is; `None` where there is none.
pub fn label_words(label: Option<&str>) -> Option<Message> {
    let label = label.map(str::trim).filter(|label| !label.is_empty())?;
    let said = match ContactLabel::known(label) {
        Some(known) => key(format!("dialogs.contact.channelLabel.{}", known.word())),
        None => words(label),
    };
    Some(said.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    #[test]
    fn a_label_reads_as_its_kind_or_as_the_user_wrote_it() {
        let said = |label| label_words(label).map(|words| say("de", &words));
        assert_eq!(said(Some("CELL")).as_deref(), Some("Mobil"));
        assert_eq!(said(Some(" workfax ")).as_deref(), Some("Fax"));
        assert_eq!(said(Some("Ferienhaus")).as_deref(), Some("Ferienhaus"));
        assert_eq!(said(Some("  ")), None);
        assert_eq!(said(None), None);
    }
}

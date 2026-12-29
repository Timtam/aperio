//! What you do with a calendar, a task list, an address book or a section itself, on the
//! desktop and on the phone: what is asked before, the write, and what is said after
//! (DESIGN-core-frontends.md §3.5).
//!
//! The writes themselves are in [`crate::containers`]; here they are put into words.

use cal_core::container::{ask_container_deletion, ask_section_deletion, Going};
use cal_core::message::{key, Message, Sentence};
use cal_core::outcome::Outcome;
use cal_core::question::{Said, Step};
use cal_core::visibility::SourceKind;
use cal_core::{ColorLabelId, Error, Result, Section, SECTION_COLOUR_STEP};
use serde::{Deserialize, Serialize};

use crate::accounts::AccountsRepo;
use crate::containers::{ContainerHost, Renamed};
use crate::overrides::ContainerKind;
use crate::registry::LOCAL_ID;

/// Something to create. Only a task list can be created at an account.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NewContainer {
    Calendars {
        name: String,
        #[serde(default)]
        colour: Option<ColorLabelId>,
    },
    Tasks {
        name: String,
        account_id: String,
    },
    Contacts {
        name: String,
        #[serde(default)]
        colour: Option<ColorLabelId>,
    },
}

/// A calendar, a task list or an address book, as you picked it.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContainerAt {
    pub kind: SourceKind,
    pub id: String,
    /// What it is called where you picked it.
    pub name: String,
}

/// What became of something you created.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ContainerMade {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// Its id, where it stands.
    pub id: Option<String>,
}

/// A section as its editor has it.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct SectionToSave {
    pub list_id: String,
    /// As it was shown when the change began; none for a new one.
    #[serde(default)]
    pub before: Option<Section>,
    pub name: String,
    #[serde(default)]
    pub colour: Option<ColorLabelId>,
}

/// What became of a section you saved.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SectionSaved {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// As it stands now, where it does.
    pub section: Option<Section>,
}

/// What you do with containers.
pub struct ContainerActions<'a>(pub ContainerHost<'a>);

impl From<SourceKind> for ContainerKind {
    fn from(kind: SourceKind) -> Self {
        match kind {
            SourceKind::Calendars => Self::Calendar,
            SourceKind::Tasks => Self::TaskList,
            SourceKind::Contacts => Self::ContactList,
        }
    }
}

/// `text` without the blanks around it; nothing is called nothing.
pub fn named(text: &str) -> std::result::Result<&str, Outcome> {
    let name = text.trim();
    match name.is_empty() {
        true => Err(Outcome::refused(key("common.nameRequired"))),
        false => Ok(name),
    }
}

fn outcome(done: Result<Message>) -> Outcome {
    match done {
        Ok(said) => Outcome::whole(said),
        Err(err) => Outcome::failed(&err),
    }
}

impl ContainerActions<'_> {
    pub async fn create(&self, new: NewContainer) -> ContainerMade {
        let (NewContainer::Calendars { name, .. }
        | NewContainer::Tasks { name, .. }
        | NewContainer::Contacts { name, .. }) = &new;
        let name = match named(name) {
            Ok(name) => name.to_owned(),
            Err(outcome) => return ContainerMade { outcome, id: None },
        };
        let host = &self.0;
        let made = match new {
            NewContainer::Calendars { colour, .. } => host
                .create_calendar(&name, colour)
                .map(|made| (made.id, "sidebar.calendarCreated")),
            NewContainer::Tasks { account_id, .. } => host
                .create_task_list(&name, &account_id)
                .await
                .map(|made| (made.id, "sidebar.taskListCreated")),
            NewContainer::Contacts { colour, .. } => host
                .create_contact_list(&name, colour)
                .map(|made| (made.id, "sidebar.contactListCreated")),
        };
        match made {
            Ok((id, said)) => ContainerMade {
                outcome: Outcome::whole(key(said).with("name", &*name)),
                id: Some(id),
            },
            Err(err) => ContainerMade {
                outcome: Outcome::failed(&err),
                id: None,
            },
        }
    }

    /// Call it `name`. An empty one gives back the name a calendar or a list has at its
    /// provider; everything else needs one.
    pub async fn rename(&self, at: ContainerAt, name: &str) -> Outcome {
        let kind = ContainerKind::from(at.kind);
        let has_another =
            kind != ContainerKind::ContactList && self.0.account_of(kind, &at.id) != LOCAL_ID;
        if has_another && name.trim().is_empty() {
            let forgotten = self.0.forget_name(&at.id, kind);
            return outcome(forgotten.map(|()| key("sidebar.renameCleared").into()));
        }
        let name = match named(name) {
            Ok(name) => name,
            Err(missing) => return missing,
        };
        if name == at.name {
            return Outcome::whole(Message::default());
        }
        let renamed = self.0.rename(&at.id, kind, name).await;
        outcome(renamed.map(|counts| {
            let said = match counts {
                Renamed::Own => "sidebar.renamed",
                Renamed::AtTheProvider => "sidebar.renamedSynced",
                Renamed::OnThisDevice => "sidebar.renamedLocalOnly",
            };
            key(said).with("name", name).into()
        }))
    }

    /// Give it a colour, or take it away.
    pub fn colour(&self, at: &ContainerAt, colour: Option<ColorLabelId>) -> Outcome {
        let coloured = || {
            let label = self.label(colour.as_ref())?;
            self.0.set_colour(&at.id, at.kind.into(), colour.clone())?;
            Ok(match label {
                Some(label) => key("sidebar.menu.colorSetAnnouncement").with("color", label),
                None => key("sidebar.menu.colorClearedAnnouncement"),
            }
            .with("name", &*at.name)
            .into())
        };
        outcome(coloured())
    }

    /// What the label is called.
    fn label(&self, colour: Option<&ColorLabelId>) -> Result<Option<String>> {
        let Some(colour) = colour else {
            return Ok(None);
        };
        let label = self.0.local.get_color_label_by_id(&colour.0)?;
        let label = label
            .ok_or_else(|| Error::NotFound(format!("colour label '{}' not found", colour.0)))?;
        Ok(Some(label.name))
    }

    /// Put a list of Aperio's own below the list `below`, or on the top level.
    pub fn move_list(&self, id: &str, name: &str, below: Option<&str>) -> Outcome {
        let moved = || {
            self.0.reparent_task_list(id, below)?;
            let above = match below {
                Some(above) => self.0.local.get_task_list_by_id(above)?,
                None => None,
            };
            Ok(match above {
                Some(above) => {
                    key("sidebar.menu.reparentedAnnouncement").with("parent", above.name)
                }
                None => key("sidebar.menu.reparentedTopAnnouncement"),
            }
            .with("name", name)
            .into())
        };
        outcome(moved())
    }

    /// Delete it with all it holds.
    pub async fn remove(&self, at: &ContainerAt, said: &Said) -> Step<Outcome> {
        let host = &self.0;
        let account = host.account_of(at.kind.into(), &at.id);
        let before = said.before_deletion(|| {
            let is_list = at.kind == SourceKind::Tasks;
            let twin = host.twin(&account, at.kind.into(), &at.id);
            let below = match is_list {
                true => host.lists_below(&account, &at.id),
                false => Vec::new(),
            };
            let going = Going {
                account: (account != LOCAL_ID).then(|| self.account_name(&account)),
                has_events: is_list && account != LOCAL_ID && twin.is_some(),
                below: below.into_iter().map(|list| list.name).collect(),
            };
            ask_container_deletion(at.kind, &at.name, going)
        });
        if let Err(halt) = before {
            return halt.into();
        }
        let (gone, words) = match at.kind {
            SourceKind::Calendars => (host.delete_calendar(&at.id), "sidebar.calendarDeleted"),
            SourceKind::Tasks => (
                host.delete_task_list(&at.id).await,
                "sidebar.taskListDeleted",
            ),
            SourceKind::Contacts => (
                host.delete_contact_list(&at.id),
                "sidebar.contactListDeleted",
            ),
        };
        let words = key(words).with("name", &*at.name);
        Step::Done(outcome(gone.map(|()| words.into())))
    }

    /// What the account is called; its id where it is not known.
    fn account_name(&self, account: &str) -> String {
        let accounts = AccountsRepo::new(&self.0.db.shared()).list();
        let accounts = accounts.unwrap_or_default().into_iter();
        let mut named = accounts.filter(|one| one.id == account);
        named
            .next()
            .map_or_else(|| account.to_owned(), |one| one.display_name)
    }

    /// Create a section, or give one another name and colour: what is another is written.
    pub async fn save_section(&self, save: SectionToSave) -> SectionSaved {
        let host = &self.0;
        let failed = |outcome| SectionSaved {
            outcome,
            section: None,
        };
        let name = match named(&save.name) {
            Ok(name) => name,
            Err(missing) => return failed(missing),
        };
        let is_new = save.before.is_none();
        let mut words: Vec<Sentence> = Vec::new();
        let worded = |word: &str| key(format!("dialogs.task.section.{word}")).with("name", name);
        let written = match save.before {
            None => {
                words.push(worded("created"));
                host.create_section(&save.list_id, name).await
            }
            Some(before) if before.name != name => {
                words.push(worded("renamed"));
                let colour = before.color_label.clone();
                let renamed = Section {
                    name: name.to_owned(),
                    ..before
                };
                // A provider answers without the colour it has on this device.
                let saved = host.update_section(renamed).await;
                saved.map(|saved| Section {
                    color_label: colour,
                    ..saved
                })
            }
            Some(before) => Ok(before),
        };
        let mut section = match written {
            Ok(section) => section,
            Err(err) => return failed(Outcome::failed(&err)),
        };
        // Nothing was written before the colour.
        let is_first = words.is_empty();
        if section.color_label == save.colour {
            return SectionSaved {
                outcome: Outcome::whole(Message(words)),
                section: Some(section),
            };
        }
        let coloured = self.label(save.colour.as_ref()).and_then(|label| {
            host.set_section_colour(&save.list_id, &section.id, save.colour.clone())?;
            Ok(label)
        });
        let outcome = match coloured {
            Ok(label) => {
                section.color_label = save.colour;
                let coloured = match label {
                    Some(label) => key("views.tasks.sectionColorSet").with("color", label),
                    None => key("views.tasks.sectionColorCleared"),
                };
                if !is_new {
                    words.push(coloured.with("name", name));
                }
                Outcome::whole(Message(words))
            }
            Err(err) if is_first => Outcome::failed(&err),
            Err(err) => Outcome::failed(&err.after_landed(SECTION_COLOUR_STEP)),
        };
        SectionSaved {
            outcome,
            section: Some(section),
        }
    }

    /// Delete a section, and its tasks where its provider does that.
    pub async fn remove_section(&self, section: &Section, said: &Said) -> Step<Outcome> {
        let Section {
            id, list_id, name, ..
        } = section;
        let takes_its_tasks = self.0.section_takes_its_tasks(list_id);
        if let Err(halt) = said.before_deletion(|| ask_section_deletion(name, takes_its_tasks)) {
            return halt.into();
        }
        let words = key(match takes_its_tasks {
            true => "dialogs.task.section.deletedWithTasks",
            false => "dialogs.task.section.deleted",
        });
        let gone = self.0.delete_section(list_id, id).await;
        let words = words.with("name", &**name);
        Step::Done(outcome(gone.map(|()| words.into())))
    }
}

#[cfg(test)]
#[path = "container_actions_tests.rs"]
mod tests;
